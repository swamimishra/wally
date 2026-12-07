//! Core domain types shared across the CLI, background updater, and UI.

use serde::{Deserialize, Serialize};

/// Supported wallpaper source backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PhotoSourceId {
    /// Microsoft Bing daily wallpaper feed (dev / personal dogfooding).
    #[default]
    Bing,
    /// Wikimedia Commons Picture of the Day (planned public release default).
    WikimediaPotd,
}

impl PhotoSourceId {
    /// Returns a human-friendly display name for the UI.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Bing => "Bing Daily Photo",
            Self::WikimediaPotd => "Wikimedia Commons POTD",
        }
    }
}

/// Attribution and licensing metadata attached to a photo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoLicense {
    /// Short license label (e.g., `"Bing Desktop Wallpaper"` or `"CC BY-SA 4.0"`).
    pub label: String,
    /// Optional URL to the source page or license deed.
    pub source_url: Option<String>,
}

/// Normalized wallpaper entry produced by any [`crate::PhotoSource`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoEntry {
    /// Stable identifier within the source (e.g. `"20261207_en-US"` or file slug).
    pub id: String,
    /// ISO date string (`YYYY-MM-DD`).
    pub date: String,
    /// Originating source backend.
    pub source: PhotoSourceId,
    /// Display title for the photo.
    pub title: String,
    /// Optional geographic location label.
    pub location: Option<String>,
    /// Photographer / agency credit.
    pub credit: String,
    /// Direct image URL tailored to the target display resolution.
    pub image_url: String,
    /// Licensing and attribution details.
    pub license: PhotoLicense,
}

/// Windows/desktop wallpaper placement style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FitMode {
    /// Scale and crop to fill the entire display without bars.
    #[default]
    Fill,
    /// Scale to fit inside the display while preserving aspect ratio.
    Fit,
    /// Stretch to fill display dimensions regardless of aspect ratio.
    Stretch,
    /// Repeat image across the display.
    Tile,
    /// Center image at original pixel size.
    Center,
    /// Span a single image across multiple monitors.
    Span,
}

impl FitMode {
    /// Returns all supported fit modes in UI display order.
    pub const ALL: [Self; 6] = [
        Self::Fill,
        Self::Fit,
        Self::Stretch,
        Self::Tile,
        Self::Center,
        Self::Span,
    ];

    /// Human-readable label for settings UI.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fill => "Fill",
            Self::Fit => "Fit",
            Self::Stretch => "Stretch",
            Self::Tile => "Tile",
            Self::Center => "Center",
            Self::Span => "Span",
        }
    }
}

impl std::fmt::Display for FitMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// Controls whether automatic `--update` runs overwrite the active desktop wallpaper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PinState {
    /// Automatic updates apply today's photo across monitors.
    #[default]
    Auto,
    /// Keep the pinned photo active even as new days are cached in the background.
    Pinned,
}

/// Persistent user configuration stored in `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Active photo feed.
    pub source: PhotoSourceId,
    /// Locale/market code for regional feeds (e.g., `"en-US"`, `"en-IN"`).
    pub region: String,
    /// Preferred wallpaper placement mode.
    pub fit_mode: FitMode,
    /// Number of daily photos to retain in the rolling cache.
    pub retention_days: usize,
    /// Whether to also update the lock screen when supported.
    pub set_lock_screen: bool,
    /// Whether to run `--update` automatically at user logon.
    pub start_at_logon: bool,
    /// Opt-in background mode: keep a system tray icon alive when closing the window.
    /// When `false` (default), closing the window exits completely for 0 MB idle RAM.
    pub background_tray_mode: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            source: PhotoSourceId::Bing,
            region: String::from("en-US"),
            fit_mode: FitMode::Fill,
            retention_days: 30,
            set_lock_screen: false,
            start_at_logon: true,
            background_tray_mode: false,
        }
    }
}
