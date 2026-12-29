use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use recorder_core::adapters::driven::video_maker::ffmpeg::FfmpegVideoMaker;
use recorder_core::adapters::driven::video_maker::memory::MemoryVideoMaker;
use recorder_core::domain::faces::Face;
use recorder_core::domain::feed::TrackMedia;
use recorder_core::domain::outbox::Trouble;
use recorder_core::domain::recording::{Recording, Track};
use recorder_core::domain::video::{plan, Plan, Size, Stretch};
use recorder_core::ports::driven::video_maker::{VideoError, VideoMaker, VideoOrder};
use recorder_core::ports::driven::Content;

use super::{recording, track};

const LENGTH: i64 = 8000;
const MIB: u64 = 1024 * 1024;

/// Ana all along, Bia from the second 2 to the 5, and the user's voice at the right of the sound.
fn call() -> Recording {
    let camera = |name: &str, offset: i64, end: i64| Track {
        media: TrackMedia::Camera,
        mime: "video/mp4".into(),
        offset,
        end,
        bytes: 1,
        ..track(name)
    };
    let mut call = recording("aaa-aaaa-aaa", 0);
    call.duration = LENGTH;
    call.tracks = vec![track("sound"), camera("camera-00", 0, LENGTH), camera("camera-01", 2000, 5000)];
    call.name_tile(0, "camera-00", "Ana");
    call.name_tile(2500, "camera-01", "Bia");
    call
}

/// Somebody who is there all along.
fn face(name: &str, speaks: &[(i64, i64)]) -> Face {
    let speaks = speaks.iter().map(|(from, to)| Stretch { from: *from, to: *to }).collect();
    Face {
        name: name.into(),
        is_user: name == "Davi",
        here: vec![Stretch { from: 0, to: LENGTH }],
        speaks,
        picture: None,
    }
}

fn order<'a>(call: &'a Recording, plan: &'a Plan, own_voice: &'a [Stretch]) -> VideoOrder<'a> {
    VideoOrder { recording: call, own_name: "Davi", faces: &[], when: "Friday, 11:30", own_voice, plan }
}

fn contract(maker: &dyn VideoMaker) {
    assert!(maker.can_make());
    let people = [face("Ana", &[(1000, 2000)]), face("Bia", &[(3000, 6000)]), face("Davi", &[])];
    let order = |call, plan| VideoOrder { faces: &people, ..order(call, plan, &[]) };
    let (call, whole) = (call(), Stretch { from: 0, to: LENGTH });
    let mut plan = plan(whole, MIB);
    plan.parts = vec![Stretch { from: 0, to: 4000 }, Stretch { from: 4000, to: LENGTH }];
    let heard = std::cell::RefCell::new(Vec::new());
    let made = maker
        .make(&order(&call, &plan), &|share| {
            heard.borrow_mut().push(share);
            true
        })
        .unwrap()
        .files;
    assert_eq!(made.len(), 2, "one for each part");
    assert!(made.iter().all(|video| (1..=MIB).contains(&video.length().unwrap())));
    let heard = heard.into_inner();
    assert!(heard.windows(2).all(|two| two[0] <= two[1]) && heard.iter().all(|share| *share <= 100), "{heard:?}");

    maker.keep_only(std::slice::from_ref(&call.id));
    assert!(made.iter().all(|video| video.read().is_ok()), "it is on its way still");
    let mut other = call.clone();
    other.id = recording("bbb-bbbb-bbb", 0).id;
    for stop_at in [0, 1] {
        let count = std::cell::Cell::new(0);
        let stopped = maker.make(&order(&other, &plan), &|_| {
            count.set(count.get() + 1);
            count.get() <= stop_at
        });
        assert_eq!(stopped, Err(VideoError::Stopped));
    }
    maker.keep_only(&[]);
}

#[test]
fn memory() {
    contract(&MemoryVideoMaker::default());
    let (call, plan) = (call(), plan(Stretch { from: 0, to: LENGTH }, MIB));
    let missing = MemoryVideoMaker::missing();
    assert!(!missing.can_make());
    assert_eq!(missing.make(&order(&call, &plan, &[]), &|_| true), Err(VideoError::Failed(Trouble::NoTool)));
}

pub fn ffmpeg(args: &[&str]) -> Vec<u8> {
    let ran = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).output().expect("these tests need ffmpeg");
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    ran.stdout
}

/// The files of `call`: Ana is red, Bia is blue, the others sound at 440 Hz and the user at 880.
struct Bench {
    dir: tempfile::TempDir,
    maker: FfmpegVideoMaker,
}

impl Bench {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("recordings").join(call().id.as_str());
        std::fs::create_dir_all(&folder).unwrap();
        let to = |name: &str| folder.join(name).to_str().unwrap().to_string();
        let camera = |color: &str, seconds: u32, name: &str| {
            let source = format!("color={color}:s=640x360:r=30:d={seconds}");
            ffmpeg(&["-f", "lavfi", "-i", &source, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "300", &to(name)]);
        };
        camera("red", 8, "camera-00.mp4");
        camera("blue", 3, "camera-01.mp4");
        let sound = "aevalsrc=0.3*sin(2*PI*440*t)|0.3*sin(2*PI*880*t):s=48000:d=8";
        ffmpeg(&["-f", "lavfi", "-i", sound, "-c:a", "aac", &to("sound.mp4")]);
        let maker = FfmpegVideoMaker::new(dir.path().join("recordings"), dir.path().join("sending"));
        Self { dir, maker }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join("recordings").join(call().id.as_str()).join(name)
    }

    fn make(&self, call: &Recording, plan: &Plan, own_voice: &[Stretch]) -> Vec<PathBuf> {
        self.made(&order(call, plan, own_voice))
    }

    /// The whole call in one file, with these people.
    fn with_faces(&self, call: &Recording, faces: &[Face]) -> PathBuf {
        self.made(&VideoOrder { faces, ..order(call, &whole(), &[]) }).remove(0)
    }

    fn made(&self, order: &VideoOrder) -> Vec<PathBuf> {
        let made = self.maker.make(order, &|_| true).unwrap().files;
        let on_disk = |content| match content {
            Content::OnDisk(path) => path,
            Content::Here(_) => panic!("a video is not held in memory"),
        };
        made.into_iter().map(on_disk).collect()
    }
}

fn whole() -> Plan {
    plan(Stretch { from: 0, to: LENGTH }, MIB)
}

/// Whose colour is at a place of a video's picture, both from 0 to 1.
fn colour(video: &Path, seconds: f64, x: f64, y: f64) -> &'static str {
    let file = video.to_str().unwrap();
    let scale = "scale=64:36:flags=area";
    let args = [
        "-ss",
        &seconds.to_string(),
        "-i",
        file,
        "-frames:v",
        "1",
        "-vf",
        scale,
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-",
    ];
    let dots = ffmpeg(&args);
    let at = ((y * 36.0) as usize * 64 + (x * 64.0) as usize) * 3;
    match [dots[at], dots[at + 1], dots[at + 2]] {
        [r, g, b] if r > 180 && g < 60 && b < 60 => "Ana",
        [r, g, b] if b > 180 && r < 60 && g < 60 => "Bia",
        [r, g, b] if r < 40 && g < 40 && b < 40 => "nobody",
        _ => "?",
    }
}

/// The red, green and blue of one dot of a picture that is 1280 wide.
struct Still(Vec<u8>);

impl Still {
    fn of(video: &Path, seconds: f64) -> Self {
        let (file, at) = (video.to_str().unwrap(), seconds.to_string());
        Self(ffmpeg(&["-ss", &at, "-i", file, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]))
    }

    fn is(&self, x: usize, y: usize, colour: [u8; 3]) -> bool {
        let dot = &self.0[(y * 1280 + x) * 3..][..3];
        dot.iter().zip(colour).all(|(is, should)| is.abs_diff(should) < 24)
    }
}

/// The app's accent, and what is behind a face.
const ACCENT: [u8; 3] = [177, 176, 255];
const TILE: [u8; 3] = [36, 35, 60];
/// The circles of Ana, Bia and Caio.
const ROUNDS: [[u8; 3]; 3] = [[240, 160, 213], [77, 212, 219], [175, 181, 255]];

/// How loud a tone is from one second of a video to another.
fn loudness(video: &Path, tone: f64, from: f64, to: f64) -> f64 {
    let raw = ffmpeg(&["-i", video.to_str().unwrap(), "-ac", "1", "-ar", "8000", "-f", "f32le", "-"]);
    let samples: Vec<f32> = raw.as_chunks().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect();
    let samples = &samples[(from * 8000.0) as usize..(to * 8000.0) as usize];
    let wave = |i: usize| std::f64::consts::TAU * tone * i as f64 / 8000.0;
    let sum = |of: fn(f64) -> f64| samples.iter().enumerate().map(|(i, s)| f64::from(*s) * of(wave(i))).sum::<f64>();
    2.0 * sum(f64::cos).hypot(sum(f64::sin)) / samples.len() as f64
}

fn length(video: &Path) -> f64 {
    let args = ["-v", "error", "-of", "csv=p=0", "-show_entries", "format=duration"];
    let said = Command::new("ffprobe").args(args).arg(video).output().unwrap();
    String::from_utf8(said.stdout).unwrap().trim().parse().unwrap()
}

#[test]
fn with_ffmpeg() {
    contract(&Bench::new().maker);
}

#[test]
fn the_cameras_that_are_on_share_the_picture() {
    let bench = Bench::new();
    let video = &bench.make(&call(), &whole(), &[])[0];
    assert!((length(video) - 8.0).abs() < 0.1, "{}", length(video));
    for alone in [1.0, 1.9, 5.2, 7.9] {
        assert_eq!([colour(video, alone, 0.1, 0.1), colour(video, alone, 0.9, 0.1)], ["Ana", "Ana"], "{alone}");
    }
    for both in [2.1, 3.5, 4.9] {
        assert_eq!([colour(video, both, 0.25, 0.4), colour(video, both, 0.75, 0.4)], ["Ana", "Bia"], "{both}");
        assert_eq!(colour(video, both, 0.5, 0.05), "nobody");
    }
}

#[test]
fn who_has_no_camera_is_a_face_where_it_was_and_who_speaks_has_a_border() {
    let bench = Bench::new();
    let faces = [face("Ana", &[(1000, 3000)]), face("Bia", &[(4000, 6000)])];
    let video = &bench.with_faces(&call(), &faces);
    assert!((length(video) - 8.0).abs() < 0.1, "{}", length(video));
    // Bia is the tile at the right, 634 by 356 at 642,182. Her circle is as high as the tile's middle.
    for (at, is_face) in [(1.5, true), (1.9, true), (2.1, false), (4.9, false), (5.1, true), (7.8, true)] {
        let still = Still::of(video, at);
        assert_eq!(still.is(959 - 60, 360, ROUNDS[1]), is_face, "{at}");
        assert_eq!(still.is(680, 220, TILE), is_face, "{at}");
        assert_eq!(still.is(959 - 60, 360, [0, 0, 254]), !is_face, "her camera is on: {at}");
        assert!(still.is(321, 360, [254, 0, 0]), "Ana is all along where she was: {at}");
    }
    let border = |at: f64, x: usize| Still::of(video, at).is(x, 360, ACCENT);
    let [ana, bia] = [6, 644];
    assert_eq!([0.8, 1.4, 2.5, 3.4].map(|at| border(at, ana)), [false, true, true, false], "on a camera");
    assert_eq!([3.8, 4.4, 5.5, 6.4].map(|at| border(at, bia)), [false, true, true, false], "a camera, then a face");
    assert!(!border(2.5, bia) && !border(5.5, ana), "and only whoever speaks has one");
}

#[test]
fn a_call_without_a_camera_has_everybodys_face() {
    let bench = Bench::new();
    let mut call = call();
    call.tracks.truncate(1);
    let picture = |name: &str| Some(name.to_string());
    let people = [
        Face { picture: picture("ana.jpg"), ..face("Ana", &[(1000, 7000)]) },
        Face { picture: picture("bia.png"), ..face("Bia", &[]) },
        Face { picture: picture("gone.png"), ..face("Caio", &[]) },
    ];
    let size = ["-f", "lavfi", "-i", "color=0x20A040:s=96x96", "-frames:v", "1"];
    ffmpeg(&[&size[..], &[bench.file("ana.jpg").to_str().unwrap()]].concat());
    std::fs::write(bench.file("bia.png"), b"not a picture").unwrap();
    let video = &bench.with_faces(&call, &people);
    let still = Still::of(video, 4.0);
    // Three tiles of 634 by 354: two above, and one in the middle under them. A circle is 154 wide.
    let rounds = [(321, 181), (959, 181), (640, 539)];
    let round = |i: usize, colour| still.is(rounds[i].0 - 60, rounds[i].1, colour);
    assert!(round(0, [32, 160, 64]), "Ana's own picture");
    assert!(round(1, ROUNDS[1]) && round(2, ROUNDS[2]), "and initials for one that cannot be read, or is not there");
    assert!(still.is(6, 181, ACCENT) && !Still::of(video, 7.5).is(6, 181, ACCENT));
    assert!(Still::of(video, 7.5).is(6, 181, TILE), "nothing of the border is left on a picture that stands still");
}

#[test]
fn the_film_of_a_huddles_window_is_the_picture_until_the_window_is_gone() {
    let bench = Bench::new();
    let mut call = call();
    call.tracks.truncate(1);
    call.tracks.push(Track::of_window("window".into(), Size { width: 1920, height: 1080 }, 1000));
    call.tracks[1].end = LENGTH;
    // It is red, and blue from its fourth second on.
    let film = "color=red:s=1920x1080:r=15:d=7,drawbox=c=blue:t=fill:enable='gte(t,4)'";
    let file = bench.file("window.mp4");
    ffmpeg(&["-f", "lavfi", "-i", film, "-c:v", "libx264", "-pix_fmt", "yuv420p", file.to_str().unwrap()]);
    call.window_gone = vec![Stretch { from: 3000, to: 4500 }];
    let video = &bench.with_faces(&call, &[face("Caio", &[(0, LENGTH)])]);
    assert!((length(video) - 8.0).abs() < 0.1, "{}", length(video));
    for (at, whose) in [(1.2, "Ana"), (2.8, "Ana"), (4.7, "Ana"), (5.2, "Bia"), (7.8, "Bia")] {
        let corners = [(0.02, 0.02), (0.98, 0.02), (0.5, 0.5), (0.98, 0.98)].map(|(x, y)| colour(video, at, x, y));
        assert_eq!(corners, [whose; 4], "without a border at {at}");
    }
    for at in [0.5, 3.2, 4.3] {
        assert!(Still::of(video, at).is(640 - 60, 360, ROUNDS[2]), "his face is there at {at}");
    }
}

#[test]
fn a_second_file_goes_on_where_the_first_ended() {
    let mut plan = whole();
    plan.parts = vec![Stretch { from: 0, to: 4000 }, Stretch { from: 4000, to: LENGTH }];
    let bench = Bench::new();
    let videos = bench.make(&call(), &plan, &[Stretch { from: 4500, to: 5500 }]);
    assert!(videos.iter().all(|video| (length(video) - 4.0).abs() < 0.1));
    assert_eq!([colour(&videos[1], 0.8, 0.75, 0.4), colour(&videos[1], 1.2, 0.9, 0.1)], ["Bia", "Ana"]);
    assert!(loudness(&videos[1], 880.0, 0.7, 1.3) > 0.1 && loudness(&videos[1], 880.0, 2.0, 4.0) < 0.005);
}

#[test]
fn the_rest_of_a_call_is_not_mistaken_for_its_start() {
    // What is planned after a file was refused has as many files as before, and other moments in them.
    let (bench, mut plan) = (Bench::new(), whole());
    plan.parts = vec![Stretch { from: 0, to: 1500 }];
    bench.make(&call(), &plan, &[]);
    plan.parts = vec![Stretch { from: 2500, to: 4000 }];
    assert_eq!(colour(&bench.make(&call(), &plan, &[])[0], 0.5, 0.75, 0.4), "Bia");
}

#[test]
fn the_user_is_heard_only_when_the_others_could_hear_them() {
    let bench = Bench::new();
    let video = &bench.make(&call(), &whole(), &[Stretch { from: 2000, to: 4000 }])[0];
    let own = |from, to| loudness(video, 880.0, from, to);
    assert!(own(2.1, 3.9) > 0.15, "{}", own(2.1, 3.9));
    assert!(own(0.0, 1.9) < 0.002 && own(4.1, 7.9) < 0.002, "{} {}", own(0.0, 1.9), own(4.1, 7.9));
    for (from, to) in [(0.1, 1.9), (2.1, 3.9), (4.1, 7.8)] {
        assert!(loudness(video, 440.0, from, to) > 0.15, "the others are heard all along");
    }
    bench.maker.keep_only(&[]);
    let silent = &bench.make(&call(), &whole(), &[])[0];
    assert!(loudness(silent, 880.0, 0.0, 7.9) < 0.002);
}

#[test]
fn a_camera_file_that_is_broken_costs_only_its_picture() {
    let bench = Bench::new();
    std::fs::write(bench.file("camera-00.mp4"), b"not a video").unwrap();
    let video = &bench.make(&call(), &whole(), &[])[0];
    assert_eq!([colour(video, 3.5, 0.1, 0.1), colour(video, 6.0, 0.1, 0.1)], ["Bia", "nobody"]);
    std::fs::remove_file(bench.file("sound.mp4")).unwrap();
    std::fs::remove_file(bench.file("camera-01.mp4")).unwrap();
    bench.maker.keep_only(&[]);
    let nothing = &bench.make(&call(), &whole(), &[])[0];
    assert!((length(nothing) - 8.0).abs() < 0.1 && loudness(nothing, 440.0, 0.0, 7.0) < 0.002);
}

#[test]
fn a_camera_file_with_nothing_after_its_head_costs_only_its_picture() {
    let bench = Bench::new();
    let good = bench.file("good.mp4");
    let source = ["-f", "lavfi", "-i", "color=red:s=640x360:r=30:d=2", "-c:v", "libx264", "-pix_fmt", "yuv420p"];
    ffmpeg(&[&source[..], &["-movflags", "frag_keyframe+empty_moov", good.to_str().unwrap()]].concat());
    let bytes = std::fs::read(&good).unwrap();
    let head = bytes.windows(4).position(|four| four == b"moof").unwrap() - 4;
    std::fs::write(bench.file("camera-00.mp4"), &bytes[..head]).unwrap();
    let video = &bench.make(&call(), &whole(), &[])[0];
    assert_eq!([colour(video, 3.5, 0.1, 0.1), colour(video, 6.0, 0.1, 0.1)], ["Bia", "nobody"]);
}

#[test]
fn a_camera_that_was_turned_off_is_not_a_frozen_face() {
    // Bia is there for 16 seconds, away for 14 and back, all of it in one file.
    let bench = Bench::new();
    let there = "select='lt(t,16)+gte(t,30)'";
    let file = bench.file("camera-01.mp4");
    let source = ["-f", "lavfi", "-i", "color=blue:s=640x360:r=5:d=46", "-vf", there, "-fps_mode", "passthrough"];
    ffmpeg(&[&source[..], &["-c:v", "libx264", "-pix_fmt", "yuv420p", file.to_str().unwrap()]].concat());
    let mut call = call();
    call.duration = 46_000;
    call.tracks[2] = Track { offset: 0, end: 46_000, ..call.tracks[2].clone() };
    call.tracks.remove(1);
    let plan = plan(Stretch { from: 0, to: 46_000 }, MIB);
    let off = bench.maker.make(&order(&call, &plan, &[]), &|_| true).unwrap().cameras_off;
    let off: Vec<_> = off.iter().map(|off| (off.track.as_str(), off.from / 1000, off.to / 1000)).collect();
    assert_eq!(off, [("camera-01", 15, 30)], "and the player is told");
    let video = &bench.make(&call, &plan, &[])[0];
    let seen = [1.0, 15.5, 17.0, 29.0, 30.5, 45.0].map(|at| colour(video, at, 0.1, 0.1));
    assert_eq!(seen, ["Bia", "Bia", "nobody", "nobody", "Bia", "Bia"]);
}

#[test]
fn a_camera_that_is_turned_keeps_its_shape() {
    // A phone: 640x360 for four seconds, and then 360x640, in one file.
    let bench = Bench::new();
    let half = |size: &str| {
        let source = format!("color=red:s={size}:r=15:d=4");
        ffmpeg(&["-f", "lavfi", "-i", &source, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-f", "h264", "-"])
    };
    let both = bench.file("both.h264");
    std::fs::write(&both, [half("640x360"), half("360x640")].concat()).unwrap();
    let turned = bench.file("camera-00.mp4");
    ffmpeg(&["-r", "15", "-i", both.to_str().unwrap(), "-c", "copy", turned.to_str().unwrap()]);
    let mut call = call();
    call.tracks.pop();
    let video = &bench.make(&call, &whole(), &[])[0];
    let across = |at| [0.05, 0.5, 0.95].map(|x| colour(video, at, x, 0.5));
    assert_eq!([across(2.0), across(6.0)], [["Ana"; 3], ["nobody", "Ana", "nobody"]]);
}

#[test]
fn a_user_heard_in_hundreds_of_stretches_does_not_stop_the_video() {
    let bench = Bench::new();
    let many: Vec<Stretch> = (0..300).map(|i| Stretch { from: i * 26, to: i * 26 + 20 }).collect();
    let video = &bench.make(&call(), &whole(), &many)[0];
    assert!(loudness(video, 880.0, 0.5, 7.5) > 0.02 && loudness(video, 440.0, 0.5, 7.5) > 0.15);
}

#[test]
fn a_shared_screen_that_does_not_move_stays_in_sight() {
    // One picture a minute is all it has: at the start, and nothing after it.
    let bench = Bench::new();
    let still = bench.file("camera-01.mp4");
    let source = ["-f", "lavfi", "-i", "color=blue:s=1920x1080:r=1:d=1", "-vf", "tpad=stop_mode=clone:stop_duration=0"];
    ffmpeg(&[&source[..], &["-c:v", "libx264", "-pix_fmt", "yuv420p", still.to_str().unwrap()]].concat());
    let mut call = call();
    call.tracks[2].offset = 0;
    let mut plan = whole();
    // The second half begins long after the only picture.
    plan.parts = vec![Stretch { from: 0, to: 500 }, Stretch { from: 500, to: 900 }];
    let videos = bench.make(&call, &plan, &[]);
    assert_eq!(colour(&videos[1], 0.2, 0.3, 0.5), "Bia");
    assert_eq!(colour(&videos[1], 0.2, 0.9, 0.08), "Ana", "and the cameras are beside it");
}

#[test]
fn what_was_made_is_not_made_again_and_goes_when_it_is_sent() {
    let bench = Bench::new();
    let videos = bench.make(&call(), &whole(), &[]);
    let video = &videos[0];
    let made = std::fs::metadata(video).unwrap().modified().unwrap();
    assert_eq!(bench.make(&call(), &whole(), &[]), videos);
    assert_eq!(std::fs::metadata(video).unwrap().modified().unwrap(), made);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let work = bench.dir.path().join("sending");
        assert_eq!(std::fs::metadata(work).unwrap().permissions().mode() & 0o777, 0o700);
    }
    bench.maker.keep_only(&[]);
    assert!(!video.exists());
}

#[test]
fn a_process_that_the_app_left_behind_spoils_nothing() {
    let bench = Bench::new();
    let work = bench.dir.path().join("sending").join(call().id.as_str());
    std::fs::create_dir_all(&work).unwrap();
    // The app was closed while these were made, and who made them still writes.
    let left = ["partial-voice.flac", "partial-video.mp4"].map(|name| File::create(work.join(name)).unwrap());
    let video = bench.make(&call(), &whole(), &[]).remove(0);
    for mut file in left {
        file.write_all(&[0; 4096]).unwrap();
    }
    assert_eq!(colour(&video, 1.0, 0.5, 0.5), "Ana");
    assert_eq!(std::fs::read(work.join("voice.flac")).unwrap()[..4], *b"fLaC");
}

#[test]
fn a_file_over_the_limit_is_not_given_back() {
    let mut plan = whole();
    plan.limit = 2000;
    let tight = Bench::new().maker.make(&order(&call(), &plan, &[]), &|_| true);
    assert_eq!(tight, Err(VideoError::Failed(Trouble::TooBig)));
}
