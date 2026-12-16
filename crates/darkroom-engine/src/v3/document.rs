use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEVELOP_PROCESS_VERSION: u32 = 3;
pub const DEVELOP_PROCESS_ID: &str = "darkroom-v3";
pub const V3_DOCUMENT_SCHEMA_REVISION: &str = "darkroom-v3-document-2";
pub const COORDINATE_FRAME_REVISION: &str = "darkroom-v3-coord-1";
pub const NEUTRAL_MONOCHROME_PROFILE_ID: &str = "darkroom-neutral-monochrome";
pub const MAX_POINT_COLOR_SAMPLES: usize = 8;
pub const MAX_LOCAL_MASKS: usize = 64;
pub const MAX_CLEANUP_COMPONENTS: usize = 256;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BasicToneEdits {
    #[serde(default)]
    pub exposure: f64,
    #[serde(default)]
    pub contrast: f64,
    #[serde(default)]
    pub highlights: f64,
    #[serde(default)]
    pub shadows: f64,
    #[serde(default)]
    pub whites: f64,
    #[serde(default)]
    pub blacks: f64,
}

impl Default for BasicToneEdits {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurvePoint {
    pub x: f64,
    pub y: f64,
}

fn default_linear_curve() -> Vec<CurvePoint> {
    vec![
        CurvePoint { x: 0.0, y: 0.0 },
        CurvePoint { x: 1.0, y: 1.0 },
    ]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurveSettings {
    #[serde(default = "default_linear_curve")]
    pub rgb: Vec<CurvePoint>,
    #[serde(default = "default_linear_curve")]
    pub red: Vec<CurvePoint>,
    #[serde(default = "default_linear_curve")]
    pub green: Vec<CurvePoint>,
    #[serde(default = "default_linear_curve")]
    pub blue: Vec<CurvePoint>,
}

impl Default for CurveSettings {
    fn default() -> Self {
        Self {
            rgb: default_linear_curve(),
            red: default_linear_curve(),
            green: default_linear_curve(),
            blue: default_linear_curve(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ToneSection {
    #[serde(default)]
    pub basic: BasicToneEdits,
    #[serde(default)]
    pub curves: CurveSettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WhiteBalanceAdjustment {
    #[serde(default)]
    pub temperature: f64,
    #[serde(default)]
    pub tint: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhiteBalanceValues {
    #[serde(default = "default_kelvin")]
    pub temperature_kelvin: f64,
    #[serde(default)]
    pub tint: f64,
    #[serde(default = "default_ones_rgb")]
    pub gains: [f64; 3],
}

fn default_kelvin() -> f64 {
    5500.0
}
fn default_ones_rgb() -> [f64; 3] {
    [1.0, 1.0, 1.0]
}
fn default_identity_mat3() -> [f64; 9] {
    [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
}

impl Default for WhiteBalanceValues {
    fn default() -> Self {
        Self {
            temperature_kelvin: 5500.0,
            tint: 0.0,
            gains: [1.0, 1.0, 1.0],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedWhiteBalance {
    #[serde(default = "default_wb_mode")]
    pub mode: String,
    #[serde(default)]
    pub adjustment: WhiteBalanceAdjustment,
    #[serde(default)]
    pub resolved: WhiteBalanceValues,
}

fn default_wb_mode() -> String {
    "current".into()
}

impl Default for PersistedWhiteBalance {
    fn default() -> Self {
        Self {
            mode: "current".into(),
            adjustment: WhiteBalanceAdjustment::default(),
            resolved: WhiteBalanceValues::default(),
        }
    }
}

pub fn resolve_manual_white_balance(temperature: f64, tint: f64) -> WhiteBalanceValues {
    let temperature = temperature.clamp(-3000.0, 3000.0);
    let tint = tint.clamp(-150.0, 150.0);
    let warmth = temperature / 3000.0;
    let tint_scale = 2.0_f64.powf(-tint / 150.0);
    WhiteBalanceValues {
        temperature_kelvin: (5500.0 + temperature).clamp(2000.0, 50000.0).round(),
        tint,
        gains: [
            2.0_f64.powf(warmth).clamp(0.25, 4.0),
            tint_scale.clamp(0.25, 4.0),
            2.0_f64.powf(-warmth).clamp(0.25, 4.0),
        ],
    }
}

pub fn white_balance_values_from_gains(gains: [f64; 3]) -> WhiteBalanceValues {
    let rb = (gains[0] / gains[2].max(1e-6)).clamp(1.0 / 16.0, 16.0).log2();
    let gb = (2.0 / (gains[0] + gains[2]).max(1e-6))
        .clamp(1.0 / 16.0, 16.0)
        .log2();
    WhiteBalanceValues {
        temperature_kelvin: (5500.0 + rb * 1750.0).clamp(2000.0, 50000.0).round(),
        tint: ((gb * 50.0).clamp(-150.0, 150.0) * 100.0).round() / 100.0,
        gains,
    }
}

pub fn propose_neutral_white_balance(samples: &[[f64; 3]]) -> Option<WhiteBalanceValues> {
    let mut r_sum = 0.0;
    let mut g_sum = 0.0;
    let mut b_sum = 0.0;
    let mut r_min = f64::INFINITY;
    let mut g_min = f64::INFINITY;
    let mut b_min = f64::INFINITY;
    let mut r_max = f64::NEG_INFINITY;
    let mut g_max = f64::NEG_INFINITY;
    let mut b_max = f64::NEG_INFINITY;
    let mut count = 0usize;
    for sample in samples.iter().take(4096) {
        if !sample.iter().all(|v| v.is_finite()) {
            continue;
        }
        let r = sample[0].clamp(0.0, 16.0);
        let g = sample[1].clamp(0.0, 16.0);
        let b = sample[2].clamp(0.0, 16.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        if max < 1e-4 || max >= 15.99 || min / max < 0.08 {
            continue;
        }
        r_sum += r;
        g_sum += g;
        b_sum += b;
        r_min = r_min.min(r);
        g_min = g_min.min(g);
        b_min = b_min.min(b);
        r_max = r_max.max(r);
        g_max = g_max.max(g);
        b_max = b_max.max(b);
        count += 1;
    }
    if count == 0 {
        return None;
    }
    if count > 4 {
        r_sum -= r_min + r_max;
        g_sum -= g_min + g_max;
        b_sum -= b_min + b_max;
        count -= 2;
    }
    let mr = r_sum / count as f64;
    let mg = g_sum / count as f64;
    let mb = b_sum / count as f64;
    if mr <= 0.0 || mg <= 0.0 || mb <= 0.0 {
        return None;
    }
    let gains = [(mg / mr).clamp(0.25, 4.0), 1.0, (mg / mb).clamp(0.25, 4.0)];
    Some(white_balance_values_from_gains(gains))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GlobalColorEdits {
    #[serde(default)]
    pub vibrance: f64,
    #[serde(default)]
    pub saturation: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum InputProfileSelection {
    DecoderDefault,
    Selected {
        #[serde(rename = "profileId")]
        profile_id: String,
        #[serde(rename = "profileRevision")]
        profile_revision: String,
    },
    Unavailable {
        reason: String,
    },
}

impl Default for InputProfileSelection {
    fn default() -> Self {
        Self::DecoderDefault
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputCalibration {
    #[serde(default = "default_identity_mat3")]
    pub matrix_to_linear_srgb: [f64; 9],
    #[serde(default = "default_ones_rgb")]
    pub channel_scale: [f64; 3],
    #[serde(default)]
    pub exposure_offset_ev: f64,
}

impl Default for InputCalibration {
    fn default() -> Self {
        Self {
            matrix_to_linear_srgb: default_identity_mat3(),
            channel_scale: [1.0, 1.0, 1.0],
            exposure_offset_ev: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedInputProfile {
    #[serde(default = "default_none_str")]
    pub registry_revision: String,
    #[serde(default)]
    pub selection: InputProfileSelection,
    #[serde(default)]
    pub calibration: InputCalibration,
}

fn default_none_str() -> String {
    "none".into()
}

impl Default for PersistedInputProfile {
    fn default() -> Self {
        Self {
            registry_revision: "none".into(),
            selection: InputProfileSelection::DecoderDefault,
            calibration: InputCalibration::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointColorAdjustment {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub source_hue_degrees: f64,
    #[serde(default = "default_half")]
    pub source_saturation: f64,
    #[serde(default = "default_half")]
    pub source_luminance: f64,
    #[serde(default = "default_30")]
    pub hue_range_degrees: f64,
    #[serde(default = "default_035")]
    pub saturation_range: f64,
    #[serde(default = "default_035")]
    pub luminance_range: f64,
    #[serde(default = "default_half")]
    pub falloff: f64,
    #[serde(default)]
    pub hue_shift_degrees: f64,
    #[serde(default)]
    pub saturation_shift: f64,
    #[serde(default)]
    pub luminance_shift: f64,
}

fn default_true() -> bool {
    true
}
fn default_half() -> f64 {
    0.5
}
fn default_30() -> f64 {
    30.0
}
fn default_035() -> f64 {
    0.35
}
fn default_50() -> f64 {
    50.0
}
fn default_25() -> f64 {
    25.0
}
fn default_one() -> f64 {
    1.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PointColorSettings {
    #[serde(default)]
    pub adjustments: Vec<PointColorAdjustment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MixerBand {
    #[serde(default)]
    pub hue: f64,
    #[serde(default)]
    pub saturation: f64,
    #[serde(default)]
    pub luminance: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MixerSettings {
    #[serde(default)]
    pub red: MixerBand,
    #[serde(default)]
    pub orange: MixerBand,
    #[serde(default)]
    pub yellow: MixerBand,
    #[serde(default)]
    pub green: MixerBand,
    #[serde(default)]
    pub aqua: MixerBand,
    #[serde(default)]
    pub blue: MixerBand,
    #[serde(default)]
    pub purple: MixerBand,
    #[serde(default)]
    pub magenta: MixerBand,
}

impl MixerSettings {
    pub fn bands(&self) -> [&MixerBand; 8] {
        [
            &self.red,
            &self.orange,
            &self.yellow,
            &self.green,
            &self.aqua,
            &self.blue,
            &self.purple,
            &self.magenta,
        ]
    }

    pub fn band_mut(&mut self, index: usize) -> &mut MixerBand {
        match index {
            0 => &mut self.red,
            1 => &mut self.orange,
            2 => &mut self.yellow,
            3 => &mut self.green,
            4 => &mut self.aqua,
            5 => &mut self.blue,
            6 => &mut self.purple,
            _ => &mut self.magenta,
        }
    }

    pub fn is_neutral(&self) -> bool {
        self.bands()
            .iter()
            .all(|b| b.hue == 0.0 && b.saturation == 0.0 && b.luminance == 0.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MonochromeMixer {
    #[serde(default)]
    pub red: f64,
    #[serde(default)]
    pub orange: f64,
    #[serde(default)]
    pub yellow: f64,
    #[serde(default)]
    pub green: f64,
    #[serde(default)]
    pub aqua: f64,
    #[serde(default)]
    pub blue: f64,
    #[serde(default)]
    pub purple: f64,
    #[serde(default)]
    pub magenta: f64,
}

impl MonochromeMixer {
    pub fn as_array(&self) -> [f64; 8] {
        [
            self.red,
            self.orange,
            self.yellow,
            self.green,
            self.aqua,
            self.blue,
            self.purple,
            self.magenta,
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonochromeSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_mono_profile")]
    pub profile_id: String,
    #[serde(default)]
    pub mixer: MonochromeMixer,
}

fn default_mono_profile() -> String {
    NEUTRAL_MONOCHROME_PROFILE_ID.into()
}

impl Default for MonochromeSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            profile_id: NEUTRAL_MONOCHROME_PROFILE_ID.into(),
            mixer: MonochromeMixer::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GradingWheel {
    #[serde(default)]
    pub hue_degrees: f64,
    #[serde(default)]
    pub saturation: f64,
    #[serde(default)]
    pub luminance: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorGradingSettings {
    #[serde(default)]
    pub shadows: GradingWheel,
    #[serde(default)]
    pub midtones: GradingWheel,
    #[serde(default)]
    pub highlights: GradingWheel,
    #[serde(default)]
    pub balance: f64,
    #[serde(default = "default_50")]
    pub blending: f64,
}

impl Default for ColorGradingSettings {
    fn default() -> Self {
        Self {
            shadows: GradingWheel::default(),
            midtones: GradingWheel::default(),
            highlights: GradingWheel::default(),
            balance: 0.0,
            blending: 50.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ColorSection {
    #[serde(default)]
    pub white_balance: PersistedWhiteBalance,
    #[serde(default)]
    pub global: GlobalColorEdits,
    #[serde(default)]
    pub input_profile: PersistedInputProfile,
    #[serde(default)]
    pub point_color: PointColorSettings,
    #[serde(default)]
    pub mixer: MixerSettings,
    #[serde(default)]
    pub monochrome: MonochromeSettings,
    #[serde(default)]
    pub grading: ColorGradingSettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum LensProfileSelection {
    Off,
    Automatic,
    Selected {
        #[serde(rename = "profileId")]
        profile_id: String,
    },
}

impl Default for LensProfileSelection {
    fn default() -> Self {
        Self::Off
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OpticsAmounts {
    #[serde(default)]
    pub distortion: f64,
    #[serde(default)]
    pub illumination: f64,
    #[serde(default)]
    pub lateral_chromatic_aberration: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefringeSettings {
    #[serde(default)]
    pub amount: f64,
    #[serde(default = "default_300")]
    pub purple_hue_degrees: f64,
    #[serde(default = "default_120")]
    pub green_hue_degrees: f64,
    #[serde(default = "default_30")]
    pub hue_range_degrees: f64,
}

fn default_300() -> f64 {
    300.0
}
fn default_120() -> f64 {
    120.0
}

impl Default for DefringeSettings {
    fn default() -> Self {
        Self {
            amount: 0.0,
            purple_hue_degrees: 300.0,
            green_hue_degrees: 120.0,
            hue_range_degrees: 30.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedOptics {
    #[serde(default = "default_none_str")]
    pub registry_revision: String,
    #[serde(default)]
    pub profile: LensProfileSelection,
    #[serde(default)]
    pub amounts: OpticsAmounts,
    #[serde(default)]
    pub manual_distortion: f64,
    #[serde(default)]
    pub defringe: DefringeSettings,
}

impl Default for PersistedOptics {
    fn default() -> Self {
        Self {
            registry_revision: "none".into(),
            profile: LensProfileSelection::Off,
            amounts: OpticsAmounts::default(),
            manual_distortion: 0.0,
            defringe: DefringeSettings::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UserOrientation {
    #[serde(default)]
    pub quarter_turns: u8,
    #[serde(default)]
    pub flip_horizontal: bool,
    #[serde(default)]
    pub flip_vertical: bool,
    #[serde(default)]
    pub fine_angle_degrees: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualPerspective {
    #[serde(default)]
    pub horizontal: f64,
    #[serde(default)]
    pub vertical: f64,
    #[serde(default = "default_identity_mat3")]
    pub matrix: [f64; 9],
}

impl Default for ManualPerspective {
    fn default() -> Self {
        Self {
            horizontal: 0.0,
            vertical: 0.0,
            matrix: default_identity_mat3(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UprightTransform {
    #[serde(default = "default_manual_str")]
    pub mode: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_identity_mat3")]
    pub matrix: [f64; 9],
    #[serde(default = "default_none_str")]
    pub revision: String,
}

fn default_manual_str() -> String {
    "manual".into()
}

impl Default for UprightTransform {
    fn default() -> Self {
        Self {
            mode: "manual".into(),
            enabled: false,
            matrix: default_identity_mat3(),
            revision: "none".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedCrop {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default = "default_one")]
    pub width: f64,
    #[serde(default = "default_one")]
    pub height: f64,
    #[serde(default = "default_original_str")]
    pub aspect_preset: String,
    #[serde(default = "default_one")]
    pub custom_aspect_width: f64,
    #[serde(default = "default_one")]
    pub custom_aspect_height: f64,
}

fn default_original_str() -> String {
    "original".into()
}

impl Default for PersistedCrop {
    fn default() -> Self {
        Self {
            enabled: false,
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
            aspect_preset: "original".into(),
            custom_aspect_width: 1.0,
            custom_aspect_height: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedGeometry {
    #[serde(default = "default_coord_frame")]
    pub coordinate_frame_revision: String,
    #[serde(default)]
    pub orientation: UserOrientation,
    #[serde(default)]
    pub manual_perspective: ManualPerspective,
    #[serde(default)]
    pub upright: UprightTransform,
    #[serde(default)]
    pub constrain_crop: bool,
    #[serde(default)]
    pub crop: PersistedCrop,
}

fn default_coord_frame() -> String {
    COORDINATE_FRAME_REVISION.into()
}

impl Default for PersistedGeometry {
    fn default() -> Self {
        Self {
            coordinate_frame_revision: COORDINATE_FRAME_REVISION.into(),
            orientation: UserOrientation::default(),
            manual_perspective: ManualPerspective::default(),
            upright: UprightTransform::default(),
            constrain_crop: false,
            crop: PersistedCrop::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevelopAssetRef {
    pub asset_id: String,
    #[serde(default)]
    pub catalog_id: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub byte_length: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SourceSignature {
    #[serde(default)]
    pub entry_id: String,
    #[serde(default)]
    pub catalog_id: Option<String>,
    #[serde(default)]
    pub asset_revision: Option<u64>,
    #[serde(default)]
    pub relative_path: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub last_modified: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Point2 {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrushStroke {
    pub points: Vec<Point2>,
    #[serde(default = "default_brush_size")]
    pub size: f64,
    #[serde(default = "default_half")]
    pub feather: f64,
    #[serde(default = "default_one")]
    pub flow: f64,
    #[serde(default = "default_one")]
    pub density: f64,
}

fn default_brush_size() -> f64 {
    0.08
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum BrushAutoMask {
    Off,
    #[serde(rename = "auto-mask-prototype-v1")]
    AutoMaskPrototypeV1 {
        #[serde(rename = "samplePolicy")]
        sample_policy: String,
        samples: Vec<[f64; 3]>,
        radius: f64,
        algorithm: String,
    },
}

impl Default for BrushAutoMask {
    fn default() -> Self {
        Self::Off
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiModelRef {
    pub id: String,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MaskSource {
    Brush {
        strokes: Vec<BrushStroke>,
        #[serde(rename = "autoMask", default)]
        auto_mask: BrushAutoMask,
    },
    LinearGradient {
        start: Point2,
        end: Point2,
    },
    RadialGradient {
        center: Point2,
        #[serde(rename = "radiusX")]
        radius_x: f64,
        #[serde(rename = "radiusY")]
        radius_y: f64,
        #[serde(default)]
        rotation: f64,
        #[serde(default = "default_half")]
        feather: f64,
    },
    LuminanceRange {
        minimum: f64,
        maximum: f64,
        feather: f64,
        algorithm: String,
    },
    ColorRange {
        samples: Vec<[f64; 3]>,
        tolerance: f64,
        feather: f64,
        algorithm: String,
    },
    DepthRange {
        asset: DevelopAssetRef,
        source: SourceSignature,
        minimum: f64,
        maximum: f64,
        feather: f64,
        algorithm: String,
    },
    AiMatte {
        selector: String,
        asset: DevelopAssetRef,
        model: AiModelRef,
        source: SourceSignature,
        #[serde(default)]
        threshold: f64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MaskExpression {
    Source {
        id: String,
        enabled: bool,
        source: MaskSource,
    },
    Combine {
        id: String,
        enabled: bool,
        operation: String,
        left: Box<MaskExpression>,
        right: Box<MaskExpression>,
    },
    Invert {
        id: String,
        enabled: bool,
        child: Box<MaskExpression>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LocalBasicSettings {
    #[serde(default)]
    pub exposure: f64,
    #[serde(default)]
    pub contrast: f64,
    #[serde(default)]
    pub highlights: f64,
    #[serde(default)]
    pub shadows: f64,
    #[serde(default)]
    pub whites: f64,
    #[serde(default)]
    pub blacks: f64,
    #[serde(default)]
    pub temperature: f64,
    #[serde(default)]
    pub tint: f64,
    #[serde(default)]
    pub vibrance: f64,
    #[serde(default)]
    pub saturation: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorizeSettings {
    #[serde(default = "default_ones_rgb")]
    pub color: [f64; 3],
    #[serde(default)]
    pub amount: f64,
}

impl Default for ColorizeSettings {
    fn default() -> Self {
        Self {
            color: [1.0, 1.0, 1.0],
            amount: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LocalAdjustmentValues {
    #[serde(default)]
    pub basic: LocalBasicSettings,
    #[serde(default)]
    pub texture: f64,
    #[serde(default)]
    pub clarity: f64,
    #[serde(default)]
    pub sharpness: f64,
    #[serde(default)]
    pub noise: f64,
    #[serde(default)]
    pub moire: f64,
    #[serde(default)]
    pub defringe: f64,
    #[serde(default)]
    pub colorize: ColorizeSettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMaskV3 {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub expression: MaskExpression,
    #[serde(default)]
    pub adjustments: LocalAdjustmentValues,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedLocalEdits {
    #[serde(default = "default_local_frame")]
    pub geometry_frame: String,
    #[serde(default)]
    pub masks: Vec<LocalMaskV3>,
    #[serde(default)]
    pub mask_asset_refs: Vec<DevelopAssetRef>,
}

fn default_local_frame() -> String {
    "canonical-v3".into()
}

impl Default for PersistedLocalEdits {
    fn default() -> Self {
        Self {
            geometry_frame: "canonical-v3".into(),
            masks: Vec::new(),
            mask_asset_refs: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupEllipse {
    pub center: Point2,
    pub radius_x: f64,
    pub radius_y: f64,
    #[serde(default)]
    pub rotation_degrees: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RepairSource {
    Sampled {
        region: CleanupEllipse,
    },
    AcceptedPatch {
        region: CleanupEllipse,
        asset: DevelopAssetRef,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CleanupComponent {
    Repair {
        id: String,
        enabled: bool,
        mode: String,
        target: CleanupEllipse,
        source: RepairSource,
        feather: f64,
        opacity: f64,
    },
    RedEye {
        id: String,
        enabled: bool,
        origin: String,
        bounds: CleanupEllipse,
        #[serde(rename = "pupilRadius")]
        pupil_radius: f64,
        amount: f64,
        #[serde(rename = "catchlightProtection")]
        catchlight_protection: f64,
    },
}

impl CleanupComponent {
    pub fn id(&self) -> &str {
        match self {
            Self::Repair { id, .. } | Self::RedEye { id, .. } => id,
        }
    }

    pub fn enabled(&self) -> bool {
        match self {
            Self::Repair { enabled, .. } | Self::RedEye { enabled, .. } => *enabled,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CleanupLayer {
    #[serde(default)]
    pub components: Vec<CleanupComponent>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PresenceSettings {
    #[serde(default)]
    pub texture: f64,
    #[serde(default)]
    pub clarity: f64,
    #[serde(default)]
    pub dehaze: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandardDenoiseSettings {
    #[serde(default)]
    pub noise_reduction: f64,
    #[serde(default = "default_50")]
    pub noise_detail: f64,
    #[serde(default)]
    pub noise_contrast: f64,
    #[serde(default)]
    pub color_noise_reduction: f64,
    #[serde(default = "default_50")]
    pub color_noise_detail: f64,
    #[serde(default = "default_50")]
    pub color_noise_smoothness: f64,
}

impl Default for StandardDenoiseSettings {
    fn default() -> Self {
        Self {
            noise_reduction: 0.0,
            noise_detail: 50.0,
            noise_contrast: 0.0,
            color_noise_reduction: 0.0,
            color_noise_detail: 50.0,
            color_noise_smoothness: 50.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevelopSharpeningSettings {
    #[serde(default)]
    pub sharpening: f64,
    #[serde(default = "default_one")]
    pub sharpen_radius: f64,
    #[serde(default = "default_25")]
    pub sharpen_detail: f64,
    #[serde(default)]
    pub sharpen_masking: f64,
}

impl Default for DevelopSharpeningSettings {
    fn default() -> Self {
        Self {
            sharpening: 0.0,
            sharpen_radius: 1.0,
            sharpen_detail: 25.0,
            sharpen_masking: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DetailSection {
    #[serde(default)]
    pub noise_reduction: StandardDenoiseSettings,
    #[serde(default)]
    pub sharpening: DevelopSharpeningSettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostCropEffects {
    #[serde(default)]
    pub vignette: f64,
    #[serde(default = "default_50")]
    pub vignette_midpoint: f64,
    #[serde(default)]
    pub vignette_roundness: f64,
    #[serde(default = "default_50")]
    pub vignette_feather: f64,
    #[serde(default)]
    pub vignette_highlights: f64,
    #[serde(default)]
    pub grain: f64,
    #[serde(default = "default_25")]
    pub grain_size: f64,
    #[serde(default = "default_50")]
    pub grain_roughness: f64,
}

impl Default for PostCropEffects {
    fn default() -> Self {
        Self {
            vignette: 0.0,
            vignette_midpoint: 50.0,
            vignette_roundness: 0.0,
            vignette_feather: 50.0,
            vignette_highlights: 0.0,
            grain: 0.0,
            grain_size: 25.0,
            grain_roughness: 50.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EffectsSection {
    #[serde(default)]
    pub post_crop: PostCropEffects,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HdrEdits {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub exposure: f64,
    #[serde(default)]
    pub highlights: f64,
    #[serde(default)]
    pub whites: f64,
    #[serde(default)]
    pub headroom_stops: f64,
    #[serde(default)]
    pub sdr_brightness: f64,
    #[serde(default)]
    pub sdr_contrast: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct V3Compatibility {
    #[serde(default)]
    pub mapping_revision: Option<String>,
    #[serde(default)]
    pub legacy_v2: Option<Value>,
    #[serde(default)]
    pub external_field_index: Vec<String>,
    #[serde(default)]
    pub quarantine: Vec<Value>,
}

fn default_version() -> u32 {
    DEVELOP_PROCESS_VERSION
}
fn default_process() -> String {
    DEVELOP_PROCESS_ID.into()
}
fn default_schema_rev() -> String {
    V3_DOCUMENT_SCHEMA_REVISION.into()
}
fn default_lens_blur() -> Value {
    serde_json::json!({
        "kind": "disabled",
        "values": {
            "focusDepth": 0.5,
            "focusRange": 0.2,
            "radius": 0,
            "bokeh": 0,
            "foreground": 0,
            "background": 0
        }
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevelopDocumentV3 {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_process")]
    pub process: String,
    #[serde(default = "default_schema_rev")]
    pub schema_revision: String,
    #[serde(default)]
    pub tone: ToneSection,
    #[serde(default)]
    pub color: ColorSection,
    #[serde(default)]
    pub optics: PersistedOptics,
    #[serde(default)]
    pub geometry: PersistedGeometry,
    #[serde(default)]
    pub local: PersistedLocalEdits,
    #[serde(default)]
    pub cleanup: CleanupLayer,
    #[serde(default)]
    pub presence: PresenceSettings,
    #[serde(default)]
    pub detail: DetailSection,
    #[serde(default)]
    pub effects: EffectsSection,
    #[serde(default = "default_lens_blur")]
    pub lens_blur: Value,
    #[serde(default)]
    pub hdr: HdrEdits,
    #[serde(default)]
    pub applied_preset: Option<Value>,
    #[serde(default)]
    pub compatibility: V3Compatibility,
}

impl Default for DevelopDocumentV3 {
    fn default() -> Self {
        Self {
            version: DEVELOP_PROCESS_VERSION,
            process: DEVELOP_PROCESS_ID.into(),
            schema_revision: V3_DOCUMENT_SCHEMA_REVISION.into(),
            tone: ToneSection::default(),
            color: ColorSection::default(),
            optics: PersistedOptics::default(),
            geometry: PersistedGeometry::default(),
            local: PersistedLocalEdits::default(),
            cleanup: CleanupLayer::default(),
            presence: PresenceSettings::default(),
            detail: DetailSection::default(),
            effects: EffectsSection::default(),
            lens_blur: default_lens_blur(),
            hdr: HdrEdits::default(),
            applied_preset: None,
            compatibility: V3Compatibility::default(),
        }
    }
}

impl DevelopDocumentV3 {
    pub fn from_json(value: &Value) -> Result<Self, String> {
        if value.is_null() {
            return Ok(Self::default());
        }
        // Handle legacy v1/v2 documents gracefully by migrating basic/crop/curve/mixer/effects fields.
        if let Some(version) = value.get("version").and_then(Value::as_u64) {
            if version < 3 {
                return Ok(Self::migrate_legacy_v2(value));
            }
        }
        serde_json::from_value::<Self>(value.clone())
            .map_err(|e| format!("Invalid Develop v3 document: {e}"))
    }

    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| Value::Null)
    }

    pub fn migrate_legacy_v2(value: &Value) -> Self {
        let mut doc = Self::default();
        if let Some(basic) = value.get("basic") {
            doc.tone.basic.exposure = basic["exposure"].as_f64().unwrap_or(0.0);
            doc.tone.basic.contrast = basic["contrast"].as_f64().unwrap_or(0.0);
            doc.tone.basic.highlights = basic["highlights"].as_f64().unwrap_or(0.0);
            doc.tone.basic.shadows = basic["shadows"].as_f64().unwrap_or(0.0);
            doc.tone.basic.whites = basic["whites"].as_f64().unwrap_or(0.0);
            doc.tone.basic.blacks = basic["blacks"].as_f64().unwrap_or(0.0);
            doc.color.global.vibrance = basic["vibrance"].as_f64().unwrap_or(0.0);
            doc.color.global.saturation = basic["saturation"].as_f64().unwrap_or(0.0);
            let temp = basic["temperature"].as_f64().unwrap_or(0.0);
            let tint = basic["tint"].as_f64().unwrap_or(0.0);
            if temp != 0.0 || tint != 0.0 {
                doc.color.white_balance.mode = "custom".into();
                doc.color.white_balance.adjustment = WhiteBalanceAdjustment {
                    temperature: temp,
                    tint,
                };
                doc.color.white_balance.resolved = resolve_manual_white_balance(temp, tint);
            }
        }
        if let Some(crop) = value.get("crop") {
            doc.geometry.crop.enabled = crop["enabled"].as_bool().unwrap_or(false);
            doc.geometry.crop.x = crop["x"].as_f64().unwrap_or(0.0);
            doc.geometry.crop.y = crop["y"].as_f64().unwrap_or(0.0);
            doc.geometry.crop.width = crop["width"].as_f64().unwrap_or(1.0);
            doc.geometry.crop.height = crop["height"].as_f64().unwrap_or(1.0);
            doc.geometry.orientation.fine_angle_degrees = crop["angle"].as_f64().unwrap_or(0.0);
        }
        if let Some(effects) = value.get("effects") {
            doc.detail.sharpening.sharpening = effects["sharpening"].as_f64().unwrap_or(0.0);
            doc.detail.noise_reduction.noise_reduction =
                effects["noiseReduction"].as_f64().unwrap_or(0.0);
            doc.effects.post_crop.vignette = effects["vignette"].as_f64().unwrap_or(0.0);
            doc.effects.post_crop.grain = effects["grain"].as_f64().unwrap_or(0.0);
        }
        doc
    }

    /// Returns a neutral copy preserving crop, orientation, geometry, and optics
    /// for the press-and-hold "Before" (`\`) comparison.
    pub fn neutral_before_doc(&self) -> Self {
        let mut before = Self::default();
        before.geometry = self.geometry.clone();
        before.optics.manual_distortion = self.optics.manual_distortion;
        before.color.input_profile = self.color.input_profile.clone();
        before
    }

    pub fn is_edited(&self) -> bool {
        let default = Self::default();
        self.tone != default.tone
            || self.color.white_balance != default.color.white_balance
            || self.color.global != default.color.global
            || !self.color.point_color.adjustments.is_empty()
            || !self.color.mixer.is_neutral()
            || self.color.monochrome.enabled
            || self.color.grading != default.color.grading
            || self.optics.manual_distortion != 0.0
            || self.optics.defringe.amount != 0.0
            || self.geometry != default.geometry
            || !self.local.masks.is_empty()
            || !self.cleanup.components.is_empty()
            || self.presence != default.presence
            || self.detail != default.detail
            || self.effects != default.effects
    }

    pub fn sha256_key(&self) -> String {
        use sha2::{Digest, Sha256};
        let bytes = serde_json::to_vec(self).unwrap_or_default();
        let digest = Sha256::digest(&bytes);
        let mut out = String::with_capacity(64);
        for b in digest {
            out.push_str(&format!("{b:02x}"));
        }
        out
    }
}
