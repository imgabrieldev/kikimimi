use super::Content;
use crate::domain::language::Language;
use crate::domain::outbox::{Channel, Trouble};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub kind: &'static str,
    pub content: Content,
}

/// One message. The words are plain: the service's own marks are the adapter's business.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Post {
    pub headline: String,
    pub details: String,
    pub files: Vec<Attachment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessengerError {
    /// `after` is how long the service asked to wait, in milliseconds, when it said.
    Failed { why: Trouble, after: Option<i64> },
    /// The caller stopped it. Nothing was posted.
    Stopped,
}

impl From<Trouble> for MessengerError {
    fn from(why: Trouble) -> Self {
        Self::Failed { why, after: None }
    }
}

/// Asked while a file goes up, with the bytes that went. `false` stops it.
pub type GoOn<'a> = &'a (dyn Fn(u64) -> bool + Sync);

/// A service with channels, where a message can carry files.
pub trait Messenger: Send + Sync {
    /// The page where the user gets what they have to paste. What it fills in for them is in their language.
    fn page_for_key(&self, language: Language) -> String;
    /// The channels that open with what the user pasted, by name.
    fn open(&self, pasted: &str) -> Result<Vec<Channel>, MessengerError>;
    /// Posts one message, whole or not at all. No name or word in it calls anybody.
    fn post(&self, channel: &Channel, post: &Post, go_on: GoOn) -> Result<(), MessengerError>;
}
