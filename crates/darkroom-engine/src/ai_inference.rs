use std::path::Path;

use image::imageops::FilterType;
use image::{GrayImage, ImageEncoder, Luma};
use sha2::{Digest, Sha256};
use tract_onnx::prelude::*;

use crate::v3::MaskRasterMatte;
use crate::{Backend, NativeSourceFormat, RawSource};

const IMAGENET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const IMAGENET_STD: [f32; 3] = [0.229, 0.224, 0.225];
const MAX_INFERENCE_EDGE: u32 = 2048;

#[derive(Clone, Debug)]
pub struct AiMatteOutput {
    pub asset_id: String,
    pub sha256: String,
    pub width: u32,
    pub height: u32,
    pub png_bytes: Vec<u8>,
    pub matte: MaskRasterMatte,
}

fn prepare_rgb8(source: &RawSource) -> (u32, u32, Vec<u8>) {
    let w = source.width.max(1);
    let h = source.height.max(1);
    let mut rgb = vec![0u8; (w as usize) * (h as usize) * 3];
    match source.format {
        NativeSourceFormat::Rgb8 => rgb.copy_from_slice(&source.data),
        NativeSourceFormat::Rgba8 => {
            for (src, dst) in source.data.chunks_exact(4).zip(rgb.chunks_exact_mut(3)) {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[2];
            }
        }
        NativeSourceFormat::Rgb16 => {
            for (src, dst) in source.data.chunks_exact(6).zip(rgb.chunks_exact_mut(3)) {
                dst[0] = (u16::from_le_bytes([src[0], src[1]]) >> 8) as u8;
                dst[1] = (u16::from_le_bytes([src[2], src[3]]) >> 8) as u8;
                dst[2] = (u16::from_le_bytes([src[4], src[5]]) >> 8) as u8;
            }
        }
    }
    let long = w.max(h);
    if long <= MAX_INFERENCE_EDGE {
        return (w, h, rgb);
    }
    let scale = MAX_INFERENCE_EDGE as f64 / long as f64;
    let tw = ((w as f64 * scale).round() as u32).max(1);
    let th = ((h as f64 * scale).round() as u32).max(1);
    let img = image::RgbImage::from_raw(w, h, rgb).expect("valid rgb buffer");
    let resized = image::imageops::resize(&img, tw, th, FilterType::Triangle);
    (tw, th, resized.into_raw())
}

fn build_input_tensor(rgb: &[u8], w: u32, h: u32, target: usize) -> Tensor {
    let img = image::RgbImage::from_raw(w, h, rgb.to_vec()).expect("valid rgb buffer");
    let resized = image::imageops::resize(&img, target as u32, target as u32, FilterType::Triangle);
    let raw = resized.as_raw();
    let plane = target * target;
    let mut data = vec![0.0f32; 3 * plane];
    for i in 0..plane {
        let r = raw[i * 3] as f32 / 255.0;
        let g = raw[i * 3 + 1] as f32 / 255.0;
        let b = raw[i * 3 + 2] as f32 / 255.0;
        data[i] = (r - IMAGENET_MEAN[0]) / IMAGENET_STD[0];
        data[plane + i] = (g - IMAGENET_MEAN[1]) / IMAGENET_STD[1];
        data[2 * plane + i] = (b - IMAGENET_MEAN[2]) / IMAGENET_STD[2];
    }
    tract_ndarray::Array4::from_shape_vec((1, 3, target, target), data)
        .expect("tensor shape")
        .into()
}

pub fn run_ai_mask_inference(
    backend: &Backend,
    selector: &str,
    source: &RawSource,
) -> Result<AiMatteOutput, String> {
    let model_path = crate::native::verified_model_path(&backend.native.app_data, selector)?;
    run_onnx_matte(selector, &model_path, source)
}

fn run_onnx_matte(
    selector: &str,
    model_path: &Path,
    source: &RawSource,
) -> Result<AiMatteOutput, String> {
    let input_size: usize = if selector == "sky" { 384 } else { 512 };
    let (prep_w, prep_h, rgb) = prepare_rgb8(source);
    let input = build_input_tensor(&rgb, prep_w, prep_h, input_size);

    let model = tract_onnx::onnx()
        .model_for_path(model_path)
        .map_err(|e| format!("Could not load ONNX model: {e}"))?
        .with_input_fact(
            0,
            InferenceFact::dt_shape(f32::datum_type(), tvec![1, 3, input_size, input_size]),
        )
        .map_err(|e| format!("Could not configure ONNX input shape: {e}"))?
        .into_optimized()
        .map_err(|e| format!("Could not optimize ONNX model: {e}"))?
        .into_runnable()
        .map_err(|e| format!("Could not build ONNX runnable: {e}"))?;

    let outputs = model
        .run(tvec!(input.into()))
        .map_err(|e| format!("ONNX inference failed: {e}"))?;
    let out_tensor = outputs[0]
        .to_plain_array_view::<f32>()
        .map_err(|e| format!("Unexpected ONNX output tensor type: {e}"))?;
    let shape = out_tensor.shape();
    let (out_h, out_w) = if shape.len() >= 4 {
        (shape[2], shape[3])
    } else if shape.len() == 3 {
        (shape[1], shape[2])
    } else {
        (input_size, input_size)
    };

    let mut small = GrayImage::new(out_w as u32, out_h as u32);
    if selector == "sky" && shape.len() >= 4 && shape[1] >= 2 {
        let classes = shape[1];
        let slice = out_tensor.as_slice().ok_or("Non-contiguous ONNX output")?;
        let plane = out_h * out_w;
        for y in 0..out_h {
            for x in 0..out_w {
                let idx = y * out_w + x;
                let mut best_c = 0usize;
                let mut best_v = f32::NEG_INFINITY;
                for c in 0..classes {
                    let v = slice[c * plane + idx];
                    if v > best_v {
                        best_v = v;
                        best_c = c;
                    }
                }
                small.put_pixel(x as u32, y as u32, Luma([if best_c == 1 { 255 } else { 0 }]));
            }
        }
    } else {
        let slice = out_tensor.as_slice().ok_or("Non-contiguous ONNX output")?;
        for y in 0..out_h {
            for x in 0..out_w {
                let logit: f32 = slice[y * out_w + x];
                let prob: f32 = 1.0 / (1.0 + (-logit).exp());
                small.put_pixel(
                    x as u32,
                    y as u32,
                    Luma([(prob.clamp(0.0, 1.0) * 255.0).round() as u8]),
                );
            }
        }
    }

    let resized = image::imageops::resize(&small, prep_w, prep_h, FilterType::Triangle);
    let pixels = resized.into_raw();
    let mut png_bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(&pixels, prep_w, prep_h, image::ExtendedColorType::L8)
        .map_err(|e| format!("Failed to encode AI matte PNG: {e}"))?;

    let digest = Sha256::digest(&png_bytes);
    let mut sha = String::with_capacity(64);
    for b in digest {
        sha.push_str(&format!("{b:02x}"));
    }

    Ok(AiMatteOutput {
        asset_id: sha.clone(),
        sha256: sha,
        width: prep_w,
        height: prep_h,
        png_bytes,
        matte: MaskRasterMatte {
            width: prep_w,
            height: prep_h,
            pixels,
        },
    })
}
