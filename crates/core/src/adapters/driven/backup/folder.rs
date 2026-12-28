//! A folder that something else keeps safe: the one Google Drive for desktop mirrors, or another disk.

use std::fs;
use std::path::{Path, PathBuf};

use crate::adapters::driven::recording_store::folder::VIDEO;
use crate::adapters::driven::storage_error;
use crate::domain::recording::RecordingId;
use crate::ports::driven::backup::Backup;
use crate::ports::driven::StorageError;

/// The folder made inside the one the user chose.
const FOLDER: &str = "Meeting Recorder";

pub struct FolderBackup {
    recordings: PathBuf,
    target: PathBuf,
}

impl FolderBackup {
    pub fn new(recordings: impl Into<PathBuf>, target: impl Into<PathBuf>) -> Self {
        Self { recordings: recordings.into(), target: target.into() }
    }

    /// The user's own folder has to be there already. Making it would hide that Drive is not running or
    /// that the disk is out, and fill the computer instead.
    fn place(&self) -> Result<PathBuf, StorageError> {
        if self.target.is_dir() {
            Ok(self.target.join(FOLDER))
        } else {
            Err(StorageError::Missing)
        }
    }
}

impl Backup for FolderBackup {
    fn copy(&self, id: &RecordingId) -> Result<(), StorageError> {
        let place = self.place()?;
        let from = self.recordings.join(id.as_str());
        if !from.is_dir() {
            return Err(StorageError::Missing);
        }
        let (partial, done) = (place.join(format!(".{}.partial", id.as_str())), place.join(id.as_str()));
        let _ = fs::remove_dir_all(&partial);
        fs::create_dir_all(&partial).map_err(storage_error)?;
        copy_files(&from, &partial).inspect_err(|_| {
            let _ = fs::remove_dir_all(&partial);
        })?;
        if done.exists() {
            fs::remove_dir_all(&done).map_err(storage_error)?;
        }
        fs::rename(&partial, &done).map_err(storage_error)
    }

    fn has(&self, id: &RecordingId) -> Result<bool, StorageError> {
        Ok(self.place()?.join(id.as_str()).is_dir())
    }
}

/// All but the one video, which is made out of the rest and can be made again.
fn copy_files(from: &Path, to: &Path) -> Result<(), StorageError> {
    for entry in fs::read_dir(from).map_err(storage_error)?.flatten() {
        if entry.path().is_file() && entry.file_name() != VIDEO {
            fs::copy(entry.path(), to.join(entry.file_name())).map_err(storage_error)?;
        }
    }
    Ok(())
}
