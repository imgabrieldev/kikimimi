//! What the page saw in Meet's captions.

use serde::{Deserialize, Serialize};

use super::EpochMs;

/// One look at the caption rows: the ones that changed since the last, and the ones Meet took away.
///
/// A row holds one person's whole stretch of talking and Meet rewrites it as they speak, so each change
/// carries the row's full text. Every row is sent, because two people can be talking at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptionChange {
    /// When the page saw it.
    pub t: EpochMs,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<CaptionRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptionRow {
    /// The page's number for the row's element. A redrawn row gets a new one.
    pub row: u64,
    pub speaker: String,
    pub text: String,
}
