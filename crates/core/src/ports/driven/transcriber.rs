use crate::domain::outbox::Trouble;
use crate::domain::recording::Recording;
use crate::domain::speech::Speech;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscriberError {
    Failed(Trouble),
    /// The caller stopped it.
    Stopped,
}

/// Writes down what is said in a recording, on this computer alone. What it needs for that is large, and comes over the
/// network once.
pub trait Transcriber: Send + Sync {
    /// How many bytes of what it needs are not here yet. Without them it writes nothing down.
    fn missing(&self) -> u64;
    /// Fetches them, and goes on from where it was when it was stopped before. `go_on` hears how much is here, in
    /// hundredths, and its `false` ends the work.
    fn fetch(&self, go_on: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError>;
    /// Every word of a recording that is over, by its sides. `go_on` hears how much is done, as above, and the work goes on
    /// when it answers.
    fn words(&self, recording: &Recording, go_on: &dyn Fn(u32) -> bool) -> Result<Speech, TranscriberError>;
}
