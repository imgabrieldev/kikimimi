use serde::{Deserialize, Serialize};

use crate::domain::huddle::{Heard, Sighting};

/// What the user has to allow before all of a huddle can be recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    /// To hear what Slack plays, which is the others.
    Sound,
    /// To hear the user.
    Microphone,
    /// To read in Slack's window who is there and who speaks.
    Names,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Leave {
    Given,
    Refused,
    /// Nobody asked the user yet, or the system does not say what they answered.
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    /// Slack's own app is on this computer. A huddle in a browser is not seen.
    pub slack: bool,
    pub sound: Leave,
    pub microphone: Leave,
    pub names: Leave,
}

/// Slack's app, from the outside. Nothing is asked of Slack, and nothing in it is changed.
pub trait HuddleFeed: Send + Sync {
    /// `None` on a computer where no huddle can be heard, whatever the user allows.
    fn access(&self) -> Option<Access>;
    /// Has the system ask the user, or shows them where to allow what they refused before. The answer is in
    /// [`access`](Self::access) some time later.
    fn ask_for(&self, need: Need);
    /// Slack as it is now.
    fn look(&self) -> Sighting;
    /// Begins to listen to both sides. A side that cannot be heard now is tried again until [`stop`](Self::stop).
    fn listen(&self);
    /// What was heard since the last time, each side in its order. For somebody who asks about once a second.
    fn heard(&self) -> Vec<Heard>;
    /// Ends it, and gives what is left.
    fn stop(&self) -> Vec<Heard>;
}
