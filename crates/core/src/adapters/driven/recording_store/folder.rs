//! One folder for each recording:
//!
//! ```text
//! 20261223T143000Z-abc-defg-hij/
//!   recording.json    what is known about it
//!   events.jsonl      everything the page told, in order. The transcript is made from this.
//!   pieces.jsonl      when each piece of media arrived
//!   sound.mp4, camera-00.mp4, ...
//!   others.pcm, own.pcm    the sides of a huddle, until they are one sound
//!   face-00.jpg, ...  the pictures of who had one in Meet and no camera on
//!   transcript.json, transcript.md
//!   video.mp4         the whole call as one video, made out of the rest
//! ```

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::adapters::driven::storage_error;
use crate::domain::feed::FeedEvent;
use crate::domain::fragments::whole;
use crate::domain::portrait::Portrait;
use crate::domain::recording::{Recording, RecordingId, Track};
use crate::domain::transcript::Transcript;
use crate::domain::EpochMs;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::{Content, StorageError};

const RECORDING: &str = "recording.json";
const EVENTS: &str = "events.jsonl";
const PIECES: &str = "pieces.jsonl";
const TRANSCRIPT: &str = "transcript.json";
const TRANSCRIPT_TEXT: &str = "transcript.md";
pub(crate) const VIDEO: &str = "video.mp4";

pub struct FolderRecordingStore {
    root: PathBuf,
    /// Held by whoever replaces a file: each of them is written under one name until it is whole.
    replacing: Mutex<()>,
}

impl FolderRecordingStore {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, StorageError> {
        let root = root.into();
        fs::create_dir_all(&root).map_err(storage_error)?;
        only_for_the_owner(&root)?;
        Ok(Self { root, replacing: Mutex::default() })
    }

    fn replacing(&self) -> MutexGuard<'_, ()> {
        self.replacing.lock().expect("the store's lock")
    }

    pub fn folder(&self, id: &RecordingId) -> PathBuf {
        self.root.join(id.as_str())
    }

    /// The folder, when the recording exists. Nothing is ever written to one that was taken away.
    fn existing(&self, id: &RecordingId) -> Result<PathBuf, StorageError> {
        let folder = self.folder(id);
        if folder.join(RECORDING).is_file() {
            Ok(folder)
        } else {
            Err(StorageError::Missing)
        }
    }

    fn append(&self, id: &RecordingId, file: &str, bytes: &[u8]) -> Result<(), StorageError> {
        let path = self.existing(id)?.join(file);
        let mut file = OpenOptions::new().create(true).append(true).open(path).map_err(storage_error)?;
        file.write_all(bytes).map_err(storage_error)
    }

    fn append_line(&self, id: &RecordingId, file: &str, value: &impl Serialize) -> Result<(), StorageError> {
        let mut line = serde_json::to_vec(value).map_err(broken)?;
        line.push(b'\n');
        let path = self.existing(id)?.join(file);
        let mut file = OpenOptions::new().create(true).read(true).append(true).open(path).map_err(storage_error)?;
        // A line that a crash or a full disk cut stays by itself, and does not take this one with it.
        let mut last = *b"\n";
        if file.seek(SeekFrom::End(-1)).is_ok() {
            file.read_exact(&mut last).map_err(storage_error)?;
        }
        if last != *b"\n" {
            line.insert(0, b'\n');
        }
        file.write_all(&line).map_err(storage_error)
    }

    /// The lines of a file, in order. One that cannot be read is one a crash cut, or of another version: the rest counts.
    fn lines<T: DeserializeOwned>(&self, id: &RecordingId, file: &str) -> Result<Vec<T>, StorageError> {
        let file = match File::open(self.existing(id)?.join(file)) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(storage_error(e)),
        };
        let lines: Vec<Vec<u8>> = BufReader::new(file).split(b'\n').collect::<Result<_, _>>().map_err(storage_error)?;
        Ok(lines.iter().filter_map(|line| serde_json::from_slice(line).ok()).collect())
    }
}

/// Recordings are other people's words: no other account of the computer reads them.
pub(crate) fn only_for_the_owner(path: &Path) -> Result<(), StorageError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(storage_error)?;
    }
    Ok(())
}

fn broken(error: serde_json::Error) -> StorageError {
    StorageError::Broken(error.to_string())
}

/// Writes beside the file and puts it in place in one step, so a crash leaves the old one or the new one.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    replace_with(OpenOptions::new().write(true).create(true).truncate(true), path, bytes)
}

/// The same, for what nobody else on the computer may read.
pub(crate) fn replace_private(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    // The mode counts only for a file that is made, and one left behind may have another.
    let _ = fs::remove_file(path.with_extension("writing"));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    replace_with(&options, path, bytes)
}

fn replace_with(options: &OpenOptions, path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let beside = path.with_extension("writing");
    let mut file = options.open(&beside).map_err(storage_error)?;
    file.write_all(bytes).and_then(|()| file.sync_all()).map_err(storage_error)?;
    fs::rename(&beside, path).map_err(storage_error)
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, StorageError> {
    serde_json::from_slice(&fs::read(path).map_err(storage_error)?).map_err(broken)
}

#[derive(Serialize, Deserialize)]
struct PieceNote {
    track: String,
    at: EpochMs,
    bytes: usize,
}

impl RecordingStore for FolderRecordingStore {
    fn create(&self, recording: &Recording) -> Result<(), StorageError> {
        let _alone = self.replacing();
        if self.existing(&recording.id).is_ok() {
            return Err(StorageError::AlreadyExists);
        }
        // The folder can be there without its note, when the app was closed between the two.
        fs::create_dir_all(self.folder(&recording.id)).map_err(storage_error)?;
        self.write(recording)
    }

    fn save(&self, recording: &Recording) -> Result<(), StorageError> {
        let _alone = self.replacing();
        self.existing(&recording.id)?;
        self.write(recording)
    }

    fn change(&self, id: &RecordingId, act: &dyn Fn(&mut Recording)) -> Result<Recording, StorageError> {
        let _alone = self.replacing();
        let mut recording = self.load(id)?;
        act(&mut recording);
        self.write(&recording)?;
        Ok(recording)
    }

    fn load(&self, id: &RecordingId) -> Result<Recording, StorageError> {
        read_json(&self.folder(id).join(RECORDING))
    }

    fn ids(&self) -> Result<Vec<RecordingId>, StorageError> {
        let mut ids: Vec<RecordingId> = fs::read_dir(&self.root)
            .map_err(storage_error)?
            .flatten()
            .filter_map(|entry| RecordingId::parse(&entry.file_name().to_string_lossy()))
            .filter(|id| self.existing(id).is_ok())
            .collect();
        ids.sort();
        Ok(ids)
    }

    fn append_event(&self, id: &RecordingId, event: &FeedEvent) -> Result<(), StorageError> {
        self.append_line(id, EVENTS, event)
    }

    fn events(&self, id: &RecordingId) -> Result<Vec<FeedEvent>, StorageError> {
        self.lines(id, EVENTS)
    }

    fn append_piece(&self, id: &RecordingId, track: &Track, at: EpochMs, bytes: &[u8]) -> Result<(), StorageError> {
        self.append(id, &track.file_name(), bytes)?;
        self.append_line(id, PIECES, &PieceNote { track: track.name.clone(), at, bytes: bytes.len() })
    }

    fn last_piece(&self, id: &RecordingId) -> Result<Option<EpochMs>, StorageError> {
        Ok(self.lines::<PieceNote>(id, PIECES)?.last().map(|piece| piece.at))
    }

    fn mend(&self, id: &RecordingId, track: &Track) -> Result<u64, StorageError> {
        let path = self.existing(id)?.join(track.file_name());
        let mut file = OpenOptions::new().read(true).write(true).open(path).map_err(storage_error)?;
        let length = file.metadata().map_err(storage_error)?.len();
        let whole = whole(track, length, |at| {
            let mut head = Vec::new();
            let read = file.seek(SeekFrom::Start(at)).and_then(|_| (&mut file).take(16).read_to_end(&mut head));
            read.map(|_| head).unwrap_or_default()
        });
        if whole < length {
            file.set_len(whole).map_err(storage_error)?;
        }
        Ok(whole)
    }

    fn drop_track(&self, id: &RecordingId, track: &Track) -> Result<(), StorageError> {
        match fs::remove_file(self.existing(id)?.join(track.file_name())) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(storage_error(error)),
            _ => Ok(()),
        }
    }

    fn save_portrait(&self, id: &RecordingId, portrait: &Portrait, picture: &[u8]) -> Result<(), StorageError> {
        let _alone = self.replacing();
        replace(&self.existing(id)?.join(&portrait.file), picture)
    }

    fn portrait(&self, id: &RecordingId, portrait: &Portrait) -> Result<Content, StorageError> {
        let path = self.existing(id)?.join(&portrait.file);
        path.is_file().then_some(Content::OnDisk(path)).ok_or(StorageError::Missing)
    }

    fn save_transcript(&self, id: &RecordingId, transcript: &Transcript) -> Result<(), StorageError> {
        let _alone = self.replacing();
        replace(&self.existing(id)?.join(TRANSCRIPT), &serde_json::to_vec_pretty(transcript).map_err(broken)?)
    }

    fn transcript(&self, id: &RecordingId) -> Result<Transcript, StorageError> {
        read_json(&self.existing(id)?.join(TRANSCRIPT))
    }

    fn save_text(&self, id: &RecordingId, markdown: &str) -> Result<(), StorageError> {
        let _alone = self.replacing();
        replace(&self.existing(id)?.join(TRANSCRIPT_TEXT), markdown.as_bytes())
    }

    fn save_video(&self, id: &RecordingId, video: Content) -> Result<(), StorageError> {
        let _alone = self.replacing();
        let place = self.existing(id)?.join(VIDEO);
        match video {
            Content::OnDisk(path) => fs::rename(path, place).map_err(storage_error),
            Content::Here(bytes) => replace(&place, &bytes),
        }
    }

    fn video(&self, id: &RecordingId) -> Result<Content, StorageError> {
        let path = self.existing(id)?.join(VIDEO);
        path.is_file().then_some(Content::OnDisk(path)).ok_or(StorageError::Missing)
    }

    fn delete(&self, id: &RecordingId) -> Result<(), StorageError> {
        let _alone = self.replacing();
        // Also what is left of one, when it could not go as a whole.
        fs::remove_dir_all(self.folder(id)).map_err(storage_error)
    }
}

impl FolderRecordingStore {
    fn write(&self, recording: &Recording) -> Result<(), StorageError> {
        replace(&self.folder(&recording.id).join(RECORDING), &serde_json::to_vec_pretty(recording).map_err(broken)?)
    }
}
