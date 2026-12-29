//! What the engine needs, a model and the library that runs it, and how each file of it comes here:
//!
//! ```text
//! vocab.txt.partial    on its way. A download that was cut goes on from its end.
//! vocab.txt            all of it, and the right one
//! ```
//!
//! A file that comes in an archive gets its name when it is out of it.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::{broken, Progress};
use crate::adapters::driven::ffmpeg::other;
use crate::domain::outbox::Trouble;
use crate::ports::driven::transcriber::TranscriberError;

const MODEL: &str =
    "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e";
const RUNTIME: &str = "https://github.com/microsoft/onnxruntime/releases/download/v1.23.2";

pub(super) const VOCABULARY: &str = "vocab.txt";
/// Turns samples into how loud each pitch is.
pub(super) const EAR: &str = "nemo128.onnx";
pub(super) const ENCODER: &str = "encoder-model.int8.onnx";
pub(super) const DECODER: &str = "decoder_joint-model.int8.onnx";

const PIECE: usize = 64 * 1024;

/// One file of what is needed.
#[derive(Debug, Clone)]
pub struct Need {
    /// What it is called when it is here.
    pub name: String,
    pub address: String,
    /// How long what comes from there is, and its checksum.
    pub bytes: u64,
    pub sha256: String,
    /// The file's path in the archive that comes, when it comes in one. The rest of the archive is not kept.
    pub inside: Option<String>,
}

/// ONNX Runtime for one kind of computer, as Microsoft built it.
struct Library {
    /// The system and the processor, as Rust calls them.
    computer: (&'static str, &'static str),
    archive: &'static str,
    bytes: u64,
    sha256: &'static str,
    /// ⚠️ Letter by letter as in the archive. The `tar` of Linux knows no other way to write it.
    inside: &'static str,
}

/// ⚠️ 1.23.2 is the last one there is for a Mac with an Intel processor.
const LIBRARIES: [Library; 3] = [
    Library {
        computer: ("macos", "aarch64"),
        archive: "onnxruntime-osx-arm64-1.23.2.tgz",
        bytes: 9_999_931,
        sha256: "b4d513ab2b26f088c66891dbbc1408166708773d7cc4163de7bdca0e9bbb7856",
        inside: "./onnxruntime-osx-arm64-1.23.2/lib/libonnxruntime.1.23.2.dylib",
    },
    Library {
        computer: ("macos", "x86_64"),
        archive: "onnxruntime-osx-x86_64-1.23.2.tgz",
        bytes: 11_676_322,
        sha256: "d10359e16347b57d9959f7e80a225a5b4a66ed7d7e007274a15cae86836485a6",
        inside: "./onnxruntime-osx-x86_64-1.23.2/lib/libonnxruntime.1.23.2.dylib",
    },
    Library {
        computer: ("linux", "x86_64"),
        archive: "onnxruntime-linux-x64-1.23.2.tgz",
        bytes: 8_309_231,
        sha256: "1fa4dcaef22f6f7d5cd81b28c2800414350c10116f5fdd46a2160082551c5f9b",
        inside: "onnxruntime-linux-x64-1.23.2/lib/libonnxruntime.so.1.23.2",
    },
];

impl Library {
    /// The one for this program, which may be another than the computer's: a Mac can run programs for Intel.
    fn of_this_program() -> Option<&'static Self> {
        Self::of(std::env::consts::OS, std::env::consts::ARCH)
    }

    fn of(system: &str, processor: &str) -> Option<&'static Self> {
        LIBRARIES.iter().find(|library| library.computer == (system, processor))
    }

    fn name(&self) -> &'static str {
        self.inside.rsplit('/').next().unwrap_or(self.inside)
    }
}

/// What the library is called when it is here. `None` on a computer that there is none for.
pub(super) fn library_name() -> Option<&'static str> {
    Library::of_this_program().map(Library::name)
}

/// Nothing at all where there is no library, since the model is of no use then.
pub(super) fn needs() -> Vec<Need> {
    Library::of_this_program().map_or_else(Vec::new, needs_of)
}

/// The large one comes last, so that whatever is wrong with the others shows before.
fn needs_of(library: &Library) -> Vec<Need> {
    let of_the_model = |name: &str, bytes, sha256: &str| Need {
        name: name.into(),
        address: format!("{MODEL}/{name}"),
        bytes,
        sha256: sha256.into(),
        inside: None,
    };
    vec![
        Need {
            name: library.name().into(),
            address: format!("{RUNTIME}/{}", library.archive),
            bytes: library.bytes,
            sha256: library.sha256.into(),
            inside: Some(library.inside.into()),
        },
        of_the_model(VOCABULARY, 93_939, "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d"),
        of_the_model(EAR, 138_778, "52a876971ab68a567d3654ae5790234601146ca2808381204e00fdc5b99a3c07"),
        of_the_model(DECODER, 23_543_873, "4a4a463225c6fb65618ce2d26b4a38e825a372a170b7dcbc1cd23a3e6d6dc5b0"),
        of_the_model(ENCODER, 636_386_400, "9aae7296cc0207f48dab8f983a8a359ec21cf7bdc224d0e70af1a817681cc441"),
    ]
}

/// How many bytes are still to come. This is asked all the time, so it looks at how long the files are and no more.
pub(super) fn missing(needs: &[Need], home: &Path) -> u64 {
    // A file can be all there and not be looked at yet. One byte says that it still has to be.
    needs.iter().filter(|need| !need.is_ready(home)).map(|need| (need.bytes - need.here(home)).max(1)).sum()
}

pub(super) fn fetch(
    needs: &[Need],
    home: &Path,
    silence: Duration,
    progress: &Progress,
) -> Result<(), TranscriberError> {
    let missing = missing(needs, home);
    if missing == 0 {
        return Ok(());
    }
    fs::create_dir_all(home).map_err(broken)?;
    // Another copy of the app that fetches too would write to the same files.
    let turn = File::open(home).map_err(broken)?;
    if matches!(turn.try_lock(), Err(TryLockError::WouldBlock)) {
        return Err(TranscriberError::Failed(Trouble::Busy));
    }
    // A model that does not fit would first take all the room there is, and a call that is recorded needs some.
    if room(home).is_some_and(|room| room < u128::from(missing)) {
        return Err(TranscriberError::Failed(Trouble::DiskFull));
    }
    let all = needs.iter().map(|need| need.bytes).sum();
    let agent = agent(silence);
    for need in needs.iter().filter(|need| !need.is_ready(home)) {
        let others = needs.iter().filter(|other| other.name != need.name).map(|other| other.here(home)).sum();
        Fetching { need, home, agent: &agent, progress, others, all }.run()?;
    }
    Ok(())
}

impl Need {
    fn partial(&self, home: &Path) -> PathBuf {
        home.join(format!("{}.partial", self.name))
    }

    fn is_ready(&self, home: &Path) -> bool {
        let length = length(&home.join(&self.name));
        // Nothing says how long a file is that comes in an archive. It has its name only when it is all there.
        if self.inside.is_some() {
            length > 0
        } else {
            length == self.bytes
        }
    }

    /// How many of its bytes are here.
    fn here(&self, home: &Path) -> u64 {
        if self.is_ready(home) {
            return self.bytes;
        }
        // More than there can be is of something else, and not a part of this.
        Some(length(&self.partial(home))).filter(|here| *here <= self.bytes).unwrap_or(0)
    }
}

/// One file on its way.
struct Fetching<'a> {
    need: &'a Need,
    home: &'a Path,
    agent: &'a ureq::Agent,
    progress: &'a Progress<'a>,
    /// How many bytes are here of the other files, and how many all of them have.
    others: u64,
    all: u64,
}

impl Fetching<'_> {
    fn run(&self) -> Result<(), TranscriberError> {
        let partial = self.need.partial(self.home);
        let here = self.need.here(self.home);
        self.tell(here)?;
        if here < self.need.bytes {
            self.download(&partial, here)?;
        }
        if !self.is_right(&partial)? {
            return Err(self.thrown_away(&partial));
        }
        match &self.need.inside {
            Some(inside) => self.unpack(&partial, inside),
            None => fs::rename(&partial, self.home.join(&self.need.name)).map_err(broken),
        }
    }

    fn tell(&self, here: u64) -> Result<(), TranscriberError> {
        self.progress.tell(self.others + here, self.all)
    }

    fn download(&self, partial: &Path, here: u64) -> Result<(), TranscriberError> {
        let (mut here, answer) = self.ask(here)?;
        let has_a_length = answer.header("Content-Length").is_some();
        let mut options = OpenOptions::new();
        let mut file = if here == 0 { options.create(true).write(true).truncate(true) } else { options.append(true) }
            .open(partial)
            .map_err(broken)?;
        let mut body = answer.into_reader();
        let mut piece = vec![0; PIECE];
        while here <= self.need.bytes {
            let read = body.read(&mut piece).map_err(|_| TranscriberError::Failed(Trouble::Offline))?;
            if read == 0 {
                break;
            }
            file.write_all(&piece[..read]).map_err(broken)?;
            here += read as u64;
            self.tell(here)?;
        }
        file.sync_all().map_err(broken)?;
        // An answer that does not say how long it is looks whole even when it was cut.
        if here < self.need.bytes && !has_a_length {
            return Err(TranscriberError::Failed(Trouble::Offline));
        }
        Ok(())
    }

    /// The file from this byte on, and from which byte it really is.
    fn ask(&self, from: u64) -> Result<(u64, ureq::Response), TranscriberError> {
        let request = self.agent.get(&self.need.address);
        let request = if from > 0 { request.set("Range", &format!("bytes={from}-")) } else { request };
        let why = match request.call() {
            Ok(answer) if answer.status() == 206 => return Ok((from, answer)),
            // Not every server can go on in the middle.
            Ok(answer) => return Ok((0, answer)),
            // There is nothing from there on, so what is here is not the beginning of it.
            Err(ureq::Error::Status(416, _)) if from > 0 => return self.ask(0),
            Err(ureq::Error::Status(429 | 500.., _)) => Trouble::Busy,
            Err(ureq::Error::Status(status, _)) => other(&format!("HTTP {status}")),
            Err(ureq::Error::Transport(_)) => Trouble::Offline,
        };
        Err(TranscriberError::Failed(why))
    }

    fn is_right(&self, partial: &Path) -> Result<bool, TranscriberError> {
        let mut file = File::open(partial).map_err(broken)?;
        let mut hash = Sha256::new();
        let mut piece = vec![0; PIECE];
        loop {
            let read = file.read(&mut piece).map_err(broken)?;
            if read == 0 {
                break;
            }
            hash.update(&piece[..read]);
            self.tell(self.need.bytes)?;
        }
        let hash: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(hash == self.need.sha256)
    }

    fn thrown_away(&self, partial: &Path) -> TranscriberError {
        let _ = fs::remove_file(partial);
        TranscriberError::Failed(other(&format!("{} is not the file that was expected", self.need.name)))
    }

    /// Every Mac has a `tar`, and nothing else here needs to know what is in an archive.
    fn unpack(&self, archive: &Path, inside: &str) -> Result<(), TranscriberError> {
        let folder = self.home.join(format!("{}.unpacking", self.need.name));
        fs::create_dir_all(&folder).map_err(broken)?;
        let mut tar = Command::new("tar");
        tar.arg("-xzf").arg(archive).arg("-C").arg(&folder).arg(inside);
        let ran = tar.stdin(Stdio::null()).output().map_err(broken)?;
        let unpacked = folder.join(inside);
        let done = if ran.status.success() {
            File::open(&unpacked)
                .and_then(|file| file.sync_all())
                // Before the library has its name, since nobody comes back for what is left after that.
                .and_then(|()| fs::remove_file(archive))
                .and_then(|()| fs::rename(&unpacked, self.home.join(&self.need.name)))
                .map_err(broken)
        } else {
            Err(TranscriberError::Failed(why_not_unpacked(&ran.stderr)))
        };
        let _ = fs::remove_dir_all(&folder);
        done
    }
}

/// The first line that is not empty says it. The last one of `tar` is only that something went wrong.
fn why_not_unpacked(said: &[u8]) -> Trouble {
    let said = String::from_utf8_lossy(said);
    if said.contains("No space left on device") {
        return Trouble::DiskFull;
    }
    other(said.lines().find(|line| !line.trim().is_empty()).unwrap_or("tar: it ended without a word"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mac_has_a_library_of_its_own_and_an_unknown_computer_has_none() {
        let library =
            |system, processor| Library::of(system, processor).map(|library| (library.archive, library.name()));
        let mac = "libonnxruntime.1.23.2.dylib";
        assert_eq!(library("macos", "aarch64"), Some(("onnxruntime-osx-arm64-1.23.2.tgz", mac)));
        assert_eq!(library("macos", "x86_64"), Some(("onnxruntime-osx-x86_64-1.23.2.tgz", mac)));
        let linux = ("onnxruntime-linux-x64-1.23.2.tgz", "libonnxruntime.so.1.23.2");
        assert_eq!(library("linux", "x86_64"), Some(linux));
        assert_eq!(library("windows", "x86_64"), None);
    }

    #[test]
    fn every_computer_fetches_the_model_and_the_library_that_is_in_its_own_archive() {
        let runtime = "https://github.com/microsoft/onnxruntime/releases/download/v1.23.2";
        let model = "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve";
        let commit = "14bad591109f9512ad41f964d38c55b3c5d4a67e";
        let of_the_model = ["vocab.txt", "nemo128.onnx", "decoder_joint-model.int8.onnx", "encoder-model.int8.onnx"];
        for library in &LIBRARIES {
            let needs = needs_of(library);
            let from: Vec<_> = needs.iter().map(|need| (need.name.clone(), need.address.clone())).collect();
            assert_eq!(from[0], (library.name().into(), format!("{runtime}/{}", library.archive)));
            assert_eq!(from[1..], of_the_model.map(|name| (name.to_string(), format!("{model}/{commit}/{name}"))));
            let folder = library.archive.trim_end_matches(".tgz");
            assert!(library.inside.trim_start_matches("./").starts_with(&format!("{folder}/lib/")), "{folder}");
            assert_eq!(needs[0].inside.as_deref(), Some(library.inside));
            assert!(needs.iter().all(|need| need.sha256.len() == 64), "{needs:?}");
        }
    }

    #[test]
    fn tar_says_first_what_is_wrong() {
        let said = b"tar: ./lib/a.so: Not found in archive\ntar: Error exit delayed from previous errors.\n";
        assert_eq!(why_not_unpacked(said), other("tar: ./lib/a.so: Not found in archive"));
        let full =
            b"./lib/a.so: Write failed: No space left on device\ntar: Error exit delayed from previous errors.\n";
        assert_eq!(why_not_unpacked(full), Trouble::DiskFull);
        let damaged = b"\ngzip: stdin: unexpected end of file\ntar: Unexpected EOF in archive\n";
        assert_eq!(why_not_unpacked(damaged), other("gzip: stdin: unexpected end of file"));
        assert_eq!(why_not_unpacked(b""), other("tar: it ended without a word"));
    }
}
