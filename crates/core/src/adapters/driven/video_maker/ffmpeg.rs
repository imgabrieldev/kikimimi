//! One video out of a recording's files, made by `ffmpeg`:
//!
//! ```text
//! sound files ─ ffmpeg ─ voice.flac ───────────────────────────────┐
//! the cameras of a shot ─ ffmpeg ─ pictures ─ with names ─ ffmpeg ─┴─ one file of the video
//! ```
//!
//! What is in the picture, and when, is the domain's. Each shot has a process of its own, so a camera that comes or goes
//! upsets nothing else, and every picture is counted here on its way: the count is what keeps it in step with the sound.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use super::labels::{self, Stamp};
use crate::adapters::driven::recording_store::folder::only_for_the_owner;
use crate::domain::feed::TrackMedia;
use crate::domain::mosaic::{shots, Look, Picture, Shot};
use crate::domain::outbox::Trouble;
use crate::domain::recording::RecordingId;
use crate::domain::video::{Size, Stretch, AHEAD_SECONDS, PICTURES_A_SECOND, SOUND_BITS};
use crate::domain::OffsetMs;
use crate::ports::driven::video_maker::{VideoError, VideoMaker, VideoOrder};
use crate::ports::driven::Content;

/// Where Homebrew and MacPorts put it. An app that was not opened from a terminal has none of them in its `PATH`.
const HOMES: [&str; 3] = ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"];
/// How `ffprobe` calls the first picture and the first sound of a file.
const PICTURE: &str = "v:0";
const SOUND: &str = "a:0";
const VOICE: &str = "voice.flac";
/// What each process complained of, one file for each kind of work.
const SOUND_LOG: &str = "sound.log";
const PICTURES_LOG: &str = "pictures.log";
const VIDEO_LOG: &str = "video.log";

/// How dark it is where there is no camera, as the light of a dot and as a colour.
const GROUND_LIGHT: u8 = 26;
const GROUND: &str = "0x0C0C0C";
const NO_COLOUR: u8 = 128;
/// The quality a still face keeps when there is room for more. Lower is better, and larger.
const QUALITY: &str = "25";
/// Pictures from one that is whole to the next. A player jumps to these.
const WHOLE_EVERY: u32 = 10 * PICTURES_A_SECOND;
/// Of the bits the plan gives, in hundredths. The second and third are for a file that came out too large.
const SHARES: [u32; 3] = [100, 80, 60];

pub struct FfmpegVideoMaker {
    recordings: PathBuf,
    /// Has a folder for each recording that is on its way.
    work: PathBuf,
}

impl FfmpegVideoMaker {
    pub fn new(recordings: impl Into<PathBuf>, work: impl Into<PathBuf>) -> Self {
        Self { recordings: recordings.into(), work: work.into() }
    }
}

impl VideoMaker for FfmpegVideoMaker {
    fn can_make(&self) -> bool {
        Tools::find().is_some()
    }

    fn make(&self, order: &VideoOrder, go_on: &dyn Fn(u32) -> bool) -> Result<Vec<Content>, VideoError> {
        let tools = Tools::find().ok_or(VideoError::Failed(Trouble::NoTool))?;
        let work = self.work.join(order.recording.id.as_str());
        fs::create_dir_all(&work).map_err(broken)?;
        only_for_the_owner(&self.work).map_err(|e| failed(e.to_string()))?;
        Job::new(tools, order, self.recordings.join(order.recording.id.as_str()), work, go_on)?.run()
    }

    fn keep_only(&self, ids: &[RecordingId]) {
        let Ok(folders) = fs::read_dir(&self.work) else { return };
        for folder in folders.flatten() {
            let kept = folder.file_name().to_str().is_some_and(|name| ids.iter().any(|id| id.as_str() == name));
            if !kept {
                let _ = fs::remove_dir_all(folder.path());
            }
        }
    }
}

pub(crate) struct Tools {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}

/// What is known of a file before it is used.
struct Probed {
    size: Size,
    length: OffsetMs,
    /// The first moment it has something at. `ffmpeg` counts from there, and a player from zero.
    start: OffsetMs,
    /// When it has a picture, in order. Nothing for a file of sound.
    pictures: Vec<OffsetMs>,
}

impl Tools {
    pub(crate) fn find() -> Option<Self> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let folders = HOMES.iter().map(PathBuf::from).chain(std::env::split_paths(&path));
        let tools = folders.map(|home| Self { ffmpeg: home.join("ffmpeg"), ffprobe: home.join("ffprobe") });
        tools.into_iter().find(|tools| tools.ffmpeg.is_file() && tools.ffprobe.is_file())
    }

    /// After everything else on the computer. A call that is going on comes first.
    pub(crate) fn ffmpeg(&self) -> Command {
        let mut command = Command::new("nice");
        command.args(["-n", "10"]).arg(&self.ffmpeg).args(["-hide_banner", "-nostats", "-loglevel", "error", "-y"]);
        command
    }

    /// `None` for a file that cannot be read, or has nothing of the `kind` in it.
    fn probe(&self, path: &Path, kind: &str) -> Option<Probed> {
        let mut command = Command::new(&self.ffprobe);
        command.args(["-v", "error", "-select_streams", kind, "-of", "json", "-show_entries"]);
        let pictures = if kind == PICTURE { ":packet=pts_time" } else { "" };
        command.arg(format!("stream=width,height:format=start_time,duration{pictures}")).arg(path);
        read_probe(&serde_json::from_slice(&command.stdin(Stdio::null()).output().ok()?.stdout).ok()?)
    }

    /// Whether the first picture of a file can be seen. One with a head and nothing after it says that it has a size.
    fn can_be_seen(&self, path: &Path) -> bool {
        let mut command = self.ffmpeg();
        command.arg("-i").arg(path).args(["-map", "0:v:0", "-frames:v", "1", "-f", "null", "-"]);
        let quiet = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        quiet.status().is_ok_and(|status| status.success())
    }
}

fn read_probe(said: &Value) -> Option<Probed> {
    let stream = said["streams"].get(0)?;
    let side = |name: &str| stream[name].as_u64().unwrap_or(0) as u32;
    let thousandths = |seconds: &Value| Some(seconds.as_str()?.parse::<f64>().ok()? * 1000.0);
    let moment = |name: &str| thousandths(&said["format"][name]).map(|at| at.round() as OffsetMs);
    let packets = said["packets"].as_array().into_iter().flatten();
    // Up, so that none is before the picture it is of.
    let at = |packet: &Value| thousandths(&packet["pts_time"]).map(|at| at.ceil() as OffsetMs);
    let mut pictures: Vec<OffsetMs> = packets.filter_map(at).collect();
    // A file has them in the order they are decoded in, which is not the one they are seen in.
    pictures.sort_unstable();
    Some(Probed {
        size: Size { width: side("width"), height: side("height") },
        length: moment("duration").unwrap_or(0),
        start: moment("start_time").unwrap_or(0),
        pictures,
    })
}

/// A process that does not outlive who asked for it.
pub(crate) struct Running(Child);

impl Running {
    pub(crate) fn start(command: &mut Command) -> io::Result<Self> {
        command.spawn().map(Self)
    }

    /// Whether it did what it was asked for, once it has ended.
    pub(crate) fn ended(&mut self) -> io::Result<Option<bool>> {
        Ok(self.0.try_wait()?.map(|status| status.success()))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Job<'a> {
    tools: Tools,
    order: &'a VideoOrder<'a>,
    recording: PathBuf,
    work: PathBuf,
    shots: Vec<Shot>,
    /// Where each camera's file begins, by its name.
    starts: BTreeMap<String, OffsetMs>,
    go_on: &'a dyn Fn(u32) -> bool,
    /// Pictures written so far, of all the files.
    done: Cell<u64>,
    all: u64,
}

impl<'a> Job<'a> {
    fn new(
        tools: Tools,
        order: &'a VideoOrder<'a>,
        recording: PathBuf,
        work: PathBuf,
        go_on: &'a dyn Fn(u32) -> bool,
    ) -> Result<Self, VideoError> {
        let (mut looks, mut starts) = (BTreeMap::new(), BTreeMap::new());
        for track in order.recording.tracks.iter().filter(|track| track.media != TrackMedia::Sound) {
            if !go_on(0) {
                return Err(VideoError::Stopped);
            }
            let path = recording.join(track.file_name());
            let Some(probed) = tools.probe(&path, PICTURE) else { continue };
            // One that cannot be used costs its own picture, and not the video.
            if probed.size.width == 0 || probed.size.height == 0 || !tools.can_be_seen(&path) {
                continue;
            }
            // A file that was cut off does not say how long it is. When its last piece came does.
            let length = if probed.length > 0 { probed.start + probed.length } else { track.end - track.offset };
            looks.insert(track.name.clone(), Look::of(probed.size, length, &probed.pictures));
            starts.insert(track.file_name(), probed.start);
        }
        let shots = shots(order.recording, &looks, order.own_name, order.plan.frame);
        let all = order.plan.parts.iter().map(|part| count(*part)).sum();
        Ok(Self { tools, order, recording, work, shots, starts, go_on, done: Cell::new(0), all })
    }

    fn run(&self) -> Result<Vec<Content>, VideoError> {
        let plan = self.order.plan;
        self.may_go_on()?;
        self.voice()?;
        let mut made = Vec::new();
        for (i, part) in plan.parts.iter().enumerate() {
            // Named for what is in it: the plan for the rest of a call has fewer files than the first one had.
            let path = self.work.join(format!("{}-{}-{}.mp4", plan.limit, part.from, part.to));
            // One that was done before the app was closed, or before the connection went away.
            if !path.is_file() {
                self.within_the_limit(*part, &path)?;
            }
            self.done.set(plan.parts[..=i].iter().map(|part| count(*part)).sum());
            made.push(Content::OnDisk(path));
        }
        Ok(made)
    }

    fn may_go_on(&self) -> Result<(), VideoError> {
        let percent = (self.done.get() * 100 / self.all.max(1)).min(99) as u32;
        if (self.go_on)(percent) {
            Ok(())
        } else {
            Err(VideoError::Stopped)
        }
    }

    /// Where something is written until it is whole. What is there is taken away and not written over: the app may have
    /// been closed in the middle, and the process of then goes on writing into its own file for a while.
    fn fresh(&self, name: &str) -> PathBuf {
        let partial = self.work.join(format!("partial-{name}"));
        let _ = fs::remove_file(&partial);
        partial
    }

    /// The sound of the call as one voice. The user is in it only when the others could hear them.
    fn voice(&self) -> Result<(), VideoError> {
        let made = self.work.join(VOICE);
        if made.is_file() {
            return Ok(());
        }
        let mut command = self.tools.ffmpeg();
        let mut delays = Vec::new();
        for track in self.order.recording.tracks.iter().filter(|track| track.media == TrackMedia::Sound) {
            let path = self.recording.join(track.file_name());
            if let Some(probed) = self.tools.probe(&path, SOUND) {
                command.arg("-i").arg(path);
                delays.push(track.offset + probed.start);
            }
        }
        let partial = self.fresh(VOICE);
        let length = seconds(self.order.recording.duration.max(1000));
        command.args(["-filter_complex", &voice_graph(&delays, self.order.own_voice), "-map", "[voice]"]);
        command.args(["-t", &length, "-sample_fmt", "s16", "-c:a", "flac"]).arg(&partial);
        let running = self.start(command.stdin(Stdio::null()), SOUND_LOG)?;
        self.wait(running, SOUND_LOG)?;
        fs::rename(partial, made).map_err(broken)
    }

    fn within_the_limit(&self, part: Stretch, path: &Path) -> Result<(), VideoError> {
        let before = self.done.get();
        for share in SHARES {
            let partial = self.fresh("video.mp4");
            self.done.set(before);
            self.film(part, self.order.plan.picture_bits / 100 * share, &partial)?;
            if fs::metadata(&partial).map_err(broken)?.len() <= self.order.plan.limit {
                return fs::rename(&partial, path).map_err(broken);
            }
        }
        Err(VideoError::Failed(Trouble::TooBig))
    }

    /// One file, from the first of its pictures to the last.
    fn film(&self, part: Stretch, bits: u32, to: &Path) -> Result<(), VideoError> {
        let mut command = self.encoder(part, bits, to);
        let mut encoder = self.start(command.stdin(Stdio::piped()), VIDEO_LOG)?;
        let mut into = encoder.0.stdin.take().expect("it was asked for");
        let (first, last) = (picture_at(part.from), picture_at(part.from) + count(part));
        for (i, shot) in self.shots.iter().enumerate() {
            // The last one holds until the end, whatever was rounded on the way.
            let end = if i + 1 == self.shots.len() { last } else { picture_at(shot.to).min(last) };
            let begin = picture_at(shot.from).max(first);
            if begin < end {
                self.shoot(shot, begin..end, &mut into)?;
            }
        }
        drop(into);
        self.wait(encoder, VIDEO_LOG)
    }

    fn encoder(&self, part: Stretch, bits: u32, to: &Path) -> Command {
        let Size { width, height } = self.order.plan.frame;
        let threads = thread::available_parallelism().map_or(1, |all| (all.get() / 2).clamp(1, 4));
        let mut command = self.tools.ffmpeg();
        command.args(["-f", "rawvideo", "-pixel_format", "yuv420p", "-video_size", &format!("{width}x{height}")]);
        command.args(["-framerate", &PICTURES_A_SECOND.to_string(), "-i", "pipe:0"]);
        command.args(["-ss", &seconds(part.from), "-t", &seconds(part.length().max(1))]);
        command.arg("-i").arg(self.work.join(VOICE)).args(["-map", "0:v:0", "-map", "1:a:0"]);
        command.args(["-vf", "setparams=range=tv:colorspace=bt709:color_primaries=bt709:color_trc=bt709"]);
        command.args(["-c:v", "libx264", "-preset", "medium", "-profile:v", "high", "-crf", QUALITY]);
        command.args(["-maxrate", &bits.to_string(), "-bufsize", &(bits * AHEAD_SECONDS).to_string()]);
        command.args(["-g", &WHOLE_EVERY.to_string(), "-threads", &threads.to_string()]);
        command.args(["-c:a", "aac", "-b:a", &SOUND_BITS.to_string(), "-movflags", "+faststart"]).arg(to);
        command
    }

    /// The pictures of one shot, each with its names, into the file that is being made.
    fn shoot(&self, shot: &Shot, pictures: Range<u64>, into: &mut ChildStdin) -> Result<(), VideoError> {
        let frame = self.order.plan.frame;
        let stamps = self.stamps(shot);
        let stamped = |picture: &mut [u8]| stamps.iter().for_each(|(stamp, x, y)| stamp.put(picture, frame, *x, *y));
        let mut cameras = if shot.pictures.is_empty() {
            None
        } else {
            let mut command = self.cameras(shot, &pictures);
            Some(self.start(command.stdin(Stdio::null()).stdout(Stdio::piped()), PICTURES_LOG)?)
        };
        let mut picture = ground(frame);
        stamped(&mut picture);
        let mut next = vec![0; picture.len()];
        for _ in pictures {
            if let Some(running) = &mut cameras {
                if running.0.stdout.as_mut().expect("it was asked for").read_exact(&mut next).is_ok() {
                    std::mem::swap(&mut picture, &mut next);
                    stamped(&mut picture);
                } else if running.0.wait().map_err(broken)?.success() {
                    // It had a little less than it said. The last picture stays.
                    cameras = None;
                } else {
                    return Err(self.complaint(PICTURES_LOG));
                }
            }
            into.write_all(&picture).map_err(|_| self.complaint(VIDEO_LOG))?;
            self.done.set(self.done.get() + 1);
            if self.done.get().is_multiple_of(u64::from(PICTURES_A_SECOND)) {
                self.may_go_on()?;
            }
        }
        Ok(())
    }

    /// The cameras of a shot in their places, one raw picture after another.
    fn cameras(&self, shot: &Shot, pictures: &Range<u64>) -> Command {
        let begin = (pictures.start * 1000 / u64::from(PICTURES_A_SECOND)) as OffsetMs;
        let mut command = self.tools.ffmpeg();
        for picture in &shot.pictures {
            let at = picture.at + begin - shot.from - self.starts[&picture.file];
            if at > 0 {
                // From the whole picture before it, and not only from there: a shared screen where nothing moves can go
                // long without another, and the one it had is still what it shows.
                command.args(["-noaccurate_seek", "-ss", &seconds(at)]);
            } else {
                command.args(["-itsoffset", &seconds(-at)]);
            }
            command.args(["-threads", "1", "-reinit_filter", "0", "-i"]).arg(self.recording.join(&picture.file));
        }
        command.args(["-filter_complex", &cameras_graph(shot, self.order.plan.frame), "-map", "[out]"]);
        command.args(["-frames:v", &(pictures.end - pictures.start).to_string()]);
        command.args(["-f", "rawvideo", "-pix_fmt", "yuv420p", "pipe:1"]);
        command
    }

    /// Whose each picture is, and when the call was where there is none.
    fn stamps(&self, shot: &Shot) -> Vec<(Stamp, usize, usize)> {
        let Size { width, height } = self.order.plan.frame;
        let (width, height) = (width as usize, height as usize);
        if shot.pictures.is_empty() {
            let middle = |all: usize, own: usize| (all - own) / 4 * 2;
            let when = labels::line(self.order.when, height as f32 / 16.0, width * 3 / 4);
            let placed = |line: Stamp| {
                let (x, y) = (middle(width, line.width), middle(height, line.height));
                (line, x, y)
            };
            return when.into_iter().map(placed).collect();
        }
        let letters = (height as f32 / 34.0).max(14.0);
        let margin = height / 180 * 2;
        let named = |picture: &Picture| {
            let place = picture.place;
            let name = labels::name(&picture.name, letters, (place.width as usize).checked_sub(2 * margin)?)?;
            let y = (place.y + place.height) as usize;
            let y = y.checked_sub(name.height + margin).filter(|y| *y >= place.y as usize)?;
            Some((name, place.x as usize + margin, y))
        };
        shot.pictures.iter().filter_map(named).collect()
    }

    fn start(&self, command: &mut Command, log: &str) -> Result<Running, VideoError> {
        let log = File::create(self.work.join(log)).map_err(broken)?;
        Running::start(command.stderr(log)).map_err(broken)
    }

    /// Until it ends by itself, or nobody wants it any more.
    fn wait(&self, mut running: Running, log: &str) -> Result<(), VideoError> {
        loop {
            match running.ended().map_err(broken)? {
                Some(true) => return Ok(()),
                Some(false) => return Err(self.complaint(log)),
                None => self.may_go_on()?,
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn complaint(&self, log: &str) -> VideoError {
        VideoError::Failed(last_words(&self.work.join(log)))
    }
}

/// Why `ffmpeg` gave up, out of the file that has what it said.
pub(crate) fn last_words(log: &Path) -> Trouble {
    let said = fs::read(log).unwrap_or_default();
    let said = String::from_utf8_lossy(&said);
    if said.contains("No space left on device") {
        return Trouble::DiskFull;
    }
    let last = said.lines().rev().find(|line| !line.trim().is_empty());
    other(&format!("ffmpeg: {}", last.unwrap_or("it ended without a word")))
}

fn other(said: &str) -> Trouble {
    Trouble::Other { said: said.chars().take(200).collect() }
}

fn failed(said: String) -> VideoError {
    VideoError::Failed(other(&said))
}

fn broken(error: io::Error) -> VideoError {
    match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => VideoError::Failed(Trouble::DiskFull),
        _ => failed(error.to_string()),
    }
}

/// Which picture of the whole call is in sight at a moment of it.
fn picture_at(at: OffsetMs) -> u64 {
    (at.max(0) as u64 * u64::from(PICTURES_A_SECOND) + 500) / 1000
}

fn count(part: Stretch) -> u64 {
    (picture_at(part.to) - picture_at(part.from)).max(1)
}

pub(crate) fn seconds(ms: OffsetMs) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

fn ground(frame: Size) -> Vec<u8> {
    let dots = (frame.width * frame.height) as usize;
    let mut picture = vec![GROUND_LIGHT; dots];
    picture.resize(dots * 3 / 2, NO_COLOUR);
    picture
}

/// Both sides of every sound file, each where it belongs in the call, become one voice.
fn voice_graph(delays: &[OffsetMs], own_voice: &[Stretch]) -> String {
    if delays.is_empty() {
        return "anullsrc=r=48000:cl=mono[voice]".into();
    }
    let mut graph = String::new();
    for (i, delay) in delays.iter().enumerate() {
        // What was lost on the way is filled with silence, and nothing after it moves.
        graph.push_str(&format!(
            "[{i}:a:0]aresample=48000:async=1:first_pts=0,aformat=channel_layouts=stereo,adelay={delay}:all=1[s{i}];"
        ));
    }
    let all: String = (0..delays.len()).map(|i| format!("[s{i}]")).collect();
    let own = heard(own_voice);
    format!(
        "{graph}{all}amix=inputs={}:normalize=0,asplit=2[l][r];[l]pan=mono|c0=c0[others];\
         [r]pan=mono|c0=c1,asetnsamples=480,volume='{own}':eval=frame[own];\
         [others][own]amix=inputs=2:normalize=0,alimiter=limit=0.95:level=0,apad[voice]",
        delays.len()
    )
}

/// How loud the user is at the moment `t`: one inside the stretches and zero outside, with a slope of 20 ms so that
/// neither end is heard as a click.
fn heard(own_voice: &[Stretch]) -> String {
    let slope = |stretch: &Stretch| {
        let (from, to) = (seconds(stretch.from), seconds(stretch.to));
        format!("clip((t-{from})/0.02,0,1)*clip(({to}-t)/0.02,0,1)")
    };
    sum(&own_voice.iter().map(slope).collect::<Vec<_>>())
}

/// In halves of halves: `ffmpeg` gives up on a line of a hundred, and a long call has more than that.
fn sum(terms: &[String]) -> String {
    match terms {
        [] => "0".into(),
        [one] => one.clone(),
        _ => {
            let (left, right) = terms.split_at(terms.len() / 2);
            format!("({}+{})", sum(left), sum(right))
        }
    }
}

fn cameras_graph(shot: &Shot, frame: Size) -> String {
    let mut graph =
        format!("color=c={GROUND}:s={}x{}:r={PICTURES_A_SECOND},format=yuv420p[on0]", frame.width, frame.height);
    for (i, picture) in shot.pictures.iter().enumerate() {
        let place = picture.place;
        // With an opacity, though all of it is opaque: a phone that is turned gives another shape in the middle of a file,
        // and without one `ffmpeg` stretches it to the first.
        graph.push_str(&format!(
            ";[{i}:v:0]fps={PICTURES_A_SECOND}:start_time=0,\
             scale={}:{}:force_original_aspect_ratio=decrease:force_divisible_by=2:out_color_matrix=bt709:out_range=tv,\
             setsar=1,format=yuva420p[p{i}];[on{i}][p{i}]overlay=x={}+({}-w)/2:y={}+({}-h)/2:format=yuv420[on{}]",
            place.width,
            place.height,
            place.x,
            place.width,
            place.y,
            place.height,
            i + 1
        ));
    }
    let last = graph.rfind("[on").expect("there is always the ground");
    graph.truncate(last);
    graph + "[out]"
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_camera_file_that_does_not_say_its_length_can_still_be_used() {
        let whole = json!({ "streams": [{ "width": 640, "height": 360 }],
                            "packets": [{ "pts_time": "0.033000" }, { "pts_time": "0.1" }, { "pts_time": "0.0666" }, {}],
                            "format": { "start_time": "0.033000", "duration": "12.500000" } });
        let probed = read_probe(&whole).unwrap();
        assert_eq!((probed.size, probed.length, probed.start), (Size { width: 640, height: 360 }, 12_500, 33));
        assert_eq!(probed.pictures, [33, 67, 100], "in the order they are seen");
        let cut = json!({ "streams": [{ "width": 640, "height": 360 }], "format": { "start_time": "0.0" } });
        assert_eq!(read_probe(&cut).unwrap().length, 0);
        assert!(read_probe(&json!({ "streams": [], "format": {} })).is_none(), "and one with no picture cannot");
    }

    #[test]
    fn every_moment_belongs_to_one_picture() {
        let parts = [Stretch { from: 0, to: 20_333 }, Stretch { from: 20_333, to: 40_666 }];
        assert_eq!(picture_at(20_333), 305);
        assert_eq!(parts.iter().map(|part| count(*part)).sum::<u64>(), picture_at(40_666));
        assert_eq!(count(Stretch { from: 10, to: 10 }), 1, "a file has at least one");
    }

    #[test]
    fn outside_their_stretches_the_user_is_silent() {
        assert_eq!(heard(&[]), "0");
        let both = [Stretch { from: 0, to: 1500 }, Stretch { from: 65_050, to: 70_000 }];
        assert_eq!(
            heard(&both),
            "(clip((t-0.000)/0.02,0,1)*clip((1.500-t)/0.02,0,1)+clip((t-65.050)/0.02,0,1)*clip((70.000-t)/0.02,0,1))"
        );
    }
}
