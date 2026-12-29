//! What is in the picture of a recording's one video, moment by moment. Who has the camera on shares it, and who has
//! not leaves no hole, as in the player. A shared screen is one more camera to the recorder, and here it gets the room.
//! The film of a huddle's window has everybody in it already, and nothing stands beside that.

use std::collections::BTreeMap;

use super::feed::TrackMedia;
use super::recording::{Recording, Track};
use super::video::{Size, Stretch};
use super::OffsetMs;

const GAP: u32 = 4;
/// Changes closer than this are one change: cameras never begin in the same instant.
const LEAST_SHOT_MS: OffsetMs = 1_000;
/// The page names a tile a little after it changed hands.
const NAMED_LATE_MS: OffsetMs = 500;
/// How much of the width, in hundredths, the cameras take beside a shared screen.
const BESIDE_SCREEN: u32 = 18;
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
        Self { size, seen }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub file: String,
    /// The moment of the file that the shot begins at. Below zero when the file begins after it.
    pub at: OffsetMs,
    pub name: String,
    pub place: Place,
}

/// A stretch of the call in which the same pictures are in sight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shot {
    pub from: OffsetMs,
    pub to: OffsetMs,
    pub pictures: Vec<Picture>,
}

struct Seen<'a> {
    file: &'a Track,
    size: Size,
    name: String,
}

/// `looks` has every file that can be read, by the name of its track. The others are left out.
pub fn shots(recording: &Recording, looks: &BTreeMap<String, Look>, own_name: &str, frame: Size) -> Vec<Shot> {
    let length = recording.duration;
    let mut shots: Vec<Shot> = Vec::new();
    for (from, settled) in changes(recording, looks) {
        let seen = seen_at(recording, looks, own_name, settled);
        let picture = |(seen, room): (&Seen, Place)| Picture {
            file: seen.file.file_name(),
            at: from - seen.file.offset,
            name: seen.name.clone(),
            place: within(room, seen.size),
        };
        let pictures: Vec<Picture> = seen.iter().zip(places(&seen, frame)).map(picture).collect();
        let who = |pictures: &[Picture]| pictures.iter().map(|p| (p.file.clone(), p.name.clone())).collect::<Vec<_>>();
        match shots.last_mut() {
            Some(before) if who(&before.pictures) == who(&pictures) => before.to = length,
            last => {
                if let Some(before) = last {
                    before.to = from;
                }
                shots.push(Shot { from, to: length, pictures });
            }
        }
    }
    shots
}

/// When the picture changes, and when each change has settled.
fn changes(recording: &Recording, looks: &BTreeMap<String, Look>) -> Vec<(OffsetMs, OffsetMs)> {
    let seen = recording.tracks.iter().flat_map(|track| seen_of(recording, track, looks));
    let mut moments: Vec<OffsetMs> = seen.flat_map(|seen| [seen.from, seen.to]).collect();
    moments.extend(recording.tiles.iter().map(|tile| tile.at - NAMED_LATE_MS));
    moments.retain(|at| *at > 0 && *at <= recording.duration - LEAST_SHOT_MS);
    moments.sort_unstable();
    let mut changes = vec![(0, 0)];
    for at in moments {
        let last = changes.last_mut().expect("there is always the first");
        if at - last.0 < LEAST_SHOT_MS {
            last.1 = at;
        } else {
            changes.push((at, at));
        }
    }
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
        let named = |name: &&super::recording::TileName| name.tile == file.tile() && name.at - NAMED_LATE_MS <= at;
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
fn is_screen(size: Size) -> bool {
    let (long, short) = (size.width.max(size.height), size.width.min(size.height));
    let is = |a: u32, b: u32| (long * b).abs_diff(short * a) * 50 <= short * a;
    long * short > 1280 * 720 || !(is(16, 9) || is(4, 3))
}

fn places(seen: &[Seen], frame: Size) -> Vec<Place> {
    let count = seen.len() as u32;
    if count < 2 {
        return seen.iter().map(|_| Place { x: 0, y: 0, width: frame.width, height: frame.height }).collect();
    }
    match seen.iter().rposition(|one| is_screen(one.size)) {
        Some(screen) => around(screen as u32, count, frame),
        None => grid(count, frame),
    }
}

/// Every camera the same size, and the last row in the middle.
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

/// The screen large, and the cameras in a column at its right.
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

    struct Call(Recording, BTreeMap<String, Look>);

    impl Call {
        fn of(length: OffsetMs) -> Self {
            let mut recording = Recording::begin(MeetingCode::parse("aaa-aaaa-aaa").unwrap(), String::new(), 0);
            recording.duration = length;
            Self(recording, BTreeMap::new())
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

        fn shots(&self) -> Vec<Shot> {
            shots(&self.0, &self.1, "Davi", FRAME)
        }

        /// Each shot as "from-to files".
        fn story(&self) -> Vec<String> {
            let files = |shot: &Shot| shot.pictures.iter().map(|p| p.file.replace(".mp4", "")).collect::<Vec<_>>();
            self.shots().iter().map(|shot| format!("{}-{} {}", shot.from, shot.to, files(shot).join(","))).collect()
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
        assert_eq!(shots[1].pictures[0].place, Place { x: 0, y: 0, width: 1280, height: 720 });
        assert_eq!((shots[2].pictures[0].at, shots[2].pictures[1].at), (40_000, 0));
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
        assert_eq!(call.shots()[3].pictures[1].at, 150_000, "from the first picture after the hole");
        let short = Call::of(60_000)
            .camera("camera-00", 0, 60_000)
            .with_pictures("camera-00", &[(0, 20_000), (29_000, 51_000)]);
        assert_eq!(short.story(), ["0-60000 camera-00"], "a bad connection is not a camera turned off");
    }

    #[test]
    fn a_screen_where_nothing_moves_stays() {
        let slides = [(0, 2000), (60_000, 61_000), (200_000, 203_000)];
        let call = |size| {
            let call = Call::of(300_000).file("camera-00", TrackMedia::Camera, size, 0, 300_000);
            call.with_pictures("camera-00", &slides).story()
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
        assert_eq!(call.shots()[0].pictures[1].at, -340);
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
        assert_eq!(call.shots()[2].pictures[1].name, "Davi");
    }

    #[test]
    fn a_tile_has_the_name_of_who_is_in_it_then() {
        let call = Call::of(60_000)
            .camera("camera-00", 0, 60_000)
            .camera("camera-01", 0, 60_000)
            .named(900, "camera-00", "Ana")
            .named(30_500, "camera-00", "Caio");
        let names: Vec<_> = call.shots().iter().map(|shot| (shot.from, shot.pictures[0].name.clone())).collect();
        assert_eq!(names, [(0, "Ana".into()), (30_000, "Caio".into())]);
        assert_eq!(call.shots()[0].pictures[1].name, "", "a tile nobody named has no name");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_out() {
        let mut call = Call::of(10_000).camera("camera-00", 0, 10_000).camera("camera-01", 0, 10_000);
        call.1.remove("camera-00");
        assert_eq!(call.story(), ["0-10000 camera-01"]);
        assert_eq!(Call::of(10_000).story(), ["0-10000 "], "and a call without cameras is one shot of nothing");
    }

    #[test]
    fn a_huddles_window_is_the_picture_while_it_is_in_sight() {
        let mut call = Call::of(100_000).file("window", TrackMedia::Window, SCREEN, 2000, 60_000).file(
            "window.2",
            TrackMedia::Window,
            SCREEN,
            80_000,
            100_000,
        );
        call.0.window_gone = [(20_000, 30_000), (55_000, 80_500)].map(|(from, to)| Stretch { from, to }).to_vec();
        assert_eq!(
            call.story(),
            [
                "0-2000 ",
                "2000-20000 window",
                "20000-30000 ",
                "30000-55000 window",
                "55000-80500 ",
                "80500-100000 window.2"
            ]
        );
        let shots = call.shots();
        let window = &shots[3].pictures[0];
        assert_eq!((window.name.as_str(), window.at), ("", 28_000));
        assert_eq!(window.place, Place { x: 0, y: 0, width: 1280, height: 720 });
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
        let places: Vec<Place> = call.shots()[0].pictures.iter().map(|p| p.place).collect();
        assert_eq!(places[1], Place { x: 4, y: 68, width: 1038, height: 582 });
        assert_eq!([places[0].x, places[2].x], [1048, 1048]);
        assert_eq!([places[0].y, places[2].y], [4, 136]);
        assert!(places[2].y + places[2].height <= FRAME.height && places[0].x + places[0].width <= FRAME.width);
    }

    #[test]
    fn a_picture_keeps_its_shape_in_the_middle_of_its_room() {
        let room = Place { x: 4, y: 4, width: 634, height: 712 };
        let shape = |width, height| within(room, Size { width, height });
        assert_eq!(shape(640, 360), Place { x: 4, y: 182, width: 634, height: 356 });
        assert_eq!(shape(360, 640), Place { x: 120, y: 4, width: 400, height: 712 });
        assert_eq!(shape(4000, 1), Place { x: 4, y: 358, width: 634, height: 2 });
        let small = Call::of(9000).file("camera-00", TrackMedia::Camera, Size { width: 320, height: 180 }, 0, 9000);
        assert_eq!(small.shots()[0].pictures[0].place, Place { x: 0, y: 0, width: 1280, height: 720 });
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
        for screens in [false, true] {
            for count in 2..=16_u32 {
                let call = (0..count).fold(Call::of(10_000), |call, i| {
                    let size = if screens && i == 1 { SCREEN } else { CAMERA };
                    call.file(&format!("camera-{i:02}"), TrackMedia::Camera, size, 0, 10_000)
                });
                let places: Vec<Place> = call.shots()[0].pictures.iter().map(|p| p.place).collect();
                assert_eq!(places.len() as u32, count);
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
