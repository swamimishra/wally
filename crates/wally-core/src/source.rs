//! Photo source trait and error definitions.

use thiserror::Error;

use crate::{PhotoEntry, PhotoSourceId};

/// Errors produced by core domain parsers, cache logic, or photo sources.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Failed to parse a source response payload.
    #[error("failed to parse {source_name} payload: {reason}")]
    Parse {
        /// Human-readable source identifier.
        source_name: &'static str,
        /// Underlying failure details.
        reason: String,
    },

    /// JSON serialization or deserialization failed.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    /// Network or transport error surfaced by an adapter.
    #[error("transport error: {0}")]
    Transport(String),
}

/// Parameters passed to a [`PhotoSource`] when fetching recent wallpapers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoQuery {
    /// Market/region code (e.g., `"en-US"`).
    pub region: String,
    /// Maximum number of recent days requested.
    pub max_days: usize,
    /// Largest target monitor dimensions `(width, height)` in pixels.
    pub target_resolution: (u32, u32),
}

impl Default for PhotoQuery {
    fn default() -> Self {
        Self {
            region: String::from("en-US"),
            max_days: 8,
            target_resolution: (1920, 1080),
        }
    }
}

/// Pluggable wallpaper feed interface implemented by each provider.
pub trait PhotoSource {
    /// Stable source identifier.
    fn id(&self) -> PhotoSourceId;

    /// Fetches recent photo entries using the supplied query parameters.
    ///
    /// # Errors
    /// Returns [`CoreError`] when transport or response parsing fails.
    fn fetch_recent(&self, query: &PhotoQuery) -> Result<Vec<PhotoEntry>, CoreError>;
}
