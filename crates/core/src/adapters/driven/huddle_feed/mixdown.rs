//! One channel out of all that a device gives. An interface with six inputs gives all six, also when a microphone is in
//! only one of them, and the mean of them would have that one at a sixth of its loudness. So each channel weighs as
//! much as was heard of it just before. This runs on the device's own thread: nothing here allocates or waits.

use std::ops::RangeInclusive;

/// Of a device with more channels the others are left out.
const MOST: usize = 32;
/// How long a channel that is quiet again takes to lose most of its weight. Whoever talks takes a breath now and then.
const FADE_SECONDS: f32 = 0.5;
/// A device is at its loudest at 1. What is far above that is no sound.
const NO_SOUND: f32 = 8.0;
/// No device has more or fewer samples a second. Room is made for as many as it says that it has.
const RATES: RangeInclusive<f64> = 1_000.0..=1_000_000.0;

/// How one stream of a device gives its sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Format {
    pub rate: f64,
    pub is_float: bool,
    pub bits: u32,
}

/// How many samples a second a device with these streams has. `None` when they do not agree, or when one of them cannot
/// be mixed: a device gives floating point of 32 bits unless somebody asked it for something else.
pub fn rate(streams: &[Format]) -> Option<u32> {
    let is_known = |stream: &Format| stream.is_float && stream.bits == 32 && RATES.contains(&stream.rate);
    let first = streams.first()?;
    let is_one = streams.iter().all(|stream| is_known(stream) && stream.rate == first.rate);
    is_one.then_some(first.rate.round() as u32)
}

/// One of the channels that take turns in a buffer.
#[derive(Debug, Clone, Copy)]
pub struct Channel<'a> {
    buffer: &'a [f32],
    first: usize,
    step: usize,
}

impl<'a> Channel<'a> {
    /// All `count` channels of a buffer.
    pub fn all(buffer: &'a [f32], count: usize) -> impl Iterator<Item = Self> + Clone + 'a {
        (0..count).map(move |first| Self { buffer, first, step: count })
    }

    fn len(&self) -> usize {
        self.buffer.len() / self.step
    }

    fn at(&self, which: usize) -> f32 {
        let sample = self.buffer.get(which * self.step + self.first).copied();
        sample.filter(|sample| sample.abs() < NO_SOUND).unwrap_or(0.0)
    }
}

pub struct Mixdown {
    rate: f32,
    powers: [f32; MOST],
    /// They begin at zero, so the first sound fades in.
    weights: [f32; MOST],
}

impl Mixdown {
    pub fn new(rate: u32) -> Self {
        Self { rate: rate as f32, powers: [0.0; MOST], weights: [0.0; MOST] }
    }

    /// As long as the shortest of the channels. The weights glide from what they were before, because a step in them
    /// could be heard.
    pub fn mix<'a>(
        &mut self,
        channels: impl Iterator<Item = Channel<'a>> + Clone + 'a,
    ) -> impl ExactSizeIterator<Item = f32> + 'a {
        let count = channels.clone().map(|channel| channel.len()).min().unwrap_or(0);
        let before = self.weights;
        if count > 0 {
            self.weigh(channels.clone(), count);
        }
        let after = self.weights;
        (0..count).map(move |which| {
            let along = (which + 1) as f32 / count as f32;
            let weights = before.iter().zip(&after).map(|(before, after)| before + (after - before) * along);
            channels.clone().zip(weights).map(|(channel, weight)| channel.at(which) * weight).sum()
        })
    }

    fn weigh<'a>(&mut self, channels: impl Iterator<Item = Channel<'a>> + Clone, count: usize) {
        let fade = 1.0 - (-(count as f32) / (self.rate * FADE_SECONDS)).exp();
        for (power, channel) in self.powers.iter_mut().zip(channels.clone()) {
            let samples = (0..count).map(|which| channel.at(which));
            let now = samples.map(|sample| sample * sample).sum::<f32>() / count as f32;
            *power = if now > *power { now } else { *power + (now - *power) * fade };
        }
        let powers = &self.powers[..channels.count().min(MOST)];
        let all: f32 = powers.iter().sum();
        for (weight, power) in self.weights.iter_mut().zip(powers) {
            *weight = if all > 0.0 { power / all } else { 1.0 / powers.len() as f32 };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const COUNT: usize = 480;

    /// A hundredth of a second with a voice in one of the channels and as much noise in each of the others.
    fn buffer(channels: usize, talks: usize, voice: f32, noise: f32) -> Vec<f32> {
        let sign = |which| if which % 2 == 0 { 1.0 } else { -1.0 };
        let frame = |which| (0..channels).map(move |one| sign(which) * if one == talks { voice } else { noise });
        (0..COUNT).flat_map(frame).collect()
    }

    fn mix(mixdown: &mut Mixdown, buffers: &[(&[f32], usize)]) -> Vec<f32> {
        let channels = buffers.iter().flat_map(|(buffer, count)| Channel::all(buffer, *count));
        mixdown.mix(channels).collect()
    }

    /// One that has gone on for a while.
    fn after(buffers: &[(&[f32], usize)]) -> Mixdown {
        let mut mixdown = Mixdown::new(RATE);
        for _ in 0..10 {
            mix(&mut mixdown, buffers);
        }
        mixdown
    }

    fn loudness(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |loudest, sample| sample.abs().max(loudest))
    }

    #[test]
    fn a_device_is_heard_when_all_its_streams_are_floating_point_at_one_rate() {
        let stream = Format { rate: 44_100.0, is_float: true, bits: 32 };
        assert_eq!(rate(&[stream]), Some(44_100));
        assert_eq!(rate(&[stream, stream]), Some(44_100));
        assert_eq!(rate(&[Format { rate: 47_999.6, ..stream }]), Some(48_000));
        assert_eq!(rate(&[Format { rate: 192_000.0, ..stream }]), Some(192_000));
        assert_eq!(rate(&[]), None);
        assert_eq!(rate(&[stream, Format { rate: 48_000.0, ..stream }]), None);
        for other in [
            Format { is_float: false, ..stream },
            Format { bits: 64, ..stream },
            Format { rate: 0.0, ..stream },
            Format { rate: f64::NAN, ..stream },
            Format { rate: 1e12, ..stream },
        ] {
            assert_eq!(rate(&[other]), None, "{other:?}");
            assert_eq!(rate(&[stream, other]), None, "{other:?}");
        }
    }

    #[test]
    fn a_single_channel_stays_as_it_is_once_it_has_faded_in() {
        let sound = buffer(1, 0, 0.3, 0.0);
        let mut mixdown = Mixdown::new(RATE);
        let first = mix(&mut mixdown, &[(&sound, 1)]);
        assert!(first[0].abs() < 0.001 && first[COUNT - 1].abs() == 0.3, "{first:?}");
        assert_eq!(mix(&mut mixdown, &[(&sound, 1)]), sound);
    }

    #[test]
    fn one_microphone_in_an_interface_of_six_is_as_loud_as_alone() {
        let sound = buffer(6, 2, 0.25, 0.0);
        let heard = mix(&mut after(&[(&sound, 6)]), &[(&sound, 6)]);
        assert!(heard.iter().all(|sample| (sample.abs() - 0.25).abs() < 1e-4), "{heard:?}");
    }

    #[test]
    fn channels_that_hear_the_same_are_their_mean() {
        let sound = buffer(2, 0, 0.4, 0.4);
        let heard = mix(&mut after(&[(&sound, 2)]), &[(&sound, 2)]);
        assert!((loudness(&heard) - 0.4).abs() < 1e-4, "{heard:?}");
    }

    #[test]
    fn channels_in_buffers_of_their_own_are_the_same_as_in_one() {
        let one = buffer(3, 1, 0.5, 0.01);
        let own = [0, 1, 2].map(|which| one.iter().skip(which).step_by(3).copied().collect::<Vec<_>>());
        let two: Vec<f32> = one.chunks(3).flat_map(|frame| [frame[0], frame[1]]).collect();
        let mixed = |buffers: &[(&[f32], usize)]| mix(&mut after(buffers), buffers);
        let whole = mixed(&[(&one, 3)]);
        assert_eq!(mixed(&[(&own[0], 1), (&own[1], 1), (&own[2], 1)]), whole);
        assert_eq!(mixed(&[(&two, 2), (&own[2], 1)]), whole);
    }

    #[test]
    fn a_voice_keeps_its_weight_for_as_long_as_a_breath() {
        let (voice, breath) = (buffer(4, 0, 0.3, 0.0), buffer(4, 0, 0.01, 0.01));
        let mut mixdown = after(&[(&voice, 4)]);
        for _ in 0..30 {
            mix(&mut mixdown, &[(&breath, 4)]);
        }
        assert!(mix(&mut mixdown, &[(&voice, 4)])[0].abs() > 0.29, "from the first sample on");
        for _ in 0..1000 {
            mix(&mut mixdown, &[(&breath, 4)]);
        }
        let one = mix(&mut mixdown, &[(&buffer(4, 0, 0.01, 0.0), 4)]);
        assert!(loudness(&one) < 0.004, "after ten seconds it is one of four again");
    }

    #[test]
    fn the_weights_glide_when_another_one_talks() {
        let steady =
            |talks: usize| (0..COUNT * 2).map(|at| if at % 2 == talks { 0.5 } else { 0.0 }).collect::<Vec<_>>();
        let (first, second) = (steady(0), steady(1));
        let mut heard = Vec::new();
        let mut mixdown = after(&[(&first, 2)]);
        for sound in [&first, &second, &second] {
            heard.extend(mix(&mut mixdown, &[(sound, 2)]));
        }
        let step = |two: &[f32]| (two[0] - two[1]).abs();
        let steps: Vec<f32> = heard[COUNT..].windows(2).map(step).collect();
        assert!(loudness(&steps) < 0.002, "{steps:?}");
        assert!(heard[COUNT * 2 - 1] > 0.24, "and it is heard at once");
    }

    #[test]
    fn silence_is_silence_and_the_faintest_sound_is_not() {
        let (silent, faint) = (vec![0.0; COUNT * 2], vec![1e-9; COUNT * 2]);
        let mut mixdown = after(&[(&silent, 2)]);
        assert!(mix(&mut mixdown, &[(&silent, 2)]).iter().all(|sample| *sample == 0.0));
        assert!(mix(&mut mixdown, &[(&faint, 2)]).iter().all(|sample| *sample != 0.0));
    }

    #[test]
    fn what_is_no_sound_is_silence_and_does_no_harm_later() {
        let sound = buffer(1, 0, 0.3, 0.0);
        let mut mixdown = after(&[(&sound, 1)]);
        let broken = [f32::NAN, f32::INFINITY, -1e30, 0.3];
        assert_eq!(mix(&mut mixdown, &[(&broken, 1)]), [0.0, 0.0, 0.0, 0.3]);
        assert_eq!(mix(&mut mixdown, &[(&sound, 1)]), sound);
    }

    #[test]
    fn buffers_that_do_not_match_do_no_harm() {
        let sound = buffer(1, 0, 0.3, 0.0);
        let mut mixdown = after(&[(&sound, 1)]);
        assert_eq!(mix(&mut mixdown, &[(&sound, 1), (&sound[..7], 2)]).len(), 3, "as long as the shortest");
        assert_eq!(mix(&mut mixdown, &[(&sound, 1), (&[], 1)]), [] as [f32; 0]);
        assert_eq!(mix(&mut mixdown, &[(&sound, 0)]), [] as [f32; 0]);
        assert_eq!(mix(&mut mixdown, &[]), [] as [f32; 0]);
        let many = buffer(MOST + 8, MOST, 0.5, 0.1);
        let heard = mix(&mut mixdown, &[(&many, MOST + 8)]);
        assert_eq!(heard.len(), COUNT);
        assert!((loudness(&heard) - 0.1).abs() < 1e-3, "what is over the most is left out");
    }
}
