use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::adapters::driven::recording_store::folder::replace;
use crate::adapters::driven::storage_error;
use crate::domain::huddle::HuddleKey;
use crate::ports::driven::huddle_log::HuddleLog;
use crate::ports::driven::StorageError;

#[derive(Default)]
pub struct MemoryHuddleLog(Mutex<BTreeSet<HuddleKey>>);

impl HuddleLog for MemoryHuddleLog {
    fn load(&self) -> Result<BTreeSet<HuddleKey>, StorageError> {
        Ok(self.0.lock().expect("the log's lock").clone())
    }

    fn save(&self, brought: &BTreeSet<HuddleKey>) -> Result<(), StorageError> {
        self.0.lock().expect("the log's lock").clone_from(brought);
        Ok(())
    }
}

pub struct FileHuddleLog(pub PathBuf);

impl HuddleLog for FileHuddleLog {
    fn load(&self) -> Result<BTreeSet<HuddleKey>, StorageError> {
        match std::fs::read(&self.0) {
            // One that cannot be read must not keep every huddle out. Those that are here are known without it.
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeSet::new()),
            Err(e) => Err(storage_error(e)),
        }
    }

    fn save(&self, brought: &BTreeSet<HuddleKey>) -> Result<(), StorageError> {
        replace(&self.0, &serde_json::to_vec_pretty(brought).map_err(|e| StorageError::Broken(e.to_string()))?)
    }
}
