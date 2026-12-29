//! The sound of a recording as the engine takes it: one side at a time, and only where somebody speaks.

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{self, Stdio};
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use super::listening::{broken, Progress};
use crate::adapters::driven::ffmpeg::{Ffmpeg, Tools};
use crate::domain::huddle::Side;
use crate::domain::recording::Track;
use crate::domain::speech::{pieces, STEP_MS};
use crate::domain::video::Stretch;
use crate::domain::OffsetMs;
use crate::ports::driven::transcriber::TranscriberError;

/// The engine hears 16,000 samples of 16 bits a second. In the file each one of the others is followed by one of the
/// user.
const BYTES_A_MS: u64 = 64;
const STEP_BYTES: u64 = STEP_MS as u64 * BYTES_A_MS;
/// The others are on the left and the user is on the right. What was lost on the way is filled with silence, and
/// nothing after it moves.
const BOTH: &str = "aresample=16000:async=1:first_pts=0,aformat=sample_fmts=s16:channel_layouts=stereo";
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// One side of a track.
pub(super) struct Sound {
    pub(super) side: Side,
    /// When it begins in the recording.
    pub(super) offset: OffsetMs,
    /// Where somebody speaks.
    pub(super) pieces: Vec<Stretch>,
    /// Of both sides.
    samples: Rc<File>,
}

impl Sound {
    fn new(side: Side, offset: OffsetMs, samples: Rc<File>) -> io::Result<Self> {
        (&*samples).rewind()?;
        let pieces = pieces(&loudness(BufReader::new(&*samples), side)?);
        Ok(Self { side, offset, pieces, samples })
    }

    /// The samples of a piece.
    pub(super) fn read(&self, piece: Stretch) -> io::Result<Vec<u8>> {
        let mut from = &*self.samples;
        from.seek(SeekFrom::Start(piece.from as u64 * BYTES_A_MS))?;
        let mut samples = Vec::new();
        from.take(piece.length() as u64 * BYTES_A_MS).read_to_end(&mut samples)?;
        Ok(one_side(&samples, self.side))
    }
}

/// Both sides of a track, out of the recording's `folder` and by way of a file on the disk of `home`.
pub(super) fn sides(
    tools: &Tools,
    folder: &Path,
    track: &Track,
    home: &Path,
    progress: &Progress,
) -> Result<[Sound; 2], TranscriberError> {
    let samples = Rc::new(nameless(home).map_err(broken)?);
    write_samples(tools, &folder.join(track.file_name()), &samples, progress)?;
    let sound = |side| Sound::new(side, track.offset, samples.clone()).map_err(broken);
    Ok([sound(Side::Others)?, sound(Side::User)?])
}

/// A file without a name. Nobody else can open it, and it is gone when nobody has it open any more, whatever ended this
/// program.
fn nameless(home: &Path) -> io::Result<File> {
    fs::create_dir_all(home)?;
    let name = home.join(format!("listening.{}", process::id()));
    let file = File::options().read(true).write(true).create(true).truncate(true).open(&name)?;
    fs::remove_file(&name)?;
    Ok(file)
}

fn write_samples(tools: &Tools, sound: &Path, into: &File, progress: &Progress) -> Result<(), TranscriberError> {
    let mut command = tools.ffmpeg();
    // With the times that are in the file. One that begins late would seem to begin at once.
    command.args(["-copyts", "-i"]).arg(sound).args(["-map", "0:a:0", "-af", BOTH, "-f", "s16le", "pipe:1"]);
    command.stdin(Stdio::null()).stdout(into.try_clone().map_err(broken)?);
    let mut ffmpeg = Ffmpeg::start(&mut command).map_err(broken)?;
    loop {
        progress.tell(0, 0)?;
        match ffmpeg.running.ended().map_err(broken)? {
            Some(true) => return Ok(()),
            Some(false) => return Err(TranscriberError::Failed(ffmpeg.why())),
            None => thread::sleep(LOOK_AGAIN),
        }
    }
}

/// How loud each step of a side is. The samples go by and are not kept: an hour of them is two hundred megabytes.
fn loudness(mut samples: impl Read, side: Side) -> io::Result<Vec<u16>> {
    let mut loudness = Vec::new();
    let mut step = Vec::new();
    while samples.by_ref().take(STEP_BYTES).read_to_end(&mut step)? > 0 {
        loudness.push(mean(&one_side(&step, side)));
        step.clear();
    }
    Ok(loudness)
}

/// The samples of one side, out of those of both.
fn one_side(both: &[u8], side: Side) -> Vec<u8> {
    let first = if side == Side::Others { 0 } else { 2 };
    let (both, _) = both.as_chunks::<4>();
    both.iter().flat_map(|two| [two[first], two[first + 1]]).collect()
}

/// How far the samples are from silence on average.
fn mean(step: &[u8]) -> u16 {
    let (samples, _) = step.as_chunks::<2>();
    let sum: u32 = samples.iter().map(|sample| u32::from(i16::from_le_bytes(*sample).unsigned_abs())).sum();
    u16::try_from(sum / samples.len().max(1) as u32).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As they are in the file.
    fn bytes(others: &[i16], user: &[i16]) -> Vec<u8> {
        others.iter().zip(user).flat_map(|(others, user)| [others.to_le_bytes(), user.to_le_bytes()].concat()).collect()
    }

    /// How loud it is on the side of the others while the user is silent, and the other way round.
    fn loud(samples: &[i16]) -> [Vec<u16>; 2] {
        let silence = vec![0; samples.len()];
        let others = loudness(&bytes(samples, &silence)[..], Side::Others).unwrap();
        [others, loudness(&bytes(&silence, samples)[..], Side::User).unwrap()]
    }

    #[test]
    fn each_step_is_as_loud_as_its_samples_are_on_average() {
        let step = |sample: i16| [sample, -sample].repeat(160);
        let sound = [step(0), step(300), [step(900)[..160].to_vec(), step(100)[..160].to_vec()].concat()].concat();
        assert_eq!(loud(&sound), [[0, 300, 500]; 2]);
        assert_eq!(loud(&[i16::MIN; 320]), [[32_768]; 2]);
    }

    #[test]
    fn a_last_step_that_is_short_is_not_quieter_for_it() {
        assert_eq!(loud(&[vec![700; 320], vec![700; 16]].concat()), [[700, 700]; 2]);
        assert_eq!(loud(&[]), [[0; 0]; 2]);
    }
}
