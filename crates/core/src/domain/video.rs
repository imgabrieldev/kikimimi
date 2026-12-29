//! How good a video of a call can be, and in how many files, for what a channel takes.

use serde::{Deserialize, Serialize};

use super::OffsetMs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// A piece of the call, from one moment to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stretch {
    pub from: OffsetMs,
    pub to: OffsetMs,
}

impl Stretch {
    pub fn length(&self) -> OffsetMs {
        self.to - self.from
    }
}

/// These in the order in which they begin, and one for those that have no more than `gap` between them.
pub fn joined(stretches: impl IntoIterator<Item = Stretch>, gap: OffsetMs) -> Vec<Stretch> {
    let mut all: Vec<Stretch> = stretches.into_iter().collect();
    all.sort_by_key(|stretch| stretch.from);
    let mut joined: Vec<Stretch> = Vec::new();
    for next in all {
        match joined.last_mut() {
            Some(last) if next.from - last.to <= gap => last.to = last.to.max(next.to),
            _ => joined.push(next),
        }
    }
    joined
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub frame: Size,
    /// The most the picture may take, in bits a second. A still picture takes less.
    pub picture_bits: u32,
    /// One file for each.
    pub parts: Vec<Stretch>,
    /// No file may have more bytes than this.
    pub limit: u64,
}

/// Faces and shared screens lose nothing that matters at this pace, and it halves what 30 would take.
pub const PICTURES_A_SECOND: u32 = 15;
/// One voice after another, in one channel.
pub const SOUND_BITS: u32 = 48_000;
/// How many seconds of its bits a picture may spend ahead of time. It is what a file can pass its average by.
pub const AHEAD_SECONDS: u32 = 4;

/// More than this is not seen in a call.
const BEST_BITS: i64 = 1_200_000;
/// Less than this and a face is a blur. The call is cut in more files before it gets there.
const LEAST_BITS: i64 = 110_000;

/// The frames, from the best, and the bits a second from which each looks better than the next one.
const FRAMES: [(i64, Size); 3] = [
    (350_000, Size { width: 1280, height: 720 }),
    (180_000, Size { width: 960, height: 540 }),
    (0, Size { width: 768, height: 432 }),
];

/// How to make a stretch of the call. `limit` is the most bytes a file may have.
pub fn plan(stretch: Stretch, limit: u64) -> Plan {
    let length = stretch.length().max(1);
    // What holds the streams together takes a little too.
    let bits = i64::try_from(limit).unwrap_or(i64::MAX / 1000).min(i64::MAX / 1_000_000) * 8 / 100 * 96;
    let ahead = i64::from(AHEAD_SECONDS) * 1000;
    let longest = (bits * 1000 / (LEAST_BITS + i64::from(SOUND_BITS)) - ahead).max(60_000);
    let count = (length + longest - 1) / longest;
    let each = (length + count - 1) / count;
    let picture = (bits * 1000 / (each + ahead) - i64::from(SOUND_BITS)).clamp(LEAST_BITS / 2, BEST_BITS);
    let frame = FRAMES.iter().find(|(from, _)| picture >= *from).map_or(FRAMES[2].1, |(_, size)| *size);
    let cut = |i: i64| stretch.from + (i * each).min(length);
    let parts = (0..count).map(|i| Stretch { from: cut(i), to: cut(i + 1) }).collect();
    Plan { frame, picture_bits: picture as u32, parts, limit }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;
    const MINUTE: OffsetMs = 60_000;

    /// A whole call.
    fn plan(length: OffsetMs, limit: u64) -> Plan {
        super::plan(Stretch { from: 0, to: length }, limit)
    }

    #[test]
    fn stretches_that_are_near_are_one() {
        let joined = |gap| {
            let all = [(5000, 6000), (0, 3000), (1000, 2000), (3400, 4000)].map(|(from, to)| Stretch { from, to });
            joined(all, gap).into_iter().map(|one| (one.from, one.to)).collect::<Vec<_>>()
        };
        assert_eq!(joined(0), [(0, 3000), (3400, 4000), (5000, 6000)]);
        assert_eq!(joined(400), [(0, 4000), (5000, 6000)]);
        assert_eq!(joined(1000), [(0, 6000)]);
    }

    /// The most bytes the plan lets its longest file have.
    fn heaviest(plan: &Plan) -> u64 {
        let seconds = plan.parts.iter().map(Stretch::length).max().unwrap() / 1000 + i64::from(AHEAD_SECONDS);
        (i64::from(plan.picture_bits + SOUND_BITS) * seconds / 8) as u64
    }

    #[test]
    fn a_daily_fits_one_file_where_files_are_small() {
        let plan = plan(15 * MINUTE, 20 * MIB);
        assert_eq!(plan.parts, [Stretch { from: 0, to: 15 * MINUTE }]);
        assert!(heaviest(&plan) <= 20 * MIB);
    }

    #[test]
    fn a_long_call_is_cut_before_its_picture_is_a_blur() {
        let plan = plan(61 * MINUTE, 20 * MIB);
        assert_eq!(plan.parts.len(), 4);
        assert!(i64::from(plan.picture_bits) >= LEAST_BITS);
        assert!(heaviest(&plan) <= 20 * MIB);
        assert_eq!(plan.parts[0].from, 0);
        assert!(plan.parts.windows(2).all(|two| two[0].to == two[1].from), "nothing is lost between two files");
        assert_eq!(plan.parts[3].to, 61 * MINUTE);
    }

    #[test]
    fn where_there_is_room_the_picture_is_as_good_as_it_gets_and_no_better() {
        let plan = plan(60 * MINUTE, 1_000_000_000);
        assert_eq!((plan.parts.len(), plan.frame), (1, FRAMES[0].1));
        assert_eq!(i64::from(plan.picture_bits), BEST_BITS);
        assert_eq!(super::plan(plan.parts[0], u64::MAX).parts.len(), 1);
    }

    #[test]
    fn the_frame_shrinks_with_the_bits() {
        let frames: Vec<u32> = [4, 9, 16].map(|minutes| plan(minutes * MINUTE, 20 * MIB).frame.height).to_vec();
        assert_eq!(frames, [720, 540, 432]);
    }

    #[test]
    fn what_is_left_of_a_call_is_cut_where_it_would_have_been() {
        let whole = plan(61 * MINUTE, 20 * MIB);
        let rest = super::plan(Stretch { from: whole.parts[1].from, to: 61 * MINUTE }, 20 * MIB);
        assert_eq!(rest.parts, whole.parts[1..]);
    }

    #[test]
    fn a_call_of_no_length_is_still_one_file() {
        assert_eq!(plan(0, 20 * MIB).parts, [Stretch { from: 0, to: 1 }]);
    }
}
