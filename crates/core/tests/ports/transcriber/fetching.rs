//! What the engine needs, out of a server that also has bad days.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use recorder_core::adapters::driven::transcriber::parakeet::{Need, Parakeet};
use recorder_core::domain::outbox::Trouble;
use recorder_core::ports::driven::transcriber::{Transcriber, TranscriberError};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use super::{contract, missing};

const LIBRARY: &[u8] = b"what runs the model";
/// It takes more than one read to get all of it.
const MODEL: usize = 200_000;
const PART: usize = 120_000;

fn model() -> Vec<u8> {
    (0..MODEL).map(|i| (i % 251) as u8).collect()
}

/// How the server is when it is asked for the model.
#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Well,
    /// The connection ends after so many bytes, or sooner when there are fewer.
    Cuts(usize),
    /// The same, and the answer does not say how many there are.
    CutsUnnoticed(usize),
    /// Nothing comes after so many bytes, and the connection stays.
    Stalls(usize),
    /// Hears what is asked for and says nothing.
    Silent,
    /// Sends all of it, whatever part is asked for.
    KnowsNoParts,
    /// Has all of it, and not the part that is asked for.
    HasNoSuchPart,
    Says(&'static str),
}

struct Server {
    address: String,
    files: Mutex<BTreeMap<&'static str, Vec<u8>>>,
    mood: Mutex<Mood>,
    /// `model.onnx`, or `model.onnx from 5` for the rest of it.
    asked: Mutex<Vec<String>>,
}

impl Server {
    fn start(files: BTreeMap<&'static str, Vec<u8>>) -> Arc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server =
            Arc::new(Self { address, files: Mutex::new(files), mood: Mutex::new(Mood::Well), asked: Mutex::default() });
        let there = server.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (stream, there) = (stream.unwrap(), there.clone());
                // A connection takes one request after the other, for as long as they come.
                thread::spawn(move || while there.answer(&stream).is_ok() {});
            }
        });
        server
    }

    fn is(&self, mood: Mood) {
        *self.mood.lock().unwrap() = mood;
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    fn answer(&self, mut stream: &TcpStream) -> io::Result<()> {
        let request: Vec<_> =
            BufReader::new(stream).lines().map_while(Result::ok).take_while(|line| !line.is_empty()).collect();
        let path = request.first().and_then(|line| line.split(' ').nth(1)).ok_or(io::ErrorKind::UnexpectedEof)?;
        let from = request.iter().find_map(|line| line.strip_prefix("Range: bytes=")?.strip_suffix('-')?.parse().ok());
        let mood = if path.ends_with("model.onnx") { *self.mood.lock().unwrap() } else { Mood::Well };
        if mood == Mood::Silent {
            return until_the_end_of(stream);
        }
        let Some(name) = path.strip_prefix("/there/") else {
            // Both of the real ones send on to another address.
            return write!(stream, "HTTP/1.1 302 Found\r\nLocation: /there{path}\r\nContent-Length: 0\r\n\r\n");
        };
        self.asked.lock().unwrap().push(from.map_or(name.to_string(), |from: usize| format!("{name} from {from}")));
        let file = self.files.lock().unwrap()[name].clone();
        let (status, body) = match (mood, from) {
            (Mood::Says(status), _) => (status, &[][..]),
            (Mood::HasNoSuchPart, Some(_)) => ("416 Range Not Satisfiable", &[][..]),
            (Mood::KnowsNoParts, _) | (_, None) => ("200 OK", &file[..]),
            (_, Some(from)) => ("206 Partial Content", &file[from..]),
        };
        write!(stream, "HTTP/1.1 {status}\r\n")?;
        if !matches!(mood, Mood::CutsUnnoticed(_)) {
            write!(stream, "Content-Length: {}\r\n", body.len())?;
        }
        write!(stream, "\r\n")?;
        let (Mood::Cuts(after) | Mood::CutsUnnoticed(after) | Mood::Stalls(after)) = mood else {
            return stream.write_all(body);
        };
        stream.write_all(&body[..after.min(body.len())])?;
        if mood == Mood::Stalls(after) {
            until_the_end_of(stream)?;
        }
        stream.shutdown(Shutdown::Both)
    }
}

/// Waits until whoever asked has had enough.
fn until_the_end_of(mut stream: &TcpStream) -> io::Result<()> {
    io::copy(&mut stream, &mut io::sink()).map(drop)
}

struct Bench {
    dir: TempDir,
    server: Arc<Server>,
    parakeet: Parakeet,
}

impl Bench {
    /// Nothing is here yet of what is needed: a library that comes in an archive, and a model.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let server = Server::start([("engine.tgz", archive(LIBRARY)), ("model.onnx", model())].into());
        let need = |name: &str, from: &str, inside: Option<&str>| {
            let bytes = &server.files.lock().unwrap()[from];
            Need {
                name: name.into(),
                address: format!("{}/{from}", server.address),
                bytes: bytes.len() as u64,
                sha256: checksum(bytes),
                inside: inside.map(String::from),
            }
        };
        let needs = vec![
            need("engine.so", "engine.tgz", Some("./engine/lib/engine.so")),
            need("model.onnx", "model.onnx", None),
        ];
        let parakeet = Parakeet { needs, ..Parakeet::new(dir.path(), dir.path().join("home")) };
        Self { dir, server, parakeet }
    }

    /// With this much of the model here already, from another day.
    fn with_a_part(part: &[u8]) -> Self {
        Self::with("model.onnx.partial", part)
    }

    fn with(name: &str, bytes: &[u8]) -> Self {
        let bench = Self::new();
        fs::create_dir(bench.home()).unwrap();
        fs::write(bench.home().join(name), bytes).unwrap();
        bench
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    fn fetch(&self) -> Result<(), TranscriberError> {
        self.parakeet.fetch("pt-BR", &|_| true)
    }

    /// The names of all that is here.
    fn here(&self) -> Vec<String> {
        let mut names: Vec<_> =
            fs::read_dir(self.home()).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    fn assert_all_is_here(&self) {
        assert_eq!(missing(&self.parakeet), 0);
        assert_eq!(self.here(), ["engine.so", "model.onnx"]);
        assert_eq!(fs::read(self.home().join("engine.so")).unwrap(), LIBRARY);
        assert!(fs::read(self.home().join("model.onnx")).unwrap() == model());
    }
}

fn checksum(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// This is the library in it, and there is another file.
fn archive(bytes: &[u8]) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("engine/lib");
    fs::create_dir_all(&library).unwrap();
    fs::write(library.join("engine.so"), bytes).unwrap();
    fs::write(library.join("engine.h"), "for whoever builds with it").unwrap();
    let archive = dir.path().join("engine.tgz");
    let mut tar = Command::new("tar");
    assert!(tar.arg("-czf").arg(&archive).arg("-C").arg(dir.path()).arg("./engine").status().unwrap().success());
    fs::read(archive).unwrap()
}

fn failed(why: Trouble) -> Result<(), TranscriberError> {
    Err(TranscriberError::Failed(why))
}

fn other(said: &str) -> Trouble {
    Trouble::Other { said: said.into() }
}

#[test]
fn parakeet() {
    let bench = Bench::new();
    contract(&bench.parakeet);
    bench.assert_all_is_here();
    assert_eq!(bench.server.asked(), ["engine.tgz", "model.onnx"], "once is enough");
}

#[test]
fn a_download_that_was_cut_goes_on_from_where_it_was() {
    for mood in [Mood::Cuts(PART), Mood::CutsUnnoticed(PART)] {
        let bench = Bench::new();
        bench.server.is(mood);
        assert_eq!(bench.fetch(), failed(Trouble::Offline));
        assert_eq!(missing(&bench.parakeet), (MODEL - PART) as u64, "what is here of it is not missing");
        assert_eq!(bench.here(), ["engine.so", "model.onnx.partial"], "it has its name when it is whole");
        assert_eq!(bench.fetch(), Ok(()), "the rest comes before the connection ends");
        bench.assert_all_is_here();
        assert_eq!(bench.server.asked(), ["engine.tgz", "model.onnx", "model.onnx from 120000"]);
    }
}

#[test]
fn a_server_that_knows_no_parts_sends_it_from_the_beginning_and_nobody_hears_of_less() {
    let bench = Bench::with_a_part(&model()[..PART]);
    bench.server.is(Mood::KnowsNoParts);
    let heard = Mutex::new(Vec::new());
    let hear = |share| {
        heard.lock().unwrap().push(share);
        true
    };
    assert_eq!(bench.parakeet.fetch("pt-BR", &hear), Ok(()));
    bench.assert_all_is_here();
    let heard = heard.into_inner().unwrap();
    assert!(heard[0] >= 59 && heard.windows(2).all(|two| two[0] <= two[1]), "{heard:?}");
}

#[test]
fn what_is_here_and_cannot_be_the_beginning_of_it_is_fetched_from_the_beginning() {
    let bench = Bench::with_a_part(&model()[..PART]);
    bench.server.is(Mood::HasNoSuchPart);
    assert_eq!(bench.fetch(), Ok(()));
    bench.assert_all_is_here();
    assert_eq!(bench.server.asked(), ["engine.tgz", "model.onnx from 120000", "model.onnx"]);

    let bench = Bench::with_a_part(&[model(), vec![0]].concat());
    assert!(missing(&bench.parakeet) > MODEL as u64, "all of it, and the library");
    assert_eq!(bench.fetch(), Ok(()));
    bench.assert_all_is_here();
    assert_eq!(bench.server.asked(), ["engine.tgz", "model.onnx"], "it is longer than all of it");
}

#[test]
fn what_is_not_the_file_that_was_expected_is_thrown_away_and_not_asked_for_again() {
    let mut damaged = model();
    damaged[PART] ^= 1;
    let longer = [model(), model()].concat();
    for (what, wrong) in [("damaged", damaged), ("shorter", model()[..PART].to_vec()), ("longer", longer)] {
        let bench = Bench::new();
        bench.server.files.lock().unwrap().insert("model.onnx", wrong);
        assert_eq!(bench.fetch(), failed(other("model.onnx is not the file that was expected")), "{what}");
        assert_eq!(bench.server.asked(), ["engine.tgz", "model.onnx"], "{what}");
        assert_eq!(bench.here(), ["engine.so"], "{what}");
    }
}

#[test]
fn a_file_that_is_all_here_is_looked_at_before_it_gets_its_name() {
    let bench = Bench::with_a_part(&model());
    assert_eq!(bench.fetch(), Ok(()));
    bench.assert_all_is_here();
    assert_eq!(bench.server.asked(), ["engine.tgz"], "nothing of the model was missing");

    let bench = Bench::with_a_part(&vec![0; MODEL]);
    let library = bench.parakeet.needs[0].bytes;
    assert_eq!(missing(&bench.parakeet), library + 1, "it is not known yet whether it is the right one");
    assert_eq!(bench.fetch(), failed(other("model.onnx is not the file that was expected")));
    assert_eq!(missing(&bench.parakeet), MODEL as u64);
}

#[test]
fn looking_at_a_large_file_can_be_stopped() {
    let mut bench = Bench::with_a_part(&model());
    bench.parakeet.needs.remove(0);
    let asked = Cell::new(0);
    let go_on = |_| {
        asked.set(asked.get() + 1);
        asked.get() < 3
    };
    assert_eq!(bench.parakeet.fetch("pt-BR", &go_on), Err(TranscriberError::Stopped));
    assert_eq!(bench.here(), ["model.onnx.partial"]);
}

#[test]
fn a_model_that_an_older_app_left_is_replaced() {
    let bench = Bench::with("model.onnx", b"an older one");
    assert!(missing(&bench.parakeet) > MODEL as u64);
    assert_eq!(bench.fetch(), Ok(()));
    bench.assert_all_is_here();
}

#[test]
fn whoever_waits_hears_why_nothing_comes() {
    let says = |status| {
        let bench = Bench::with_a_part(&model()[..PART]);
        bench.server.is(Mood::Says(status));
        let done = bench.fetch();
        assert_eq!(bench.here(), ["engine.so", "model.onnx.partial"], "it goes on from there another time");
        done
    };
    assert_eq!(says("429 Too Many Requests"), failed(Trouble::Busy));
    assert_eq!(says("503 Service Unavailable"), failed(Trouble::Busy));
    assert_eq!(says("404 Not Found"), failed(other("HTTP 404")));

    let mut bench = Bench::new();
    bench.parakeet.needs[1].address = "http://127.0.0.1:1/model.onnx".into();
    assert_eq!(bench.fetch(), failed(Trouble::Offline));
}

#[test]
fn a_connection_that_gives_nothing_more_is_given_up() {
    let mut bench = Bench::new();
    // Longer than a busy computer needs to send what comes before the silence.
    bench.parakeet.silence = Duration::from_secs(3);
    let began = Instant::now();
    for (mood, here) in [(Mood::Silent, 0), (Mood::Stalls(PART), PART)] {
        bench.server.is(mood);
        assert_eq!(bench.fetch(), failed(Trouble::Offline));
        assert_eq!(missing(&bench.parakeet), (MODEL - here) as u64);
    }
    assert!(began.elapsed() < Duration::from_secs(30), "{:?}", began.elapsed());
}

#[test]
fn stopping_leaves_what_is_here_for_another_time() {
    let bench = Bench::new();
    assert_eq!(bench.parakeet.fetch("pt-BR", &|share| share < 30), Err(TranscriberError::Stopped));
    let here = MODEL as u64 - missing(&bench.parakeet);
    assert!((1..MODEL as u64).contains(&here), "{here}");
    assert_eq!(bench.fetch(), Ok(()));
    bench.assert_all_is_here();
    assert_eq!(bench.server.asked(), ["engine.tgz".into(), "model.onnx".into(), format!("model.onnx from {here}")]);
}

#[test]
fn another_copy_of_the_app_can_fetch_at_the_same_time() {
    let mut bench = Bench::with_a_part(&model()[..PART]);
    bench.parakeet.needs.remove(0);
    // The other one is always a little further than this one, and stops before the end.
    let meanwhile = |share| {
        if share < 100 {
            assert_eq!(bench.parakeet.fetch("pt-BR", &|further| further <= share), Err(TranscriberError::Stopped));
        }
        true
    };
    assert_eq!(bench.parakeet.fetch("pt-BR", &meanwhile), Ok(()));
    assert!(fs::read(bench.home().join("model.onnx")).unwrap() == model());
}

#[test]
fn how_much_is_missing_is_known_without_opening_a_file() {
    let bench = Bench::with_a_part(&model()[..PART]);
    let before = missing(&bench.parakeet);
    fs::set_permissions(bench.home().join("model.onnx.partial"), Permissions::from_mode(0o000)).unwrap();
    assert_eq!(missing(&bench.parakeet), before);
}

#[test]
fn nothing_is_begun_when_the_disk_has_no_room_for_it() {
    let mut bench = Bench::new();
    bench.parakeet.needs[1].bytes = u64::MAX / 2;
    assert_eq!(bench.fetch(), failed(Trouble::DiskFull));
    assert_eq!(bench.server.asked(), [""; 0]);
}

/// Whatever is written to `/dev/full` finds no room, and only Linux has it.
#[cfg(target_os = "linux")]
#[test]
fn a_disk_that_somebody_else_fills_meanwhile_is_told_as_full() {
    let bench = Bench::new();
    fs::create_dir(bench.home()).unwrap();
    std::os::unix::fs::symlink("/dev/full", bench.home().join("model.onnx.partial")).unwrap();
    assert_eq!(bench.fetch(), failed(Trouble::DiskFull));
}

#[test]
fn an_archive_that_cannot_be_unpacked_leaves_nothing_of_it_that_looks_like_the_library() {
    let mut bench = Bench::new();
    bench.parakeet.needs[0].inside = Some("./engine/lib/another.so".into());
    match bench.fetch() {
        Err(TranscriberError::Failed(Trouble::Other { said })) => assert!(said.contains("another.so"), "{said}"),
        other => panic!("{other:?}"),
    }
    assert!(missing(&bench.parakeet) > MODEL as u64);
    assert_eq!(bench.here(), ["engine.so.partial"]);
}

#[test]
fn a_half_of_the_library_does_not_get_its_name() {
    let mut bench = Bench::new();
    let noise: Vec<u8> = (0..400_000_u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    let mut cut = archive(&noise);
    cut.truncate(cut.len() / 2);
    (bench.parakeet.needs[0].bytes, bench.parakeet.needs[0].sha256) = (cut.len() as u64, checksum(&cut));
    bench.server.files.lock().unwrap().insert("engine.tgz", cut);
    match bench.fetch() {
        Err(TranscriberError::Failed(Trouble::Other { said })) => assert_ne!(said, ""),
        other => panic!("{other:?}"),
    }
    assert_eq!(bench.here(), ["engine.so.partial"]);
}

/// `/dev/shm` is another disk than the one the tests write to, and no file can be renamed from one to another. Only
/// Linux has it.
#[cfg(target_os = "linux")]
#[test]
fn an_archive_is_gone_before_its_library_has_its_name() {
    let bench = Bench::new();
    let elsewhere = tempfile::tempdir_in("/dev/shm").unwrap();
    fs::create_dir(bench.home()).unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), bench.home().join("engine.so.unpacking")).unwrap();
    assert!(bench.fetch().is_err());
    assert!(elsewhere.path().join("engine/lib/engine.so").exists(), "it was unpacked");
    assert_eq!(bench.here(), [""; 0]);
}
