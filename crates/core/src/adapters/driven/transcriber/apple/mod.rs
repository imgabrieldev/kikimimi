//! The recogniser that macOS has since version 26, on computers with a processor of Apple's. Only Swift can ask it for
//! anything, so a small program does (`speech.swift`). It lies beside the app's own, and is started anew for each of
//! these:
//!
//! | with | what it says |
//! |---|---|
//! | `about <language>` | one word: `ready`, `lacks`, `system`, `computer` or `language` |
//! | `fetch <language>` | how much is here, in hundredths, a line each time that it is more |
//! | `words <language>` | the words of each piece of sound that it gets, as every engine does |
//!
//! What a language needs comes from Apple. macOS keeps it for every app on the computer, and may throw it away again.
//! `words` gets it back then before it listens.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use super::listening::{Listener, Progress};
use super::process::Program;
use crate::adapters::driven::ffmpeg::other;
use crate::domain::outbox::Trouble;
use crate::domain::recording::Recording;
use crate::domain::speech::Speech;
use crate::ports::driven::transcriber::{Obstacle, Readiness, Transcriber, TranscriberError};

/// The program's name.
const HELPER: &str = "kikimimi-speech";
/// What it ends with when there was no network, and when there was no room.
const OFFLINE: i32 = 3;
const DISK_FULL: i32 = 4;
/// How often it is asked what it can, when it says nothing that can be understood.
const TRIES: usize = 2;
const LOOK_AGAIN: Duration = Duration::from_millis(100);

pub struct Apple {
    pub recordings: PathBuf,
    /// The sound goes by way of a file on the disk of this folder.
    pub home: PathBuf,
    /// The program, and what it is started with before all else.
    pub helper: Vec<OsString>,
    /// How long everybody who wants to know what it can waits for the first answer. After that it is something to fetch,
    /// and whoever fetches it waits until it is said.
    pub hesitation: Duration,
    /// How long it may take to say it. The first time macOS may have to look around for that.
    pub search: Duration,
    /// How long it is believed that it cannot do anything, when it said nothing that can be understood.
    pub distrust: Duration,
    /// How long the fetching may get no further. macOS does not always say how much of it is here.
    pub silence: Duration,
    /// How long it may take for a piece. The first one waits for what macOS threw away.
    pub patience: Duration,
    /// How long it may have nothing to do.
    pub idle: Duration,
    known: Arc<Known>,
}

/// What it said of each language.
#[derive(Default)]
struct Known {
    asked: Mutex<BTreeMap<String, Asked>>,
    is_said: Condvar,
}

struct Asked {
    at: Instant,
    said: Option<Said>,
}

#[derive(Clone, Copy)]
struct Said {
    readiness: Readiness,
    /// Without one it holds until something is fetched or goes wrong.
    until: Option<Instant>,
}

impl Known {
    fn asked(&self) -> MutexGuard<'_, BTreeMap<String, Asked>> {
        self.asked.lock().expect("what is known's lock")
    }
}

impl Apple {
    pub fn new(recordings: impl Into<PathBuf>, home: impl Into<PathBuf>) -> Self {
        let program = std::env::current_exe().unwrap_or_default();
        Self {
            recordings: recordings.into(),
            home: home.into(),
            helper: vec![program.with_file_name(HELPER).into()],
            hesitation: Duration::from_secs(1),
            search: Duration::from_secs(30),
            distrust: Duration::from_secs(10 * 60),
            silence: Duration::from_secs(30 * 60),
            patience: Duration::from_secs(10 * 60),
            idle: Duration::from_secs(30),
            known: Arc::default(),
        }
    }

    fn command(&self, what: &str, spoken: &str) -> Vec<OsString> {
        self.helper.iter().cloned().chain([what.into(), spoken.into()]).collect()
    }

    /// Asks it about a language, on a thread of its own. What it said before does not count any more.
    fn ask(&self, asked: &mut BTreeMap<String, Asked>, spoken: &str) {
        let at = Instant::now();
        asked.insert(spoken.into(), Asked { at, said: None });
        let (known, command) = (self.known.clone(), self.command("about", spoken));
        let (spoken, search, distrust) = (spoken.to_string(), self.search, self.distrust);
        thread::spawn(move || {
            let said = (0..TRIES).find_map(|_| about(&command, search));
            // Where it cannot even be started this computer has none.
            let readiness = said.unwrap_or(Readiness::Cannot(Obstacle::Computer));
            let until = said.is_none().then(|| Instant::now() + distrust);
            // Somebody may have asked again meanwhile, and that answer is on its way.
            if let Some(asked) = known.asked().get_mut(&spoken).filter(|asked| asked.at == at) {
                asked.said = Some(Said { readiness, until });
            }
            known.is_said.notify_all();
        });
    }

    fn ask_again(&self, spoken: &str) {
        self.ask(&mut self.known.asked(), spoken);
    }

    /// What it says of a language. `None` when nobody knows yet, so long after it was asked.
    fn said(&self, spoken: &str, patience: Duration) -> Option<Readiness> {
        let mut asked = self.known.asked();
        let is_over = |said: Said| said.until.is_some_and(|until| Instant::now() >= until);
        if asked.get(spoken).is_none_or(|asked| asked.said.is_some_and(is_over)) {
            self.ask(&mut asked, spoken);
        }
        let patience = patience.saturating_sub(asked[spoken].at.elapsed());
        let is_open = |asked: &mut BTreeMap<String, Asked>| asked[spoken].said.is_none();
        let (asked, _) = self.known.is_said.wait_timeout_while(asked, patience, is_open).expect("what is known's lock");
        asked[spoken].said.map(|said| said.readiness)
    }

    /// Waits until it has said what it can.
    fn wait(&self, spoken: &str, progress: &Progress) -> Result<Readiness, TranscriberError> {
        loop {
            progress.tell(0, 0)?;
            if let Some(said) = self.said(spoken, LOOK_AGAIN) {
                return Ok(said);
            }
            thread::sleep(LOOK_AGAIN);
        }
    }

    /// Waits until all of it is here.
    fn follow(&self, program: &mut Program, progress: &Progress) -> Result<(), TranscriberError> {
        let (mut here, mut since) = (0, Instant::now());
        loop {
            progress.tell(here, 100)?;
            match program.answers.recv_timeout(LOOK_AGAIN) {
                Ok(line) => {
                    if let Some(more) = line.parse().ok().filter(|share| *share > here) {
                        (here, since) = (more, Instant::now());
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if since.elapsed() >= self.silence {
                return Err(TranscriberError::Failed(program.gave_up("macOS did not get any further with it")));
            }
        }
        Err(TranscriberError::Failed(match program.code() {
            Some(0) => return Ok(()),
            Some(OFFLINE) => Trouble::Offline,
            Some(DISK_FULL) => Trouble::DiskFull,
            _ => program.ended(),
        }))
    }
}

/// What the program says of a language. `None` when that cannot be understood.
fn about(command: &[OsString], search: Duration) -> Option<Readiness> {
    let program = Program::start(command, Stdio::null()).ok()?;
    match program.answers.recv_timeout(search).ok()?.as_str() {
        "ready" => Some(Readiness::Ready),
        "lacks" => Some(Readiness::Lacks(None)),
        "system" => Some(Readiness::Cannot(Obstacle::System)),
        "computer" => Some(Readiness::Cannot(Obstacle::Computer)),
        "language" => Some(Readiness::Cannot(Obstacle::Language)),
        _ => None,
    }
}

impl Transcriber for Apple {
    fn readiness(&self, spoken: &str) -> Readiness {
        self.said(spoken, self.hesitation).unwrap_or(Readiness::Lacks(None))
    }

    fn fetch(&self, spoken: &str, go_on: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError> {
        let progress = Progress::new(go_on);
        // Nothing is missing where it can never listen.
        if !matches!(self.wait(spoken, &progress)?, Readiness::Lacks(_)) {
            return Ok(());
        }
        let command = self.command("fetch", spoken);
        let mut program = Program::start(&command, Stdio::null()).map_err(TranscriberError::Failed)?;
        let done = self.follow(&mut program, &progress);
        self.ask_again(spoken);
        done?;
        match self.wait(spoken, &progress)? {
            Readiness::Ready => Ok(()),
            _ => Err(TranscriberError::Failed(other("speech: macOS fetched the language and does not have it"))),
        }
    }

    fn words(
        &self,
        recording: &Recording,
        spoken: &str,
        go_on: &dyn Fn(u32) -> bool,
    ) -> Result<Speech, TranscriberError> {
        let Self { recordings, home, patience, idle, .. } = self;
        let engine = &self.command("words", spoken);
        let listener = Listener { recordings, home, engine, patience: *patience, idle: *idle };
        let heard = listener.words(recording, go_on);
        if matches!(heard, Err(TranscriberError::Failed(_))) {
            // It may lack something that was here before.
            self.ask_again(spoken);
        }
        heard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_says_what_is_understood_here() {
        let program = include_str!("speech.swift");
        for its in [format!("let offline: Int32 = {OFFLINE}\n"), format!("let diskFull: Int32 = {DISK_FULL}\n")] {
            assert!(program.contains(&its), "{its}");
        }
        for word in ["ready", "lacks", "system", "computer", "language"] {
            assert!(program.contains(&format!("return \"{word}\"")), "{word}");
        }
    }
}
