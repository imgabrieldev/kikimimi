use std::sync::{Mutex, MutexGuard};

use crate::domain::outbox::Trouble;
use crate::domain::recording::Recording;
use crate::domain::speech::Speech;
use crate::ports::driven::transcriber::{Obstacle, Readiness, Transcriber, TranscriberError};

/// Hears in every recording what it was told to.
#[derive(Default)]
pub struct MemoryTranscriber(Mutex<Hearing>);

#[derive(Default)]
struct Hearing {
    missing: u64,
    obstacle: Option<Obstacle>,
    /// The language it was last asked for.
    spoken: String,
    speech: Speech,
    /// What the next work meets. After it everything works again.
    trouble: Option<Trouble>,
}

impl MemoryTranscriber {
    pub fn hearing(speech: Speech) -> Self {
        Self(Mutex::new(Hearing { speech, ..Hearing::default() }))
    }

    /// As macOS's own is on every other computer.
    pub fn that_cannot(why: Obstacle) -> Self {
        Self(Mutex::new(Hearing { obstacle: Some(why), ..Hearing::default() }))
    }

    fn hearing_now(&self) -> MutexGuard<'_, Hearing> {
        self.0.lock().expect("the hearing's lock")
    }

    pub fn hear(&self, speech: Speech) {
        self.hearing_now().speech = speech;
    }

    pub fn lack(&self, bytes: u64) {
        self.hearing_now().missing = bytes;
    }

    /// From now on it cannot listen, or can again.
    pub fn meet(&self, obstacle: Option<Obstacle>) {
        self.hearing_now().obstacle = obstacle;
    }

    pub fn spoken(&self) -> String {
        self.hearing_now().spoken.clone()
    }

    pub fn fail_next(&self, why: Trouble) {
        self.hearing_now().trouble = Some(why);
    }

    fn work(&self, go_on: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError> {
        // Asked without the lock: whoever hears of it may ask something back.
        if ![0, 50, 99].into_iter().all(go_on) {
            return Err(TranscriberError::Stopped);
        }
        self.hearing_now().trouble.take().map_or(Ok(()), |why| Err(TranscriberError::Failed(why)))
    }
}

impl Transcriber for MemoryTranscriber {
    fn readiness(&self, _spoken: &str) -> Readiness {
        match *self.hearing_now() {
            Hearing { obstacle: Some(why), .. } => Readiness::Cannot(why),
            Hearing { missing: 0, .. } => Readiness::Ready,
            Hearing { missing, .. } => Readiness::Lacks(Some(missing)),
        }
    }

    fn fetch(&self, _spoken: &str, go_on: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError> {
        self.work(go_on)?;
        self.hearing_now().missing = 0;
        Ok(())
    }

    fn words(
        &self,
        _recording: &Recording,
        spoken: &str,
        go_on: &dyn Fn(u32) -> bool,
    ) -> Result<Speech, TranscriberError> {
        self.work(go_on)?;
        let mut hearing = self.hearing_now();
        hearing.spoken = spoken.into();
        Ok(hearing.speech.clone())
    }
}
