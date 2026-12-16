use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use rayon::prelude::*;

use crate::gpu::{Batch, ByteRange, Pass, Read, ShaderSpec, SourcePyramid, TextureSpec};
use crate::{NativeSourceFormat, RawSource};

use super::analysis::{
    DisplayAnalysis, HdrHeadroomResult, analyze_display_bgra8, analyze_display_rgba8,
    analyze_scene_headroom,
};
use super::curves::{CURVE_LUT_SIZE, create_curve_lut, curves_are_identity};
use super::document::{
    CleanupComponent, CleanupEllipse, DevelopDocumentV3, LocalMaskV3, NEUTRAL_MONOCHROME_PROFILE_ID,
    RepairSource,
};
use super::geometry::{
    CanonicalGeometry, GeometryPoint, IDENTITY_HOMOGRAPHY, cropped_output_dimensions,
    invert_homography, map_output_to_stored, matrix_for_gpu, oriented_dimensions,
    resolve_constrained_crop,
};
use super::masking::{
    MaskPixelAnalysis, MaskRasterMatte, evaluate_mask, local_adjustments_are_neutral,
    mask_expression_uses_cpu_analysis, pack_mask_values, rasterize_mask_coverage_layers,
};
use super::shaders::{MAX_GPU_MASK_LAYERS, MAX_POINT_COLOR_SAMPLES, TranslatedShader, shader_bank};

const NATIVE_GPU_TILE_EDGE: u32 = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputPixelFormat {
    Bgra8,
    Rgba8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderQuality {
    Preview,
    Detail,
    Export,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug)]
pub struct RenderSourceColor {
    pub is_linear: bool,
    pub camera_matrix_to_linear_srgb: Option<[f64; 9]>,
}

impl Default for RenderSourceColor {
    fn default() -> Self {
        Self {
            is_linear: false,
            camera_matrix_to_linear_srgb: None,
        }
    }
}

#[derive(Clone)]
pub enum RenderSourcePixels {
    Handle {
        handle: String,
        format: NativeSourceFormat,
        fallback: Option<Arc<RawSource>>,
    },
    Owned(Arc<RawSource>),
}

#[derive(Clone)]
pub struct RenderSource {
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub bits: u8,
    pub exif_orientation: u8,
    pub color: RenderSourceColor,
    pub pixels: RenderSourcePixels,
}

impl RenderSource {
    pub fn is_integer_16(&self) -> bool {
        self.bits > 8 && matches!(self.format(), NativeSourceFormat::Rgb16)
    }

    pub fn format(&self) -> NativeSourceFormat {
        match &self.pixels {
            RenderSourcePixels::Handle { format, .. } => *format,
            RenderSourcePixels::Owned(src) => src.format,
        }
    }

    pub fn handle(&self) -> Option<&str> {
        match &self.pixels {
            RenderSourcePixels::Handle { handle, .. } => Some(handle.as_str()),
            RenderSourcePixels::Owned(_) => None,
        }
    }

    pub fn resolve_raw(&self) -> Option<Arc<RawSource>> {
        match &self.pixels {
            RenderSourcePixels::Handle {
                handle, fallback, ..
            } => {
                if let Ok(mut store) = crate::raw_sources().lock()
                    && let Some(src) = store.get(handle)
                {
                    return Some(src);
                }
                fallback.clone()
            }
            RenderSourcePixels::Owned(src) => Some(src.clone()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RenderRequest {
    pub output_width: u32,
    pub output_height: u32,
    pub region: Option<RenderRegion>,
    pub quality: RenderQuality,
    pub pixel_format: OutputPixelFormat,
    pub compute_histogram: bool,
    pub sampled_histogram: bool,
    pub want_tone_input: bool,
    pub want_scene_headroom: bool,
}

#[derive(Clone, Debug)]
pub struct RenderResult {
    pub width: u32,
    pub height: u32,
    pub pixel_format: OutputPixelFormat,
    pub pixels: Vec<u8>,
    pub used_gpu: bool,
    pub duration_ms: f64,
    pub analysis: Option<DisplayAnalysis>,
    pub tone_input_rgba32f: Option<Vec<f32>>,
    pub headroom: Option<HdrHeadroomResult>,
}

fn gpu_supported(source: &RenderSource, doc: &DevelopDocumentV3, geom: &CanonicalGeometry) -> bool {
    if doc.cleanup.components.iter().any(|c| c.enabled()) {
        return false;
    }
    if doc.optics.defringe.amount != 0.0 {
        return false;
    }
    if doc.color.monochrome.enabled
        && doc.color.monochrome.profile_id != NEUTRAL_MONOCHROME_PROFILE_ID
    {
        return false;
    }
    let dn = &doc.detail.noise_reduction;
    if (dn.noise_reduction != 0.0 || dn.color_noise_reduction != 0.0) && !geom.is_identity() {
        return false;
    }
    for mask in &doc.local.masks {
        if mask.enabled
            && !local_adjustments_are_neutral(&mask.adjustments)
            && mask_expression_uses_cpu_analysis(&mask.expression)
        {
            return false;
        }
    }
    let _ = source;
    true
}

fn active_stage_halo(doc: &DevelopDocumentV3, source_scale: f64) -> u32 {
    let clamped_scale = source_scale.clamp(1.0 / 64.0, 64.0);
    let mut halo = 0.0;
    if doc.presence.texture != 0.0 {
        halo += (6.0 / clamped_scale).clamp(0.25, 512.0).ceil();
    }
    if doc.presence.clarity != 0.0 {
        halo += (16.0 / clamped_scale).clamp(0.25, 512.0).ceil();
    }
    if doc.presence.dehaze != 0.0 {
        halo += (32.0 / clamped_scale).clamp(0.25, 512.0).ceil();
    }
    if doc.detail.sharpening.sharpening != 0.0 {
        halo += (doc.detail.sharpening.sharpen_radius.clamp(0.5, 3.0) / clamped_scale)
            .clamp(0.25, 192.0)
            .ceil();
    }
    halo.ceil() as u32
}

struct GpuSessionState {
    session_id: String,
    source_id: String,
    source_is_int: bool,
    uploaded_source: bool,
    has_pyramid: bool,
    uploaded_shaders: bool,
    uploaded_pyramid_shader: bool,
    curves_key: String,
    grain_key: String,
    mask_key: String,
    target_dims: (u32, u32, bool),
}

// Fixed texture IDs within a GPU session (matching gpu.rs where 0 = final output target).
const TEX_OUTPUT: u32 = 0;
const TEX_SOURCE: u32 = 1;
const TEX_DUMMY: u32 = 2;
const TEX_PYRAMID: u32 = 3;
const TEX_CURVES: u32 = 4;
const TEX_GRAIN: u32 = 5;
const TEX_MASK_COV: u32 = 6;
const TEX_POINTWISE: u32 = 10;
const TEX_TONE_INPUT: u32 = 11;
const TEX_POINT_COLOR: u32 = 12;
const TEX_SCRATCH: u32 = 13;
const TEX_POST_CROP: u32 = 14;

const SHADER_POINTWISE: u32 = 1;
const SHADER_POINTWISE_PYRAMID: u32 = 2;
const SHADER_SPATIAL: u32 = 3;
const SHADER_POST_CROP: u32 = 4;
const SHADER_ENCODE: u32 = 5;

pub struct V3RenderEngine {
    sessions: Mutex<HashMap<String, GpuSessionState>>,
}

impl Default for V3RenderEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl V3RenderEngine {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub fn release_session(&self, session_key: &str) {
        if let Ok(mut map) = self.sessions.lock()
            && let Some(state) = map.remove(session_key)
        {
            let _ = crate::execute_gpu_batch_sync(
                Batch {
                    session: state.session_id,
                    release: true,
                    ..Default::default()
                },
                &[],
            );
        }
    }

    pub fn clear_sessions(&self) {
        if let Ok(mut map) = self.sessions.lock() {
            for (_, state) in map.drain() {
                let _ = crate::execute_gpu_batch_sync(
                    Batch {
                        session: state.session_id,
                        release: true,
                        ..Default::default()
                    },
                    &[],
                );
            }
        }
    }

    pub fn render(
        &self,
        session_key: &str,
        source: &RenderSource,
        doc: &DevelopDocumentV3,
        request: &RenderRequest,
        mattes: &HashMap<String, MaskRasterMatte>,
    ) -> Result<RenderResult, String> {
        let started = Instant::now();
        let geom = CanonicalGeometry::from_doc(
            source.width,
            source.height,
            source.exif_orientation,
            doc.optics.manual_distortion,
            &doc.geometry,
        );
        let full_w = request.output_width.max(1);
        let full_h = request.output_height.max(1);
        let core = request.region.unwrap_or(RenderRegion {
            x: 0,
            y: 0,
            width: full_w,
            height: full_h,
        });

        let use_gpu = gpu_supported(source, doc, &geom);
        if use_gpu {
            match self.render_gpu(session_key, source, doc, &geom, request, core, mattes) {
                Ok(mut res) => {
                    res.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
                    return Ok(res);
                }
                Err(err) => {
                    // If a cached GPU session became stale, clear and fall back to CPU.
                    self.release_session(session_key);
                    crate::timing(format_args!("v3 GPU fallback to CPU: {err}"));
                }
            }
        }

        let mut res = render_cpu(source, doc, &geom, request, core, mattes)?;
        res.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok(res)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_gpu(
        &self,
        session_key: &str,
        source: &RenderSource,
        doc: &DevelopDocumentV3,
        geom: &CanonicalGeometry,
        request: &RenderRequest,
        core: RenderRegion,
        mattes: &HashMap<String, MaskRasterMatte>,
    ) -> Result<RenderResult, String> {
        let full_w = request.output_width.max(1);
        let full_h = request.output_height.max(1);
        let (orient_w, orient_h) =
            oriented_dimensions(source.width, source.height, source.exif_orientation);
        let source_scale = (orient_w as f64 / full_w as f64).max(orient_h as f64 / full_h as f64);
        let halo = active_stage_halo(doc, source_scale);

        // Tile large renders (1:1 detail or full export) so we stay well within GPU texture limits.
        let max_tile = NATIVE_GPU_TILE_EDGE.saturating_sub(halo * 2).max(256);
        let needs_tiling = (core.width > max_tile || core.height > max_tile)
            && !request.want_tone_input
            && !request.want_scene_headroom;

        if needs_tiling {
            let mut full_pixels = vec![0u8; (core.width as usize) * (core.height as usize) * 4];
            let mut ty = 0;
            while ty < core.height {
                let th = (core.height - ty).min(max_tile);
                let mut tx = 0;
                while tx < core.width {
                    let tw = (core.width - tx).min(max_tile);
                    let tile_core = RenderRegion {
                        x: core.x + tx,
                        y: core.y + ty,
                        width: tw,
                        height: th,
                    };
                    let expanded = expand_region(tile_core, full_w, full_h, halo);
                    let tile_res = self.render_gpu_single_region(
                        session_key,
                        source,
                        doc,
                        geom,
                        request,
                        expanded,
                        mattes,
                    )?;
                    copy_core_pixels(
                        &mut full_pixels,
                        &tile_res.pixels,
                        expanded,
                        tile_core,
                        core.width,
                        tx,
                        ty,
                    );
                    tx += tw;
                }
                ty += th;
            }
            let analysis = if request.compute_histogram {
                Some(match request.pixel_format {
                    OutputPixelFormat::Bgra8 => analyze_display_bgra8(
                        &full_pixels,
                        core.width,
                        core.height,
                        request.sampled_histogram,
                    ),
                    OutputPixelFormat::Rgba8 => analyze_display_rgba8(
                        &full_pixels,
                        core.width,
                        core.height,
                        request.sampled_histogram,
                    ),
                })
            } else {
                None
            };
            return Ok(RenderResult {
                width: core.width,
                height: core.height,
                pixel_format: request.pixel_format,
                pixels: full_pixels,
                used_gpu: true,
                duration_ms: 0.0,
                analysis,
                tone_input_rgba32f: None,
                headroom: None,
            });
        }

        // Single region render (with halo expansion if sub-region).
        let expanded = if core.x == 0 && core.y == 0 && core.width == full_w && core.height == full_h
        {
            core
        } else {
            expand_region(core, full_w, full_h, halo)
        };
        let mut res = self.render_gpu_single_region(
            session_key,
            source,
            doc,
            geom,
            request,
            expanded,
            mattes,
        )?;
        if expanded != core {
            let mut cropped = vec![0u8; (core.width as usize) * (core.height as usize) * 4];
            copy_core_pixels(&mut cropped, &res.pixels, expanded, core, core.width, 0, 0);
            res.pixels = cropped;
            res.width = core.width;
            res.height = core.height;
        }
        if request.compute_histogram {
            res.analysis = Some(match request.pixel_format {
                OutputPixelFormat::Bgra8 => analyze_display_bgra8(
                    &res.pixels,
                    res.width,
                    res.height,
                    request.sampled_histogram,
                ),
                OutputPixelFormat::Rgba8 => analyze_display_rgba8(
                    &res.pixels,
                    res.width,
                    res.height,
                    request.sampled_histogram,
                ),
            });
        }
        Ok(res)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_gpu_single_region(
        &self,
        session_key: &str,
        source: &RenderSource,
        doc: &DevelopDocumentV3,
        geom: &CanonicalGeometry,
        request: &RenderRequest,
        region: RenderRegion,
        mattes: &HashMap<String, MaskRasterMatte>,
    ) -> Result<RenderResult, String> {
        let bank = shader_bank();
        let full_w = request.output_width.max(1);
        let full_h = request.output_height.max(1);
        let float_precision = !matches!(request.quality, RenderQuality::Preview);
        let (cropped_full_w, cropped_full_h) = cropped_output_dimensions(geom);
        let downscaled = matches!(request.quality, RenderQuality::Preview)
            && (full_w < cropped_full_w || full_h < cropped_full_h)
            && source.width >= 4
            && source.height >= 4;

        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| "Render session lock poisoned")?;
        let need_new = sessions.get(session_key).is_none_or(|s| {
            s.source_id != source.id || s.source_is_int != source.is_integer_16()
        });
        if need_new {
            if let Some(old) = sessions.remove(session_key) {
                let _ = crate::execute_gpu_batch_sync(
                    Batch {
                        session: old.session_id,
                        release: true,
                        ..Default::default()
                    },
                    &[],
                );
            }
            sessions.insert(
                session_key.to_owned(),
                GpuSessionState {
                    session_id: format!("gpui-{}-{}", session_key, uuid::Uuid::new_v4()),
                    source_id: source.id.clone(),
                    source_is_int: source.is_integer_16(),
                    uploaded_source: false,
                    has_pyramid: false,
                    uploaded_shaders: false,
                    uploaded_pyramid_shader: false,
                    curves_key: String::new(),
                    grain_key: String::new(),
                    mask_key: String::new(),
                    target_dims: (0, 0, false),
                },
            );
        }
        let state = sessions.get_mut(session_key).unwrap();
        let mut batch = Batch {
            session: state.session_id.clone(),
            ..Default::default()
        };
        let mut payload = Vec::<u8>::new();

        // Helper to append aligned binary data to payload.
        let push_bytes = |payload: &mut Vec<u8>, bytes: &[u8]| -> ByteRange {
            while payload.len() % 4 != 0 {
                payload.push(0);
            }
            let offset = payload.len();
            payload.extend_from_slice(bytes);
            ByteRange {
                offset,
                length: bytes.len(),
            }
        };

        // 1. Shaders
        let pw_shader = if source.is_integer_16() {
            if downscaled {
                &bank.pointwise_int_pyramid
            } else {
                &bank.pointwise_int
            }
        } else if downscaled {
            &bank.pointwise_float_pyramid
        } else {
            &bank.pointwise_float
        };

        if !state.uploaded_shaders {
            let base_pw = if source.is_integer_16() {
                &bank.pointwise_int
            } else {
                &bank.pointwise_float
            };
            batch.shaders.push(ShaderSpec {
                id: SHADER_POINTWISE,
                source: base_pw.source.clone(),
            });
            batch.shaders.push(ShaderSpec {
                id: SHADER_SPATIAL,
                source: bank.spatial.source.clone(),
            });
            batch.shaders.push(ShaderSpec {
                id: SHADER_POST_CROP,
                source: bank.post_crop.source.clone(),
            });
            batch.shaders.push(ShaderSpec {
                id: SHADER_ENCODE,
                source: bank.encode.source.clone(),
            });
            state.uploaded_shaders = true;
        }
        if downscaled && !state.uploaded_pyramid_shader {
            batch.shaders.push(ShaderSpec {
                id: SHADER_POINTWISE_PYRAMID,
                source: pw_shader.source.clone(),
            });
            state.uploaded_pyramid_shader = true;
        }

        // 2. Source texture & dummy 1x1 texture
        if !state.uploaded_source {
            if let Some(handle) = source.handle() {
                let handle_valid = crate::raw_sources()
                    .lock()
                    .ok()
                    .and_then(|mut s| s.get(handle))
                    .is_some();
                if handle_valid {
                    batch.textures.push(TextureSpec {
                        id: TEX_SOURCE,
                        width: source.width,
                        height: source.height,
                        layers: 1,
                        format: source.format().spec_format().into(),
                        source: Some(handle.to_owned()),
                        flip_y: true,
                        offset: None,
                        length: None,
                        pyramid: None,
                    });
                } else if let Some(raw) = source.resolve_raw() {
                    let r = push_bytes(&mut payload, &raw.data);
                    batch.textures.push(TextureSpec {
                        id: TEX_SOURCE,
                        width: raw.width,
                        height: raw.height,
                        layers: 1,
                        format: raw.format.spec_format().into(),
                        source: None,
                        flip_y: true,
                        offset: Some(r.offset),
                        length: Some(r.length),
                        pyramid: None,
                    });
                } else {
                    return Err("Source pixels are unavailable".into());
                }
            } else if let Some(raw) = source.resolve_raw() {
                let r = push_bytes(&mut payload, &raw.data);
                batch.textures.push(TextureSpec {
                    id: TEX_SOURCE,
                    width: raw.width,
                    height: raw.height,
                    layers: 1,
                    format: raw.format.spec_format().into(),
                    source: None,
                    flip_y: true,
                    offset: Some(r.offset),
                    length: Some(r.length),
                    pyramid: None,
                });
            } else {
                return Err("Source pixels are unavailable".into());
            }

            // 1x1 dummy RGBA32F texture for unused samplers
            let dummy = [0u8; 16];
            let dr = push_bytes(&mut payload, &dummy);
            batch.textures.push(TextureSpec {
                id: TEX_DUMMY,
                width: 1,
                height: 1,
                layers: 1,
                format: "rgba32float".into(),
                source: None,
                flip_y: false,
                offset: Some(dr.offset),
                length: Some(dr.length),
                pyramid: None,
            });
            // 1x1x1 dummy R32F array texture for uMaskCoverage when no masks active
            let dummy_r = [0u8; 4];
            let mr = push_bytes(&mut payload, &dummy_r);
            batch.textures.push(TextureSpec {
                id: TEX_MASK_COV,
                width: 1,
                height: 1,
                layers: 1,
                format: "r32float".into(),
                source: None,
                flip_y: false,
                offset: Some(mr.offset),
                length: Some(mr.length),
                pyramid: None,
            });
            state.uploaded_source = true;
        }

        // 3. Lazy source pyramid for downscaled previews
        if downscaled && !state.has_pyramid {
            let max_val = ((1u32 << source.bits.clamp(8, 16)) - 1) as f32;
            batch.textures.push(TextureSpec {
                id: TEX_PYRAMID,
                width: (source.width / 2).max(1),
                height: (source.height / 2).max(1),
                layers: 1,
                format: "rgba16float".into(),
                source: None,
                flip_y: false,
                offset: None,
                length: None,
                pyramid: Some(SourcePyramid {
                    source: TEX_SOURCE,
                    maximum: max_val,
                    linear: source.color.is_linear,
                }),
            });
            state.has_pyramid = true;
        }

        // 4. Curve LUT texture (1024x1 RGBA32F)
        let curves_key = serde_json::to_string(&doc.tone.curves).unwrap_or_default();
        if state.curves_key != curves_key {
            let lut = create_curve_lut(&doc.tone.curves);
            let lut_bytes: Vec<u8> = lut.iter().flat_map(|f| f.to_le_bytes()).collect();
            let cr = push_bytes(&mut payload, &lut_bytes);
            batch.textures.push(TextureSpec {
                id: TEX_CURVES,
                width: CURVE_LUT_SIZE as u32,
                height: 1,
                layers: 1,
                format: "rgba32float".into(),
                source: None,
                flip_y: false,
                offset: Some(cr.offset),
                length: Some(cr.length),
                pyramid: None,
            });
            state.curves_key = curves_key;
        }

        // 5. Render targets for region size
        let target_fmt = if float_precision {
            "rgba32float"
        } else {
            "rgba16float"
        };
        if state.target_dims != (region.width, region.height, float_precision) {
            for tex_id in [
                TEX_POINTWISE,
                TEX_TONE_INPUT,
                TEX_POINT_COLOR,
                TEX_SCRATCH,
                TEX_POST_CROP,
            ] {
                batch.textures.push(TextureSpec {
                    id: tex_id,
                    width: region.width,
                    height: region.height,
                    layers: 1,
                    format: target_fmt.into(),
                    source: None,
                    flip_y: false,
                    offset: None,
                    length: None,
                    pyramid: None,
                });
            }
            batch.textures.push(TextureSpec {
                id: TEX_OUTPUT,
                width: region.width,
                height: region.height,
                layers: 1,
                format: "rgba8unorm".into(),
                source: None,
                flip_y: false,
                offset: None,
                length: None,
                pyramid: None,
            });
            state.target_dims = (region.width, region.height, float_precision);
        }

        // 6. Active masks (up to 8 layers in TEX_MASK_COV)
        let active_masks: Vec<&LocalMaskV3> = doc
            .local
            .masks
            .iter()
            .filter(|m| m.enabled && !local_adjustments_are_neutral(&m.adjustments))
            .take(MAX_GPU_MASK_LAYERS)
            .collect();
        let has_masks = !active_masks.is_empty();
        if has_masks {
            let mask_key = format!(
                "{}:{}:{}:{}:{}:{}:{}",
                region.x,
                region.y,
                region.width,
                region.height,
                full_w,
                full_h,
                serde_json::to_string(
                    &active_masks
                        .iter()
                        .map(|m| (&m.id, &m.expression))
                        .collect::<Vec<_>>()
                )
                .unwrap_or_default()
            );
            if state.mask_key != mask_key {
                let cov = rasterize_mask_coverage_layers(
                    &active_masks,
                    region.x,
                    region.y,
                    region.width,
                    region.height,
                    full_w,
                    full_h,
                    mattes,
                );
                let cov_bytes: Vec<u8> = cov.iter().flat_map(|f| f.to_le_bytes()).collect();
                let mr = push_bytes(&mut payload, &cov_bytes);
                batch.textures.push(TextureSpec {
                    id: TEX_MASK_COV,
                    width: region.width,
                    height: region.height,
                    layers: active_masks.len() as u32,
                    format: "r32float".into(),
                    source: None,
                    flip_y: false,
                    offset: Some(mr.offset),
                    length: Some(mr.length),
                    pyramid: None,
                });
                state.mask_key = mask_key;
            }
        }

        // 7. Grain coordinate table if grain != 0
        let post_crop = &doc.effects.post_crop;
        let has_post_crop = post_crop.vignette != 0.0 || post_crop.grain != 0.0;
        if has_post_crop {
            let gkey = if post_crop.grain == 0.0 {
                "off".to_owned()
            } else {
                format!(
                    "{:.4}:{}:{}:{}:{}",
                    post_crop.grain_size, region.x, region.y, region.width, region.height
                )
            };
            if state.grain_key != gkey {
                let gw = if post_crop.grain == 0.0 {
                    1
                } else {
                    region.width.max(region.height)
                };
                let scale = 0.75 + 3.25 * post_crop.grain_size / 100.0;
                let mut gbuf = Vec::with_capacity((gw as usize) * 16);
                for idx in 0..gw {
                    let gx = ((region.x + idx) as f64 / scale).floor() as u32;
                    let gxc = ((region.x + idx) as f64 / scale / 2.0).floor() as u32;
                    let gy = ((region.y + idx) as f64 / scale).floor() as u32;
                    let gyc = ((region.y + idx) as f64 / scale / 2.0).floor() as u32;
                    gbuf.extend_from_slice(&gx.to_le_bytes());
                    gbuf.extend_from_slice(&gxc.to_le_bytes());
                    gbuf.extend_from_slice(&gy.to_le_bytes());
                    gbuf.extend_from_slice(&gyc.to_le_bytes());
                }
                let gr = push_bytes(&mut payload, &gbuf);
                batch.textures.push(TextureSpec {
                    id: TEX_GRAIN,
                    width: gw,
                    height: 1,
                    layers: 1,
                    format: "rgba32uint".into(),
                    source: None,
                    flip_y: false,
                    offset: Some(gr.offset),
                    length: Some(gr.length),
                    pyramid: None,
                });
                state.grain_key = gkey;
            }
        }

        // 8. Pass 1: POINTWISE
        let pw_ubuf = build_pointwise_uniforms(
            pw_shader,
            source,
            doc,
            geom,
            full_w,
            full_h,
            region,
            downscaled,
            &active_masks,
        );
        let pw_urange = push_bytes(&mut payload, &pw_ubuf);
        let pw_textures = map_shader_textures(pw_shader, |name| match name {
            "uSource" => TEX_SOURCE,
            "uCurves" => TEX_CURVES,
            "uSourcePyramid" => TEX_PYRAMID,
            "uLocalAdjustments" => TEX_DUMMY,
            "uMaskCoverage" => TEX_MASK_COV,
            _ => TEX_DUMMY,
        });
        let pw_targets = if request.want_tone_input {
            vec![TEX_POINTWISE, TEX_TONE_INPUT, TEX_POINT_COLOR]
        } else {
            vec![TEX_POINTWISE]
        };
        batch.passes.push(Pass {
            shader: if downscaled {
                SHADER_POINTWISE_PYRAMID
            } else {
                SHADER_POINTWISE
            },
            targets: pw_targets,
            textures: pw_textures,
            uniforms: pw_urange,
        });

        // 9. Pass 2: SPATIAL (Texture, Clarity, Dehaze, Sharpening)
        let mut current_tex = TEX_POINTWISE;
        let mut scratch_tex = TEX_SCRATCH;
        let (orient_w, orient_h) =
            oriented_dimensions(source.width, source.height, source.exif_orientation);
        let source_scale =
            (orient_w as f64 / full_w as f64).max(orient_h as f64 / full_h as f64);
        let clamped_scale = source_scale.clamp(1.0 / 64.0, 64.0);

        let mut push_spatial = |mode: i32, amount: f32, radius: f32, detail: f32, masking: f32| {
            let mut ubuf = bank.spatial.new_uniform_buffer();
            bank.spatial
                .set_vec2(&mut ubuf, "uImageSize", region.width as f32, region.height as f32);
            bank.spatial.set_i32(&mut ubuf, "uMode", mode);
            bank.spatial.set_f32(&mut ubuf, "uAmount", amount);
            bank.spatial.set_f32(&mut ubuf, "uRadius", radius);
            bank.spatial.set_f32(&mut ubuf, "uDetail", detail);
            bank.spatial.set_f32(&mut ubuf, "uMasking", masking);
            let ur = push_bytes(&mut payload, &ubuf);
            batch.passes.push(Pass {
                shader: SHADER_SPATIAL,
                targets: vec![scratch_tex],
                textures: vec![current_tex],
                uniforms: ur,
            });
            std::mem::swap(&mut current_tex, &mut scratch_tex);
        };

        if doc.presence.texture != 0.0 {
            push_spatial(
                0,
                (doc.presence.texture.clamp(-100.0, 100.0) / 100.0) as f32,
                (6.0 / clamped_scale).clamp(0.25, 512.0) as f32,
                0.0,
                0.0,
            );
        }
        if doc.presence.clarity != 0.0 {
            push_spatial(
                1,
                (doc.presence.clarity.clamp(-100.0, 100.0) / 100.0) as f32,
                (16.0 / clamped_scale).clamp(0.25, 512.0) as f32,
                0.0,
                0.0,
            );
        }
        if doc.presence.dehaze != 0.0 {
            push_spatial(
                2,
                (doc.presence.dehaze.clamp(-100.0, 100.0) / 100.0) as f32,
                (32.0 / clamped_scale).clamp(0.25, 512.0) as f32,
                0.0,
                0.0,
            );
        }
        if doc.detail.sharpening.sharpening != 0.0 {
            let sh = &doc.detail.sharpening;
            push_spatial(
                3,
                (sh.sharpening.clamp(0.0, 100.0) / 100.0) as f32,
                (sh.sharpen_radius.clamp(0.5, 3.0) / clamped_scale).clamp(0.25, 192.0) as f32,
                (0.5 + sh.sharpen_detail.clamp(0.0, 100.0) / 100.0 * 1.5) as f32,
                (sh.sharpen_masking.clamp(0.0, 100.0) / 100.0) as f32,
            );
        }

        // 10. Pass 3: POST-CROP (Vignette + Grain)
        if has_post_crop {
            let mut ubuf = bank.post_crop.new_uniform_buffer();
            bank.post_crop
                .set_vec2(&mut ubuf, "uImageSize", full_w as f32, full_h as f32);
            bank.post_crop.set_vec2(
                &mut ubuf,
                "uImageOrigin",
                region.x as f32,
                (full_h - region.y - region.height) as f32,
            );
            bank.post_crop
                .set_f32(&mut ubuf, "uVignette", post_crop.vignette as f32);
            bank.post_crop
                .set_f32(&mut ubuf, "uMidpoint", post_crop.vignette_midpoint as f32);
            bank.post_crop
                .set_f32(&mut ubuf, "uRoundness", post_crop.vignette_roundness as f32);
            bank.post_crop
                .set_f32(&mut ubuf, "uFeather", post_crop.vignette_feather as f32);
            bank.post_crop
                .set_f32(&mut ubuf, "uHighlights", post_crop.vignette_highlights as f32);
            bank.post_crop
                .set_f32(&mut ubuf, "uGrain", post_crop.grain as f32);
            bank.post_crop
                .set_f32(&mut ubuf, "uGrainRoughness", post_crop.grain_roughness as f32);
            bank.post_crop
                .set_i32(&mut ubuf, "uRegionHeight", region.height as i32);
            let ur = push_bytes(&mut payload, &ubuf);
            let pc_textures = map_shader_textures(&bank.post_crop, |name| match name {
                "uImage" => current_tex,
                "uGrainCoordinates" => TEX_GRAIN,
                _ => TEX_DUMMY,
            });
            batch.passes.push(Pass {
                shader: SHADER_POST_CROP,
                targets: vec![TEX_POST_CROP],
                textures: pc_textures,
                uniforms: ur,
            });
            current_tex = TEX_POST_CROP;
        }
        let scene_tex = current_tex;

        // 11. Pass 4: ENCODE (Linear -> sRGB into TEX_OUTPUT)
        let enc_ubuf = bank.encode.new_uniform_buffer();
        let enc_ur = push_bytes(&mut payload, &enc_ubuf);
        batch.passes.push(Pass {
            shader: SHADER_ENCODE,
            targets: vec![TEX_OUTPUT],
            textures: vec![scene_tex],
            uniforms: enc_ur,
        });

        // 12. Reads: direct BGRA8 for GPUI or RGBA8 for export, plus optional float taps!
        let read_fmt = match request.pixel_format {
            OutputPixelFormat::Bgra8 => "bgra8",
            OutputPixelFormat::Rgba8 => "rgba8",
        };
        batch.reads.push(Read {
            texture: TEX_OUTPUT,
            format: read_fmt.into(),
            flip_y: true,
        });
        if request.want_tone_input {
            batch.reads.push(Read {
                texture: TEX_TONE_INPUT,
                format: "rgba32f".into(),
                flip_y: false,
            });
        }
        if request.want_scene_headroom {
            batch.reads.push(Read {
                texture: scene_tex,
                format: "rgba32f".into(),
                flip_y: false,
            });
        }

        // Release session lock before GPU execution so other photos can prepare concurrently.
        drop(sessions);

        let raw_output = crate::execute_gpu_batch_sync(batch, &payload)?;
        let pixel_bytes = (region.width as usize) * (region.height as usize) * 4;
        if raw_output.len() < pixel_bytes {
            return Err("Native GPU returned truncated pixel output".into());
        }
        let pixels = raw_output[..pixel_bytes].to_vec();
        let mut cursor = pixel_bytes;
        let float_bytes = (region.width as usize) * (region.height as usize) * 16;

        let tone_input_rgba32f = if request.want_tone_input && cursor + float_bytes <= raw_output.len()
        {
            let slice = &raw_output[cursor..cursor + float_bytes];
            cursor += float_bytes;
            Some(bytes_to_f32_vec(slice))
        } else {
            None
        };
        let headroom = if request.want_scene_headroom && cursor + float_bytes <= raw_output.len() {
            let slice = &raw_output[cursor..cursor + float_bytes];
            analyze_scene_headroom(&bytes_to_f32_vec(slice))
        } else {
            None
        };

        Ok(RenderResult {
            width: region.width,
            height: region.height,
            pixel_format: request.pixel_format,
            pixels,
            used_gpu: true,
            duration_ms: 0.0,
            analysis: None,
            tone_input_rgba32f,
            headroom,
        })
    }
}

fn map_shader_textures(shader: &TranslatedShader, f: impl Fn(&str) -> u32) -> Vec<u32> {
    shader.texture_names.iter().map(|n| f(n.as_str())).collect()
}

fn bytes_to_f32_vec(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn build_pointwise_uniforms(
    shader: &TranslatedShader,
    source: &RenderSource,
    doc: &DevelopDocumentV3,
    geom: &CanonicalGeometry,
    full_w: u32,
    full_h: u32,
    region: RenderRegion,
    use_pyramid: bool,
    active_masks: &[&LocalMaskV3],
) -> Vec<u8> {
    let mut u = shader.new_uniform_buffer();
    let identity_geom = geom.is_identity();
    shader.set_i32(&mut u, "uIdentityGeometry", i32::from(identity_geom));
    shader.set_vec2(
        &mut u,
        "uRegionOrigin",
        region.x as f32,
        (full_h - region.y - region.height) as f32,
    );
    shader.set_vec2(&mut u, "uFullOutputSize", full_w as f32, full_h as f32);

    if identity_geom {
        shader.set_i32(&mut u, "uGeometryValid", 1);
        shader.set_vec2(&mut u, "uLoupeCenter", 0.5, 0.5);
        shader.set_f32(&mut u, "uLoupeZoom", 1.0);
        shader.set_vec4(&mut u, "uUserCrop", [0.0, 0.0, 1.0, 1.0]);
        shader.set_mat3(&mut u, "uUprightInverse", &matrix_for_gpu(&IDENTITY_HOMOGRAPHY));
        shader.set_mat3(&mut u, "uManualInverse", &matrix_for_gpu(&IDENTITY_HOMOGRAPHY));
        shader.set_f32(&mut u, "uUserCos", 1.0);
        shader.set_f32(&mut u, "uUserSin", 0.0);
        shader.set_f32(&mut u, "uUserAspect", 1.0);
        shader.set_i32(&mut u, "uUserQuarterTurns", 0);
        shader.set_i32(&mut u, "uUserFlipX", 0);
        shader.set_i32(&mut u, "uUserFlipY", 0);
        shader.set_f32(&mut u, "uOpticsK1", 0.0);
        shader.set_i32(&mut u, "uExifOrientation", 1);
    } else {
        let crop = resolve_constrained_crop(geom);
        let upright_inv = invert_homography(if geom.upright_enabled {
            &geom.upright_matrix
        } else {
            &IDENTITY_HOMOGRAPHY
        });
        let manual_inv = invert_homography(&geom.manual_perspective);
        let valid = upright_inv.is_some() && manual_inv.is_some();
        let (ow, oh) = oriented_dimensions(source.width, source.height, source.exif_orientation);
        let raw_aspect = if geom.orientation.quarter_turns % 2 == 1 {
            oh as f64 / ow.max(1) as f64
        } else {
            ow as f64 / oh.max(1) as f64
        };
        let user_aspect = raw_aspect.clamp(1.0 / 1000.0, 1000.0);
        let angle =
            (-geom.orientation.fine_angle_degrees).clamp(-180.0, 180.0) * std::f64::consts::PI / 180.0;
        let k1 = if doc.optics.manual_distortion == 0.0 {
            0.0
        } else {
            (doc.optics.manual_distortion / 100.0).clamp(-1.0, 1.0)
        };
        shader.set_i32(&mut u, "uGeometryValid", i32::from(valid));
        shader.set_vec2(&mut u, "uLoupeCenter", 0.5, 0.5);
        shader.set_f32(&mut u, "uLoupeZoom", 1.0);
        shader.set_vec4(
            &mut u,
            "uUserCrop",
            [
                crop.x as f32,
                crop.y as f32,
                crop.width as f32,
                crop.height as f32,
            ],
        );
        shader.set_mat3(
            &mut u,
            "uUprightInverse",
            &matrix_for_gpu(&upright_inv.unwrap_or(IDENTITY_HOMOGRAPHY)),
        );
        shader.set_mat3(
            &mut u,
            "uManualInverse",
            &matrix_for_gpu(&manual_inv.unwrap_or(IDENTITY_HOMOGRAPHY)),
        );
        shader.set_f32(&mut u, "uUserCos", if angle == 0.0 { 1.0 } else { angle.cos() as f32 });
        shader.set_f32(&mut u, "uUserSin", if angle == 0.0 { 0.0 } else { angle.sin() as f32 });
        shader.set_f32(&mut u, "uUserAspect", user_aspect as f32);
        shader.set_i32(&mut u, "uUserQuarterTurns", (geom.orientation.quarter_turns % 4) as i32);
        shader.set_i32(&mut u, "uUserFlipX", i32::from(geom.orientation.flip_horizontal));
        shader.set_i32(&mut u, "uUserFlipY", i32::from(geom.orientation.flip_vertical));
        shader.set_f32(&mut u, "uOpticsK1", k1 as f32);
        shader.set_i32(&mut u, "uExifOrientation", source.exif_orientation as i32);
    }

    if use_pyramid {
        let (cw, ch) = cropped_output_dimensions(geom);
        let red = (cw as f64 / full_w as f64)
            .min(ch as f64 / full_h as f64)
            .max(1.0);
        let max_half = (source.width.max(source.height) / 2).max(1) as f64;
        let levels = max_half.log2().floor() as i32 + 1;
        shader.set_i32(&mut u, "uSourceReductionEnabled", 1);
        shader.set_f32(&mut u, "uSourceReduction", red as f32);
        shader.set_i32(&mut u, "uSourcePyramidLevels", levels);
    }

    shader.set_ivec2(&mut u, "uOutputSize", region.width as i32, region.height as i32);
    shader.set_i32(&mut u, "uTransfer", i32::from(source.color.is_linear));
    shader.set_f32(
        &mut u,
        "uSourceMaximum",
        ((1u32 << source.bits.clamp(8, 16)) - 1) as f32,
    );
    shader.set_vec2(&mut u, "uSourceSize", source.width as f32, source.height as f32);
    shader.set_f32(
        &mut u,
        "uCurvesIdentity",
        if curves_are_identity(&doc.tone.curves) { 1.0 } else { 0.0 },
    );

    let wb = doc.color.white_balance.resolved.gains;
    shader.set_vec3(&mut u, "uWhiteBalance", [wb[0] as f32, wb[1] as f32, wb[2] as f32]);

    // Input profile calibration (camera matrix for linear RAWs or selected DCP matrix)
    let cal = &doc.color.input_profile.calibration;
    let matrix = if matches!(
        doc.color.input_profile.selection,
        super::document::InputProfileSelection::DecoderDefault
    ) {
        source
            .color
            .camera_matrix_to_linear_srgb
            .unwrap_or(cal.matrix_to_linear_srgb)
    } else {
        cal.matrix_to_linear_srgb
    };
    shader.set_vec3(
        &mut u,
        "uChannelScale",
        [
            cal.channel_scale[0] as f32,
            cal.channel_scale[1] as f32,
            cal.channel_scale[2] as f32,
        ],
    );
    shader.set_mat3(&mut u, "uCalibration", &matrix_for_gpu(&matrix));
    shader.set_f32(
        &mut u,
        "uCalibrationExposure",
        2.0_f64.powf(cal.exposure_offset_ev.clamp(-8.0, 8.0)) as f32,
    );

    let b = &doc.tone.basic;
    shader.set_f32(&mut u, "uExposure", b.exposure as f32);
    shader.set_f32(&mut u, "uContrast", b.contrast as f32);
    shader.set_f32(&mut u, "uHighlights", b.highlights as f32);
    shader.set_f32(&mut u, "uShadows", b.shadows as f32);
    shader.set_f32(&mut u, "uWhites", b.whites as f32);
    shader.set_f32(&mut u, "uBlacks", b.blacks as f32);
    shader.set_f32(&mut u, "uVibrance", doc.color.global.vibrance as f32);
    shader.set_f32(&mut u, "uSaturation", doc.color.global.saturation as f32);

    let dn = &doc.detail.noise_reduction;
    shader.set_f32(&mut u, "uDenoiseLuminance", (dn.noise_reduction.clamp(0.0, 100.0) / 100.0) as f32);
    shader.set_f32(&mut u, "uDenoiseDetail", (dn.noise_detail.clamp(0.0, 100.0) / 100.0) as f32);
    shader.set_f32(&mut u, "uDenoiseContrast", dn.noise_contrast.clamp(0.0, 100.0) as f32);
    shader.set_f32(&mut u, "uDenoiseColor", (dn.color_noise_reduction.clamp(0.0, 100.0) / 100.0) as f32);
    shader.set_f32(&mut u, "uDenoiseColorDetail", (dn.color_noise_detail.clamp(0.0, 100.0) / 100.0) as f32);
    shader.set_f32(&mut u, "uDenoiseColorSmoothness", (dn.color_noise_smoothness.clamp(0.0, 100.0) / 100.0) as f32);

    // Local masks
    shader.set_f32(&mut u, "uLocalEnabled", if active_masks.is_empty() { 0.0 } else { 1.0 });
    shader.set_i32(&mut u, "uMaskCount", active_masks.len() as i32);
    if !active_masks.is_empty() {
        let mask_vals = pack_mask_values(active_masks);
        shader.write_f32_slice(&mut u, "uMaskValues", &mask_vals);
    }

    // Point color
    let pc = &doc.color.point_color.adjustments;
    let pc_count = pc.len().min(MAX_POINT_COLOR_SAMPLES);
    shader.set_i32(&mut u, "uPointColorCount", pc_count as i32);
    if pc_count > 0 {
        let mut enabled = [0.0f32; MAX_POINT_COLOR_SAMPLES];
        let mut hue = [0.0f32; MAX_POINT_COLOR_SAMPLES];
        let mut sat = [0.0f32; MAX_POINT_COLOR_SAMPLES];
        let mut lum = [0.0f32; MAX_POINT_COLOR_SAMPLES];
        let mut h_range = [30.0f32; MAX_POINT_COLOR_SAMPLES];
        let mut s_range = [0.35f32; MAX_POINT_COLOR_SAMPLES];
        let mut l_range = [0.35f32; MAX_POINT_COLOR_SAMPLES];
        let mut falloff = [0.5f32; MAX_POINT_COLOR_SAMPLES];
        let mut h_shift = [0.0f32; MAX_POINT_COLOR_SAMPLES];
        let mut s_shift = [0.0f32; MAX_POINT_COLOR_SAMPLES];
        let mut l_shift = [0.0f32; MAX_POINT_COLOR_SAMPLES];
        for (i, a) in pc.iter().take(pc_count).enumerate() {
            enabled[i] = if a.enabled { 1.0 } else { 0.0 };
            hue[i] = a.source_hue_degrees as f32;
            sat[i] = a.source_saturation as f32;
            lum[i] = a.source_luminance as f32;
            h_range[i] = a.hue_range_degrees as f32;
            s_range[i] = a.saturation_range as f32;
            l_range[i] = a.luminance_range as f32;
            falloff[i] = a.falloff as f32;
            h_shift[i] = a.hue_shift_degrees as f32;
            s_shift[i] = a.saturation_shift as f32;
            l_shift[i] = a.luminance_shift as f32;
        }
        shader.write_f32_slice(&mut u, "uPointColorEnabled", &enabled);
        shader.write_f32_slice(&mut u, "uPointColorHue", &hue);
        shader.write_f32_slice(&mut u, "uPointColorSaturation", &sat);
        shader.write_f32_slice(&mut u, "uPointColorLuminance", &lum);
        shader.write_f32_slice(&mut u, "uPointColorHueRange", &h_range);
        shader.write_f32_slice(&mut u, "uPointColorSaturationRange", &s_range);
        shader.write_f32_slice(&mut u, "uPointColorLuminanceRange", &l_range);
        shader.write_f32_slice(&mut u, "uPointColorFalloff", &falloff);
        shader.write_f32_slice(&mut u, "uPointColorHueShift", &h_shift);
        shader.write_f32_slice(&mut u, "uPointColorSaturationShift", &s_shift);
        shader.write_f32_slice(&mut u, "uPointColorLuminanceShift", &l_shift);
    }

    // HSL Mixer
    let mixer_enabled = !doc.color.mixer.is_neutral();
    shader.set_f32(&mut u, "uMixerEnabled", if mixer_enabled { 1.0 } else { 0.0 });
    if mixer_enabled {
        let bands = doc.color.mixer.bands();
        let mh: Vec<f32> = bands.iter().map(|b| b.hue as f32).collect();
        let ms: Vec<f32> = bands.iter().map(|b| b.saturation as f32).collect();
        let ml: Vec<f32> = bands.iter().map(|b| b.luminance as f32).collect();
        shader.write_f32_slice(&mut u, "uMixerHue", &mh);
        shader.write_f32_slice(&mut u, "uMixerSaturation", &ms);
        shader.write_f32_slice(&mut u, "uMixerLuminance", &ml);
    }

    // Monochrome
    shader.set_f32(
        &mut u,
        "uMonochromeEnabled",
        if doc.color.monochrome.enabled { 1.0 } else { 0.0 },
    );
    if doc.color.monochrome.enabled {
        let mm: Vec<f32> = doc
            .color
            .monochrome
            .mixer
            .as_array()
            .iter()
            .map(|&v| v as f32)
            .collect();
        shader.write_f32_slice(&mut u, "uMonochromeMixer", &mm);
    }

    // Color Grading
    let g = &doc.color.grading;
    shader.set_f32(&mut u, "uGradingShadowsHue", g.shadows.hue_degrees as f32);
    shader.set_f32(&mut u, "uGradingShadowsSaturation", g.shadows.saturation as f32);
    shader.set_f32(&mut u, "uGradingShadowsLuminance", g.shadows.luminance as f32);
    shader.set_f32(&mut u, "uGradingMidtonesHue", g.midtones.hue_degrees as f32);
    shader.set_f32(&mut u, "uGradingMidtonesSaturation", g.midtones.saturation as f32);
    shader.set_f32(&mut u, "uGradingMidtonesLuminance", g.midtones.luminance as f32);
    shader.set_f32(&mut u, "uGradingHighlightsHue", g.highlights.hue_degrees as f32);
    shader.set_f32(&mut u, "uGradingHighlightsSaturation", g.highlights.saturation as f32);
    shader.set_f32(&mut u, "uGradingHighlightsLuminance", g.highlights.luminance as f32);
    shader.set_f32(&mut u, "uGradingBalance", g.balance as f32);
    shader.set_f32(&mut u, "uGradingBlending", g.blending as f32);

    u
}

fn expand_region(core: RenderRegion, full_w: u32, full_h: u32, halo: u32) -> RenderRegion {
    let x = core.x.saturating_sub(halo);
    let y = core.y.saturating_sub(halo);
    let right = (core.x + core.width + halo).min(full_w);
    let bottom = (core.y + core.height + halo).min(full_h);
    RenderRegion {
        x,
        y,
        width: right.saturating_sub(x).max(1),
        height: bottom.saturating_sub(y).max(1),
    }
}

fn copy_core_pixels(
    dst: &mut [u8],
    src: &[u8],
    rendered: RenderRegion,
    core: RenderRegion,
    dst_width: u32,
    dst_x: u32,
    dst_y: u32,
) {
    let sx = (core.x - rendered.x) as usize;
    let sy = (core.y - rendered.y) as usize;
    let row_bytes = (core.width as usize) * 4;
    for y in 0..core.height as usize {
        let s_off = ((sy + y) * (rendered.width as usize) + sx) * 4;
        let d_off = (((dst_y as usize) + y) * (dst_width as usize) + (dst_x as usize)) * 4;
        if s_off + row_bytes <= src.len() && d_off + row_bytes <= dst.len() {
            dst[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
        }
    }
}

// ---------------------------------------------------------------------------
// Rayon-parallel CPU fallback renderer (handles Cleanup, Defringe, Range Masks,
// non-identity Denoise, and headless/no-GPU environments)
// ---------------------------------------------------------------------------

fn decode_srgb(v: f32) -> f32 {
    let b = v.clamp(0.0, 1.0);
    if b <= 0.04045 {
        b / 12.92
    } else {
        ((b + 0.055) / 1.055).powf(2.4)
    }
}

fn encode_srgb(v: f32) -> f32 {
    let b = v.clamp(0.0, 1.0);
    if b <= 0.0031308 {
        b * 12.92
    } else {
        1.055 * b.powf(1.0 / 2.4) - 0.055
    }
}

fn luma(c: [f32; 3]) -> f32 {
    c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722
}

fn smoothstep_f32(min: f32, max: f32, v: f32) -> f32 {
    if min == max {
        return if v < min { 0.0 } else { 1.0 };
    }
    let t = ((v - min) / (max - min)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sample_raw_bilinear(raw: &RawSource, u: f64, v: f64, is_linear: bool, max_val: f32) -> [f32; 3] {
    let w = raw.width as usize;
    let h = raw.height as usize;
    let fx = (u * w as f64 - 0.5).clamp(0.0, (w - 1) as f64);
    let fy = (v * h as f64 - 0.5).clamp(0.0, (h - 1) as f64);
    let lx = fx.floor() as usize;
    let ly = fy.floor() as usize;
    let hx = (lx + 1).min(w - 1);
    let hy = (ly + 1).min(h - 1);
    let tx = (fx - lx as f64) as f32;
    let ty = (fy - ly as f64) as f32;

    let fetch = |x: usize, y: usize| -> [f32; 3] {
        let idx = y * w + x;
        let mut rgb = match raw.format {
            NativeSourceFormat::Rgb16 => {
                let off = idx * 6;
                let r = u16::from_le_bytes([raw.data[off], raw.data[off + 1]]) as f32 / max_val;
                let g = u16::from_le_bytes([raw.data[off + 2], raw.data[off + 3]]) as f32 / max_val;
                let b = u16::from_le_bytes([raw.data[off + 4], raw.data[off + 5]]) as f32 / max_val;
                [r, g, b]
            }
            NativeSourceFormat::Rgb8 => {
                let off = idx * 3;
                [
                    raw.data[off] as f32 / 255.0,
                    raw.data[off + 1] as f32 / 255.0,
                    raw.data[off + 2] as f32 / 255.0,
                ]
            }
            NativeSourceFormat::Rgba8 => {
                let off = idx * 4;
                [
                    raw.data[off] as f32 / 255.0,
                    raw.data[off + 1] as f32 / 255.0,
                    raw.data[off + 2] as f32 / 255.0,
                ]
            }
        };
        if !is_linear {
            rgb = [decode_srgb(rgb[0]), decode_srgb(rgb[1]), decode_srgb(rgb[2])];
        }
        rgb
    };

    let c00 = fetch(lx, ly);
    let c10 = fetch(hx, ly);
    let c01 = fetch(lx, hy);
    let c11 = fetch(hx, hy);
    let mut out = [0.0f32; 3];
    for i in 0..3 {
        let top = c00[i] + (c10[i] - c00[i]) * tx;
        let bot = c01[i] + (c11[i] - c01[i]) * tx;
        out[i] = top + (bot - top) * ty;
    }
    out
}

fn rotated_ellipse_dist(pt: GeometryPoint, e: &CleanupEllipse) -> (f64, f64, f64) {
    let angle = e.rotation_degrees * std::f64::consts::PI / 180.0;
    let cos = angle.cos();
    let sin = angle.sin();
    let dx = pt.x - e.center.x;
    let dy = pt.y - e.center.y;
    let x = (cos * dx + sin * dy) / e.radius_x.max(1e-5);
    let y = (-sin * dx + cos * dy) / e.radius_y.max(1e-5);
    (x, y, x.hypot(y))
}

fn render_cpu(
    source: &RenderSource,
    doc: &DevelopDocumentV3,
    geom: &CanonicalGeometry,
    request: &RenderRequest,
    core: RenderRegion,
    mattes: &HashMap<String, MaskRasterMatte>,
) -> Result<RenderResult, String> {
    let raw = source
        .resolve_raw()
        .ok_or("CPU fallback: source pixels unavailable")?;
    let full_w = request.output_width.max(1);
    let full_h = request.output_height.max(1);
    let crop = resolve_constrained_crop(geom);
    let max_val = ((1u32 << source.bits.clamp(8, 16)) - 1) as f32;
    let wb = doc.color.white_balance.resolved.gains;
    let cal = &doc.color.input_profile.calibration;
    let mat = if matches!(
        doc.color.input_profile.selection,
        super::document::InputProfileSelection::DecoderDefault
    ) {
        source
            .color
            .camera_matrix_to_linear_srgb
            .unwrap_or(cal.matrix_to_linear_srgb)
    } else {
        cal.matrix_to_linear_srgb
    };
    let cal_exp = 2.0_f64.powf(cal.exposure_offset_ev.clamp(-8.0, 8.0)) as f32;
    let curve_id = curves_are_identity(&doc.tone.curves);
    let curve_lut = if curve_id {
        Vec::new()
    } else {
        create_curve_lut(&doc.tone.curves)
    };
    let active_masks: Vec<&LocalMaskV3> = doc
        .local
        .masks
        .iter()
        .filter(|m| m.enabled && !local_adjustments_are_neutral(&m.adjustments))
        .collect();
    let active_cleanups: Vec<&CleanupComponent> = doc
        .cleanup
        .components
        .iter()
        .filter(|c| c.enabled())
        .collect();
    let is_bgra = matches!(request.pixel_format, OutputPixelFormat::Bgra8);

    let w = core.width as usize;
    let h = core.height as usize;
    let mut pixels = vec![0u8; w * h * 4];
    let mut tone_buf = if request.want_tone_input {
        vec![0.0f32; w * h * 4]
    } else {
        Vec::new()
    };

    let sample_linear = |nx: f64, ny: f64| -> Option<[f32; 3]> {
        let (pt, inside) = if geom.is_identity() {
            (GeometryPoint { x: nx, y: ny }, true)
        } else {
            map_output_to_stored(GeometryPoint { x: nx, y: 1.0 - ny }, geom, crop)?
        };
        if !inside {
            return None;
        }
        // RawSource is top-down; GPU flips Y so stored y = 1.0 - pt.y when non-identity.
        let sy = if geom.is_identity() { ny } else { 1.0 - pt.y };
        let c = sample_raw_bilinear(&raw, pt.x, sy, source.color.is_linear, max_val);
        let b = [
            c[0] * wb[0] as f32 * cal.channel_scale[0] as f32,
            c[1] * wb[1] as f32 * cal.channel_scale[1] as f32,
            c[2] * wb[2] as f32 * cal.channel_scale[2] as f32,
        ];
        Some([
            ((mat[0] as f32 * b[0] + mat[1] as f32 * b[1] + mat[2] as f32 * b[2]) * cal_exp)
                .clamp(-16.0, 16.0),
            ((mat[3] as f32 * b[0] + mat[4] as f32 * b[1] + mat[5] as f32 * b[2]) * cal_exp)
                .clamp(-16.0, 16.0),
            ((mat[6] as f32 * b[0] + mat[7] as f32 * b[1] + mat[8] as f32 * b[2]) * cal_exp)
                .clamp(-16.0, 16.0),
        ])
    };

    let process_row = |(ry, row): (usize, &mut [u8])| {
        let ny = (core.y as f64 + ry as f64 + 0.5) / full_h as f64;
        for rx in 0..w {
            let nx = (core.x as f64 + rx as f64 + 0.5) / full_w as f64;
            let Some(mut c) = sample_linear(nx, ny) else {
                let off = rx * 4;
                row[off..off + 4].copy_from_slice(&[0, 0, 0, 255]);
                continue;
            };

            // Manual cleanup (clone / heal / remove / red-eye)
            for comp in &active_cleanups {
                match comp {
                    CleanupComponent::Repair {
                        target,
                        source: RepairSource::Sampled { region: src_reg },
                        feather,
                        opacity,
                        ..
                    } => {
                        let pt = GeometryPoint { x: nx, y: 1.0 - ny };
                        let (lx, ly, dist) = rotated_ellipse_dist(pt, target);
                        if dist <= 1.0 {
                            let cov = ((1.0
                                - smoothstep_f32((1.0 - *feather) as f32, 1.0, dist as f32))
                                * (*opacity as f32))
                                .clamp(0.0, 1.0);
                            if cov > 0.0 {
                                let ang = src_reg.rotation_degrees * std::f64::consts::PI / 180.0;
                                let sx = src_reg.center.x
                                    + ang.cos() * (lx * src_reg.radius_x)
                                    - ang.sin() * (ly * src_reg.radius_y);
                                let sy = src_reg.center.y
                                    + ang.sin() * (lx * src_reg.radius_x)
                                    + ang.cos() * (ly * src_reg.radius_y);
                                if let Some(sc) = sample_linear(sx, 1.0 - sy) {
                                    for ch in 0..3 {
                                        c[ch] = c[ch] + (sc[ch] - c[ch]) * cov;
                                    }
                                }
                            }
                        }
                    }
                    CleanupComponent::RedEye {
                        bounds,
                        pupil_radius,
                        amount,
                        catchlight_protection,
                        ..
                    } => {
                        let pt = GeometryPoint { x: nx, y: 1.0 - ny };
                        let (_, _, dist) = rotated_ellipse_dist(pt, bounds);
                        let p = pupil_radius.clamp(0.001, 1.0) as f32;
                        let edge = 1.0 - smoothstep_f32(p * 0.8, p, dist as f32);
                        if edge > 0.0 && *amount > 0.0 {
                            let gb = (c[1] + c[2]) * 0.5;
                            let dom = (c[0] - c[1].max(c[2])).max(0.0);
                            let redness = smoothstep_f32(0.01, 0.35, dom);
                            let cl = smoothstep_f32(0.65, 1.0, luma(c).clamp(0.0, 1.0))
                                * (*catchlight_protection as f32);
                            let amt = edge * redness * (*amount as f32) * (1.0 - cl);
                            c[0] += (gb - c[0]) * amt;
                        }
                    }
                    _ => {}
                }
            }

            // Basic Tone
            let b = &doc.tone.basic;
            let gain = 2.0_f32.powf((b.exposure as f32).clamp(-10.0, 10.0));
            c = [c[0] * gain, c[1] * gain, c[2] * gain];
            let sl = luma(c);
            let shared = smoothstep_f32(0.7, 0.0, sl) * b.shadows as f32 * 0.0015
                + smoothstep_f32(0.35, 1.0, sl) * b.highlights as f32 * 0.0012
                + smoothstep_f32(0.72, 1.0, sl) * b.whites as f32 * 0.0012
                + smoothstep_f32(0.25, 0.0, sl) * b.blacks as f32 * 0.0012;
            let contrast = 1.0 + (b.contrast as f32).clamp(-100.0, 100.0) * 0.0035;
            for ch in 0..3 {
                c[ch] = (c[ch] + shared - 0.5) * contrast + 0.5;
            }
            if doc.color.global.saturation != 0.0 {
                let gray = luma(c);
                let s = (1.0 + doc.color.global.saturation as f32 / 100.0).max(0.0);
                for ch in 0..3 {
                    c[ch] = gray + (c[ch] - gray) * s;
                }
            }
            if doc.color.global.vibrance != 0.0 {
                let gray = luma(c);
                let sat = (c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])).clamp(0.0, 1.0);
                let s = (1.0 + doc.color.global.vibrance as f32 / 100.0 * (1.0 - sat)).max(0.0);
                for ch in 0..3 {
                    c[ch] = gray + (c[ch] - gray) * s;
                }
            }

            // Curves
            if !curve_id {
                let sample_lut = |val: f32, ch: usize| -> f32 {
                    let pos = val.clamp(0.0, 1.0) * (CURVE_LUT_SIZE - 1) as f32;
                    let lo = pos.floor() as usize;
                    let hi = (lo + 1).min(CURVE_LUT_SIZE - 1);
                    let f = pos - lo as f32;
                    let a = curve_lut[lo * 4 + ch];
                    let b = curve_lut[hi * 4 + ch];
                    a + (b - a) * f
                };
                let m = [
                    sample_lut(c[0], 0),
                    sample_lut(c[1], 0),
                    sample_lut(c[2], 0),
                ];
                c = [sample_lut(m[0], 1), sample_lut(m[1], 2), sample_lut(m[2], 3)];
            }

            // Defringe (optics)
            if doc.optics.defringe.amount > 0.0 {
                let neutral = (c[0] + c[2]) * 0.5;
                let amt = (doc.optics.defringe.amount as f32 / 100.0).clamp(0.0, 1.0);
                let fringe = ((c[0] - c[1]).max(0.0) + (c[2] - c[1]).max(0.0)).clamp(0.0, 1.0);
                c[0] += (neutral - c[0]) * amt * fringe;
                c[2] += (neutral - c[2]) * amt * fringe;
            }

            // Monochrome
            if doc.color.monochrome.enabled {
                let g = luma(c).clamp(0.0, 1.0);
                c = [g, g, g];
            }

            // Local masks (including Luminance/Color Range with pixel analysis!)
            if !active_masks.is_empty() {
                let pt = GeometryPoint { x: nx, y: 1.0 - ny };
                let analysis = MaskPixelAnalysis {
                    color: [c[0] as f64, c[1] as f64, c[2] as f64],
                    edge: 0.0,
                };
                let mut exp = 0.0f32;
                let mut con = 0.0f32;
                let mut sat = 0.0f32;
                for mask in &active_masks {
                    let cov = evaluate_mask(mask, pt, full_w, full_h, mattes, Some(analysis)) as f32;
                    if cov > 0.0 {
                        exp += mask.adjustments.basic.exposure as f32 * cov;
                        con += mask.adjustments.basic.contrast as f32 * cov;
                        sat += mask.adjustments.basic.saturation as f32 * cov;
                    }
                }
                if exp != 0.0 {
                    let g = 2.0_f32.powf(exp.clamp(-5.0, 5.0));
                    c = [c[0] * g, c[1] * g, c[2] * g];
                }
                if con != 0.0 {
                    let cf = 1.0 + con.clamp(-100.0, 100.0) * 0.0035;
                    for ch in 0..3 {
                        c[ch] = (c[ch] - 0.5) * cf + 0.5;
                    }
                }
                if sat != 0.0 {
                    let gray = luma(c);
                    let sf = (1.0 + sat.clamp(-100.0, 100.0) / 100.0).max(0.0);
                    for ch in 0..3 {
                        c[ch] = gray + (c[ch] - gray) * sf;
                    }
                }
            }

            let r = (encode_srgb(c[0]) * 255.0).round() as u8;
            let g = (encode_srgb(c[1]) * 255.0).round() as u8;
            let b = (encode_srgb(c[2]) * 255.0).round() as u8;
            let off = rx * 4;
            if is_bgra {
                row[off] = b;
                row[off + 1] = g;
                row[off + 2] = r;
                row[off + 3] = 255;
            } else {
                row[off] = r;
                row[off + 1] = g;
                row[off + 2] = b;
                row[off + 3] = 255;
            }
        }
    };

    if w * h >= 16_384
        && let Some(pool) = crate::compute::pool()
    {
        pool.install(|| {
            pixels
                .par_chunks_mut(w * 4)
                .enumerate()
                .for_each(process_row);
        });
    } else {
        pixels
            .chunks_mut(w * 4)
            .enumerate()
            .for_each(process_row);
    }

    if request.want_tone_input {
        for (i, px) in pixels.chunks_exact(4).enumerate() {
            let (r, g, b) = if is_bgra {
                (px[2], px[1], px[0])
            } else {
                (px[0], px[1], px[2])
            };
            tone_buf[i * 4] = decode_srgb(r as f32 / 255.0);
            tone_buf[i * 4 + 1] = decode_srgb(g as f32 / 255.0);
            tone_buf[i * 4 + 2] = decode_srgb(b as f32 / 255.0);
            tone_buf[i * 4 + 3] = 1.0;
        }
    }

    let analysis = if request.compute_histogram {
        Some(if is_bgra {
            analyze_display_bgra8(&pixels, core.width, core.height, request.sampled_histogram)
        } else {
            analyze_display_rgba8(&pixels, core.width, core.height, request.sampled_histogram)
        })
    } else {
        None
    };

    Ok(RenderResult {
        width: core.width,
        height: core.height,
        pixel_format: request.pixel_format,
        pixels,
        used_gpu: false,
        duration_ms: 0.0,
        analysis,
        tone_input_rgba32f: if request.want_tone_input {
            Some(tone_buf)
        } else {
            None
        },
        headroom: None,
    })
}
