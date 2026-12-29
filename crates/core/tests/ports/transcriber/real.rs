//! With the model itself. That is 670 MB, which no test fetches, so this runs only for whoever asks for it:
//!
//! ```text
//! SPEECH_HOME=<what `fetch` brings> SPEECH_SENTENCES=<sentences that somebody read out, and their words> \
//!     cargo test -p recorder-core --test ports -- --ignored transcriber
//! ```

use std::fs;
use std::path::PathBuf;

use recorder_core::adapters::driven::transcriber::parakeet::Parakeet;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::recording::Recording;
use recorder_core::domain::speech::{Speech, Word};
use recorder_core::ports::driven::transcriber::Transcriber;

use super::missing;
use crate::video_maker::ffmpeg;
use crate::{track, START};

/// The model hears the first word after a silence begin some steps early, and the last one before it end as late.
const NEAR_MS: i64 = 500;

fn folder(variable: &str) -> PathBuf {
    std::env::var_os(variable).unwrap_or_else(|| panic!("{variable} is not set")).into()
}

struct Sentence {
    sound: String,
    words: Vec<String>,
    /// When it is spoken in its file.
    from: i64,
    to: i64,
}

impl Sentence {
    fn read(name: &str) -> Self {
        let [sound, text] = ["wav", "txt"].map(|kind| folder("SPEECH_SENTENCES").join(format!("{name}.{kind}")));
        let sound = sound.into_os_string().into_string().unwrap();
        let samples = ffmpeg(&["-i", &sound, "-f", "s16le", "-ar", "16000", "-ac", "1", "-"]);
        let loud = |two: &[u8]| i64::from(i16::from_le_bytes([two[0], two[1]]).unsigned_abs());
        let steps: Vec<i64> = samples.chunks(640).map(|step| step.chunks(2).map(loud).sum()).collect();
        let is_spoken = |step: &i64| *step * 20 > *steps.iter().max().unwrap();
        let from = steps.iter().position(is_spoken).unwrap() as i64 * 20;
        let to = (steps.iter().rposition(is_spoken).unwrap() as i64 + 1) * 20;
        Self { sound, words: spelled(&fs::read_to_string(text).unwrap()), from, to }
    }

    /// Whether this is it, in a recording where its file begins `at` this moment.
    fn assert_is(&self, heard: &[Word], at: i64) {
        let text = heard.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ");
        println!("{text}");
        let (same, words) = (in_both(&self.words, &spelled(&text)), self.words.len());
        assert!(same * 10 >= words * 9 && heard.len() <= words + 2, "{same} of {words}: {text}");
        let (from, to) = (heard[0].start - at, heard[heard.len() - 1].end - at);
        println!("{from} to {to} ms, and it is spoken from {} to {} ms", self.from, self.to);
        assert!((from - self.from).abs() <= NEAR_MS && (to - self.to).abs() <= NEAR_MS);
        assert!(heard.windows(2).all(|two| two[0].start <= two[1].start), "{heard:?}");
        // Whoever reads aloud goes from one word to the next without a pause.
        let lasting = heard.windows(2).filter(|two| two[0].end == two[1].start).count();
        assert!(lasting * 2 > heard.len(), "{lasting} of {} last until the next: {heard:?}", heard.len());
    }
}

fn spelled(text: &str) -> Vec<String> {
    let words = text.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect()
}

/// How many words are in both, one after the other.
fn in_both(one: &[String], other: &[String]) -> usize {
    let mut most = vec![0; other.len() + 1];
    for word in one {
        let mut before = 0;
        for (i, same) in other.iter().enumerate() {
            let here = most[i + 1];
            most[i + 1] = if word == same { before + 1 } else { here.max(most[i]) };
            before = here;
        }
    }
    most[other.len()]
}

/// What the model hears in the sound that `ffmpeg` makes of this.
fn heard(from: &[&str]) -> Speech {
    let dir = tempfile::tempdir().unwrap();
    let home = folder("SPEECH_HOME");
    let mut parakeet = Parakeet::new(dir.path(), &home);
    // It starts itself once more, and here that is a test.
    parakeet.engine[0] = env!("CARGO_BIN_EXE_recorder").into();
    assert_eq!(missing(&parakeet), 0, "in {}", home.display());

    let mut recording = Recording::begin(MeetingCode::huddle(), String::new(), START);
    recording.tracks.push(track("sound"));
    let sound = dir.path().join(recording.id.as_str()).join("sound.mp4");
    fs::create_dir(sound.parent().unwrap()).unwrap();
    ffmpeg(&[from, &["-ar", "48000", "-c:a", "aac", sound.to_str().unwrap()]].concat());
    parakeet.words(&recording, "pt-BR", &|_| true).unwrap()
}

#[test]
#[ignore = "needs the model, and sentences that somebody read out"]
fn a_sentence_on_each_side_is_written_down_there_and_at_its_time() {
    let (others, own) = (Sentence::read("pt-05"), Sentence::read("pt-22"));
    // The user speaks while the others still do.
    let sides =
        "[0]adelay=2000,apad[left];[1]adelay=6000,apad[right];[left][right]join=channel_layout=stereo,atrim=end=20";
    let speech = heard(&["-i", &others.sound, "-i", &own.sound, "-filter_complex", sides]);
    others.assert_is(&speech.others, 2000);
    own.assert_is(&speech.user, 6000);
}

#[test]
#[ignore = "needs the model"]
fn who_only_breathes_says_nothing() {
    // One every five seconds. The model makes a `Yeah.` of nearly each of them.
    let breaths = "aevalsrc='0.02*(2*random(0)-1)*sin(PI*min(mod(t,5)/0.3,1))|0':s=48000:d=30";
    assert_eq!(heard(&["-f", "lavfi", "-i", breaths]), Speech::default());
}
