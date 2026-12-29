//! What Slack's app does with the sound. It is several processes, and the one that plays is not the one with the
//! windows.

use std::ptr::NonNull;

use objc2_core_audio::{
    kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyScopeInput, kAudioProcessPropertyBundleID,
    kAudioProcessPropertyDevices, kAudioProcessPropertyIsRunningInput, kAudioProcessPropertyIsRunningOutput,
    AudioObjectID,
};
use objc2_core_foundation::{CFRetained, CFString};

use super::properties::{number, objects, value, SYSTEM, WHOLE};

/// The app, and what the names of all its processes begin with.
pub const SLACK: &str = "com.tinyspeck.slackmacgap";

pub struct Process {
    pub id: AudioObjectID,
    /// Both speak of the devices that the process itself has running. A tap copies its sound to a device of ours, so
    /// that only our own process runs, and what is recorded does not look like a huddle.
    pub listens: bool,
    pub plays: bool,
}

/// Those of Slack that have to do with sound, or `None` when Core Audio does not say. No permission is needed to see
/// them.
pub fn slacks() -> Option<Vec<Process>> {
    let all = objects(SYSTEM, kAudioHardwarePropertyProcessObjectList, WHOLE)?;
    let slacks = all.into_iter().filter(|id| app(*id).is_some_and(|app| app.starts_with(SLACK)));
    Some(slacks.map(Process::new).collect())
}

fn app(process: AudioObjectID) -> Option<String> {
    // SAFETY: Core Audio has a string there, or no address at all, which is no `NonNull`.
    let name = unsafe { value::<Option<NonNull<CFString>>>(process, kAudioProcessPropertyBundleID) }??;
    // SAFETY: whoever asks for it has to release it.
    Some(unsafe { CFRetained::from_raw(name) }.to_string())
}

impl Process {
    fn new(id: AudioObjectID) -> Self {
        let runs = |what| number(id, what).is_some_and(|runs| runs != 0);
        Self {
            id,
            listens: runs(kAudioProcessPropertyIsRunningInput),
            plays: runs(kAudioProcessPropertyIsRunningOutput),
        }
    }

    pub fn microphones(&self) -> Vec<AudioObjectID> {
        objects(self.id, kAudioProcessPropertyDevices, kAudioObjectPropertyScopeInput).unwrap_or_default()
    }
}
