use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::domain::recording::RecordingId;
use crate::ports::driven::backup::Backup;
use crate::ports::driven::StorageError;

#[derive(Default)]
pub struct MemoryBackup {
    copies: Mutex<BTreeSet<RecordingId>>,
    away: AtomicBool,
}

impl MemoryBackup {
    /// The target comes and goes, as a disk or a synced folder does.
    pub fn set_away(&self, away: bool) {
        self.away.store(away, Ordering::SeqCst);
    }

    fn reachable(&self) -> Result<(), StorageError> {
        if self.away.load(Ordering::SeqCst) {
            Err(StorageError::Missing)
        } else {
            Ok(())
        }
    }
}

impl Backup for MemoryBackup {
    fn copy(&self, id: &RecordingId) -> Result<(), StorageError> {
        self.reachable()?;
        self.copies.lock().expect("the backup's lock").insert(id.clone());
        Ok(())
    }

    fn has(&self, id: &RecordingId) -> Result<bool, StorageError> {
        self.reachable()?;
        Ok(self.copies.lock().expect("the backup's lock").contains(id))
    }
}
