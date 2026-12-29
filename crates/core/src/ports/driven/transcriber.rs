use crate::domain::outbox::Trouble;
use crate::domain::recording::Recording;
use crate::domain::speech::Speech;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscriberError {
    Failed(Trouble),
    /// The caller stopped it.
    Stopped,
}

/// Whether a transcriber can begin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readiness {
    Ready,
    /// Something has to come over the network first, once: so many bytes of it, when anybody knows how many.
    Lacks(Option<u64>),
    /// It never will, as things are.
    Cannot(Obstacle),
}

/// Why something cannot listen here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Obstacle {
    /// It came with a newer system than this one.
    System,
    /// This computer has none, however new its system is, or this build of the app was made without it.
    Computer,
    /// It does not know the language.
    Language,
}

/// Writes down what is said in a recording, on this computer alone. What it needs for that is large, and comes over the
/// network once. `spoken` is the language, as Meet writes it: `pt-BR`. One that hears by itself which it is does not look at
/// it.
pub trait Transcriber: Send + Sync {
    /// Asked often, and by whoever draws a screen. It looks no further than this computer. Only the first answer for a
    /// language may take a moment, where macOS has to be asked for it.
    fn readiness(&self, spoken: &str) -> Readiness;
    /// Fetches what it lacks, and goes on from where it was when it was stopped before. `go_on` hears how much is here, in
    /// hundredths, and its `false` ends the work.
    fn fetch(&self, spoken: &str, go_on: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError>;
    /// Every word of a recording that is over, by its sides. `go_on` hears how much is done, as above, and the work goes on
    /// when it answers.
    fn words(
        &self,
        recording: &Recording,
        spoken: &str,
        go_on: &dyn Fn(u32) -> bool,
    ) -> Result<Speech, TranscriberError>;
}
