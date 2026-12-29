//! What Slack plays. A tap on its processes gives a copy of it, and is only heard through a device, so there is one
//! with nothing else in it, which no other app sees.

use std::ffi::{c_void, CStr};
use std::mem::transmute;
use std::ptr::NonNull;

use objc2::runtime::AnyClass;
use objc2::AnyThread;
use objc2_core_audio::{
    kAudioAggregateDeviceIsPrivateKey, kAudioAggregateDeviceNameKey, kAudioAggregateDeviceTapAutoStartKey,
    kAudioAggregateDeviceTapListKey, kAudioAggregateDeviceUIDKey, kAudioDevicePropertyBufferFrameSize,
    kAudioHardwarePropertyDefaultOutputDevice, kAudioSubTapDriftCompensationKey, kAudioSubTapUIDKey,
    kAudioTapPropertyFormat, AudioHardwareCreateAggregateDevice, AudioHardwareDestroyAggregateDevice, AudioObjectID,
    CATapDescription, CATapMuteBehavior,
};
use objc2_core_audio_types::AudioStreamBasicDescription;
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFRetained, CFString, CFType};
use objc2_foundation::{NSArray, NSNumber, NSString};

use super::super::mixdown;
use super::super::ring::Given;
use super::super::upkeep::Device;
use super::device::{format, Opened, Running};
use super::properties::{done, number, set_number, value, SYSTEM};

/// What the tap and its device are called.
const NAME: &str = "Kikimimi";
/// How much the device hands over in one go. It would be an eighth of that. When the sound system of a macOS 26 stumbles,
/// a tap can give zeros for good, and with this many it does so about half as often.
const FRAMES: u32 = 4096;

type Create = unsafe extern "C-unwind" fn(Option<&CATapDescription>, *mut AudioObjectID) -> i32;
type Destroy = unsafe extern "C-unwind" fn(AudioObjectID) -> i32;

/// The two calls that make a tap and take it away. macOS has them since 14.2 and this app also opens on 14.0, which it
/// would not if it could not do without them. So they are looked for while it runs.
#[derive(Clone, Copy)]
pub struct Taps {
    create: Create,
    destroy: Destroy,
}

impl Taps {
    /// `None` on a macOS that has no taps.
    pub fn find() -> Option<Self> {
        AnyClass::get(c"CATapDescription")?;
        let create = symbol(c"AudioHardwareCreateProcessTap")?;
        let destroy = symbol(c"AudioHardwareDestroyProcessTap")?;
        // SAFETY: these are the types that the two have in `AudioHardwareTapping.h`.
        Some(unsafe {
            Self {
                create: transmute::<NonNull<c_void>, Create>(create),
                destroy: transmute::<NonNull<c_void>, Destroy>(destroy),
            }
        })
    }
}

fn symbol(name: &CStr) -> Option<NonNull<c_void>> {
    // SAFETY: the name ends with a zero, and what is found is only looked at as an address.
    NonNull::new(unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) })
}

/// Where the computer plays its sound. A tap that was made for another one can stay silent.
pub fn output() -> Option<AudioObjectID> {
    number(SYSTEM, kAudioHardwarePropertyDefaultOutputDevice).filter(|device| *device != 0)
}

/// Its parts are closed from the first to the last: what calls us, then the device, and then what was heard through it.
pub struct Tap {
    running: Running,
    _device: PrivateDevice,
    tap: ProcessTap,
    rate: u32,
}

impl Tap {
    pub fn open(taps: Taps, processes: &[AudioObjectID]) -> Result<Opened<Self>, String> {
        let (tap, uid) = ProcessTap::of(taps, processes)?;
        let rate = tap.rate().ok_or("The format of the tap's sound is not one that can be mixed.")?;
        let device = PrivateDevice::with(&uid)?;
        let Opened { device: running, reader, .. } = Running::start(device.0, rate)?;
        Ok(Opened { device: Self { running, _device: device, tap, rate }, rate, reader })
    }
}

impl Device for Tap {
    fn given(&self) -> Given {
        self.running.given()
    }

    fn is_as_it_was(&self) -> bool {
        self.tap.rate() == Some(self.rate)
    }
}

struct ProcessTap {
    id: AudioObjectID,
    destroy: Destroy,
}

impl ProcessTap {
    /// One channel with all that these processes play, which everybody still hears, and its uid.
    fn of(taps: Taps, processes: &[AudioObjectID]) -> Result<(Self, String), String> {
        let ids: Vec<_> = processes.iter().map(|process| NSNumber::new_u32(*process)).collect();
        let ids = NSArray::from_retained_slice(&ids);
        // SAFETY: the list holds the ids of processes, and nobody else has the description.
        let description = unsafe {
            let description = CATapDescription::initMonoMixdownOfProcesses(CATapDescription::alloc(), &ids);
            description.setName(&NSString::from_str(NAME));
            description.setPrivate(true);
            description.setMuteBehavior(CATapMuteBehavior::Unmuted);
            description
        };
        let mut id = 0;
        // SAFETY: the description and the place for the id outlive the call.
        done(unsafe { (taps.create)(Some(&description), &mut id) }, "make a tap")?;
        // SAFETY: every description has one from the start.
        let uid = unsafe { description.UUID() }.UUIDString().to_string();
        Ok((Self { id, destroy: taps.destroy }, uid))
    }

    fn rate(&self) -> Option<u32> {
        // SAFETY: this is what Core Audio says of the format of a tap.
        let says = unsafe { value::<AudioStreamBasicDescription>(self.id, kAudioTapPropertyFormat) }?;
        mixdown::rate(&[format(&says)])
    }
}

impl Drop for ProcessTap {
    fn drop(&mut self) {
        // SAFETY: the tap was made here and is destroyed only here.
        unsafe { (self.destroy)(self.id) };
    }
}

struct PrivateDevice(AudioObjectID);

impl PrivateDevice {
    /// Its own uid is made of the tap's, because one that was used before must not be used again.
    fn with(tap: &str) -> Result<Self, String> {
        let yes = CFBoolean::new(true);
        let taps = CFArray::from_retained_objects(&[described([
            (kAudioSubTapUIDKey, &CFString::from_str(tap)),
            (kAudioSubTapDriftCompensationKey, yes),
        ])]);
        let description = described([
            (kAudioAggregateDeviceNameKey, &CFString::from_static_str(NAME)),
            (kAudioAggregateDeviceUIDKey, &CFString::from_str(&format!("{NAME} {tap}"))),
            (kAudioAggregateDeviceIsPrivateKey, yes),
            (kAudioAggregateDeviceTapAutoStartKey, yes),
            (kAudioAggregateDeviceTapListKey, &taps),
        ]);
        let mut id = 0;
        // SAFETY: the keys are the ones of an aggregate device, and each has what belongs to it.
        let status = unsafe { AudioHardwareCreateAggregateDevice(description.as_opaque(), NonNull::from(&mut id)) };
        done(status, "make a device for a tap")?;
        let device = Self(id);
        // One that does not take it still hears.
        let _ = set_number(device.0, kAudioDevicePropertyBufferFrameSize, FRAMES);
        Ok(device)
    }
}

fn described<const N: usize>(parts: [(&CStr, &CFType); N]) -> CFRetained<CFDictionary<CFString, CFType>> {
    let keys = parts.map(|(key, _)| CFString::from_str(&key.to_string_lossy()));
    let keys = keys.each_ref().map(|key| &**key);
    CFDictionary::from_slices(&keys, &parts.map(|(_, value)| value))
}

impl Drop for PrivateDevice {
    fn drop(&mut self) {
        // SAFETY: the device was made here and is destroyed only here.
        unsafe { AudioHardwareDestroyAggregateDevice(self.0) };
    }
}
