//! What Core Audio says of its objects. It is asked each time and never told to call when something changes: to end
//! such a call can hang for good.

use std::mem::{size_of, size_of_val, MaybeUninit};
use std::ptr::{null, NonNull};

use objc2_core_audio::{
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID, AudioObjectPropertyAddress,
    AudioObjectPropertyScope, AudioObjectPropertySelector, AudioObjectSetPropertyData,
};

/// What there is one of for the whole computer.
pub const SYSTEM: AudioObjectID = kAudioObjectSystemObject as AudioObjectID;
/// For what has no direction.
pub const WHOLE: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal;

/// An error of Core Audio's in words, for whoever looks for what is wrong.
pub fn done(status: i32, what: &str) -> Result<(), String> {
    if status == 0 {
        return Ok(());
    }
    Err(format!("Core Audio could not {what} ({status})."))
}

fn address(what: AudioObjectPropertySelector, scope: AudioObjectPropertyScope) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: what, mScope: scope, mElement: kAudioObjectPropertyElementMain }
}

pub fn number(object: AudioObjectID, what: AudioObjectPropertySelector) -> Option<u32> {
    // SAFETY: whatever Core Audio puts there, four bytes of it are a number.
    unsafe { value(object, what) }
}

/// # Safety
///
/// What Core Audio has for `what` has to be a `T`, or something else of another size.
pub unsafe fn value<T: Copy>(object: AudioObjectID, what: AudioObjectPropertySelector) -> Option<T> {
    let address = address(what, WHOLE);
    let mut value = MaybeUninit::<T>::uninit();
    let mut size = size_of::<T>() as u32;
    // SAFETY: the address, the size and the place for the value outlive the call, and no more is written than the size
    // says.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    let is_whole = status == 0 && size as usize == size_of::<T>();
    // SAFETY: Core Audio says that it wrote all of it, and the caller that it is a `T`.
    is_whole.then(|| unsafe { value.assume_init() })
}

pub fn set_number(object: AudioObjectID, what: AudioObjectPropertySelector, number: u32) -> Result<(), String> {
    let address = address(what, WHOLE);
    // SAFETY: the address and the number outlive the call, and the size is the number's.
    let status = unsafe {
        AudioObjectSetPropertyData(
            object,
            NonNull::from(&address),
            0,
            null(),
            size_of::<u32>() as u32,
            NonNull::from(&number).cast(),
        )
    };
    done(status, "set a number")
}

/// The objects that one names. `None` when Core Audio does not say.
pub fn objects(
    object: AudioObjectID,
    what: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> Option<Vec<AudioObjectID>> {
    let address = address(what, scope);
    let mut size = 0;
    // SAFETY: the address and the size outlive the call.
    let status =
        unsafe { AudioObjectGetPropertyDataSize(object, NonNull::from(&address), 0, null(), NonNull::from(&mut size)) };
    if status != 0 {
        return None;
    }
    // Some more can be there by the time they are asked for.
    let mut objects = vec![0; size as usize / size_of::<AudioObjectID>() + 8];
    size = size_of_val(&objects[..]) as u32;
    // SAFETY: as above, and there is room for as many bytes as the size says. Any four of them are an id.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            null(),
            NonNull::from(&mut size),
            NonNull::from(&mut objects[..]).cast(),
        )
    };
    objects.truncate(size as usize / size_of::<AudioObjectID>());
    (status == 0).then_some(objects)
}
