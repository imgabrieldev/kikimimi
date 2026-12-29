//! A recording: one folder, named once and never renamed.

use serde::{Deserialize, Serialize};

use super::civil::utc;
use super::feed::TrackMedia;
use super::huddle::Side;
use super::meeting::{MeetingCode, UNNAMED_HUDDLE};
use super::portrait::Portrait;
use super::speaker::is_self_label;
use super::video::{Size, Stretch};
use super::{EpochMs, OffsetMs};

/// When a picture changes hands, the page can read the next one's name over it for a moment.
const SETTLED_MS: OffsetMs = 5_000;
/// The page names a tile a little after it changed hands.
const NAMED_LATE_MS: OffsetMs = 500;
/// The first name of a camera comes later than that: the file begins with its first picture, and the page looks once a
/// second.
const FIRST_NAMED_LATE_MS: OffsetMs = 1_500;
/// What a side of a huddle is kept as while it comes: samples of 16 bits in one channel, and nothing around them.
const SAMPLES: &str = "audio/pcm;rate=";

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
    /// One side of a huddle, which comes in so many samples a second.
    pub fn of_side(side: Side, name: String, rate: u32, offset: OffsetMs) -> Self {
        let media = match side {
            Side::Others => TrackMedia::OthersSound,
            Side::User => TrackMedia::OwnSound,
        };
        Self { name, media, mime: format!("{SAMPLES}{rate}"), offset, width: 0, height: 0, bytes: 0, end: offset }
    }

    /// A film of the huddle's window.
    pub fn of_window(name: String, size: Size, offset: OffsetMs) -> Self {
        let (width, height) = (size.width, size.height);
        Self { name, media: TrackMedia::Window, mime: "video/mp4".into(), offset, width, height, bytes: 0, end: offset }
    }

    /// Whose side it is, when it has only one.
    pub fn side(&self) -> Option<Side> {
        match self.media {
            TrackMedia::OthersSound => Some(Side::Others),
            TrackMedia::OwnSound => Some(Side::User),
            TrackMedia::Sound | TrackMedia::Camera | TrackMedia::OwnCamera | TrackMedia::Window => None,
        }
    }

    /// How many samples a second it has, when it has nothing but samples.
    pub fn rate(&self) -> Option<u32> {
        self.mime.strip_prefix(SAMPLES)?.parse().ok().filter(|rate| *rate > 0)
    }

    pub fn extension(&self) -> &'static str {
        match &self.mime {
            mime if mime.contains("webm") => "webm",
            mime if mime.starts_with(SAMPLES) => "pcm",
            _ => "mp4",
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

/// A stretch in which the file of a camera goes on without pictures, because the camera was turned off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraOff {
    /// The name of its track.
    pub track: String,
    pub from: OffsetMs,
    pub to: OffsetMs,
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
    /// The pictures of who had one in Meet and no camera on.
    #[serde(default)]
    pub portraits: Vec<Portrait>,
    /// Known once the one video was made, since that reads every picture.
    #[serde(default)]
    pub cameras_off: Vec<CameraOff>,
    /// The name of the account that the call was taken with. Meet shows it to the others, and it can be another one
    /// than the user goes by in the app.
    #[serde(default)]
    pub account_name: String,
    /// When the window of a huddle was out of sight. Its film can go on meanwhile, with nothing new in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub window_gone: Vec<Stretch>,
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
    /// Something is still to listen to it and write down what was said. A call has what Meet wrote until then, and a huddle
    /// has nothing.
    #[serde(default)]
    pub words_due: bool,
    /// Its copy is still to be made, or lacks something.
    #[serde(default)]
    pub copy_due: bool,
    /// What went wrong while it was recorded, in the order it did.
    #[serde(default)]
    pub problems: Vec<String>,
}

impl Recording {
    pub fn begin(code: MeetingCode, title: String, started_at: EpochMs) -> Self {
        Self {
            id: RecordingId::derive(&code, started_at),
            words_due: code.is_huddle(),
            code,
            title,
            started_at,
            duration: 0,
            state: RecordingState::Open,
            tracks: Vec::new(),
            tiles: Vec::new(),
            portraits: Vec::new(),
            cameras_off: Vec::new(),
            account_name: String::new(),
            window_gone: Vec::new(),
            seekable: false,
            video_due: true,
            copy_due: true,
            tells_unseen: true,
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

    /// From when on the picture of a tile was that of the person with this name. The page reads it later.
    pub fn named_from(&self, name: &TileName) -> OffsetMs {
        let began = self.tracks.iter().filter(|track| track.tile() == name.tile).map(|track| track.offset).min();
        let before = self.tiles.iter().take_while(|one| *one != name).any(|one| one.tile == name.tile);
        let first = began.filter(|began| !before && name.at <= began + FIRST_NAMED_LATE_MS);
        first.unwrap_or(OffsetMs::MAX).min(name.at - NAMED_LATE_MS)
    }

    /// What the user is called on a tile of theirs, as far as it is known. Meet's own word for them is not among these:
    /// a guest can go by that.
    pub fn own_names<'a>(&'a self, own_name: &'a str) -> Vec<&'a str> {
        let known = [own_name, &self.account_name].into_iter();
        known.filter(|name| !name.is_empty() && !is_self_label(name)).collect()
    }

    /// The window of a huddle went out of sight, or is back.
    pub fn sees_window(&mut self, at: OffsetMs, is_there: bool) {
        match self.window_gone.last_mut().filter(|gone| gone.to == OffsetMs::MAX) {
            Some(gone) if is_there => gone.to = at.max(gone.from),
            None if !is_there => self.window_gone.push(Stretch { from: at, to: OffsetMs::MAX }),
            _ => {}
        }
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

    /// For one that is over, whatever was said of it after the first words.
    pub fn drop_problem(&mut self, first_words: &str) {
        self.problems.retain(|what| !what.starts_with(first_words));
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
        assert!(!short.words_due);
        let new = Recording::begin(code(), String::new(), 0);
        assert!(new.video_due && new.tells_unseen && !new.words_due, "Meet writes down what is said");
        assert!(Recording::begin(MeetingCode::huddle(), String::new(), 0).words_due);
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
    fn a_picture_is_of_whoever_is_named_soon_after_it_came() {
        let mut call = Recording::begin(code(), String::new(), 0);
        let track = |name: &str, offset| Track { offset, ..Track::of_side(Side::User, name.into(), 1, offset) };
        call.tracks = vec![track("camera-01.2", 40_000), track("camera-01", 10_000), track("camera-02", 10_000)];
        for (at, tile, name) in [
            (11_200, "camera-01", "Ana"),
            (11_500, "camera-01", "Bia"),
            (11_501, "camera-02", "Caio"),
            (90, "x", "Duda"),
        ] {
            call.name_tile(at, tile, name);
        }
        let from: Vec<_> = call.tiles.iter().map(|name| call.named_from(name)).collect();
        assert_eq!(from, [10_000, 11_000, 11_001, -410], "the first name of a camera is there with it");
        call.tiles[0].at = 9_000;
        assert_eq!(call.named_from(&call.tiles[0]), 8_500);
    }

    #[test]
    fn the_user_goes_by_two_names_and_never_by_meets_word_for_them() {
        let mut call = Recording::begin(code(), String::new(), 0);
        assert_eq!(call.own_names("Davi"), ["Davi"]);
        call.account_name = "Davi Melo".into();
        assert_eq!(call.own_names("Davi"), ["Davi", "Davi Melo"]);
        assert_eq!((call.own_names(""), call.own_names("Você")), (vec!["Davi Melo"], vec!["Davi Melo"]));
    }

    #[test]
    fn a_window_is_out_of_sight_until_it_is_back() {
        let mut huddle = Recording::begin(MeetingCode::huddle(), String::new(), 0);
        for (at, is_there) in [(500, true), (1000, false), (2000, false), (4000, true), (5000, true), (6000, false)] {
            huddle.sees_window(at, is_there);
        }
        let gone: Vec<_> = huddle.window_gone.iter().map(|gone| (gone.from, gone.to)).collect();
        assert_eq!(gone, [(1000, 4000), (6000, OffsetMs::MAX)], "nobody knows yet for how long");
        let kept = serde_json::to_string(&huddle).unwrap();
        assert_eq!(serde_json::from_str::<Recording>(&kept).unwrap(), huddle);
        huddle.sees_window(5500, true);
        assert_eq!(huddle.window_gone[1].length(), 0);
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

    #[test]
    fn a_side_of_a_huddle_is_kept_as_it_comes() {
        let own = Track::of_side(Side::User, "own".into(), 44_100, 1200);
        assert_eq!((own.side(), own.rate(), own.file_name().as_str()), (Some(Side::User), Some(44_100), "own.pcm"));
        assert_eq!((own.offset, own.end, own.bytes), (1200, 1200, 0));
        assert_eq!(Track::of_side(Side::Others, "others".into(), 48_000, 0).side(), Some(Side::Others));
        let both = Track { media: TrackMedia::Sound, mime: "audio/mp4".into(), ..own.clone() };
        assert_eq!((both.side(), both.rate(), both.extension()), (None, None, "mp4"));
        assert_eq!(Track { mime: "audio/pcm;rate=0".into(), ..own }.rate(), None);
    }
}
