//! What comes over the network: which version is out, and its archive.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::{broken, other, GithubUpdates, FELL_BACK, UPDATE};
use crate::domain::update::{Fault, Release};
use crate::ports::driven::updates::UpdateError;

const PIECE: usize = 64 * 1024;
/// It says four things.
const LONGEST_NOTE: u64 = 64 * 1024;
/// How many times its archive an app takes, once it is out of it.
const UNPACKED: u64 = 4;

pub(super) fn newest(releases: &str, silence: Duration) -> Result<Option<Release>, Fault> {
    let answer = match agent(silence).get(&format!("{releases}/latest/download/latest.json")).call() {
        // Nothing was released yet.
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        answer => answer.map_err(why)?,
    };
    let mut note = Vec::new();
    answer.into_reader().take(LONGEST_NOTE).read_to_end(&mut note).map_err(|_| Fault::Offline)?;
    // What else can come in its place is the page of a network that wants its user to sign in first.
    serde_json::from_slice(&note).map(Some).map_err(|error| other(&format!("latest.json: {error}")))
}

fn why(error: ureq::Error) -> Fault {
    match error {
        ureq::Error::Status(429 | 500.., _) => Fault::Busy,
        ureq::Error::Status(status, _) => other(&format!("HTTP {status}")),
        ureq::Error::Transport(_) => Fault::Offline,
    }
}

pub(super) fn fetch(
    updates: &GithubUpdates,
    release: &Release,
    go_on: &dyn Fn(u32) -> bool,
) -> Result<(), UpdateError> {
    let home = &updates.home;
    fs::create_dir_all(home).map_err(failed)?;
    let archive = home.join(&release.file);
    let partial = home.join(format!("{}.partial", release.file));
    let before = home.join("before");
    let mut keep = vec![&archive, &partial];
    if updates.app.as_ref().is_some_and(|app| !app.exists()) {
        // Without an app in its place, this is the only one there is.
        keep.push(&before);
    }
    tidy(home, &keep);
    // Its name says that it was the right one. A disk can still lose some of it.
    if length(&archive) == release.bytes {
        let _ = fs::rename(&archive, &partial);
    }
    let address = format!("{}/download/v{}/{}", updates.releases, release.version, release.file);
    let fetching = Fetching { release, address, partial, agent: agent(updates.silence), go_on };
    fetching.run()?;
    fs::rename(&fetching.partial, &archive).map_err(failed)
}

/// Erases what an update before this one left here.
fn tidy(home: &Path, keep: &[&PathBuf]) {
    for entry in fs::read_dir(home).into_iter().flatten().flatten() {
        let path = entry.path();
        if keep.contains(&&path) || [UPDATE, FELL_BACK].iter().any(|note| path.ends_with(note)) {
            continue;
        }
        let _ = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
    }
}

struct Fetching<'a> {
    release: &'a Release,
    address: String,
    partial: PathBuf,
    agent: ureq::Agent,
    go_on: &'a dyn Fn(u32) -> bool,
}

impl Fetching<'_> {
    fn run(&self) -> Result<(), UpdateError> {
        // More than there can be is of something else, and not a part of this.
        let here = Some(length(&self.partial)).filter(|here| *here <= self.release.bytes).unwrap_or(0);
        self.tell(here)?;
        let needed = self.release.bytes - here + UNPACKED * self.release.bytes;
        if room(self.partial.parent().unwrap_or(Path::new("/"))).is_some_and(|room| room < u128::from(needed)) {
            return Err(UpdateError::Failed(Fault::DiskFull));
        }
        if here < self.release.bytes {
            self.download(here)?;
        }
        if self.is_right()? {
            return Ok(());
        }
        let _ = fs::remove_file(&self.partial);
        Err(UpdateError::Failed(Fault::WrongFile))
    }

    /// The last hundredth is for making it ready.
    fn tell(&self, here: u64) -> Result<(), UpdateError> {
        let share = here.min(self.release.bytes) * 99 / self.release.bytes;
        (self.go_on)(share as u32).then_some(()).ok_or(UpdateError::Stopped)
    }

    fn download(&self, here: u64) -> Result<(), UpdateError> {
        let (mut here, answer) = self.ask(here).map_err(UpdateError::Failed)?;
        let has_a_length = answer.header("Content-Length").is_some();
        let is_new = here == 0;
        let mut file =
            OpenOptions::new().write(true).create(is_new).truncate(is_new).open(&self.partial).map_err(failed)?;
        file.seek(SeekFrom::Start(here)).map_err(failed)?;
        let mut body = answer.into_reader();
        let mut piece = vec![0; PIECE];
        while here <= self.release.bytes {
            let read = body.read(&mut piece).map_err(|_| UpdateError::Failed(Fault::Offline))?;
            if read == 0 {
                break;
            }
            file.write_all(&piece[..read]).map_err(failed)?;
            here += read as u64;
            self.tell(here)?;
        }
        file.sync_all().map_err(failed)?;
        // An answer that does not say how long it is looks whole even when it was cut.
        if here < self.release.bytes && !has_a_length {
            return Err(UpdateError::Failed(Fault::Offline));
        }
        Ok(())
    }

    /// The archive from this byte on, and from which byte it really is.
    fn ask(&self, from: u64) -> Result<(u64, ureq::Response), Fault> {
        let request = self.agent.get(&self.address);
        let request = if from > 0 { request.set("Range", &format!("bytes={from}-")) } else { request };
        match request.call() {
            Ok(answer) if answer.status() == 206 => Ok((from, answer)),
            // Not every server can go on in the middle.
            Ok(answer) => Ok((0, answer)),
            // There is nothing from there on, so what is here is not the beginning of it.
            Err(ureq::Error::Status(416, _)) if from > 0 => self.ask(0),
            Err(error) => Err(why(error)),
        }
    }

    fn is_right(&self) -> Result<bool, UpdateError> {
        let mut file = File::open(&self.partial).map_err(failed)?;
        let mut hash = Sha256::new();
        let mut piece = vec![0; PIECE];
        loop {
            let read = file.read(&mut piece).map_err(failed)?;
            if read == 0 {
                break;
            }
            hash.update(&piece[..read]);
            self.tell(self.release.bytes)?;
        }
        let hash: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(hash == self.release.sha256)
    }
}

fn failed(error: std::io::Error) -> UpdateError {
    UpdateError::Failed(broken(error))
}

fn agent(silence: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        // For each read, and not for a whole file.
        .timeout_read(silence)
        .timeout_write(silence)
        // ⚠️ `ureq` 2 takes both limits off a connection that it keeps for the next request.
        .max_idle_connections(0)
        .user_agent(concat!("Kikimimi/", env!("CARGO_PKG_VERSION")))
        .build()
}

fn length(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |file| file.len())
}

/// How many bytes the disk of this folder has room for.
#[cfg(unix)]
fn room(folder: &Path) -> Option<u128> {
    use std::os::unix::ffi::OsStrExt;
    let folder = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut disk = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY: both pointers are to values that outlive the call. A `statvfs` of zeros is a valid one, so it can be read
    // even if the system could not fill it.
    let (told, disk) = unsafe { (libc::statvfs(folder.as_ptr(), disk.as_mut_ptr()), disk.assume_init()) };
    (told == 0).then(|| u128::from(disk.f_bavail) * u128::from(disk.f_frsize))
}

#[cfg(not(unix))]
fn room(_folder: &Path) -> Option<u128> {
    None
}
