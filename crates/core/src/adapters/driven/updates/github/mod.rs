//! The app's releases on GitHub, and this app in its folder on the disk. What is on its way lies in a folder of the app's
//! own:
//!
//! ```text
//! Kikimimi-0.3.0.zip.partial   on its way. A download that was cut goes on from its end.
//! Kikimimi-0.3.0.zip           all of it, and the right one
//! new/Kikimimi.app             out of the archive, looked at and signed
//! before/Kikimimi.app          the one that was in place, until the new one has opened
//! helper.sh, opened            who opens the new one, and what that one waits for
//! scene                        how the app was when it closed for the new one
//! update, fell-back            which version was put in place last, and which one did not start
//! ```

mod bundle;
mod download;
mod place;
mod swap;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::domain::update::{Came, Fault, May, Release, Scene, Version};
use crate::ports::driven::updates::{UpdateError, Updates};

/// Where the releases are. It is fixed when the app is built: whoever could change it later could put any program here.
const RELEASES: &str = match option_env!("KIKIMIMI_RELEASES") {
    Some(address) => address,
    None => "https://github.com/imgabrieldev/kikimimi/releases",
};
/// Where the user lets an app change what is in Applications.
const LEAVE: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_AppBundles";
/// Says to an app that it was without its window when it closed, and opens that way again.
pub const OUT_OF_SIGHT: &str = "--out-of-sight";
/// The same of one whose window was there while the keyboard was another app's.
pub const BEHIND: &str = "--behind";
const BUNDLE: &str = "Kikimimi.app";

const UPDATE: &str = "update";
const OPENED: &str = "opened";
const FELL_BACK: &str = "fell-back";
const SCENE: &str = "scene";

/// What this needs of the system. A test has something else in its place.
#[derive(Debug, Clone)]
pub struct Tools {
    pub ditto: PathBuf,
    pub codesign: PathBuf,
    /// Runs the script that signs.
    pub bash: PathBuf,
    pub open: PathBuf,
    pub pgrep: PathBuf,
    /// Gives two folders each other's place, in one step or not at all.
    pub swap: fn(&Path, &Path) -> io::Result<()>,
}

impl Default for Tools {
    /// ⚠️ With their whole paths: an app that is not opened from a terminal finds little by name, and whoever can put a
    /// program before these in a `PATH` must gain nothing from it.
    fn default() -> Self {
        Self {
            ditto: "/usr/bin/ditto".into(),
            codesign: "/usr/bin/codesign".into(),
            bash: "/bin/bash".into(),
            open: "/usr/bin/open".into(),
            pgrep: "/usr/bin/pgrep".into(),
            swap: swap::swap,
        }
    }
}

pub struct GithubUpdates {
    pub releases: String,
    /// This app, as it lies in the folder of the programs. `None` when it runs from anywhere else.
    pub app: Option<PathBuf>,
    /// The folder of what is on its way.
    pub home: PathBuf,
    pub tools: Tools,
    /// How long a server may say nothing.
    pub silence: Duration,
    /// The one that ends for the new one to open.
    pub process: u32,
    /// How long the old app has to end, and then the new one to open.
    pub patience: Duration,
}

impl GithubUpdates {
    /// For the program that runs.
    pub fn new(home: impl Into<PathBuf>) -> Self {
        Self {
            releases: RELEASES.into(),
            app: std::env::current_exe().ok().and_then(|program| bundle::around(&program)),
            home: home.into(),
            tools: Tools::default(),
            silence: Duration::from_secs(30),
            process: std::process::id(),
            patience: Duration::from_secs(60),
        }
    }

    fn new_one(&self) -> PathBuf {
        self.home.join("new").join(BUNDLE)
    }

    fn app(&self) -> Result<&Path, Fault> {
        self.app.as_deref().ok_or_else(|| other("this is no installed app"))
    }

    fn noted(&self, name: &str) -> Option<Version> {
        fs::read_to_string(self.home.join(name)).ok().and_then(|text| Version::parse(text.trim()))
    }

    fn note(&self, name: &str, version: Version) -> io::Result<()> {
        fs::create_dir_all(&self.home)?;
        fs::write(self.home.join(name), version.to_string())
    }
}

impl Updates for GithubUpdates {
    fn mine(&self) -> Version {
        let of_the_bundle = self.app.as_deref().and_then(bundle::version_of);
        of_the_bundle.or_else(|| Version::parse(env!("CARGO_PKG_VERSION"))).expect("the app has a version")
    }

    fn may(&self) -> May {
        match self.app.as_deref() {
            None => May::Nothing,
            Some(app) if bundle::can_be_replaced(app) => May::Replace,
            Some(_) => May::Tell,
        }
    }

    fn newest(&self) -> Result<Option<Release>, Fault> {
        download::newest(&self.releases, self.silence)
    }

    fn page_of(&self, version: Version) -> String {
        format!("{}/tag/v{version}", self.releases)
    }

    fn fetch(&self, release: &Release, go_on: &dyn Fn(u32) -> bool) -> Result<(), UpdateError> {
        download::fetch(self, release, go_on)?;
        self.make_ready(release).map_err(UpdateError::Failed)
    }

    fn put_in_place(&self, release: &Release, scene: &Scene) -> Result<(), Fault> {
        place::put_in_place(self, release, scene)
    }

    fn take_scene(&self) -> Option<Scene> {
        let path = self.home.join(SCENE);
        let scene = fs::read(&path).ok()?;
        let _ = fs::remove_file(path);
        serde_json::from_slice(&scene).ok()
    }

    fn has_opened(&self) {
        // Whoever waits for this is told by it, and else it is of no use.
        if self.noted(UPDATE) == Some(self.mine()) {
            let _ = self.note(OPENED, self.mine());
        }
    }

    fn came_of_the_last(&self) -> Option<Came> {
        let version = self.noted(UPDATE)?;
        if version == self.mine() {
            Some(Came::Updated { version })
        } else {
            (self.fell_back() == Some(version)).then_some(Came::FellBack { version })
        }
    }

    fn forget_the_last(&self) {
        let _ = fs::remove_file(self.home.join(UPDATE));
    }

    fn fell_back(&self) -> Option<Version> {
        self.noted(FELL_BACK)
    }

    fn ask_for_leave(&self) {
        let _ = Command::new(&self.tools.open).arg(LEAVE).spawn();
    }
}

fn other(said: &str) -> Fault {
    Fault::Other { said: said.chars().take(200).collect() }
}

/// Why something did not work on the disk.
fn broken(error: io::Error) -> Fault {
    match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Fault::DiskFull,
        _ => other(&error.to_string()),
    }
}

/// Runs a program to its end. What it writes for whoever reads it, or why it did not do what it was asked for.
fn run(command: &mut Command) -> Result<String, Fault> {
    let ran = command.stdin(std::process::Stdio::null()).output().map_err(broken)?;
    if ran.status.success() {
        return Ok(String::from_utf8_lossy(&ran.stdout).into_owned());
    }
    let said = String::from_utf8_lossy(&ran.stderr);
    if said.contains("No space left on device") {
        return Err(Fault::DiskFull);
    }
    let name = Path::new(command.get_program()).file_name().unwrap_or_default().to_string_lossy().into_owned();
    let last = said.lines().rev().find(|line| !line.trim().is_empty());
    Err(other(&format!("{name}: {}", last.unwrap_or("it ended without a word"))))
}
