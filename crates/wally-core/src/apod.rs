//! NASA Astronomy Picture of the Day: request URL builder and response parser.

use serde::Deserialize;

use crate::{CoreError, PhotoEntry, PhotoLicense, PhotoSourceId};

const APOD_API: &str = "https://api.nasa.gov/planetary/apod";
/// NASA's shared key for light use (a small number of requests per hour per address).
pub const DEMO_KEY: &str = "DEMO_KEY";

/// Builds the APOD URL for every day from `start` to `end` (both `YYYY-MM-DD`).
#[must_use]
pub fn range_url(api_key: &str, start: &str, end: &str) -> String {
    let key = api_key.trim();
    let key = if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        DEMO_KEY
    } else {
        key
    };
    format!("{APOD_API}?api_key={key}&start_date={start}&end_date={end}&thumbs=false")
}

#[derive(Debug, Deserialize)]
struct ApodRecord {
    date: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    hdurl: String,
    #[serde(default)]
    media_type: String,
    #[serde(default)]
    copyright: Option<String>,
}

fn is_still_image(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or(&lower);
    path.starts_with("https://")
        && (path.ends_with(".jpg") || path.ends_with(".jpeg") || path.ends_with(".png"))
}

/// Parses an APOD date-range answer into still-image entries, newest first.
///
/// Videos and other media are skipped.
///
/// # Errors
/// Returns [`CoreError::Parse`] when the JSON is invalid or holds no still images.
pub fn parse_range(json_body: &str) -> Result<Vec<PhotoEntry>, CoreError> {
    let records: Vec<ApodRecord> =
        serde_json::from_str(json_body).map_err(|err| CoreError::Parse {
            source_name: "NASA APOD",
            reason: err.to_string(),
        })?;

    let mut entries: Vec<PhotoEntry> = records
        .into_iter()
        .filter(|rec| rec.media_type == "image")
        .filter_map(|rec| {
            let image_url = [rec.hdurl.as_str(), rec.url.as_str()]
                .into_iter()
                .map(|u| u.replacen("http://", "https://", 1))
                .find(|u| is_still_image(u))?;
            let page = apod_page(&rec.date);
            let copyright = rec
                .copyright
                .as_deref()
                .map(|c| c.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|c| !c.is_empty());
            let (label, credit) = match copyright {
                Some(owner) => (format!("© {owner}"), owner),
                None => (String::from("Public domain (NASA)"), String::from("NASA")),
            };
            Some(PhotoEntry {
                id: rec.date.clone(),
                date: rec.date,
                source: PhotoSourceId::NasaApod,
                title: rec.title.trim().to_owned(),
                location: None,
                credit,
                image_url,
                license: PhotoLicense {
                    label,
                    source_url: page,
                },
                markets: Vec::new(),
            })
        })
        .collect();

    if entries.is_empty() {
        return Err(CoreError::Parse {
            source_name: "NASA APOD",
            reason: String::from("no still images in the requested days"),
        });
    }
    entries.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(entries)
}

/// The APOD web page for a date, e.g. `https://apod.nasa.gov/apod/ap261212.html`.
fn apod_page(iso_date: &str) -> Option<String> {
    let (year, month, day) = crate::parse_iso_date(iso_date)?;
    Some(format!(
        "https://apod.nasa.gov/apod/ap{:02}{month:02}{day:02}.html",
        year.rem_euclid(100)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
      {"date":"2026-12-10","title":"Orion in Infrared","url":"https://apod.nasa.gov/apod/image/2612/orion_1024.jpg","hdurl":"https://apod.nasa.gov/apod/image/2612/orion.jpg","media_type":"image","service_version":"v1","explanation":"..."},
      {"date":"2026-12-11","title":"A Solar Prominence","url":"https://www.youtube.com/embed/abc","media_type":"video","explanation":"..."},
      {"date":"2026-12-12","title":" Geminids over the Desert ","url":"https://apod.nasa.gov/apod/image/2612/gem_1024.jpg","hdurl":"http://apod.nasa.gov/apod/image/2612/gem.jpg","media_type":"image","copyright":"\nJane Sky\n","explanation":"..."}
    ]"#;

    #[test]
    fn falls_back_to_the_shared_key_and_rejects_odd_keys() {
        assert!(range_url("", "2026-12-01", "2026-12-12").contains("api_key=DEMO_KEY"));
        assert!(range_url("abc&x=1", "2026-12-01", "2026-12-12").contains("api_key=DEMO_KEY"));
        assert!(range_url(" myKey123 ", "a", "b").contains("api_key=myKey123&start_date=a"));
    }

    #[test]
    fn keeps_still_images_newest_first_with_credits() {
        let entries = parse_range(SAMPLE).expect("parse");
        assert_eq!(entries.len(), 2, "the video day is skipped");
        assert_eq!(entries[0].date, "2026-12-12");
        assert_eq!(entries[0].title, "Geminids over the Desert");
        assert_eq!(
            entries[0].image_url,
            "https://apod.nasa.gov/apod/image/2612/gem.jpg"
        );
        assert_eq!(entries[0].license.label, "© Jane Sky");
        assert_eq!(
            entries[0].license.source_url.as_deref(),
            Some("https://apod.nasa.gov/apod/ap261212.html")
        );
        assert_eq!(entries[1].license.label, "Public domain (NASA)");
        assert_eq!(entries[1].canonical_media_key(), "apod:2026-12-10");
    }

    #[test]
    fn errors_when_no_day_has_a_still_image() {
        assert!(parse_range(r#"[{"date":"2026-12-11","url":"x","media_type":"video"}]"#).is_err());
        assert!(parse_range("{\"code\":429}").is_err());
    }
}
