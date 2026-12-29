//! Between the thread on which a device hands over its sound and the one that takes it away. The first belongs to the
//! system and may wait for nothing, so there is no lock here, nothing is allocated once it is made, and a run that
//! finds no room is gone. The time of the next one tells how much that was.

use std::sync::atomic::{AtomicI16, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

/// How much sound there is room for. It is taken away about once a second.
const SECONDS: usize = 30;
/// A device hands over some hundreds of samples at a time. With fewer than this in each run the marks are full first.
const SAMPLES_A_MARK: usize = 64;

/// Sound that came in one go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// When its first sample was in the air, by the computer's own count. `None` when the device does not say.
    pub stamped: Option<u64>,
    /// When it was handed over, by the same count.
    pub arrived: u64,
    pub samples: Vec<i16>,
}

/// How much a device has given since it was opened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Given {
    pub samples: u64,
    /// Those that are not exactly zero. A living microphone always has some noise in it.
    pub sounds: u64,
    /// The last one of those. A sound that ends by itself has faded by then.
    pub last: i16,
}

struct Mark {
    /// Zero when the device does not say.
    stamped: AtomicU64,
    arrived: AtomicU64,
    count: AtomicU32,
}

struct Ring {
    samples: Box<[AtomicI16]>,
    marks: Box<[Mark]>,
    /// How many marks there ever were. A run is there for the reader once its mark is counted here.
    marked: AtomicUsize,
    /// How many marks and samples were ever taken away. Their places are free again.
    marks_taken: AtomicUsize,
    samples_taken: AtomicUsize,
    given: AtomicU64,
    sounds: AtomicU64,
    last: AtomicI16,
}

/// For the device's thread.
pub struct Writer {
    ring: Arc<Ring>,
    marked: usize,
    written: usize,
}

/// For whoever takes the sound away.
pub struct Reader {
    ring: Arc<Ring>,
    marks_taken: usize,
    samples_taken: usize,
}

/// For whoever watches over the device.
pub struct Gauge(Arc<Ring>);

pub fn ring(rate: u32) -> (Writer, Reader, Gauge) {
    with_room(rate as usize * SECONDS)
}

fn with_room(samples: usize) -> (Writer, Reader, Gauge) {
    let mark = |_| Mark { stamped: AtomicU64::new(0), arrived: AtomicU64::new(0), count: AtomicU32::new(0) };
    let ring = Arc::new(Ring {
        samples: (0..samples).map(|_| AtomicI16::new(0)).collect(),
        marks: (0..samples.div_ceil(SAMPLES_A_MARK)).map(mark).collect(),
        marked: AtomicUsize::new(0),
        marks_taken: AtomicUsize::new(0),
        samples_taken: AtomicUsize::new(0),
        given: AtomicU64::new(0),
        sounds: AtomicU64::new(0),
        last: AtomicI16::new(0),
    });
    let writer = Writer { ring: ring.clone(), marked: 0, written: 0 };
    let reader = Reader { ring: ring.clone(), marks_taken: 0, samples_taken: 0 };
    (writer, reader, Gauge(ring))
}

impl Writer {
    /// Puts a run in as a whole, or nothing of it.
    pub fn write(&mut self, stamped: Option<u64>, arrived: u64, run: impl ExactSizeIterator<Item = f32>) {
        let ring = &*self.ring;
        let count = run.len();
        let has_room = self.marked - ring.marks_taken.load(Ordering::Acquire) < ring.marks.len()
            && self.written + count - ring.samples_taken.load(Ordering::Acquire) <= ring.samples.len();
        let (before, after) = ring.samples.split_at(self.written % ring.samples.len());
        let mut places = after.iter().chain(before).take(if has_room { count } else { 0 });
        let mut sounds = 0;
        for sample in run {
            let kept = in_16_bits(sample);
            if sample != 0.0 {
                sounds += 1;
                ring.last.store(kept, Ordering::Relaxed);
            }
            if let Some(place) = places.next() {
                place.store(kept, Ordering::Relaxed);
            }
        }
        ring.given.fetch_add(count as u64, Ordering::Relaxed);
        ring.sounds.fetch_add(sounds, Ordering::Relaxed);
        if count == 0 || !has_room {
            return;
        }
        let mark = &ring.marks[self.marked % ring.marks.len()];
        mark.stamped.store(stamped.unwrap_or(0), Ordering::Relaxed);
        mark.arrived.store(arrived, Ordering::Relaxed);
        mark.count.store(count as u32, Ordering::Relaxed);
        self.written += count;
        self.marked += 1;
        ring.marked.store(self.marked, Ordering::Release);
    }
}

/// Louder than there is room for is as loud as there is room for.
fn in_16_bits(sample: f32) -> i16 {
    (sample * 32_768.0).round() as i16
}

impl Reader {
    /// Whether nothing more can come. What is in there can still be read.
    pub fn is_over(&mut self) -> bool {
        Arc::get_mut(&mut self.ring).is_some()
    }

    pub fn read(&mut self) -> Vec<Piece> {
        let marked = self.ring.marked.load(Ordering::Acquire);
        let pieces = (self.marks_taken..marked).map(|mark| self.piece(mark)).collect();
        self.marks_taken = marked;
        self.ring.samples_taken.store(self.samples_taken, Ordering::Release);
        self.ring.marks_taken.store(self.marks_taken, Ordering::Release);
        pieces
    }

    fn piece(&mut self, mark: usize) -> Piece {
        let ring = &*self.ring;
        let mark = &ring.marks[mark % ring.marks.len()];
        let count = mark.count.load(Ordering::Relaxed) as usize;
        let (before, after) = ring.samples.split_at(self.samples_taken % ring.samples.len());
        let samples = after.iter().chain(before).take(count).map(|sample| sample.load(Ordering::Relaxed)).collect();
        self.samples_taken += count;
        let stamped = Some(mark.stamped.load(Ordering::Relaxed)).filter(|stamped| *stamped > 0);
        Piece { stamped, arrived: mark.arrived.load(Ordering::Relaxed), samples }
    }
}

impl Gauge {
    pub fn given(&self) -> Given {
        Given {
            samples: self.0.given.load(Ordering::Relaxed),
            sounds: self.0.sounds.load(Ordering::Relaxed),
            last: self.0.last.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run of `count` samples that says with each of them which run it is.
    fn run(which: i16, count: usize) -> impl ExactSizeIterator<Item = f32> {
        (0..count).map(move |_| f32::from(which) / 32_768.0)
    }

    fn piece(which: i16, count: usize) -> Piece {
        let time = which.unsigned_abs().into();
        Piece { stamped: Some(time), arrived: time + 5, samples: vec![which; count] }
    }

    fn write(writer: &mut Writer, which: i16, count: usize) {
        let time = which.unsigned_abs().into();
        writer.write(Some(time), time + 5, run(which, count));
    }

    #[test]
    fn what_goes_in_comes_out_once_and_in_order() {
        let (mut writer, mut reader, _) = ring(48_000);
        assert_eq!(reader.read(), []);
        write(&mut writer, 1, 512);
        write(&mut writer, 2, 480);
        assert_eq!(reader.read(), [piece(1, 512), piece(2, 480)]);
        assert_eq!(reader.read(), []);
        writer.write(None, 7, run(3, 1));
        assert_eq!(reader.read(), [Piece { stamped: None, arrived: 7, samples: vec![3] }]);
    }

    #[test]
    fn a_sound_is_kept_in_16_bits_and_cut_where_it_is_too_loud() {
        let (mut writer, mut reader, _) = ring(48_000);
        writer.write(None, 1, [0.0, 0.5, -0.5, 1.0, -1.0, 7.0, -7.0, f32::NAN].into_iter());
        assert_eq!(reader.read()[0].samples, [0, 16_384, -16_384, 32_767, -32_768, 32_767, -32_768, 0]);
        writer.write(None, 1, [0.4, 0.6, -0.4, -0.6].map(|faint| faint / 32_768.0).into_iter());
        assert_eq!(reader.read()[0].samples, [0, 1, 0, -1], "to the nearest one");
    }

    #[test]
    fn it_begins_again_at_its_start() {
        let (mut writer, mut reader, _) = with_room(100);
        for which in 1..50 {
            write(&mut writer, which, 60);
            assert_eq!(reader.read(), [piece(which, 60)], "{which}");
        }
    }

    #[test]
    fn a_run_without_room_is_gone_and_the_next_one_has_its_own_time() {
        let (mut writer, mut reader, _) = with_room(1000);
        write(&mut writer, 1, 600);
        write(&mut writer, 2, 401);
        write(&mut writer, 3, 400);
        write(&mut writer, 4, 1);
        assert_eq!(reader.read(), [piece(1, 600), piece(3, 400)]);
        write(&mut writer, 5, 1000);
        assert_eq!(reader.read(), [piece(5, 1000)]);
    }

    #[test]
    fn a_run_without_a_mark_for_it_is_gone_too() {
        let (mut writer, mut reader, _) = with_room(3 * SAMPLES_A_MARK);
        for which in 1..=4 {
            write(&mut writer, which, 1);
        }
        assert_eq!(reader.read(), [piece(1, 1), piece(2, 1), piece(3, 1)]);
        write(&mut writer, 5, 1);
        assert_eq!(reader.read(), [piece(5, 1)]);
    }

    #[test]
    fn a_run_of_nothing_takes_no_mark() {
        let (mut writer, mut reader, _) = with_room(SAMPLES_A_MARK);
        write(&mut writer, 1, 0);
        write(&mut writer, 2, 1);
        assert_eq!(reader.read(), [piece(2, 1)]);
    }

    #[test]
    fn it_has_room_for_half_a_minute() {
        let (mut writer, mut reader, _) = ring(8_000);
        for _ in 0..31 {
            write(&mut writer, 1, 8_000);
        }
        assert_eq!(reader.read().len(), 30);
    }

    #[test]
    fn what_was_given_counts_even_when_it_found_no_room() {
        let (mut writer, _reader, gauge) = with_room(100);
        assert_eq!(gauge.given(), Given::default());
        writer.write(None, 1, [0.0, -0.0, 1e-9].into_iter());
        assert_eq!(gauge.given(), Given { samples: 3, sounds: 1, last: 0 });
        write(&mut writer, 1, 200);
        assert_eq!(gauge.given(), Given { samples: 203, sounds: 201, last: 1 });
        writer.write(None, 1, [0.5, -0.5, 0.0].into_iter());
        writer.write(None, 1, [0.0; 3].into_iter());
        assert_eq!(gauge.given().last, -16_384, "zeros after a sound leave it as it was");
    }

    #[test]
    fn it_is_over_when_the_device_is_closed() {
        let (mut writer, mut reader, gauge) = ring(48_000);
        write(&mut writer, 1, 10);
        assert!(!reader.is_over());
        drop(writer);
        drop(gauge);
        assert!(reader.is_over());
        assert_eq!(reader.read(), [piece(1, 10)], "what was in there is still there");
    }

    #[test]
    fn two_threads_can_use_it_at_once() {
        const RUNS: usize = 30_000;
        /// So many runs always find room, so none of them may be missing.
        const AHEAD: usize = 20;
        let (mut writer, mut reader, gauge) = with_room(AHEAD * 100);
        let count = |which: usize| 1 + which % 100;
        let taken = Arc::new(AtomicUsize::new(0));
        let taken_there = taken.clone();
        let writing = std::thread::spawn(move || {
            for which in 1..=RUNS {
                while which - taken_there.load(Ordering::Relaxed) > AHEAD {
                    std::thread::yield_now();
                }
                write(&mut writer, which as i16, count(which));
            }
        });
        let mut which = 0;
        let mut is_written = false;
        while !is_written {
            is_written = writing.is_finished();
            for one in reader.read() {
                which += 1;
                assert_eq!(
                    one,
                    piece(which as i16, count(which)),
                    "each is whole, in its place and with its own times"
                );
            }
            taken.store(which, Ordering::Relaxed);
            std::thread::yield_now();
        }
        assert_eq!(which, RUNS);
        let all: usize = (1..=RUNS).map(count).sum();
        assert_eq!(gauge.given().samples, all as u64);
    }
}
