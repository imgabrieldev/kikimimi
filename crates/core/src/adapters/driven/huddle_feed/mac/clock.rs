//! The computer's own count, which is how Core Audio says when it heard something.

use super::super::runs::HostClock;
use crate::adapters::driven::clock::SystemClock;
use crate::ports::driven::clock::Clock;

#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    safe fn mach_absolute_time() -> u64;
    fn mach_timebase_info(timebase: *mut Timebase) -> i32;
}

/// Reads a register of the processor, so a device's thread can ask for it too.
pub fn count() -> u64 {
    mach_absolute_time()
}

pub fn now() -> HostClock {
    let mut timebase = Timebase { numer: 1, denom: 1 };
    // SAFETY: it writes the two numbers and keeps nothing of them.
    unsafe { mach_timebase_info(&mut timebase) };
    HostClock { count: count(), epoch: SystemClock.now(), numer: timebase.numer, denom: timebase.denom }
}
