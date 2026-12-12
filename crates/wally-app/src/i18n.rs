//! Screen translations.
//!
//! Each language is a flat JSON file in `crates/wally-app/locales/`, embedded in the binary.
//! English (`en.json`) is the reference: any key missing from another language falls back to
//! English, and a key missing from English shows the key itself. The translations other than
//! English were machine-made; corrections from native speakers are welcome.

use std::collections::HashMap;
use std::fmt;
use std::sync::{OnceLock, RwLock};

use wally_core::{
    BingMarket, FitMode, PhotoSourceId, RotationInterval, ThemePreference, date_parts,
};

/// A language the app's screens can be shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    /// Follow the computer's language, falling back to English.
    System,
    /// English.
    En,
    /// Spanish.
    Es,
    /// French.
    Fr,
    /// German.
    De,
    /// Portuguese.
    Pt,
    /// Hindi.
    Hi,
    /// Japanese.
    Ja,
    /// Simplified Chinese.
    ZhHans,
}

impl Language {
    /// Every choice offered in Settings, in display order.
    pub const ALL: [Self; 9] = [
        Self::System,
        Self::En,
        Self::Es,
        Self::Fr,
        Self::De,
        Self::Pt,
        Self::Hi,
        Self::Ja,
        Self::ZhHans,
    ];

    /// The code stored in `settings.json` (`"system"`, `"en"`, `"zh-Hans"`, ...).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::En => "en",
            Self::Es => "es",
            Self::Fr => "fr",
            Self::De => "de",
            Self::Pt => "pt",
            Self::Hi => "hi",
            Self::Ja => "ja",
            Self::ZhHans => "zh-Hans",
        }
    }

    /// Reads a stored code; anything unknown means [`Language::System`].
    #[must_use]
    pub fn from_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|lang| lang.code().eq_ignore_ascii_case(code.trim()))
            .unwrap_or(Self::System)
    }

    /// The language's own name, so people can find theirs whatever the current language.
    #[must_use]
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::En => "English",
            Self::Es => "Español",
            Self::Fr => "Français",
            Self::De => "Deutsch",
            Self::Pt => "Português",
            Self::Hi => "हिन्दी",
            Self::Ja => "日本語",
            Self::ZhHans => "简体中文",
        }
    }

    /// Picks a supported language for a locale tag such as `"pt-BR"` or `"zh-Hans-CN"`.
    ///
    /// Traditional Chinese tags fall back to English rather than showing Simplified Chinese.
    #[must_use]
    pub fn from_locale_tag(tag: &str) -> Self {
        let tag = tag.trim().replace('_', "-").to_ascii_lowercase();
        let mut parts = tag.split(['-', '.', '@']);
        match parts.next().unwrap_or_default() {
            "es" => Self::Es,
            "fr" => Self::Fr,
            "de" => Self::De,
            "pt" => Self::Pt,
            "hi" => Self::Hi,
            "ja" => Self::Ja,
            "zh" => {
                let traditional = parts.any(|part| matches!(part, "hant" | "tw" | "hk" | "mo"));
                if traditional { Self::En } else { Self::ZhHans }
            }
            _ => Self::En,
        }
    }

    /// Turns [`Language::System`] into the computer's language; other values stay as they are.
    #[must_use]
    pub fn resolve(self) -> Self {
        match self {
            Self::System => {
                sys_locale::get_locale().map_or(Self::En, |tag| Self::from_locale_tag(&tag))
            }
            other => other,
        }
    }

    fn source(self) -> &'static str {
        match self {
            Self::System | Self::En => include_str!("../locales/en.json"),
            Self::Es => include_str!("../locales/es.json"),
            Self::Fr => include_str!("../locales/fr.json"),
            Self::De => include_str!("../locales/de.json"),
            Self::Pt => include_str!("../locales/pt.json"),
            Self::Hi => include_str!("../locales/hi.json"),
            Self::Ja => include_str!("../locales/ja.json"),
            Self::ZhHans => include_str!("../locales/zh-Hans.json"),
        }
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::System => f.write_str(tr("language.system")),
            other => f.write_str(other.native_name()),
        }
    }
}

type Table = HashMap<&'static str, &'static str>;

/// Parses a language file once and keeps it for the life of the process.
///
/// The strings are leaked on purpose: at most nine small tables are ever loaded, and
/// `&'static str` lets every widget borrow them without cloning.
fn table(lang: Language) -> &'static Table {
    static TABLES: OnceLock<RwLock<HashMap<Language, &'static Table>>> = OnceLock::new();
    let lang = if lang == Language::System {
        Language::En
    } else {
        lang
    };
    let tables = TABLES.get_or_init(|| RwLock::new(HashMap::new()));
    if let Some(found) = tables.read().ok().and_then(|map| map.get(&lang).copied()) {
        return found;
    }
    let parsed: HashMap<String, String> = serde_json::from_str(lang.source()).unwrap_or_default();
    let leaked: &'static Table = Box::leak(Box::new(
        parsed
            .into_iter()
            .map(|(k, v)| {
                let k: &'static str = Box::leak(k.into_boxed_str());
                let v: &'static str = Box::leak(v.into_boxed_str());
                (k, v)
            })
            .collect(),
    ));
    if let Ok(mut map) = tables.write() {
        return map.entry(lang).or_insert(leaked);
    }
    leaked
}

static CURRENT: RwLock<Language> = RwLock::new(Language::En);

/// Sets the language for every screen; [`Language::System`] follows the computer.
pub fn set_language(lang: Language) {
    if let Ok(mut current) = CURRENT.write() {
        *current = lang.resolve();
    }
}

/// The language the screens are shown in right now (never [`Language::System`]).
#[must_use]
pub fn current() -> Language {
    CURRENT.read().map_or(Language::En, |lang| *lang)
}

/// The text for `key` in the current language, falling back to English, then to the key.
#[must_use]
pub fn tr(key: &'static str) -> &'static str {
    tr_in(current(), key)
}

fn tr_in(lang: Language, key: &'static str) -> &'static str {
    table(lang)
        .get(key)
        .or_else(|| table(Language::En).get(key))
        .copied()
        .unwrap_or(key)
}

/// Like [`tr`], replacing `{0}`, `{1}`, ... with `args` in order.
#[must_use]
pub fn trf(key: &'static str, args: &[&dyn fmt::Display]) -> String {
    fill(tr(key), args)
}

fn fill(template: &str, args: &[&dyn fmt::Display]) -> String {
    let mut out = template.to_owned();
    for (i, arg) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), &arg.to_string());
    }
    out
}

/// Writes an ISO date out in full in the current language, e.g. `"Saturday, 12 December 2026"`.
///
/// Anything that isn't a valid `YYYY-MM-DD` date is returned unchanged.
#[must_use]
pub fn long_date(iso: &str) -> String {
    long_date_in(current(), iso)
}

fn long_date_in(lang: Language, iso: &str) -> String {
    let Some((year, month, day, weekday)) = date_parts(iso) else {
        return iso.to_owned();
    };
    let weekdays: Vec<&str> = tr_in(lang, "date.weekdays").split('|').collect();
    let months: Vec<&str> = tr_in(lang, "date.months").split('|').collect();
    let (Some(weekday), Some(month_name)) = (
        weekdays.get(weekday),
        usize::try_from(month - 1).ok().and_then(|m| months.get(m)),
    ) else {
        return iso.to_owned();
    };
    tr_in(lang, "date.format")
        .replace("{weekday}", weekday)
        .replace("{day}", &day.to_string())
        .replace("{month_num}", &month.to_string())
        .replace("{month}", month_name)
        .replace("{year}", &year.to_string())
}

/// A value with a name that depends on the screen language.
pub trait Localized {
    /// The value's name in the current language.
    fn localized(&self) -> String;
}

/// Shows a [`Localized`] value in a pick list, which needs [`fmt::Display`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown<T>(pub T);

impl<T: Localized> fmt::Display for Shown<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.localized())
    }
}

/// Wraps every option of a pick list.
#[must_use]
pub fn shown<T: Copy>(options: &[T]) -> Vec<Shown<T>> {
    options.iter().copied().map(Shown).collect()
}

impl Localized for PhotoSourceId {
    fn localized(&self) -> String {
        tr(match self {
            Self::Bing => "source.bing",
            Self::Local => "source.local",
            Self::WikimediaPotd => "source.wikimedia",
            Self::NasaApod => "source.nasa",
            Self::Folder => "source.folder",
        })
        .to_owned()
    }
}

impl Localized for BingMarket {
    fn localized(&self) -> String {
        tr(match self.0 {
            "en-US" => "market.en-US",
            "en-GB" => "market.en-GB",
            "en-IN" => "market.en-IN",
            "en-AU" => "market.en-AU",
            "en-CA" => "market.en-CA",
            "en-NZ" => "market.en-NZ",
            "de-DE" => "market.de-DE",
            "fr-FR" => "market.fr-FR",
            "fr-CA" => "market.fr-CA",
            "es-ES" => "market.es-ES",
            "it-IT" => "market.it-IT",
            "pt-BR" => "market.pt-BR",
            "ja-JP" => "market.ja-JP",
            "zh-CN" => "market.zh-CN",
            "ROW" => "market.ROW",
            _ => "market.other",
        })
        .to_owned()
    }
}

impl Localized for ThemePreference {
    fn localized(&self) -> String {
        tr(match self {
            Self::System if cfg!(windows) => "theme.system_windows",
            Self::System => "theme.system",
            Self::Light => "theme.light",
            Self::Dark => "theme.dark",
        })
        .to_owned()
    }
}

impl Localized for RotationInterval {
    fn localized(&self) -> String {
        match self {
            Self::Daily => tr("rotation.daily").to_owned(),
            Self::Every1Hour => tr("rotation.1h").to_owned(),
            other => trf("rotation.hours", &[&other.hours()]),
        }
    }
}

impl Localized for FitMode {
    fn localized(&self) -> String {
        tr(match self {
            Self::Fill => "fit.fill",
            Self::Fit => "fit.fit",
            Self::Stretch => "fit.stretch",
            Self::Tile => "fit.tile",
            Self::Center => "fit.center",
            Self::Span => "fit.span",
            Self::Blur => "fit.blur",
        })
        .to_owned()
    }
}

impl Localized for Language {
    fn localized(&self) -> String {
        self.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(text: &str) -> Vec<String> {
        let mut found: Vec<String> = text
            .match_indices('{')
            .filter_map(|(start, _)| {
                text[start..]
                    .find('}')
                    .map(|end| text[start..=start + end].to_owned())
            })
            .collect();
        found.sort();
        found
    }

    #[test]
    fn every_language_has_the_same_keys_and_placeholders_as_english() {
        let english = table(Language::En);
        assert!(english.len() > 150, "English table failed to load");
        for lang in Language::ALL.into_iter().skip(2) {
            let other = table(lang);
            for (key, text) in english {
                let translated = other
                    .get(key)
                    .unwrap_or_else(|| panic!("{} is missing {key}", lang.code()));
                if *key != "date.format" {
                    assert_eq!(
                        placeholders(text),
                        placeholders(translated),
                        "{} {key}",
                        lang.code()
                    );
                }
            }
            assert_eq!(english.len(), other.len(), "{} has extra keys", lang.code());
            assert_eq!(tr_in(lang, "date.weekdays").split('|').count(), 7);
            assert_eq!(tr_in(lang, "date.months").split('|').count(), 12);
        }
    }

    #[test]
    fn dates_are_written_out_in_each_language() {
        assert_eq!(
            long_date_in(Language::En, "2026-12-12"),
            "Saturday, 12 December 2026"
        );
        assert_eq!(
            long_date_in(Language::Es, "2026-12-09"),
            "miércoles, 9 de diciembre de 2026"
        );
        assert_eq!(
            long_date_in(Language::De, "2026-12-12"),
            "Samstag, 12. Dezember 2026"
        );
        assert_eq!(
            long_date_in(Language::Ja, "2026-12-12"),
            "2026年12月12日 土曜日"
        );
        assert_eq!(long_date_in(Language::Fr, "local"), "local");
    }

    #[test]
    fn locale_tags_pick_a_language() {
        assert_eq!(Language::from_locale_tag("pt-BR"), Language::Pt);
        assert_eq!(Language::from_locale_tag("zh-Hans-CN"), Language::ZhHans);
        assert_eq!(Language::from_locale_tag("zh_CN.UTF-8"), Language::ZhHans);
        assert_eq!(Language::from_locale_tag("zh-TW"), Language::En);
        assert_eq!(Language::from_locale_tag("hi-IN"), Language::Hi);
        assert_eq!(Language::from_locale_tag("it-IT"), Language::En);
        assert_eq!(Language::from_code("ZH-HANS"), Language::ZhHans);
        assert_eq!(Language::from_code("klingon"), Language::System);
    }

    #[test]
    fn placeholders_are_filled_and_unknown_keys_show_the_key() {
        assert_eq!(fill("{0} of {1}", &[&3, &"ten"]), "3 of ten");
        assert_eq!(tr_in(Language::Fr, "no.such.key"), "no.such.key");
    }
}
