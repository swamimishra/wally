//! Core domain types shared across the CLI, background updater, and UI.

use serde::{Deserialize, Serialize};

/// Supported wallpaper source backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PhotoSourceId {
    /// Microsoft Bing daily wallpaper feed (dev / personal dogfooding).
    #[default]
    Bing,
    /// User-imported local wallpapers ("My collections").
    Local,
    /// Wikimedia Commons Picture of the Day (planned public release default).
    WikimediaPotd,
}

impl PhotoSourceId {
    /// Returns a human-friendly display name for the UI.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Bing => "Bing Daily Photo",
            Self::Local => "My Collection",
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

impl PhotoEntry {
    /// Returns a canonical deduplication key stable across Bing markets and resolutions.
    ///
    /// For example, both `OHR.EmperorAntarctica_EN-US687..._1920x1080.jpg` and
    /// `OHR.EmperorAntarctica_EN-IN797..._UHD.jpg` resolve to `"ohr:emperorantarctica"`.
    #[must_use]
    pub fn canonical_media_key(&self) -> String {
        if self.source == PhotoSourceId::Local {
            return format!("local:{}", self.id);
        }
        if let Some(slug) = extract_bing_ohr_slug(&self.image_url) {
            return format!("ohr:{slug}");
        }
        format!("url:{}", self.image_url.trim().to_ascii_lowercase())
    }
}

fn extract_bing_ohr_slug(image_url: &str) -> Option<String> {
    let lower = image_url.to_ascii_lowercase();
    let idx = lower.find("id=ohr.")?;
    let rest = &lower[idx + "id=ohr.".len()..];
    let id_part = rest.split('&').next().unwrap_or(rest);
    let stem = id_part
        .strip_suffix(".jpg")
        .or_else(|| id_part.strip_suffix(".png"))
        .or_else(|| id_part.strip_suffix(".webp"))
        .unwrap_or(id_part);

    let mut kept_parts: Vec<&str> = Vec::new();
    for segment in stem.split('_') {
        if !kept_parts.is_empty() && is_bing_variant_segment(segment) {
            break;
        }
        kept_parts.push(segment);
    }

    let slug = kept_parts.join("_");
    (!slug.is_empty()).then_some(slug)
}

fn is_bing_variant_segment(segment: &str) -> bool {
    if segment == "uhd" || segment == "1920x1080" {
        return true;
    }
    if let Some(digits) = segment.strip_prefix("row")
        && !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
    {
        return true;
    }
    let bytes = segment.as_bytes();
    bytes.len() >= 6
        && bytes[0].is_ascii_alphabetic()
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b'-'
        && bytes[3].is_ascii_alphabetic()
        && bytes[4].is_ascii_alphabetic()
        && bytes[5..].iter().all(u8::is_ascii_digit)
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

/// Application color theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    /// Automatically follow Windows app light/dark setting (`AppsUseLightTheme`).
    #[default]
    System,
    /// Always use light Fluent theme.
    Light,
    /// Always use dark Fluent theme.
    Dark,
}

impl ThemePreference {
    /// All supported theme preferences in display order.
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// Human-readable label for settings UI.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "Windows default",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

impl std::fmt::Display for ThemePreference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// Periodic offline wallpaper rotation cadence across cached photos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RotationInterval {
    /// Apply only daily updates (no intra-day rotation).
    #[default]
    Daily,
    /// Rotate cached wallpapers every hour.
    Every1Hour,
    /// Rotate cached wallpapers every 3 hours.
    Every3Hours,
    /// Rotate cached wallpapers every 6 hours.
    Every6Hours,
    /// Rotate cached wallpapers every 12 hours.
    Every12Hours,
}

impl RotationInterval {
    /// All supported rotation presets in UI display order.
    pub const ALL: [Self; 5] = [
        Self::Daily,
        Self::Every1Hour,
        Self::Every3Hours,
        Self::Every6Hours,
        Self::Every12Hours,
    ];

    /// Interval in hours, or `0` when intra-day rotation is disabled.
    #[must_use]
    pub const fn hours(self) -> u32 {
        match self {
            Self::Daily => 0,
            Self::Every1Hour => 1,
            Self::Every3Hours => 3,
            Self::Every6Hours => 6,
            Self::Every12Hours => 12,
        }
    }

    /// Human-readable label for settings UI.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Daily => "Daily (Off)",
            Self::Every1Hour => "Every 1 hour",
            Self::Every3Hours => "Every 3 hours",
            Self::Every6Hours => "Every 6 hours",
            Self::Every12Hours => "Every 12 hours",
        }
    }
}

impl std::fmt::Display for RotationInterval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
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
    /// Automatically skip and deduplicate identical images served across different markets.
    pub deduplicate_photos: bool,
    /// Preferred UI color theme (`System`, `Light`, or `Dark`).
    pub theme_mode: ThemePreference,
    /// Periodic intra-day wallpaper rotation interval (`Daily` disables rotation).
    pub rotation_interval: RotationInterval,
}

impl Settings {
    /// Representative regional Bing market hubs ordered with English metadata preferred first.
    ///
    /// Probing these hubs across Bing's 15-day archive covers every unique global Bing image
    /// without per-market user configuration clutter.
    pub const GLOBAL_BING_MARKETS: [&'static str; 9] = [
        "en-US", "en-IN", "en-GB", "en-AU", "zh-CN", "ja-JP", "de-DE", "fr-FR", "ROW",
    ];

    /// Supported Bing market/region presets kept for CLI compatibility.
    pub const REGIONS: [&'static str; 8] = [
        "en-US", "en-IN", "en-GB", "de-DE", "fr-FR", "ja-JP", "zh-CN", "ROW",
    ];

    /// Supported rolling cache retention day presets.
    pub const RETENTION_PRESETS: [usize; 4] = [15, 30, 60, 90];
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
            deduplicate_photos: true,
            theme_mode: ThemePreference::System,
            rotation_interval: RotationInterval::Daily,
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
        // 2024-02-29T12:00:00Z = 1709208000.
        assert_eq!(iso_date_from_unix_secs(1_709_208_000), "2024-02-29");
    }

    #[test]
    fn extracts_canonical_media_key_across_bing_markets() {
        let mk_entry = |url: &str| PhotoEntry {
            id: String::from("x"),
            date: String::from("2026-12-01"),
            source: PhotoSourceId::Bing,
            title: String::from("Home of the emperors"),
            location: None,
            credit: String::from("Credit"),
            image_url: url.to_owned(),
            license: PhotoLicense {
                label: String::from("Bing"),
                source_url: None,
            },
        };

        let us = mk_entry(
            "https://www.bing.com/th?id=OHR.EmperorAntarctica_EN-US6872270978_1920x1080.jpg",
        );
        let in_uhd =
            mk_entry("https://www.bing.com/th?id=OHR.EmperorAntarctica_EN-IN7975920153_UHD.jpg");
        let row =
            mk_entry("https://www.bing.com/th?id=OHR.EmperorAntarctica_ROW123456_1920x1080.jpg");
        assert_eq!(us.canonical_media_key(), "ohr:emperorantarctica");
        assert_eq!(us.canonical_media_key(), in_uhd.canonical_media_key());
        assert_eq!(us.canonical_media_key(), row.canonical_media_key());
    }
}
