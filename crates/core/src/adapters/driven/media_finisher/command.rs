//! Lets a tool do it: `avconvert`, which ships with macOS, or `ffmpeg` elsewhere. Neither encodes again.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::adapters::driven::storage_error;
use crate::domain::recording::{RecordingId, Track};
use crate::ports::driven::media_finisher::MediaFinisher;
use crate::ports::driven::StorageError;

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
}
