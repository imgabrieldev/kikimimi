//! What is told of a call while it goes on: by the script on Meet's page, and by whoever watches Slack for its huddles.
//! What a recording is told is its log, and its transcript is made from that alone.

use serde::{Deserialize, Serialize};

use super::caption::CaptionChange;
use super::huddle::Sighting;
use super::schedule::ScheduledMeeting;
use super::speech::{Engine, Speech};
use super::EpochMs;

/// One thing that was told. `t` is the clock of the machine, which a page has too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FeedEvent {
    /// Whether the page is in a call right now, as far as the page alone can tell.
    Presence {
        t: EpochMs,
        code: Option<String>,
        #[serde(default)]
        title: String,
        in_call: bool,
    },
    Captions(CaptionChange),
    /// Captions were turned on, or could not be.
    CaptionsState {
        t: EpochMs,
        on: bool,
    },
    /// The captions listen for the language that was asked, or could not be made to.
    CaptionLanguage {
        t: EpochMs,
        language: String,
        set: bool,
    },
    /// A participant's tile, and the recorded track its picture plays, when they could be joined.
    Tile {
        t: EpochMs,
        participant: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track: Option<String>,
    },
    /// A participant's tile left the page and did not come back. `t` is when it was last seen there.
    TileGone {
        t: EpochMs,
        participant: String,
    },
    /// Meet's microphone button. `None` when it is not in sight: the toolbar leaves the page while the mouse rests, and
    /// the user can still mute with the keyboard.
    Microphone {
        t: EpochMs,
        muted: Option<bool>,
    },
    TrackStarted {
        t: EpochMs,
        track: String,
        media: TrackMedia,
        mime: String,
        #[serde(default)]
        width: u32,
        #[serde(default)]
        height: u32,
    },
    TrackEnded {
        t: EpochMs,
        track: String,
    },
    /// The day's meetings, as Meet's first page shows them. Of the app, and not of a recording.
    Agenda {
        t: EpochMs,
        meetings: Vec<ScheduledMeeting>,
    },
    /// The name and the address of the account the page is of, when it shows them.
    Account {
        t: EpochMs,
        name: String,
        #[serde(default)]
        address: String,
    },
    /// Something the page could not do. Written down in the recording, and shown with it.
    Problem {
        t: EpochMs,
        what: String,
    },
    /// Slack, whenever it is not as it was told before.
    Huddle {
        t: EpochMs,
        seen: Sighting,
    },
    /// Every word of a recording, after it was listened to. The last one in its log counts.
    Speech {
        t: EpochMs,
        speech: Speech,
        #[serde(default)]
        by: Engine,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackMedia {
    /// Left: everybody else. Right: the local microphone.
    Sound,
    /// One side of a huddle, as it comes. The two become one sound when it is over.
    OthersSound,
    OwnSound,
    Camera,
    OwnCamera,
    /// The window of a huddle, with every camera and every shared screen that Slack shows in it.
    Window,
}

impl FeedEvent {
    pub fn t(&self) -> EpochMs {
        match self {
            Self::Captions(change) => change.t,
            Self::Presence { t, .. }
            | Self::CaptionsState { t, .. }
            | Self::CaptionLanguage { t, .. }
            | Self::Tile { t, .. }
            | Self::TileGone { t, .. }
            | Self::Microphone { t, .. }
            | Self::TrackStarted { t, .. }
            | Self::TrackEnded { t, .. }
            | Self::Agenda { t, .. }
            | Self::Account { t, .. }
            | Self::Problem { t, .. }
            | Self::Huddle { t, .. }
            | Self::Speech { t, .. } => *t,
        }
    }
}

/// A track's name becomes a file name, so it is only ever `sound`, `camera-00` or, after its recorder
/// was started again, `camera-00.2`.
pub fn is_track_name(name: &str) -> bool {
    let (base, again) = name.split_once('.').map_or((name, None), |(b, a)| (b, Some(a)));
    let digits = |s: &str| !s.is_empty() && s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit());
    let known = base == "sound" || base.strip_prefix("camera-").is_some_and(digits);
    known && again.is_none_or(digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_recorders_own_names_become_files() {
        for good in ["sound", "sound.2", "camera-00", "camera-12.3"] {
            assert!(is_track_name(good), "{good}");
        }
        for bad in ["", "..", "sound/x", "camera-", "camera-0a", "camera-00.", "../sound", "sound.2.3", "transcript"] {
            assert!(!is_track_name(bad), "{bad}");
        }
    }
}
