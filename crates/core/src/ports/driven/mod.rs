pub mod backup;
pub mod catalog;
pub mod clock;
pub mod media_finisher;
pub mod meeting_feed;
pub mod recording_store;
pub mod schedule;
pub mod settings_store;

use std::fmt;

/// Why something kept on disk could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    Missing,
    AlreadyExists,
    Full,
    Broken(String),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => write!(f, "it is not there"),
            Self::AlreadyExists => write!(f, "it already exists"),
            Self::Full => write!(f, "the disk is full"),
            Self::Broken(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for StorageError {}
