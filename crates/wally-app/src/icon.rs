//! Embedded application icon decoded once from a compact 64x64 PNG asset.

use iced::{widget::image as iced_image, window};
use image::ImageFormat;

const EMBEDDED_ICON_PNG: &[u8] = include_bytes!("../../../assets/wally-icon-64.png");

/// Decodes the embedded 64x64 PNG logo into raw `(rgba, width, height)`.
#[must_use]
pub fn load_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory_with_format(EMBEDDED_ICON_PNG, ImageFormat::Png).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((rgba.into_raw(), w, h))
}

/// Builds an [`iced::window::Icon`] for the titlebar and Windows taskbar.
#[must_use]
pub fn window_icon() -> Option<window::Icon> {
    let (rgba, w, h) = load_rgba()?;
    window::icon::from_rgba(rgba, w, h).ok()
}

/// Builds a [`iced_image::Handle`] for displaying the logo inside UI views.
#[must_use]
pub fn ui_handle() -> iced_image::Handle {
    iced_image::Handle::from_bytes(EMBEDDED_ICON_PNG)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_logo_decodes_to_64x64_rgba() {
        let (rgba, w, h) = load_rgba().expect("embedded icon should decode");
        assert_eq!((w, h), (64, 64));
        assert_eq!(rgba.len(), 64 * 64 * 4);
    }
}
