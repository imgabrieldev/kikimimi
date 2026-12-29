//! A device that is open. Until it is closed it hands over its sound on a thread of its own.

use std::cell::RefCell;
use std::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::NonNull;
use std::slice;

use block2::RcBlock;
use objc2_core_audio::{
    AudioDeviceCreateIOProcIDWithBlock, AudioDeviceDestroyIOProcID, AudioDeviceIOProcID, AudioDeviceStart,
    AudioDeviceStop, AudioObjectID,
};
use objc2_core_audio_types::{
    kAudioFormatFlagIsBigEndian, kAudioFormatFlagIsFloat, kAudioFormatLinearPCM, AudioBuffer, AudioBufferList,
    AudioStreamBasicDescription, AudioTimeStamp, AudioTimeStampFlags,
};

use super::super::mixdown::{Channel, Format, Mixdown};
use super::super::ring::{ring, Gauge, Given, Reader, Writer};
use super::clock;
use super::properties::done;

/// Something that was just opened, and where its sound comes out.
pub struct Opened<D> {
    pub device: D,
    pub rate: u32,
    pub reader: Reader,
}

pub fn format(says: &AudioStreamBasicDescription) -> Format {
    let float = says.mFormatFlags & (kAudioFormatFlagIsFloat | kAudioFormatFlagIsBigEndian);
    let is_float = says.mFormatID == kAudioFormatLinearPCM && float == kAudioFormatFlagIsFloat;
    Format { rate: says.mSampleRate, is_float, bits: says.mBitsPerChannel }
}

pub struct Running {
    device: AudioObjectID,
    procedure: AudioDeviceIOProcID,
    gauge: Gauge,
}

impl Running {
    /// `rate` is what the device gives, in floating point of 32 bits.
    pub fn start(device: AudioObjectID, rate: u32) -> Result<Opened<Self>, String> {
        let (writer, reader, gauge) = ring(rate);
        let taker = taker(rate, writer);
        let mut procedure = None;
        // SAFETY: the block takes what an IOProc is given, and may be called on another thread. Core Audio keeps a copy
        // of it until the procedure is destroyed.
        let status = unsafe {
            AudioDeviceCreateIOProcIDWithBlock(NonNull::from(&mut procedure), device, None, RcBlock::as_ptr(&taker))
        };
        done(status, "listen to a device")?;
        let running = Self { device, procedure, gauge };
        // SAFETY: the procedure was made for this device.
        done(unsafe { AudioDeviceStart(device, procedure) }, "start a device")?;
        Ok(Opened { device: running, rate, reader })
    }

    pub fn given(&self) -> Given {
        self.gauge.given()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: the procedure was made for this device and is destroyed only here. When the device is gone already
        // both of them say so, and do nothing.
        unsafe {
            AudioDeviceStop(self.device, self.procedure);
            AudioDeviceDestroyIOProcID(self.device, self.procedure);
        }
    }
}

type Taker = dyn Fn(
    NonNull<AudioTimeStamp>,
    NonNull<AudioBufferList>,
    NonNull<AudioTimeStamp>,
    NonNull<AudioBufferList>,
    NonNull<AudioTimeStamp>,
);

/// What the device calls when it has something. The thread is the system's and has some thousandths of a second for it,
/// so there is nothing here that could make it wait.
fn taker(rate: u32, writer: Writer) -> RcBlock<Taker> {
    let ends = RefCell::new((Mixdown::new(rate), writer));
    let take = for_another_thread(move |list: NonNull<AudioBufferList>, time: NonNull<AudioTimeStamp>| {
        let Ok(mut ends) = ends.try_borrow_mut() else { return };
        let (mixdown, writer) = &mut *ends;
        // SAFETY: Core Audio gives a whole list and a time, and leaves both as they are until this returns.
        let (channels, time) = unsafe { (channels(list), time.as_ref()) };
        let stamped = time.mFlags.contains(AudioTimeStampFlags::HostTimeValid).then_some(time.mHostTime);
        writer.write(stamped, clock::count(), mixdown.mix(channels));
    });
    RcBlock::new(
        move |_: NonNull<AudioTimeStamp>,
              list: NonNull<AudioBufferList>,
              time: NonNull<AudioTimeStamp>,
              _: NonNull<AudioBufferList>,
              _: NonNull<AudioTimeStamp>| {
            // A panic must not go on into the system's code, and nobody is here to be told of it.
            let _ = catch_unwind(AssertUnwindSafe(|| take(list, time)));
        },
    )
}

/// Has the compiler see to it that all that a block holds may go to another thread, which no block asks for.
fn for_another_thread<F: Fn(NonNull<AudioBufferList>, NonNull<AudioTimeStamp>) + Send>(taker: F) -> F {
    taker
}

/// Every channel that a device gives in one go.
///
/// # Safety
///
/// The list has to be whole and in floating point of 32 bits, and nobody may change it during `'a`.
unsafe fn channels<'a>(list: NonNull<AudioBufferList>) -> impl Iterator<Item = Channel<'a>> + Clone + 'a {
    // SAFETY: the caller says that the list is whole. It is declared with one buffer, and has as many as it says.
    let buffers = unsafe {
        let first = (&raw const (*list.as_ptr()).mBuffers).cast::<AudioBuffer>();
        slice::from_raw_parts(first, (*list.as_ptr()).mNumberBuffers as usize)
    };
    // A stream that is switched off has a size and no address.
    buffers.iter().filter(|buffer| !buffer.mData.is_null()).flat_map(|buffer| {
        let count = buffer.mDataByteSize as usize / size_of::<f32>();
        // SAFETY: there are as many bytes as the buffer says, and the caller says what is in them.
        let samples = unsafe { slice::from_raw_parts(buffer.mData.cast::<f32>(), count) };
        Channel::all(samples, buffer.mNumberChannels as usize)
    })
}
