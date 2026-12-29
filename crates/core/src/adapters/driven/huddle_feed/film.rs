//! A film of the huddle's window, written while the huddle goes on. `ffmpeg` makes it out of pictures that are given to
//! it one after the other, and it is told nothing of the time: each of them stands for the same part of a second. So none
//! may be missing. Where nothing moved, or a picture came late, the last one is given again.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::frame::{Scene, PICTURE};
use crate::adapters::driven::ffmpeg::{Ffmpeg, Tools};
use crate::domain::huddle::{Caught, Shown};
use crate::domain::EpochMs;

/// Pictures a second. Faces and shared screens lose nothing that matters at this pace.
pub const PACE: i64 = 15;
/// How often it is seen to that the film goes on. Twice for each picture, so that none waits for long.
pub const TURN: Duration = Duration::from_millis(500 / PACE as u64);
/// From one picture that is whole to the next. What a crash leaves ends at one of them.
const WHOLE_EVERY: i64 = 2 * PACE;

/// How it is encoded. The first is the Mac's own encoder, which leaves the processor alone. Not every `ffmpeg` has it.
const WAYS: [&[&str]; 2] = [
    &["-c:v", "h264_videotoolbox", "-allow_sw", "1", "-realtime", "1", "-b:v", "2500k"],
    // It is told not to look ahead, or a crash costs the seconds that it still has in hand.
    &[
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-tune",
        "zerolatency",
        "-crf",
        "25",
        "-maxrate",
        "2500k",
        "-bufsize",
        "5M",
    ],
];

/// The window has to stand still for so long before it is aimed at: somebody may be moving its edge.
const STEADY_MS: i64 = 400;
/// How long after it could not be filmed that is tried again.
const AGAIN_MS: i64 = 5_000;
/// After so long without a picture, a window that is on no screen is taken for one that Slack does not draw any more.
const STILL_MS: i64 = 1_500;
/// One that is on a screen has longer. Where somebody moves it, it is not filmed for a moment, and still in sight.
const MOVES_MS: i64 = 5_000;
/// Slack tells where a part of its window stands a moment after it has drawn it there.
const TELLS_MS: i64 = 300;
/// How long nobody may have looked. After that nobody knows what stands there.
const UNSURE_MS: i64 = 1_500;
/// A film that is so far behind, as after the computer slept, does not catch up. Another one begins.
const BEHIND_MS: i64 = 5_000;
/// How long the film goes on while the window is out of sight. After that another one begins when it is back.
const AWAY_MS: i64 = 60_000;
/// So many pictures wait for an encoder that is behind. On a computer that is busy it takes some seconds to begin.
const ROOM: usize = 10 * PACE as usize;
/// With so many of them waiting, another one is only taken now and then. Each is three megabytes, unless it is the one
/// before again.
const MANY: i64 = PACE;
const NOW_AND_THEN_MS: i64 = 500;
/// How long the encoder may take for its last pictures while the call has the computer.
const PATIENCE: Duration = Duration::from_secs(10);

/// What came of a look at the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glance {
    /// There is another picture.
    Moved,
    Still,
    /// It gives no more of them.
    Over,
    /// The same, because the user said so.
    Refused,
}

/// What gives the pictures of a window.
pub trait Camera: Sized {
    /// Without one it says what a look at it would come to: `Over` when that cannot be filmed now, or `Refused`.
    fn aim(scene: &Scene) -> Result<Self, Glance>;
    /// Draws the newest picture, when there is one since the last time.
    fn glance(&mut self, picture: &mut Vec<u8>) -> Glance;
}

/// Where the huddle was when somebody looked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sight {
    pub at: EpochMs,
    pub scene: Scene,
}

/// A camera on a scene.
struct Aimed<C> {
    scene: Scene,
    camera: C,
    has_given: bool,
}

impl<C: Camera> Aimed<C> {
    fn glance(&mut self, picture: &mut Vec<u8>) -> Glance {
        let glance = self.camera.glance(picture);
        self.has_given |= glance == Glance::Moved;
        glance
    }
}

/// Follows the huddle's window and keeps the film going. While there is nothing to see it says so, and the film stands
/// still: whoever goes from one window to another all day would leave a hundred of them otherwise.
pub struct Filming<C> {
    tools: Option<Tools>,
    /// Where all of it waits until somebody takes it.
    made: Arc<Mutex<Caught>>,
    aimed: Option<Aimed<C>>,
    /// What to aim at next, and when.
    next: Option<(Option<Scene>, EpochMs)>,
    is_refused: bool,
    /// When the huddle was in sight last. `None` as long as there is no picture of it.
    seen_at: Option<EpochMs>,
    /// Since when the window is out of sight, after it was there.
    gone_at: Option<EpochMs>,
    /// The pictures that are not in the film yet, with when each of them came. In Slack's large window there may be a
    /// message where the huddle was a moment ago. So they wait here until somebody has looked again.
    waiting: VecDeque<(EpochMs, Picture)>,
    /// The one that is in the film.
    picture: Option<Picture>,
    /// When the camera was asked for one last.
    asked_at: EpochMs,
    film: Option<Film>,
    /// Those that are over, for as long as something of them is on its way.
    ending: Vec<Film>,
    films: usize,
    way: usize,
}

/// One that is given to the encoder many times is there once.
type Picture = Arc<Vec<u8>>;

impl<C: Camera> Filming<C> {
    pub fn new(made: Arc<Mutex<Caught>>) -> Self {
        Self {
            tools: Tools::find(),
            made,
            aimed: None,
            next: None,
            is_refused: false,
            seen_at: None,
            gone_at: None,
            waiting: VecDeque::new(),
            picture: None,
            asked_at: 0,
            film: None,
            ending: Vec::new(),
            films: 0,
            way: usize::from(cfg!(not(target_os = "macos"))),
        }
    }

    /// For somebody who comes back every [`TURN`].
    pub fn tend(&mut self, now: EpochMs, sight: Option<Sight>) {
        if self.tools.is_none() || self.is_refused {
            return;
        }
        let is_sure = sight.is_some_and(|sight| now - sight.at < UNSURE_MS);
        let sight = sight.filter(|sight| is_sure || !sight.scene.is_part);
        let is_docked = sight.is_some_and(|sight| sight.scene.is_docked);
        self.ending.retain(|film| !film.is_over());
        self.aim(now, sight.map(|sight| sight.scene));
        let mut picture = Vec::new();
        let is_due = is_docked
            || self.film.as_ref().is_none_or(|film| film.waiting() < MANY)
            || !(0..NOW_AND_THEN_MS).contains(&(now - self.asked_at));
        let glance = self.aimed.as_mut().filter(|_| is_due).map(|aimed| aimed.glance(&mut picture));
        // What comes of a window in the Dock is no picture of the huddle.
        let glance = glance.filter(|glance| !is_docked || *glance != Glance::Moved);
        if is_due {
            self.asked_at = now;
        }
        match glance {
            Some(Glance::Moved) => self.waiting.push_back((now, Arc::new(picture))),
            Some(Glance::Refused) => self.is_refused = true,
            Some(Glance::Over) => {
                let rest =
                    |aimed: Aimed<C>| (Some(aimed.scene), now + if aimed.has_given { STEADY_MS } else { AGAIN_MS });
                self.next = self.aimed.take().map(rest);
            }
            Some(Glance::Still) | None => {}
        }
        // macOS has a window drawn for whoever films the screen that it is on. Where nothing moves there, nothing is
        // missing.
        let is_on_screen = is_sure && sight.is_some_and(|sight| sight.scene.screen.is_some());
        let is_shown = is_on_screen && self.aimed.as_ref().is_some_and(|aimed| aimed.has_given);
        if glance == Some(Glance::Moved) || is_shown {
            self.seen_at = Some(now);
        }
        self.tell(now, is_on_screen);
        if self.is_refused || self.gone_at.is_some_and(|at| now - at >= AWAY_MS) {
            self.end();
            // Whatever comes next has nothing to do with it.
            self.picture = None;
        } else if self.seen_at.is_some() {
            let looked = sight.filter(|_| self.is_aimed_at_a_part()).map(|sight| sight.at - TELLS_MS);
            self.go_on(looked.unwrap_or(now));
        }
    }

    /// Says when the huddle went out of sight, and when it is back.
    fn tell(&mut self, now: EpochMs, is_on_screen: bool) {
        let Some(seen_at) = self.seen_at else { return };
        // One that comes back is in sight again with its first picture.
        let patience = if is_on_screen && self.gone_at.is_none() { MOVES_MS } else { STILL_MS };
        let is_there = !self.is_refused && now - seen_at < patience;
        if is_there == self.gone_at.is_none() {
            return;
        }
        self.gone_at = (!is_there).then_some(seen_at);
        self.made.lock().expect("the film's lock").sights.push((seen_at, is_there));
    }

    fn is_aimed_at_a_part(&self) -> bool {
        self.aimed.as_ref().is_some_and(|aimed| aimed.scene.is_part)
    }

    /// Turns the camera to where the huddle is. Until it is there the one before goes on, unless something else may
    /// stand before that one now.
    fn aim(&mut self, now: EpochMs, scene: Option<Scene>) {
        if self.aimed.as_ref().map(|aimed| aimed.scene) == scene {
            self.next = None;
            return;
        }
        // ⚠️ The camera stays on a window that goes to the Dock. Once nobody films it there, macOS 26 takes it for one that
        // nobody sees, also when it is back, and Slack's page stands still from then on.
        if scene.is_some_and(|scene| scene.is_docked) {
            self.next = None;
            self.waiting.clear();
            return;
        }
        let is_known = self.next.is_some_and(|(next, _)| next == scene);
        if !is_known {
            let is_first = self.aimed.is_none() && self.next.is_none();
            self.next = Some((scene, if is_first { now } else { now + STEADY_MS }));
        }
        if self.is_aimed_at_a_part() {
            self.aimed = None;
            self.waiting.clear();
        }
        if self.next.is_some_and(|(_, at)| now < at) {
            return;
        }
        self.next = Some((scene, now + AGAIN_MS));
        let aimed = scene.map(|scene| C::aim(&scene).map(|camera| Aimed { scene, camera, has_given: false }));
        self.is_refused = matches!(aimed, Some(Err(Glance::Refused)));
        self.aimed = aimed.and_then(Result::ok);
        self.waiting.clear();
        // A film that goes on keeps the picture it has until there is one of the other window.
        if self.film.is_none() {
            (self.seen_at, self.picture) = (None, None);
        }
    }

    /// Gives the film every picture that is due until then.
    fn go_on(&mut self, until: EpochMs) {
        if self.film.as_ref().is_some_and(|film| (until - film.end()).abs() >= BEHIND_MS) {
            self.end();
        }
        if self.film.is_none() {
            self.see(until);
            self.begin(until);
        }
        while let Some(due) = self.film.as_ref().map(Film::end).filter(|due| *due <= until) {
            self.see(due);
            let Some((film, picture)) = self.film.as_mut().zip(self.picture.as_ref()) else { return };
            match film.take(picture) {
                Ok(()) => {}
                // It gets the same picture when there is room.
                Err(TrySendError::Full(_)) => return,
                Err(TrySendError::Disconnected(_)) => {
                    // It gave up without a single picture, so it is done in the other way from here on.
                    self.way += usize::from(!film.has_made.load(Ordering::Relaxed));
                    return self.end();
                }
            }
        }
    }

    /// Takes the last picture that came until then.
    fn see(&mut self, until: EpochMs) {
        while self.waiting.front().is_some_and(|(at, _)| *at <= until) {
            self.picture = self.waiting.pop_front().map(|(_, picture)| picture);
        }
    }

    fn begin(&mut self, now: EpochMs) {
        let Some((tools, way)) = self.tools.as_ref().zip(WAYS.get(self.way)) else { return };
        if self.picture.is_some() {
            self.film = Film::begin(tools, way, self.films, now, self.made.clone()).ok();
            self.films += 1;
        }
    }
}

impl<C> Filming<C> {
    fn end(&mut self) {
        if let Some(mut film) = self.film.take() {
            film.pictures_go_to = None;
            self.ending.push(film);
        }
    }
}

/// The last pictures are still on their way when nobody wants the film any more.
impl<C> Drop for Filming<C> {
    fn drop(&mut self) {
        self.end();
        let began = Instant::now();
        while began.elapsed() < PATIENCE && !self.ending.iter().all(Film::is_over) {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// One file of it. `ffmpeg` gets its pictures on a thread, and what it makes is taken from it on another: neither the
/// camera nor what comes after this film waits for it.
struct Film {
    from: EpochMs,
    pictures: i64,
    /// Without this it comes to its end.
    pictures_go_to: Option<SyncSender<Picture>>,
    /// How many of them `ffmpeg` has.
    taken: Arc<AtomicI64>,
    has_made: Arc<AtomicBool>,
    hearing: JoinHandle<()>,
    /// It goes with the film.
    _ffmpeg: Ffmpeg,
}

impl Film {
    fn begin(tools: &Tools, way: &[&str], number: usize, from: EpochMs, made: Arc<Mutex<Caught>>) -> io::Result<Self> {
        let mut command = tools.ffmpeg();
        let size = format!("{}x{}", PICTURE.width, PICTURE.height);
        command.args(["-f", "rawvideo", "-pixel_format", "nv12", "-video_size", &size]);
        command.args(["-framerate", &PACE.to_string(), "-i", "pipe:0"]);
        command.args(["-vf", "setparams=range=tv:colorspace=bt709:color_primaries=bt709:color_trc=bt709"]);
        // Without pictures that need a later one, the first is at the very beginning of the file.
        command.args(way).args(["-bf", "0", "-g", &WHOLE_EVERY.to_string()]);
        // Every piece holds by itself, so what is there after a crash can be played.
        command.args(["-movflags", "frag_keyframe+empty_moov+default_base_moof", "-flush_packets", "1"]);
        command.args(["-f", "mp4", "pipe:1"]);
        let mut ffmpeg = Ffmpeg::start(command.stdin(Stdio::piped()).stdout(Stdio::piped()))?;
        let pipes = &mut ffmpeg.running.0;
        let (mut stdin, mut stdout) = pipes.stdin.take().zip(pipes.stdout.take()).expect("they were asked for");
        let (pictures_go_to, pictures) = sync_channel::<Picture>(ROOM);
        let (taken, has_made) = (Arc::<AtomicI64>::default(), Arc::<AtomicBool>::default());
        let count = taken.clone();
        thread::spawn(move || {
            for picture in pictures {
                if stdin.write_all(&picture).is_err() {
                    return;
                }
                count.fetch_add(1, Ordering::Relaxed);
            }
        });
        let (count, has) = (taken.clone(), has_made.clone());
        let hearing = thread::spawn(move || {
            let mut bytes = vec![0; 1 << 16];
            while let Ok(many @ 1..) = stdout.read(&mut bytes) {
                has.store(true, Ordering::Relaxed);
                let (to, bytes) = (after(from, count.load(Ordering::Relaxed)), bytes[..many].to_vec());
                let shown = Shown { film: number, from, to, size: PICTURE, bytes };
                made.lock().expect("the film's lock").shown.push(shown);
            }
        });
        let pictures_go_to = Some(pictures_go_to);
        Ok(Self { from, pictures: 0, pictures_go_to, taken, has_made, hearing, _ffmpeg: ffmpeg })
    }

    /// Until when it goes, which is when the next picture is due.
    fn end(&self) -> EpochMs {
        after(self.from, self.pictures)
    }

    fn take(&mut self, picture: &Picture) -> Result<(), TrySendError<Picture>> {
        let Some(pictures_go_to) = &self.pictures_go_to else { return Ok(()) };
        pictures_go_to.try_send(picture.clone())?;
        self.pictures += 1;
        Ok(())
    }

    /// How many pictures `ffmpeg` does not have yet.
    fn waiting(&self) -> i64 {
        self.pictures - self.taken.load(Ordering::Relaxed)
    }

    /// Nothing more comes of it.
    fn is_over(&self) -> bool {
        self.hearing.is_finished()
    }
}

/// So many pictures after a moment.
fn after(from: EpochMs, pictures: i64) -> EpochMs {
    from + pictures * 1000 / PACE
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use super::super::frame::{black, Area, Screen};
    use super::*;

    const START: EpochMs = 1_798_036_200_000;
    const TURN_MS: i64 = TURN.as_millis() as i64;
    /// How often somebody looks where the huddle is.
    const LOOK_MS: i64 = 250;

    const SCREEN: Screen = Screen { number: 1, area: Area { x: 0.0, y: 0.0, width: 1440.0, height: 900.0 } };
    const WINDOW: Area = Area { x: 40.0, y: 25.0, width: 900.0, height: 800.0 };

    /// A huddle with a window of its own.
    fn whole(window: u32) -> Option<Scene> {
        Some(Scene::new(window, WINDOW, None, &[SCREEN]))
    }

    /// The same window, hidden or on another desktop.
    fn away(window: u32) -> Option<Scene> {
        Some(Scene::new(window, WINDOW, None, &[]))
    }

    fn docked(window: u32) -> Option<Scene> {
        Some(Scene::docked(window, WINDOW))
    }

    /// The huddle in Slack's large window, so far from its edge.
    fn part(x: f64) -> Option<Scene> {
        let huddle = Area { x: WINDOW.x + x, y: WINDOW.y, width: 500.0, height: 300.0 };
        Some(Scene::new(7, WINDOW, Some(huddle), &[SCREEN]))
    }

    /// What a window gives at a moment, and what was asked of it.
    #[derive(Default)]
    struct Desk {
        /// Nothing when it cannot be filmed.
        gives: Option<Glance>,
        light: u8,
        aimed: Vec<Scene>,
        /// How often it was asked for a picture.
        asked: usize,
    }

    thread_local! {
        static DESK: RefCell<Desk> = RefCell::default();
    }

    fn desk<T>(change: impl FnOnce(&mut Desk) -> T) -> T {
        DESK.with(|desk| change(&mut desk.borrow_mut()))
    }

    /// All of the window is as bright as the desk says.
    struct Fake;

    impl Camera for Fake {
        fn aim(scene: &Scene) -> Result<Self, Glance> {
            desk(|desk| {
                desk.aimed.push(*scene);
                match desk.gives {
                    None => Err(Glance::Over),
                    Some(Glance::Refused) => Err(Glance::Refused),
                    Some(_) => Ok(Self),
                }
            })
        }

        fn glance(&mut self, picture: &mut Vec<u8>) -> Glance {
            desk(|desk| {
                let light = desk.light;
                desk.asked += 1;
                *picture = black();
                picture[..(PICTURE.width * PICTURE.height) as usize].fill(light);
                desk.gives.unwrap_or(Glance::Over)
            })
        }
    }

    struct Bench {
        filming: Filming<Fake>,
        made: Arc<Mutex<Caught>>,
        now: EpochMs,
        /// What somebody saw when they looked last.
        sight: Option<Sight>,
        looked_at: EpochMs,
        /// Here the time goes faster than it does for `ffmpeg`, and so it waits for that.
        waits: bool,
    }

    /// A film from when to when it goes, and how bright its pictures are, with how many one after the other are alike.
    type Watched = (i64, i64, Vec<(i64, i64)>);

    impl Bench {
        fn new() -> Self {
            let made = Arc::default();
            DESK.with(|desk| *desk.borrow_mut() = Desk::default());
            let filming = Filming::new(Arc::clone(&made));
            Self { filming, made, now: START, sight: None, looked_at: 0, waits: true }
        }

        /// With an `ffmpeg` that does something else first.
        fn with(folder: &Path, first: &str) -> Self {
            let script = format!("#!/bin/sh\n{first}\nexec ffmpeg \"$@\"\n");
            // Another process writes it. What this one writes can still be open in one that it starts, and is not run
            // then.
            let write = "cd \"$1\" && printf %s \"$2\" > ffmpeg && chmod +x ffmpeg && ln -s ffmpeg ffprobe";
            assert!(Command::new("sh").args(["-c", write, "sh"]).arg(folder).arg(script).status().unwrap().success());
            let mut bench = Self::new();
            bench.filming.tools = Tools::of(folder);
            bench.waits = false;
            bench
        }

        /// So many milliseconds in which the huddle is there and gives this, as bright as that.
        fn goes(&mut self, ms: i64, scene: Option<Scene>, gives: Option<Glance>, light: u8) {
            desk(|desk| (desk.gives, desk.light) = (gives, light));
            let until = self.now + ms;
            while self.now < until {
                if self.now - self.looked_at >= LOOK_MS {
                    self.looked_at = self.now;
                    self.sight = scene.map(|scene| Sight { at: self.now, scene });
                }
                self.filming.tend(self.now, self.sight);
                self.now += TURN_MS;
                let is_behind = |film: &Film| film.waiting() > 2 && !film.is_over();
                while self.waits && self.filming.film.as_ref().is_some_and(is_behind) {
                    thread::sleep(Duration::from_millis(1));
                }
            }
        }

        /// As if it had gone out of sight a minute before it did.
        fn is_long_away(&mut self) {
            *self.filming.gone_at.as_mut().unwrap() -= 60_000;
        }

        /// When the window went out of sight, and when it was back.
        fn sights(&self) -> Vec<(i64, bool)> {
            self.made.lock().unwrap().sights.iter().map(|(at, is_there)| (at - START, *is_there)).collect()
        }

        fn films(self) -> Vec<Watched> {
            let Self { filming, made, .. } = self;
            drop(filming);
            let mut made = std::mem::take(&mut made.lock().unwrap().shown);
            made.sort_by_key(|piece| piece.film);
            made.chunk_by(|one, other| one.film == other.film).map(watched).collect()
        }
    }

    /// `ffmpeg` opens it as anybody would, and tells how bright each picture is.
    fn watched(pieces: &[Shown]) -> Watched {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("film.mp4");
        fs::write(&file, pieces.iter().flat_map(|piece| piece.bytes.clone()).collect::<Vec<_>>()).unwrap();
        let mut command = Command::new("ffmpeg");
        command.args(["-v", "error", "-i"]).arg(&file);
        let out = command.args(["-vf", "scale=2:2", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-"]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let lights: Vec<i64> = out.stdout.chunks(6).map(|dots| i64::from(dots[0])).collect();
        let alike = lights.chunk_by(|one, other| (one - other).abs() < 9);
        let runs = alike.map(|run| (run[run.len() / 2], run.len() as i64)).collect();
        let last = pieces.last().unwrap();
        assert!(pieces.iter().all(|piece| piece.from == last.from && piece.size == PICTURE));
        assert!(pieces.is_sorted_by_key(|piece| piece.to));
        (last.from - START, last.to - START, runs)
    }

    /// Whether a run is as bright as that, and has as many pictures as there are in so many milliseconds.
    fn is((light, count): (i64, i64), expected: i64, ms: i64) -> bool {
        (light - expected).abs() < 5 && (count - ms * PACE / 1000).abs() <= 2
    }

    /// What was aimed at, one after the other.
    fn aimed() -> Vec<Option<Scene>> {
        desk(|desk| desk.aimed.iter().copied().map(Some).collect())
    }

    #[test]
    fn a_film_goes_on_as_long_as_the_huddle_and_changes_when_the_window_does() {
        let mut b = Bench::new();
        b.goes(2000, None, None, 0);
        b.goes(1000, whole(7), Some(Glance::Moved), 60);
        // Nothing moves in it, and it is still there.
        b.goes(3000, whole(7), Some(Glance::Still), 60);
        b.goes(1000, whole(7), Some(Glance::Moved), 180);
        assert_eq!((aimed(), b.sights()), (vec![whole(7)], vec![]));
        let films = b.films();
        assert_eq!(films.len(), 1, "{films:?}");
        let (from, to, runs) = &films[0];
        assert!((2000..2000 + LOOK_MS + 2 * TURN_MS).contains(from) && (to - 7000).abs() < 200, "{from} {to}");
        let missing = from - 2000;
        assert!(runs.len() == 2 && is(runs[0], 60, 4000 - missing) && is(runs[1], 180, 1000), "{runs:?}");
    }

    #[test]
    fn a_window_that_is_put_away_is_out_of_sight_until_it_is_back() {
        let mut b = Bench::new();
        b.goes(1000, whole(7), Some(Glance::Moved), 60);
        b.goes(3000, whole(7), Some(Glance::Still), 60);
        b.goes(3000, away(7), Some(Glance::Still), 60);
        // It is on the screen again, and there is no picture of it yet.
        b.goes(1000, whole(7), Some(Glance::Still), 60);
        b.goes(2000, whole(7), Some(Glance::Moved), 180);
        assert_eq!(aimed(), [whole(7), away(7), whole(7)]);
        let sights = b.sights();
        assert_eq!(sights.iter().map(|(_, is_there)| *is_there).collect::<Vec<_>>(), [false, true], "{sights:?}");
        assert!((4000..4300).contains(&sights[0].0) && (8000..8100).contains(&sights[1].0), "{sights:?}");
        let films = b.films();
        let back = 10_000 - sights[1].0;
        assert!(films.len() == 1 && films[0].2.len() == 2 && is(films[0].2[1], 180, back), "{films:?}");
    }

    #[test]
    fn a_window_in_the_dock_keeps_its_camera_and_nothing_of_it_is_in_the_film() {
        for scene in [whole(7), part(0.0)] {
            let mut b = Bench::new();
            b.goes(2000, docked(7), Some(Glance::Moved), 180);
            assert!(aimed().is_empty(), "there is nothing to see of it yet");
            b.goes(2000, scene, Some(Glance::Moved), 60);
            // A picture of a part waits until somebody has looked again.
            b.goes(100, scene, Some(Glance::Moved), 60);
            for _ in 0..2 {
                // Until somebody looks, it is still where it was.
                b.goes(300, docked(7), Some(Glance::Still), 60);
                b.goes(3000, docked(7), Some(Glance::Moved), 180);
                b.goes(2000, scene, Some(Glance::Moved), 60);
            }
            assert_eq!(aimed(), [scene], "it is the same camera all the time");
            let sights: Vec<_> = b.sights().iter().map(|(_, is_there)| *is_there).collect();
            assert_eq!(sights, [false, true, false, true]);
            let films = b.films();
            assert!(films.len() == 1 && films[0].2.len() == 1, "{films:?}");
        }
    }

    #[test]
    fn what_waited_when_the_window_went_to_the_dock_is_in_no_film() {
        let mut b = Bench::new();
        b.goes(2000, part(0.0), Some(Glance::Moved), 60);
        // There is a message where the huddle was, and Slack has not said so yet.
        b.goes(100, part(0.0), Some(Glance::Moved), 180);
        b.goes(1000, docked(7), Some(Glance::Still), 180);
        b.goes(2000, part(0.0), Some(Glance::Moved), 60);
        let films = b.films();
        assert!(films.len() == 1 && films[0].2.len() == 1, "{films:?}");
    }

    #[test]
    fn a_window_that_was_long_in_the_dock_has_another_film_from_the_same_camera() {
        let mut b = Bench::new();
        b.goes(2000, whole(7), Some(Glance::Moved), 60);
        b.goes(2000, docked(7), Some(Glance::Still), 60);
        b.is_long_away();
        b.goes(2000, docked(7), Some(Glance::Moved), 180);
        assert!(b.filming.film.is_none());
        b.goes(2000, whole(7), Some(Glance::Moved), 100);
        assert_eq!(aimed(), [whole(7)]);
        let films = b.films();
        let lights: Vec<Vec<_>> = films.iter().map(|(.., runs)| runs.iter().map(|run| run.0 / 20).collect()).collect();
        assert_eq!(lights, [[3], [5]], "{films:?}");
    }

    #[test]
    fn one_that_slack_goes_on_drawing_out_of_sight_is_filmed_there() {
        let mut b = Bench::new();
        b.goes(1000, whole(7), Some(Glance::Moved), 60);
        b.goes(4000, away(7), Some(Glance::Moved), 180);
        assert_eq!((aimed(), b.sights()), (vec![whole(7), away(7)], vec![]));
        let films = b.films();
        assert!(films.len() == 1 && films[0].2.len() == 2, "{films:?}");
    }

    #[test]
    fn after_a_minute_out_of_sight_another_film_begins() {
        let mut b = Bench::new();
        b.goes(1000, whole(7), Some(Glance::Moved), 60);
        b.goes(4000, None, Some(Glance::Still), 60);
        b.goes(2000, whole(8), Some(Glance::Moved), 60);
        let away = b.now;
        b.goes(2000, None, Some(Glance::Still), 60);
        assert!(b.filming.film.is_some());
        b.is_long_away();
        b.goes(2000, None, Some(Glance::Still), 60);
        assert!(b.filming.film.is_none());
        b.goes(2000, part(0.0), Some(Glance::Moved), 180);
        assert_eq!(aimed(), [whole(7), whole(8), part(0.0)]);
        let sights: Vec<_> = b.sights().iter().map(|(at, is_there)| (at + START - away, *is_there)).collect();
        let near = [(-6000, false), (-2000, true), (0, false), (4000, true)];
        let is_near = |((at, is), (near, expected)): (&(i64, bool), &(i64, bool))| {
            is == expected && (*near - 100..near + 800).contains(at)
        };
        assert!(sights.len() == near.len() && sights.iter().zip(&near).all(is_near), "{sights:?}");
        let films = b.films();
        assert!(films.len() == 2 && films[1].2.len() == 1 && is(films[1].2[0], 180, 1300), "{films:?}");
    }

    #[test]
    fn a_film_after_a_long_time_begins_with_a_picture_of_its_own() {
        let hidden = Some(Scene::new(7, WINDOW, Some(Area { width: 500.0, ..WINDOW }), &[]));
        let mut b = Bench::new();
        b.goes(1000, hidden, Some(Glance::Moved), 60);
        b.goes(2000, hidden, Some(Glance::Still), 60);
        b.is_long_away();
        b.goes(100, hidden, Some(Glance::Still), 60);
        b.goes(1500, hidden, Some(Glance::Moved), 180);
        assert_eq!(aimed(), [hidden]);
        let films = b.films();
        let lights: Vec<Vec<_>> = films.iter().map(|(.., runs)| runs.iter().map(|run| run.0 / 50).collect()).collect();
        assert_eq!(lights, [[1], [3]], "{films:?}");
    }

    #[test]
    fn what_is_on_its_way_is_aimed_at_when_it_stands_still() {
        // For a while it is as good as in sight. Then the film has stood still for too long.
        for (steps, sights) in [(7, vec![]), (28, vec![false, true])] {
            let mut b = Bench::new();
            b.goes(1000, part(0.0), Some(Glance::Moved), 60);
            for step in 1..=steps {
                b.goes(LOOK_MS, part(f64::from(step)), Some(Glance::Moved), 60);
            }
            assert_eq!(aimed(), [part(0.0)]);
            b.goes(1500, part(f64::from(steps)), Some(Glance::Moved), 180);
            assert_eq!(aimed(), [part(0.0), part(f64::from(steps))]);
            assert_eq!(b.sights().iter().map(|(_, is_there)| *is_there).collect::<Vec<_>>(), sights);
            let films = b.films();
            assert!(films.len() == 1 && films[0].2.len() == 2, "{films:?}");
        }
    }

    #[test]
    fn nothing_is_in_a_film_that_came_to_stand_where_the_huddle_was() {
        for after in [None, part(300.0), whole(8)] {
            let mut b = Bench::new();
            b.goes(2000, part(0.0), Some(Glance::Moved), 60);
            // Somebody closed it. There is a message in its place, and Slack says so late. Then nobody looks for a
            // moment.
            b.goes(TELLS_MS, part(0.0), Some(Glance::Moved), 180);
            b.goes(LOOK_MS + 2 * TURN_MS, after, Some(Glance::Moved), 180);
            b.goes(2000, after, Some(Glance::Moved), 100);
            let films = b.films();
            let lights: Vec<_> = films.iter().flat_map(|film| &film.2).map(|(light, _)| *light).collect();
            assert!(lights.iter().all(|light| (light - 180).abs() > 20), "{after:?} {films:?}");
            assert_eq!(lights.len(), 1 + usize::from(after.is_some()), "{after:?} {films:?}");
        }
    }

    #[test]
    fn when_nobody_looks_a_part_is_filmed_no_longer_and_a_window_is() {
        for (scene, lights) in [(part(0.0), 1), (whole(7), 2)] {
            let mut b = Bench::new();
            b.goes(2000, scene, Some(Glance::Moved), 60);
            for (light, gives) in [(180, Glance::Moved), (180, Glance::Still)] {
                desk(|desk| (desk.light, desk.gives) = (light, Some(gives)));
                for _ in 0..4000 / TURN_MS {
                    b.filming.tend(b.now, b.sight);
                    b.now += TURN_MS;
                }
            }
            assert!(b.filming.waiting.is_empty() && b.filming.aimed.is_some() == (lights == 2));
            // Nobody knows whether the one that stands still is still there.
            assert_eq!(b.sights().len(), 1, "{:?}", b.sights());
            let films = b.films();
            assert!(films.len() == 1 && films[0].2.len() == lights, "{films:?}");
        }
    }

    #[test]
    fn what_cannot_be_filmed_is_tried_again_and_what_the_user_refused_is_not() {
        let mut b = Bench::new();
        b.goes(11_000, whole(7), None, 60);
        assert_eq!(aimed().len(), 3, "every five seconds");
        b.goes(6000, whole(7), Some(Glance::Moved), 60);
        desk(|desk| desk.aimed.clear());
        b.goes(66, whole(7), Some(Glance::Over), 60);
        b.goes(2000, whole(7), Some(Glance::Moved), 60);
        assert_eq!(aimed().len(), 1, "it was over by itself");
        b.goes(66, whole(7), Some(Glance::Refused), 60);
        b.goes(9000, whole(8), Some(Glance::Moved), 60);
        assert_eq!(aimed().len(), 1);
        assert_eq!(b.sights().last().map(|(_, is_there)| *is_there), Some(false));
        let films = b.films();
        assert!(films.last().unwrap().1 < 19_500, "{films:?}");
        let mut b = Bench::new();
        b.goes(11_000, whole(7), Some(Glance::Refused), 60);
        assert_eq!(aimed().len(), 1, "macOS may ask the user each time");
    }

    #[test]
    fn after_the_computer_slept_another_film_begins() {
        let mut b = Bench::new();
        b.goes(2000, whole(7), Some(Glance::Moved), 60);
        b.now += 3_600_000;
        b.goes(1000, whole(7), Some(Glance::Moved), 60);
        // Somebody put the clock right.
        b.now -= 1_800_000;
        b.looked_at = 0;
        b.goes(1000, whole(7), Some(Glance::Moved), 60);
        let films: Vec<_> = b.films().iter().map(|(from, to, _)| (from / 100, (to - from) / 100)).collect();
        assert_eq!(films.len(), 3, "{films:?}");
        assert!(films.iter().all(|(_, length)| (9..=21).contains(length)), "{films:?}");
    }

    #[test]
    fn an_encoder_that_gives_nothing_makes_room_for_the_other_one() {
        let folder = tempfile::tempdir().unwrap();
        // On a Mac it would work.
        let mut b = Bench::with(folder.path(), r#"case "$*" in *h264_videotoolbox*) exit 1 ;; esac"#);
        (b.waits, b.filming.way) = (true, 0);
        b.goes(1000, whole(7), Some(Glance::Moved), 60);
        assert_eq!(b.filming.way, 1, "there is nothing from the Mac's");
        b.goes(2000, whole(7), Some(Glance::Moved), 60);
        let films = b.films();
        assert!(films.len() == 1 && films[0].1 - films[0].0 > 1800, "{films:?}");
    }

    /// Holds an `ffmpeg` up until the file is there. It does not wait forever.
    fn until(file: &Path) -> String {
        format!("i=0; while [ ! -e '{}' ] && [ $i -lt 200 ]; do sleep 0.1; i=$((i + 1)); done", file.display())
    }

    #[test]
    fn an_encoder_that_begins_late_holds_up_nobody() {
        let folder = tempfile::tempdir().unwrap();
        let begins = folder.path().join("begins");
        let mut b = Bench::with(folder.path(), &until(&begins));
        b.goes(3000, whole(7), Some(Glance::Moved), 60);
        b.goes(3000, whole(7), Some(Glance::Moved), 180);
        assert_eq!(b.filming.film.as_ref().unwrap().waiting(), b.filming.film.as_ref().unwrap().pictures);
        let asked = desk(|desk| desk.asked);
        assert!(asked < 60, "the camera was asked {asked} times in six seconds");
        fs::write(begins, "").unwrap();
        let films = b.films();
        let [(_, _, runs)] = &films[..] else { panic!("{films:?}") };
        // The other one is taken a little later than usual.
        let late = runs[0].1 * 1000 / PACE - 3000;
        assert!(runs.len() == 2 && is(runs[1], 180, 3000 - late) && late < NOW_AND_THEN_MS + 100, "{films:?}");
    }

    #[test]
    fn what_is_drawn_in_the_dock_is_taken_out_of_the_camera_while_the_encoder_is_behind_too() {
        let folder = tempfile::tempdir().unwrap();
        let begins = folder.path().join("begins");
        let mut b = Bench::with(folder.path(), &until(&begins));
        b.goes(3000, whole(7), Some(Glance::Moved), 60);
        b.goes(500, docked(7), Some(Glance::Moved), 180);
        desk(|desk| desk.asked = 0);
        b.goes(2000, docked(7), Some(Glance::Moved), 180);
        let asked = desk(|desk| desk.asked);
        assert!(asked > 20, "it was asked {asked} times in two seconds, and what is left in it comes later");
        fs::write(begins, "").unwrap();
    }

    #[test]
    fn one_that_does_not_begin_has_room_for_so_many_and_makes_way_for_another() {
        let folder = tempfile::tempdir().unwrap();
        let [was, begins] = ["was", "begins"].map(|name| folder.path().join(name));
        let first = format!("if mkdir '{}' 2> /dev/null; then {}; fi", was.display(), until(&begins));
        let mut b = Bench::with(folder.path(), &first);
        let way = b.filming.way;
        b.goes(17_000, whole(7), Some(Glance::Moved), 60);
        assert!(b.filming.waiting.len() < 3, "{} are waiting", b.filming.waiting.len());
        assert_eq!((b.filming.films, b.filming.way), (2, way), "it did not give up, so there is nothing wrong with it");
        fs::write(begins, "").unwrap();
        // A computer that is busy takes longer for so many than anybody waits when a huddle is over.
        let began = Instant::now();
        while !b.filming.ending.iter().all(Film::is_over) && began.elapsed() < Duration::from_secs(60) {
            thread::sleep(Duration::from_millis(10));
        }
        let films: Vec<_> = b.films().iter().map(|(from, to, _)| (from / 1000, (to - from) / 1000)).collect();
        assert_eq!(films, [(0, ROOM as i64 / PACE), (15, 1)]);
    }

    #[test]
    fn fifteen_pictures_are_a_second_after_an_hour_too() {
        assert_eq!([1, 15, 54_000].map(|pictures| after(START, pictures) - START), [66, 1000, 3_600_000]);
    }

    #[test]
    fn what_a_crash_leaves_of_a_film_can_be_watched() {
        let mut b = Bench::new();
        b.goes(5000, whole(7), Some(Glance::Moved), 60);
        thread::sleep(Duration::from_secs(2));
        b.goes(66, whole(7), Some(Glance::Moved), 60);
        let pieces = b.made.lock().unwrap().clone();
        let (_, _, runs) = watched(&pieces.shown);
        assert_eq!(runs[0].1, 2 * WHOLE_EVERY, "all but what comes after the last whole picture");
    }
}
