//! Both sides of a huddle and the film of it, from when somebody begins to listen until they stop. Each side opens and
//! closes its devices on a thread of its own, and the film has one too.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use objc2::rc::autoreleasepool;
use objc2_core_audio::AudioObjectID;

use super::super::film::{self, Filming, Sight};
use super::super::ring::Reader;
use super::super::runs::{HostClock, Line};
use super::super::threads::Threads;
use super::super::upkeep::{Busy, Choice, Tapped, Upkeep, OTHERS, USER};
use super::clock;
use super::device::Opened;
use super::microphone::{self, Microphone};
use super::permissions::{ask_for_sound, leave};
use super::picture::Film;
use super::processes::{slacks, Process};
use super::tap::{output, Tap, Taps};
use crate::adapters::driven::clock::SystemClock;
use crate::domain::huddle::{Caught, Heard, Side};
use crate::ports::driven::clock::Clock;
use crate::ports::driven::huddle_feed::{Leave, Need};

/// How often it is seen to that a side is heard.
const TURN: Duration = Duration::from_millis(500);
/// What seldom changes is only looked at once in so many turns.
const SELDOM: usize = 4;

/// The sound that was not taken away yet, of each device that was opened, from the first to the last.
type Lines = Arc<Mutex<Vec<(Line, Reader)>>>;

/// Where the huddle was last. Whoever looks at Slack's windows puts it there for the film.
pub type Place = Arc<Mutex<Option<Sight>>>;

pub struct Recording {
    threads: Threads,
    lines: Lines,
    filmed: Arc<Mutex<Caught>>,
}

impl Recording {
    /// `None` when the system gives no thread. `others_speak` is what Slack's window shows of the others.
    pub fn begin(taps: Taps, others_speak: Arc<AtomicBool>, place: Place) -> Option<Self> {
        let (mut threads, track) = (Threads::new(), Track::new());
        let lines = track.lines.clone();
        let mut others = Others::new(taps, track.clone(), others_speak);
        let mut user = User::new(track);
        threads.begin(TURN, move |turn| autoreleasepool(|_| others.tend(turn)))?;
        threads.begin(TURN, move |turn| autoreleasepool(|_| user.tend(turn)))?;
        let filmed = Arc::default();
        let mut filming = Filming::<Film>::new(Arc::clone(&filmed));
        let sight = move || *place.lock().expect("the place's lock");
        threads.begin(film::TURN, move |_| autoreleasepool(|_| filming.tend(SystemClock.now(), sight())))?;
        Some(Self { threads, lines, filmed })
    }

    pub fn caught(&self) -> Caught {
        caught(&self.lines, &self.filmed)
    }

    /// Gives what is left. A thread that hangs in the system is left behind, with nothing that another recording uses.
    pub fn stop(self) -> Caught {
        self.threads.stop();
        caught(&self.lines, &self.filmed)
    }
}

fn caught(lines: &Lines, filmed: &Mutex<Caught>) -> Caught {
    Caught { heard: heard(lines), ..std::mem::take(&mut *filmed.lock().expect("the film's lock")) }
}

/// Takes away what there is, and forgets the devices that are closed.
fn heard(lines: &Lines) -> Vec<Heard> {
    let mut heard = Vec::new();
    lines.lock().expect("the lines' lock").retain_mut(|(line, reader)| {
        let is_over = reader.is_over();
        heard.extend(line.heard(reader.read()));
        !is_over
    });
    heard
}

/// Where the sound of a side goes, and the times it goes by.
#[derive(Clone)]
struct Track {
    lines: Lines,
    began: Instant,
    clock: HostClock,
}

impl Track {
    fn new() -> Self {
        Self { lines: Lines::default(), began: Instant::now(), clock: clock::now() }
    }

    fn keep_time(&mut self) {
        let now = clock::now();
        if !self.clock.agrees_with(&now) {
            self.clock = now;
        }
    }

    /// Puts the sound of a device where it is taken away.
    fn connected<D>(&self, side: Side, opened: Result<Opened<D>, String>) -> Option<D> {
        match opened {
            Ok(Opened { device, rate, reader }) => {
                self.lines.lock().expect("the lines' lock").push((Line::new(side, rate, self.clock), reader));
                Some(device)
            }
            // The other side goes on, and this one is tried again. For whoever looks for what is wrong it is written
            // down, if there is a place for that.
            Err(why) => {
                let _ = writeln!(std::io::stderr(), "{why}");
                None
            }
        }
    }
}

/// What makes another tap of it when it changes.
#[derive(PartialEq)]
struct Played {
    tapped: Tapped<AudioObjectID>,
    /// A tap from before the user allowed it stays silent.
    may_hear: bool,
    clock: HostClock,
}

struct Others {
    taps: Taps,
    track: Track,
    speak: Arc<AtomicBool>,
    tapped: Tapped<AudioObjectID>,
    may_hear: bool,
    upkeep: Upkeep<Played, Tap>,
}

impl Others {
    fn new(taps: Taps, track: Track, speak: Arc<AtomicBool>) -> Self {
        Self { taps, track, speak, tapped: Tapped::default(), may_hear: false, upkeep: Upkeep::new(OTHERS) }
    }

    fn tend(&mut self, turn: usize) {
        if turn == 0 {
            ask_for_sound();
        }
        let slack = slacks();
        let is_looked_at = turn.is_multiple_of(SELDOM);
        if is_looked_at {
            self.may_hear = leave(Need::Sound) == Leave::Given;
        }
        let ids = |slack: &Vec<Process>| slack.iter().map(|process| process.id).collect();
        self.tapped.see(slack.as_ref().filter(|_| is_looked_at).map(ids), output());
        self.track.keep_time();
        let busy = match slack.iter().flatten().any(|process| process.plays) {
            true if self.speak.load(Ordering::Relaxed) => Busy::Speaks,
            true => Busy::Yes,
            false => Busy::No,
        };
        let Self { taps, track, tapped, may_hear, upkeep, .. } = self;
        let played = Played { tapped: tapped.clone(), may_hear: *may_hear, clock: track.clock };
        upkeep.tend(
            || track.began.elapsed(),
            Some(played).filter(|played| !played.tapped.processes.is_empty()),
            busy,
            |played| track.connected(Side::Others, Tap::open(*taps, &played.tapped.processes)),
        );
    }
}

/// The same for the microphone.
#[derive(PartialEq)]
struct Spoken {
    device: AudioObjectID,
    may_listen: bool,
    clock: HostClock,
}

struct User {
    track: Track,
    may_listen: bool,
    choice: Choice<AudioObjectID>,
    upkeep: Upkeep<Spoken, Microphone>,
}

impl User {
    fn new(track: Track) -> Self {
        Self { track, may_listen: false, choice: Choice::new(), upkeep: Upkeep::new(USER) }
    }

    fn tend(&mut self, turn: usize) {
        if turn.is_multiple_of(SELDOM) {
            self.may_listen = leave(Need::Microphone) == Leave::Given;
        }
        self.track.keep_time();
        let slack = slacks().unwrap_or_default();
        let listening = slack.iter().filter(|process| process.listens);
        let named: Vec<_> = listening.clone().flat_map(Process::microphones).collect();
        let device = self.choice.of(&named, microphone::usual(), |device| microphone::rate(device).is_some());
        let Self { track, may_listen, upkeep, .. } = self;
        upkeep.tend(
            || track.began.elapsed(),
            device.map(|device| Spoken { device, may_listen: *may_listen, clock: track.clock }),
            if listening.count() > 0 { Busy::Yes } else { Busy::No },
            |spoken| track.connected(Side::User, Microphone::open(spoken.device)),
        );
    }
}
