//! Where a window is, and on which screens. macOS tells that to every app.

use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGRect};
use objc2_core_graphics::{
    kCGWindowAlpha, kCGWindowBounds, kCGWindowIsOnscreen, kCGWindowLayer, CGDisplayBounds, CGError,
    CGGetActiveDisplayList, CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
};

use super::super::frame::{Area, Scene, Screen};

/// More than anybody has.
const SCREENS: usize = 16;

/// What macOS says of a window.
type Told = CFRetained<CFDictionary<CFString, CFType>>;

/// Where on the desktop a window is, and whether it is there: it can be put away, or on a desktop that is not in front.
/// `None` when there is no such window.
pub fn place(window: u32) -> Option<(Area, bool)> {
    let window = told(CGWindowListOption::OptionIncludingWindow, window).into_iter().next()?;
    // SAFETY: it is there for as long as the program runs.
    let is_on_screen = window.get(unsafe { kCGWindowIsOnscreen });
    // It is left out of a window that is not.
    let is_there = |value: CFRetained<CFType>| value.downcast_ref::<CFBoolean>().is_none_or(CFBoolean::as_bool);
    Some((bounds(&window)?, is_on_screen.is_some_and(is_there)))
}

/// Whether another app's window lies over all of the one in the scene. macOS has the page in it drawn no longer then.
pub fn is_covered(scene: &Scene) -> bool {
    let above = CGWindowListOption::OptionOnScreenAboveWindow | CGWindowListOption::ExcludeDesktopElements;
    // SAFETY: they are there for as long as the program runs.
    let (layer, alpha) = unsafe { (kCGWindowLayer, kCGWindowAlpha) };
    let number = |window: &Told, what| window.get(what)?.downcast_ref::<CFNumber>()?.as_f64();
    // The menu bar and the like are on layers of their own, and nobody sees through a window that hides something.
    let is_plain = |window: &Told| number(window, layer) == Some(0.0) && number(window, alpha) == Some(1.0);
    let covers = |window: &Told| bounds(window).is_some_and(|area| area.covers(scene.frame));
    told(above, scene.window).iter().any(|window| is_plain(window) && covers(window))
}

fn told(which: CGWindowListOption, window: u32) -> Vec<Told> {
    let Some(windows) = CGWindowListCopyWindowInfo(which, window) else { return Vec::new() };
    // SAFETY: the list has one of these for each window, and strings for what each thing in it is.
    unsafe { CFRetained::cast_unchecked::<CFArray<CFDictionary<CFString, CFType>>>(windows) }.to_vec()
}

fn bounds(window: &Told) -> Option<Area> {
    // SAFETY: it is there for as long as the program runs.
    let bounds = window.get(unsafe { kCGWindowBounds })?.downcast::<CFDictionary>().ok()?;
    let mut frame = CGRect::default();
    // SAFETY: macOS made the one out of the other, and the place for it outlives the call.
    let is_known = unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut frame) };
    is_known.then(|| area(frame))
}

pub fn screens() -> Vec<Screen> {
    let (mut numbers, mut count) = ([0; SCREENS], 0);
    // SAFETY: there is room for as many as it is told of, and both places outlive the call.
    let error = unsafe { CGGetActiveDisplayList(SCREENS as u32, numbers.as_mut_ptr(), &mut count) };
    let count = if error == CGError::Success { SCREENS.min(count as usize) } else { 0 };
    numbers[..count].iter().map(|number| Screen { number: *number, area: area(CGDisplayBounds(*number)) }).collect()
}

fn area(CGRect { origin, size }: CGRect) -> Area {
    Area { x: origin.x, y: origin.y, width: size.width, height: size.height }
}
