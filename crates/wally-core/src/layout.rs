//! Geometry for the "Blurred background" fit: the whole photo in front of a blurred,
//! enlarged copy of itself, so tall or square photos fill the screen without being cut off.
//!
//! Only the arithmetic lives here; drawing the picture is done by the app.

/// Where the parts of a blurred-background wallpaper go on a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlurLayout {
    /// Size of the sharp photo in front, keeping its shape and fitting inside the screen.
    pub foreground: (u32, u32),
    /// Top-left corner of the sharp photo, centred on the screen.
    pub offset: (u32, u32),
}

/// Lays out the whole `photo` (width, height) centred on a `screen` (width, height).
///
/// Zero sizes are treated as 1 pixel so a broken image or screen size can never divide by zero.
#[must_use]
pub fn blur_layout(photo: (u32, u32), screen: (u32, u32)) -> BlurLayout {
    let (pw, ph) = (u64::from(photo.0.max(1)), u64::from(photo.1.max(1)));
    let (sw, sh) = (u64::from(screen.0.max(1)), u64::from(screen.1.max(1)));
    // Fit inside: compare pw/ph with sw/sh without floating point.
    let (fw, fh) = if pw * sh > sw * ph {
        (sw, (ph * sw + pw / 2) / pw)
    } else {
        ((pw * sh + ph / 2) / ph, sh)
    };
    let (fw, fh) = (fw.clamp(1, sw), fh.clamp(1, sh));
    let to_u32 = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
    BlurLayout {
        foreground: (to_u32(fw), to_u32(fh)),
        offset: (to_u32((sw - fw) / 2), to_u32((sh - fh) / 2)),
    }
}

/// Whether a blurred background would actually show: `false` when the photo already has the
/// screen's shape (within 2%), because then plain Fill looks the same and needs no extra work.
#[must_use]
pub fn needs_blurred_background(photo: (u32, u32), screen: (u32, u32)) -> bool {
    let layout = blur_layout(photo, screen);
    let (sw, sh) = (u64::from(screen.0.max(1)), u64::from(screen.1.max(1)));
    let (fw, fh) = (
        u64::from(layout.foreground.0),
        u64::from(layout.foreground.1),
    );
    // Bars wider than 2% of the screen on either side.
    (sw - fw) * 50 > sw || (sh - fh) * 50 > sh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tall_photo_sits_in_the_middle_at_full_height() {
        let layout = blur_layout((1080, 1600), (1920, 1080));
        assert_eq!(layout.foreground, (729, 1080));
        assert_eq!(layout.offset, (595, 0));
    }

    #[test]
    fn a_wide_panorama_sits_in_the_middle_at_full_width() {
        let layout = blur_layout((4000, 1000), (1920, 1080));
        assert_eq!(layout.foreground, (1920, 480));
        assert_eq!(layout.offset, (0, 300));
    }

    #[test]
    fn a_photo_with_the_screens_shape_fills_it_exactly() {
        let layout = blur_layout((3840, 2160), (1920, 1080));
        assert_eq!(layout.foreground, (1920, 1080));
        assert_eq!(layout.offset, (0, 0));
        assert!(!needs_blurred_background((3840, 2160), (1920, 1080)));
        // 1920x1200 on a 1920x1080 screen leaves bars of 10%: worth blurring.
        assert!(needs_blurred_background((1920, 1200), (1920, 1080)));
        // A rounding pixel or two is not.
        assert!(!needs_blurred_background((1919, 1080), (1920, 1080)));
    }

    #[test]
    fn the_photo_never_spills_off_screen() {
        for photo in [(1, 1), (7, 3), (3, 7), (6000, 4000), (800, 3000), (0, 0)] {
            for screen in [(1920, 1080), (1080, 1920), (3440, 1440), (1, 1), (0, 0)] {
                let l = blur_layout(photo, screen);
                let (sw, sh) = (screen.0.max(1), screen.1.max(1));
                assert!(l.foreground.0 >= 1 && l.foreground.1 >= 1);
                assert!(l.offset.0 + l.foreground.0 <= sw, "{photo:?} on {screen:?}");
                assert!(l.offset.1 + l.foreground.1 <= sh, "{photo:?} on {screen:?}");
            }
        }
    }
}
