//! When the user could be heard. The recording has their microphone on a side of its own, and nobody confirmed that it
//! is silent there while Meet has them muted. In a huddle it is not: Slack mutes itself, and not the microphone. In what
//! leaves the computer it has to be.

use super::call::{captioned, is_out_of_the_sound};
use super::feed::FeedEvent;
use super::huddle::people;
use super::recording::Recording;
use super::transcript::{Line, Transcript};
use super::video::{joined, Stretch};
use super::OffsetMs;

/// The page looks at Meet's button about once a second, so a change is told up to this long after it happened.
const TOLD_LATE_MS: i64 = 1_500;
/// The first word comes right after the button. What this gives back is mostly the silence before the press.
const FIRST_WORD_MS: i64 = 800;
/// A caption begins up to this long after its first word was said.
const CAPTIONED_LATE_MS: i64 = 2_000;
/// Its last word can show before it is said to the end.
const LAST_WORD_MS: i64 = 800;
/// How much later than Slack shows that the user speaks it can be seen: its window is read a few times a second.
const SEEN_LATE_MS: OffsetMs = 500;
/// How much of a line may fall outside the voice it was heard in.
const UNHEARD_MS: OffsetMs = 1_000;

/// The stretches where the others could hear the user, in order. Meet's button says it. While nobody can see the button,
/// only what Meet wrote down as said by the user counts, because Meet writes nothing of who is muted. That something was
/// heard in the sound does not count: it says nothing of who was muted. In a huddle it is while Slack showed them as
/// speaking, and to the end of each sentence that was heard: when Slack stops showing it is not exact, and would cut off
/// a last word.
pub fn own_voice(recording: &Recording, events: &[FeedEvent], transcript: &Transcript) -> Vec<Stretch> {
    let length = recording.duration;
    if recording.code.is_huddle() {
        let mut heard = shown_speaking(recording, events);
        let is_own = |line: &&Line| line.is_self && is_heard(line, &heard);
        let lines: Vec<_> = transcript.lines.iter().filter(is_own).map(|line| (line.start, line.end)).collect();
        heard.extend(lines.into_iter().map(|(from, to)| Stretch { from, to }));
        return inside(heard, length);
    }
    let mut readings: Vec<(OffsetMs, Option<bool>)> = vec![(0, None)];
    // Without a word of when the button was out of sight, the last thing it said may have stopped being so long ago.
    for event in events.iter().filter(|_| recording.tells_unseen) {
        let FeedEvent::Microphone { t, muted } = event else { continue };
        if readings.last().is_some_and(|(_, last)| last != muted) {
            readings.push((t - recording.started_at, *muted));
        }
    }
    let captioned = captioned(recording, events, "");
    let mut open = Vec::new();
    for (i, (at, muted)) in readings.iter().enumerate() {
        let next = readings.get(i + 1);
        match muted {
            Some(true) => {}
            Some(false) => {
                open.push(Stretch { from: at - FIRST_WORD_MS, to: next.map_or(length, |(at, _)| at - TOLD_LATE_MS) });
            }
            None => {
                let to = match next {
                    Some((at, Some(true))) => at - TOLD_LATE_MS,
                    Some((at, _)) => *at,
                    None => length,
                };
                let (from, since) = match i.checked_sub(1).map(|i| readings[i]) {
                    // It showed muted until then, and what is captioned soon after the user muted was said before.
                    Some((muted_at, Some(true))) => (*at, muted_at + CAPTIONED_LATE_MS),
                    _ => (at - TOLD_LATE_MS, OffsetMs::MIN),
                };
                let own = captioned.lines.iter().filter(|line| line.is_self && line.start >= since);
                open.extend(own.map(|line| Stretch {
                    from: (line.start - CAPTIONED_LATE_MS).max(from),
                    to: (line.end + LAST_WORD_MS).min(to),
                }));
            }
        }
    }
    inside(open, length)
}

/// The transcript as the others in the call would know it. What Meet wrote down they all heard. One that is out of the
/// sound, as that of a huddle always is, has also what the user said while they were muted.
pub fn heard_by_all(recording: &Recording, events: &[FeedEvent], mut transcript: Transcript) -> Transcript {
    let heard = if recording.code.is_huddle() {
        shown_speaking(recording, events)
    } else if is_out_of_the_sound(events) {
        own_voice(recording, events, &transcript)
    } else {
        return transcript;
    };
    transcript.lines.retain(|line| !line.is_self || is_heard(line, &heard));
    transcript
}

/// When the user spoke in a huddle, by what Slack showed. Its window has who is muted too, and that is not read.
fn shown_speaking(recording: &Recording, events: &[FeedEvent]) -> Vec<Stretch> {
    let user = people(recording, events).into_iter().find(|person| person.is_user);
    let spoke = user.map(|user| user.spoke).unwrap_or_default();
    let heard = spoke.into_iter().map(|spoke| Stretch { from: spoke.from - SEEN_LATE_MS, ..spoke });
    inside(heard, recording.duration)
}

/// Whether the others heard a line of the user's. Its ends are not exact, and neither are those of `shown`, but a sentence
/// that went on after they muted themselves is left out whole.
fn is_heard(line: &Line, shown: &[Stretch]) -> bool {
    let (from, to) = (line.start, line.end.max(line.start + 1));
    let shared = |stretch: &Stretch| (stretch.to.min(to) - stretch.from.max(from)).max(0);
    let heard = shown.iter().map(shared).sum::<OffsetMs>();
    heard * 2 >= to - from && to - from - heard <= UNHEARD_MS
}

/// What of these is inside the call, and one stretch where two touch.
fn inside(stretches: impl IntoIterator<Item = Stretch>, length: OffsetMs) -> Vec<Stretch> {
    let inside = stretches.into_iter().map(|one| Stretch { from: one.from.max(0), to: one.to.min(length) });
    joined(inside.filter(|stretch| stretch.from < stretch.to), 0)
}

#[cfg(test)]
mod tests {
    use super::super::caption::{CaptionChange, CaptionRow};
    use super::super::huddle::{transcript, Sighting, Tile, Window};
    use super::super::language::Language;
    use super::super::meeting::MeetingCode;
    use super::super::speech::{Engine, Speech, Word};
    use super::super::EpochMs;
    use super::*;

    const START: EpochMs = 1_000_000;
    const ON: Option<bool> = Some(false);
    const MUTED: Option<bool> = Some(true);
    const UNSEEN: Option<bool> = None;

    fn call() -> Recording {
        let call = Recording::begin(MeetingCode::parse("aaa-aaaa-aaa").unwrap(), "Daily".into(), START);
        Recording { duration: 60_000, ..call }
    }

    fn button(readings: &[(i64, Option<bool>)]) -> Vec<FeedEvent> {
        readings.iter().map(|(t, muted)| FeedEvent::Microphone { t: START + t, muted: *muted }).collect()
    }

    /// A caption whose first word is there at one moment, and its last one at another.
    fn caption(speaker: &str, (from, to): (i64, i64)) -> Vec<FeedEvent> {
        let row = |t: i64, words: i64| {
            let text = (0..words).map(|i| format!("w{i}")).collect::<Vec<_>>().join(" ");
            let rows = vec![CaptionRow { row: from as u64, speaker: speaker.into(), text }];
            FeedEvent::Captions(CaptionChange { t: START + t, rows, gone: Vec::new() })
        };
        let times = (from..to).step_by(1000).chain([to]);
        times.zip(1..).map(|(t, words)| row(t, words)).collect()
    }

    /// The user's stretches in a call of a minute, out of what the button said and when they were captioned.
    fn heard_in(call: &Recording, readings: &[(i64, Option<bool>)], captions: &[(i64, i64)]) -> Vec<(i64, i64)> {
        let mut events = button(readings);
        events.extend(captions.iter().flat_map(|caption_of| caption("You", *caption_of)));
        events.extend(caption("Ana", (50_000, 55_000)));
        own_voice(call, &events, &captioned(call, &events, "Davi")).iter().map(|s| (s.from, s.to)).collect()
    }

    fn heard(readings: &[(i64, Option<bool>)], captions: &[(i64, i64)]) -> Vec<(i64, i64)> {
        heard_in(&call(), readings, captions)
    }

    #[test]
    fn what_is_said_while_muted_is_left_out() {
        assert_eq!(heard(&[(400, ON), (20_000, MUTED), (40_000, ON)], &[]), [(0, 18_500), (39_200, 60_000)]);
    }

    #[test]
    fn a_call_joined_muted_is_silent_until_the_button_is_pressed() {
        assert_eq!(heard(&[(400, MUTED), (30_000, ON)], &[]), [(29_200, 60_000)]);
        assert_eq!(heard(&[(400, MUTED)], &[(1000, 2000)]), [], "whatever the captions say");
    }

    #[test]
    fn a_press_too_short_to_be_sure_of_is_silent() {
        assert_eq!(heard(&[(400, MUTED), (30_000, ON), (30_600, MUTED)], &[]), []);
    }

    #[test]
    fn a_button_that_was_never_read_leaves_only_what_meet_heard() {
        assert_eq!(heard(&[], &[(1000, 4000), (5000, 9000), (59_000, 60_000)]), [(0, 9_800), (57_000, 60_000)]);
        assert_eq!(heard(&[(400, UNSEEN)], &[(5000, 9000)]), [(3000, 9_800)]);
        assert_eq!(heard(&[], &[]), []);
    }

    #[test]
    fn muting_while_the_button_is_out_of_sight_is_not_missed() {
        // The toolbar hides at 10 s, the user mutes with the keyboard at about 26 s, and it is seen at 40 s.
        let readings = [(400, ON), (10_000, UNSEEN), (40_000, MUTED)];
        assert_eq!(heard(&readings, &[]), [(0, 8_500)], "nothing says that they were still heard");
        let captions = [(9000, 12_000), (20_000, 25_000), (39_500, 39_900)];
        assert_eq!(heard(&readings, &captions), [(0, 12_800), (18_000, 25_800), (37_500, 38_500)]);
    }

    #[test]
    fn what_was_said_while_the_button_still_showed_muted_stays_out() {
        // It hides at 20 s, muted, and a caption that begins right then may have its first word from before.
        assert_eq!(heard(&[(400, MUTED), (20_000, UNSEEN)], &[(20_000, 23_000)]), [(20_000, 23_800)]);
    }

    #[test]
    fn last_words_that_are_captioned_after_the_user_muted_open_nothing() {
        // They mute at 20 s, the last word shows up 1.8 s later, and the toolbar has left by then.
        let readings = [(400, ON), (20_000, MUTED), (21_000, UNSEEN)];
        assert_eq!(heard(&readings, &[(15_000, 21_800)]), [(0, 18_500)]);
        assert_eq!(heard(&readings, &[(21_900, 21_900)]), [(0, 18_500)], "nor in a line of their own");
        // Meet hears them again from about 23 s on.
        assert_eq!(heard(&readings, &[(22_000, 24_000)]), [(0, 18_500), (21_000, 24_800)]);
    }

    #[test]
    fn a_log_that_does_not_say_when_the_button_was_out_of_sight_is_not_believed() {
        let mut old = call();
        old.tells_unseen = false;
        // On at the start, and nobody saw the button again until they had been muted for a long time.
        let readings = [(400, ON), (50_000, MUTED)];
        assert_eq!(heard_in(&old, &readings, &[]), []);
        assert_eq!(heard_in(&old, &readings, &[(5000, 9000)]), [(3000, 9_800)], "what Meet heard is in it");
    }

    #[test]
    fn a_button_that_comes_back_the_same_says_nothing_of_the_time_it_was_away() {
        let readings = [(400, ON), (10_000, UNSEEN), (30_000, ON)];
        assert_eq!(heard(&readings, &[(15_000, 16_000)]), [(0, 8_500), (13_000, 16_800), (29_200, 60_000)]);
        // Told again, it is one reading and leaves no hole.
        assert_eq!(heard(&[(400, ON), (10_000, ON)], &[]), [(0, 60_000)]);
    }

    /// What somebody who listened to the sound afterwards heard the user say.
    fn heard_in_the_sound(lines: &[(i64, i64)]) -> (FeedEvent, Transcript) {
        let word = |(start, end): &(i64, i64)| Word { start: *start, end: *end, text: "x".into() };
        let speech = Speech { others: Vec::new(), user: lines.iter().map(word).collect() };
        let line = |(start, end): &(i64, i64)| Line {
            start: *start,
            end: *end,
            speaker: "Davi".into(),
            is_self: true,
            text: "x".into(),
        };
        let lines = lines.iter().map(line).collect();
        (FeedEvent::Speech { t: START + 90_000, speech, by: Engine::Apple }, Transcript { lines })
    }

    #[test]
    fn what_was_heard_in_the_sound_opens_no_microphone() {
        // Nobody can tell from it whether the user was muted. The button is never seen.
        let (speech, transcript) = heard_in_the_sound(&[(5000, 9000), (20_000, 21_000)]);
        let mut events = vec![speech];
        assert_eq!(own_voice(&call(), &events, &transcript), []);
        events.extend(caption("You", (20_500, 21_500)));
        assert_eq!(own_voice(&call(), &events, &transcript), [Stretch { from: 18_500, to: 22_300 }]);
    }

    #[test]
    fn what_the_user_said_while_muted_in_a_call_is_told_to_nobody() {
        // They mute at about 20 s, and speak again at about 40 s.
        let said = [(5000, 9000), (17_000, 19_500), (18_800, 20_000), (25_000, 26_000), (39_500, 41_000)];
        let (speech, mut transcript) = heard_in_the_sound(&said);
        transcript.lines.push(Line {
            start: 25_000,
            speaker: "Ana".into(),
            is_self: false,
            ..transcript.lines[0].clone()
        });
        let mut events = button(&[(400, ON), (20_000, MUTED), (40_000, ON)]);
        let told = |events: &[FeedEvent]| {
            let told = heard_by_all(&call(), events, transcript.clone());
            told.lines.iter().map(|line| (line.speaker.clone(), line.start)).collect::<Vec<_>>()
        };
        assert_eq!(told(&events).len(), 6, "what Meet wrote down they all heard");
        events.push(speech);
        let own = [5000, 17_000, 39_500].map(|start| ("Davi".to_string(), start));
        assert_eq!(told(&events), [&own[..], &[("Ana".to_string(), 25_000)]].concat());
    }

    fn huddle() -> Recording {
        Recording { duration: 60_000, ..Recording::begin(MeetingCode::huddle(), String::new(), START) }
    }

    /// Slack, as it shows the user from a moment on.
    fn shown(at: OffsetMs, speaks: bool) -> FeedEvent {
        let user = Tile { name: "Davi".into(), is_user: true, speaks };
        let ana = Tile { name: "Ana".into(), is_user: false, speaks: true };
        let window = Some(Window { title: String::new(), tiles: vec![ana, user] });
        FeedEvent::Huddle { t: START + at, seen: Sighting { microphone: true, playing: true, window } }
    }

    /// What the user can be heard in, when these are the lines they said.
    fn heard_in_a_huddle(events: &[FeedEvent], own_lines: &[(i64, i64)]) -> Vec<(i64, i64)> {
        let line = |(start, end): &(i64, i64)| Line {
            start: *start,
            end: *end,
            speaker: "x".into(),
            is_self: true,
            text: "x".into(),
        };
        let voice = own_voice(&huddle(), events, &Transcript { lines: own_lines.iter().map(line).collect() });
        voice.iter().map(|stretch| (stretch.from, stretch.to)).collect()
    }

    #[test]
    fn in_a_huddle_it_is_while_slack_showed_them_as_speaking() {
        // Slack shows it half a second late, which is seen half a second later, and for a second and a half after.
        let events = [shown(500, true), shown(4000, false), shown(20_000, true), shown(25_000, false)];
        assert_eq!(heard_in_a_huddle(&events, &[]), [(0, 2500), (19_000, 23_500)]);
        assert_eq!(heard_in_a_huddle(&events[..1], &[]), [(0, 58_500)]);
        assert_eq!(heard_in_a_huddle(&[], &[(1000, 2000)]), [], "nobody saw it, so nobody knows");
    }

    #[test]
    fn the_last_word_of_what_was_heard_is_not_cut_off() {
        let events =
            [shown(0, false), shown(5500, true), shown(11_000, false), shown(20_500, true), shown(21_200, false)];
        // They go on for a little longer than Slack has it, and an aside comes right after that.
        let lines = [(4900, 9900), (10_000, 11_400), (20_000, 20_600), (30_000, 31_000)];
        assert_eq!(heard_in_a_huddle(&events, &lines), [(4500, 9900), (19_500, 20_600)]);
    }

    #[test]
    fn who_goes_on_after_the_user_keeps_no_microphone_open() {
        // Both speak at once, and Ana is done a second after the user.
        let events = [shown(0, false), shown(5500, true), shown(11_000, false)];
        let ana = Line { start: 8000, end: 10_500, speaker: "Ana".into(), is_self: false, text: "x".into() };
        let voice = own_voice(&huddle(), &events, &Transcript { lines: vec![ana] });
        assert_eq!(voice, [Stretch { from: 4500, to: 9500 }]);
    }

    #[test]
    fn what_the_user_says_alone_in_there_nobody_hears() {
        let alone = |at: OffsetMs, speaks: bool| {
            let tiles = vec![Tile { name: "Davi".into(), is_user: true, speaks }];
            let window = Some(Window { title: String::new(), tiles });
            FeedEvent::Huddle { t: START + at, seen: Sighting { microphone: true, playing: true, window } }
        };
        // Ana's connection breaks at 10 s, and is there again at 40 s.
        let events =
            [shown(0, false), alone(10_000, false), alone(20_500, true), alone(25_000, false), shown(40_000, false)];
        assert_eq!(heard_in_a_huddle(&events, &[(20_000, 23_500)]), []);
    }

    #[test]
    fn who_stops_to_think_is_heard_before_and_after() {
        let word = |start, text: &str| Word { start, end: start + 300, text: text.into() };
        for silence in (0..=6000).step_by(100) {
            let then = 10_600 + silence;
            let user = vec![word(10_000, "Eu"), word(10_300, "acho"), word(then, "que"), word(then + 300, "sim.")];
            // The sign stays when it would not be away for a moment.
            let mut events = vec![shown(0, false), shown(10_500, true)];
            if then + 500 > 12_100 {
                events.extend([shown(12_100, false), shown(then + 500, true)]);
            }
            events.extend([shown(then + 2100, false)]);
            events.push(FeedEvent::Speech {
                t: START,
                speech: Speech { others: Vec::new(), user },
                by: Engine::Parakeet,
            });
            let said = transcript(&huddle(), &events, "Davi", Language::English);
            assert_eq!(heard_by_all(&huddle(), &events, said.clone()), said, "after {silence} ms");
            let words: Vec<_> = said.lines.iter().flat_map(|line| line.text.split(' ')).collect();
            assert_eq!(words, ["Eu", "acho", "que", "sim."]);
        }
    }

    #[test]
    fn what_the_user_said_while_muted_is_told_to_nobody() {
        let line = |start: i64, end: i64, is_self| Line { start, end, speaker: "x".into(), is_self, text: "x".into() };
        let said = Transcript {
            lines: vec![
                line(1_000, 3_000, false),
                line(4_000, 6_000, true),
                line(8_500, 10_500, true),
                line(5_000, 10_600, true),
                line(9_000, 9_900, true),
                line(9_000, 10_100, true),
                line(9_000, 9_000, true),
                line(20_000, 20_000, true),
            ],
        };
        // They spoke from 5,000 at the earliest until 9,500, and what they say while the sign is still there is an aside.
        let events = [shown(0, false), shown(6_000, true), shown(11_000, false)];
        let told = heard_by_all(&huddle(), &events, said.clone());
        let told: Vec<_> = told.lines.iter().map(|line| (line.start, line.end)).collect();
        // A second may be missing when that is no more than half.
        assert_eq!(told, [(1_000, 3_000), (4_000, 6_000), (8_500, 10_500), (9_000, 9_900), (9_000, 9_000)]);
        assert_eq!(heard_by_all(&call(), &events, said.clone()), said, "Meet writes nothing of who is muted");
    }

    #[test]
    fn a_button_first_seen_late_opens_nothing_before_it() {
        assert_eq!(heard(&[(30_000, ON)], &[]), [(29_200, 60_000)]);
    }
}
