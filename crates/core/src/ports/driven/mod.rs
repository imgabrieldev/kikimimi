pub mod account_pages;
pub mod account_store;
pub mod backup;
pub mod catalog;
pub mod clock;
pub mod downloads;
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

use std::fmt;
use std::fs::File;
use std::io::{self, Cursor, Read};
use std::path::PathBuf;

use crate::domain::outbox::Trouble;

/// Where the bytes of a file are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    OnDisk(PathBuf),
    Here(Vec<u8>),
}

impl Content {
    pub fn length(&self) -> io::Result<u64> {
        match self {
            Self::OnDisk(path) => Ok(std::fs::metadata(path)?.len()),
            Self::Here(bytes) => Ok(bytes.len() as u64),
        }
    }

    pub fn read(&self) -> io::Result<Box<dyn Read + Send + '_>> {
        Ok(match self {
            Self::OnDisk(path) => Box::new(File::open(path)?),
            Self::Here(bytes) => Box::new(Cursor::new(bytes)),
        })
    }
}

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

impl From<StorageError> for Trouble {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::Full => Self::DiskFull,
            other => Self::Other { said: other.to_string() },
        }
    }
}
