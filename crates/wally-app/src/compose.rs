//! Draws the "Blurred background" wallpaper: the whole photo, sharp, in front of a blurred and
//! slightly darkened copy of itself that fills the screen.

use std::path::{Path, PathBuf};

use image::{DynamicImage, RgbImage, imageops, imageops::FilterType};
use wally_core::{FitMode, blur_layout, needs_blurred_background};
use wally_platform::WallpaperBackend;

use crate::storage::{AppStorage, StorageError};

/// Folder (inside Wally's data folder) for the one drawn wallpaper currently in use.
const COMPOSED_DIR: &str = "cache/composed";
/// The background is blurred at 1/16 of the screen size, which looks the same as blurring the
/// full picture and takes a few milliseconds instead of seconds on a 4K screen.
const BACKGROUND_SHRINK: u32 = 16;
const BACKGROUND_BLUR_SIGMA: f32 = 3.0;
/// The background is darkened a little so the sharp photo stands out.
const BACKGROUND_BRIGHTNESS: f32 = 0.78;

/// Draws `photo` centred on a blurred copy of itself, at `screen` size.
#[must_use]
pub fn blurred_background(photo: &DynamicImage, screen: (u32, u32)) -> RgbImage {
    let (sw, sh) = (screen.0.max(1), screen.1.max(1));
    let small = (
        (sw / BACKGROUND_SHRINK).max(8),
        (sh / BACKGROUND_SHRINK).max(8),
    );
    let mut background = photo
        .resize_to_fill(small.0, small.1, FilterType::Triangle)
        .to_rgb8();
    background = imageops::blur(&background, BACKGROUND_BLUR_SIGMA);
    for pixel in background.pixels_mut() {
        for channel in &mut pixel.0 {
            // Values stay within 0..=255 because the factor is below 1.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                *channel = (f32::from(*channel) * BACKGROUND_BRIGHTNESS) as u8;
            }
        }
    }
    let mut canvas = imageops::resize(&background, sw, sh, FilterType::Triangle);

    let layout = blur_layout((photo.width(), photo.height()), (sw, sh));
    let front = photo
        .resize_exact(
            layout.foreground.0,
            layout.foreground.1,
            FilterType::Lanczos3,
        )
        .to_rgb8();
    imageops::replace(
        &mut canvas,
        &front,
        i64::from(layout.offset.0),
        i64::from(layout.offset.1),
    );
    canvas
}

/// Sets `photo_path` as the wallpaper with `fit`. For [`FitMode::Blur`], first draws the
/// blurred-background picture for the largest screen, saves it in Wally's data folder and sets
/// that with Fill. When the photo already has the screen's shape, or drawing fails, the photo
/// itself is set with Fill, so the wallpaper still changes.
///
/// `key` names the drawn file (the photo's ID). Each photo gets its own file name because
/// macOS and some Linux desktops ignore a new picture saved under the same name.
///
/// # Errors
/// Returns the platform error when the desktop refuses the wallpaper.
pub fn set_wallpaper(
    storage: &AppStorage,
    backend: &dyn WallpaperBackend,
    photo_path: &Path,
    key: &str,
    fit: FitMode,
) -> Result<(), wally_platform::PlatformError> {
    if fit != FitMode::Blur {
        return backend.set_wallpaper(photo_path, fit);
    }
    let screen = backend.largest_monitor_dimensions().unwrap_or((1920, 1080));
    match draw_and_save(storage, photo_path, key, screen) {
        Ok(Some(drawn)) => backend.set_wallpaper(&drawn, FitMode::Fill),
        Ok(None) => backend.set_wallpaper(photo_path, FitMode::Fill),
        Err(err) => {
            eprintln!("wally: could not draw the blurred background ({err}); using Fill");
            backend.set_wallpaper(photo_path, FitMode::Fill)
        }
    }
}

/// Draws the picture and saves it, removing the previous one. `Ok(None)` means no drawing was
/// needed because the photo already fits the screen.
fn draw_and_save(
    storage: &AppStorage,
    photo_path: &Path,
    key: &str,
    screen: (u32, u32),
) -> Result<Option<PathBuf>, ComposeError> {
    let photo = image::ImageReader::open(photo_path)?
        .with_guessed_format()?
        .decode()?;
    if !needs_blurred_background((photo.width(), photo.height()), screen) {
        return Ok(None);
    }
    let drawn = blurred_background(&photo, screen);
    let name = format!(
        "{}_{}x{}.jpg",
        safe_name(key),
        screen.0.max(1),
        screen.1.max(1)
    );
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90).encode_image(&drawn)?;
    let relative = format!("{COMPOSED_DIR}/{name}");
    let path = storage.write_asset(&relative, bytes.get_ref())?;
    remove_others(&storage.resolve(COMPOSED_DIR), &name);
    Ok(Some(path))
}

/// Keeps only the picture in use, so drawn wallpapers never pile up.
fn remove_others(dir: &Path, keep: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.file_name().and_then(|n| n.to_str()) != Some(keep) {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn safe_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    if cleaned.is_empty() {
        String::from("wallpaper")
    } else {
        cleaned
    }
}

#[derive(Debug, thiserror::Error)]
enum ComposeError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Image(#[from] image::ImageError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use image::Rgb;

    use super::*;

    /// A tall photo: red on top, blue at the bottom.
    fn tall_photo() -> DynamicImage {
        let mut img = RgbImage::new(300, 600);
        for (_, y, pixel) in img.enumerate_pixels_mut() {
            *pixel = if y < 300 {
                Rgb([220, 20, 20])
            } else {
                Rgb([20, 20, 220])
            };
        }
        DynamicImage::ImageRgb8(img)
    }

    #[test]
    fn draws_the_whole_photo_in_the_middle_on_a_darker_blurred_copy() {
        let out = blurred_background(&tall_photo(), (800, 400));
        assert_eq!(out.dimensions(), (800, 400));
        // The sharp photo is 200 wide, from x=300 to x=500, at full height.
        let top_middle = out.get_pixel(400, 50);
        let bottom_middle = out.get_pixel(400, 350);
        assert!(top_middle[0] > 200 && top_middle[2] < 60, "{top_middle:?}");
        assert!(
            bottom_middle[2] > 200 && bottom_middle[0] < 60,
            "{bottom_middle:?}"
        );
        // The sides are the blurred copy: coloured by the photo, but darker than it.
        let side = out.get_pixel(40, 200);
        assert!(
            side.0.iter().any(|c| *c > 20),
            "side is not black: {side:?}"
        );
        assert!(side.0.iter().all(|c| *c < 200), "side is darker: {side:?}");
    }

    struct FakeBackend {
        screen: (u32, u32),
        set: RefCell<Vec<(PathBuf, FitMode)>>,
    }

    impl WallpaperBackend for FakeBackend {
        fn set_wallpaper(
            &self,
            image_path: &Path,
            fit_mode: FitMode,
        ) -> Result<(), wally_platform::PlatformError> {
            self.set
                .borrow_mut()
                .push((image_path.to_path_buf(), fit_mode));
            Ok(())
        }

        fn largest_monitor_dimensions(&self) -> Result<(u32, u32), wally_platform::PlatformError> {
            Ok(self.screen)
        }
    }

    fn temp_storage(tag: &str) -> (AppStorage, PathBuf) {
        let root = std::env::temp_dir().join(format!("wally-compose-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        (AppStorage::from_root(root.clone()), root)
    }

    #[test]
    fn blur_sets_a_drawn_picture_and_keeps_only_the_latest() {
        let (storage, root) = temp_storage("latest");
        let photo = root.join("tall.png");
        tall_photo().save(&photo).unwrap();
        let backend = FakeBackend {
            screen: (640, 360),
            set: RefCell::new(Vec::new()),
        };

        set_wallpaper(&storage, &backend, &photo, "photo/one", FitMode::Blur).unwrap();
        set_wallpaper(&storage, &backend, &photo, "photo-two", FitMode::Blur).unwrap();

        let set = backend.set.borrow();
        assert_eq!(set.len(), 2);
        assert!(set.iter().all(|(_, fit)| *fit == FitMode::Fill));
        let latest = &set[1].0;
        assert!(latest.ends_with("cache/composed/photo-two_640x360.jpg"));
        let drawn = image::open(latest).unwrap();
        assert_eq!((drawn.width(), drawn.height()), (640, 360));
        // The first drawn picture was removed; the photo itself is untouched.
        assert!(!set[0].0.exists());
        assert!(set[0].0.ends_with("cache/composed/photo_one_640x360.jpg"));
        assert!(photo.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn other_fit_modes_and_photos_that_already_fit_are_set_as_they_are() {
        let (storage, root) = temp_storage("as-is");
        let photo = root.join("tall.png");
        tall_photo().save(&photo).unwrap();
        let backend = FakeBackend {
            screen: (300, 600),
            set: RefCell::new(Vec::new()),
        };
        set_wallpaper(&storage, &backend, &photo, "a", FitMode::Fit).unwrap();
        // The photo has the screen's shape, so nothing is drawn.
        set_wallpaper(&storage, &backend, &photo, "a", FitMode::Blur).unwrap();
        // A file that can't be read still changes the wallpaper, with Fill.
        let broken = root.join("broken.jpg");
        std::fs::write(&broken, b"not a picture").unwrap();
        set_wallpaper(&storage, &backend, &broken, "b", FitMode::Blur).unwrap();
        assert_eq!(
            *backend.set.borrow(),
            vec![
                (photo.clone(), FitMode::Fit),
                (photo, FitMode::Fill),
                (broken, FitMode::Fill)
            ]
        );
        assert!(!root.join("cache/composed").exists());
        let _ = std::fs::remove_dir_all(root);
    }
}
