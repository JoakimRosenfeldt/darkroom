use super::document::{CurvePoint, CurveSettings};

pub const CURVE_LUT_SIZE: usize = 1024;

pub fn sample_curve(points: &[CurvePoint], input: f64) -> f64 {
    let value = input.clamp(0.0, 1.0);
    if points.is_empty() {
        return value;
    }
    for index in 1..points.len() {
        let right = points[index];
        if value <= right.x {
            let left = points[index - 1];
            let width = right.x - left.x;
            if width <= 0.0 {
                return left.y.clamp(0.0, 1.0);
            }
            let amount = (value - left.x) / width;
            let before = points[index.saturating_sub(2)];
            let after = points[(index + 1).min(points.len() - 1)];
            let left_width = right.x - before.x;
            let right_width = after.x - left.x;
            let mut left_slope = if left_width == 0.0 {
                0.0
            } else {
                (right.y - before.y) / left_width
            };
            let mut right_slope = if right_width == 0.0 {
                0.0
            } else {
                (after.y - left.y) / right_width
            };
            let segment_slope = (right.y - left.y) / width;
            if segment_slope == 0.0 {
                left_slope = 0.0;
                right_slope = 0.0;
            } else {
                if left_slope * segment_slope < 0.0 {
                    left_slope = 0.0;
                }
                if right_slope * segment_slope < 0.0 {
                    right_slope = 0.0;
                }
                let magnitude = (left_slope / segment_slope).hypot(right_slope / segment_slope);
                if magnitude > 3.0 {
                    left_slope *= 3.0 / magnitude;
                    right_slope *= 3.0 / magnitude;
                }
            }
            let sq = amount * amount;
            let cb = sq * amount;
            let y = (2.0 * cb - 3.0 * sq + 1.0) * left.y
                + (cb - 2.0 * sq + amount) * width * left_slope
                + (-2.0 * cb + 3.0 * sq) * right.y
                + (cb - sq) * width * right_slope;
            return y.clamp(0.0, 1.0);
        }
    }
    points.last().map_or(value, |p| p.y.clamp(0.0, 1.0))
}

fn channel_is_identity(points: &[CurvePoint]) -> bool {
    points.len() == 2
        && (points[0].x - 0.0).abs() < 1e-6
        && (points[0].y - 0.0).abs() < 1e-6
        && (points[1].x - 1.0).abs() < 1e-6
        && (points[1].y - 1.0).abs() < 1e-6
}

pub fn curves_are_identity(settings: &CurveSettings) -> bool {
    channel_is_identity(&settings.rgb)
        && channel_is_identity(&settings.red)
        && channel_is_identity(&settings.green)
        && channel_is_identity(&settings.blue)
}

/// Builds a 1024-entry RGBA32F 1D LUT (`4 * 1024` f32 values: R=rgb, G=red, B=green, A=blue).
pub fn create_curve_lut(settings: &CurveSettings) -> Vec<f32> {
    let mut values = vec![0.0f32; CURVE_LUT_SIZE * 4];
    let channels: [&[CurvePoint]; 4] = [
        &settings.rgb,
        &settings.red,
        &settings.green,
        &settings.blue,
    ];
    for (ch_idx, pts) in channels.iter().enumerate() {
        for i in 0..CURVE_LUT_SIZE {
            let t = i as f64 / (CURVE_LUT_SIZE - 1) as f64;
            values[i * 4 + ch_idx] = sample_curve(pts, t) as f32;
        }
    }
    values
}
