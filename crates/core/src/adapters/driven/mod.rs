//! Grouped by resource, so the second implementation lands beside the first.

pub mod account_pages;
pub mod account_store;
pub mod backup;
pub mod catalog;
pub mod clock;
pub mod downloads;
pub(crate) mod ffmpeg;
pub mod huddle_feed;
pub mod idle_time;
pub mod media_finisher;
pub mod meeting_feed;
pub mod messenger;
pub mod outbox_store;
pub mod recording_store;
pub mod schedule;
pub mod settings_store;
pub mod transcriber;
pub mod updates;
pub mod video_maker;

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
