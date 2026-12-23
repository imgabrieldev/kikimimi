use super::StorageError;
use crate::domain::settings::Settings;

pub trait SettingsStore: Send + Sync {
    /// The saved settings, or the defaults when none were saved.
    fn load(&self) -> Result<Settings, StorageError>;
    fn save(&self, settings: &Settings) -> Result<(), StorageError>;
}
