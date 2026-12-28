//! hex (<https://github.com/anomalyco/hex>), which records the calls of other programs. Its folder, as version 3.9.1
//! writes it:
//!
//! ```text
//! settings.json
//! meetings/1798036200000-431/
//!   manifest.json        whose call it was, and how far its recording is
//!   transcript.ndjson    a line for each thing that was said
//!   speakers.ndjson      what Slack's window showed, twice a second. Only when hex may look at it
//!   system.wav           what the computer played
//!   microphone.wav
//!   final.pending        while the last transcript is still to be made
//! ```
//!
//! None of it is a promise to other programs, so what is not understood is left alone. Nothing in there is ever written.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::Value;

use crate::adapters::driven::recording_store::folder::only_for_the_owner;
use crate::adapters::driven::storage_error;
use crate::adapters::driven::video_maker::ffmpeg::{last_words, seconds, Running, Tools};
use crate::domain::huddle::{Huddle, HuddleKey, Said, Voice};
use crate::domain::outbox::Trouble;
use crate::domain::{EpochMs, OffsetMs};
use crate::ports::driven::huddle_recorder::{HuddleRecorder, Readiness, SoundError};
use crate::ports::driven::StorageError;

/// The one way of writing a meeting down that is known here.
const VERSION: u64 = 1;
/// How hex knows Slack's app among the others.
const SLACK: &str = "com.tinyspeck.slackmacgap";
/// The others, and the user.
const SIDES: [&str; 2] = ["system.wav", "microphone.wav"];
/// What hex calls somebody when it does not know who it was.
const NOBODY: &str = "Them";
/// What stands before the sound in a file of it.
const HEAD: usize = 44;
/// hex says that a recording is complete, and still writes a title or notes of its own.
const SETTLED: Duration = Duration::from_secs(60);
/// What it leaves in the middle for this long comes in as it is: after a week hex throws it away.
const LEFT: Duration = Duration::from_secs(24 * 3600);
/// It takes up what it left when it is opened again, which may have been just now, after days. That needs some minutes.
const TAKEN_UP: Duration = Duration::from_secs(30 * 60);
const NOT_KNOWN: &str = "hex wrote its text in a way that is not known here";
/// Two voices that are never mixed, each in half of this.
const BITS: &str = "96000";
const LOOK_AGAIN: Duration = Duration::from_millis(50);

pub struct Hex {
    home: PathBuf,
    /// Has the sound that is being made, and nothing after that.
    work: PathBuf,
    /// What it runs as.
    process: String,
    /// How long it is given to take up what it left.
    patience: Duration,
    /// Since when it could take up each of those and does not. A clock that stands still while the computer sleeps.
    left: Mutex<BTreeMap<HuddleKey, Instant>>,
}

/// Of `manifest.json`, what matters here.
#[derive(Deserialize)]
struct Manifest {
    created_at_ms: EpochMs,
    status: Status,
    #[serde(default)]
    duration_ms: Option<OffsetMs>,
    #[serde(default)]
    title: String,
    /// Who gave it its title. hex makes one up when nobody did.
    #[serde(default)]
    title_source: Option<String>,
    #[serde(default)]
    speakers: Vec<Value>,
    #[serde(default)]
    system: Track,
    #[serde(default)]
    microphone: Track,
    /// The sound is thrown away before the text when the user chose so.
    #[serde(default)]
    audio_removed_at_ms: Option<EpochMs>,
    /// What went wrong while the sound was turned into text.
    #[serde(default)]
    warnings: Vec<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Starting,
    Recording,
    Transcribing,
    Complete,
    Interrupted,
    Failed,
}

#[derive(Default, Deserialize)]
struct Track {
    #[serde(default)]
    warning: Option<String>,
    /// When its first sound came, on a clock that both sides share. Its file begins there.
    #[serde(default)]
    first_arrival_us: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    System,
    Microphone,
}

#[derive(Deserialize)]
struct Entry {
    source: Source,
    start_ms: OffsetMs,
    end_ms: OffsetMs,
    text: String,
    #[serde(default)]
    speaker: Option<String>,
}

impl Manifest {
    fn is_complete(&self, folder: &Path) -> bool {
        self.status == Status::Complete && !folder.join("final.pending").exists()
    }

    /// How long after the other each side begins. The first one is where hex counts from. It writes that down here only
    /// at the end, and beside the sound at once.
    fn begins(&self, folder: &Path) -> [OffsetMs; 2] {
        let beside = |side| fs::read_to_string(folder.join(side).with_extension("origin")).ok()?.trim().parse().ok();
        let [others, user] = SIDES;
        let first = [
            self.system.first_arrival_us.or_else(|| beside(others)),
            self.microphone.first_arrival_us.or_else(|| beside(user)),
        ];
        let zero: u64 = first.iter().flatten().min().copied().unwrap_or(0);
        first.map(|at| at.map_or(0, |at| ((at - zero) / 1000) as OffsetMs))
    }

    /// What went wrong, for the recording's own notes.
    fn problems(&self, folder: &Path) -> Vec<String> {
        let unheard = |track: &Track, whom: &str| {
            let deaf = track.warning.as_deref() == Some("digital_silence");
            deaf.then(|| format!("hex heard nothing of the {whom} for a while."))
        };
        let told = |is: bool, what: &str| is.then(|| what.to_string());
        let problems = [
            told(!self.is_complete(folder), "hex did not finish this huddle."),
            told(!self.warnings.is_empty(), "hex could not turn all of the sound into text."),
            unheard(&self.system, "others"),
            unheard(&self.microphone, "microphone"),
        ];
        problems.into_iter().flatten().collect()
    }
}

/// How far a huddle of Slack's is.
enum Found {
    Finished(EpochMs),
    /// hex stopped in the middle, a day ago or more.
    Left(EpochMs),
    /// hex is at it, or has thrown its sound away.
    NotNow,
    Stuck,
}

impl Hex {
    /// Erases what an app that was closed in the middle left in its work folder.
    pub fn open(home: impl Into<PathBuf>, work: impl Into<PathBuf>) -> Self {
        let work = work.into();
        let _ = fs::remove_dir_all(&work);
        Self { home: home.into(), work, process: "hex".into(), patience: TAKEN_UP, left: Mutex::default() }
    }

    pub fn running_as(self, process: &str) -> Self {
        Self { process: process.into(), ..self }
    }

    pub fn with_patience(self, patience: Duration) -> Self {
        Self { patience, ..self }
    }

    /// The folder of a huddle. A key was a folder's name, and is read back from a file: it cannot lead out of here.
    fn folder(&self, key: &HuddleKey) -> Result<PathBuf, StorageError> {
        let plain = !key.0.is_empty() && key.0.bytes().all(|b| b.is_ascii_digit() || b == b'-');
        plain.then(|| self.home.join("meetings").join(&key.0)).ok_or(StorageError::Missing)
    }

    /// All that hex has recorded.
    fn meetings(&self) -> Result<Vec<HuddleKey>, StorageError> {
        let folders = match fs::read_dir(self.home.join("meetings")) {
            Ok(folders) => folders,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(storage_error(e)),
        };
        Ok(folders.flatten().filter_map(|folder| folder.file_name().into_string().ok()).map(HuddleKey).collect())
    }

    /// The huddles of Slack among it.
    fn huddles(&self) -> Result<Vec<(HuddleKey, Found)>, StorageError> {
        Ok(self.meetings()?.into_iter().filter_map(|key| Some((key.clone(), self.find(&key)?))).collect())
    }

    /// `None` for what is not a huddle of Slack.
    fn find(&self, key: &HuddleKey) -> Option<Found> {
        let folder = self.folder(key).ok()?;
        let manifest: Value = serde_json::from_slice(&fs::read(folder.join("manifest.json")).ok()?).ok()?;
        let is_slack = manifest["app"].as_str().is_some_and(|app| app.to_lowercase().contains("slack"));
        if !is_slack || manifest["imported"] == true {
            return None;
        }
        let known = Manifest::deserialize(&manifest).ok().filter(|_| manifest["schema_version"] == VERSION);
        let Some(known) = known else { return Some(Found::Stuck) };
        let quiet = quiet_for(&folder);
        let is_left = quiet >= LEFT;
        let has_sound = || SIDES.iter().any(|side| length(&folder.join(side)).is_some());
        Some(match known.status {
            _ if known.audio_removed_at_ms.is_some() => Found::NotNow,
            _ if known.is_complete(&folder) && quiet >= SETTLED => Found::Finished(known.created_at_ms),
            _ if is_left && has_sound() => Found::Left(known.created_at_ms),
            Status::Interrupted | Status::Failed if !is_left => Found::Stuck,
            _ => Found::NotNow,
        })
    }

    /// Whether hex is at a recording now, of any program. It takes up nothing that it left before that is over.
    fn is_at_work(&self) -> bool {
        let is_at = |key: &HuddleKey| {
            let folder = self.folder(key)?;
            let status = Self::manifest(&folder)?.status;
            let goes_on = matches!(status, Status::Starting | Status::Recording | Status::Transcribing);
            Ok::<_, StorageError>(goes_on && quiet_for(&folder) < LEFT)
        };
        self.meetings().unwrap_or_default().iter().any(|key| is_at(key).unwrap_or(false))
    }

    /// Of what hex left, the huddles it does not take up again although it could.
    fn given_up(&self, huddles: &[(HuddleKey, Found)]) -> Vec<HuddleKey> {
        let mut left = left_among(huddles);
        if !left.is_empty() && (!is_open(&self.process) || self.is_at_work()) {
            left.clear();
        }
        let mut since = self.left.lock().expect("the lock of what hex left");
        since.retain(|key, _| left.contains(key));
        left.retain(|key| since.entry(key.clone()).or_insert_with(Instant::now).elapsed() >= self.patience);
        left
    }

    fn manifest(folder: &Path) -> Result<Manifest, StorageError> {
        let manifest = fs::read(folder.join("manifest.json")).map_err(storage_error)?;
        serde_json::from_slice(&manifest).map_err(|e| StorageError::Broken(e.to_string()))
    }

    /// All that was said, or nothing at all: a line that is not understood may be anybody's. hex writes it at once, when
    /// it has finished.
    fn transcript(folder: &Path, is_complete: bool) -> Result<Vec<Entry>, StorageError> {
        let not_known = || StorageError::Broken(NOT_KNOWN.into());
        let written = match fs::read(folder.join("transcript.ndjson")) {
            Ok(written) => written,
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(storage_error(e)),
            Err(_) if is_complete => return Err(not_known()),
            Err(_) => return Ok(Vec::new()),
        };
        let lines = written.split(|byte| *byte == b'\n').filter(|line| !line.is_empty());
        lines.map(serde_json::from_slice).collect::<Result<_, _>>().map_err(|_| not_known())
    }

    /// When Slack's window showed the user as speaking, and until when it showed anybody.
    fn shown(folder: &Path) -> Result<(Vec<OffsetMs>, Option<OffsetMs>), StorageError> {
        let seen = looks(&folder.join("speakers.ndjson"))?;
        let of = |kind: &'static str| seen.iter().filter(move |line| line["kind"] == kind);
        let users: BTreeSet<&str> =
            of("participant").filter(|who| who["is_local"] == true).filter_map(|who| who["key"].as_str()).collect();
        // The user holds the floor alone, or speaks while somebody else holds it.
        let speaks = |look: &&Value| {
            look["local_speaking"] == true || look["holder"].as_str().is_some_and(|holder| users.contains(holder))
        };
        let at = |look: &Value| look["at_ms"].as_i64();
        let mut user: Vec<OffsetMs> = of("floor").filter(speaks).filter_map(at).collect();
        user.sort_unstable();
        Ok((user, of("floor").filter_map(at).max()))
    }
}

fn left_among(huddles: &[(HuddleKey, Found)]) -> Vec<HuddleKey> {
    let left = huddles.iter().filter(|(_, found)| matches!(found, Found::Left(_)));
    left.map(|(key, _)| key.clone()).collect()
}

/// `pgrep` is a part of macOS and of most Linux.
fn is_open(process: &str) -> bool {
    Command::new("pgrep").args(["-x", process]).stdout(Stdio::null()).status().is_ok_and(|found| found.success())
}

/// How long ago anything in a folder was changed.
fn quiet_for(folder: &Path) -> Duration {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let changed = files.filter_map(|file| file.metadata().ok()?.modified().ok()).max();
    changed.and_then(|last| last.elapsed().ok()).unwrap_or_default()
}

/// How long one side is. `None` for one without any sound. The size of the file tells it, because its head is wrong when
/// the sound was cut, or goes on for hours.
fn length(side: &Path) -> Option<OffsetMs> {
    let mut head = [0; HEAD];
    let mut file = File::open(side).ok()?;
    file.read_exact(&mut head).ok()?;
    let a_second = u64::from(u32::from_le_bytes([head[28], head[29], head[30], head[31]]));
    let bytes = file.metadata().ok()?.len() - HEAD as u64;
    (bytes * 1000).checked_div(a_second).map(|length| length as OffsetMs).filter(|length| *length > 0)
}

/// What hex saw, line by line, as far as it can be read. A file that is not there has nothing.
fn looks(path: &Path) -> Result<Vec<Value>, StorageError> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(storage_error(e)),
    };
    let lines = BufReader::new(file).split(b'\n').collect::<Result<Vec<_>, _>>().map_err(storage_error)?;
    Ok(lines.iter().filter_map(|line| serde_json::from_slice(line).ok()).collect())
}

/// Two files of one voice, each on a side of its own. One that begins late or ends early is silent for the rest.
fn two_sides(begins: [OffsetMs; 2]) -> String {
    let side = |at| format!("aresample=48000,aformat=channel_layouts=mono,adelay={at},apad");
    let [others, user] = begins.map(side);
    let both = "join=inputs=2:channel_layout=stereo:map=0.0-FL|1.0-FR";
    format!("[0:a]{others}[others];[1:a]{user}[user];[others][user]{both}[both]")
}

impl HuddleRecorder for Hex {
    fn readiness(&self) -> Readiness {
        let settings = fs::read(self.home.join("settings.json")).unwrap_or_default();
        let settings: Value = serde_json::from_slice(&settings).unwrap_or_default();
        let meetings = &settings["meetings"];
        let mut chosen = meetings["providers"].as_array().into_iter().flatten();
        let slack = chosen.find(|provider| provider["key"] == SLACK).map(|slack| &slack["policy"]);
        let huddles = self.huddles().unwrap_or_default();
        let there = self.home.is_dir();
        Readiness {
            there,
            open: there && is_open(&self.process),
            records: meetings["enabled"] == true && *slack.unwrap_or(&meetings["default_policy"]) == "always_record",
            ends: meetings["stop_when_call_ends"] == true,
            stuck: huddles.iter().filter(|(_, found)| matches!(found, Found::Stuck)).count(),
            left: left_among(&huddles),
        }
    }

    fn finished(&self) -> Result<Vec<HuddleKey>, StorageError> {
        let huddles = self.huddles()?;
        let given_up = self.given_up(&huddles);
        let over = |(key, found)| match found {
            Found::Finished(at) => Some((at, key)),
            Found::Left(at) if given_up.contains(&key) => Some((at, key)),
            _ => None,
        };
        let mut finished: Vec<(EpochMs, HuddleKey)> = huddles.into_iter().filter_map(over).collect();
        finished.sort();
        Ok(finished.into_iter().map(|(_, key)| key).collect())
    }

    fn read(&self, key: &HuddleKey) -> Result<Huddle, StorageError> {
        let folder = self.folder(key)?;
        let manifest = Self::manifest(&folder)?;
        let name_of = |id: &str| {
            let speaker = manifest.speakers.iter().find(|speaker| speaker["id"] == id)?;
            // Not what it guesses, from the guests of an event or from how a voice sounds.
            let was_seen = matches!(speaker["from"].as_str(), Some("call_app" | "user"));
            let name = speaker["name"].as_str().filter(|_| was_seen)?.trim();
            (!name.is_empty() && name != NOBODY).then(|| name.to_string())
        };
        let said = |entry: Entry| Said {
            start: entry.start_ms,
            end: entry.end_ms,
            by: match entry.source {
                Source::Microphone => Voice::User,
                Source::System => Voice::Other(entry.speaker.as_deref().and_then(name_of)),
            },
            text: entry.text,
        };
        let entries = Self::transcript(&folder, manifest.is_complete(&folder))?;
        let said: Vec<Said> = entries.into_iter().map(said).collect();
        let end = |(side, begins)| Some(length(&folder.join(side))? + begins);
        let length = SIDES.iter().zip(manifest.begins(&folder)).filter_map(end).max().or(manifest.duration_ms);
        let by_a_person = matches!(manifest.title_source.as_deref(), Some("user" | "calendar"));
        let (user_shown, seen_until) = Self::shown(&folder)?;
        Ok(Huddle {
            started_at: manifest.created_at_ms,
            length: length.max(said.iter().map(|said| said.end).max()).unwrap_or(0),
            title: if by_a_person { manifest.title.clone() } else { String::new() },
            user_shown,
            seen_until,
            problems: manifest.problems(&folder),
            said,
        })
    }

    fn sound(&self, key: &HuddleKey, go_on: &dyn Fn() -> bool) -> Result<Vec<u8>, SoundError> {
        let tools = Tools::find().ok_or(SoundError::Failed(Trouble::NoTool))?;
        let (folder, whole) = (self.folder(key)?, self.read(key)?.length.max(1000));
        let sides = two_sides(Self::manifest(&folder)?.begins(&folder));
        fs::create_dir_all(&self.work).map_err(storage_error)?;
        only_for_the_owner(&self.work)?;
        let (made, log) = (self.work.join("sound.mp4"), self.work.join("sound.log"));
        let mut command = tools.ffmpeg();
        for side in SIDES {
            let file = folder.join(side);
            if length(&file).is_some() {
                command.args(["-f", "wav", "-ignore_length", "1", "-i"]).arg(file);
            } else {
                command.args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono"]);
            }
        }
        command.args(["-filter_complex", &sides, "-map", "[both]", "-t", &seconds(whole)]);
        command.args(["-c:a", "aac", "-b:a", BITS, "-movflags", "+faststart"]).arg(&made);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(File::create(&log).map_err(storage_error)?);
        let mut running = Running::start(&mut command).map_err(storage_error)?;
        let sound = loop {
            match running.ended().map_err(storage_error)? {
                Some(true) => break fs::read(&made).map_err(|error| storage_error(error).into()),
                Some(false) => break Err(SoundError::Failed(last_words(&log))),
                None if !go_on() => break Err(SoundError::Stopped),
                None => thread::sleep(LOOK_AGAIN),
            }
        };
        drop(running);
        // It is somebody's words, and is kept with their recording or not at all.
        let _ = fs::remove_file(&made);
        sound
    }
}
