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
    /// Wikimedia Commons Picture of the Day (free licences, no API key).
    WikimediaPotd,
    /// NASA Astronomy Picture of the Day (free; works without a personal API key).
    NasaApod,
    /// Photos in folders the user picked on their own computer. Wally reads them where they
    /// are and never changes, moves or deletes them.
    Folder,
}

impl PhotoSourceId {
    /// Returns a human-friendly display name for the UI.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Bing => "Bing Daily Photo",
            Self::Local => "My Collection",
            Self::WikimediaPotd => "Wikimedia Commons",
            Self::NasaApod => "NASA Astronomy",
            Self::Folder => "My photo folders",
        }
    }

    /// Where the daily wallpaper can come from, in the order the Settings list shows them.
    pub const WALLPAPER: [Self; 4] = [
        Self::Bing,
        Self::WikimediaPotd,
        Self::NasaApod,
        Self::Folder,
    ];

    /// `true` for photos that belong to the user (imported or in their folders): they are
    /// never pruned, and a folder photo's file is never deleted.
    #[must_use]
    pub const fn is_users_own(self) -> bool {
        matches!(self, Self::Local | Self::Folder)
    }

    /// Online sources that can fill the library and supply the daily wallpaper.
    pub const ONLINE: [Self; 3] = [Self::Bing, Self::WikimediaPotd, Self::NasaApod];
}

impl std::fmt::Display for PhotoSourceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.display_name())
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
    /// Bing markets that served this exact image (empty for other sources).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markets: Vec<String>,
    /// The story behind the photo, in plain text: Bing's caption, the Wikimedia Commons
    /// file description or NASA's explanation. `None` for your own pictures and for photos
    /// saved before Wally kept descriptions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Length of the "About this photo" summary on the Home screen, in characters.
///
/// About three lines in the 442-pixel side panel, so the recent photos below stay visible.
pub const ABOUT_SUMMARY_CHARS: usize = 160;

impl PhotoEntry {
    /// The web page to open for "Learn more" about this photo, if it has one.
    ///
    /// Only `https://` and `http://` addresses are returned, so a bad feed value can never
    /// make Wally open a file or another program.
    #[must_use]
    pub fn learn_more_url(&self) -> Option<&str> {
        self.license
            .source_url
            .as_deref()
            .map(str::trim)
            .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
    }

    /// The photo's story cut to about `max_chars` characters, ending on a whole word with "…".
    ///
    /// Returns `None` when there is no description.
    #[must_use]
    pub fn about_summary(&self, max_chars: usize) -> Option<String> {
        let text = self.description.as_deref()?.trim();
        if text.is_empty() {
            return None;
        }
        if text.chars().count() <= max_chars {
            return Some(text.to_owned());
        }
        let cut: String = text.chars().take(max_chars).collect();
        // Back up to the last space so a word is never split in half.
        let trimmed = cut
            .rsplit_once(' ')
            .map_or(cut.as_str(), |(head, _)| head)
            .trim_end_matches([',', ';', ':', '.', ' ']);
        Some(format!("{trimmed}…"))
    }
}

/// Turns raw description text into one tidy line, or `None` if nothing is left.
///
/// Collapses runs of spaces and line breaks, so feeds that wrap text at fixed widths
/// (like NASA's) read as normal sentences.
#[must_use]
pub fn clean_description(raw: &str) -> Option<String> {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

impl PhotoEntry {
    /// Returns a canonical deduplication key stable across Bing markets and resolutions.
    ///
    /// For example, both `OHR.EmperorAntarctica_EN-US687..._1920x1080.jpg` and
    /// `OHR.EmperorAntarctica_EN-IN797..._UHD.jpg` resolve to `"ohr:emperorantarctica"`.
    #[must_use]
    pub fn canonical_media_key(&self) -> String {
        match self.source {
            PhotoSourceId::Local => return format!("local:{}", self.id),
            PhotoSourceId::WikimediaPotd => return format!("wikimedia:{}", self.id),
            PhotoSourceId::NasaApod => return format!("apod:{}", self.id),
            PhotoSourceId::Folder => return format!("folder:{}", self.id),
            PhotoSourceId::Bing => {}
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
    /// Show the whole photo in front of a blurred, enlarged copy of itself, so tall or square
    /// photos fill the screen without being cut off. Wally draws this picture itself and then
    /// sets it with Fill, because no desktop offers it.
    Blur,
}

impl FitMode {
    /// Returns all supported fit modes in UI display order.
    pub const ALL: [Self; 7] = [
        Self::Fill,
        Self::Fit,
        Self::Blur,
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
            Self::Blur => "Blur",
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
    /// Default Bing market (e.g., `"en-US"`, `"en-IN"`): its photo of the day becomes the
    /// wallpaper when the source is Bing. Every market still fills the library.
    pub region: String,
    /// Preferred wallpaper placement mode.
    pub fit_mode: FitMode,
    /// How many online photos to keep in the library (oldest removed first; favorites kept).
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
    /// Download every online source into the library, not only the chosen one.
    pub fill_library_from_all_sources: bool,
    /// Optional personal NASA API key; empty uses NASA's shared `DEMO_KEY`.
    pub nasa_api_key: String,
    /// Rotate only through favorite photos (needs at least two favorites).
    pub rotate_favorites_only: bool,
    /// Pick the next rotated photo at random instead of in library order.
    pub shuffle_rotation: bool,
    /// Keeps the current wallpaper: the daily update still fills the library but doesn't change
    /// the wallpaper, and rotation doesn't run. Setting a photo by hand still works.
    pub pause_changes: bool,
    /// Folders of the user's own photos, used when [`Self::source`] is
    /// [`PhotoSourceId::Folder`].
    pub photo_folders: Vec<String>,
    /// Screen language code (`"system"`, `"en"`, `"es"`, `"zh-Hans"`, ...).
    pub language: String,
    /// Check GitHub once a day for a newer version and show a notice (nothing is installed).
    pub check_for_new_versions: bool,
}

impl Settings {
    /// Every Bing market Wally downloads, English metadata first so titles stay readable.
    ///
    /// Each market can show a different photo on the same day; identical images served by
    /// several markets are stored once.
    pub const GLOBAL_BING_MARKETS: [&'static str; 15] = [
        "en-US", "en-GB", "en-IN", "en-AU", "en-CA", "en-NZ", "de-DE", "fr-FR", "fr-CA", "es-ES",
        "it-IT", "pt-BR", "ja-JP", "zh-CN", "ROW",
    ];

    /// Markets offered as the default market in Settings (same list).
    pub const REGIONS: [&'static str; 15] = Self::GLOBAL_BING_MARKETS;

    /// How many online photos the library may keep (oldest are removed first).
    pub const RETENTION_PRESETS: [usize; 5] = [15, 30, 60, 90, 200];
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            source: PhotoSourceId::Bing,
            region: String::from("en-US"),
            fit_mode: FitMode::Fill,
            retention_days: 90,
            set_lock_screen: false,
            start_at_logon: true,
            background_tray_mode: false,
            deduplicate_photos: true,
            theme_mode: ThemePreference::System,
            rotation_interval: RotationInterval::Daily,
            fill_library_from_all_sources: true,
            nasa_api_key: String::new(),
            rotate_favorites_only: false,
            shuffle_rotation: false,
            pause_changes: false,
            photo_folders: Vec::new(),
            language: String::from("system"),
            check_for_new_versions: true,
        }
    }
}

/// A Bing market code wrapped for display in pickers (e.g. "India (en-IN)").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BingMarket(pub &'static str);

impl BingMarket {
    /// All markets in picker order.
    #[must_use]
    pub fn all() -> Vec<Self> {
        Settings::REGIONS.iter().map(|code| Self(code)).collect()
    }

    /// Returns the market for `code`, falling back to `en-US` for unknown codes.
    #[must_use]
    pub fn from_code(code: &str) -> Self {
        Settings::REGIONS
            .iter()
            .find(|known| known.eq_ignore_ascii_case(code.trim()))
            .map_or(Self("en-US"), |known| Self(known))
    }

    /// Country or area name for the market.
    #[must_use]
    pub fn place(self) -> &'static str {
        match self.0 {
            "en-US" => "United States",
            "en-GB" => "United Kingdom",
            "en-IN" => "India",
            "en-AU" => "Australia",
            "en-CA" => "Canada (English)",
            "en-NZ" => "New Zealand",
            "de-DE" => "Germany",
            "fr-FR" => "France",
            "fr-CA" => "Canada (French)",
            "es-ES" => "Spain",
            "it-IT" => "Italy",
            "pt-BR" => "Brazil",
            "ja-JP" => "Japan",
            "zh-CN" => "China",
            "ROW" => "Rest of world",
            _ => "Other",
        }
    }
}

impl std::fmt::Display for BingMarket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.place())
    }
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's `days_from_civil`).
const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parses `YYYY-MM-DD` into `(year, month, day)` when it is a real calendar date.
#[must_use]
pub fn parse_iso_date(iso: &str) -> Option<(i64, i64, i64)> {
    let mut parts = iso.trim().splitn(3, '-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.get(..2)?.parse().ok()?;
    if !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let month_len = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (day <= month_len).then_some((year, month, day))
}

/// Writes an ISO date out in full, e.g. `"2026-12-12"` → `"Saturday, 12 December 2026"`.
///
/// Anything that isn't a valid `YYYY-MM-DD` date is returned unchanged.
#[must_use]
pub fn long_date(iso: &str) -> String {
    const WEEKDAYS: [&str; 7] = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let Some((year, month, day)) = parse_iso_date(iso) else {
        return iso.to_owned();
    };
    // 1970-01-01 was a Thursday.
    let weekday = WEEKDAYS[days_from_civil(year, month, day).rem_euclid(7) as usize];
    let month_name = MONTHS[(month - 1) as usize];
    format!("{weekday}, {day} {month_name} {year}")
}

/// Splits an ISO date into `(year, month, day, weekday)`, where weekday 0 is Monday.
///
/// Returns `None` for anything that isn't a valid `YYYY-MM-DD` date.
#[must_use]
pub fn date_parts(iso: &str) -> Option<(i64, i64, i64, usize)> {
    let (year, month, day) = parse_iso_date(iso)?;
    // 1970-01-01 was a Thursday (weekday 3 when Monday is 0).
    let weekday = usize::try_from((days_from_civil(year, month, day) + 3).rem_euclid(7)).ok()?;
    Some((year, month, day, weekday))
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
    fn date_parts_gives_monday_based_weekday() {
        assert_eq!(date_parts("2026-12-12"), Some((2026, 12, 12, 5)));
        assert_eq!(date_parts("2026-12-14"), Some((2026, 12, 14, 0)));
        assert_eq!(date_parts("1970-01-01"), Some((1970, 1, 1, 3)));
        assert_eq!(date_parts("not a date"), None);
    }
    #[test]
    fn converts_unix_epoch_to_iso_dates() {
        assert_eq!(iso_date_from_unix_secs(0), "1970-01-01");
        // 2024-02-29T12:00:00Z = 1709208000.
        assert_eq!(iso_date_from_unix_secs(1_709_208_000), "2024-02-29");
    }

    #[test]
    fn writes_dates_out_in_full_with_the_right_weekday() {
        assert_eq!(long_date("2026-12-12"), "Saturday, 12 December 2026");
        assert_eq!(long_date("2026-12-09"), "Wednesday, 9 December 2026");
        assert_eq!(long_date("2024-02-29"), "Thursday, 29 February 2024");
        assert_eq!(long_date("2000-01-01"), "Saturday, 1 January 2000");
        assert_eq!(long_date("1970-01-01"), "Thursday, 1 January 1970");
        assert_eq!(long_date("1969-12-31"), "Wednesday, 31 December 1969");
    }

    #[test]
    fn leaves_invalid_dates_unchanged() {
        assert_eq!(long_date("2025-02-29"), "2025-02-29");
        assert_eq!(long_date("2026-13-01"), "2026-13-01");
        assert_eq!(long_date("local"), "local");
        assert_eq!(long_date(""), "");
    }

    #[test]
    fn markets_have_readable_names_and_unknown_codes_fall_back() {
        assert_eq!(BingMarket::from_code("en-in").to_string(), "India");
        assert_eq!(BingMarket::from_code("xx-XX").0, "en-US");
        assert!(BingMarket::all().iter().all(|m| m.place() != "Other"));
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
            markets: Vec::new(),
            description: None,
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

    fn about_entry(description: Option<&str>, source_url: Option<&str>) -> PhotoEntry {
        PhotoEntry {
            id: String::from("x"),
            date: String::from("2026-12-12"),
            source: PhotoSourceId::NasaApod,
            title: String::from("Orion"),
            location: None,
            credit: String::from("NASA"),
            image_url: String::from("https://apod.nasa.gov/x.jpg"),
            license: PhotoLicense {
                label: String::from("Public domain (NASA)"),
                source_url: source_url.map(str::to_owned),
            },
            markets: Vec::new(),
            description: description.map(str::to_owned),
        }
    }

    #[test]
    fn about_summary_keeps_short_stories_and_cuts_long_ones_on_a_word() {
        let short = about_entry(Some("A bright nebula."), None);
        assert_eq!(
            short.about_summary(280).as_deref(),
            Some("A bright nebula.")
        );

        let long = about_entry(
            Some("Stars are born inside this glowing cloud of gas"),
            None,
        );
        assert_eq!(long.about_summary(20).as_deref(), Some("Stars are born…"));

        assert_eq!(about_entry(None, None).about_summary(280), None);
        assert_eq!(about_entry(Some("   "), None).about_summary(280), None);
    }

    #[test]
    fn learn_more_only_opens_web_pages() {
        let web = about_entry(None, Some("https://apod.nasa.gov/apod/ap261212.html"));
        assert_eq!(
            web.learn_more_url(),
            Some("https://apod.nasa.gov/apod/ap261212.html")
        );
        assert_eq!(
            about_entry(None, Some("file:///etc/passwd")).learn_more_url(),
            None
        );
        assert_eq!(about_entry(None, Some("calc.exe")).learn_more_url(), None);
        assert_eq!(about_entry(None, None).learn_more_url(), None);
    }

    #[test]
    fn photos_saved_without_a_story_still_load() {
        let json = r#"{"id":"x","date":"2026-12-01","source":"bing","title":"t","location":null,
            "credit":"c","image_url":"https://www.bing.com/x.jpg","license":{"label":"l","source_url":null}}"#;
        let entry: PhotoEntry = serde_json::from_str(json).expect("old metadata still parses");
        assert_eq!(entry.description, None);
        assert!(
            !serde_json::to_string(&entry)
                .unwrap()
                .contains("description")
        );
    }
}
