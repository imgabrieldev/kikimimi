//! `ffmpeg`, for every adapter that needs it: where it is, how it is started, and what it says when it gives up.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use crate::domain::outbox::Trouble;
use crate::domain::OffsetMs;

/// Where Homebrew and MacPorts put it. An app that was not opened from a terminal has none of them in its `PATH`.
const HOMES: [&str; 3] = ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"];
/// Of what it says, in bytes from the end. About a file that is broken it can say something for every picture.
const KEPT: usize = 8_192;
/// For the last words of one that is over.
const PATIENCE: Duration = Duration::from_secs(5);

pub(crate) struct Tools {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}

impl Tools {
    pub(crate) fn find() -> Option<Self> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut folders = HOMES.iter().map(PathBuf::from).chain(std::env::split_paths(&path));
        folders.find_map(|home| Self::of(&home))
    }

    /// The ones in a folder, when both are there.
    pub(crate) fn of(home: &Path) -> Option<Self> {
        let tools = Self { ffmpeg: home.join("ffmpeg"), ffprobe: home.join("ffprobe") };
        Some(tools).filter(|tools| tools.ffmpeg.is_file() && tools.ffprobe.is_file())
    }

    /// After everything else on the computer. A call that is going on comes first.
    pub(crate) fn ffmpeg(&self) -> Command {
        let mut command = Command::new("nice");
        command.args(["-n", "10"]).arg(&self.ffmpeg).args(["-hide_banner", "-nostats", "-loglevel", "error", "-y"]);
        command
    }

    pub(crate) fn ffprobe(&self) -> Command {
        Command::new(&self.ffprobe)
    }
}

/// A process that does not outlive who asked for it.
pub(crate) struct Running(pub(crate) Child);

impl Running {
    pub(crate) fn start(command: &mut Command) -> io::Result<Self> {
        command.spawn().map(Self)
    }

    /// Whether it did what it was asked for, once it has ended.
    pub(crate) fn ended(&mut self) -> io::Result<Option<bool>> {
        Ok(self.0.try_wait()?.map(|status| status.success()))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `ffmpeg` at work, and what it complains of. That comes through a pipe: a file would be on the disk that may be full,
/// and then there is nothing in it to tell a full disk by.
pub(crate) struct Ffmpeg {
    pub(crate) running: Running,
    said: Receiver<Vec<u8>>,
}

impl Ffmpeg {
    pub(crate) fn start(command: &mut Command) -> io::Result<Self> {
        let mut running = Running::start(command.stderr(Stdio::piped()))?;
        let stderr = running.0.stderr.take().expect("it was asked for");
        let (tell, said) = mpsc::channel();
        thread::spawn(move || tell.send(last_of(stderr)));
        Ok(Self { running, said })
    }

    /// Why it gave up, once it has.
    pub(crate) fn why(&self) -> Trouble {
        why(&self.said.recv_timeout(PATIENCE).unwrap_or_default())
    }
}

/// The end of what a process says. All of it is taken as it comes, or the process waits until somebody does.
fn last_of(mut said: impl Read) -> Vec<u8> {
    let mut last = Vec::new();
    while said.by_ref().take(KEPT as u64).read_to_end(&mut last).is_ok_and(|bytes| bytes > 0) {
        last.drain(..last.len().saturating_sub(KEPT));
    }
    last
}

/// Why it gave up, out of what it said.
pub(crate) fn why(said: &[u8]) -> Trouble {
    let said = String::from_utf8_lossy(said);
    if said.contains("No space left on device") {
        return Trouble::DiskFull;
    }
    let last = said.lines().rev().find(|line| !line.trim().is_empty());
    other(&format!("ffmpeg: {}", last.unwrap_or("it ended without a word")))
}

pub(crate) fn other(said: &str) -> Trouble {
    Trouble::Other { said: said.chars().take(200).collect() }
}

pub(crate) fn seconds(ms: OffsetMs) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is told of one that says this and gives up.
    fn told(script: &str) -> Trouble {
        let mut ffmpeg = Ffmpeg::start(Command::new("sh").args(["-c", script])).unwrap();
        assert!(!ffmpeg.running.0.wait().unwrap().success());
        ffmpeg.why()
    }

    #[test]
    fn a_full_disk_is_told_from_everything_else() {
        assert_eq!(
            told("echo 'video.mp4: No space left on device' >&2; echo 'Conversion failed!' >&2; exit 1"),
            Trouble::DiskFull
        );
        assert_eq!(told("echo 'one.mp4: Invalid data' >&2; echo >&2; exit 1"), other("ffmpeg: one.mp4: Invalid data"));
        assert_eq!(told("exit 1"), other("ffmpeg: it ended without a word"));
    }

    #[test]
    fn one_that_says_a_lot_is_not_held_up_and_the_end_of_it_counts() {
        let a_lot = "i=0; while [ $i -lt 3000 ]; do echo \"picture $i of the camera cannot be read, and so on\" >&2; \
                     i=$((i + 1)); done; echo 'it gave up' >&2; exit 1";
        assert_eq!(told(a_lot), other("ffmpeg: it gave up"));
        let long = (0..KEPT * 3).map(|i| i as u8).collect::<Vec<_>>();
        assert_eq!(last_of(&long[..]), long[KEPT * 2..]);
    }
}
