//! New-version notice: reads GitHub's "latest release" answer and decides when to tell people.
//!
//! Wally never updates itself. It only checks, at most once a day, whether a newer version has
//! been published, and shows a notice with a link to the release page.

use serde::{Deserialize, Serialize};

use crate::CoreError;

/// GitHub's API address for Wally's newest published release (drafts and pre-releases are
/// never returned).
pub const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/swamimishra/wally/releases/latest";

/// Wally's releases page; the notice links to one release on it.
const RELEASES_PAGE: &str = "https://github.com/swamimishra/wally/releases";

/// How long to wait between two checks.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

/// A version number like `0.5.2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    /// Major part.
    pub major: u64,
    /// Minor part.
    pub minor: u64,
    /// Patch part.
    pub patch: u64,
}

impl Version {
    /// Reads `0.5.2` or `v0.5.2`. Pre-release versions (`0.6.0-beta.1`), build tags and
    /// anything else return `None`, so people are only ever told about finished releases.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let text = raw.trim();
        let text = text
            .strip_prefix('v')
            .or_else(|| text.strip_prefix('V'))
            .unwrap_or(text);
        let mut parts = text.split('.');
        let mut next = || -> Option<u64> {
            let part = parts.next()?;
            if part.is_empty() || part.len() > 6 || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            part.parse().ok()
        };
        let version = Self {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        parts.next().is_none().then_some(version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The newest release on GitHub, as far as Wally needs to know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatestRelease {
    /// Its version number.
    pub version: Version,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// Reads GitHub's answer for the latest release.
///
/// # Errors
/// Returns [`CoreError`] when the answer isn't a finished release with a `vX.Y.Z` tag.
pub fn parse_latest_release(json: &str) -> Result<LatestRelease, CoreError> {
    let release: GitHubRelease = serde_json::from_str(json)?;
    if release.draft || release.prerelease {
        return Err(CoreError::Parse {
            source_name: "GitHub release",
            reason: String::from("not a finished release"),
        });
    }
    let version = Version::parse(&release.tag_name).ok_or_else(|| CoreError::Parse {
        source_name: "GitHub release",
        reason: format!("unexpected tag {:?}", release.tag_name),
    })?;
    Ok(LatestRelease { version })
}

/// The release page for `version`.
///
/// Built from the version number rather than taken from the answer, so the notice can only
/// ever open Wally's own releases page.
#[must_use]
pub fn release_page_url(version: Version) -> String {
    format!("{RELEASES_PAGE}/tag/v{version}")
}

/// What Wally remembers about new versions, saved in `version-check.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VersionCheck {
    /// When Wally last asked GitHub (Unix seconds), whether or not it got an answer.
    pub last_checked_epoch_secs: Option<u64>,
    /// The newest version GitHub reported, like `"0.6.0"`.
    pub latest_version: Option<String>,
    /// A version the person chose "Not now" for; its notice stays hidden.
    pub dismissed_version: Option<String>,
}

impl VersionCheck {
    /// Whether a day has passed since the last check (or there never was one).
    ///
    /// A clock set backwards also counts as due, so a wrong date can't stop checks for good.
    #[must_use]
    pub fn is_due(&self, now_epoch_secs: u64) -> bool {
        self.last_checked_epoch_secs.is_none_or(|last| {
            now_epoch_secs < last || now_epoch_secs - last >= CHECK_INTERVAL_SECS
        })
    }

    /// Notes that a check happened, and what it found if it got an answer.
    pub fn record(&mut self, now_epoch_secs: u64, found: Option<Version>) {
        self.last_checked_epoch_secs = Some(now_epoch_secs);
        if let Some(version) = found {
            self.latest_version = Some(version.to_string());
        }
    }

    /// The version to tell people about: newer than `current` and not dismissed.
    #[must_use]
    pub fn notice(&self, current: &str) -> Option<Version> {
        let latest = Version::parse(self.latest_version.as_deref()?)?;
        let current = Version::parse(current)?;
        let dismissed = self.dismissed_version.as_deref().and_then(Version::parse);
        (latest > current && dismissed != Some(latest)).then_some(latest)
    }

    /// Hides the notice for `version` until an even newer one comes out.
    pub fn dismiss(&mut self, version: Version) {
        self.dismissed_version = Some(version.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = CHECK_INTERVAL_SECS;

    #[test]
    fn reads_plain_and_v_prefixed_versions() {
        assert_eq!(
            Version::parse("v0.5.2"),
            Some(Version {
                major: 0,
                minor: 5,
                patch: 2
            })
        );
        assert_eq!(
            Version::parse(" 1.10.0 ").map(|v| v.to_string()),
            Some("1.10.0".into())
        );
        for bad in [
            "",
            "v",
            "0.5",
            "0.5.2.1",
            "0.6.0-beta.1",
            "0.5.x",
            "1..2",
            "+1.2.3",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad:?} should not parse");
        }
    }

    #[test]
    fn compares_versions_by_number_not_text() {
        let older = Version::parse("0.9.9").unwrap();
        let newer = Version::parse("0.10.0").unwrap();
        assert!(newer > older);
        assert!(Version::parse("1.0.0").unwrap() > newer);
    }

    #[test]
    fn reads_github_latest_release_answer() {
        let json = r#"{"tag_name":"v0.6.0","name":"Wally 0.6.0","draft":false,
            "prerelease":false,"html_url":"https://example.com/elsewhere"}"#;
        let release = parse_latest_release(json).unwrap();
        assert_eq!(release.version.to_string(), "0.6.0");
        // The link comes from the version number, never from the answer.
        assert_eq!(
            release_page_url(release.version),
            "https://github.com/swamimishra/wally/releases/tag/v0.6.0"
        );
    }

    #[test]
    fn ignores_drafts_pre_releases_and_odd_tags() {
        assert!(parse_latest_release(r#"{"tag_name":"v0.6.0","prerelease":true}"#).is_err());
        assert!(parse_latest_release(r#"{"tag_name":"v0.6.0","draft":true}"#).is_err());
        assert!(parse_latest_release(r#"{"tag_name":"nightly"}"#).is_err());
        assert!(parse_latest_release(r#"{"message":"Not Found"}"#).is_err());
        assert!(parse_latest_release("not json").is_err());
    }

    #[test]
    fn checks_at_most_once_a_day() {
        let mut check = VersionCheck::default();
        assert!(check.is_due(1_000_000));
        check.record(1_000_000, None);
        assert!(!check.is_due(1_000_000 + DAY - 1));
        assert!(check.is_due(1_000_000 + DAY));
        // A clock moved backwards doesn't block checks forever.
        assert!(check.is_due(10));
    }

    #[test]
    fn a_failed_check_keeps_the_last_known_version() {
        let mut check = VersionCheck::default();
        check.record(1, Version::parse("0.6.0"));
        check.record(2 + DAY, None);
        assert_eq!(check.latest_version.as_deref(), Some("0.6.0"));
        assert_eq!(check.last_checked_epoch_secs, Some(2 + DAY));
    }

    #[test]
    fn shows_a_notice_only_for_a_newer_version_not_dismissed() {
        let mut check = VersionCheck::default();
        assert_eq!(check.notice("0.5.2"), None);

        check.record(1, Version::parse("0.5.2"));
        assert_eq!(check.notice("0.5.2"), None, "same version");
        assert_eq!(check.notice("0.6.0"), None, "already newer than GitHub");

        check.record(2, Version::parse("0.6.0"));
        let found = check.notice("0.5.2").unwrap();
        assert_eq!(found.to_string(), "0.6.0");

        check.dismiss(found);
        assert_eq!(check.notice("0.5.2"), None, "dismissed");

        check.record(3, Version::parse("0.6.1"));
        assert_eq!(
            check.notice("0.5.2").map(|v| v.to_string()),
            Some("0.6.1".into()),
            "an even newer version shows again"
        );
    }

    #[test]
    fn old_and_damaged_files_load_with_defaults() {
        let check: VersionCheck = serde_json::from_str("{}").unwrap();
        assert_eq!(check, VersionCheck::default());
        let check: VersionCheck = serde_json::from_str(r#"{"latest_version":"garbage"}"#).unwrap();
        assert_eq!(check.notice("0.5.2"), None);
    }
}
