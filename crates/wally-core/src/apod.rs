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
    #[serde(default)]
    explanation: String,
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
                description: crate::clean_description(&rec.explanation),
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

/// NASA's APOD feed on its new site. It keeps working when the API is down.
pub const FEED_URL: &str = "https://science.nasa.gov/feed/apod-basic/";

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// Parses NASA's APOD feed into still-image entries, newest first.
///
/// Each `<item>` gives the title, the day's page (`<link>`, whose address holds the date),
/// the full-size picture (`<apod:hdurl>`) and the credit, with `<apod:copyright>` when the
/// picture isn't public domain. Days without a still picture (videos) are skipped.
///
/// # Errors
/// Returns [`CoreError::Parse`] when the feed holds no still images.
pub fn parse_feed(xml: &str) -> Result<Vec<PhotoEntry>, CoreError> {
    let mut entries: Vec<PhotoEntry> = Vec::new();
    for item in xml.split("<item>").skip(1) {
        let item = item.split("</item>").next().unwrap_or(item);
        let Some(link) = tag_text(item, "link") else {
            continue;
        };
        let Some(date) = date_from_page(&link) else {
            continue;
        };
        let Some(image_url) = tag_text(item, "apod:hdurl")
            .map(|u| u.replacen("http://", "https://", 1))
            .filter(|u| is_still_image(u))
        else {
            continue;
        };
        if entries.iter().any(|e| e.date == date) {
            continue;
        }
        let title = tag_text(item, "title").unwrap_or_default();
        let copyright = tag_text(item, "apod:copyright").filter(|c| !c.is_empty());
        let (label, credit) = match copyright {
            Some(owner) => (format!("© {owner}"), owner),
            None => (
                String::from("Public domain (NASA)"),
                tag_text(item, "apod:credit")
                    .filter(|c| !c.is_empty())
                    .unwrap_or_else(|| String::from("NASA")),
            ),
        };
        entries.push(PhotoEntry {
            id: date.clone(),
            date,
            source: PhotoSourceId::NasaApod,
            title,
            location: None,
            credit,
            image_url,
            license: PhotoLicense {
                label,
                source_url: link.starts_with("https://").then_some(link),
            },
            markets: Vec::new(),
            description: tag_text(item, "apod:explanation").and_then(|text| {
                // The feed may lead with the page's bold "Explanation:" label.
                crate::clean_description(text.trim_start_matches("Explanation:"))
            }),
        });
    }
    if entries.is_empty() {
        return Err(CoreError::Parse {
            source_name: "NASA APOD feed",
            reason: String::from("no still images in the feed"),
        });
    }
    entries.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(entries)
}

/// Reads the plain text of the first `<name>...</name>` element: CDATA unwrapped, HTML tags
/// removed, entities decoded and spaces collapsed.
fn tag_text(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = xml.find(&open)? + open.len();
    let end = start + xml[start..].find(&close)?;
    let raw = xml[start..end].trim();
    let raw = raw
        .strip_prefix("<![CDATA[")
        .and_then(|r| r.strip_suffix("]]>"))
        .unwrap_or(raw);
    Some(collapse_text(&decode_entities(&strip_tags(raw))))
}

/// The date in a day's page address, e.g. `.../apod-2026-december-12-phaethons-brood/`.
fn date_from_page(link: &str) -> Option<String> {
    let rest = &link[link.find("/apod-")? + "/apod-".len()..];
    let mut parts = rest.split('-');
    let year: u32 = parts.next()?.parse().ok()?;
    let month_name = parts.next()?.to_ascii_lowercase();
    let month = MONTHS.iter().position(|m| *m == month_name)? + 1;
    let day: u32 = parts.next()?.parse().ok()?;
    ((1990..=9999).contains(&year) && (1..=31).contains(&day))
        .then(|| format!("{year:04}-{month:02}-{day:02}"))
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let decoded = after.find(';').filter(|end| *end <= 10).and_then(|end| {
            let name = &after[1..end];
            let ch = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ => name
                    .strip_prefix("#x")
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .or_else(|| name.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                    .and_then(char::from_u32),
            }?;
            Some((ch, end + 1))
        });
        match decoded {
            Some((ch, used)) => {
                out.push(ch);
                rest = &after[used..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn collapse_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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
      {"date":"2026-12-12","title":" Geminids over the Desert ","url":"https://apod.nasa.gov/apod/image/2612/gem_1024.jpg","hdurl":"http://apod.nasa.gov/apod/image/2612/gem.jpg","media_type":"image","copyright":"\nJane Sky\n","explanation":"  Meteors streak over\n  the desert   sky. "}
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
        assert_eq!(
            entries[0].description.as_deref(),
            Some("Meteors streak over the desert sky.")
        );
        assert_eq!(entries[1].license.label, "Public domain (NASA)");
        assert_eq!(entries[1].canonical_media_key(), "apod:2026-12-10");
    }

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8" ?>
<rss version="2.0" xmlns:apod="https://science.nasa.gov/apod/"><channel>
<title>APOD Basic</title><link>https://science.nasa.gov/</link>
<item>
  <title>Phaethon&#039;s Brood</title>
  <link>https://science.nasa.gov/image-article/apod-2026-december-12-phaethons-brood/</link>
  <apod:hdurl>https://assets.science.nasa.gov/content/dam/science/cds/apod/apod/2026/december/Phaethon.jpg</apod:hdurl>
  <apod:credit><![CDATA[<a href="mailto:x">Mikiya Sato</a> ( <a href="http://x">Nippon Meteor Society</a> )]]></apod:credit>
  <apod:copyright><![CDATA[<a href="mailto:x">Mikiya Sato</a>]]></apod:copyright>
  <apod:explanation><![CDATA[<b>Explanation:</b> Based on its well-measured orbit,
  these meteors come from asteroid Phaethon.]]></apod:explanation>
  <content:encoded><![CDATA[<html><head><title>ignored</title></head></html>]]></content:encoded>
</item>
<item>
  <title>A Solar Video</title>
  <link>https://science.nasa.gov/image-article/apod-2026-december-11-sun/</link>
  <apod:hdurl>https://www.youtube.com/embed/abc</apod:hdurl>
</item>
<item>
  <title>Galaxies in the Furnace</title>
  <link>https://science.nasa.gov/image-article/apod-2026-december-5-galaxies-in-the-furnace/</link>
  <apod:hdurl>http://assets.science.nasa.gov/apod/2026/december/Fornax.png</apod:hdurl>
  <apod:credit><![CDATA[NASA, ESA &amp; Hubble]]></apod:credit>
  <apod:copyright></apod:copyright>
</item>
</channel></rss>"#;

    #[test]
    fn reads_the_new_apod_feed_when_the_api_is_down() {
        let entries = parse_feed(FEED).expect("parse feed");
        assert_eq!(entries.len(), 2, "the video day is skipped");
        assert_eq!(entries[0].date, "2026-12-12");
        assert_eq!(entries[0].title, "Phaethon's Brood");
        assert!(entries[0].image_url.ends_with("/Phaethon.jpg"));
        assert_eq!(entries[0].license.label, "© Mikiya Sato");
        assert_eq!(
            entries[0].license.source_url.as_deref(),
            Some("https://science.nasa.gov/image-article/apod-2026-december-12-phaethons-brood/")
        );
        assert_eq!(entries[0].canonical_media_key(), "apod:2026-12-12");
        assert_eq!(
            entries[0].description.as_deref(),
            Some("Based on its well-measured orbit, these meteors come from asteroid Phaethon.")
        );
        assert_eq!(entries[1].date, "2026-12-05");
        assert_eq!(entries[1].description, None);
        assert_eq!(
            entries[1].image_url,
            "https://assets.science.nasa.gov/apod/2026/december/Fornax.png"
        );
        assert_eq!(entries[1].license.label, "Public domain (NASA)");
        assert_eq!(entries[1].credit, "NASA, ESA & Hubble");
    }

    #[test]
    fn feed_without_pictures_or_dates_is_an_error() {
        assert!(parse_feed("<rss><channel></channel></rss>").is_err());
        assert!(parse_feed("<item><link>https://example.com/x</link><apod:hdurl>https://a/b.jpg</apod:hdurl></item>").is_err());
        assert_eq!(
            decode_entities("a &amp; b &#x27;c&#39; &bogus d"),
            "a & b 'c' &bogus d"
        );
    }

    #[test]
    fn errors_when_no_day_has_a_still_image() {
        assert!(parse_range(r#"[{"date":"2026-12-11","url":"x","media_type":"video"}]"#).is_err());
        assert!(parse_range("{\"code\":429}").is_err());
    }
}
