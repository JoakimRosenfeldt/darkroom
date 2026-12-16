use super::document::{PersistedGeometry, UserOrientation};

pub type Homography = [f64; 9];

pub const IDENTITY_HOMOGRAPHY: Homography = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

const MIN_CROP_SIZE: f64 = 0.01;
const CONSTRAIN_SAMPLES_PER_EDGE: usize = 16;
const CONSTRAIN_ITERATIONS: usize = 96;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeometryPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeometryCrop {
    pub enabled: bool,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl GeometryCrop {
    pub const FULL: Self = Self {
        enabled: true,
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };

    pub fn clamped(self) -> Self {
        let width = finite_clamp(self.width, MIN_CROP_SIZE, 1.0);
        let height = finite_clamp(self.height, MIN_CROP_SIZE, 1.0);
        Self {
            enabled: true,
            x: finite_clamp(self.x, 0.0, 1.0 - width),
            y: finite_clamp(self.y, 0.0, 1.0 - height),
            width,
            height,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CanonicalGeometry {
    pub source_width: u32,
    pub source_height: u32,
    pub exif_orientation: u8,
    pub manual_distortion: f64,
    pub orientation: UserOrientation,
    pub manual_perspective: Homography,
    pub upright_enabled: bool,
    pub upright_matrix: Homography,
    pub constrain_crop: bool,
    pub crop: GeometryCrop,
}

impl CanonicalGeometry {
    pub fn from_doc(
        source_width: u32,
        source_height: u32,
        exif_orientation: u8,
        manual_distortion: f64,
        geom: &PersistedGeometry,
    ) -> Self {
        Self {
            source_width: source_width.max(1),
            source_height: source_height.max(1),
            exif_orientation: exif_orientation.clamp(1, 8),
            manual_distortion,
            orientation: geom.orientation.clone(),
            manual_perspective: geom.manual_perspective.matrix,
            upright_enabled: geom.upright.enabled,
            upright_matrix: geom.upright.matrix,
            constrain_crop: geom.constrain_crop,
            crop: GeometryCrop {
                enabled: geom.crop.enabled,
                x: geom.crop.x,
                y: geom.crop.y,
                width: geom.crop.width,
                height: geom.crop.height,
            },
        }
    }

    pub fn is_identity(&self) -> bool {
        self.exif_orientation == 1
            && self.orientation.quarter_turns % 4 == 0
            && !self.orientation.flip_horizontal
            && !self.orientation.flip_vertical
            && self.orientation.fine_angle_degrees == 0.0
            && self.manual_perspective == IDENTITY_HOMOGRAPHY
            && !self.upright_enabled
            && !self.crop.enabled
            && self.manual_distortion == 0.0
    }
}

fn finite_clamp(v: f64, min: f64, max: f64) -> f64 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        min
    }
}

pub fn manual_perspective_homography(horizontal: f64, vertical: f64) -> Homography {
    let hs = finite_clamp(horizontal, -100.0, 100.0) * 0.002;
    let vs = finite_clamp(vertical, -100.0, 100.0) * 0.002;
    [1.0, hs, -hs * 0.5, vs, 1.0, -vs * 0.5, 0.0, 0.0, 1.0]
}

pub fn invert_homography(m: &Homography) -> Option<Homography> {
    if !m.iter().all(|v| v.is_finite()) {
        return None;
    }
    let [a, b, c, d, e, f, g, h, i] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if !det.is_finite() || det.abs() < 1e-10 {
        return None;
    }
    let inv = 1.0 / det;
    Some([
        (e * i - f * h) * inv,
        (c * h - b * i) * inv,
        (b * f - c * e) * inv,
        (f * g - d * i) * inv,
        (a * i - c * g) * inv,
        (c * d - a * f) * inv,
        (d * h - e * g) * inv,
        (b * g - a * h) * inv,
        (a * e - b * d) * inv,
    ])
}

/// Converts a row-major 3x3 matrix to column-major f32 array for GLSL `mat3`.
pub fn matrix_for_gpu(m: &Homography) -> [f32; 9] {
    [
        m[0] as f32,
        m[3] as f32,
        m[6] as f32,
        m[1] as f32,
        m[4] as f32,
        m[7] as f32,
        m[2] as f32,
        m[5] as f32,
        m[8] as f32,
    ]
}

pub fn oriented_dimensions(width: u32, height: u32, exif_orientation: u8) -> (u32, u32) {
    if exif_orientation >= 5 {
        (height.max(1), width.max(1))
    } else {
        (width.max(1), height.max(1))
    }
}

pub fn cropped_output_dimensions(geometry: &CanonicalGeometry) -> (u32, u32) {
    let (mut w, mut h) = oriented_dimensions(
        geometry.source_width,
        geometry.source_height,
        geometry.exif_orientation,
    );
    if geometry.orientation.quarter_turns % 2 == 1 {
        std::mem::swap(&mut w, &mut h);
    }
    let crop = resolve_constrained_crop(geometry);
    let out_w = ((w as f64) * crop.width).round().max(1.0) as u32;
    let out_h = ((h as f64) * crop.height).round().max(1.0) as u32;
    (out_w, out_h)
}

fn oriented_aspect_ratio(geometry: &CanonicalGeometry) -> f64 {
    let (ow, oh) = oriented_dimensions(
        geometry.source_width,
        geometry.source_height,
        geometry.exif_orientation,
    );
    let aspect = if geometry.orientation.quarter_turns % 2 == 1 {
        oh as f64 / ow as f64
    } else {
        ow as f64 / oh as f64
    };
    aspect.clamp(1.0 / 1000.0, 1000.0)
}

fn homography_point(p: GeometryPoint, m: &Homography) -> Option<GeometryPoint> {
    let denom = m[6] * p.x + m[7] * p.y + m[8];
    if !denom.is_finite() || denom.abs() < 1e-10 {
        return None;
    }
    let x = (m[0] * p.x + m[1] * p.y + m[2]) / denom;
    let y = (m[3] * p.x + m[4] * p.y + m[5]) / denom;
    if x.is_finite() && y.is_finite() {
        Some(GeometryPoint { x, y })
    } else {
        None
    }
}

fn invert_quarter_turns(p: GeometryPoint, turns: u8) -> GeometryPoint {
    match turns % 4 {
        1 => GeometryPoint { x: p.y, y: 1.0 - p.x },
        2 => GeometryPoint { x: 1.0 - p.x, y: 1.0 - p.y },
        3 => GeometryPoint { x: 1.0 - p.y, y: p.x },
        _ => p,
    }
}

fn exif_oriented_to_stored(p: GeometryPoint, orientation: u8) -> GeometryPoint {
    match orientation {
        2 => GeometryPoint { x: 1.0 - p.x, y: p.y },
        3 => GeometryPoint { x: 1.0 - p.x, y: 1.0 - p.y },
        4 => GeometryPoint { x: p.x, y: 1.0 - p.y },
        5 => GeometryPoint { x: p.y, y: p.x },
        6 => GeometryPoint { x: p.y, y: 1.0 - p.x },
        7 => GeometryPoint { x: 1.0 - p.y, y: 1.0 - p.x },
        8 => GeometryPoint { x: 1.0 - p.y, y: p.x },
        _ => p,
    }
}

pub fn map_output_to_stored(
    output: GeometryPoint,
    geometry: &CanonicalGeometry,
    crop: GeometryCrop,
) -> Option<(GeometryPoint, bool)> {
    let upright_inv = invert_homography(if geometry.upright_enabled {
        &geometry.upright_matrix
    } else {
        &IDENTITY_HOMOGRAPHY
    })?;
    let manual_inv = invert_homography(&geometry.manual_perspective)?;
    let mut point = GeometryPoint {
        x: crop.x + output.x * crop.width,
        y: crop.y + output.y * crop.height,
    };
    point = homography_point(point, &upright_inv)?;
    point = homography_point(point, &manual_inv)?;
    let angle = finite_clamp(-geometry.orientation.fine_angle_degrees, -180.0, 180.0)
        * std::f64::consts::PI
        / 180.0;
    if angle != 0.0 {
        let aspect = oriented_aspect_ratio(geometry);
        let rx = (point.x - 0.5) * aspect;
        let ry = point.y - 0.5;
        let cos = angle.cos();
        let sin = angle.sin();
        point = GeometryPoint {
            x: 0.5 + (rx * cos - ry * sin) / aspect,
            y: 0.5 + rx * sin + ry * cos,
        };
    }
    if geometry.orientation.flip_horizontal {
        point.x = 1.0 - point.x;
    }
    if geometry.orientation.flip_vertical {
        point.y = 1.0 - point.y;
    }
    point = invert_quarter_turns(point, geometry.orientation.quarter_turns);
    if point.x < 0.0 || point.x > 1.0 || point.y < 0.0 || point.y > 1.0 {
        return Some((point, false));
    }
    if geometry.manual_distortion != 0.0 {
        let k1 = finite_clamp(geometry.manual_distortion / 100.0, -1.0, 1.0);
        let dx = point.x - 0.5;
        let dy = point.y - 0.5;
        let r2 = dx * dx + dy * dy;
        let radial = (1.0 + k1 * r2).clamp(0.125, 8.0);
        point = GeometryPoint {
            x: 0.5 + dx * radial,
            y: 0.5 + dy * radial,
        };
    }
    point = exif_oriented_to_stored(point, geometry.exif_orientation);
    let inside = point.x >= 0.0 && point.x <= 1.0 && point.y >= 0.0 && point.y <= 1.0;
    Some((point, inside))
}

fn boundary_is_inside(geometry: &CanonicalGeometry, crop: GeometryCrop) -> bool {
    for i in 0..=CONSTRAIN_SAMPLES_PER_EDGE {
        let pos = i as f64 / CONSTRAIN_SAMPLES_PER_EDGE as f64;
        for pt in [
            GeometryPoint { x: pos, y: 0.0 },
            GeometryPoint { x: pos, y: 1.0 },
            GeometryPoint { x: 0.0, y: pos },
            GeometryPoint { x: 1.0, y: pos },
        ] {
            match map_output_to_stored(pt, geometry, crop) {
                Some((_, true)) => {}
                _ => return false,
            }
        }
    }
    true
}

pub fn resolve_constrained_crop(geometry: &CanonicalGeometry) -> GeometryCrop {
    let base = if geometry.crop.enabled {
        geometry.crop.clamped()
    } else {
        GeometryCrop::FULL
    };
    if !geometry.constrain_crop || boundary_is_inside(geometry, base) {
        return base;
    }
    let cx = base.x + base.width * 0.5;
    let cy = base.y + base.height * 0.5;
    let mut scale = 1.0;
    for _ in 0..CONSTRAIN_ITERATIONS {
        scale *= 0.98;
        let candidate = GeometryCrop {
            enabled: true,
            x: cx - base.width * scale * 0.5,
            y: cy - base.height * scale * 0.5,
            width: base.width * scale,
            height: base.height * scale,
        }
        .clamped();
        if boundary_is_inside(geometry, candidate) {
            return candidate;
        }
    }
    GeometryCrop {
        enabled: true,
        x: cx - MIN_CROP_SIZE * 0.5,
        y: cy - MIN_CROP_SIZE * 0.5,
        width: MIN_CROP_SIZE,
        height: MIN_CROP_SIZE,
    }
    .clamped()
}
