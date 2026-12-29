//! Slack's windows, as macOS describes them to a program for the blind. Nothing is pressed or written in them. Slack is
//! only told once that somebody reads, because it says nothing of its page before.

use std::ffi::c_void;
use std::mem::transmute;
use std::path::PathBuf;
use std::ptr::{null, NonNull};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use objc2_app_kit::NSRunningApplication;
use objc2_application_services::{AXCopyMultipleAttributeOptions, AXError, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{CFArray, CFBoolean, CFRetained, CFString, CFType, CGPoint, CGSize, Type};
use objc2_foundation::NSString;

use super::super::frame::{Area, Scene};
use super::super::outline;
use super::super::page::Page;
use super::super::slack::{Element, Eyes, Listed, Node, Unanswered};
use super::desktop::{place, screens};
use super::processes::SLACK;
use crate::domain::huddle::Window;

/// How long Slack may take for one answer, in seconds.
const ANSWER: f32 = 0.25;
/// How long it takes at the most until everything is described that is in its windows.
const SETTLES: Duration = Duration::from_secs(3);
/// What is longer than this is no name and nothing that is looked for.
const LONGEST: isize = 512;

/// What is asked of every part of a window, in this order.
const ASKED: [&str; 6] = ["AXRole", "AXTitle", "AXDescription", "AXDOMIdentifier", "AXDOMClassList", "AXChildren"];

thread_local! {
    /// The same for Core Foundation, whose lists the bindings do not let threads share.
    static ASKED_IN_ONE: CFRetained<CFArray<CFString>> =
        CFArray::from_retained_objects(&ASKED.map(CFString::from_static_str));
}

/// A part of a window. Core Foundation knows when two of them are the same.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Part(CFRetained<AXUIElement>);

impl Part {
    fn new(element: CFRetained<AXUIElement>) -> Self {
        // SAFETY: the element is there. This says how long this one may take, and asks Slack nothing.
        unsafe { element.set_messaging_timeout(ANSWER) };
        Self(element)
    }

    fn of(value: CFRetained<CFType>) -> Option<Self> {
        Some(Self::new(value.downcast().ok()?))
    }

    /// `None` when it has no such thing.
    fn get(&self, what: &'static str) -> Result<Option<CFRetained<CFType>>, Unanswered> {
        let mut value = null();
        // SAFETY: the place for the value outlives the call.
        let error = unsafe { self.0.copy_attribute_value(&CFString::from_static_str(what), NonNull::from(&mut value)) };
        // SAFETY: the call before this one put it there.
        unsafe { answer(error, value) }
    }

    /// Where on the desktop it is.
    fn area(&self) -> Result<Option<Area>, Unanswered> {
        let (corner, size) = (self.get("AXPosition")?, self.get("AXSize")?);
        let (mut at, mut of) = (CGPoint::default(), CGSize::default());
        // SAFETY: each place is one for what is asked for.
        let is_known = unsafe {
            put(corner, AXValueType::CGPoint, NonNull::from(&mut at).cast())
                && put(size, AXValueType::CGSize, NonNull::from(&mut of).cast())
        };
        Ok(is_known.then_some(Area { x: at.x, y: at.y, width: of.width, height: of.height }))
    }

    /// Whether a window lies in the Dock. The rest of macOS can go on for seconds as if it were on a screen.
    fn is_minimised(&self) -> Result<bool, Unanswered> {
        let value = self.get("AXMinimized")?;
        Ok(value.is_some_and(|value| value.downcast_ref::<CFBoolean>().is_some_and(CFBoolean::as_bool)))
    }

    /// The number that the rest of macOS has for a window.
    fn number(&self) -> Option<u32> {
        let mut number = 0;
        // SAFETY: the element is there, and the place for the number outlives the call.
        let error = unsafe { numbers()?(&self.0, &mut number) };
        (error == AXError::Success).then_some(number)
    }
}

/// `false` when the value does not hold that.
///
/// # Safety
///
/// There has to be room at `place` for what is asked for.
unsafe fn put(value: Option<CFRetained<CFType>>, what: AXValueType, place: NonNull<c_void>) -> bool {
    let value = value.and_then(|value| value.downcast::<AXValue>().ok());
    // SAFETY: the caller says so.
    value.is_some_and(|value| unsafe { value.value(what, place) })
}

type Numbers = unsafe extern "C" fn(&AXUIElement, *mut u32) -> AXError;

/// What gives a window's number. No header has it, and everybody who needs one asks it. `None` on a macOS without it.
fn numbers() -> Option<Numbers> {
    static FOUND: OnceLock<Option<Numbers>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        // SAFETY: the name ends with a zero, and what is found is only looked at as an address.
        let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"_AXUIElementGetWindow".as_ptr()) };
        // SAFETY: it takes an element and a place for the number, as everybody calls it.
        NonNull::new(found).map(|found| unsafe { transmute::<NonNull<c_void>, Numbers>(found) })
    })
}

/// # Safety
///
/// `value` has to be null, or what a call that ended with `error` gave for good.
unsafe fn answer<T: Type>(error: AXError, value: *const T) -> Result<Option<CFRetained<T>>, Unanswered> {
    // SAFETY: the caller says that it was given to be released.
    let value = NonNull::new(value.cast_mut()).map(|value| unsafe { CFRetained::from_raw(value) });
    match error {
        AXError::Success => Ok(value),
        // The part is gone, or it never had any such thing.
        AXError::InvalidUIElement | AXError::NoValue | AXError::AttributeUnsupported => Ok(None),
        _ => Err(Unanswered),
    }
}

/// One of the values that were asked for together. An error can stand in its place: the part has no such thing, or Slack
/// did not say.
fn given(value: CFRetained<CFType>) -> Result<CFRetained<CFType>, Unanswered> {
    let mut error = AXError::Success;
    if let Some(holds) = value.downcast_ref::<AXValue>() {
        // SAFETY: the place is one for an error, and nothing is put there when the value holds something else.
        unsafe { holds.value(AXValueType::AXError, NonNull::from(&mut error).cast()) };
    }
    // SAFETY: no value goes with it.
    unsafe { answer(error, null::<CFType>()) }.map(|_| value)
}

fn text(value: CFRetained<CFType>) -> String {
    let text = value.downcast::<CFString>().ok().filter(|text| text.length() <= LONGEST);
    text.map(|text| text.to_string()).unwrap_or_default()
}

fn list(value: CFRetained<CFType>) -> Vec<CFRetained<CFType>> {
    let Ok(list) = value.downcast::<CFArray>() else { return Vec::new() };
    // SAFETY: a list of Accessibility holds objects of Core Foundation.
    unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(list) }.to_vec()
}

impl Element for Part {
    fn read(&self) -> Result<Option<Node<Self>>, Unanswered> {
        let mut values = null::<CFArray>();
        // SAFETY: the list holds the names of attributes, and the place for the values outlives the call.
        let error = ASKED_IN_ONE.with(|asked| unsafe {
            let options = AXCopyMultipleAttributeOptions::empty();
            self.0.copy_multiple_attribute_values(asked.as_opaque(), options, NonNull::from(&mut values))
        });
        // SAFETY: the call before this one put it there.
        let Some(values) = (unsafe { answer(error, values) })? else { return Ok(None) };
        let values: Vec<_> = list(values.into()).into_iter().map(given).collect::<Result<_, _>>()?;
        // What a part does not have is neither a text nor a list, and so it is empty.
        let values = <[_; ASKED.len()]>::try_from(values).map_err(|_| Unanswered)?;
        let [role, title, description, id, classes, children] = values;
        Ok(Some(Node {
            role: text(role),
            title: text(title),
            description: text(description),
            id: text(id),
            classes: list(classes).into_iter().map(text).collect(),
            children: list(children).into_iter().filter_map(Part::of).collect(),
        }))
    }

    fn words(&self) -> Result<String, Unanswered> {
        Ok(self.get("AXValue")?.map(text).unwrap_or_default())
    }
}

/// Slack, running.
struct App {
    pid: libc::pid_t,
    whole: Part,
    /// When it agreed to describe its page. Until then, when it was first asked.
    told: Duration,
    has_agreed: bool,
}

impl App {
    fn new(pid: libc::pid_t, now: Duration) -> Self {
        // SAFETY: any number will do, and one without an app gives nothing to read.
        let whole = Part::new(unsafe { AXUIElement::new_application(pid) });
        Self { pid, whole, told: now, has_agreed: false }
    }

    /// Slack is built on Chromium, which describes its page only to whoever says that they need it.
    fn tell(&mut self, now: Duration) {
        if self.has_agreed {
            return;
        }
        let wish = CFString::from_static_str("AXManualAccessibility");
        // SAFETY: this one is a boolean.
        let error = unsafe { self.whole.0.set_attribute_value(&wish, CFBoolean::new(true)) };
        if error == AXError::Success {
            (self.told, self.has_agreed) = (now, true);
        }
    }

    /// The list can lack one that is on another desktop, and that may still be the one in front.
    fn windows(&self) -> Result<Vec<Part>, Unanswered> {
        let all = self.whole.get("AXWindows")?.map(list).unwrap_or_default();
        let front = ["AXFocusedWindow", "AXMainWindow"].map(|which| self.whole.get(which).ok().flatten());
        Ok(all.into_iter().chain(front.into_iter().flatten()).filter_map(Part::of).collect())
    }
}

/// All windows of Slack, from one look to the next.
pub struct Windows {
    began: Instant,
    eyes: Eyes<Part>,
    pub page: Page,
    apps: Vec<App>,
    /// The file for how the windows are built that nobody is found in.
    unknown: PathBuf,
}

// SAFETY: what is kept are references to parts of Slack's windows. Core Foundation counts them safely from any thread,
// and nothing else of them changes. The calls that take them are bound to no thread. All of it is behind a lock.
unsafe impl Send for Windows {}

impl Windows {
    pub fn new(unknown: PathBuf) -> Self {
        Self { began: Instant::now(), eyes: Eyes::new(), page: Page::default(), apps: Vec::new(), unknown }
    }

    pub fn look(&mut self) -> Option<Window> {
        self.meet();
        let Self { began, eyes, apps, unknown, .. } = self;
        let clock = || began.elapsed();
        let window = eyes.look(&clock, || {
            let windows: Result<Vec<_>, _> = apps.iter().map(App::windows).collect();
            let is_settled = apps.iter().all(|app| clock() - app.told >= SETTLES);
            Some(Listed { windows: windows.ok()?.concat(), is_settled })
        });
        for text in eyes.unknown() {
            // A huddle is recorded without it too.
            let _ = outline::keep(&text, unknown);
        }
        window
    }

    /// Where on the desktop the huddle is that was seen last. `None` when it is in no window.
    pub fn scene(&self) -> Result<Option<Scene>, Unanswered> {
        let Some(stage) = self.eyes.stage()? else { return Ok(None) };
        let is_docked = stage.window.is_minimised()?;
        let Some((number, (frame, is_there))) = stage.window.number().and_then(|number| Some((number, place(number)?)))
        else {
            return Ok(None);
        };
        if is_docked {
            return Ok(Some(Scene::docked(number, frame)));
        }
        let part = stage.part.as_ref().map(Part::area).transpose()?;
        if part == Some(None) {
            return Ok(None);
        }
        let screens = if is_there { screens() } else { Vec::new() };
        Ok(Some(Scene::new(number, frame, part.flatten(), &screens)))
    }

    /// Slack can have been closed and opened again since the last look.
    fn meet(&mut self) {
        let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(SLACK));
        let pids = running.to_vec().into_iter().map(|app| app.processIdentifier());
        let pids: Vec<_> = pids.filter(|pid| *pid > 0).collect();
        if self.apps.iter().any(|app| !pids.contains(&app.pid)) {
            // Its windows are gone with it, and may give no answer instead of saying so.
            self.eyes = Eyes::new();
        }
        self.apps.retain(|app| pids.contains(&app.pid));
        let now = self.began.elapsed();
        for pid in pids {
            if !self.apps.iter().any(|app| app.pid == pid) {
                self.apps.push(App::new(pid, now));
            }
        }
        self.apps.iter_mut().for_each(|app| app.tell(now));
    }
}
