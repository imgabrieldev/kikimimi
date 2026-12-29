//! When somebody spoke, out of when Slack showed it. The sign comes a moment after they began, and stays on for a while
//! after they stopped, so that it does not blink. Slack says nowhere how long both take, and any version of it can change
//! them. So each huddle is measured: the others have a side of the recording to themselves, and that says when they spoke.

use super::speech::Word;
use super::video::{joined, Stretch};
use super::OffsetMs;

/// Only around a sign that had no other one before and after it for so long is it clear that the words are that person's.
const APART_MS: OffsetMs = 2_000;
/// Nor is it clear when somebody else is heard right before or after them. There is no sign of what is played in Slack, nor
/// of who has no place in the window.
const QUIET_MS: OffsetMs = 500;
/// And they have to agree, but for the odd ones. A microphone hears more than whoever has it, and Slack shows that too.
const AGREE_MS: OffsetMs = 500;
/// So many of them make a measure.
const LEAST: usize = 5;

/// How Slack's sign follows a voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sign {
    /// How long after somebody began to speak it comes.
    late: OffsetMs,
    /// How long after they stopped it goes.
    on: OffsetMs,
}

impl Sign {
    /// Until a huddle has shown enough.
    const ASSUMED: Self = Self { late: 500, on: 1_500 };

    /// As it is in this huddle, out of what the others said, of when they were in sight and of when Slack showed any of them
    /// as speaking.
    pub fn measured(
        said: &[Word],
        seen: impl IntoIterator<Item = Stretch>,
        shown: impl IntoIterator<Item = Stretch>,
    ) -> Self {
        let seen = joined(seen, 0);
        let is_apart =
            |sign: &Stretch| seen.iter().any(|seen| seen.from + APART_MS <= sign.from && sign.to + APART_MS <= seen.to);
        let (mut late, mut on) = (Vec::new(), Vec::new());
        for sign in joined(shown, APART_MS).into_iter().filter(is_apart) {
            let from = said.partition_point(|word| word.start < sign.from - APART_MS);
            let to = said.partition_point(|word| word.start < sign.to);
            // Of a cough there is a sign and no word.
            let (Some(first), Some(last)) = (said[from..to].first(), said[from..to].last()) else { continue };
            let before = said[..from].last().map(|before| first.start - before.end);
            let after = said[to..].first().map(|after| after.start - last.end);
            if before.into_iter().chain(after).all(|quiet| quiet >= QUIET_MS) {
                late.push(sign.from - first.start);
                on.push(sign.to - last.end);
            }
        }
        if late.len() < LEAST {
            return Self::ASSUMED;
        }
        match (middle(late), middle(on)) {
            (Some(late), Some(on)) => Self { late: late.max(0), on: on.max(0) },
            _ => Self::ASSUMED,
        }
    }

    /// When somebody spoke who was shown like this. Whoever says one word is shown for longer than they said it.
    pub fn spoke(&self, shown: Vec<Stretch>) -> Vec<Stretch> {
        let spoke = |shown: Stretch| Stretch { from: shown.from - self.late, to: shown.from.max(shown.to - self.on) };
        shown.into_iter().map(spoke).collect()
    }
}

/// The one in the middle, unless the half around it is too far apart.
fn middle(mut all: Vec<OffsetMs>) -> Option<OffsetMs> {
    all.sort_unstable();
    let at = |quarters: usize| all[all.len() * quarters / 4];
    (at(3) - at(1) <= AGREE_MS).then(|| at(2))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words of 300 ms one right after the other, from each of these moments to the other.
    fn said(turns: &[(OffsetMs, OffsetMs)]) -> Vec<Word> {
        let words = |(from, to): &(OffsetMs, OffsetMs)| {
            let word = |i| Word { start: from + i * 300, end: from + i * 300 + 300, text: "a".into() };
            (0..(to - from) / 300).map(word).collect::<Vec<_>>()
        };
        turns.iter().flat_map(words).collect()
    }

    /// A sign that comes and goes so long after the voice does.
    fn shown(turns: &[(OffsetMs, OffsetMs)], late: OffsetMs, on: OffsetMs) -> Vec<Stretch> {
        turns.iter().map(|(from, to)| Stretch { from: from + late, to: to + on }).collect()
    }

    fn measured_in(seen: &[(OffsetMs, OffsetMs)], said: &[Word], shown: Vec<Stretch>) -> (OffsetMs, OffsetMs) {
        let seen = seen.iter().map(|(from, to)| Stretch { from: *from, to: *to });
        let sign = Sign::measured(said, seen, shown);
        (sign.late, sign.on)
    }

    /// With the others in sight for ten minutes.
    fn measured(said: &[Word], shown: Vec<Stretch>) -> (OffsetMs, OffsetMs) {
        measured_in(&[(0, 600_000)], said, shown)
    }

    /// Of three seconds each, one every ten.
    fn turns(count: i64) -> Vec<(OffsetMs, OffsetMs)> {
        (1..=count).map(|i| (i * 10_000, i * 10_000 + 3000)).collect()
    }

    #[test]
    fn a_huddle_that_has_shown_enough_is_measured() {
        for (late, on) in [(500, 1500), (200, 200), (1000, 3500), (0, 0)] {
            let turns = turns(5);
            assert_eq!(measured(&said(&turns), shown(&turns, late, on)), (late, on));
        }
        let few = turns(4);
        assert_eq!(measured(&said(&few), shown(&few, 200, 200)), (500, 1500), "four are too few");
        assert_eq!(measured(&[], shown(&turns(9), 200, 200)), (500, 1500), "and so are coughs");
        assert_eq!(measured(&said(&turns(9)), Vec::new()), (500, 1500));
    }

    #[test]
    fn signs_that_do_not_all_take_as_long_are_as_late_as_the_one_in_the_middle() {
        let turns = turns(5);
        let late = [100, 500, 300, 200, 400];
        let shown = turns.iter().zip(late).flat_map(|(turn, late)| shown(&[*turn], late, late + 700)).collect();
        assert_eq!(measured(&said(&turns), shown), (300, 1000));
    }

    #[test]
    fn who_goes_on_where_somebody_ended_measures_nothing() {
        // The second one begins 200 ms after the first, and says one word: its sign ends right after the first one's.
        let mut turns = Vec::new();
        for i in 1..=5 {
            turns.extend([(i * 10_000, i * 10_000 + 3000), (i * 10_000 + 3200, i * 10_000 + 3500)]);
        }
        assert_eq!(measured(&said(&turns), shown(&turns, 200, 1000)), (200, 1000));
        // The second one begins when the first one's sign is gone, and the first one's word would be taken for theirs.
        let near: Vec<_> =
            (1..=5).flat_map(|i| [(i * 10_000, i * 10_000 + 300), (i * 10_000 + 1500, i * 10_000 + 4500)]).collect();
        assert_eq!(measured(&said(&near), shown(&near, 200, 200)), (200, 200));
    }

    #[test]
    fn what_was_out_of_sight_measures_nothing() {
        // The window goes out of sight in the middle of what somebody says or right after it, and comes back in the
        // middle of it or right before it.
        let turns = turns(9);
        let shown = shown(&turns, 300, 800);
        for (hidden_at, back_at) in [(1000, 9000), (4500, 9000), (-7000, 1000), (-4000, -500)] {
            let hidden: Vec<_> = turns[4..].iter().map(|(from, _)| (from + hidden_at, from + back_at)).collect();
            let mut seen = Vec::new();
            let mut from = 0;
            for (hidden, back) in hidden {
                seen.push((from, hidden));
                from = back;
            }
            seen.push((from, 600_000));
            assert_eq!(measured_in(&seen, &said(&turns), shown.clone()), (500, 1500), "{hidden_at} {back_at}");
        }
        // Somebody's place where another one's was is still the window in sight.
        let seen: Vec<_> = (0..60).map(|i| (i * 10_000 + 1000, i * 10_000 + 11_000)).collect();
        assert_eq!(measured_in(&seen, &said(&turns), shown), (300, 800));
    }

    #[test]
    fn a_few_that_are_off_change_nothing() {
        let turns = turns(9);
        let mut shown = shown(&turns, 300, 800);
        shown[1].to += 4000;
        shown[2].from -= 1500;
        shown[5].to -= 2000;
        shown[6].from += 1000;
        assert_eq!(measured(&said(&turns), shown), (300, 800));
    }

    #[test]
    fn a_microphone_that_hears_more_than_somebody_measures_nothing() {
        // After most of the turns there is a noise, and Slack shows it for a second and a half.
        let turns = turns(9);
        let mut shown = shown(&turns, 500, 1500);
        for (turn, after) in [(0, 300), (1, 900), (3, 1500), (4, 600), (6, 1800), (7, 1200)] {
            let from = shown[turn].to + after;
            shown.push(Stretch { from, to: from + 1500 });
        }
        assert_eq!(measured(&said(&turns), shown), (500, 1500));
    }

    #[test]
    fn a_sign_never_goes_before_the_voice_does() {
        // The model tells the end of a last word too late.
        let turns = turns(5);
        assert_eq!(measured(&said(&turns), shown(&turns, -400, -200)), (0, 0));
    }

    #[test]
    fn who_speaks_over_a_clip_measures_nothing() {
        // What is played has words and no sign. They go on right before and right after what somebody says meanwhile.
        let clip = said(&[(60_000, 500_000)]);
        let over: Vec<_> = (0..9).map(|i| (100_000 + i * 20_000, 103_000 + i * 20_000)).collect();
        assert_eq!(measured(&clip, shown(&over, 300, 800)), (500, 1500));
        // One that ends right before them or begins right after them is enough for that.
        let beside = |from: OffsetMs, to: OffsetMs, on: OffsetMs| {
            let clips: Vec<_> = over.iter().map(|(begins, _)| (begins + from, begins + to)).collect();
            let mut heard = [said(&over), said(&clips)].concat();
            heard.sort_by_key(|word| word.start);
            measured(&heard, shown(&over, 300, on))
        };
        assert_eq!([beside(-5000, -500, 800), beside(3500, 8000, 800)], [(500, 1500); 2]);
        assert_eq!([beside(3499, 7999, 200), beside(3500, 8000, 200)], [(500, 1500), (300, 200)]);
    }

    #[test]
    fn a_short_answer_was_there_before_it_was_shown() {
        let spoke = |from, to| Sign::ASSUMED.spoke(vec![Stretch { from, to }]);
        assert_eq!(spoke(10_500, 14_500), [Stretch { from: 10_000, to: 13_000 }]);
        assert_eq!(spoke(10_500, 11_300), [Stretch { from: 10_000, to: 10_500 }]);
    }
}
