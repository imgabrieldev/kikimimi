//! What the user allows this app, and how they are asked for it.

use std::ffi::{c_void, CStr};
use std::mem::transmute;
use std::process::Command;
use std::ptr::{null, NonNull};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use block2::{DynBlock, RcBlock};
use objc2::runtime::Bool;
use objc2_application_services::{kAXTrustedCheckOptionPrompt, AXIsProcessTrusted, AXIsProcessTrustedWithOptions};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{NSBundle, NSString};

use super::super::asking::{answer, way};
use crate::ports::driven::huddle_feed::{Leave, Need};

const TCC: &CStr = c"/System/Library/PrivateFrameworks/TCC.framework/Versions/A/TCC";
const SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_";

type Preflight = unsafe extern "C" fn(&CFString, *const c_void) -> i32;
type Request = unsafe extern "C" fn(&CFString, *const c_void, *mut DynBlock<dyn Fn(Bool)>);

/// The system's own list of what each app may do. It is not meant for apps, but nothing else says whether one may hear
/// what the others play without putting the question to the user at once.
struct Tcc {
    preflight: Preflight,
    request: Request,
}

impl Tcc {
    /// `None` on a macOS that keeps it elsewhere.
    fn get() -> Option<&'static Self> {
        static FOUND: OnceLock<Option<Tcc>> = OnceLock::new();
        FOUND.get_or_init(Self::find).as_ref()
    }

    fn find() -> Option<Self> {
        // SAFETY: the path ends with a zero. The library belongs to the system, and stays open.
        let library = NonNull::new(unsafe { libc::dlopen(TCC.as_ptr(), libc::RTLD_NOW) })?;
        // SAFETY: the library is open and the name ends with a zero.
        let symbol = |name: &CStr| NonNull::new(unsafe { libc::dlsym(library.as_ptr(), name.as_ptr()) });
        let (preflight, request) = (symbol(c"TCCAccessPreflight")?, symbol(c"TCCAccessRequest")?);
        // SAFETY: both take the name of what is wanted and options that may be missing, and the second one a block that
        // is told the answer. No header says so, but everybody who calls them does it like this.
        Some(unsafe {
            Self {
                preflight: transmute::<NonNull<c_void>, Preflight>(preflight),
                request: transmute::<NonNull<c_void>, Request>(request),
            }
        })
    }
}

/// What it is called in that list, and in an app's `Info.plist` why the app wants it.
struct Service {
    name: &'static str,
    reason: &'static str,
}

const SOUND: Service = Service { name: "kTCCServiceAudioCapture", reason: "NSAudioCaptureUsageDescription" };
const MICROPHONE: Service = Service { name: "kTCCServiceMicrophone", reason: "NSMicrophoneUsageDescription" };
/// This one is asked for without a reason.
const PICTURE: &str = "kTCCServiceScreenCapture";

/// What the list says of this app.
fn listed(service: &'static str) -> Leave {
    let Some(tcc) = Tcc::get() else { return Leave::Unknown };
    // SAFETY: the name is a string that outlives the call, and there are no options.
    answer(unsafe { (tcc.preflight)(&CFString::from_static_str(service), null()) })
}

impl Service {
    /// The system ends an app that asks without a reason.
    fn can_ask(&self) -> bool {
        let reason = NSBundle::mainBundle().objectForInfoDictionaryKey(&NSString::from_str(self.reason));
        reason.is_some() && Tcc::get().is_some()
    }

    fn ask(&self) {
        let Some(tcc) = Tcc::get() else { return };
        let answered = RcBlock::new(|_: Bool| {});
        // SAFETY: as in `leave`. The block is copied before this returns, and holds nothing.
        unsafe { (tcc.request)(&CFString::from_static_str(self.name), null(), RcBlock::as_ptr(&answered)) };
    }
}

/// Puts this app into the list of those that may read the windows of others, switched off, and tells the user of it.
fn ask_for_windows() {
    // SAFETY: a string of the system's that is there for as long as the program runs.
    let prompt = unsafe { kAXTrustedCheckOptionPrompt };
    let options = CFDictionary::from_slices(&[prompt], &[CFBoolean::new(true)]);
    // SAFETY: the key is one of the options, and what belongs to it is a boolean.
    unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
}

pub fn leave(need: Need) -> Leave {
    match need {
        Need::Sound => listed(SOUND.name),
        Need::Microphone => listed(MICROPHONE.name),
        Need::Picture if CGPreflightScreenCaptureAccess() => Leave::Given,
        // For this one an app keeps the answer that it had when it was opened.
        Need::Picture => match listed(PICTURE) {
            Leave::Given => Leave::AfterReopening,
            leave => leave,
        },
        // SAFETY: it takes nothing, and any thread can ask.
        Need::Names if unsafe { AXIsProcessTrusted() } => Leave::Given,
        // The system does not say whether they refused or were never asked.
        Need::Names => Leave::Unknown,
    }
}

pub fn ask_for(need: Need) {
    static ASKED_FOR_WINDOWS: AtomicBool = AtomicBool::new(false);
    static ASKED_FOR_PICTURE: AtomicBool = AtomicBool::new(false);
    let (page, can_ask, was_in_vain) = match need {
        Need::Sound => ("AudioCapture", SOUND.can_ask(), false),
        Need::Microphone => ("Microphone", MICROPHONE.can_ask(), false),
        Need::Names => ("Accessibility", true, ASKED_FOR_WINDOWS.swap(true, Ordering::Relaxed)),
        Need::Picture => ("ScreenCapture", true, ASKED_FOR_PICTURE.swap(true, Ordering::Relaxed)),
    };
    let way = way(leave(need), can_ask, was_in_vain);
    if way.question {
        match need {
            Need::Sound => SOUND.ask(),
            Need::Microphone => MICROPHONE.ask(),
            Need::Names => ask_for_windows(),
            Need::Picture => drop(CGRequestScreenCaptureAccess()),
        }
    }
    if way.page {
        let _ = Command::new("/usr/bin/open").arg(format!("{SETTINGS}{page}")).spawn();
    }
}

/// For a huddle that begins before anybody was asked. It is recorded all the same, and the others are silent in it
/// until the user allows them to be heard.
pub fn ask_for_sound() {
    if leave(Need::Sound) == Leave::Unknown && SOUND.can_ask() {
        SOUND.ask();
    }
}
