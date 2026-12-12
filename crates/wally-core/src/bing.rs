//! Bing Daily Photo (`HPImageArchive.aspx`) URL builder and JSON response parser.

use serde::Deserialize;

use crate::{CoreError, PhotoEntry, PhotoLicense, PhotoQuery, PhotoSourceId};

const BING_BASE_URL: &str = "https://www.bing.com";
const BING_ARCHIVE_PATH: &str = "/HPImageArchive.aspx";
const BING_MAX_DAYS: usize = 8;

/// HTTP request specification for Bing's daily image archive endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BingRequest;

impl BingRequest {
    /// Builds the `HPImageArchive.aspx` URL starting at `idx = 0`, clamping `max_days` to `1..=8`.
    #[must_use]
    pub fn archive_url(query: &PhotoQuery) -> String {
        Self::archive_url_with_offset(&query.region, 0, query.max_days)
    }

    /// Builds the `HPImageArchive.aspx` URL with an explicit day offset (`idx`) up to Bing's archive window.
    #[must_use]
    pub fn archive_url_with_offset(region: &str, idx: usize, max_days: usize) -> String {
        let count = max_days.clamp(1, BING_MAX_DAYS);
        let market = if region.trim().is_empty() {
            "en-US"
        } else {
            region.trim()
        };
        format!(
            "{BING_BASE_URL}{BING_ARCHIVE_PATH}?format=js&idx={idx}&n={count}&mkt={market}&uhd=1"
        )
    }

    /// Selects the highest appropriate resolution suffix (`_UHD.jpg` vs `_1920x1080.jpg`).
    #[must_use]
    pub fn resolution_url(url_base: &str, target_resolution: (u32, u32)) -> String {
        let (width, height) = target_resolution;
        let suffix = if width > 1920 || height > 1080 {
            "_UHD.jpg"
        } else {
            "_1920x1080.jpg"
        };
        if url_base.starts_with("http://") || url_base.starts_with("https://") {
            format!("{url_base}{suffix}")
        } else {
            format!("{BING_BASE_URL}{url_base}{suffix}")
        }
    }
}

#[derive(Debug, Deserialize)]
struct BingArchivePayload {
    #[serde(default)]
    images: Vec<BingImageRecord>,
}

#[derive(Debug, Deserialize)]
struct BingImageRecord {
    startdate: String,
    urlbase: String,
    #[serde(default)]
    copyright: String,
    #[serde(default)]
    copyrightlink: String,
    #[serde(default)]
    title: String,
}

/// Stateless parser converting Bing `HPImageArchive.aspx` JSON into [`PhotoEntry`] items.
pub struct BingParser;

impl BingParser {
    /// Parses a Bing JSON response into normalized [`PhotoEntry`] records.
    ///
    /// # Errors
    /// Returns [`CoreError::Parse`] if the JSON is invalid or contains no usable entries.
    pub fn parse_response(
        json_body: &str,
        region: &str,
        target_resolution: (u32, u32),
    ) -> Result<Vec<PhotoEntry>, CoreError> {
        let payload: BingArchivePayload =
            serde_json::from_str(json_body).map_err(|err| CoreError::Parse {
                source_name: "Bing",
                reason: err.to_string(),
            })?;

        if payload.images.is_empty() {
            return Err(CoreError::Parse {
                source_name: "Bing",
                reason: String::from("response contained zero image records"),
            });
        }

        let market = if region.trim().is_empty() {
            "en-US"
        } else {
            region.trim()
        };

        let entries = payload
            .images
            .into_iter()
            .filter(|item| !item.urlbase.trim().is_empty())
            .map(|item| {
                let iso_date = format_bing_date(&item.startdate);
                let (parsed_title, credit) = split_copyright(&item.copyright);
                let raw_title = item.title.trim();
                let title = if raw_title.is_empty() || raw_title.eq_ignore_ascii_case("info") {
                    parsed_title.clone()
                } else {
                    raw_title.to_owned()
                };
                // Bing's caption ("Snowy ridge in the Alps, Switzerland") says where the photo
                // was taken; keep it as the story when it adds something to the title.
                let description = crate::clean_description(&parsed_title)
                    .filter(|caption| !caption.eq_ignore_ascii_case(&title));
                let image_url = BingRequest::resolution_url(&item.urlbase, target_resolution);
                let source_url = (!item.copyrightlink.trim().is_empty())
                    .then(|| item.copyrightlink.trim().to_owned());

                PhotoEntry {
                    id: format!("{}_{}", item.startdate, market),
                    date: iso_date,
                    source: PhotoSourceId::Bing,
                    title,
                    location: None,
                    credit,
                    image_url,
                    license: PhotoLicense {
                        label: String::from("Bing Daily Wallpaper (personal desktop use)"),
                        source_url,
                    },
                    markets: vec![market.to_owned()],
                    description,
                }
            })
            .collect::<Vec<_>>();

        if entries.is_empty() {
            return Err(CoreError::Parse {
                source_name: "Bing",
                reason: String::from("no entries included a valid urlbase"),
            });
        }

        Ok(entries)
    }
}

fn format_bing_date(raw: &str) -> String {
    if raw.len() == 8 && raw.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}-{}", &raw[0..4], &raw[4..6], &raw[6..8])
    } else {
        raw.to_owned()
    }
}

fn split_copyright(copyright: &str) -> (String, String) {
    let trimmed = copyright.trim();
    if let Some((left, right)) = trimmed.rsplit_once('(') {
        let title = left.trim();
        let credit = right.trim_end_matches(')').trim();
        if !title.is_empty() && !credit.is_empty() {
            return (title.to_owned(), credit.to_owned());
        }
    }
    let fallback_title = if trimmed.is_empty() {
        String::from("Bing Daily Photo")
    } else {
        trimmed.to_owned()
    };
    (fallback_title, String::from("Microsoft Bing"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_JSON: &str = r#"{
        "images": [
            {
                "startdate": "20261207",
                "urlbase": "/th?id=OHR.WinterAlps_EN-US12345",
                "copyright": "Snowy ridge in the Alps (© Alpine Photographer/Getty)",
                "copyrightlink": "https://www.bing.com/search?q=Alps",
                "title": "Winter Ridge"
            },
            {
                "startdate": "20261206",
                "urlbase": "/th?id=OHR.DesertDunes_EN-US67890",
                "copyright": "Golden dunes at dusk",
                "copyrightlink": "",
                "title": ""
            }
        ]
    }"#;

    #[test]
    fn archive_url_clamps_day_count_to_bing_limit() {
        let query = PhotoQuery {
            region: String::from("en-IN"),
            max_days: 30,
            target_resolution: (3840, 2160),
        };
        let url = BingRequest::archive_url(&query);
        assert_eq!(
            url,
            "https://www.bing.com/HPImageArchive.aspx?format=js&idx=0&n=8&mkt=en-IN&uhd=1"
        );
    }

    #[test]
    fn resolution_url_picks_uhd_above_1080p() {
        assert_eq!(
            BingRequest::resolution_url("/th?id=OHR.Test", (2560, 1440)),
            "https://www.bing.com/th?id=OHR.Test_UHD.jpg"
        );
        assert_eq!(
            BingRequest::resolution_url("/th?id=OHR.Test", (1920, 1080)),
            "https://www.bing.com/th?id=OHR.Test_1920x1080.jpg"
        );
    }

    #[test]
    fn parses_bing_entries_with_title_and_credit_fallbacks() {
        let entries = BingParser::parse_response(SAMPLE_JSON, "en-US", (3840, 2160)).unwrap();
        assert_eq!(entries.len(), 2);

        assert_eq!(entries[0].id, "20261207_en-US");
        assert_eq!(entries[0].date, "2026-12-07");
        assert_eq!(entries[0].title, "Winter Ridge");
        assert_eq!(entries[0].credit, "© Alpine Photographer/Getty");
        assert!(entries[0].image_url.ends_with("_UHD.jpg"));
        assert_eq!(
            entries[0].license.source_url.as_deref(),
            Some("https://www.bing.com/search?q=Alps")
        );

        assert_eq!(
            entries[0].description.as_deref(),
            Some("Snowy ridge in the Alps"),
            "the caption is kept when it adds to the title"
        );

        assert_eq!(entries[1].date, "2026-12-06");
        assert_eq!(entries[1].title, "Golden dunes at dusk");
        assert_eq!(entries[1].credit, "Microsoft Bing");
        assert_eq!(entries[1].license.source_url, None);
        assert_eq!(
            entries[1].description, None,
            "no story when the caption is already the title"
        );
    }

    #[test]
    fn rejects_empty_images_array() {
        let err =
            BingParser::parse_response(r#"{"images":[]}"#, "en-US", (1920, 1080)).unwrap_err();
        assert!(err.to_string().contains("zero image records"));
    }
}
