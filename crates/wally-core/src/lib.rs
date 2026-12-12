//! Core domain models, photo source abstractions, and cache rules for Wally.
//!
//! This crate is intentionally OS-independent and performs no network or filesystem
//! I/O directly, making all state transitions and parsers deterministically testable.

pub mod apod;
pub mod bing;
pub mod cache;
pub mod layout;
pub mod model;
pub mod release;
pub mod source;
pub mod wikimedia;

pub use bing::{BingParser, BingRequest};
pub use cache::{CacheManifest, CachedPhoto, PrunePlan, RotationChoice};
pub use layout::{BlurLayout, blur_layout, needs_blurred_background};
pub use model::{
    ABOUT_SUMMARY_CHARS, BingMarket, FitMode, PhotoEntry, PhotoLicense, PhotoSourceId, PinState,
    RotationInterval, Settings, ThemePreference, clean_description, date_parts,
    iso_date_from_unix_secs, long_date, parse_iso_date,
};
pub use release::{LatestRelease, Version, VersionCheck};
pub use source::{CoreError, PhotoQuery, PhotoSource};
