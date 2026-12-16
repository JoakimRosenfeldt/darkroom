use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{ImageDecoder, ImageReader};
use serde_json::{Value, json};

use crate::v3::{
    DevelopDocumentV3, MaskRasterMatte, OutputPixelFormat, RenderQuality, RenderRegion,
    RenderSource, RenderSourceColor, RenderSourcePixels, V3RenderEngine,
    cropped_output_dimensions,
};
use crate::{Backend, NativeSourceFormat, RawSource};

const THUMB_MEM_LIMIT_BYTES: usize = 192 * 1024 * 1024;
const SOURCE_MEM_LIMIT_BYTES: usize = 256 * 1024 * 1024;
const DETAIL_TILE_LIMIT_BYTES: usize = 128 * 1024 * 1024;
pub const DETAIL_TILE_EDGE: u32 = 384;

/// A decoded or rendered 8-bit BGRA frame ready for zero-copy upload to GPUI `RenderImage`.
#[derive(Clone)]
pub struct BgraFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Arc<Vec<u8>>,
}

struct LruCache<V> {
    entries: HashMap<String, (V, usize)>,
    order: VecDeque<String>,
    bytes: usize,
    limit: usize,
}

impl<V: Clone> LruCache<V> {
    fn new(limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            limit,
        }
    }

    fn get(&mut self, key: &str) -> Option<V> {
        let (val, _) = self.entries.get(key)?.clone();
        self.order.retain(|k| k != key);
        self.order.push_back(key.to_owned());
        Some(val)
    }

    fn insert(&mut self, key: String, val: V, size: usize) {
        if let Some((_, old_size)) = self.entries.remove(&key) {
            self.bytes = self.bytes.saturating_sub(old_size);
            self.order.retain(|k| k != &key);
        }
        while self.bytes + size > self.limit {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some((_, old_size)) = self.entries.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(old_size);
            }
        }
        self.bytes += size;
        self.entries.insert(key.clone(), (val, size));
        self.order.push_back(key);
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.bytes = 0;
    }
}

pub struct ImagePipeline {
    pub renderer: V3RenderEngine,
    thumbs: Mutex<LruCache<BgraFrame>>,
    sources: Mutex<LruCache<RenderSource>>,
    detail_tiles: Mutex<LruCache<BgraFrame>>,
    aspect_ratios: Mutex<HashMap<String, f32>>,
}

impl Default for ImagePipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl ImagePipeline {
    pub fn new() -> Self {
        Self {
            renderer: V3RenderEngine::new(),
            thumbs: Mutex::new(LruCache::new(THUMB_MEM_LIMIT_BYTES)),
            sources: Mutex::new(LruCache::new(SOURCE_MEM_LIMIT_BYTES)),
            detail_tiles: Mutex::new(LruCache::new(DETAIL_TILE_LIMIT_BYTES)),
            aspect_ratios: Mutex::new(HashMap::new()),
        }
    }

    pub fn clear_all(&self) {
        self.renderer.clear_sessions();
        if let Ok(mut t) = self.thumbs.lock() {
            t.clear();
        }
        if let Ok(mut s) = self.sources.lock() {
            s.clear();
        }
        if let Ok(mut d) = self.detail_tiles.lock() {
            d.clear();
        }
    }

    pub fn cached_aspect_ratio(&self, entry_id: &str) -> Option<f32> {
        self.aspect_ratios
            .lock()
            .ok()
            .and_then(|m| m.get(entry_id).copied())
    }

    pub fn record_aspect_ratio(&self, entry_id: &str, width: u32, height: u32) {
        if width > 0 && height > 0
            && let Ok(mut m) = self.aspect_ratios.lock()
        {
            m.insert(entry_id.to_owned(), width as f32 / height as f32);
        }
    }

    pub fn get_cached_thumbnail(&self, key: &str) -> Option<BgraFrame> {
        self.thumbs.lock().ok()?.get(key)
    }

    pub fn get_cached_detail_tile(&self, key: &str) -> Option<BgraFrame> {
        self.detail_tiles.lock().ok()?.get(key)
    }

    pub fn put_detail_tile(&self, key: String, frame: BgraFrame) {
        let size = frame.bgra.len();
        if let Ok(mut cache) = self.detail_tiles.lock() {
            cache.insert(key, frame, size);
        }
    }

    /// Loads or renders a thumbnail directly to BGRA8 for GPUI display.
    /// Unedited NEFs use the fast embedded JPEG preview; edited entries render via `V3RenderEngine`.
    #[allow(clippy::too_many_arguments)]
    pub fn load_thumbnail(
        &self,
        backend: &Arc<Backend>,
        catalog_id: &str,
        session_id: &str,
        entry_id: &str,
        asset_id: &str,
        is_raw: bool,
        max_edge: u32,
        doc: Option<&DevelopDocumentV3>,
    ) -> Result<BgraFrame, String> {
        let doc_hash = doc
            .filter(|d| d.is_edited())
            .map(|d| d.sha256_key())
            .unwrap_or_else(|| "unedited".into());
        let cache_key = format!("{catalog_id}:{entry_id}:{max_edge}:{doc_hash}");
        if let Some(hit) = self.get_cached_thumbnail(&cache_key) {
            return Ok(hit);
        }

        let is_edited = doc.is_some_and(|d| d.is_edited());
        let req = json!({
            "catalogId": catalog_id,
            "sessionId": session_id,
            "assetId": asset_id,
        });

        let frame = if is_edited {
            let doc = doc.unwrap();
            let source = self.load_develop_source_sync(
                backend,
                catalog_id,
                session_id,
                asset_id,
                is_raw,
                Some(max_edge.max(720)),
            )?;
            let geom = crate::v3::CanonicalGeometry::from_doc(
                source.width,
                source.height,
                source.exif_orientation,
                doc.optics.manual_distortion,
                &doc.geometry,
            );
            let (cw, ch) = cropped_output_dimensions(&geom);
            let (out_w, out_h) = fit_dimensions(cw, ch, max_edge);
            let res = self.renderer.render(
                &format!("thumb-{entry_id}"),
                &source,
                doc,
                &crate::v3::renderer::RenderRequest {
                    output_width: out_w,
                    output_height: out_h,
                    region: None,
                    quality: RenderQuality::Preview,
                    pixel_format: OutputPixelFormat::Bgra8,
                    compute_histogram: false,
                    sampled_histogram: true,
                    want_tone_input: false,
                    want_scene_headroom: false,
                },
                &HashMap::new(),
            )?;
            self.renderer.release_session(&format!("thumb-{entry_id}"));
            BgraFrame {
                width: res.width,
                height: res.height,
                bgra: Arc::new(res.pixels),
            }
        } else if is_raw {
            // Fast path: embedded JPEG preview from RAW (zero full RAW demosaic for library grid!)
            let embedded = backend
                .read_embedded_preview_with_flip_sync(&req)
                .ok()
                .flatten()
                .filter(|preview| !preview.bytes.is_empty());
            if let Some(preview) = embedded {
                decode_bytes_to_bgra_thumb_oriented(
                    &preview.bytes,
                    max_edge,
                    Some((preview.libraw_flip, preview.raw_width, preview.raw_height)),
                )?
            } else {
                // Fallback to LibRaw half-size preview if embedded JPEG missing
                let source = self.load_develop_source_sync(
                    backend,
                    catalog_id,
                    session_id,
                    asset_id,
                    true,
                    Some(max_edge.max(720)),
                )?;
                let default_doc = DevelopDocumentV3::default();
                let (out_w, out_h) = fit_dimensions(source.width, source.height, max_edge);
                let res = self.renderer.render(
                    &format!("thumb-raw-{entry_id}"),
                    &source,
                    &default_doc,
                    &crate::v3::renderer::RenderRequest {
                        output_width: out_w,
                        output_height: out_h,
                        region: None,
                        quality: RenderQuality::Preview,
                        pixel_format: OutputPixelFormat::Bgra8,
                        compute_histogram: false,
                        sampled_histogram: true,
                        want_tone_input: false,
                        want_scene_headroom: false,
                    },
                    &HashMap::new(),
                )?;
                self.renderer
                    .release_session(&format!("thumb-raw-{entry_id}"));
                BgraFrame {
                    width: res.width,
                    height: res.height,
                    bgra: Arc::new(res.pixels),
                }
            }
        } else {
            let bytes = backend.read_asset_bytes_sync(&req, None)?;
            decode_bytes_to_bgra_thumb(&bytes, max_edge)?
        };

        self.record_aspect_ratio(entry_id, frame.width, frame.height);
        let size = frame.bgra.len();
        if let Ok(mut cache) = self.thumbs.lock() {
            cache.insert(cache_key, frame.clone(), size);
        }
        Ok(frame)
    }

    /// Decodes a photo source (`preview_max_edge = Some(2560)` for fast Develop preview, or `None` for full-res 1:1 / Export).
    pub fn load_develop_source_sync(
        &self,
        backend: &Arc<Backend>,
        catalog_id: &str,
        session_id: &str,
        asset_id: &str,
        is_raw: bool,
        preview_max_edge: Option<u32>,
    ) -> Result<RenderSource, String> {
        let bucket = preview_max_edge.map(|e| {
            if e <= 720 {
                720
            } else if e <= 1280 {
                1280
            } else {
                2560
            }
        });
        let key = format!("{catalog_id}:{asset_id}:{bucket:?}");
        if let Ok(mut cache) = self.sources.lock()
            && let Some(hit) = cache.get(&key)
        {
            return Ok(hit);
        }

        let req = json!({
            "catalogId": catalog_id,
            "sessionId": session_id,
            "assetId": asset_id,
        });
        let location = backend.resolve_asset_location(&req)?;
        let cancel = std::sync::atomic::AtomicBool::new(false);

        let source = if is_raw {
            let opts: crate::native::LibRawDecodeOptions = serde_json::from_value(json!({
                "mode": if bucket.is_some() { "preview" } else { "full" },
                "maxEdge": bucket.unwrap_or(2560),
                "handleOnly": bucket.is_none(),
                "priority": 100
            }))
            .map_err(|e| e.to_string())?;
            match crate::native::decode_libraw(&location, &opts, &cancel, &backend.native) {
                Ok((packet, handle)) => parse_native_decode_packet(&key, &packet, handle, true)?,
                Err(libraw_err) => {
                    // Try Nikon SDK helper fallback (for HE/HE* NEFs on macOS)
                    let mode = if bucket.is_some() { "preview" } else { "full" };
                    let nikon_args = vec![
                        req.clone(),
                        json!({
                            "mode": mode,
                            "maxEdge": bucket.unwrap_or(2560),
                            "handleOnly": bucket.is_none(),
                            "priority": 100
                        }),
                        location.clone(),
                    ];
                    match crate::native::decode_asset_binary(
                        &nikon_args,
                        &backend.native,
                        Some(&cancel),
                    ) {
                        Ok((packet, handle)) => {
                            parse_native_decode_packet(&key, &packet, handle, false)?
                        }
                        Err(nikon_err) => {
                            return Err(format!("{libraw_err} (Nikon fallback: {nikon_err})"));
                        }
                    }
                }
            }
        } else {
            let opts: crate::native::StandardDecodeOptions = serde_json::from_value(json!({
                "handleOnly": bucket.is_none()
            }))
            .map_err(|e| e.to_string())?;
            let (packet, handle) = crate::native::decode_standard(&location, &opts, &cancel)?;
            parse_native_decode_packet(&key, &packet, handle, false)?
        };

        let approx_bytes = match &source.pixels {
            RenderSourcePixels::Owned(r) => r.data.len(),
            RenderSourcePixels::Handle { .. } => 1024,
        };
        if let Ok(mut cache) = self.sources.lock() {
            cache.insert(key, source.clone(), approx_bytes);
        }
        Ok(source)
    }

    /// Renders a 1:1 detail tile at `region` of the cropped full-resolution output.
    #[allow(clippy::too_many_arguments)]
    pub fn render_detail_tile(
        &self,
        session_key: &str,
        source: &RenderSource,
        doc: &DevelopDocumentV3,
        full_w: u32,
        full_h: u32,
        region: RenderRegion,
        mattes: &HashMap<String, MaskRasterMatte>,
    ) -> Result<BgraFrame, String> {
        let key = format!(
            "{}:{}:{}:{}:{}:{}:{}",
            source.id,
            doc.sha256_key(),
            full_w,
            full_h,
            region.x,
            region.y,
            region.width
        );
        if let Some(hit) = self.get_cached_detail_tile(&key) {
            return Ok(hit);
        }
        let res = self.renderer.render(
            session_key,
            source,
            doc,
            &crate::v3::renderer::RenderRequest {
                output_width: full_w,
                output_height: full_h,
                region: Some(region),
                quality: RenderQuality::Detail,
                pixel_format: OutputPixelFormat::Bgra8,
                compute_histogram: false,
                sampled_histogram: false,
                want_tone_input: false,
                want_scene_headroom: false,
            },
            mattes,
        )?;
        let frame = BgraFrame {
            width: res.width,
            height: res.height,
            bgra: Arc::new(res.pixels),
        };
        self.put_detail_tile(key, frame.clone());
        Ok(frame)
    }
}

pub fn fit_dimensions(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let w = width.max(1);
    let h = height.max(1);
    let long = w.max(h);
    if long <= max_edge {
        return (w, h);
    }
    let scale = max_edge as f64 / long as f64;
    (
        ((w as f64 * scale).round() as u32).max(1),
        ((h as f64 * scale).round() as u32).max(1),
    )
}

fn parse_native_decode_packet(
    id: &str,
    packet: &[u8],
    handle: Option<String>,
    is_linear_raw: bool,
) -> Result<RenderSource, String> {
    if packet.len() < 4 {
        return Err("Decoded image packet is truncated".into());
    }
    let meta_len = u32::from_le_bytes(packet[..4].try_into().unwrap()) as usize;
    if 4 + meta_len > packet.len() {
        return Err("Decoded image metadata length is invalid".into());
    }
    let meta: Value = serde_json::from_slice(&packet[4..4 + meta_len])
        .map_err(|e| format!("Invalid decoded image metadata: {e}"))?;
    let width = meta["width"].as_u64().unwrap_or(1) as u32;
    let height = meta["height"].as_u64().unwrap_or(1) as u32;
    let bits = meta["bits"].as_u64().unwrap_or(8) as u8;
    let colors = meta["colors"].as_u64().unwrap_or(3) as u8;
    let format = if bits > 8 {
        NativeSourceFormat::Rgb16
    } else if colors == 4 {
        NativeSourceFormat::Rgba8
    } else {
        NativeSourceFormat::Rgb8
    };
    let camera_matrix = meta
        .get("cameraMatrix")
        .or_else(|| meta.get("colorMatrix"))
        .or_else(|| meta.get("metadata").and_then(|m| m.get("rgbCam")))
        .and_then(Value::as_array)
        .and_then(|arr| {
            if arr.len() >= 9 {
                let mut m = [0.0; 9];
                for i in 0..9 {
                    m[i] = arr[i].as_f64()?;
                }
                Some(m)
            } else {
                None
            }
        });
    let payload = &packet[4 + meta_len..];
    let pixels = if let Some(h) = handle {
        let fallback = if !payload.is_empty() {
            Some(Arc::new(RawSource {
                width,
                height,
                format,
                data: payload.to_vec(),
            }))
        } else {
            None
        };
        RenderSourcePixels::Handle {
            handle: h,
            format,
            fallback,
        }
    } else {
        RenderSourcePixels::Owned(Arc::new(RawSource {
            width,
            height,
            format,
            data: payload.to_vec(),
        }))
    };

    Ok(RenderSource {
        id: id.to_owned(),
        width,
        height,
        bits,
        exif_orientation: 1, // Native decoders already apply EXIF orientation
        color: RenderSourceColor {
            is_linear: is_linear_raw && bits > 8,
            camera_matrix_to_linear_srgb: camera_matrix,
        },
        pixels,
    })
}

pub fn libraw_flip_to_orientation(flip: i32) -> Orientation {
    match flip & 7 {
        1 => Orientation::FlipHorizontal,
        2 => Orientation::FlipVertical,
        3 => Orientation::Rotate180,
        4 => Orientation::Rotate90FlipH,
        5 => Orientation::Rotate270,
        6 => Orientation::Rotate90,
        7 => Orientation::Rotate270FlipH,
        _ => Orientation::NoTransforms,
    }
}

pub fn decode_bytes_to_bgra_thumb(bytes: &[u8], max_edge: u32) -> Result<BgraFrame, String> {
    decode_bytes_to_bgra_thumb_oriented(bytes, max_edge, None)
}

pub fn decode_bytes_to_bgra_thumb_oriented(
    bytes: &[u8],
    max_edge: u32,
    libraw_fallback: Option<(i32, u32, u32)>,
) -> Result<BgraFrame, String> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("Could not read thumbnail format: {e}"))?;
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| format!("Could not decode thumbnail: {e}"))?;
    let exif_orient = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder)
        .map_err(|e| format!("Could not decode thumbnail pixels: {e}"))?;

    if exif_orient != Orientation::NoTransforms {
        img.apply_orientation(exif_orient);
    } else if let Some((flip, raw_w, raw_h)) = libraw_fallback
        && (flip & 7) != 0
    {
        let swaps_axes = (flip & 4) != 0;
        let same_axis_as_sensor =
            raw_w == 0 || raw_h == 0 || (img.width() >= img.height()) == (raw_w >= raw_h);
        if !swaps_axes || same_axis_as_sensor {
            img.apply_orientation(libraw_flip_to_orientation(flip));
        }
    }

    let (w, h) = (img.width(), img.height());
    let (tw, th) = fit_dimensions(w, h, max_edge);
    if tw != w || th != h {
        img = img.resize_exact(tw, th, FilterType::Triangle);
    }
    let rgba = img.to_rgba8();
    let (rw, rh) = rgba.dimensions();
    let raw = rgba.into_raw();
    let mut bgra = vec![0u8; raw.len()];
    for (src, dst) in raw.chunks_exact(4).zip(bgra.chunks_exact_mut(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
    }
    Ok(BgraFrame {
        width: rw,
        height: rh,
        bgra: Arc::new(bgra),
    })
}

#[cfg(test)]
mod orientation_tests {
    use super::*;
    use image::{DynamicImage, Rgb, RgbImage};

    fn encode_jpeg_with_exif_orientation(width: u32, height: u32, orientation: u16) -> Vec<u8> {
        let mut img = RgbImage::new(width, height);
        for y in 0..height {
            for x in 0..width {
                img.put_pixel(x, y, Rgb([(x * 40) as u8, (y * 60) as u8, 128]));
            }
        }
        let mut jpeg = Vec::new();
        DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
            .expect("encode jpeg");
        // Insert a minimal APP1 Exif segment right after SOI (FF D8) with little-endian IFD0 Orientation tag (0x0112).
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"Exif\0\0");
        tiff.extend_from_slice(b"II"); // little-endian
        tiff.extend_from_slice(&42u16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes()); // offset to IFD0
        tiff.extend_from_slice(&1u16.to_le_bytes()); // 1 IFD entry
        tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation tag
        tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        tiff.extend_from_slice(&1u32.to_le_bytes()); // count = 1
        tiff.extend_from_slice(&orientation.to_le_bytes());
        tiff.extend_from_slice(&0u16.to_le_bytes()); // padding
        tiff.extend_from_slice(&0u32.to_le_bytes()); // next IFD = 0

        let mut out = Vec::with_capacity(jpeg.len() + tiff.len() + 4);
        out.extend_from_slice(&jpeg[..2]); // FF D8
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&((tiff.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&tiff);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn thumbnail_decode_applies_exif_orientation() {
        let jpeg_cw = encode_jpeg_with_exif_orientation(6, 4, 6); // 90 CW -> portrait 4x6
        let frame_cw = decode_bytes_to_bgra_thumb(&jpeg_cw, 64).expect("decode cw");
        assert_eq!((frame_cw.width, frame_cw.height), (4, 6));

        let jpeg_ccw = encode_jpeg_with_exif_orientation(6, 4, 8); // 270 CW -> portrait 4x6
        let frame_ccw = decode_bytes_to_bgra_thumb(&jpeg_ccw, 64).expect("decode ccw");
        assert_eq!((frame_ccw.width, frame_ccw.height), (4, 6));
    }

    #[test]
    fn libraw_flip_mapping_matches_libraw_decode_formula_for_all_flips() {
        let w = 4usize;
        let h = 3usize;
        let mut src = RgbImage::new(w as u32, h as u32);
        for y in 0..h {
            for x in 0..w {
                src.put_pixel(x as u32, y as u32, Rgb([(x * 50) as u8, (y * 70) as u8, 200]));
            }
        }
        for flip in 0..=7i32 {
            let mut img = DynamicImage::ImageRgb8(src.clone());
            img.apply_orientation(libraw_flip_to_orientation(flip));
            let got = img.to_rgb8();
            let (out_w, out_h) = if (flip & 4) != 0 { (h, w) } else { (w, h) };
            assert_eq!((got.width() as usize, got.height() as usize), (out_w, out_h));
            for y in 0..out_h {
                for x in 0..out_w {
                    let (mut r, mut c) = if (flip & 4) != 0 { (x, y) } else { (y, x) };
                    if (flip & 2) != 0 {
                        r = h - 1 - r;
                    }
                    if (flip & 1) != 0 {
                        c = w - 1 - c;
                    }
                    assert_eq!(
                        got.get_pixel(x as u32, y as u32),
                        src.get_pixel(c as u32, r as u32),
                        "mismatch for flip={flip} at ({x},{y})"
                    );
                }
            }
        }
    }

    #[test]
    fn embedded_preview_uses_libraw_flip_only_when_not_already_rotated() {
        let mut plain_jpeg = Vec::new();
        DynamicImage::ImageRgb8(RgbImage::new(6, 4))
            .write_to(&mut Cursor::new(&mut plain_jpeg), image::ImageFormat::Jpeg)
            .expect("encode plain");
        // Sensor landscape 6000x4000, embedded JPEG still landscape 6x4, flip=6 -> rotate to 4x6
        let rotated = decode_bytes_to_bgra_thumb_oriented(&plain_jpeg, 64, Some((6, 6000, 4000)))
            .expect("decode fallback flip");
        assert_eq!((rotated.width, rotated.height), (4, 6));

        // If embedded JPEG is already portrait 4x6 while sensor is 6000x4000, do NOT double-rotate!
        let mut already_portrait = Vec::new();
        DynamicImage::ImageRgb8(RgbImage::new(4, 6))
            .write_to(
                &mut Cursor::new(&mut already_portrait),
                image::ImageFormat::Jpeg,
            )
            .expect("encode portrait");
        let kept = decode_bytes_to_bgra_thumb_oriented(&already_portrait, 64, Some((6, 6000, 4000)))
            .expect("decode already portrait");
        assert_eq!((kept.width, kept.height), (4, 6));
    }
}
