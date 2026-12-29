//! Slack's app on a Mac, from the outside. Every app can see which ones use the sound. What they play, and what stands
//! in their windows, is only for an app that the user allows to have it.

mod clock;
mod device;
mod microphone;
mod permissions;
mod processes;
mod properties;
mod recording;
mod tap;
mod window;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

use self::permissions::leave;
use self::processes::{slacks, SLACK};
use self::recording::Recording;
use self::tap::Taps;
use self::window::Windows;
use crate::domain::huddle::{Heard, Sighting, Window};
use crate::ports::driven::huddle_feed::{Access, HuddleFeed, Leave, Need};

pub struct MacHuddles {
    /// `None` before macOS 14.2.
    taps: Option<Taps>,
    windows: Mutex<Windows>,
    /// What the window showed last, for the thread that hears the others.
    others_speak: Arc<AtomicBool>,
    recording: Mutex<Option<Recording>>,
}

impl MacHuddles {
    /// `unknown` is the file for how Slack's windows are built that nobody is found in.
    pub fn new(unknown: PathBuf) -> Self {
        autoreleasepool(|_| stay_awake());
        let windows = Mutex::new(Windows::new(unknown));
        Self { taps: Taps::find(), windows, others_speak: Arc::default(), recording: Mutex::default() }
    }

    fn recording(&self) -> MutexGuard<'_, Option<Recording>> {
        self.recording.lock().expect("the recording's lock")
    }
}

/// macOS lets an app rest whose window nobody sees, and then it may look at Slack a minute too late. The computer itself
/// goes to sleep as before.
fn stay_awake() {
    let why = NSString::from_str("It looks whether a huddle goes on in Slack");
    let options = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep;
    // This holds until it is given back, and the app never does that.
    std::mem::forget(NSProcessInfo::processInfo().beginActivityWithOptions_reason(options, &why));
}

/// Whether Slack's app is on this computer, running or not.
fn is_here() -> bool {
    NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(SLACK)).is_some()
}

impl HuddleFeed for MacHuddles {
    fn access(&self) -> Option<Access> {
        self.taps?;
        autoreleasepool(|_| {
            let [sound, microphone, names] = [Need::Sound, Need::Microphone, Need::Names].map(leave);
            Some(Access { slack: is_here(), sound, microphone, names })
        })
    }

    fn ask_for(&self, need: Need) {
        autoreleasepool(|_| permissions::ask_for(need));
    }

    fn look(&self) -> Sighting {
        autoreleasepool(|_| {
            let slack = slacks().unwrap_or_default();
            let microphone = slack.iter().any(|process| process.listens);
            let playing = slack.iter().any(|process| process.plays);
            let is_readable = (microphone || playing) && leave(Need::Names) == Leave::Given;
            let look = || self.windows.lock().expect("the windows' lock").look();
            let window = is_readable.then(look).flatten();
            let others_speak = window.as_ref().is_some_and(Window::has_others_speaking);
            self.others_speak.store(others_speak, Ordering::Relaxed);
            Sighting { microphone, playing, window }
        })
    }

    fn listen(&self) {
        let mut recording = self.recording();
        if recording.is_none() {
            *recording = self.taps.and_then(|taps| Recording::begin(taps, self.others_speak.clone()));
        }
    }

    fn heard(&self) -> Vec<Heard> {
        self.recording().as_ref().map(Recording::heard).unwrap_or_default()
    }

    fn stop(&self) -> Vec<Heard> {
        let recording = self.recording().take();
        recording.map(Recording::stop).unwrap_or_default()
    }
}
