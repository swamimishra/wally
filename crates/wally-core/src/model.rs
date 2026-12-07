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
    /// Whether to run `--update` automatically at user logon and daily.
    pub start_at_logon: bool,
    /// Opt-in background mode: keep a system tray icon alive when closing the window.
    /// When `false` (default), closing the window exits completely for 0 MB idle RAM.
    pub background_tray_mode: bool,
}

impl Settings {
    /// Supported Bing market/region presets for UI pickers.
    pub const REGIONS: [&'static str; 8] = [
        "en-US", "en-IN", "en-GB", "de-DE", "fr-FR", "ja-JP", "zh-CN", "ROW",
    ];

    /// Supported rolling cache retention day presets.
    pub const RETENTION_PRESETS: [usize; 5] = [7, 14, 30, 60, 90];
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

/// Converts a Unix timestamp in seconds to a UTC `YYYY-MM-DD` string without heavy dependencies.
#[must_use]
pub fn iso_date_from_unix_secs(secs: u64) -> String {
    // Civil date from days since 1970-01-01 (Howard Hinnant algorithm).
    let days = (secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_unix_epoch_to_iso_dates() {
        assert_eq!(iso_date_from_unix_secs(0), "1970-01-01");
        // 2026-12-07T00:00:00Z = 1_796_601_600? Let's test a verified date: 2024-02-29T12:00:00Z = 1709208000.
        assert_eq!(iso_date_from_unix_secs(1_709_208_000), "2024-02-29");
    }
}
