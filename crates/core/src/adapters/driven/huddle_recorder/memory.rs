use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::domain::huddle::{Huddle, HuddleKey};
use crate::domain::outbox::Trouble;
use crate::ports::driven::huddle_recorder::{HuddleRecorder, Readiness, SoundError};
use crate::ports::driven::StorageError;

/// A recorder with the huddles it was given.
#[derive(Default)]
pub struct MemoryHuddles {
    readiness: Mutex<Readiness>,
    finished: Mutex<BTreeMap<HuddleKey, Huddle>>,
    /// What the next sound meets. After it everything works again.
    trouble: Mutex<Option<Trouble>>,
    /// Nobody can list what is there now.
    pub is_moving: AtomicBool,
    /// How often it was looked at. Each time a real one reads its folder and starts a program.
    pub looks: AtomicUsize,
}

impl MemoryHuddles {
    pub fn set(&self, readiness: Readiness) {
        *self.readiness.lock().expect("the readiness' lock") = readiness;
    }

    pub fn finish(&self, key: &str, huddle: Huddle) {
        self.finished.lock().expect("the huddles' lock").insert(HuddleKey(key.into()), huddle);
    }

    pub fn throw_away(&self, key: &str) {
        self.finished.lock().expect("the huddles' lock").remove(&HuddleKey(key.into()));
    }

    pub fn fail_next(&self, why: Trouble) {
        *self.trouble.lock().expect("the trouble's lock") = Some(why);
    }
}

impl HuddleRecorder for MemoryHuddles {
    fn readiness(&self) -> Readiness {
        self.looks.fetch_add(1, Ordering::Relaxed);
        self.readiness.lock().expect("the readiness' lock").clone()
    }

    fn finished(&self) -> Result<Vec<HuddleKey>, StorageError> {
        if self.is_moving.load(Ordering::Relaxed) {
            return Err(StorageError::Missing);
        }
        let finished = self.finished.lock().expect("the huddles' lock");
        let mut keys: Vec<_> = finished.iter().map(|(key, huddle)| (huddle.started_at, key.clone())).collect();
        keys.sort();
        Ok(keys.into_iter().map(|(_, key)| key).collect())
    }

    fn read(&self, key: &HuddleKey) -> Result<Huddle, StorageError> {
        self.finished.lock().expect("the huddles' lock").get(key).cloned().ok_or(StorageError::Missing)
    }

    fn sound(&self, key: &HuddleKey, go_on: &dyn Fn() -> bool) -> Result<Vec<u8>, SoundError> {
        self.read(key)?;
        if !go_on() {
            return Err(SoundError::Stopped);
        }
        match self.trouble.lock().expect("the trouble's lock").take() {
            Some(why) => Err(SoundError::Failed(why)),
            None => Ok(format!("the sound of {}", key.0).into_bytes()),
        }
    }
}
