//! Grouped by resource, so the second implementation lands beside the first.

pub mod backup;
pub mod catalog;
pub mod clock;
pub mod media_finisher;
pub mod meeting_feed;
pub mod recording_store;
pub mod schedule;
pub mod settings_store;

use std::io;

use crate::ports::driven::StorageError;

pub(crate) fn storage_error(error: io::Error) -> StorageError {
    match error.kind() {
        io::ErrorKind::NotFound => StorageError::Missing,
        io::ErrorKind::AlreadyExists => StorageError::AlreadyExists,
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => StorageError::Full,
        _ => StorageError::Broken(error.to_string()),
    }
}
