//! NVIDIA's Parakeet, a model that writes down speech on this computer.
//!
//! Its engine is this same program, started once more. It needs more than a gigabyte while it works and gives all of it
//! back when it ends, and a fault in it takes nobody with it.

mod engine;
mod files;

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

pub use engine::serve;
pub use files::Need;

use super::listening::{Listener, Progress};
use crate::domain::recording::Recording;
use crate::domain::speech::Speech;
use crate::ports::driven::transcriber::{Obstacle, Readiness, Transcriber, TranscriberError};

/// What makes the program the engine when it is started with it and a folder.
pub const COMMAND: &str = "speech";

pub struct Parakeet {
    pub recordings: PathBuf,
    /// Has the model and the library that runs it.
    pub home: PathBuf,
    pub needs: Vec<Need>,
    /// The program that is the engine, and what it is started with.
    pub engine: Vec<OsString>,
    /// How long a connection may give nothing.
    pub silence: Duration,
    /// How long the engine may take for a piece. The first one waits until the model is loaded.
    pub patience: Duration,
    /// How long the engine may have nothing to do. A call can hold up the work for an hour, and needs the memory.
    pub idle: Duration,
}

impl Parakeet {
    pub fn new(recordings: impl Into<PathBuf>, home: impl Into<PathBuf>) -> Self {
        let home = home.into();
        let program = std::env::current_exe().unwrap_or_default();
        Self {
            recordings: recordings.into(),
            needs: files::needs(),
            engine: vec![program.into(), COMMAND.into(), home.clone().into()],
            silence: Duration::from_secs(30),
            patience: Duration::from_secs(5 * 60),
            idle: Duration::from_secs(30),
            home,
        }
    }
}

impl Transcriber for Parakeet {
    fn readiness(&self, _spoken: &str) -> Readiness {
        if self.needs.is_empty() {
            return Readiness::Cannot(Obstacle::Computer);
        }
        match files::missing(&self.needs, &self.home) {
            0 => Readiness::Ready,
            bytes => Readiness::Lacks(Some(bytes)),
        }
    }

    fn fetch(&self, _spoken: &str, go_on: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError> {
        files::fetch(&self.needs, &self.home, self.silence, &Progress::new(go_on))
    }

    fn words(
        &self,
        recording: &Recording,
        _spoken: &str,
        go_on: &dyn Fn(u32) -> bool,
    ) -> Result<Speech, TranscriberError> {
        let Self { recordings, home, engine, patience, idle, .. } = self;
        Listener { recordings, home, engine, patience: *patience, idle: *idle }.words(recording, go_on)
    }
}
