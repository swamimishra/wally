//! Wikimedia Commons Picture of the Day: request URL builder and response parser.
//!
//! Uses the Commons action API (no key). Each day's picture is the file shown by the page
//! `Template:Potd/YYYY-MM-DD`; `iiurlwidth` asks Commons for a ready-made JPEG/PNG of the
//! wanted width, so huge originals, SVGs and TIFFs all arrive as normal wallpapers.

use serde::Deserialize;

use crate::{CoreError, PhotoEntry, PhotoLicense, PhotoSourceId};

const COMMONS_API: &str = "https://commons.wikimedia.org/w/api.php";

/// Builds the Commons API URL for the picture of the day on `iso_date` (`YYYY-MM-DD`).
#[must_use]
pub fn potd_url(iso_date: &str, target_resolution: (u32, u32)) -> String {
    let width = if target_resolution.0 > 1920 || target_resolution.1 > 1080 {
        3840
    } else {
        1920
    };
    format!(
        "{COMMONS_API}?action=query&format=json&formatversion=2&generator=images\
         &titles=Template:Potd/{iso_date}&gimlimit=10&prop=imageinfo\
         &iiprop=url%7Cmime%7Cextmetadata&iiurlwidth={width}\
         &iiextmetadatafilter=ObjectName%7CImageDescription%7CArtist%7CCredit%7CLicenseShortName%7CLicenseUrl"
    )
}

#[derive(Debug, Deserialize)]
struct Payload {
    query: Option<Query>,
}

#[derive(Debug, Deserialize)]
struct Query {
    #[serde(default)]
    pages: Vec<Page>,
}

#[derive(Debug, Deserialize)]
struct Page {
    title: String,
    #[serde(default)]
    imageinfo: Vec<ImageInfo>,
}

#[derive(Debug, Deserialize)]
struct ImageInfo {
    #[serde(default)]
    thumburl: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    descriptionurl: String,
    #[serde(default)]
    mime: String,
    #[serde(default)]
    extmetadata: ExtMetadata,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ExtMetadata {
    object_name: Option<MetaValue>,
    image_description: Option<MetaValue>,
    artist: Option<MetaValue>,
    credit: Option<MetaValue>,
    license_short_name: Option<MetaValue>,
    license_url: Option<MetaValue>,
}

#[derive(Debug, Deserialize)]
struct MetaValue {
    #[serde(default)]
    value: serde_json::Value,
}

impl MetaValue {
    fn text(&self) -> String {
        match &self.value {
            serde_json::Value::String(s) => strip_html(s),
            serde_json::Value::Null => String::new(),
            other => strip_html(&other.to_string()),
        }
    }
}

fn meta(value: Option<&MetaValue>) -> String {
    value.map(MetaValue::text).unwrap_or_default()
}

/// Parses the Commons API answer for `iso_date` into one picture-of-the-day entry.
///
/// # Errors
/// Returns [`CoreError::Parse`] when the JSON is invalid or the day has no still image
/// (for example when the picture of the day is a video).
pub fn parse_potd(json_body: &str, iso_date: &str) -> Result<PhotoEntry, CoreError> {
    let parse_err = |reason: String| CoreError::Parse {
        source_name: "Wikimedia Commons",
        reason,
    };
    let payload: Payload =
        serde_json::from_str(json_body).map_err(|err| parse_err(err.to_string()))?;
    let pages = payload.query.map(|q| q.pages).unwrap_or_default();

    let (page, info) = pages
        .iter()
        .filter_map(|page| page.imageinfo.first().map(|info| (page, info)))
        .find(|(_, info)| {
            info.mime.starts_with("image/") && !(info.thumburl.is_empty() && info.url.is_empty())
        })
        .ok_or_else(|| parse_err(format!("no still image for {iso_date}")))?;

    let file_name = page
        .title
        .strip_prefix("File:")
        .unwrap_or(&page.title)
        .to_owned();
    let mut title = meta(info.extmetadata.object_name.as_ref());
    if title.is_empty() {
        title = file_name
            .rsplit_once('.')
            .map_or(file_name.as_str(), |(stem, _)| stem)
            .replace('_', " ");
    }
    let mut credit = meta(info.extmetadata.artist.as_ref());
    if credit.is_empty() {
        credit = meta(info.extmetadata.credit.as_ref());
    }
    if credit.is_empty() {
        credit = String::from("Wikimedia Commons contributor");
    }
    let mut label = meta(info.extmetadata.license_short_name.as_ref());
    if label.is_empty() {
        label = String::from("See file page on Wikimedia Commons");
    }
    let license_url = meta(info.extmetadata.license_url.as_ref());
    let source_url = if info.descriptionurl.is_empty() {
        (!license_url.is_empty()).then_some(license_url)
    } else {
        Some(info.descriptionurl.clone())
    };
    let image_url = if info.thumburl.is_empty() {
        info.url.clone()
    } else {
        info.thumburl.clone()
    };

    let description = crate::clean_description(&meta(info.extmetadata.image_description.as_ref()))
        .filter(|text| !text.eq_ignore_ascii_case(&title));

    Ok(PhotoEntry {
        id: format!("{iso_date}_{}", file_name.replace(' ', "_")),
        date: iso_date.to_owned(),
        source: PhotoSourceId::WikimediaPotd,
        title,
        location: None,
        credit: format!("{credit} · {label}"),
        image_url,
        license: PhotoLicense { label, source_url },
        markets: Vec::new(),
        description,
    })
}

/// Removes HTML tags and decodes the few entities Commons metadata uses.
#[must_use]
pub fn strip_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "batchcomplete": true,
      "query": {"pages": [{
        "pageid": 1, "ns": 6, "title": "File:Lake Bled at dawn.jpg",
        "imagerepository": "local",
        "imageinfo": [{
          "thumburl": "https://upload.wikimedia.org/wikipedia/commons/thumb/a/ab/Lake_Bled_at_dawn.jpg/3840px-Lake_Bled_at_dawn.jpg",
          "thumbwidth": 3840, "thumbheight": 2160,
          "url": "https://upload.wikimedia.org/wikipedia/commons/a/ab/Lake_Bled_at_dawn.jpg",
          "descriptionurl": "https://commons.wikimedia.org/wiki/File:Lake_Bled_at_dawn.jpg",
          "mime": "image/jpeg",
          "extmetadata": {
            "ObjectName": {"value": "Lake Bled at dawn", "source": "local"},
            "ImageDescription": {"value": "<div class=\"description en\">Lake Bled and its island church at <b>sunrise</b>, Slovenia</div>", "source": "commons-desc-page"},
            "Artist": {"value": "<a href=\"//commons.wikimedia.org/wiki/User:Jane\" title=\"User:Jane\">Jane&nbsp;Doe</a>", "source": "commons-desc-page"},
            "LicenseShortName": {"value": "CC BY-SA 4.0", "source": "commons-desc-page"},
            "LicenseUrl": {"value": "https://creativecommons.org/licenses/by-sa/4.0", "source": "commons-desc-page"}
          }
        }]
      }]}
    }"#;

    #[test]
    fn builds_a_url_for_the_days_template() {
        let url = potd_url("2026-12-12", (3840, 2160));
        assert!(url.contains("titles=Template:Potd/2026-12-12"));
        assert!(url.contains("iiurlwidth=3840"));
        assert!(potd_url("2026-12-12", (1920, 1080)).contains("iiurlwidth=1920"));
    }

    #[test]
    fn parses_the_picture_with_credit_and_licence() {
        let entry = parse_potd(SAMPLE, "2026-12-12").expect("parse");
        assert_eq!(entry.source, PhotoSourceId::WikimediaPotd);
        assert_eq!(entry.title, "Lake Bled at dawn");
        assert_eq!(entry.date, "2026-12-12");
        assert_eq!(entry.license.label, "CC BY-SA 4.0");
        assert_eq!(entry.credit, "Jane Doe · CC BY-SA 4.0");
        assert!(entry.image_url.contains("/3840px-"));
        assert_eq!(
            entry.description.as_deref(),
            Some("Lake Bled and its island church at sunrise, Slovenia")
        );
        assert_eq!(
            entry.license.source_url.as_deref(),
            Some("https://commons.wikimedia.org/wiki/File:Lake_Bled_at_dawn.jpg")
        );
        assert_eq!(
            entry.canonical_media_key(),
            "wikimedia:2026-12-12_Lake_Bled_at_dawn.jpg"
        );
    }

    #[test]
    fn asks_commons_for_the_description_and_drops_one_that_repeats_the_title() {
        assert!(potd_url("2026-12-12", (1920, 1080)).contains("ImageDescription"));
        let same = SAMPLE.replace(
            "Lake Bled and its island church at <b>sunrise</b>, Slovenia",
            "Lake Bled at dawn",
        );
        assert_eq!(
            parse_potd(&same, "2026-12-12").expect("parse").description,
            None
        );
    }

    #[test]
    fn skips_days_whose_picture_is_a_video() {
        let video = SAMPLE.replace("image/jpeg", "video/webm");
        assert!(parse_potd(&video, "2026-12-12").is_err());
        assert!(parse_potd(r#"{"batchcomplete":true}"#, "2026-12-12").is_err());
    }

    #[test]
    fn strips_tags_and_entities() {
        assert_eq!(strip_html("<b>A &amp; B</b>\n <i>C</i>"), "A & B C");
    }
}
