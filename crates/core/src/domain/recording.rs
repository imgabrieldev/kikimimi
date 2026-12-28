//! A recording: one folder, named once and never renamed.

use serde::{Deserialize, Serialize};

use super::civil::utc;
use super::feed::TrackMedia;
use super::meeting::{MeetingCode, UNNAMED_HUDDLE};
use super::video::Stretch;
use super::{EpochMs, OffsetMs};

/// When a picture changes hands, the page can read the next one's name over it for a moment.
const SETTLED_MS: OffsetMs = 5_000;

/// `20261223T143000Z-abc-defg-hij`: when it started, in UTC, and the call. Derived, so the same call
/// recorded at the same second is the same recording. ⚠️ Folders and Drive copies carry it: changing how
/// it is derived renames all of them.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RecordingId(String);

impl RecordingId {
    pub fn derive(code: &MeetingCode, started_at: EpochMs) -> Self {
        let t = utc(started_at);
        Self(format!(
            "{:04}{:02}{:02}T{:02}{:02}{:02}Z-{}",
            t.year,
            t.month,
            t.day,
            t.hour,
            t.minute,
            t.second,
            code.as_str()
        ))
    }

    /// Reads an id that came from outside, a folder's name or a page's request.
    pub fn parse(text: &str) -> Option<Self> {
        let (stamp, code) = text.split_once('-')?;
        let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        let stamp_ok = stamp.len() == 16
            && stamp.is_ascii()
            && digits(&stamp[..8])
            && &stamp[8..9] == "T"
            && digits(&stamp[9..15])
            && stamp.ends_with('Z');
        (stamp_ok && MeetingCode::kept(code).is_some_and(|c| c.as_str() == code)).then(|| Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether it is a recording of this meeting.
    pub fn is_of(&self, code: &MeetingCode) -> bool {
        self.0.split_once('-').is_some_and(|(_, own)| own == code.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingState {
    /// Being written, or left behind by a crash.
    Open,
    Finished,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub name: String,
    pub media: TrackMedia,
    pub mime: String,
    /// When its recorder started. Files of one call are put in step by this alone.
    pub offset: OffsetMs,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub bytes: u64,
    /// When its last piece arrived.
    #[serde(default)]
    pub end: OffsetMs,
}

impl Track {
    pub fn extension(&self) -> &'static str {
        if self.mime.contains("webm") {
            "webm"
        } else {
            "mp4"
        }
    }

    pub fn file_name(&self) -> String {
        format!("{}.{}", self.name, self.extension())
    }

    /// `camera-00` for `camera-00.2`: a recorder started again is still the same tile.
    pub fn tile(&self) -> &str {
        self.name.split('.').next().unwrap_or(&self.name)
    }
}

/// Whose picture a track carried, from a moment on. Meet moves people between tracks during a call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileName {
    pub at: OffsetMs,
    pub tile: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recording {
    pub id: RecordingId,
    pub code: MeetingCode,
    pub title: String,
    pub started_at: EpochMs,
    #[serde(default)]
    pub duration: OffsetMs,
    pub state: RecordingState,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub tiles: Vec<TileName>,
    /// The files were rewritten so that a player can jump in them at once.
    #[serde(default)]
    pub seekable: bool,
    /// The one video of the whole call is still to be made. Where this is not said, it waits for the user to ask for it.
    #[serde(default)]
    pub video_due: bool,
    /// Its log says when Meet's microphone button was out of sight. In one that does not, the last thing the button said
    /// stands there until somebody saw it again.
    #[serde(default)]
    pub tells_unseen: bool,
    /// When the others could hear the user, for a recording that came with it. Nothing for a call that was recorded here:
    /// its log tells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_voice: Option<Vec<Stretch>>,
    /// What went wrong while it was recorded, in the order it did.
    #[serde(default)]
    pub problems: Vec<String>,
}

impl Recording {
    pub fn begin(code: MeetingCode, title: String, started_at: EpochMs) -> Self {
        Self {
            id: RecordingId::derive(&code, started_at),
            code,
            title,
            started_at,
            duration: 0,
            state: RecordingState::Open,
            tracks: Vec::new(),
            tiles: Vec::new(),
            seekable: false,
            video_due: true,
            tells_unseen: true,
            own_voice: None,
            problems: Vec::new(),
        }
    }

    /// What it is called where it has to be called something.
    pub fn name(&self) -> &str {
        match self.title.trim() {
            "" if self.code.is_huddle() => UNNAMED_HUDDLE,
            "" => self.code.as_str(),
            title => title,
        }
    }

    pub fn track_mut(&mut self, name: &str) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.name == name)
    }

    pub fn bytes(&self) -> u64 {
        self.tracks.iter().map(|t| t.bytes).sum()
    }

    /// Notes whose picture a tile shows. Repeats are dropped: the page tells a tile again when anything about it
    /// changes, its file for one.
    pub fn name_tile(&mut self, at: OffsetMs, tile: &str, name: &str) -> bool {
        let known = self.tiles.iter().rev().find(|t| t.tile == tile);
        if name.is_empty() || known.is_some_and(|t| t.name == name) {
            return false;
        }
        self.tiles.push(TileName { at, tile: tile.to_string(), name: name.to_string() });
        true
    }

    /// Whether this name stood under somebody else's picture. A guest can type any, and that of Meet's for the user too.
    pub fn is_of_another(&self, name: &str) -> bool {
        self.tiles.iter().enumerate().any(|(i, tile)| {
            let is_theirs = |track: &Track| track.tile() == tile.tile && track.media == TrackMedia::Camera;
            let next = self.tiles[i + 1..].iter().find(|next| next.tile == tile.tile);
            tile.name == name
                && next.is_none_or(|next| next.at - tile.at >= SETTLED_MS)
                && self.tracks.iter().any(is_theirs)
        })
    }

    pub fn note_problem(&mut self, what: &str) {
        if self.problems.last().map(String::as_str) != Some(what) {
            self.problems.push(what.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code() -> MeetingCode {
        MeetingCode::parse("abc-defg-hij").unwrap()
    }

    #[test]
    fn the_name_comes_from_the_call_and_the_second_it_started() {
        let id = RecordingId::derive(&code(), 1_798_036_200_999);
        assert_eq!(id.as_str(), "20261223T143000Z-abc-defg-hij");
        assert!(id.is_of(&code()) && !id.is_of(&MeetingCode::parse("bbb-defg-hij").unwrap()));
        assert_eq!(RecordingId::parse(id.as_str()), Some(id));
    }

    #[test]
    fn a_name_that_would_leave_the_folder_is_not_a_recording() {
        for bad in [
            "",
            "..",
            "../20261223T143000Z-abc-defg-hij",
            "20261223T143000Z-abc-defg-hij/..",
            "20261223T143000Z",
            "2026122éT14300Z-abc-defg-hij",
            "20261223T143000Z-slack-huddle-2",
        ] {
            assert_eq!(RecordingId::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_huddle_is_a_recording_that_can_be_found_again() {
        let mut huddle = Recording::begin(MeetingCode::huddle(), String::new(), 1_798_036_200_000);
        assert_eq!(huddle.id.as_str(), "20261223T143000Z-slack-huddle");
        assert_eq!(RecordingId::parse(huddle.id.as_str()), Some(huddle.id.clone()));
        assert_eq!(huddle.name(), "Slack huddle");
        huddle.title = " Deploy ".into();
        assert_eq!(huddle.name(), "Deploy");
        assert_eq!(Recording::begin(code(), String::new(), 0).name(), "abc-defg-hij");
    }

    #[test]
    fn a_recording_that_says_nothing_of_a_video_is_read() {
        let kept = r#"{ "id": "20261223T143000Z-abc-defg-hij", "code": "abc-defg-hij", "title": "Daily",
            "started_at": 1798036200000, "duration": 900000, "state": "finished", "tracks": [], "tiles": [],
            "seekable": true, "problems": [] }"#;
        let short: Recording = serde_json::from_str(kept).unwrap();
        assert!(!short.video_due, "it waits until somebody asks");
        assert!(!short.tells_unseen, "and what its log says of the microphone may be long over");
        assert_eq!(short.own_voice, None);
        let new = Recording::begin(code(), String::new(), 0);
        assert!(new.video_due && new.tells_unseen);
    }

    #[test]
    fn a_tile_is_renamed_only_when_somebody_else_takes_it() {
        let mut recording = Recording::begin(code(), String::new(), 0);
        assert!(recording.name_tile(0, "camera-00", "Ana"));
        assert!(!recording.name_tile(2000, "camera-00", "Ana"));
        assert!(!recording.name_tile(3000, "camera-00", ""));
        assert!(recording.name_tile(4000, "camera-00", "Bia"));
        assert!(recording.name_tile(6000, "camera-00", "Ana"));
        assert_eq!(recording.tiles.iter().map(|t| t.at).collect::<Vec<_>>(), [0, 4000, 6000]);
    }

    #[test]
    fn a_name_is_of_another_when_it_stood_under_their_camera() {
        let track = |name: &str, media| Track {
            name: name.into(),
            media,
            mime: "video/mp4".into(),
            offset: 0,
            width: 0,
            height: 0,
            bytes: 1,
            end: 0,
        };
        let mut call = Recording::begin(code(), String::new(), 0);
        call.tracks = vec![track("camera-00", TrackMedia::OwnCamera), track("camera-01.2", TrackMedia::Camera)];
        call.name_tile(0, "camera-00", "You");
        call.name_tile(0, "camera-01", "Ana");
        assert!(call.is_of_another("Ana") && !call.is_of_another("You"));
        // Ana leaves, and for one look the user's name is over what was hers.
        call.name_tile(60_000, "camera-01", "You");
        call.name_tile(62_000, "camera-01", "Bia");
        assert!(!call.is_of_another("You"));
        call.name_tile(90_000, "camera-01", "You");
        assert!(call.is_of_another("You"), "somebody typed it");
    }

    #[test]
    fn a_recorder_started_again_is_the_same_tile_in_another_file() {
        let track = Track {
            name: "camera-01.2".into(),
            media: TrackMedia::Camera,
            mime: "video/mp4;codecs=avc1".into(),
            offset: 0,
            width: 0,
            height: 0,
            bytes: 0,
            end: 0,
        };
        assert_eq!((track.tile(), track.file_name().as_str()), ("camera-01", "camera-01.2.mp4"));
    }
}
