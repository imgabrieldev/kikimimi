//! How a recording is listened to, whoever writes down what is heard in it. That is a program, the engine, which gets
//! one piece of sound after another and answers each with its words:
//!
//! ```text
//! sound.mp4 ─ ffmpeg ─┬─ the others ─┬─ pieces with speech in them ─ the engine ─ words, each at its time
//!                     └─ the user ───┘
//! ```

use std::cell::Cell;
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::process::{held_up, Engine};
use super::sound::{self, Sound};
use crate::adapters::driven::ffmpeg::Tools;
use crate::adapters::driven::storage_error;
use crate::domain::feed::TrackMedia;
use crate::domain::huddle::Side;
use crate::domain::outbox::Trouble;
use crate::domain::recording::{Recording, Track};
use crate::domain::speech::{Speech, Word};
use crate::domain::video::Stretch;
use crate::domain::OffsetMs;
use crate::ports::driven::transcriber::TranscriberError;

/// What an engine answers for a piece, on one line.
#[derive(Serialize, Deserialize)]
pub(super) struct Answer {
    /// Their times are from where the piece begins.
    pub(super) words: Vec<Word>,
}

pub(super) struct Listener<'a> {
    /// Where the recordings are.
    pub(super) recordings: &'a Path,
    /// The sound goes by way of a file on the disk of this folder.
    pub(super) home: &'a Path,
    /// The program that is the engine, and what it is started with.
    pub(super) engine: &'a [OsString],
    /// How long it may take for a piece.
    pub(super) patience: Duration,
    /// How long it may have nothing to do.
    pub(super) idle: Duration,
}

impl Listener<'_> {
    pub(super) fn words(&self, recording: &Recording, go_on: &dyn Fn(u32) -> bool) -> Result<Speech, TranscriberError> {
        let progress = Progress::new(go_on);
        let tracks: Vec<_> = recording.tracks.iter().filter(|track| track.media == TrackMedia::Sound).collect();
        let sounds = match &tracks[..] {
            [] => Vec::new(),
            tracks => self.sounds(&self.recordings.join(recording.id.as_str()), tracks, &progress)?,
        };
        self.listen(&sounds, &progress)
    }

    /// Both sides of every track.
    fn sounds(&self, folder: &Path, tracks: &[&Track], progress: &Progress) -> Result<Vec<Sound>, TranscriberError> {
        let tools = Tools::find().ok_or(TranscriberError::Failed(Trouble::NoTool))?;
        let mut sounds = Vec::new();
        for track in tracks {
            sounds.extend(sound::sides(&tools, folder, track, self.home, progress)?);
        }
        Ok(sounds)
    }

    fn listen(&self, sounds: &[Sound], progress: &Progress) -> Result<Speech, TranscriberError> {
        let mut speech = Speech::default();
        let all: OffsetMs = sounds.iter().flat_map(|sound| &sound.pieces).map(Stretch::length).sum();
        progress.tell(0, all as u64)?;
        let (mut engine, mut done) = (None, 0);
        for sound in sounds {
            let words = match sound.side {
                Side::Others => &mut speech.others,
                Side::User => &mut speech.user,
            };
            for &piece in &sound.pieces {
                let samples = sound.read(piece).map_err(broken)?;
                let heard = self.hear(&mut engine, samples).map_err(TranscriberError::Failed)?;
                words.extend(heard.into_iter().map(|word| in_the_recording(word, piece, sound.offset)));
                done += piece.length();
                held_up(&mut engine, self.idle, || progress.tell(done as u64, all as u64))?;
            }
            // Two tracks of a side may overlap a little.
            words.sort_by_key(|word| word.start);
        }
        Ok(speech)
    }

    /// The words in a piece. The engine is started when there is none.
    fn hear(&self, engine: &mut Option<Engine>, samples: Vec<u8>) -> Result<Vec<Word>, Trouble> {
        let engine = match engine {
            Some(engine) => engine,
            none => none.insert(Engine::start(self.engine, self.patience)?),
        };
        engine.words(samples)
    }
}

/// Tells how much of a work is done, and asks whether it is still wanted.
pub(super) struct Progress<'a> {
    go_on: &'a dyn Fn(u32) -> bool,
    told: Cell<u32>,
}

impl<'a> Progress<'a> {
    pub(super) fn new(go_on: &'a dyn Fn(u32) -> bool) -> Self {
        Self { go_on, told: Cell::new(0) }
    }

    pub(super) fn tell(&self, done: u64, all: u64) -> Result<(), TranscriberError> {
        // A file fetched from its beginning again is less than there was, and whoever waits need not see that.
        let share = share(done, all).max(self.told.get());
        self.told.set(share);
        if (self.go_on)(share) {
            Ok(())
        } else {
            Err(TranscriberError::Stopped)
        }
    }
}

/// In hundredths.
fn share(done: u64, all: u64) -> u32 {
    (done.min(all) * 100 / all.max(1)) as u32
}

/// The last word of a piece may seem to go on after its end: an engine counts in steps.
fn in_the_recording(word: Word, piece: Stretch, offset: OffsetMs) -> Word {
    let at = |ms: OffsetMs| offset + piece.from + ms.clamp(0, piece.length());
    Word { start: at(word.start), end: at(word.end), text: word.text }
}

pub(super) fn broken(error: io::Error) -> TranscriberError {
    TranscriberError::Failed(storage_error(error).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_is_in_hundredths_and_never_more_than_all_of_it() {
        assert_eq!([share(0, 7), share(1, 3), share(6, 7), share(7, 7), share(9, 7)], [0, 33, 85, 100, 100]);
        assert_eq!(share(0, 0), 0, "nothing to do is no reason to fail");
    }

    #[test]
    fn who_waits_never_hears_less_than_before() {
        let heard = Cell::new(0);
        let go_on = |share| {
            heard.set(share);
            share < 90
        };
        let progress = Progress::new(&go_on);
        let told = |done| {
            let went_on = progress.tell(done, 100);
            (heard.get(), went_on)
        };
        assert_eq!(told(60), (60, Ok(())));
        assert_eq!(told(10), (60, Ok(())));
        assert_eq!(told(90), (90, Err(TranscriberError::Stopped)));
    }

    #[test]
    fn a_word_has_its_place_in_the_recording_and_ends_with_its_piece() {
        let word = |start, end| Word { start, end, text: "sim".into() };
        let piece = Stretch { from: 9_000, to: 10_000 };
        assert_eq!(in_the_recording(word(160, 400), piece, 100), word(9_260, 9_500));
        assert_eq!(in_the_recording(word(880, 1_120), piece, 100), word(9_980, 10_100));
    }
}
