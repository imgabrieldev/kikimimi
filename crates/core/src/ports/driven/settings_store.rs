use super::StorageError;
use crate::domain::settings::Settings;

pub trait SettingsStore: Send + Sync {
    /// `None` when nothing was ever saved.
    fn load(&self) -> Result<Option<Settings>, StorageError>;
    fn save(&self, settings: &Settings) -> Result<(), StorageError>;
}
