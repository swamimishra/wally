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

/// Reads one day's APOD web page, used when NASA's API is down or slow.
///
/// The page gives the full-size picture as a link to `image/...`, the title in the page
/// title, and the credit (with "Copyright" when the picture isn't public domain).
///
/// # Errors
/// Returns [`CoreError::Parse`] when the page holds no still image (for example a video day).
pub fn parse_day_page(html: &str, iso_date: &str) -> Result<PhotoEntry, CoreError> {
    let parse_err = |reason: &str| CoreError::Parse {
        source_name: "NASA APOD",
        reason: reason.to_owned(),
    };
    let lower = html.to_ascii_lowercase();
    // A missing or moved page redirects to NASA's APOD home page, which shows another day's
    // picture. Only accept a page that names the day we asked for.
    let (year, month, day) =
        crate::parse_iso_date(iso_date).ok_or_else(|| parse_err("bad date"))?;
    let month_name = MONTHS
        .get(usize::try_from(month - 1).unwrap_or(usize::MAX))
        .ok_or_else(|| parse_err("bad date"))?;
    // APOD writes dates like "2026 December 5"; accept "05" too.
    let text = collapse_text(&lower);
    let names_day = [format!("{year} {month_name} {day}"), format!("{year} {month_name} {day:02}")]
        .iter()
        .any(|d| text.contains(&d.to_ascii_lowercase()));
    if !names_day {
        return Err(parse_err("the page is not for the day asked for"));
    }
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

/// Reads one day's APOD web page, used when NASA's API is down or slow.
///
/// The page gives the full-size picture as a link to `image/...`, the title in the page
/// title, and the credit (with "Copyright" when the picture isn't public domain).
///
/// # Errors
/// Returns [`CoreError::Parse`] when the page holds no still image (for example a video day).
pub fn parse_day_page(html: &str, iso_date: &str) -> Result<PhotoEntry, CoreError> {
    let parse_err = |reason: &str| CoreError::Parse {
        source_name: "NASA APOD",
        reason: reason.to_owned(),
    };
    let lower = html.to_ascii_lowercase();
    // A missing or moved page redirects to NASA's APOD home page, which shows another day's
    // picture. Only accept a page that names the day we asked for.
    let (year, month, day) =
        crate::parse_iso_date(iso_date).ok_or_else(|| parse_err("bad date"))?;
    let month_name = MONTHS
        .get(usize::try_from(month - 1).unwrap_or(usize::MAX))
        .ok_or_else(|| parse_err("bad date"))?;
    let day_text = format!("{year} {month_name} {day}").to_ascii_lowercase();
    if !collapse_text(&lower).contains(&day_text) {
        return Err(parse_err("the page is not for the day asked for"));
    }
    let image_url = ["href=\"image/", "src=\"image/"]
        .iter()
        .find_map(|marker| {
            lower.match_indices(marker).find_map(|(at, _)| {
                let start = at + marker.len() - "image/".len();
                let end = start + lower[start..].find('"')?;
                let url = format!("https://apod.nasa.gov/apod/{}", &html[start..end]);
                is_still_image(&url).then_some(url)
            })
        })
        .ok_or_else(|| parse_err("no still image on the page"))?;

    let title = lower
        .find("<title>")
        .and_then(|at| {
            let start = at + "<title>".len();
            let end = start + lower[start..].find("</title>")?;
            let raw = &html[start..end];
            let after = raw.split_once(" - ").map_or(raw, |(_, t)| t);
            Some(collapse_text(after))
        })
        .unwrap_or_default();

    let credit_block = lower.find("credit").map(|at| {
        let end = lower[at..]
            .find("</center>")
            .map_or(lower.len(), |e| at + e);
        collapse_text(&strip_tags(&html[at..end]))
    });
    let (label, credit) = match credit_block {
        Some(block) if block.to_ascii_lowercase().contains("copyright") => {
            let owner = block
                .split_once(':')
                .map_or(block.as_str(), |(_, who)| who)
                .trim()
                .to_owned();
            let owner = if owner.is_empty() {
                String::from("see the APOD page")
            } else {
                owner
            };
            (format!("© {owner}"), owner)
        }
        _ => (String::from("Public domain (NASA)"), String::from("NASA")),
    };

    Ok(PhotoEntry {
        id: iso_date.to_owned(),
        date: iso_date.to_owned(),
        source: PhotoSourceId::NasaApod,
        title,
        location: None,
        credit,
        image_url,
        license: PhotoLicense {
            label,
            source_url: apod_page(iso_date),
        },
        markets: Vec::new(),
    })
}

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

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&nbsp;", " ")
}

fn collapse_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The APOD web page for a date, e.g. `https://apod.nasa.gov/apod/ap261212.html`.
#[must_use]
pub fn day_page_url(iso_date: &str) -> Option<String> {
    apod_page(iso_date)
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

    const PAGE: &str = r#"<html><head>
<title> APOD: 2026 December 12 - Geminids over
 the Desert </title></head><body><center><h1>Astronomy Picture of the Day</h1>
<p><a href="image/2612/gem_big.jpg">
<IMG SRC="image/2612/gem_1024.jpg" alt="meteors"></a></center>
<center><b> Geminids over the Desert </b> <br>
<b> Image Credit &amp; <a href="lib/about_apod.html#srapply">Copyright</a>: </b>
<a href="https://example.com">Jane  Sky</a>
</center><p> Explanation: ...</p></body></html>"#;

    #[test]
    fn reads_a_day_page_when_the_api_is_down() {
        let entry = parse_day_page(PAGE, "2026-12-12").expect("parse page");
        assert_eq!(entry.title, "Geminids over the Desert");
        assert_eq!(
            entry.image_url,
            "https://apod.nasa.gov/apod/image/2612/gem_big.jpg"
        );
        assert_eq!(entry.license.label, "© Jane Sky");
        assert_eq!(entry.credit, "Jane Sky");
        assert_eq!(entry.canonical_media_key(), "apod:2026-12-12");
        assert_eq!(
            day_page_url("2026-12-12").as_deref(),
            Some("https://apod.nasa.gov/apod/ap261212.html")
        );
    }

    #[test]
    fn day_page_without_copyright_is_public_domain_and_videos_are_skipped() {
        let nasa = PAGE.replace(
            r#"<b> Image Credit &amp; <a href="lib/about_apod.html#srapply">Copyright</a>: </b>"#,
            "<b> Image Credit: </b>",
        );
        let entry = parse_day_page(&nasa, "2026-12-12").expect("parse page");
        assert_eq!(entry.license.label, "Public domain (NASA)");
        let video = r#"<title>APOD: 2026 December 11 - Sun</title>
<iframe src="https://www.youtube.com/embed/abc"></iframe><center>Video Credit: NASA</center>"#;
        assert!(parse_day_page(video, "2026-12-11").is_err());
        assert!(
            parse_day_page(PAGE, "2026-12-11").is_err(),
            "a page for another day (such as the home page after a redirect) is refused"
        );
    }

    #[test]
    fn errors_when_no_day_has_a_still_image() {
        assert!(parse_range(r#"[{"date":"2026-12-11","url":"x","media_type":"video"}]"#).is_err());
        assert!(parse_range("{\"code\":429}").is_err());
    }
}
