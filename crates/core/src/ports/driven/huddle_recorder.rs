use serde::Serialize;

use super::StorageError;
use crate::domain::huddle::{Huddle, HuddleKey};
use crate::domain::outbox::Trouble;

/// What the user still has to do for every huddle to be recorded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Readiness {
    /// The program that does it was opened on this computer.
    pub there: bool,
    /// It is open now. While it is closed no huddle is recorded.
    pub open: bool,
    /// It records every huddle without being asked.
    pub records: bool,
    /// It ends the recording by itself when the huddle ends.
    pub ends: bool,
    /// Huddles that it gave up in the middle, or wrote down in a way that is not known here.
    pub stuck: usize,
    /// Those that it gave up so long ago that they come in as they are. It has them after that too.
    #[serde(skip)]
    pub left: Vec<HuddleKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundError {
    Failed(Trouble),
    /// The caller stopped it.
    Stopped,
}

impl From<StorageError> for SoundError {
    fn from(error: StorageError) -> Self {
        Self::Failed(error.into())
    }
}

/// Whoever records Slack's huddles. Slack runs them in an app of its own, where this one hears nothing, so it is another
/// program. What it keeps is its own: nothing here changes it.
pub trait HuddleRecorder: Send + Sync {
    fn readiness(&self) -> Readiness;
    /// The huddles that are over and written down to the end, the oldest first.
    fn finished(&self) -> Result<Vec<HuddleKey>, StorageError>;
    fn read(&self, key: &HuddleKey) -> Result<Huddle, StorageError>;
    /// The sound of a huddle as an mp4 like the ones of a call: everybody else on the left, the user on the right. It is
    /// asked again and again whether to `go_on`.
    fn sound(&self, key: &HuddleKey, go_on: &dyn Fn() -> bool) -> Result<Vec<u8>, SoundError>;
}
