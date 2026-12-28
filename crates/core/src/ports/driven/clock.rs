use crate::domain::EpochMs;

pub trait Clock: Send + Sync {
    fn now(&self) -> EpochMs;
    /// What to add to a moment to read what the user's own clock showed then, in milliseconds.
    fn local_offset(&self, at: EpochMs) -> i64;
}
