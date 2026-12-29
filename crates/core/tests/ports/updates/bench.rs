//! A computer with the app in its folder of programs, and the page with the releases.

use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use recorder_core::adapters::driven::updates::github::{GithubUpdates, Tools};
use recorder_core::domain::update::Release;
use recorder_core::ports::driven::updates::Updates;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use super::{version, Computer};

/// How the server is when it is asked for an archive.
#[derive(Clone, Copy, PartialEq)]
pub enum Mood {
    Well,
    /// The connection ends after so many bytes, or sooner when there are fewer.
    Cuts(usize),
    /// The same, and the answer does not say how many there are.
    CutsUnnoticed(usize),
    /// Sends all of it, whatever part is asked for.
    KnowsNoParts,
    /// Has all of it, and not the part that is asked for.
    HasNoSuchPart,
    Says(&'static str),
}

pub struct Server {
    pub address: String,
    pub files: Mutex<BTreeMap<String, Vec<u8>>>,
    mood: Mutex<Mood>,
    /// `/download/v0.3.0/Kikimimi-0.3.0.zip`, or the same with ` from 5` for the rest of it.
    asked: Mutex<Vec<String>>,
}

impl Server {
    fn start() -> Arc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/releases", listener.local_addr().unwrap());
        let (files, mood, asked) = (Mutex::default(), Mutex::new(Mood::Well), Mutex::default());
        let server = Arc::new(Self { address, files, mood, asked });
        let there = server.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (stream, there) = (stream.unwrap(), there.clone());
                thread::spawn(move || there.answer(&stream));
            }
        });
        server
    }

    pub fn is(&self, mood: Mood) {
        *self.mood.lock().unwrap() = mood;
    }

    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }

    pub fn has(&self, path: &str, bytes: &[u8]) {
        self.files.lock().unwrap().insert(path.into(), bytes.to_vec());
    }

    fn answer(&self, mut stream: &TcpStream) -> io::Result<()> {
        let request: Vec<_> =
            BufReader::new(stream).lines().map_while(Result::ok).take_while(|line| !line.is_empty()).collect();
        let path = request.first().and_then(|line| line.split(' ').nth(1)).ok_or(io::ErrorKind::UnexpectedEof)?;
        let from = request.iter().find_map(|line| line.strip_prefix("Range: bytes=")?.strip_suffix('-')?.parse().ok());
        let Some(name) = path.strip_prefix("/there") else {
            // The real one sends on to where the files are.
            let there = path.strip_prefix("/releases").unwrap_or(path);
            return write!(stream, "HTTP/1.1 302 Found\r\nLocation: /there{there}\r\nContent-Length: 0\r\n\r\n");
        };
        self.asked.lock().unwrap().push(from.map_or(name.to_string(), |from: usize| format!("{name} from {from}")));
        let mood = *self.mood.lock().unwrap();
        let file = self.files.lock().unwrap().get(name).cloned();
        let (status, body) = match (mood, &file, from) {
            (Mood::Says(status), ..) => (status, &[][..]),
            (_, None, _) => ("404 Not Found", &[][..]),
            (Mood::HasNoSuchPart, _, Some(_)) => ("416 Range Not Satisfiable", &[][..]),
            (Mood::KnowsNoParts, Some(file), _) | (_, Some(file), None) => ("200 OK", &file[..]),
            (_, Some(file), Some(from)) => ("206 Partial Content", &file[from..]),
        };
        write!(stream, "HTTP/1.1 {status}\r\n")?;
        if !matches!(mood, Mood::CutsUnnoticed(_)) {
            write!(stream, "Content-Length: {}\r\n", body.len())?;
        }
        write!(stream, "\r\n")?;
        let cut = match mood {
            Mood::Cuts(after) | Mood::CutsUnnoticed(after) if name.ends_with(".zip") => after,
            _ => body.len(),
        };
        stream.write_all(&body[..cut.min(body.len())])?;
        stream.shutdown(Shutdown::Both)
    }
}

/// `ditto`, for whom an archive of `tar` is as good as any.
const DITTO: &str = r#"if [ "$1" = -xk ]; then exec tar -xf "$2" -C "$3"; fi
exec cp -R "$1" "$2""#;
/// A signature is a file in the app that says what the system would know it by.
const CODESIGN: &str = r#"for app; do :; done
case $1 in
  -d) exec cat "$app/Contents/signature" ;;
  --force) echo '# designated => cdhash H"0123"' > "$app/Contents/signature" ;;
  --verify) [ -e "$app/Contents/signature" ] ;;
esac"#;
const PGREP: &str = r#"grep -s -a -l -E -e "$2" /proc/[0-9]*/cmdline | sed 's|/proc/||; s|/cmdline||' | grep ."#;
/// It says what it was asked for and starts the program in the app, which goes on alone.
const OPEN: &str = r#"echo "$@" >> "$(dirname "$0")/opened"
ps -o pgid= -p $$ > "$(dirname "$0")/group"
for refusal in "$(dirname "$0")"/refusal-*; do [ -e "$refusal" ] && rm "$refusal" && exit 1; done
[ "$1" = -g ] && shift
"$1/Contents/MacOS/Kikimimi" > /dev/null 2>&1 &"#;
pub const LASTING: &str = r#"designated => identifier "dev.imgabriel.meeting-recorder" and certificate leaf = H"abcd""#;

/// An app that can be made in many ways, most of them wrong.
#[derive(Clone)]
pub struct Made {
    pub identifier: &'static str,
    pub version: String,
    /// What it does when it is started.
    pub program: String,
    /// What its `sign-mac.sh` does with an app.
    pub signs: String,
}

impl Made {
    pub fn at(self, app: &Path) {
        let contents = app.join("Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        fs::create_dir_all(contents.join("Resources")).unwrap();
        let line = |key: &str, value: &str| format!("  <key>{key}</key><string>{value}</string>\n");
        let plist = [
            line("CFBundleExecutable", "Kikimimi"),
            line("CFBundleIdentifier", self.identifier),
            line("CFBundleShortVersionString", &self.version),
        ];
        fs::write(contents.join("Info.plist"), format!("<plist><dict>\n{}</dict></plist>", plist.concat())).unwrap();
        script(&contents.join("MacOS/Kikimimi"), &self.program);
        script(&contents.join("Resources/sign-mac.sh"), &self.signs);
    }
}

fn script(path: &Path, does: &str) {
    fs::write(path, format!("#!/bin/sh\n{does}\n")).unwrap();
    fs::set_permissions(path, Permissions::from_mode(0o755)).unwrap();
}

pub struct Bench {
    dir: TempDir,
    pub server: Arc<Server>,
    pub home: PathBuf,
    /// The app that runs, for whoever waits for its end.
    running: Mutex<Option<Child>>,
    pub does_the_next_open: Mutex<bool>,
}

impl Bench {
    /// Version 0.2.0 is in its folder. The names of the folders have in them what a shell takes for something else.
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("Bia's $data (1)");
        Self::with_home(dir, home)
    }

    pub fn with_home(dir: TempDir, home: PathBuf) -> Self {
        let bench = Self {
            server: Server::start(),
            home,
            running: Mutex::default(),
            does_the_next_open: Mutex::new(true),
            dir,
        };
        fs::create_dir(bench.tools()).unwrap();
        for (name, does) in [("ditto", DITTO), ("codesign", CODESIGN), ("pgrep", PGREP), ("open", OPEN)] {
            script(&bench.tools().join(name), does);
        }
        bench.made("0.2.0").at(&bench.app_folder());
        fs::write(bench.app_folder().join("Contents/signature"), LASTING).unwrap();
        bench
    }

    fn tools(&self) -> PathBuf {
        self.dir.path().join("tools")
    }

    pub fn programs(&self) -> PathBuf {
        self.dir.path().join("Bia's $apps [1]")
    }

    pub fn app_folder(&self) -> PathBuf {
        self.programs().join("Kikimimi.app")
    }

    /// An app that goes on for as long as this bench is there.
    pub fn made(&self, version: &str) -> Made {
        Made {
            identifier: "dev.imgabriel.meeting-recorder",
            version: version.into(),
            program: format!("while [ -d '{}' ]; do sleep 0.1; done", self.tools().display()),
            signs: format!("echo '{LASTING}' > \"$1/Contents/signature\""),
        }
    }

    /// The adapter as the app that is in place has it, with a process that stands for that app.
    pub fn updates(&self) -> GithubUpdates {
        let mut running = self.running.lock().unwrap();
        let process = running.get_or_insert_with(|| Command::new("sleep").arg("600").spawn().unwrap()).id();
        let tool = |name: &str| self.tools().join(name);
        let real = Path::new("/usr/bin/pgrep");
        GithubUpdates {
            releases: self.server.address.clone(),
            app: Some(self.app_folder()),
            tools: Tools {
                ditto: tool("ditto"),
                codesign: tool("codesign"),
                bash: "bash".into(),
                open: tool("open"),
                pgrep: if real.exists() { real.into() } else { tool("pgrep") },
                ..Tools::default()
            },
            silence: Duration::from_secs(3),
            process,
            patience: Duration::from_secs(4),
            ..GithubUpdates::new(&self.home)
        }
    }

    /// Puts an app into an archive, and says that it is out.
    pub fn publish(&self, made: Made, promised: &str) -> Release {
        let folder = tempfile::tempdir().unwrap();
        made.at(&folder.path().join("Kikimimi.app"));
        self.publish_folder(folder.path(), promised)
    }

    pub fn publish_folder(&self, folder: &Path, promised: &str) -> Release {
        let packed = tempfile::tempdir().unwrap();
        let archive = packed.path().join("archive");
        let mut names: Vec<_> = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        names.sort();
        let mut tar = Command::new("tar");
        assert!(tar.arg("-cf").arg(&archive).arg("-C").arg(folder).args(names).status().unwrap().success());
        let bytes = fs::read(archive).unwrap();
        let release = Release {
            version: version(promised),
            file: format!("Kikimimi-{promised}.zip"),
            bytes: bytes.len() as u64,
            sha256: Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect(),
        };
        self.server.has(&address(&release), &bytes);
        self.server.has("/latest/download/latest.json", serde_json::to_string(&release).unwrap().as_bytes());
        release
    }

    /// The names of all that is on its way.
    pub fn here(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.home).into_iter().flatten();
        let mut names: Vec<_> = entries.map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    /// What was asked of `open`, without the path of the app.
    pub fn opened(&self) -> Vec<String> {
        let opened = fs::read_to_string(self.tools().join("opened")).unwrap_or_default();
        opened.lines().map(|line| line.replace(&*self.app_folder().to_string_lossy(), "the app")).collect()
    }

    /// The next times that something is to be opened, it is not.
    pub fn refuses_to_open(&self, times: usize) {
        (0..times).for_each(|n| fs::write(self.tools().join(format!("refusal-{n}")), "").unwrap());
    }

    /// The group of processes that whoever opened the last one is in.
    pub fn group_of_the_helper(&self) -> i32 {
        fs::read_to_string(self.tools().join("group")).unwrap().trim().parse().unwrap()
    }

    pub fn end_the_app(&self) {
        if let Some(mut app) = self.running.lock().unwrap().take() {
            let _ = app.kill();
            let _ = app.wait();
        }
    }

    pub fn has_the_app_ended(&self) -> bool {
        self.running.lock().unwrap().as_mut().is_none_or(|app| app.try_wait().unwrap().is_some())
    }

    /// Waits for something that others do.
    pub fn until(&self, what: &str, is_so: impl Fn() -> bool) {
        let began = Instant::now();
        while !is_so() {
            let log = || fs::read_to_string(self.home.join("log")).unwrap_or_default();
            assert!(began.elapsed() < Duration::from_secs(40), "{what}: {:?} {}", self.here(), log());
            thread::sleep(Duration::from_millis(20));
        }
    }
}

pub fn address(release: &Release) -> String {
    format!("/download/v{}/{}", release.version, release.file)
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.end_the_app();
    }
}

impl Computer for Bench {
    fn app(&self) -> Arc<dyn Updates> {
        let before = self.opened().len();
        if self.home.join("update").exists() && self.home.join("helper.sh").exists() {
            self.end_the_app();
            self.until("something opens", || self.opened().len() > before);
            if *self.does_the_next_open.lock().unwrap() {
                self.updates().has_opened();
                self.until("the helper is done", || !self.home.join("helper.sh").exists());
            } else {
                self.until("the old one opens", || self.opened().len() > before + 1);
            }
        }
        Arc::new(self.updates())
    }

    fn release(&self, name: &str, does_it_open: bool) -> Release {
        *self.does_the_next_open.lock().unwrap() = does_it_open;
        self.publish(self.made(name), name)
    }
}
