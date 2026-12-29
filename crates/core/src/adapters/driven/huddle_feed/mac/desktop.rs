//! Where a window is, and on which screens. macOS tells that to every app.

use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFRetained, CFString, CFType, CGRect};
use objc2_core_graphics::{
    kCGWindowBounds, kCGWindowIsOnscreen, CGDisplayBounds, CGError, CGGetActiveDisplayList,
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
};

use super::super::frame::{Area, Screen};

/// More than anybody has.
const SCREENS: usize = 16;

/// Where on the desktop a window is, and whether it is there: it can be put away, or on a desktop that is not in front.
/// `None` when there is no such window.
pub fn place(window: u32) -> Option<(Area, bool)> {
    let windows = CGWindowListCopyWindowInfo(CGWindowListOption::OptionIncludingWindow, window)?;
    // SAFETY: the list has one of these for each window, and strings for what each thing in it is.
    let windows = unsafe { CFRetained::cast_unchecked::<CFArray<CFDictionary<CFString, CFType>>>(windows) };
    let window = windows.get(0)?;
    // SAFETY: they are there for as long as the program runs.
    let (bounds, is_on_screen) = unsafe { (kCGWindowBounds, kCGWindowIsOnscreen) };
    let bounds = window.get(bounds)?.downcast::<CFDictionary>().ok()?;
    let mut frame = CGRect::default();
    // SAFETY: macOS made the one out of the other, and the place for it outlives the call.
    let is_known = unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut frame) };
    // It is left out of a window that is not.
    let is_there = |value: CFRetained<CFType>| value.downcast_ref::<CFBoolean>().is_none_or(CFBoolean::as_bool);
    is_known.then(|| (area(frame), window.get(is_on_screen).is_some_and(is_there)))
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
