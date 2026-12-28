use super::StorageError;
use crate::domain::outbox::Outbox;

/// ⚠️ It holds the keys of the channels: nobody else on the computer may read what an implementation keeps.
pub trait OutboxStore: Send + Sync {
    /// What was saved, or an empty one.
    fn load(&self) -> Result<Outbox, StorageError>;
    fn save(&self, outbox: &Outbox) -> Result<(), StorageError>;
}
