//! Core domain models, photo source abstractions, and cache rules for Wally.
//!
//! This crate is intentionally OS-independent and performs no network or filesystem
//! I/O directly, making all state transitions and parsers deterministically testable.

pub mod bing;
pub mod cache;
pub mod model;
pub mod source;

pub use bing::{BingParser, BingRequest};
pub use cache::{CacheManifest, CachedPhoto, PrunePlan};
pub use model::{FitMode, PhotoEntry, PhotoLicense, PhotoSourceId, PinState, Settings};
pub use source::{CoreError, PhotoQuery, PhotoSource};
