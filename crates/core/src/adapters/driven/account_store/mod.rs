use std::path::PathBuf;
use std::sync::Mutex;

use crate::adapters::driven::recording_store::folder::replace_private;
use crate::adapters::driven::storage_error;
use crate::domain::account::Accounts;
use crate::ports::driven::account_store::AccountStore;
use crate::ports::driven::StorageError;

#[derive(Default)]
pub struct MemoryAccounts(Mutex<Option<Accounts>>);

impl AccountStore for MemoryAccounts {
    fn load(&self) -> Result<Option<Accounts>, StorageError> {
        Ok(self.0.lock().expect("the accounts' lock").clone())
    }

    fn save(&self, accounts: &Accounts) -> Result<(), StorageError> {
        *self.0.lock().expect("the accounts' lock") = Some(accounts.clone());
        Ok(())
    }
}

/// A file that only its owner reads.
pub struct FileAccounts(pub PathBuf);

impl AccountStore for FileAccounts {
    fn load(&self) -> Result<Option<Accounts>, StorageError> {
        match std::fs::read(&self.0) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|e| StorageError::Broken(e.to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(storage_error(e)),
        }
    }

    fn save(&self, accounts: &Accounts) -> Result<(), StorageError> {
        let bytes = serde_json::to_vec_pretty(accounts).map_err(|e| StorageError::Broken(e.to_string()))?;
        replace_private(&self.0, &bytes)
    }
}
