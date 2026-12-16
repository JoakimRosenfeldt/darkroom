use std::borrow::Cow;

use gpui::{AssetSource, Hsla, Result, SharedString, Svg, prelude::*, px, svg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum IconName {
    Folder,
    Grid,
    DynamicGrid,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    ChevronDown,
    Album,
    Plus,
    Trash,
    Archive,
    Crop,
    Sliders,
    Info,
    Mask,
    Eye,
    EyeOff,
    Copy,
    Rotate,
    Gear,
}

impl IconName {
    pub fn path(self) -> &'static str {
        match self {
            Self::Folder => "icons/folder.svg",
            Self::Grid => "icons/grid.svg",
            Self::DynamicGrid => "icons/dynamic-grid.svg",
            Self::ChevronLeft => "icons/chevron-left.svg",
            Self::ChevronRight => "icons/chevron-right.svg",
            Self::ChevronUp => "icons/chevron-up.svg",
            Self::ChevronDown => "icons/chevron-down.svg",
            Self::Album => "icons/album.svg",
            Self::Plus => "icons/plus.svg",
            Self::Trash => "icons/trash.svg",
            Self::Archive => "icons/archive.svg",
            Self::Crop => "icons/crop.svg",
            Self::Sliders => "icons/sliders.svg",
            Self::Info => "icons/info.svg",
            Self::Mask => "icons/mask.svg",
            Self::Eye => "icons/eye.svg",
            Self::EyeOff => "icons/eye-off.svg",
            Self::Copy => "icons/copy.svg",
            Self::Rotate => "icons/rotate.svg",
            Self::Gear => "icons/gear.svg",
        }
    }

    fn svg_bytes(self) -> &'static [u8] {
        match self {
            Self::Folder => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff"><path d="M1.5 3A1.5 1.5 0 0 0 0 4.5v8A1.5 1.5 0 0 0 1.5 14h13a1.5 1.5 0 0 0 1.5-1.5v-6A1.5 1.5 0 0 0 14.5 5H8.707L7.354 3.646A.5.5 0 0 0 7 3.5H1.5z"/></svg>"##,
            Self::Grid => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff"><path d="M1 2.5A1.5 1.5 0 0 1 2.5 1h3A1.5 1.5 0 0 1 7 2.5v3A1.5 1.5 0 0 1 5.5 7h-3A1.5 1.5 0 0 1 1 5.5v-3zm8 0A1.5 1.5 0 0 1 10.5 1h3A1.5 1.5 0 0 1 15 2.5v3A1.5 1.5 0 0 1 13.5 7h-3A1.5 1.5 0 0 1 9 5.5v-3zm-8 8A1.5 1.5 0 0 1 2.5 9h3A1.5 1.5 0 0 1 7 10.5v3A1.5 1.5 0 0 1 5.5 15h-3A1.5 1.5 0 0 1 1 13.5v-3zm8 0A1.5 1.5 0 0 1 10.5 9h3A1.5 1.5 0 0 1 15 10.5v3A1.5 1.5 0 0 1 13.5 15h-3A1.5 1.5 0 0 1 9 13.5v-3z"/></svg>"##,
            Self::DynamicGrid => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff"><path d="M1 3.5A1.5 1.5 0 0 1 2.5 2h4A1.5 1.5 0 0 1 8 3.5v9A1.5 1.5 0 0 1 6.5 14h-4A1.5 1.5 0 0 1 1 12.5v-9zM9 3.5A1.5 1.5 0 0 1 10.5 2h3A1.5 1.5 0 0 1 15 3.5v9a1.5 1.5 0 0 1-1.5 1.5h-3A1.5 1.5 0 0 1 9 12.5v-9z"/></svg>"##,
            Self::ChevronLeft => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff"><path fill-rule="evenodd" d="M11.354 1.646a.5.5 0 0 1 0 .708L5.707 8l5.647 5.646a.5.5 0 0 1-.708.708l-6-6a.5.5 0 0 1 0-.708l6-6a.5.5 0 0 1 .708 0z"/></svg>"##,
            Self::ChevronRight => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff"><path fill-rule="evenodd" d="M4.646 1.646a.5.5 0 0 1 .708 0l6 6a.5.5 0 0 1 0 .708l-6 6a.5.5 0 0 1-.708-.708L10.293 8 4.646 2.354a.5.5 0 0 1 0-.708z"/></svg>"##,
            Self::ChevronUp => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="m3.5 10 4.5-4.5 4.5 4.5"/></svg>"##,
            Self::ChevronDown => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="m3.5 6 4.5 4.5L12.5 6"/></svg>"##,
            Self::Album => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff"><path d="M2 2.5A1.5 1.5 0 0 1 3.5 1h9A1.5 1.5 0 0 1 14 2.5v11a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 13.5v-11zM3.5 2a.5.5 0 0 0-.5.5v11a.5.5 0 0 0 .5.5h9a.5.5 0 0 0 .5-.5v-11a.5.5 0 0 0-.5-.5h-9z"/><path d="M5 5.5a1.5 1.5 0 1 1 3 0 1.5 1.5 0 0 1-3 0zm7 0a1.5 1.5 0 1 1 3 0 1.5 1.5 0 0 1-3 0zM5 10.5a1.5 1.5 0 1 1 3 0 1.5 1.5 0 0 1-3 0zm7 0a1.5 1.5 0 1 1 3 0 1.5 1.5 0 0 1-3 0z"/></svg>"##,
            Self::Plus => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff"><path d="M8 4a.5.5 0 0 1 .5.5v3h3a.5.5 0 0 1 0 1h-3v3a.5.5 0 0 1-1 0v-3h-3a.5.5 0 0 1 0-1h3v-3A.5.5 0 0 1 8 4z"/></svg>"##,
            Self::Trash => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff"><path d="M5.5 5.5A.5.5 0 0 1 6 6v6a.5.5 0 0 1-1 0V6a.5.5 0 0 1 .5-.5zm2.5 0a.5.5 0 0 1 .5.5v6a.5.5 0 0 1-1 0V6a.5.5 0 0 1 .5-.5zm3 .5a.5.5 0 0 0-1 0v6a.5.5 0 0 0 1 0V6z"/><path fill-rule="evenodd" d="M14.5 3a1 1 0 0 1-1 1H13v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V4h-.5a1 1 0 0 1 0-2h3.086a1 1 0 0 1 .707.293L7.414 4H14.5a1 1 0 0 1 1 1zM4 4v9a1 1 0 0 0 1 1h6a1 1 0 0 0 1-1V4H4z"/></svg>"##,
            Self::Archive => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff"><path d="M14.5 3h-13A1.5 1.5 0 0 0 0 4.5v2A1.5 1.5 0 0 0 1.5 8h13A1.5 1.5 0 0 0 16 6.5v-2A1.5 1.5 0 0 0 14.5 3zM1.5 4a.5.5 0 0 1 .5-.5h13a.5.5 0 0 1 .5.5v2a.5.5 0 0 1-.5.5h-13a.5.5 0 0 1-.5-.5V4z"/><path fill-rule="evenodd" d="M2 8.5A1.5 1.5 0 0 1 3.5 7h9A1.5 1.5 0 0 1 14 8.5v5A1.5 1.5 0 0 1 12.5 15h-9A1.5 1.5 0 0 1 2 13.5v-5zm1.5-.5a.5.5 0 0 0-.5.5v5a.5.5 0 0 0 .5.5h9a.5.5 0 0 0 .5-.5v-5a.5.5 0 0 0-.5-.5h-9z"/></svg>"##,
            Self::Crop => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff"><path fill-rule="evenodd" d="M1.5 1a.5.5 0 0 0-.5.5v3a.5.5 0 0 0 1 0V2.707l7.146 7.147a.5.5 0 0 0 .708-.708L2.707 2H4.5a.5.5 0 0 0 0-1h-3zm11 0a.5.5 0 0 0-.5.5v3a.5.5 0 0 0 1 0V2.707l-7.146 7.147a.5.5 0 0 0 .708.708L13.293 2H11.5a.5.5 0 0 0 0-1h3zm-11 11a.5.5 0 0 0-.5.5v3a.5.5 0 0 0 .5.5h3a.5.5 0 0 0 0-1H2.707l7.147-7.146a.5.5 0 0 0-.708-.708L2 13.293V11.5a.5.5 0 0 0-1 0v3zm11-.5a.5.5 0 0 1 .5-.5h3a.5.5 0 0 1 .5.5v3a.5.5 0 0 1-.5.5h-3a.5.5 0 0 1 0-1h1.793l-7.147-7.146a.5.5 0 0 1 .708-.708L14 13.293V11.5a.5.5 0 0 1-.5-.5z"/></svg>"##,
            Self::Sliders => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff"><path fill-rule="evenodd" d="M11.5 2a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3zM9.05 3a2.5 2.5 0 1 1 4.9 0H14.5a.5.5 0 0 1 0 1h-.55a2.5 2.5 0 1 1-4.9 0H1.5a.5.5 0 0 1 0-1h7.55zM2.5 7a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3zM1.05 8a2.5 2.5 0 1 1 4.9 0H14.5a.5.5 0 0 1 0 1H5.95a2.5 2.5 0 1 1-4.9 0H1.5a.5.5 0 0 1 0-1h-.45zM11.5 12a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3zM9.05 13a2.5 2.5 0 1 1 4.9 0H14.5a.5.5 0 0 1 0 1h-.55a2.5 2.5 0 1 1-4.9 0H1.5a.5.5 0 0 1 0-1h7.55z"/></svg>"##,
            Self::Info => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#ffffff"><path d="M8 15A7 7 0 1 1 8 1a7 7 0 0 1 0 14zm0 1A8 8 0 1 0 8 0a8 8 0 0 0 0 16z"/><path d="m8.93 6.588-2.29.287-.082.38.45.083c.294.07.352.118.381.218l.11.48.054 1.001h.002l.002.002v.002h.5v-.003l.002-.002.002-.002.11-.48.382-.218.45-.083.082-.38L8 5.994 8.93 6.588zM9 9.5a1 1 0 1 1-2 0 1 1 0 0 1 2 0z"/></svg>"##,
            Self::Mask => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.2"><path d="M8 1.5 13.5 4v4.5c0 3-2.35 5.15-5.5 6-3.15-.85-5.5-3-5.5-6V4L8 1.5Z"/><path d="M5.25 8.75c.9-1.35 1.75-2.05 2.75-2.05s1.85.7 2.75 2.05"/><path d="M5.3 10.65h5.4"/></svg>"##,
            Self::Eye => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.2"><path d="M1.5 8s2.15-3.25 6.5-3.25S14.5 8 14.5 8 12.35 11.25 8 11.25 1.5 8 1.5 8Z"/><circle cx="8" cy="8" r="1.55"/></svg>"##,
            Self::EyeOff => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.2"><path d="M2 2.2 14 13.8"/><path d="M6.1 4.9A7.6 7.6 0 0 1 8 4.75c4.35 0 6.5 3.25 6.5 3.25a10.3 10.3 0 0 1-2.25 2.25M4.25 5.75C2.45 6.55 1.5 8 1.5 8s2.15 3.25 6.5 3.25c.7 0 1.34-.1 1.9-.25"/><path d="M6.75 6.75a1.8 1.8 0 0 0 2.5 2.5"/></svg>"##,
            Self::Copy => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.2"><rect x="5" y="2.5" width="8.5" height="10" rx="1.2"/><path d="M3 5.25V13a1.5 1.5 0 0 0 1.5 1.5h5.25"/></svg>"##,
            Self::Rotate => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"><path d="M3.25 6.2A5 5 0 1 1 4.5 11.5"/><path d="M3.25 2.9v3.3h3.3"/></svg>"##,
            Self::Gear => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.5"><path d="m9 3-.6 2.3-2 .9-2.1-.7-2 3.5 1.6 1.6v2.8L2.3 15l2 3.5 2.1-.7 2 .9L9 21h4l.6-2.3 2-.9 2.1.7 2-3.5-1.6-1.6v-2.8L19.7 9l-2-3.5-2.1.7-2-.9L13 3Z"/><circle cx="11" cy="12" r="3"/></svg>"##,
        }
    }

    const ALL: [IconName; 20] = [
        Self::Folder,
        Self::Grid,
        Self::DynamicGrid,
        Self::ChevronLeft,
        Self::ChevronRight,
        Self::ChevronUp,
        Self::ChevronDown,
        Self::Album,
        Self::Plus,
        Self::Trash,
        Self::Archive,
        Self::Crop,
        Self::Sliders,
        Self::Info,
        Self::Mask,
        Self::Eye,
        Self::EyeOff,
        Self::Copy,
        Self::Rotate,
        Self::Gear,
    ];
}

pub struct EmbeddedAssets;

impl AssetSource for EmbeddedAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        for icon in IconName::ALL {
            if icon.path() == path {
                return Ok(Some(Cow::Borrowed(icon.svg_bytes())));
            }
        }
        Ok(None)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(IconName::ALL
            .iter()
            .filter(|i| path.is_empty() || i.path().starts_with(path))
            .map(|i| SharedString::from(i.path()))
            .collect())
    }
}

/// Renders a crisp vector SVG icon tinted to `color` at `size_px × size_px`.
pub fn icon(name: IconName, size_px: f32, color: Hsla) -> Svg {
    svg()
        .path(name.path())
        .size(px(size_px))
        .text_color(color)
        .flex_shrink_0()
}
