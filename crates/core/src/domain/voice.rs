//! When the user could be heard. The recording has their microphone on a side of its own, and nobody confirmed that it
//! is silent there while Meet has them muted. In a video that leaves the computer it has to be.

use super::feed::FeedEvent;
use super::recording::Recording;
use super::transcript::Transcript;
use super::video::Stretch;
use super::OffsetMs;

/// The page looks at Meet's button about once a second, so a change is told up to this long after it happened.
const TOLD_LATE_MS: i64 = 1_500;
/// The first word comes right after the button. What this gives back is mostly the silence before the press.
const FIRST_WORD_MS: i64 = 800;
/// A caption begins up to this long after its first word was said.
const CAPTIONED_LATE_MS: i64 = 2_000;
/// Its last word can show before it is said to the end.
const LAST_WORD_MS: i64 = 800;

/// The stretches where the others could hear the user, in order. Meet's button says it. While nobody can see the button,
/// only what Meet wrote down as said by the user counts, because Meet writes nothing of who is muted.
pub fn own_voice(recording: &Recording, events: &[FeedEvent], transcript: &Transcript) -> Vec<Stretch> {
    let length = recording.duration;
    let mut readings: Vec<(OffsetMs, Option<bool>)> = vec![(0, None)];
    // Without a word of when the button was out of sight, the last thing it said may have stopped being so long ago.
    for event in events.iter().filter(|_| recording.tells_unseen) {
        let FeedEvent::Microphone { t, muted } = event else { continue };
        if readings.last().is_some_and(|(_, last)| last != muted) {
            readings.push((t - recording.started_at, *muted));
        }
    }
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
                let own = transcript.lines.iter().filter(|line| line.is_self && line.start >= since);
                open.extend(own.map(|line| Stretch {
                    from: (line.start - CAPTIONED_LATE_MS).max(from),
                    to: (line.end + LAST_WORD_MS).min(to),
                }));
            }
        }
    }
    open.sort_by_key(|stretch| stretch.from);
    join(open, length)
}

/// Inside the call, and one stretch where two touch.
fn join(stretches: Vec<Stretch>, length: OffsetMs) -> Vec<Stretch> {
    let mut joined: Vec<Stretch> = Vec::new();
    for Stretch { from, to } in stretches {
        let (from, to) = (from.max(0), to.min(length));
        match joined.last_mut() {
            _ if from >= to => {}
            Some(before) if from <= before.to => before.to = before.to.max(to),
            _ => joined.push(Stretch { from, to }),
        }
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::super::meeting::MeetingCode;
    use super::super::transcript::Line;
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

    /// The user's stretches in a call of a minute, out of what the button said and when they were captioned.
    fn heard_in(call: &Recording, readings: &[(i64, Option<bool>)], own_lines: &[(i64, i64)]) -> Vec<(i64, i64)> {
        let events: Vec<_> =
            readings.iter().map(|(t, muted)| FeedEvent::Microphone { t: START + t, muted: *muted }).collect();
        let line = |start, end, is_self| Line { start, end, speaker: "x".into(), is_self, text: "x".into() };
        let mut lines: Vec<_> = own_lines.iter().map(|(start, end)| line(*start, *end, true)).collect();
        lines.push(line(50_000, 55_000, false));
        own_voice(call, &events, &Transcript { lines }).iter().map(|s| (s.from, s.to)).collect()
    }

    fn heard(readings: &[(i64, Option<bool>)], own_lines: &[(i64, i64)]) -> Vec<(i64, i64)> {
        heard_in(&call(), readings, own_lines)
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
        let lines = [(9000, 12_000), (20_000, 25_000), (39_500, 39_900)];
        assert_eq!(heard(&readings, &lines), [(0, 12_800), (18_000, 25_800), (37_500, 38_500)]);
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

    #[test]
    fn a_button_first_seen_late_opens_nothing_before_it() {
        assert_eq!(heard(&[(30_000, ON)], &[]), [(29_200, 60_000)]);
    }
}
