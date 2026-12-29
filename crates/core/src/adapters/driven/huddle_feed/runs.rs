//! When the sound of a device was in the air, and where it breaks off.

use super::ring::Piece;
use crate::domain::huddle::{Heard, Side};
use crate::domain::EpochMs;

/// How many nanoseconds a millisecond has.
const MS: i128 = 1_000_000;
/// How far a piece may be from where the ones before it end. More than that and something is missing between them.
const STEP: i128 = 20 * MS;
/// How long a device can take to hand its sound over. One that slept begins with times that are over for longer.
const LATE: i128 = 500 * MS;
/// How far the time of day may move against the computer's own count. It moves more when somebody sets it, and when the
/// computer sleeps, because the count stands still then.
const MOVED_MS: i64 = 1_000;

/// The computer's own count and the time of day at the same moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostClock {
    pub count: u64,
    pub epoch: EpochMs,
    /// `numer / denom` nanoseconds go by from one to the next.
    pub numer: u32,
    pub denom: u32,
}

impl HostClock {
    fn nanos(&self, count: u64) -> i128 {
        i128::from(count) * i128::from(self.numer) / i128::from(self.denom)
    }

    fn epoch_at(&self, nanos: i128) -> EpochMs {
        self.epoch + ((nanos - self.nanos(self.count)) / MS) as i64
    }

    /// Whether another one, taken later, says the same.
    pub fn agrees_with(&self, later: &HostClock) -> bool {
        (self.epoch_at(self.nanos(later.count)) - later.epoch).abs() < MOVED_MS
    }
}

/// The sound of one device from when it was opened.
pub struct Line {
    side: Side,
    rate: u32,
    clock: HostClock,
    /// It has given a time that can be right.
    is_awake: bool,
}

impl Line {
    pub fn new(side: Side, rate: u32, clock: HostClock) -> Self {
        Self { side, rate, clock, is_awake: false }
    }

    /// The pieces, those in one that follow each other without a gap.
    pub fn heard(&mut self, pieces: Vec<Piece>) -> Vec<Heard> {
        let mut runs: Vec<(i128, Vec<i16>)> = Vec::new();
        for piece in pieces {
            let begins = self.begins(&piece);
            match runs.last_mut() {
                Some((began, samples)) if (*began + self.length(samples) - begins).abs() <= STEP => {
                    samples.extend(piece.samples);
                }
                _ => runs.push((begins, piece.samples)),
            }
        }
        let heard =
            |(began, samples)| Heard { side: self.side, at: self.clock.epoch_at(began), rate: self.rate, samples };
        runs.into_iter().map(heard).collect()
    }

    fn length(&self, samples: &[i16]) -> i128 {
        samples.len() as i128 * 1000 * MS / i128::from(self.rate)
    }

    /// When the first sample of a piece was in the air: when the device says, unless that cannot be.
    fn begins(&mut self, piece: &Piece) -> i128 {
        let at_the_latest = self.clock.nanos(piece.arrived) - self.length(&piece.samples);
        let Some(stamped) = piece.stamped.map(|stamped| self.clock.nanos(stamped)) else { return at_the_latest };
        let late = at_the_latest - stamped;
        if late < -STEP || (late > LATE && !self.is_awake) {
            return at_the_latest;
        }
        self.is_awake = true;
        stamped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: EpochMs = 1_000_000;
    const RATE: u32 = 48_000;

    /// 24 of its counts are a microsecond, as on a Mac of today.
    const CLOCK: HostClock = HostClock { count: 7_000_000_001, epoch: START, numer: 125, denom: 3 };

    fn count(ms: i64) -> u64 {
        CLOCK.count.wrapping_add_signed(ms * 24_000)
    }

    /// `length` milliseconds of sound from `begins`, handed over as soon as they are over.
    fn piece(begins: i64, length: i64) -> Piece {
        let samples = vec![1; length as usize * RATE as usize / 1000];
        Piece { stamped: Some(count(begins)), arrived: count(begins + length), samples }
    }

    fn line() -> Line {
        Line::new(Side::User, RATE, CLOCK)
    }

    /// When each run begins and how long it is, in milliseconds.
    fn runs(line: &mut Line, pieces: Vec<Piece>) -> Vec<(i64, usize)> {
        line.heard(pieces).into_iter().map(|heard| (heard.at - START, heard.samples.len() / 48)).collect()
    }

    #[test]
    fn it_is_heard_when_the_device_says() {
        let heard = line().heard(vec![Piece { samples: vec![3, 4], ..piece(250, 10) }]);
        assert_eq!(heard, [Heard { side: Side::User, at: START + 250, rate: RATE, samples: vec![3, 4] }]);
        assert_eq!(runs(&mut line(), vec![piece(-30, 10)]), [(-30, 10)], "also a little before the time that is known");
        let intel = HostClock { count: 5_000_000, numer: 1, denom: 1, ..CLOCK };
        let piece = Piece { stamped: Some(12_000_000), arrived: 13_000_000, samples: vec![1] };
        assert_eq!(Line::new(Side::Others, RATE, intel).heard(vec![piece])[0].at, START + 7);
    }

    #[test]
    fn pieces_without_a_gap_between_them_are_one() {
        let pieces = vec![piece(0, 10), piece(10, 10), piece(23, 10), piece(30, 10)];
        assert_eq!(runs(&mut line(), pieces), [(0, 40)]);
        assert_eq!(line().heard(Vec::new()), []);
    }

    #[test]
    fn it_breaks_off_where_something_is_missing_or_comes_twice() {
        for (next, all) in [
            (120, vec![(0, 110)]),
            (121, vec![(0, 100), (121, 10)]),
            (80, vec![(0, 110)]),
            (79, vec![(0, 100), (79, 10)]),
        ] {
            assert_eq!(runs(&mut line(), vec![piece(0, 100), piece(next, 10)]), all, "{next}");
        }
    }

    #[test]
    fn small_gaps_that_add_up_do_not_go_unseen() {
        let pieces = (0..10).map(|which| piece(which * 105, 100)).collect();
        assert_eq!(runs(&mut line(), pieces), [(0, 500), (525, 500)]);
    }

    #[test]
    fn a_device_that_does_not_say_when_has_just_handed_it_over() {
        let pieces = vec![Piece { stamped: None, ..piece(40, 10) }, Piece { stamped: None, ..piece(52, 10) }];
        assert_eq!(runs(&mut line(), pieces), [(40, 20)]);
    }

    #[test]
    fn a_time_that_is_still_to_come_is_not_believed() {
        let early = |by: i64| Piece { stamped: Some(count(40 + by)), ..piece(40, 10) };
        assert_eq!(runs(&mut line(), vec![early(21)]), [(40, 10)]);
        assert_eq!(runs(&mut line(), vec![early(20)]), [(60, 10)]);
    }

    #[test]
    fn a_device_that_slept_begins_with_times_that_are_long_over() {
        let late = |begins: i64, by: i64| Piece { stamped: Some(count(begins - by)), ..piece(begins, 10) };
        let mut line = line();
        assert_eq!(runs(&mut line, vec![late(1000, 501), late(1010, 501)]), [(1000, 20)]);
        assert_eq!(runs(&mut line, vec![late(1020, 500)]), [(520, 10)]);
        assert_eq!(runs(&mut line, vec![late(3000, 900)]), [(2100, 10)], "and once awake it had to wait for somebody");
    }

    #[test]
    fn the_time_of_day_is_known_until_it_is_set_or_the_computer_sleeps() {
        let later = |ms: i64, moved: i64| HostClock { count: count(ms), epoch: START + ms + moved, ..CLOCK };
        assert!(CLOCK.agrees_with(&later(3_600_000, 0)));
        assert!(CLOCK.agrees_with(&later(5000, 999)));
        assert!(!CLOCK.agrees_with(&later(5000, 1000)));
        assert!(!CLOCK.agrees_with(&later(5000, -1000)));
    }
}
