use super::StorageError;
use crate::domain::account::Accounts;

/// Who the accounts are. Their sessions are where their pages keep them.
pub trait AccountStore: Send + Sync {
    /// `None` when nothing was ever saved.
    fn load(&self) -> Result<Option<Accounts>, StorageError>;
    fn save(&self, accounts: &Accounts) -> Result<(), StorageError>;
}
