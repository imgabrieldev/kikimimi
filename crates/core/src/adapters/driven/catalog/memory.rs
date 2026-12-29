use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::domain::recording::{Recording, RecordingId};
use crate::domain::search::fold;
use crate::domain::transcript::Transcript;
use crate::ports::driven::catalog::{summarise, Catalog, Hit, Summary};
use crate::ports::driven::StorageError;

#[derive(Default)]
pub struct MemoryCatalog {
    kept: Mutex<BTreeMap<RecordingId, (Summary, Transcript)>>,
    is_full: AtomicBool,
}

impl MemoryCatalog {
    /// As when its disk has no room for one more, or has some again.
    pub fn set_full(&self, is_full: bool) {
        self.is_full.store(is_full, Ordering::Relaxed);
    }
}

impl Catalog for MemoryCatalog {
    fn index(&self, recording: &Recording, transcript: &Transcript) -> Result<(), StorageError> {
        if self.is_full.load(Ordering::Relaxed) {
            return Err(StorageError::Full);
        }
        let entry = (summarise(recording, transcript), transcript.clone());
        self.kept.lock().expect("the catalog's lock").insert(recording.id.clone(), entry);
        Ok(())
    }

    fn remove(&self, id: &RecordingId) -> Result<(), StorageError> {
        self.kept.lock().expect("the catalog's lock").remove(id);
        Ok(())
    }

    fn clear(&self) -> Result<(), StorageError> {
        self.kept.lock().expect("the catalog's lock").clear();
        Ok(())
    }

    fn list(&self) -> Result<Vec<Summary>, StorageError> {
        Ok(self.kept.lock().expect("the catalog's lock").values().rev().map(|(summary, _)| summary.clone()).collect())
    }

    fn search(&self, text: &str) -> Result<Vec<Hit>, StorageError> {
        let wanted = fold(text.trim());
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let kept = self.kept.lock().expect("the catalog's lock");
        let hits = kept.iter().rev().flat_map(|(id, (_, transcript))| {
            let lines = transcript.lines.iter();
            let wanted = &wanted;
            lines
                .filter(move |l| fold(&l.text).contains(wanted) || fold(&l.speaker).contains(wanted))
                .map(|line| Hit { id: id.clone(), line: line.clone() })
        });
        Ok(hits.collect())
    }
}
