use std::path::PathBuf;
use std::sync::Mutex;

use crate::adapters::driven::recording_store::folder::replace;
use crate::adapters::driven::storage_error;
use crate::domain::settings::Settings;
use crate::ports::driven::settings_store::SettingsStore;
use crate::ports::driven::StorageError;

#[derive(Default)]
pub struct MemorySettings(Mutex<Option<Settings>>);

impl SettingsStore for MemorySettings {
    fn load(&self) -> Result<Option<Settings>, StorageError> {
        Ok(self.0.lock().expect("the settings' lock").clone())
    }

    fn save(&self, settings: &Settings) -> Result<(), StorageError> {
        *self.0.lock().expect("the settings' lock") = Some(settings.clone());
        Ok(())
    }
}

pub struct FileSettings(pub PathBuf);

impl SettingsStore for FileSettings {
    fn load(&self) -> Result<Option<Settings>, StorageError> {
        match std::fs::read(&self.0) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|e| StorageError::Broken(e.to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(storage_error(e)),
        }
    }

    fn save(&self, settings: &Settings) -> Result<(), StorageError> {
        replace(&self.0, &serde_json::to_vec_pretty(settings).map_err(|e| StorageError::Broken(e.to_string()))?)
    }
}
