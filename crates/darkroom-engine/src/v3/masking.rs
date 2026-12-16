use std::collections::HashMap;

use rayon::prelude::*;

use super::document::{
    BrushAutoMask, BrushStroke, LocalAdjustmentValues, LocalMaskV3, MaskExpression, MaskSource,
};
use super::geometry::GeometryPoint;

#[derive(Clone, Debug)]
pub struct MaskRasterMatte {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
pub struct MaskPixelAnalysis {
    pub color: [f64; 3],
    pub edge: f64,
}

pub fn local_adjustments_are_neutral(values: &LocalAdjustmentValues) -> bool {
    let b = &values.basic;
    b.exposure == 0.0
        && b.contrast == 0.0
        && b.highlights == 0.0
        && b.shadows == 0.0
        && b.whites == 0.0
        && b.blacks == 0.0
        && b.temperature == 0.0
        && b.tint == 0.0
        && b.vibrance == 0.0
        && b.saturation == 0.0
        && values.texture == 0.0
        && values.clarity == 0.0
        && values.sharpness == 0.0
        && values.noise == 0.0
        && values.moire == 0.0
        && values.defringe == 0.0
        && values.colorize.amount == 0.0
}

pub fn mask_expression_uses_cpu_analysis(expr: &MaskExpression) -> bool {
    match expr {
        MaskExpression::Source { enabled, source, .. } => {
            if !*enabled {
                return false;
            }
            match source {
                MaskSource::LuminanceRange { .. } | MaskSource::ColorRange { .. } => true,
                MaskSource::Brush { auto_mask, .. } => {
                    !matches!(auto_mask, BrushAutoMask::Off)
                }
                _ => false,
            }
        }
        MaskExpression::Combine { left, right, .. } => {
            mask_expression_uses_cpu_analysis(left) || mask_expression_uses_cpu_analysis(right)
        }
        MaskExpression::Invert { child, .. } => mask_expression_uses_cpu_analysis(child),
    }
}

fn clamp01(v: f64) -> f64 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

fn smoothstep(min: f64, max: f64, value: f64) -> f64 {
    if min == max {
        return if value < min { 0.0 } else { 1.0 };
    }
    let t = clamp01((value - min) / (max - min));
    t * t * (3.0 - 2.0 * t)
}

fn source_over(dst: f64, src: f64) -> f64 {
    src + dst * (1.0 - src)
}

fn point_segment_distance(px: f64, py: f64, sx: f64, sy: f64, ex: f64, ey: f64) -> f64 {
    let dx = ex - sx;
    let dy = ey - sy;
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq <= f64::EPSILON {
        0.0
    } else {
        (((px - sx) * dx + (py - sy) * dy) / len_sq).clamp(0.0, 1.0)
    };
    (px - (sx + dx * t)).hypot(py - (sy + dy * t))
}

fn stroke_coverage(stroke: &BrushStroke, pt: GeometryPoint, width: u32, height: u32) -> f64 {
    if stroke.points.is_empty() {
        return 0.0;
    }
    let w = (width.saturating_sub(1)).max(1) as f64;
    let h = (height.saturating_sub(1)).max(1) as f64;
    let x = pt.x * w;
    let y = pt.y * h;
    let radius = (stroke.size * (width.max(height) as f64) * 0.5).max(0.5);
    let mut dist = f64::INFINITY;
    for i in 0..stroke.points.len() {
        let prev = stroke.points[i.saturating_sub(1)];
        let curr = stroke.points[i];
        let d = point_segment_distance(x, y, prev.x * w, prev.y * h, curr.x * w, curr.y * h);
        if d < dist {
            dist = d;
        }
    }
    let inner = radius * (1.0 - clamp01(stroke.feather));
    let falloff = if dist <= inner {
        1.0
    } else {
        1.0 - smoothstep(inner, radius, dist)
    };
    clamp01(falloff * stroke.flow * stroke.density)
}

fn sample_raster(matte: &MaskRasterMatte, pt: GeometryPoint) -> f64 {
    if matte.width == 0 || matte.height == 0 || matte.pixels.is_empty() {
        return 0.0;
    }
    let x = clamp01(pt.x) * (matte.width - 1) as f64;
    let y = (1.0 - clamp01(pt.y)) * (matte.height - 1) as f64;
    let lx = x.floor() as usize;
    let ly = y.floor() as usize;
    let hx = (lx + 1).min(matte.width as usize - 1);
    let hy = (ly + 1).min(matte.height as usize - 1);
    let wx = x - lx as f64;
    let wy = y - ly as f64;
    let w = matte.width as usize;
    let p00 = *matte.pixels.get(ly * w + lx).unwrap_or(&0) as f64;
    let p10 = *matte.pixels.get(ly * w + hx).unwrap_or(&0) as f64;
    let p01 = *matte.pixels.get(hy * w + lx).unwrap_or(&0) as f64;
    let p11 = *matte.pixels.get(hy * w + hx).unwrap_or(&0) as f64;
    let top = p00 * (1.0 - wx) + p10 * wx;
    let bottom = p01 * (1.0 - wx) + p11 * wx;
    (top * (1.0 - wy) + bottom * wy) / 255.0
}

fn range_coverage(value: f64, minimum: f64, maximum: f64, feather: f64) -> f64 {
    if minimum > maximum {
        return 0.0;
    }
    let edge = feather.max(0.0001);
    smoothstep(minimum - edge, minimum, value) * (1.0 - smoothstep(maximum, maximum + edge, value))
}

fn evaluate_source(
    source: &MaskSource,
    pt: GeometryPoint,
    width: u32,
    height: u32,
    mattes: &HashMap<String, MaskRasterMatte>,
    analysis: Option<MaskPixelAnalysis>,
) -> f64 {
    match source {
        MaskSource::Brush { strokes, auto_mask } => {
            let mut cov = 0.0;
            for stroke in strokes {
                cov = source_over(cov, stroke_coverage(stroke, pt, width, height));
            }
            match auto_mask {
                BrushAutoMask::Off => cov,
                BrushAutoMask::AutoMaskPrototypeV1 {
                    samples, radius, ..
                } => {
                    let Some(a) = analysis else {
                        return 0.0;
                    };
                    let dist = if samples.is_empty() {
                        0.0
                    } else {
                        samples
                            .iter()
                            .map(|s| {
                                let dr = s[0] - a.color[0];
                                let dg = s[1] - a.color[1];
                                let db = s[2] - a.color[2];
                                (dr * dr + dg * dg + db * db).sqrt()
                            })
                            .fold(f64::INFINITY, f64::min)
                    };
                    cov * clamp01(1.0 - dist / radius.max(1e-4)) * clamp01(1.0 - a.edge)
                }
            }
        }
        MaskSource::LinearGradient { start, end } => {
            let w = (width.saturating_sub(1)).max(1) as f64;
            let h = (height.saturating_sub(1)).max(1) as f64;
            let dx = (end.x - start.x) * w;
            let dy = (end.y - start.y) * h;
            let len_sq = dx * dx + dy * dy;
            if len_sq <= f64::EPSILON {
                return 0.0;
            }
            let proj = ((pt.x * w - start.x * w) * dx + (pt.y * h - start.y * h) * dy) / len_sq;
            1.0 - smoothstep(0.0, 1.0, proj)
        }
        MaskSource::RadialGradient {
            center,
            radius_x,
            radius_y,
            rotation,
            feather,
        } => {
            let angle = rotation * std::f64::consts::PI / 180.0;
            let cos = angle.cos();
            let sin = angle.sin();
            let dx = pt.x - center.x;
            let dy = pt.y - center.y;
            let x = (cos * dx + sin * dy) / radius_x.max(1e-4);
            let y = (-sin * dx + cos * dy) / radius_y.max(1e-4);
            1.0 - smoothstep(1.0 - clamp01(*feather), 1.0, x.hypot(y))
        }
        MaskSource::LuminanceRange {
            minimum,
            maximum,
            feather,
            ..
        } => {
            let Some(a) = analysis else {
                return 0.0;
            };
            let luma = a.color[0] * 0.2126 + a.color[1] * 0.7152 + a.color[2] * 0.0722;
            range_coverage(luma, *minimum, *maximum, *feather)
        }
        MaskSource::ColorRange {
            samples,
            tolerance,
            feather,
            ..
        } => {
            let Some(a) = analysis else {
                return 0.0;
            };
            let dist = samples
                .iter()
                .map(|s| {
                    let dr = s[0] - a.color[0];
                    let dg = s[1] - a.color[1];
                    let db = s[2] - a.color[2];
                    (dr * dr + dg * dg + db * db).sqrt()
                })
                .fold(f64::INFINITY, f64::min);
            range_coverage(dist, 0.0, *tolerance, *feather)
        }
        MaskSource::DepthRange {
            asset,
            minimum,
            maximum,
            feather,
            ..
        } => {
            let Some(matte) = mattes.get(&asset.asset_id) else {
                return 0.0;
            };
            range_coverage(sample_raster(matte, pt), *minimum, *maximum, *feather)
        }
        MaskSource::AiMatte {
            asset, threshold, ..
        } => {
            let Some(matte) = mattes.get(&asset.asset_id) else {
                return 0.0;
            };
            let v = sample_raster(matte, pt);
            if v < *threshold { 0.0 } else { v }
        }
    }
}

pub fn evaluate_mask_expression(
    expr: &MaskExpression,
    pt: GeometryPoint,
    width: u32,
    height: u32,
    mattes: &HashMap<String, MaskRasterMatte>,
    analysis: Option<MaskPixelAnalysis>,
) -> f64 {
    match expr {
        MaskExpression::Source {
            enabled, source, ..
        } => {
            if *enabled {
                evaluate_source(source, pt, width, height, mattes, analysis)
            } else {
                0.0
            }
        }
        MaskExpression::Combine {
            enabled,
            operation,
            left,
            right,
            ..
        } => {
            let l = evaluate_mask_expression(left, pt, width, height, mattes, analysis);
            if !*enabled {
                return l;
            }
            let r = evaluate_mask_expression(right, pt, width, height, mattes, analysis);
            match operation.as_str() {
                "subtract" => l * (1.0 - r),
                "intersect" => l * r,
                _ => source_over(l, r),
            }
        }
        MaskExpression::Invert { enabled, child, .. } => {
            let c = evaluate_mask_expression(child, pt, width, height, mattes, analysis);
            if *enabled { 1.0 - c } else { c }
        }
    }
}

pub fn evaluate_mask(
    mask: &LocalMaskV3,
    pt: GeometryPoint,
    width: u32,
    height: u32,
    mattes: &HashMap<String, MaskRasterMatte>,
    analysis: Option<MaskPixelAnalysis>,
) -> f64 {
    if !mask.enabled {
        return 0.0;
    }
    clamp01(evaluate_mask_expression(
        &mask.expression,
        pt,
        width,
        height,
        mattes,
        analysis,
    ))
}

/// Rasterizes up to 8 active masks into a `R32F` texture-2d-array buffer (`layers * width * height` f32s)
/// using Rayon parallelism across rows.
pub fn rasterize_mask_coverage_layers(
    masks: &[&LocalMaskV3],
    region_x: u32,
    region_y: u32,
    region_w: u32,
    region_h: u32,
    full_w: u32,
    full_h: u32,
    mattes: &HashMap<String, MaskRasterMatte>,
) -> Vec<f32> {
    let layers = masks.len();
    let layer_pixels = (region_w as usize) * (region_h as usize);
    let mut output = vec![0.0f32; layers * layer_pixels];
    let fw = full_w.max(1) as f64;
    let fh = full_h.max(1) as f64;

    for (layer_idx, mask) in masks.iter().enumerate() {
        let slice = &mut output[layer_idx * layer_pixels..(layer_idx + 1) * layer_pixels];
        let raster_row = |(ry, row): (usize, &mut [f32])| {
            let y_norm = (region_y as f64 + ry as f64 + 0.5) / fh;
            // v3 mask coordinates use bottom-left origin matching GPU fragment convention.
            let py = 1.0 - y_norm;
            for (rx, dst) in row.iter_mut().enumerate() {
                let px = (region_x as f64 + rx as f64 + 0.5) / fw;
                *dst = evaluate_mask(
                    mask,
                    GeometryPoint { x: px, y: py },
                    full_w,
                    full_h,
                    mattes,
                    None,
                ) as f32;
            }
        };
        if layer_pixels >= 16_384
            && let Some(pool) = crate::compute::pool()
        {
            pool.install(|| {
                slice
                    .par_chunks_mut(region_w as usize)
                    .enumerate()
                    .for_each(raster_row);
            });
        } else {
            slice
                .chunks_mut(region_w as usize)
                .enumerate()
                .for_each(raster_row);
        }
    }
    output
}

/// Packs active mask local adjustments into the `uMaskValues[40]` vec4 array (8 masks x 20 f32s).
pub fn pack_mask_values(masks: &[&LocalMaskV3]) -> Vec<f32> {
    let mut values = vec![0.0f32; 8 * 20];
    for (idx, mask) in masks.iter().take(8).enumerate() {
        let a = &mask.adjustments;
        let b = &a.basic;
        let base = idx * 20;
        let slice: [f32; 20] = [
            b.exposure as f32,
            b.contrast as f32,
            b.highlights as f32,
            b.shadows as f32,
            b.whites as f32,
            b.blacks as f32,
            b.temperature as f32,
            b.tint as f32,
            b.vibrance as f32,
            b.saturation as f32,
            a.texture as f32,
            a.clarity as f32,
            a.sharpness as f32,
            a.noise as f32,
            a.moire as f32,
            a.defringe as f32,
            a.colorize.color[0] as f32,
            a.colorize.color[1] as f32,
            a.colorize.color[2] as f32,
            a.colorize.amount as f32,
        ];
        values[base..base + 20].copy_from_slice(&slice);
    }
    values
}
