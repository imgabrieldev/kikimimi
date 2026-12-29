//! The microphone, heard next to Slack. Nothing about it is changed, because Slack is using it: to ask for another
//! rate, or for the system's own cancelling of echoes, would change it for Slack too.

use objc2_core_audio::{
    kAudioDevicePropertyStreams, kAudioHardwarePropertyDefaultInputDevice, kAudioObjectPropertyScopeInput,
    kAudioStreamPropertyVirtualFormat, AudioObjectID,
};
use objc2_core_audio_types::AudioStreamBasicDescription;

use super::super::mixdown::{self, Format};
use super::super::ring::Given;
use super::super::upkeep::Device;
use super::device::{format, Opened, Running};
use super::properties::{number, objects, value, SYSTEM};

/// The one that apps use when nobody chose another in them.
pub fn usual() -> Option<AudioObjectID> {
    number(SYSTEM, kAudioHardwarePropertyDefaultInputDevice).filter(|device| *device != 0)
}

/// How many samples a second a device gives. `None` when it is gone, or when it is no microphone.
pub fn rate(device: AudioObjectID) -> Option<u32> {
    let streams = objects(device, kAudioDevicePropertyStreams, kAudioObjectPropertyScopeInput)?;
    let formats: Option<Vec<Format>> = streams.into_iter().map(stream).collect();
    mixdown::rate(&formats?)
}

fn stream(id: AudioObjectID) -> Option<Format> {
    // SAFETY: this is what Core Audio says of the format of a stream.
    let says = unsafe { value::<AudioStreamBasicDescription>(id, kAudioStreamPropertyVirtualFormat) }?;
    Some(format(&says))
}

pub struct Microphone {
    running: Running,
    device: AudioObjectID,
    rate: u32,
}

impl Microphone {
    pub fn open(device: AudioObjectID) -> Result<Opened<Self>, String> {
        let rate = rate(device).ok_or("The format of the microphone's sound is not one that can be mixed.")?;
        let Opened { device: running, reader, .. } = Running::start(device, rate)?;
        Ok(Opened { device: Self { running, device, rate }, rate, reader })
    }
}

impl Device for Microphone {
    fn given(&self) -> Given {
        self.running.given()
    }

    fn is_as_it_was(&self) -> bool {
        rate(self.device) == Some(self.rate)
    }
}
