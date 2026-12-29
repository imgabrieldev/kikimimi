//! One video out of a recording's files, made by `ffmpeg`:
//!
//! ```text
//! sound files ─ ffmpeg ─ voice.flac ──────────────────────────────────────────────────┐
//! the cameras of a shot ─ ffmpeg ─ pictures ─ with faces, names and borders ─ ffmpeg ─┴─ one file of the video
//! ```
//!
//! What is in the picture, and when, is the domain's. Each shot has a process of its own, so a camera that comes or goes
//! upsets nothing else, and every picture is counted here on its way: the count is what keeps it in step with the sound.
//! What stands still in a shot is drawn once. Only the borders are drawn on each picture.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use super::borders::{strength, Border};
use super::faces::{self, Portrait, PORTRAIT};
use super::labels::{self, Stamp};
use super::paint::Patch;
use crate::adapters::driven::ffmpeg::{other, seconds, Ffmpeg, Tools};
use crate::adapters::driven::recording_store::folder::only_for_the_owner;
use crate::domain::feed::TrackMedia;
use crate::domain::mosaic::{cameras_off, shots, Look, Place, Shot, Shows, Tile};
use crate::domain::outbox::Trouble;
use crate::domain::recording::{CameraOff, RecordingId, Track};
use crate::domain::video::{Size, Stretch, AHEAD_SECONDS, PICTURES_A_SECOND, SOUND_BITS};
use crate::domain::OffsetMs;
use crate::ports::driven::video_maker::{Made, VideoError, VideoMaker, VideoOrder};
use crate::ports::driven::Content;

/// How `ffprobe` calls the first picture and the first sound of a file.
const PICTURE: &str = "v:0";
const SOUND: &str = "a:0";
const VOICE: &str = "voice.flac";

/// How dark it is where there is nobody, as the light of a dot and as a colour.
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

    fn make(&self, order: &VideoOrder, go_on: &dyn Fn(u32) -> bool) -> Result<Made, VideoError> {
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
    /// `None` for a file that cannot be read, or has nothing of the `kind` in it.
    fn probe(&self, path: &Path, kind: &str) -> Option<Probed> {
        let mut command = self.ffprobe();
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

    /// Somebody's picture, whatever its size and format are. `None` for one that cannot be read.
    fn portrait(&self, path: &Path) -> Option<Portrait> {
        let mut command = self.ffmpeg();
        let filter = format!(
            "scale={PORTRAIT}:{PORTRAIT}:force_original_aspect_ratio=increase:out_color_matrix=bt709:out_range=tv,\
             crop={PORTRAIT}:{PORTRAIT}"
        );
        command.arg("-i").arg(path).args(["-frames:v", "1", "-vf", &filter]);
        command.args(["-f", "rawvideo", "-pix_fmt", "yuv444p", "pipe:1"]);
        let made = command.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        Portrait::of(made.stdout).filter(|_| made.status.success())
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

struct Job<'a> {
    tools: Tools,
    order: &'a VideoOrder<'a>,
    recording: PathBuf,
    work: PathBuf,
    shots: Vec<Shot>,
    /// Where each camera's file begins, by its name.
    starts: BTreeMap<String, OffsetMs>,
    cameras_off: Vec<CameraOff>,
    /// The pictures of those who are in sight without a camera, by their place among the faces.
    portraits: BTreeMap<usize, Portrait>,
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
        let has_pictures =
            |track: &&Track| matches!(track.media, TrackMedia::Camera | TrackMedia::OwnCamera | TrackMedia::Window);
        for track in order.recording.tracks.iter().filter(has_pictures) {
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
        let shots = shots(order.recording, &looks, order.faces, order.own_name, order.plan.frame);
        let cameras_off = cameras_off(order.recording, &looks);
        let mut portraits = BTreeMap::new();
        for (who, face) in order.faces.iter().enumerate() {
            let is_theirs = |tile: &Tile| tile.shows == Shows::Face && tile.who == Some(who);
            let picture = face.picture.as_ref().filter(|_| shots.iter().any(|shot| shot.tiles.iter().any(is_theirs)));
            if !go_on(0) {
                return Err(VideoError::Stopped);
            }
            portraits.extend(picture.and_then(|picture| tools.portrait(&recording.join(picture))).map(|it| (who, it)));
        }
        let all = order.plan.parts.iter().map(|part| count(*part)).sum();
        Ok(Self {
            tools,
            order,
            recording,
            work,
            shots,
            cameras_off,
            starts,
            portraits,
            go_on,
            done: Cell::new(0),
            all,
        })
    }

    fn run(self) -> Result<Made, VideoError> {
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
        Ok(Made { files: made, cameras_off: self.cameras_off })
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
        self.wait(Ffmpeg::start(command.stdin(Stdio::null())).map_err(broken)?)?;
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
        let mut encoder = Ffmpeg::start(command.stdin(Stdio::piped())).map_err(broken)?;
        let (first, last) = (picture_at(part.from), picture_at(part.from) + count(part));
        for (i, shot) in self.shots.iter().enumerate() {
            // The last one holds until the end, whatever was rounded on the way.
            let end = if i + 1 == self.shots.len() { last } else { picture_at(shot.to).min(last) };
            let begin = picture_at(shot.from).max(first);
            if begin < end {
                self.shoot(shot, begin..end, &mut encoder)?;
            }
        }
        // There are no more.
        encoder.running.0.stdin = None;
        self.wait(encoder)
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

    /// The pictures of one shot, each with its faces, names and borders, into the file that is being made.
    fn shoot(&self, shot: &Shot, pictures: Range<u64>, encoder: &mut Ffmpeg) -> Result<(), VideoError> {
        let frame = self.order.plan.frame;
        let (faces, stamps, borders) = (self.faces(shot), self.stamps(shot), self.borders(shot));
        let dressed = |picture: &mut [u8]| {
            faces.iter().for_each(|(face, place)| face.put(picture, frame, place.x as usize, place.y as usize));
            stamps.iter().for_each(|(stamp, x, y)| stamp.put(picture, frame, *x, *y));
        };
        let mut cameras = if films(shot).next().is_none() {
            None
        } else {
            let mut command = self.cameras(shot, &pictures);
            Some(Ffmpeg::start(command.stdin(Stdio::null()).stdout(Stdio::piped())).map_err(broken)?)
        };
        let mut picture = ground(frame);
        dressed(&mut picture);
        let (mut next, mut lit) = (vec![0; picture.len()], vec![0; picture.len()]);
        for number in pictures {
            if let Some(ffmpeg) = &mut cameras {
                let process = &mut ffmpeg.running.0;
                if process.stdout.as_mut().expect("it was asked for").read_exact(&mut next).is_ok() {
                    std::mem::swap(&mut picture, &mut next);
                    dressed(&mut picture);
                } else if process.wait().map_err(broken)?.success() {
                    // It had a little less than it said. The last picture stays.
                    cameras = None;
                } else {
                    return Err(VideoError::Failed(ffmpeg.why()));
                }
            }
            let at = moment_of(number);
            let lights = borders.iter().map(|(border, speaks)| (border, strength(speaks, at)));
            let lights: Vec<_> = lights.filter(|(_, strength)| *strength > 0).collect();
            let shown = if lights.is_empty() {
                &picture
            } else {
                // On a copy: the picture may be the last one, and then it stays for the next too.
                lit.copy_from_slice(&picture);
                lights.iter().for_each(|(border, strength)| border.put(&mut lit, *strength));
                &lit
            };
            let into = encoder.running.0.stdin.as_mut().expect("it was asked for");
            into.write_all(shown).map_err(|_| VideoError::Failed(encoder.why()))?;
            self.done.set(self.done.get() + 1);
            if self.done.get().is_multiple_of(u64::from(PICTURES_A_SECOND)) {
                self.may_go_on()?;
            }
        }
        Ok(())
    }

    /// The cameras of a shot in their places, one raw picture after another.
    fn cameras(&self, shot: &Shot, pictures: &Range<u64>) -> Command {
        let begin = moment_of(pictures.start);
        let mut command = self.tools.ffmpeg();
        for (file, at, _) in films(shot) {
            let at = at + begin - shot.from - self.starts[file];
            if at > 0 {
                // From the whole picture before it, and not only from there: a shared screen where nothing moves can go
                // long without another, and the one it had is still what it shows.
                command.args(["-noaccurate_seek", "-ss", &seconds(at)]);
            } else {
                command.args(["-itsoffset", &seconds(-at)]);
            }
            command.args(["-threads", "1", "-reinit_filter", "0", "-i"]).arg(self.recording.join(file));
        }
        command.args(["-filter_complex", &cameras_graph(shot, self.order.plan.frame), "-map", "[out]"]);
        command.args(["-frames:v", &(pictures.end - pictures.start).to_string()]);
        command.args(["-f", "rawvideo", "-pix_fmt", "yuv420p", "pipe:1"]);
        command
    }

    /// The tiles without a camera, whole and with their names.
    fn faces<'s>(&self, shot: &'s Shot) -> Vec<(Patch, &'s Place)> {
        let colours = faces::colours(self.order.faces);
        let drawn = |tile: &'s Tile| {
            let place = &tile.place;
            let size = Size { width: place.width, height: place.height };
            let label = self.label(tile);
            let below = label.as_ref().map_or(0, |(_, _, y)| (place.y + place.height) as usize - y);
            let mut patch = match (&tile.shows, tile.who) {
                (Shows::Face, Some(who)) => {
                    faces::face(size, below, colours[who], &tile.name, self.portraits.get(&who))
                }
                (Shows::More(count), _) => faces::more(size, *count),
                _ => return None,
            };
            if let Some((name, x, y)) = label {
                name.put(&mut patch.dots, size, x - place.x as usize, y - place.y as usize);
            }
            Some((patch, place))
        };
        shot.tiles.iter().filter_map(drawn).collect()
    }

    /// Of everybody who is in sight and known, with when they speak.
    fn borders(&self, shot: &Shot) -> Vec<(Border, &'a [Stretch])> {
        let of = |tile: &Tile| {
            Some((Border::of(tile.place, self.order.plan.frame), &self.order.faces.get(tile.who?)?.speaks[..]))
        };
        shot.tiles.iter().filter_map(of).collect()
    }

    /// Whose each camera is, and when the call was where nobody is in sight.
    fn stamps(&self, shot: &Shot) -> Vec<(Stamp, usize, usize)> {
        let Size { width, height } = self.order.plan.frame;
        let (width, height) = (width as usize, height as usize);
        if shot.tiles.is_empty() {
            let middle = |all: usize, own: usize| (all - own) / 4 * 2;
            let when = labels::line(self.order.when, height as f32 / 16.0, width * 3 / 4);
            let placed = |line: Stamp| {
                let (x, y) = (middle(width, line.width), middle(height, line.height));
                (line, x, y)
            };
            return when.into_iter().map(placed).collect();
        }
        shot.tiles.iter().filter(|tile| film(tile).is_some()).filter_map(|tile| self.label(tile)).collect()
    }

    /// The name of a tile, and where it is in the picture.
    fn label(&self, tile: &Tile) -> Option<(Stamp, usize, usize)> {
        let (place, height) = (tile.place, self.order.plan.frame.height as usize);
        let letters = (height as f32 / 34.0).max(14.0);
        // Clear of the border.
        let margin = height / 120 * 2;
        let name = labels::name(&tile.name, letters, (place.width as usize).checked_sub(2 * margin)?)?;
        let y = (place.y + place.height) as usize;
        let y = y.checked_sub(name.height + margin).filter(|y| *y >= place.y as usize)?;
        Some((name, place.x as usize + margin, y))
    }

    /// Until it ends by itself, or nobody wants it any more.
    fn wait(&self, mut ffmpeg: Ffmpeg) -> Result<(), VideoError> {
        loop {
            match ffmpeg.running.ended().map_err(broken)? {
                Some(true) => return Ok(()),
                Some(false) => return Err(VideoError::Failed(ffmpeg.why())),
                None => self.may_go_on()?,
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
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

fn moment_of(picture: u64) -> OffsetMs {
    (picture * 1000 / u64::from(PICTURES_A_SECOND)) as OffsetMs
}

fn count(part: Stretch) -> u64 {
    (picture_at(part.to) - picture_at(part.from)).max(1)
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

/// The file of a tile's camera, the moment of it that the shot begins at, and its place.
fn film(tile: &Tile) -> Option<(&String, OffsetMs, Place)> {
    match &tile.shows {
        Shows::Camera { file, at } => Some((file, *at, tile.place)),
        Shows::Face | Shows::More(_) => None,
    }
}

fn films(shot: &Shot) -> impl Iterator<Item = (&String, OffsetMs, Place)> {
    shot.tiles.iter().filter_map(film)
}

fn cameras_graph(shot: &Shot, frame: Size) -> String {
    let mut graph =
        format!("color=c={GROUND}:s={}x{}:r={PICTURES_A_SECOND},format=yuv420p[on0]", frame.width, frame.height);
    for (i, (_, _, place)) in films(shot).enumerate() {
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
