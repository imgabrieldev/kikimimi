//! What is in the picture of a recording's one video, moment by moment. Everybody who is there has a tile, as in the
//! player: their camera, or their face where they have none on. A shared screen is one more camera to the recorder, and
//! here it gets the room. The film of a huddle's window has everybody in it already, and nothing stands beside that.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use super::faces::Face;
use super::feed::TrackMedia;
use super::recording::{CameraOff, Recording, Track};
use super::video::{Size, Stretch};
use super::OffsetMs;

const GAP: u32 = 4;
/// Changes closer than this are one change: cameras never begin in the same instant.
const LEAST_SHOT_MS: OffsetMs = 1_000;
/// A face that comes or goes is not in sight at once when something else changed less than this before. Each change
/// starts a program, and in a call of many somebody always comes or goes.
const LEAST_FACES_MS: OffsetMs = 5_000;
/// How much of the width, in hundredths, the cameras take beside a shared screen.
const BESIDE_SCREEN: u32 = 18;
/// More tiles than these are too small to tell who is in them. Beside a shared screen they are in one column.
const MOST: usize = 16;
const MOST_BESIDE_SCREEN: usize = 6;
/// The shape of a tile without a camera, which is that of most cameras.
const FACE: Size = Size { width: 16, height: 9 };
/// A camera gives many pictures a second. This long without one and it was turned off, though its file goes on.
const OFF_MS: OffsetMs = 10_000;
/// Who turns the camera on keeps it for longer than this. A file with less at a time is a screen, where a picture comes
/// when something moves.
const LEAST_ON_MS: OffsetMs = 15_000;

/// What a file turned out to have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    size: Size,
    /// When there is something to see in it, in the file's own time.
    seen: Vec<Stretch>,
    length: OffsetMs,
}

impl Look {
    /// `pictures` has the moment of each one in the file, in order, and `length` is how long the file says it is.
    pub fn of(size: Size, length: OffsetMs, pictures: &[OffsetMs]) -> Self {
        let last = pictures.last().copied().unwrap_or(0);
        let whole = Stretch { from: 0, to: length.max(last) };
        let mut seen = vec![whole];
        for two in pictures.windows(2).filter(|two| two[1] - two[0] >= OFF_MS) {
            seen.last_mut().expect("there is always the first").to = two[0];
            seen.push(Stretch { from: two[1], to: whole.to });
        }
        if whole.to - last >= OFF_MS {
            seen.last_mut().expect("there is always the first").to = last;
        }
        let on = seen.iter().map(Stretch::length).sum::<OffsetMs>() / seen.len() as OffsetMs;
        if is_screen(size) || on < LEAST_ON_MS {
            seen = vec![whole];
        }
        Self { size, seen, length: whole.to }
    }
}

/// When each camera was off although its file goes on. The player has only a file that stands still, and no way to know
/// why.
pub fn cameras_off(recording: &Recording, looks: &BTreeMap<String, Look>) -> Vec<CameraOff> {
    let of_a_track = |track: &Track| {
        let look = looks.get(&track.name)?;
        let ends = look.seen.iter().map(|seen| seen.to);
        let begins = look.seen.iter().skip(1).map(|seen| seen.from).chain([look.length]);
        let holes = ends.zip(begins).filter(|(from, to)| from < to);
        let off =
            |(from, to)| CameraOff { track: track.name.clone(), from: track.offset + from, to: track.offset + to };
        Some(holes.map(off).collect::<Vec<_>>())
    };
    recording.tracks.iter().filter_map(of_a_track).flatten().collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shows {
    Camera {
        file: String,
        /// The moment of the file that the shot begins at. Below zero when the file begins after it.
        at: OffsetMs,
    },
    /// The person's picture, or their initials.
    Face,
    /// How many more there are than have a tile.
    More(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub shows: Shows,
    /// Which of the faces it is of. `None` for a shared screen, and for a camera that nobody is known to have.
    pub who: Option<usize>,
    pub name: String,
    pub place: Place,
}

/// A stretch of the call in which the same tiles are in sight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shot {
    pub from: OffsetMs,
    pub to: OffsetMs,
    pub tiles: Vec<Tile>,
}

impl Shot {
    /// Whether nothing is in another place than in the other one, whenever each of them begins.
    fn looks_like(&self, tiles: &[Tile]) -> bool {
        let is_same = |(one, other): (&Tile, &Tile)| match (&one.shows, &other.shows) {
            (Shows::Camera { file, .. }, Shows::Camera { file: other_file, .. }) => {
                (file, &one.name) == (other_file, &other.name)
            }
            _ => one == other,
        };
        self.tiles.len() == tiles.len() && self.tiles.iter().zip(tiles).all(is_same)
    }
}

/// A picture that somebody's camera or screen gives at a moment.
struct Seen<'a> {
    file: &'a Track,
    size: Size,
    name: String,
}

/// Who or what is to have a tile. Without a picture it is a face.
struct Sitter<'a> {
    seen: Option<Seen<'a>>,
    who: Option<usize>,
    name: String,
}

impl Sitter<'_> {
    fn is_window(&self) -> bool {
        self.seen.as_ref().is_some_and(|seen| seen.file.media == TrackMedia::Window)
    }

    fn is_screen(&self) -> bool {
        self.seen.as_ref().is_some_and(|seen| is_screen(seen.size))
    }

    fn size(&self) -> Size {
        self.seen.as_ref().map_or(FACE, |seen| seen.size)
    }

    fn shows(&self, from: OffsetMs) -> Shows {
        let camera = |seen: &Seen| Shows::Camera { file: seen.file.file_name(), at: from - seen.file.offset };
        self.seen.as_ref().map_or(Shows::Face, camera)
    }
}

/// `looks` has every file that can be read, by the name of its track. The others are left out.
pub fn shots(
    recording: &Recording,
    looks: &BTreeMap<String, Look>,
    faces: &[Face],
    own_name: &str,
    frame: Size,
) -> Vec<Shot> {
    let (length, own_names) = (recording.duration, recording.own_names(own_name));
    let mut shots: Vec<Shot> = Vec::new();
    for (from, settled) in changes(recording, looks, faces) {
        let seen = seen_at(recording, looks, own_name, settled);
        let tiles = tiles(sitters(seen, faces, &own_names, settled), faces, from, frame);
        match shots.last_mut() {
            Some(before) if before.looks_like(&tiles) => {}
            last => {
                if let Some(before) = last {
                    before.to = from;
                }
                shots.push(Shot { from, to: length, tiles });
            }
        }
    }
    shots
}

/// When the picture changes, and when each change has settled.
fn changes(recording: &Recording, looks: &BTreeMap<String, Look>, faces: &[Face]) -> Vec<(OffsetMs, OffsetMs)> {
    let both_ends = |stretch: Stretch| [stretch.from, stretch.to];
    let cameras = recording.tracks.iter().flat_map(|track| seen_of(recording, track, looks)).flat_map(both_ends);
    let names = recording.tiles.iter().map(|name| recording.named_from(name));
    let people = faces.iter().flat_map(|face| face.here.iter().copied()).flat_map(both_ends);
    let mut moments: Vec<_> = cameras.chain(names).map(|at| (at, false)).chain(people.map(|at| (at, true))).collect();
    let is_in_time = |at: OffsetMs| at > 0 && at <= recording.duration - LEAST_SHOT_MS;
    moments.retain(|(at, _)| is_in_time(*at));
    moments.sort_unstable();
    let mut changes = vec![(0, 0)];
    // When a face that has to wait is in sight. Another change before that shows it too.
    let mut due = None;
    for (at, can_wait) in moments {
        if let Some(due) = due.take_if(|due| *due <= at) {
            changes.push((due, due));
        }
        let last = changes.last_mut().expect("there is always the first");
        if at - last.0 < LEAST_SHOT_MS {
            last.1 = at;
        } else if can_wait && last.0 > 0 && at - last.0 < LEAST_FACES_MS {
            due = Some(last.0 + LEAST_FACES_MS);
        } else {
            due = None;
            changes.push((at, at));
        }
    }
    changes.extend(due.filter(|due| is_in_time(*due)).map(|due| (due, due)));
    changes
}

/// When a track has something to see, in the call's time.
fn seen_of<'a>(
    recording: &'a Recording,
    track: &'a Track,
    looks: &'a BTreeMap<String, Look>,
) -> impl Iterator<Item = Stretch> + 'a {
    let look = looks.get(&track.name).filter(|_| track.media != TrackMedia::Sound);
    let in_the_call = move |seen: &Stretch| Stretch { from: track.offset + seen.from, to: track.offset + seen.to };
    // The film of a window goes on while the window is out of sight, with the picture that was the last one.
    let gone = if track.media == TrackMedia::Window { &recording.window_gone[..] } else { &[] };
    look.into_iter().flat_map(|look| &look.seen).map(in_the_call).flat_map(|seen| without(seen, gone))
}

/// What the others leave of a stretch. They are in order and apart from each other.
fn without(whole: Stretch, others: &[Stretch]) -> Vec<Stretch> {
    let ends = others.iter().map(|other| other.from).chain([whole.to]);
    let begins = [whole.from].into_iter().chain(others.iter().map(|other| other.to));
    let left = begins.zip(ends).map(|(from, to)| Stretch { from: from.max(whole.from), to: to.min(whole.to) });
    left.filter(|left| left.from < left.to).collect()
}

/// Who is in sight at a moment. A tile is one picture, however many files it has.
fn seen_at<'a>(
    recording: &'a Recording,
    looks: &BTreeMap<String, Look>,
    own_name: &str,
    at: OffsetMs,
) -> Vec<Seen<'a>> {
    let mut seen: Vec<Seen> = Vec::new();
    for file in &recording.tracks {
        if !seen_of(recording, file, looks).any(|seen| (seen.from..seen.to).contains(&at)) {
            continue;
        }
        let own = file.media == TrackMedia::OwnCamera;
        let named = |name: &&super::recording::TileName| name.tile == file.tile() && recording.named_from(name) <= at;
        let name = match recording.tiles.iter().rfind(named) {
            _ if own => own_name.to_string(),
            known => known.map(|tile| tile.name.clone()).unwrap_or_default(),
        };
        let one = Seen { file, size: looks[&file.name].size, name };
        let same = |other: &Seen| {
            // Only one of the user's own cameras is on at a time, and a screen they share is not one of them.
            let own_too = own && other.file.media == TrackMedia::OwnCamera;
            other.file.tile() == file.tile() || own_too && is_screen(other.size) == is_screen(one.size)
        };
        // The later file of a tile is the recorder that was started again.
        match seen.iter().position(same) {
            Some(place) => seen[place] = one,
            None => seen.push(one),
        }
    }
    seen
}

/// Cameras give 16:9 or 4:3, upright on a phone, and never more than 1280x720 in Meet.
pub fn is_screen(size: Size) -> bool {
    let (long, short) = (size.width.max(size.height), size.width.min(size.height));
    let is = |a: u32, b: u32| (long * b).abs_diff(short * a) * 50 <= short * a;
    long * short > 1280 * 720 || !(is(16, 9) || is(4, 3))
}

/// Who has a tile at a moment, in the order in which they came. A camera that nobody is known to have is after them.
fn sitters<'a>(seen: Vec<Seen<'a>>, faces: &[Face], own_names: &[&str], at: OffsetMs) -> Vec<Sitter<'a>> {
    let of_a_picture = |seen: Seen<'a>| {
        // The user can be in the call twice, and their other device is one more camera there.
        let is_own = seen.file.media == TrackMedia::OwnCamera || own_names.contains(&seen.name.as_str());
        let is_theirs = |face: &Face| if is_own { face.is_user } else { !face.is_user && face.name == seen.name };
        let who = faces.iter().position(is_theirs).filter(|_| !is_screen(seen.size));
        Sitter { who, name: seen.name.clone(), seen: Some(seen) }
    };
    let mut sitters: Vec<Sitter> = seen.into_iter().map(of_a_picture).collect();
    if sitters.iter().any(Sitter::is_window) {
        sitters.retain(Sitter::is_window);
        return sitters;
    }
    for (who, face) in faces.iter().enumerate().filter(|(_, face)| is_among(at, &face.here)) {
        if !sitters.iter().any(|sitter| sitter.who == Some(who)) {
            sitters.push(Sitter { who: Some(who), name: face.name.clone(), seen: None });
        }
    }
    sitters.sort_by_key(|sitter| sitter.who.unwrap_or(usize::MAX));
    sitters
}

fn is_among(at: OffsetMs, stretches: &[Stretch]) -> bool {
    stretches.iter().any(|stretch| (stretch.from..stretch.to).contains(&at))
}

fn tiles(mut sitters: Vec<Sitter>, faces: &[Face], from: OffsetMs, frame: Size) -> Vec<Tile> {
    let left_out = make_room(&mut sitters, faces);
    let count = sitters.len() + usize::from(left_out > 0);
    let mut places = places(&sitters, count as u32, frame).into_iter();
    let mut tile = |shows, size, who, name| Tile {
        shows,
        who,
        name,
        place: within(places.next().expect("there is one for each"), size),
    };
    let mut tiles: Vec<Tile> =
        sitters.into_iter().map(|one| tile(one.shows(from), one.size(), one.who, one.name)).collect();
    if left_out > 0 {
        tiles.push(tile(Shows::More(left_out), FACE, None, String::new()));
    }
    tiles
}

/// Leaves out who has no room, and says how many they are. Who has a camera on stays before who has none, and then who
/// speaks the most in the whole call.
fn make_room(sitters: &mut Vec<Sitter>, faces: &[Face]) -> usize {
    let most = if sitters.iter().any(Sitter::is_screen) { 1 + MOST_BESIDE_SCREEN } else { MOST };
    if sitters.len() <= most {
        return 0;
    }
    let spoken = |who: usize| faces[who].speaks.iter().map(Stretch::length).sum::<OffsetMs>();
    let weight = |one: &Sitter| (one.is_screen(), one.seen.is_some(), one.who.map_or(0, spoken));
    let mut by_weight: Vec<usize> = (0..sitters.len()).collect();
    by_weight.sort_by_key(|i| Reverse(weight(&sitters[*i])));
    // One tile is for the number of the others.
    let left_out = by_weight.split_off(most - 1);
    let mut place = 0..;
    sitters.retain(|_| place.next().is_some_and(|i| !left_out.contains(&i)));
    left_out.len()
}

fn places(sitters: &[Sitter], count: u32, frame: Size) -> Vec<Place> {
    if count < 2 {
        return vec![Place { x: 0, y: 0, width: frame.width, height: frame.height }; count as usize];
    }
    match sitters.iter().rposition(Sitter::is_screen) {
        Some(screen) => around(screen as u32, count, frame),
        None => grid(count, frame),
    }
}

/// Every tile the same size, and the last row in the middle.
fn grid(count: u32, frame: Size) -> Vec<Place> {
    let columns = (1..=count).find(|n| n * n >= count).unwrap_or(1);
    let rows = count.div_ceil(columns);
    let width = even((frame.width - GAP * (columns + 1)) / columns);
    let height = even((frame.height - GAP * (rows + 1)) / rows);
    let place = |i: u32| {
        let (column, row) = (i % columns, i / columns);
        let here = if row == rows - 1 { count - row * columns } else { columns };
        let indent = (frame.width - here * width - (here + 1) * GAP) / 2;
        Place { x: even(indent + GAP + column * (width + GAP)), y: even(GAP + row * (height + GAP)), width, height }
    };
    (0..count).map(place).collect()
}

/// The screen large, and the others in a column at its right.
fn around(screen: u32, count: u32, frame: Size) -> Vec<Place> {
    let beside = count - 1;
    let width = even(frame.width * BESIDE_SCREEN / 100);
    let height = even(((frame.height - GAP * (beside + 1)) / beside).min(width * 9 / 16));
    let x = even(frame.width - width - GAP);
    let place = |i: u32| {
        if i == screen {
            return Place { x: GAP, y: GAP, width: even(x - 2 * GAP), height: even(frame.height - 2 * GAP) };
        }
        let row = if i < screen { i } else { i - 1 };
        Place { x, y: even(GAP + row * (height + GAP)), width, height }
    };
    (0..count).map(place).collect()
}

/// The largest a picture gets in its room without changing its shape, in the middle of it.
fn within(room: Place, size: Size) -> Place {
    let (across, down) = (u64::from(size.width.max(1)), u64::from(size.height.max(1)));
    let (most_across, most_down) = (u64::from(room.width), u64::from(room.height));
    let (width, height) = if across * most_down > most_across * down {
        (room.width, even((most_across * down / across) as u32).max(2))
    } else {
        (even((most_down * across / down) as u32).max(2), room.height)
    };
    Place { x: even(room.x + (room.width - width) / 2), y: even(room.y + (room.height - height) / 2), width, height }
}

/// Colour has half the picture's resolution, so nothing can start or end at an odd place.
fn even(n: u32) -> u32 {
    n / 2 * 2
}

#[cfg(test)]
mod tests {
    use super::super::meeting::MeetingCode;
    use super::*;

    const FRAME: Size = Size { width: 1280, height: 720 };
    const CAMERA: Size = Size { width: 640, height: 360 };
    const SCREEN: Size = Size { width: 1920, height: 1080 };

    fn every_second(from: OffsetMs, to: OffsetMs) -> Vec<OffsetMs> {
        (from..=to).step_by(1000).collect()
    }

    #[derive(Clone)]
    struct Call(Recording, BTreeMap<String, Look>, Vec<Face>);

    impl Call {
        fn of(length: OffsetMs) -> Self {
            let mut recording = Recording::begin(MeetingCode::parse("aaa-aaaa-aaa").unwrap(), String::new(), 0);
            recording.duration = length;
            Self(recording, BTreeMap::new(), Vec::new())
        }

        fn file(mut self, name: &str, media: TrackMedia, size: Size, from: OffsetMs, to: OffsetMs) -> Self {
            self.0.tracks.push(Track {
                name: name.into(),
                media,
                mime: "video/mp4".into(),
                offset: from,
                width: 0,
                height: 0,
                bytes: 1,
                end: to,
            });
            self.1.insert(name.into(), Look::of(size, to - from, &every_second(0, to - from)));
            self
        }

        /// The same file, with pictures only then.
        fn with_pictures(mut self, name: &str, pictures: &[(OffsetMs, OffsetMs)]) -> Self {
            let track = self.0.tracks.iter().find(|track| track.name == name).unwrap();
            let pictures: Vec<_> = pictures.iter().flat_map(|(from, to)| every_second(*from, *to)).collect();
            let look = Look::of(self.1[name].size, track.end - track.offset, &pictures);
            self.1.insert(name.into(), look);
            self
        }

        fn camera(self, name: &str, from: OffsetMs, to: OffsetMs) -> Self {
            self.file(name, TrackMedia::Camera, CAMERA, from, to)
        }

        fn named(mut self, at: OffsetMs, tile: &str, name: &str) -> Self {
            self.0.name_tile(at, tile, name);
            self
        }

        /// Somebody who is there from one moment to another, and speaks for so long at the first.
        fn person(mut self, name: &str, from: OffsetMs, to: OffsetMs, spoken: OffsetMs) -> Self {
            let speaks = (spoken > 0).then_some(Stretch { from, to: from + spoken }).into_iter().collect();
            let here = vec![Stretch { from, to }];
            self.2.push(Face { name: name.into(), is_user: name == "Davi", here, speaks, picture: None });
            self
        }

        fn shots(&self) -> Vec<Shot> {
            shots(&self.0, &self.1, &self.2, "Davi", FRAME)
        }

        /// Each shot as "from-to" and its tiles: a camera by its file, a face by its name.
        fn story(&self) -> Vec<String> {
            let tile = |tile: &Tile| match &tile.shows {
                Shows::Camera { file, .. } => file.replace(".mp4", ""),
                Shows::Face => tile.name.clone(),
                Shows::More(count) => format!("+{count}"),
            };
            let tiles = |shot: &Shot| shot.tiles.iter().map(tile).collect::<Vec<_>>().join(",");
            self.shots().iter().map(|shot| format!("{}-{} {}", shot.from, shot.to, tiles(shot))).collect()
        }
    }

    /// The moment of its file that a tile begins at.
    fn at(tile: &Tile) -> OffsetMs {
        match tile.shows {
            Shows::Camera { at, .. } => at,
            _ => panic!("{tile:?} is no camera"),
        }
    }

    #[test]
    fn who_turns_the_camera_off_leaves_no_hole() {
        let call = Call::of(60_000)
            .file("sound", TrackMedia::Sound, CAMERA, 0, 60_000)
            .camera("camera-00", 0, 60_000)
            .camera("camera-01", 0, 20_000)
            .camera("camera-02", 40_000, 60_000);
        assert_eq!(
            call.story(),
            ["0-20000 camera-00,camera-01", "20000-40000 camera-00", "40000-60000 camera-00,camera-02"]
        );
        let shots = call.shots();
        assert_eq!(shots[1].tiles[0].place, Place { x: 0, y: 0, width: 1280, height: 720 });
        assert_eq!((at(&shots[2].tiles[0]), at(&shots[2].tiles[1])), (40_000, 0));
    }

    #[test]
    fn a_camera_turned_off_and_on_again_is_not_a_frozen_face() {
        let call = Call::of(300_000)
            .camera("camera-00", 0, 300_000)
            .camera("camera-01", 10_000, 300_000)
            .with_pictures("camera-01", &[(0, 60_000), (150_000, 200_000)]);
        assert_eq!(
            call.story(),
            [
                "0-10000 camera-00",
                "10000-70000 camera-00,camera-01",
                "70000-160000 camera-00",
                "160000-210000 camera-00,camera-01",
                "210000-300000 camera-00"
            ]
        );
        assert_eq!(at(&call.shots()[3].tiles[1]), 150_000, "from the first picture after the hole");
        let off = |from, to| CameraOff { track: "camera-01".into(), from, to };
        assert_eq!(cameras_off(&call.0, &call.1), [off(70_000, 160_000), off(210_000, 300_000)], "in the call's time");
        let short = Call::of(60_000)
            .camera("camera-00", 0, 60_000)
            .with_pictures("camera-00", &[(0, 20_000), (29_000, 51_000)]);
        assert_eq!(short.story(), ["0-60000 camera-00"], "a bad connection is not a camera turned off");
        assert_eq!(cameras_off(&short.0, &short.1), []);
    }

    #[test]
    fn a_screen_where_nothing_moves_stays() {
        let slides = [(0, 2000), (60_000, 61_000), (200_000, 203_000)];
        let call = |size| {
            let call = Call::of(300_000).file("camera-00", TrackMedia::Camera, size, 0, 300_000);
            let call = call.with_pictures("camera-00", &slides);
            assert_eq!(cameras_off(&call.0, &call.1), []);
            call.story()
        };
        assert_eq!(call(SCREEN), ["0-300000 camera-00"]);
        assert_eq!(call(CAMERA), ["0-300000 camera-00"], "one as small as a camera too");

        // A video that is played in it for half a minute, twice.
        let played: Vec<_> = [0, 200_000].into_iter().flat_map(|from| every_second(from, from + 30_000)).collect();
        assert_eq!(Look::of(SCREEN, 300_000, &played).seen, [Stretch { from: 0, to: 300_000 }]);
        assert_eq!(Look::of(CAMERA, 300_000, &played).seen.len(), 2, "a camera would have been turned off");
    }

    #[test]
    fn a_file_that_does_not_say_how_long_it_is_ends_at_its_last_picture() {
        let look = Look::of(CAMERA, 0, &every_second(0, 40_000));
        assert_eq!(look.seen, [Stretch { from: 0, to: 40_000 }]);
    }

    #[test]
    fn a_screen_the_user_shares_is_beside_their_camera() {
        let call = Call::of(60_000).file("camera-00", TrackMedia::OwnCamera, SCREEN, 0, 60_000).file(
            "camera-01",
            TrackMedia::OwnCamera,
            CAMERA,
            20_000,
            60_000,
        );
        assert_eq!(call.story(), ["0-20000 camera-00", "20000-60000 camera-00,camera-01"]);
    }

    #[test]
    fn cameras_that_begin_almost_together_are_one_change() {
        let call = Call::of(60_000).camera("camera-00", 120, 60_000).camera("camera-01", 340, 59_700);
        assert_eq!(call.story(), ["0-60000 camera-00,camera-01"], "nor is there one in the last instant");
        assert_eq!(at(&call.shots()[0].tiles[1]), -340);
    }

    #[test]
    fn a_recorder_started_again_and_a_camera_of_mine_keep_their_tile() {
        let call = Call::of(60_000)
            .camera("camera-00", 0, 30_000)
            .file("camera-01", TrackMedia::OwnCamera, CAMERA, 0, 20_000)
            .camera("camera-00.2", 28_000, 60_000)
            .file("camera-02", TrackMedia::OwnCamera, CAMERA, 19_500, 60_000);
        let story = call.story();
        assert_eq!(story[0], "0-19500 camera-00,camera-01");
        assert_eq!(story[1], "19500-28000 camera-00,camera-02");
        assert_eq!(story[2], "28000-60000 camera-00.2,camera-02");
        assert_eq!(story.len(), 3);
        assert_eq!(call.shots()[2].tiles[1].name, "Davi");
    }

    #[test]
    fn a_tile_has_the_name_of_who_is_in_it_then() {
        let call = Call::of(60_000)
            .camera("camera-00", 0, 60_000)
            .camera("camera-01", 0, 60_000)
            .named(900, "camera-00", "Ana")
            .named(30_500, "camera-00", "Caio");
        let names: Vec<_> = call.shots().iter().map(|shot| (shot.from, shot.tiles[0].name.clone())).collect();
        assert_eq!(names, [(0, "Ana".into()), (30_000, "Caio".into())]);
        assert_eq!(call.shots()[0].tiles[1].name, "", "a tile nobody named has no name");
        let elsewhere = Call::of(60_000).camera("camera-00", 0, 60_000).named(30_000, "camera-09", "Bia");
        assert_eq!(elsewhere.story(), ["0-60000 camera-00"], "and a name that nobody sees changes nothing");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_out() {
        let mut call = Call::of(10_000).camera("camera-00", 0, 10_000).camera("camera-01", 0, 10_000);
        call.1.remove("camera-00");
        assert_eq!(call.story(), ["0-10000 camera-01"]);
        assert_eq!(Call::of(10_000).story(), ["0-10000 "], "and a call without cameras is one shot of nothing");
    }

    #[test]
    fn a_huddles_window_has_all_of_the_room_while_it_is_in_sight() {
        let mut call = Call::of(100_000)
            .person("Ana", 0, 100_000, 5000)
            .person("Davi", 0, 100_000, 5000)
            .file("window", TrackMedia::Window, SCREEN, 2000, 60_000)
            .file("window.2", TrackMedia::Window, SCREEN, 80_000, 100_000);
        call.0.window_gone = [(20_000, 30_000), (55_000, 80_500)].map(|(from, to)| Stretch { from, to }).to_vec();
        assert_eq!(
            call.story(),
            [
                "0-2000 Ana,Davi",
                "2000-20000 window",
                "20000-30000 Ana,Davi",
                "30000-55000 window",
                "55000-80500 Ana,Davi",
                "80500-100000 window.2"
            ]
        );
        let shots = call.shots();
        let window = &shots[3].tiles[0];
        assert_eq!((window.who, window.name.as_str(), at(window)), (None, "", 28_000), "nobody speaks in it");
        assert_eq!(window.place, Place { x: 0, y: 0, width: 1280, height: 720 });
        let story = call.file("camera-00", TrackMedia::Camera, CAMERA, 0, 9000).story();
        assert_eq!(story[1], "2000-20000 window", "it has every camera in it already");
    }

    #[test]
    fn what_is_left_of_a_stretch_is_whatever_no_other_one_has() {
        let left = |others: &[(OffsetMs, OffsetMs)]| {
            let others: Vec<_> = others.iter().map(|(from, to)| Stretch { from: *from, to: *to }).collect();
            without(Stretch { from: 10, to: 20 }, &others).iter().map(|left| (left.from, left.to)).collect::<Vec<_>>()
        };
        assert_eq!(left(&[]), [(10, 20)]);
        assert_eq!(left(&[(12, 14), (16, 17)]), [(10, 12), (14, 16), (17, 20)]);
        assert_eq!(left(&[(0, 5), (8, 11), (19, 30), (40, 50)]), [(11, 19)]);
        assert_eq!(left(&[(10, 12), (18, 20)]), [(12, 18)]);
        assert_eq!(left(&[(0, 30)]), []);
    }

    #[test]
    fn a_shared_screen_gets_the_room() {
        let call = Call::of(10_000)
            .camera("camera-00", 0, 10_000)
            .file("camera-01", TrackMedia::Camera, SCREEN, 0, 10_000)
            .camera("camera-02", 0, 10_000);
        let places: Vec<Place> = call.shots()[0].tiles.iter().map(|tile| tile.place).collect();
        assert_eq!(places[1], Place { x: 4, y: 68, width: 1038, height: 582 });
        assert_eq!([places[0].x, places[2].x], [1048, 1048]);
        assert_eq!([places[0].y, places[2].y], [4, 136]);
        assert!(places[2].y + places[2].height <= FRAME.height && places[0].x + places[0].width <= FRAME.width);
    }

    #[test]
    fn who_turns_the_camera_off_is_a_face_in_the_same_place() {
        let call = Call::of(60_000)
            .person("Davi", 0, 60_000, 0)
            .person("Ana", 0, 60_000, 0)
            .person("Bia", 0, 60_000, 0)
            .camera("camera-07", 0, 60_000)
            .camera("camera-08", 20_000, 40_000)
            .named(0, "camera-07", "Bia")
            .named(20_500, "camera-08", "Ana");
        assert_eq!(
            call.story(),
            ["0-20000 Davi,Ana,camera-07", "20000-40000 Davi,camera-08,camera-07", "40000-60000 Davi,Ana,camera-07"]
        );
        let places = call.shots().iter().map(|shot| shot.tiles[1].place).collect::<Vec<_>>();
        assert_eq!(places, [places[0]; 3], "a camera and a face have the same shape");
        assert_eq!(call.shots()[1].tiles.iter().map(|tile| tile.who).collect::<Vec<_>>(), [0, 1, 2].map(Some));
    }

    #[test]
    fn every_camera_of_the_users_is_theirs() {
        let call = Call::of(60_000)
            .person("Davi", 0, 60_000, 0)
            .file("camera-00", TrackMedia::OwnCamera, CAMERA, 0, 60_000)
            .camera("camera-01", 0, 60_000)
            .named(0, "camera-01", "Davi");
        let who = |call: &Call| call.shots()[0].tiles.iter().map(|tile| tile.who).collect::<Vec<_>>();
        assert_eq!((call.story().len(), who(&call)), (1, vec![Some(0), Some(0)]), "with a phone in there too");
        let named = |name: &str| {
            let call = Call::of(60_000).person("Davi", 0, 60_000, 0).camera("camera-01", 0, 60_000);
            let mut call = call.named(0, "camera-01", name);
            call.0.account_name = "Davi Melo".into();
            call.story()
        };
        assert_eq!([named("Davi"), named("Davi Melo")], [["0-60000 camera-01"]; 2], "or with nothing but a phone");
        assert_eq!(named("You"), ["0-60000 Davi,camera-01"], "a guest can go by that");
    }

    #[test]
    fn who_turns_the_camera_on_is_not_there_twice_until_it_has_a_name() {
        let call = Call::of(60_000).person("Ana", 0, 60_000, 0).camera("camera-00", 10_000, 60_000);
        let call = call.named(11_500, "camera-00", "Ana");
        assert_eq!(call.story(), ["0-10000 Ana", "10000-60000 camera-00"]);
    }

    #[test]
    fn a_face_is_there_while_its_person_is() {
        let mut call = Call::of(60_000).person("Ana", 0, 20_000, 0).person("Bia", 10_000, 50_000, 0);
        assert_eq!(
            call.story(),
            ["0-10000 Ana", "10000-20000 Ana,Bia", "20000-50000 Bia", "50000-60000 "],
            "and where nobody is there is nothing"
        );
        call.2[0].here.push(Stretch { from: 30_000, to: 40_000 });
        assert_eq!(call.story()[2..4], ["20000-30000 Bia", "30000-40000 Ana,Bia"], "who comes back has their place");
    }

    #[test]
    fn who_speaks_makes_no_shot() {
        let mut call = Call::of(60_000).person("Ana", 0, 60_000, 0).person("Bia", 0, 60_000, 0);
        call.2[1].speaks = (0..20).map(|i| Stretch { from: i * 3000, to: i * 3000 + 1500 }).collect();
        assert_eq!(call.story(), ["0-60000 Ana,Bia"]);
    }

    #[test]
    fn many_who_come_and_go_are_few_shots() {
        let come = |call: Call, i: i64| call.person(&format!("P{i}"), 10_000 + i * 1100, 40_000 + i * 1300, 0);
        let call = (0..15).fold(Call::of(100_000).camera("camera-00", 0, 100_000), come);
        let shots = call.shots();
        assert!(shots.len() <= 13, "{:?}", call.story());
        assert!(shots.windows(2).all(|two| two[1].from - two[0].from >= LEAST_FACES_MS), "{:?}", call.story());
        assert_eq!(shots.iter().map(|shot| shot.tiles.len()).max(), Some(16), "everybody was in sight");
        assert_eq!(shots.last().unwrap().tiles.len(), 1, "and nobody stays when they are gone");
    }

    #[test]
    fn a_face_that_waits_does_not_hold_up_a_camera() {
        let call = Call::of(60_000)
            .person("Ana", 10_000, 60_000, 0)
            .person("Bia", 12_000, 60_000, 0)
            .person("Caio", 16_000, 58_000, 0)
            .camera("camera-00", 14_000, 60_000);
        assert_eq!(
            call.story(),
            [
                "0-10000 ",
                "10000-14000 Ana",
                "14000-19000 Ana,Bia,camera-00",
                "19000-58000 Ana,Bia,Caio,camera-00",
                "58000-60000 Ana,Bia,camera-00"
            ],
        );
        let soon = Call::of(60_000).person("Ana", 1500, 60_000, 0).person("Bia", 1900, 60_000, 0);
        assert_eq!(soon.story(), ["0-1500 ", "1500-60000 Ana,Bia"], "nor does the beginning hold up the first ones");
        let late = Call::of(60_000).person("Ana", 0, 56_500, 0).person("Bia", 0, 58_000, 0);
        assert_eq!(late.story(), ["0-56500 Ana,Bia", "56500-60000 Bia"], "nor is there a shot after the end");
    }

    #[test]
    fn where_not_everybody_has_room_who_has_a_camera_or_speaks_stays() {
        let person = |call: Call, i: i64| call.person(&format!("P{i}"), 0, 60_000, 10 * (20 - (i - 9).abs()));
        let call = (0..20).fold(Call::of(60_000).camera("camera-00", 0, 60_000).named(0, "camera-00", "P19"), person);
        assert_eq!(call.story(), ["0-60000 P2,P3,P4,P5,P6,P7,P8,P9,P10,P11,P12,P13,P14,P15,camera-00,+5"]);
        let sixteen = (0..16).fold(Call::of(60_000), person).story();
        assert!(sixteen[0].ends_with(",P14,P15"), "where sixteen have room there is no number: {sixteen:?}");

        let shared = call.clone().file("camera-01", TrackMedia::Camera, SCREEN, 0, 60_000);
        assert_eq!(shared.story(), ["0-60000 P7,P8,P9,P10,camera-00,camera-01,+15"], "beside a screen are six");
        let filmed = (0..8).fold(call, |call, i| call.camera(&format!("more-{i}"), 0, 60_000));
        let filmed = filmed.file("camera-01", TrackMedia::Camera, SCREEN, 0, 60_000);
        assert!(
            filmed.story()[0].contains(",camera-01,+"),
            "and it is never the screen that goes: {:?}",
            filmed.story()
        );
        let places: Vec<Place> = shared.shots()[0].tiles.iter().map(|tile| tile.place).collect();
        assert!(places[5].width > 1000 && [0, 1, 2, 3, 4, 6].iter().all(|i| places[*i].x > 1040), "{places:?}");
    }

    #[test]
    fn who_shares_a_screen_without_a_camera_is_beside_it() {
        let call = Call::of(60_000).person("Ana", 0, 60_000, 0).named(0, "camera-00", "Ana");
        let call = call.file("camera-00", TrackMedia::Camera, SCREEN, 0, 60_000);
        assert_eq!(call.story(), ["0-60000 Ana,camera-00"]);
        assert_eq!(call.shots()[0].tiles[1].who, None, "the screen itself does not speak");
    }

    #[test]
    fn a_picture_keeps_its_shape_in_the_middle_of_its_room() {
        let room = Place { x: 4, y: 4, width: 634, height: 712 };
        let shape = |width, height| within(room, Size { width, height });
        assert_eq!(shape(640, 360), Place { x: 4, y: 182, width: 634, height: 356 });
        assert_eq!(shape(360, 640), Place { x: 120, y: 4, width: 400, height: 712 });
        assert_eq!(shape(4000, 1), Place { x: 4, y: 358, width: 634, height: 2 });
        let small = Call::of(9000).file("camera-00", TrackMedia::Camera, Size { width: 320, height: 180 }, 0, 9000);
        assert_eq!(small.shots()[0].tiles[0].place, Place { x: 0, y: 0, width: 1280, height: 720 });
    }

    #[test]
    fn a_camera_is_not_taken_for_a_screen() {
        let size = |width, height| Size { width, height };
        for camera in [size(1280, 720), size(640, 480), size(720, 1280), size(320, 180), size(480, 270)] {
            assert!(!is_screen(camera), "{camera:?}");
        }
        for screen in [SCREEN, size(1728, 1116), size(1100, 800), size(1470, 956), size(900, 1200)] {
            assert!(is_screen(screen), "{screen:?}");
        }
    }

    #[test]
    fn no_tile_covers_another_or_leaves_the_frame() {
        for (screens, most) in [(false, 16), (true, 7)] {
            for count in 2..=20_u32 {
                let call = (0..count).fold(Call::of(10_000), |call, i| {
                    let size = if screens && i == 1 { SCREEN } else { CAMERA };
                    let name = format!("camera-{i:02}");
                    if i % 3 == 2 {
                        call.person(&name, 0, 10_000, 0)
                    } else {
                        call.file(&name, TrackMedia::Camera, size, 0, 10_000)
                    }
                });
                let places: Vec<Place> = call.shots()[0].tiles.iter().map(|tile| tile.place).collect();
                assert_eq!(places.len() as u32, count.min(most));
                for (i, a) in places.iter().enumerate() {
                    assert!(a.x + a.width <= FRAME.width && a.y + a.height <= FRAME.height, "{count}: {a:?}");
                    assert!(a.width >= 32 && a.height >= 32, "{count}: {a:?}");
                    assert!([a.x, a.y, a.width, a.height].iter().all(|n| n % 2 == 0), "{count}: {a:?}");
                    for b in &places[i + 1..] {
                        let apart = a.x + a.width <= b.x
                            || b.x + b.width <= a.x
                            || a.y + a.height <= b.y
                            || b.y + b.height <= a.y;
                        assert!(apart, "{count}: {a:?} {b:?}");
                    }
                }
            }
        }
    }
}
