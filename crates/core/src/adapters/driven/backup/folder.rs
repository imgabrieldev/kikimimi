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
        if done.is_dir() {
            return copy_files(&from, &done);
        }
        let _ = fs::remove_dir_all(&partial);
        fs::create_dir_all(&partial).map_err(storage_error)?;
        copy_files(&from, &partial).inspect_err(|_| {
            let _ = fs::remove_dir_all(&partial);
        })?;
        fs::rename(&partial, &done).map_err(storage_error)
    }

    fn has(&self, id: &RecordingId) -> Result<bool, StorageError> {
        Ok(self.place()?.join(id.as_str()).is_dir())
    }
}

/// All but the one video, which is made out of the rest and can be made again, and but what is there already: Drive sends
/// every file over the network that is written, also one with the same in it.
fn copy_files(from: &Path, to: &Path) -> Result<(), StorageError> {
    for entry in fs::read_dir(from).map_err(storage_error)?.flatten() {
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        if from.is_file() && entry.file_name() != VIDEO && !is_copied(&from, &to) {
            fs::copy(from, to).map_err(storage_error)?;
        }
    }
    Ok(())
}

/// As long as this one, and not older. On a Mac a copy has the time of its file.
fn is_copied(from: &Path, to: &Path) -> bool {
    let state = |path: &Path| fs::metadata(path).and_then(|file| Ok((file.len(), file.modified()?)));
    matches!((state(from), state(to)), (Ok((length, at)), Ok((there, since))) if length == there && at <= since)
}
