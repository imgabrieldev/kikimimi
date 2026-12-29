//! Lets a tool do it. To open a file at once that is `avconvert`, which ships with macOS, or `ffmpeg` elsewhere, and
//! neither encodes again. Two sides are made one by `ffmpeg` everywhere.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::adapters::driven::ffmpeg::{seconds, why, Tools};
use crate::adapters::driven::storage_error;
use crate::domain::feed::TrackMedia;
use crate::domain::huddle::Side;
use crate::domain::outbox::Trouble;
use crate::domain::recording::{Recording, RecordingId, Track};
use crate::domain::OffsetMs;
use crate::ports::driven::media_finisher::MediaFinisher;
use crate::ports::driven::StorageError;

/// For two people who speak in turn, 48 kbit/s each.
const BITS: &str = "96000";

pub struct CommandFinisher {
    recordings: PathBuf,
}

impl CommandFinisher {
    pub fn new(recordings: impl Into<PathBuf>) -> Self {
        Self { recordings: recordings.into() }
    }

    fn command(from: &Path, to: &Path) -> Command {
        if cfg!(target_os = "macos") {
            let mut command = Command::new("/usr/bin/avconvert");
            command.args(["--preset", "PresetPassthrough", "--source"]).arg(from).arg("--output").arg(to);
            command
        } else {
            let mut command = Command::new("ffmpeg");
            command.args(["-v", "error", "-y", "-i"]).arg(from).args(["-c", "copy", "-movflags", "+faststart"]).arg(to);
            command
        }
    }
}

impl MediaFinisher for CommandFinisher {
    fn finish(&self, id: &RecordingId, track: &Track) -> Result<(), StorageError> {
        if track.extension() != "mp4" {
            return Ok(());
        }
        let recorded = self.recordings.join(id.as_str()).join(track.file_name());
        let rewritten = recorded.with_extension("finished.mp4");
        let before = fs::metadata(&recorded).map_err(storage_error)?.len();
        let _ = fs::remove_file(&rewritten);
        let ran = Self::command(&recorded, &rewritten).stdin(Stdio::null()).output().map_err(storage_error)?;
        let after = fs::metadata(&rewritten).map(|m| m.len()).unwrap_or(0);
        // The streams are copied, so a much smaller file is one the tool gave up on. The recording stays.
        if !ran.status.success() || after < before / 10 * 8 {
            let _ = fs::remove_file(&rewritten);
            let said = String::from_utf8_lossy(&ran.stderr).trim().chars().take(300).collect::<String>();
            return Err(StorageError::Broken(format!("{} was left as recorded: {said}", track.file_name())));
        }
        fs::rename(&rewritten, &recorded).map_err(storage_error)
    }

    fn join(&self, recording: &Recording) -> Result<Track, StorageError> {
        let no_tool = || StorageError::Broken("there is no ffmpeg on this computer".into());
        let mut command = Tools::find().ok_or_else(no_tool)?.ffmpeg();
        let folder = self.recordings.join(recording.id.as_str());
        // Without this it calls it a success when it could not read a side to its end, and the sides are erased for it.
        command.arg("-xerror");
        let mut parts = Vec::new();
        for track in &recording.tracks {
            let (Some(side), Some(rate)) = (track.side(), track.rate()) else { continue };
            let file = folder.join(track.file_name());
            // One that is not there, or holds not even a sample, takes nothing from the others.
            if !has_sound(&file).map_err(storage_error)? {
                continue;
            }
            command.args(["-f", "s16le", "-ar", &rate.to_string(), "-ac", "1", "-i"]).arg(file);
            let length = (track.bytes / 2 * 1000 / u64::from(rate)) as OffsetMs;
            parts.push(Part { side, from: track.offset, length });
        }
        if parts.is_empty() {
            return Err(StorageError::Missing);
        }
        let sound = Track {
            name: "sound".into(),
            media: TrackMedia::Sound,
            mime: "audio/mp4".into(),
            offset: 0,
            width: 0,
            height: 0,
            bytes: 0,
            end: recording.duration,
        };
        let (made, partial) = (folder.join(sound.file_name()), folder.join("sound.joining.mp4"));
        command.args([
            "-filter_complex",
            &both(&parts),
            "-map",
            "[both]",
            "-t",
            &seconds(recording.duration.max(1000)),
        ]);
        command.args(["-c:a", "aac", "-b:a", BITS, "-movflags", "+faststart"]).arg(&partial);
        // The app may have been closed in the middle, and the tool of then goes on writing into its own file.
        let _ = fs::remove_file(&partial);
        let ran = command.stdin(Stdio::null()).output().map_err(storage_error)?;
        let bytes = if ran.status.success() {
            put_in_place(&partial, &made).map_err(storage_error)
        } else {
            Err(match why(&ran.stderr) {
                Trouble::DiskFull => StorageError::Full,
                Trouble::Other { said } => StorageError::Broken(said),
                other => StorageError::Broken(format!("{other:?}")),
            })
        };
        if bytes.is_err() {
            let _ = fs::remove_file(&partial);
        }
        Ok(Track { bytes: bytes?, ..sound })
    }
}

/// Takes off the half of a sample that a write which was cut can leave at the end. The tool calls that an error.
fn has_sound(side: &Path) -> io::Result<bool> {
    let bytes = match fs::metadata(side) {
        // Nothing ever came of it.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        about => about?.len(),
    };
    if bytes > 1 && bytes % 2 == 1 {
        File::options().write(true).open(side)?.set_len(bytes - 1)?;
    }
    Ok(bytes > 1)
}

/// Says how large it is. All of it is on the disk by then, since both sides are erased for it.
fn put_in_place(made: &Path, place: &Path) -> io::Result<u64> {
    let file = File::open(made)?;
    file.sync_all()?;
    fs::rename(made, place)?;
    Ok(file.metadata()?.len())
}

/// One file of a side, and where it belongs in the recording.
struct Part {
    side: Side,
    from: OffsetMs,
    length: OffsetMs,
}

/// What `ffmpeg` is told: the others on the left, the user on the right.
fn both(parts: &[Part]) -> String {
    let (others, own) = (one_side(parts, Side::Others, "others"), one_side(parts, Side::User, "own"));
    format!("{others}{own}[others][own]join=inputs=2:channel_layout=stereo:map=0.0-FL|1.0-FR[both]")
}

/// The files of one side one after the other, with silence where there is none. All of the silence is made on the way and
/// none is held in memory, however late a file begins.
fn one_side(parts: &[Part], side: Side, name: &str) -> String {
    const FORM: &str = "aformat=sample_fmts=fltp:channel_layouts=mono";
    let (mut graph, mut chain, mut count, mut at) = (String::new(), String::new(), 0, 0);
    let mut follows = |piece: String, label: String| {
        graph.push_str(&format!("{piece},{FORM}[{label}];"));
        chain.push_str(&format!("[{label}]"));
        count += 1;
    };
    for (i, part) in parts.iter().enumerate().filter(|(_, part)| part.side == side) {
        if part.from > at {
            let gap = format!("anullsrc=r=48000:cl=mono,atrim=duration={}", seconds(part.from - at));
            follows(gap, format!("{name}-before-{i}"));
        }
        follows(format!("[{i}:a:0]aresample=48000"), format!("{name}-{i}"));
        at = part.from.max(at) + part.length;
    }
    match count {
        0 => format!("anullsrc=r=48000:cl=mono[{name}];"),
        1 => format!("{graph}{chain}apad[{name}];"),
        count => format!("{graph}{chain}concat=n={count}:v=0:a=1,apad[{name}];"),
    }
}
