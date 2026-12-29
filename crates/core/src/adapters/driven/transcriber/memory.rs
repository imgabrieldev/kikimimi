use std::sync::{Mutex, MutexGuard};

use crate::domain::outbox::Trouble;
use crate::domain::recording::Recording;
use crate::domain::speech::Speech;
use crate::ports::driven::transcriber::{Transcriber, TranscriberError};

/// Hears in every recording what it was told to.
#[derive(Default)]
pub struct MemoryTranscriber(Mutex<Hearing>);

#[derive(Default)]
struct Hearing {
    missing: u64,
    speech: Speech,
    /// What the next work meets. After it everything works again.
    trouble: Option<Trouble>,
}

impl MemoryTranscriber {
    pub fn hearing(speech: Speech) -> Self {
        Self(Mutex::new(Hearing { speech, ..Hearing::default() }))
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
    fn missing(&self) -> u64 {
        self.hearing_now().missing
    }

    fn fetch(&self, go_on: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError> {
        self.work(go_on)?;
        self.hearing_now().missing = 0;
        Ok(())
    }

    fn words(&self, _recording: &Recording, go_on: &dyn Fn(u32) -> bool) -> Result<Speech, TranscriberError> {
        self.work(go_on)?;
        Ok(self.hearing_now().speech.clone())
    }
}
