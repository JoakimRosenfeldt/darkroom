use std::sync::Arc;

use darkroom_engine::image_pipeline::BgraFrame;
use gpui::{Hsla, RenderImage, rgb, rgb_to_hsla, rgba};
use image::{Frame, RgbaImage};
use smallvec::smallvec;

/// Exact Darkroom warm dark palette matching `app/globals.css`.
pub struct Theme;

impl Theme {
    pub fn canvas() -> Hsla {
        rgb_to_hsla(rgb(0x0f0d0c))
    }
    pub fn bg() -> Hsla {
        rgb_to_hsla(rgb(0x131110))
    }
    pub fn toolbar() -> Hsla {
        rgb_to_hsla(rgb(0x191614))
    }
    pub fn panel() -> Hsla {
        rgb_to_hsla(rgb(0x1b1917))
    }
    pub fn panel_raised() -> Hsla {
        rgb_to_hsla(rgb(0x232120))
    }
    pub fn panel_hover() -> Hsla {
        rgb_to_hsla(rgb(0x2b2827))
    }
    pub fn border() -> Hsla {
        rgb_to_hsla(rgb(0x3a3633))
    }
    pub fn border_subtle() -> Hsla {
        rgb_to_hsla(rgb(0x2e2b29))
    }
    pub fn text() -> Hsla {
        rgb_to_hsla(rgb(0xece7e3))
    }
    pub fn text_muted() -> Hsla {
        rgb_to_hsla(rgb(0xb9b1ab))
    }
    pub fn text_dim() -> Hsla {
        rgb_to_hsla(rgb(0xa09993))
    }
    pub fn text_faint() -> Hsla {
        rgb_to_hsla(rgb(0x98908a))
    }
    pub fn accent() -> Hsla {
        rgb_to_hsla(rgb(0x8fb8e0))
    }
    pub fn accent_hover() -> Hsla {
        rgb_to_hsla(rgb(0xa6c9ec))
    }
    pub fn accent_text() -> Hsla {
        rgb_to_hsla(rgb(0x14202a))
    }
    pub fn selection() -> Hsla {
        rgb_to_hsla(rgb(0x26313b))
    }
    pub fn danger() -> Hsla {
        rgb_to_hsla(rgb(0xe08a5f))
    }
    pub fn pick_bg() -> Hsla {
        rgb_to_hsla(rgb(0x2f3a2f))
    }
    pub fn pick_text() -> Hsla {
        rgb_to_hsla(rgb(0x8fd0a0))
    }
    pub fn reject_bg() -> Hsla {
        rgb_to_hsla(rgb(0x3c2925))
    }
    pub fn overlay_backdrop() -> Hsla {
        rgb_to_hsla(rgba(0x000000aa))
    }
    pub fn rejected_scrim() -> Hsla {
        rgb_to_hsla(rgba(0x0f0d0c8c))
    }
    pub fn mask_cyan() -> Hsla {
        rgb_to_hsla(rgba(0x70d7ff6b))
    }

    pub fn hist_red() -> Hsla {
        rgb_to_hsla(rgba(0xd9564ad9))
    }
    pub fn hist_green() -> Hsla {
        rgb_to_hsla(rgba(0x5cb073d9))
    }
    pub fn hist_blue() -> Hsla {
        rgb_to_hsla(rgba(0x4f8fc0d9))
    }

    pub fn curve_rgb() -> Hsla {
        rgb_to_hsla(rgb(0xece7e3))
    }
    pub fn curve_red() -> Hsla {
        rgb_to_hsla(rgb(0xef6767))
    }
    pub fn curve_green() -> Hsla {
        rgb_to_hsla(rgb(0x62c979))
    }
    pub fn curve_blue() -> Hsla {
        rgb_to_hsla(rgb(0x69a7f5))
    }

    pub fn color_label(label: &str) -> Hsla {
        match label {
            "red" => rgb_to_hsla(rgb(0xe74c3c)),
            "yellow" => rgb_to_hsla(rgb(0xf1c40f)),
            "green" => rgb_to_hsla(rgb(0x2ecc71)),
            "blue" => rgb_to_hsla(rgb(0x3498db)),
            "purple" => rgb_to_hsla(rgb(0x9b59b6)),
            _ => Self::text_dim(),
        }
    }
}

pub const COLOR_LABELS: [&str; 5] = ["red", "yellow", "green", "blue", "purple"];

/// Wraps a BGRA8 pixel buffer into a GPUI `Arc<RenderImage>` with zero extra channel swizzling.
pub fn bgra_frame_to_render_image(frame: &BgraFrame) -> Option<Arc<RenderImage>> {
    bgra_vec_to_render_image(frame.width, frame.height, frame.bgra.as_ref().clone())
}

pub fn bgra_vec_to_render_image(
    width: u32,
    height: u32,
    bgra: Vec<u8>,
) -> Option<Arc<RenderImage>> {
    let img = RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(img)])))
}
