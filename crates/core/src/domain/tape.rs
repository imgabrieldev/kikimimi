//! Where each piece of a side's sound goes in its file. Nothing marks the time in there: a sample is as late as there are
//! samples before it. So what was lost has to be there as silence, and what comes twice only once, or all after it would
//! be out of step with the other side and with who was seen speaking.

use super::EpochMs;

/// How far a piece may be from where the file has it. A device counts its samples by a clock of its own.
const SLACK_MS: i64 = 200;
/// More than this is not filled with silence. It begins another file, which says itself when it begins.
const LONGEST_SILENCE_MS: i64 = 10_000;

/// What becomes of a piece, in samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// It goes to the end of the file, behind so much silence and without so much of its own beginning.
    Here { silence: usize, without: usize },
    /// It begins another file.
    Apart,
}

/// One file of one side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tape {
    began: EpochMs,
    rate: u32,
    samples: i64,
}

impl Tape {
    /// `began` is when the first sample of the file was in the air.
    pub fn new(began: EpochMs, rate: u32) -> Self {
        Self { began, rate: rate.max(1), samples: 0 }
    }

    /// Finds the place of a piece of `count` samples, and takes it for written there.
    pub fn place(&mut self, at: EpochMs, rate: u32, count: usize) -> Place {
        let late = at - self.end();
        if rate != self.rate || late > LONGEST_SILENCE_MS {
            return Place::Apart;
        }
        let missing = if late.abs() < SLACK_MS { 0 } else { late * i64::from(self.rate) / 1000 };
        let silence = usize::try_from(missing).unwrap_or(0);
        let without = usize::try_from(-missing).unwrap_or(0).min(count);
        self.samples += (silence + count - without) as i64;
        Place::Here { silence, without }
    }

    /// When the next sample would be.
    fn end(&self) -> EpochMs {
        self.began + self.samples * 1000 / i64::from(self.rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: EpochMs = 1_000_000;
    const RATE: u32 = 48_000;
    const SECOND: usize = RATE as usize;

    /// A file that has its first second.
    fn begun() -> Tape {
        let mut tape = Tape::new(START, RATE);
        assert_eq!(tape.place(START, RATE, SECOND), Place::Here { silence: 0, without: 0 });
        tape
    }

    #[test]
    fn pieces_that_follow_each_other_stand_side_by_side() {
        let mut tape = begun();
        for late in [0, 150, SLACK_MS - 1, 1 - SLACK_MS] {
            let place = tape.clone().place(START + 1000 + late, RATE, SECOND);
            assert_eq!(place, Place::Here { silence: 0, without: 0 }, "{late}");
        }
        for second in 1..5 {
            tape.place(START + second * 1000, RATE, SECOND);
        }
        assert_eq!(tape.end(), START + 5000);
    }

    #[test]
    fn what_was_lost_is_there_as_silence() {
        let mut tape = begun();
        assert_eq!(tape.place(START + 1000 + SLACK_MS, RATE, SECOND), Place::Here { silence: 9600, without: 0 });
        assert_eq!(tape.end(), START + 2000 + SLACK_MS, "and what comes after it is in step again");
        let longest = tape.place(START + 2000 + SLACK_MS + LONGEST_SILENCE_MS, RATE, 1);
        assert_eq!(longest, Place::Here { silence: 10 * SECOND, without: 0 });
    }

    #[test]
    fn what_comes_twice_is_there_once() {
        let mut tape = begun();
        assert_eq!(tape.place(START + 700, RATE, SECOND), Place::Here { silence: 0, without: 14_400 });
        assert_eq!(tape.end(), START + 1700);
        assert_eq!(tape.place(START, RATE, SECOND), Place::Here { silence: 0, without: SECOND }, "all of it");
        assert_eq!(tape.end(), START + 1700);
    }

    #[test]
    fn a_long_silence_and_another_rate_begin_another_file() {
        let tape = begun();
        let place = |at: i64, rate| tape.clone().place(START + at, rate, SECOND);
        assert_eq!(place(1001 + LONGEST_SILENCE_MS, RATE), Place::Apart);
        assert_eq!(place(1000, 44_100), Place::Apart);
    }
}
