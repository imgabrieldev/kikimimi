//! Everybody who was in a call, and when each of them spoke: what the player and the one video show of whoever has no
//! camera in sight, and whom they mark.

use serde::Serialize;

use super::feed::FeedEvent;
use super::recording::Recording;
use super::transcript::Transcript;
use super::video::Stretch;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Face {
    /// As it stands on their tile and in the transcript. The user's is their own name.
    pub name: String,
    pub is_user: bool,
    /// When they were there, in the recording's time, in order and apart from each other.
    pub here: Vec<Stretch>,
    /// When they spoke, the same way.
    pub speaks: Vec<Stretch>,
    /// The file of their picture in the recording's folder. `None` for their initials.
    pub picture: Option<String>,
}

/// In the order in which they came.
pub fn faces(_recording: &Recording, _events: &[FeedEvent], _transcript: &Transcript, _own_name: &str) -> Vec<Face> {
    Vec::new()
}
