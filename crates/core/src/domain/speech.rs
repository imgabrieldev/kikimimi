//! What was said in a sound, and which parts of it are worth listening to. A model hears best when it gets some seconds
//! at a time, whole sentences, and nothing but speech.

use serde::{Deserialize, Serialize};

use super::call::is_out_of_the_sound;
use super::feed::FeedEvent;
use super::settings::Scribe;
use super::transcript::Transcript;
use super::video::Stretch;
use super::OffsetMs;

/// What listens to a sound and writes down what is said in it, on this computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    /// macOS's own.
    Apple,
    /// A model that comes over the network. A log that does not say who it was is from when there was no other.
    #[default]
    Parakeet,
}

/// A word, and when it was said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    pub start: OffsetMs,
    pub end: OffsetMs,
    pub text: String,
}

/// Every word of a sound, each side in order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speech {
    pub others: Vec<Word>,
    pub user: Vec<Word>,
}

/// Who wrote down what the transcript of a recording says, by its log. `None` when it says nothing.
pub fn written_by(events: &[FeedEvent], transcript: &Transcript) -> Option<Scribe> {
    let engine = events.iter().rev().find_map(|event| match event {
        FeedEvent::Speech { by, .. } => Some(by),
        _ => None,
    });
    match engine {
        Some(Engine::Apple) if is_out_of_the_sound(events) => Some(Scribe::Apple),
        Some(Engine::Parakeet) if is_out_of_the_sound(events) => Some(Scribe::Parakeet),
        _ => (!transcript.lines.is_empty()).then_some(Scribe::Captions),
    }
}

/// How long the stretch is that a loudness is of.
pub const STEP_MS: OffsetMs = 20;
/// Loudness is what a sample is on average, of 32,768. A quiet room has some tens, and somebody who speaks softly not
/// much more. Rather too low: noise costs a little time, and a word that is taken for noise is lost.
const LEAST_LOUD: u32 = 20;
const SURELY_LOUD: u32 = 200;
/// How much louder than the quiet of the same sound speech is.
const OVER_THE_QUIET: u32 = 2;
/// Shorter than this it is a click.
const CLICK_MS: OffsetMs = 60;
/// People stop for this long between two words.
const BREATH_MS: OffsetMs = 600;
/// A word begins and ends softer than it is.
const EDGE_MS: OffsetMs = 300;
/// The longest piece. What a model needs to hear one grows faster than the piece does.
pub const LONGEST_MS: OffsetMs = 25_000;
/// Where a piece that has to be cut may be cut from.
const CUT_FROM_MS: OffsetMs = 12_000;
/// Two pieces with less than this between them are one, as long as it is not too long: what was said before helps.
const TOGETHER_MS: OffsetMs = 3_000;

/// The pieces of a sound that have speech in them, in order. `loudness` has one number for each step.
pub fn pieces(loudness: &[u16]) -> Vec<Stretch> {
    let limit = limit(loudness);
    let mut heard: Vec<Stretch> = Vec::new();
    for (i, _) in loudness.iter().enumerate().filter(|(_, loud)| u32::from(**loud) >= limit) {
        let (from, to) = (i as OffsetMs * STEP_MS, (i as OffsetMs + 1) * STEP_MS);
        match heard.last_mut() {
            Some(last) if from - last.to < BREATH_MS => last.to = to,
            _ => heard.push(Stretch { from, to }),
        }
    }
    let end = loudness.len() as OffsetMs * STEP_MS;
    let mut pieces: Vec<Stretch> = Vec::new();
    for stretch in heard.into_iter().filter(|stretch| stretch.length() >= CLICK_MS) {
        let whole = Stretch { from: (stretch.from - EDGE_MS).max(0), to: (stretch.to + EDGE_MS).min(end) };
        for piece in cut(whole, loudness) {
            match pieces.last_mut() {
                Some(last) if piece.from - last.to < TOGETHER_MS && piece.to - last.from <= LONGEST_MS => {
                    last.to = piece.to;
                }
                _ => pieces.push(piece),
            }
        }
    }
    pieces
}

/// From where on it is speech. Most of a side is quiet, because mostly somebody else speaks.
fn limit(loudness: &[u16]) -> u32 {
    let mut sorted = loudness.to_vec();
    let tenth = sorted.len() / 10;
    let quiet = if sorted.is_empty() { 0 } else { *sorted.select_nth_unstable(tenth).1 };
    (u32::from(quiet) * OVER_THE_QUIET).clamp(LEAST_LOUD, SURELY_LOUD)
}

/// A stretch in pieces that are short enough, each cut where it is quietest.
fn cut(mut rest: Stretch, loudness: &[u16]) -> Vec<Stretch> {
    let mut pieces = Vec::new();
    while rest.length() > LONGEST_MS {
        let step = |at: OffsetMs| (at / STEP_MS) as usize;
        let from = step(rest.from + CUT_FROM_MS);
        let around = |i: usize| loudness[i - 2..=i + 2].iter().map(|loud| u32::from(*loud)).sum::<u32>();
        let quietest = (from..step(rest.from + LONGEST_MS) - 2).min_by_key(|i| around(*i)).expect("there is room");
        let at = quietest as OffsetMs * STEP_MS;
        pieces.push(Stretch { from: rest.from, to: at });
        rest.from = at;
    }
    pieces.push(rest);
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::transcript::Line;

    /// Loudness out of `(milliseconds, how loud)`.
    fn sound(parts: &[(OffsetMs, u16)]) -> Vec<u16> {
        parts.iter().flat_map(|(ms, loud)| vec![*loud; (ms / STEP_MS) as usize]).collect()
    }

    fn found(parts: &[(OffsetMs, u16)]) -> Vec<(OffsetMs, OffsetMs)> {
        pieces(&sound(parts)).iter().map(|piece| (piece.from, piece.to)).collect()
    }

    #[test]
    fn a_piece_has_the_speech_and_a_little_around_it() {
        assert_eq!(found(&[(10_000, 0), (2000, 900), (10_000, 0)]), [(9700, 12_300)]);
        assert_eq!(found(&[(100, 0), (2000, 900), (100, 0)]), [(0, 2200)], "as much as there is");
        assert_eq!(found(&[(20_000, 0)]), []);
        assert_eq!(found(&[]), []);
    }

    #[test]
    fn a_breath_is_no_end_and_a_click_no_beginning() {
        let two = |pause| found(&[(9000, 0), (2000, 900), (pause, 0), (2000, 900), (9000, 0)]);
        assert_eq!(two(BREATH_MS - STEP_MS), [(8700, 13_880)]);
        assert_eq!(found(&[(9000, 0), (CLICK_MS - STEP_MS, 900), (9000, 0)]), []);
        let last_sound = found(&[(9000, 0), (2000, 900), (300, 0), (CLICK_MS - STEP_MS, 900), (9000, 0)]);
        assert_eq!(last_sound, [(8700, 11_640)], "a word can end in a sound as short as a click");
        assert_eq!(found(&[(9000, 0), (CLICK_MS, 900), (9000, 0)]), [(8700, 9360)]);
    }

    #[test]
    fn what_is_near_goes_together_until_it_is_too_long() {
        let sentence = (4000, 900);
        let near = found(&[(9000, 0), sentence, (3500, 0), sentence, (3700, 0), sentence, (9000, 0)]);
        assert_eq!(near, [(8700, 20_800), (23_900, 28_500)], "3,000 ms between them is too far");
        let many: Vec<_> = (0..6).flat_map(|_| [(4000, 900), (1000, 0)]).collect();
        let many = found(&many);
        assert_eq!(many, [(0, 24_300), (24_700, 29_300)]);
        assert!(many.iter().all(|(from, to)| to - from <= LONGEST_MS));
    }

    #[test]
    fn somebody_who_never_stops_is_cut_where_they_are_quietest() {
        let speech = found(&[(16_000, 900), (100, 300), (30_000, 900)]);
        assert_eq!(speech.len(), 3);
        assert_eq!(speech[0], (0, 16_040), "in the middle of the quiet, and nothing is lost between two pieces");
        assert_eq!(speech[1].0, 16_040);
        assert_eq!((speech[1].1, speech[2].1), (speech[2].0, 46_100));
        assert!(speech.iter().all(|(from, to)| to - from <= LONGEST_MS));
    }

    #[test]
    fn a_noisy_room_is_no_speech_and_a_soft_voice_is() {
        assert_eq!(found(&[(20_000, 60), (2000, 130), (20_000, 60)]), [(19_700, 22_300)]);
        assert_eq!(found(&[(20_000, 2), (2000, LEAST_LOUD as u16), (20_000, 2)]), [(19_700, 22_300)]);
        assert_eq!(found(&[(20_000, 2), (2000, LEAST_LOUD as u16 - 1), (20_000, 2)]), []);
        // Somebody spoke all the time, so the quiet of it is no quiet.
        assert_eq!(found(&[(20_000, 900)]), [(0, 20_000)]);
        // Nor is a soft voice the quiet of it, though it is there most of the time.
        assert_eq!(found(&[(4000, 10), (20_000, 100), (4000, 10)]), [(3700, 24_300)]);
    }

    #[test]
    fn who_wrote_it_down_is_whoever_was_heard_last_or_meet() {
        let transcript = |text: &str| {
            let line = |text: &str| Line { speaker: "Ana".into(), is_self: false, start: 0, end: 1, text: text.into() };
            Transcript { lines: text.split_terminator('/').map(line).collect() }
        };
        let hears = |by, text: &str| {
            let others = text.split_terminator('/').map(|text| Word { start: 0, end: 1, text: text.into() }).collect();
            FeedEvent::Speech { t: 0, speech: Speech { others, user: vec![] }, by }
        };
        let (apple, parakeet) = (hears(Engine::Apple, "Bom dia."), hears(Engine::Parakeet, "Bom dia."));
        let by = |events: &[FeedEvent]| written_by(events, &transcript("Bom dia."));
        assert_eq!(by(&[]), Some(Scribe::Captions));
        assert_eq!(by(&[parakeet.clone(), apple.clone()]), Some(Scribe::Apple));
        assert_eq!(by(&[apple.clone(), parakeet]), Some(Scribe::Parakeet));
        let nothing = hears(Engine::Apple, "");
        assert_eq!(by(&[apple, nothing.clone()]), Some(Scribe::Captions), "they are back");
        assert_eq!(written_by(&[nothing], &transcript("")), None);
    }
}
