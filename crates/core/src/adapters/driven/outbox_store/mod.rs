use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::adapters::driven::recording_store::folder::replace_private;
use crate::adapters::driven::storage_error;
use crate::domain::meeting::MeetingCode;
use crate::domain::outbox::{Channel, ChannelId, Delivery, Outbox, Rule, Secret, Service};
use crate::domain::recording::RecordingId;
use crate::ports::driven::outbox_store::OutboxStore;
use crate::ports::driven::StorageError;

#[derive(Default)]
pub struct MemoryOutbox {
    kept: Mutex<Outbox>,
    full: AtomicBool,
}

impl MemoryOutbox {
    /// A disk with no room left, or with some again.
    pub fn is_full(&self, full: bool) {
        self.full.store(full, Ordering::Relaxed);
    }
}

impl OutboxStore for MemoryOutbox {
    fn load(&self) -> Result<Outbox, StorageError> {
        Ok(self.kept.lock().expect("the outbox's lock").clone())
    }

    fn save(&self, outbox: &Outbox) -> Result<(), StorageError> {
        if self.full.load(Ordering::Relaxed) {
            return Err(StorageError::Full);
        }
        *self.kept.lock().expect("the outbox's lock") = outbox.clone();
        Ok(())
    }
}

/// A file that only its owner reads.
pub struct FileOutbox(pub PathBuf);

/// The channel with its key in sight, which only this file has.
#[derive(Serialize, Deserialize)]
struct Kept {
    id: ChannelId,
    service: Service,
    name: String,
    #[serde(default)]
    team: String,
    #[serde(default)]
    private: bool,
    place: String,
    key: String,
    limit: u64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Contents {
    channels: Vec<Kept>,
    rules: BTreeMap<MeetingCode, Rule>,
    deliveries: BTreeMap<RecordingId, Vec<Delivery>>,
}

impl OutboxStore for FileOutbox {
    fn load(&self) -> Result<Outbox, StorageError> {
        let contents: Contents = match std::fs::read(&self.0) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| {
                // The next save writes over it, and it has keys the user would have to look for again.
                let _ = replace_private(&self.0.with_extension("broken.json"), &bytes);
                StorageError::Broken(e.to_string())
            })?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Contents::default(),
            Err(e) => return Err(storage_error(e)),
        };
        let channel = |Kept { id, service, name, team, private, place, key, limit }| Channel {
            id,
            service,
            name,
            team,
            private,
            place,
            key: Secret::new(key),
            limit,
        };
        Ok(Outbox {
            channels: contents.channels.into_iter().map(channel).collect(),
            rules: contents.rules,
            deliveries: contents.deliveries,
        })
    }

    fn save(&self, outbox: &Outbox) -> Result<(), StorageError> {
        let kept = |channel: &Channel| Kept {
            id: channel.id.clone(),
            service: channel.service,
            name: channel.name.clone(),
            team: channel.team.clone(),
            private: channel.private,
            place: channel.place.clone(),
            key: channel.key.reveal().to_string(),
            limit: channel.limit,
        };
        let contents = Contents {
            channels: outbox.channels.iter().map(kept).collect(),
            rules: outbox.rules.clone(),
            deliveries: outbox.deliveries.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&contents).map_err(|e| StorageError::Broken(e.to_string()))?;
        replace_private(&self.0, &bytes)
    }
}
