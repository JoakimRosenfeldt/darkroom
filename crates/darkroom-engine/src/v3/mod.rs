pub mod analysis;
pub mod curves;
pub mod document;
pub mod geometry;
pub mod masking;
pub mod renderer;
pub mod shaders;
pub mod xmp;

pub use analysis::{
    AutoToneProposal, AutoToneValues, ChannelClipping, ChannelHistogram, DisplayAnalysis,
    HdrHeadroomResult, SdrClipping, analyze_display_bgra8, analyze_display_rgba8,
    analyze_scene_headroom, analyze_tone_input_and_propose_auto_tone,
};
pub use document::*;
pub use geometry::{
    CanonicalGeometry, GeometryCrop, GeometryPoint, Homography, IDENTITY_HOMOGRAPHY,
    cropped_output_dimensions, invert_homography, manual_perspective_homography,
    map_output_to_stored, oriented_dimensions, resolve_constrained_crop,
};
pub use masking::{MaskRasterMatte, evaluate_mask, local_adjustments_are_neutral};
pub use renderer::{
    OutputPixelFormat, RenderQuality, RenderRegion, RenderResult, RenderSource, RenderSourceColor,
    RenderSourcePixels, V3RenderEngine,
};
