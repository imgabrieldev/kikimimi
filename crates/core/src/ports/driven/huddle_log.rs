use std::collections::BTreeSet;

use super::StorageError;
use crate::domain::huddle::HuddleKey;

/// Which huddles were brought in. One that the user deletes here is still where it was recorded, and must not come back.
pub trait HuddleLog: Send + Sync {
    /// Nothing when none ever was.
    fn load(&self) -> Result<BTreeSet<HuddleKey>, StorageError>;
    fn save(&self, brought: &BTreeSet<HuddleKey>) -> Result<(), StorageError>;
}
