use std::path::PathBuf;

use super::{Content, StorageError};

/// The folder where people look for what they took out of a program.
pub trait Downloads: Send + Sync {
    /// Puts a copy there, whole or not at all, and says where. What is there already stays: the copy gets a number then.
    fn put(&self, name: &str, file: &Content) -> Result<PathBuf, StorageError>;
}
