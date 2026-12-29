use std::sync::Mutex;

use crate::ports::driven::idle_time::IdleTime;

/// As long as it was told. Nothing, until then.
#[derive(Default)]
pub struct MemoryIdle(Mutex<Option<i64>>);

impl MemoryIdle {
    pub fn set(&self, untouched: Option<i64>) {
        *self.0.lock().expect("the idle time's lock") = untouched;
    }
}

impl IdleTime for MemoryIdle {
    fn untouched(&self) -> Option<i64> {
        *self.0.lock().expect("the idle time's lock")
    }
}

#[cfg(target_os = "macos")]
pub use mac::MacIdle;

#[cfg(target_os = "macos")]
mod mac {
    use crate::ports::driven::idle_time::IdleTime;

    /// `kCGEventSourceStateCombinedSessionState`: all that happens where the user is logged in.
    const SESSION: i32 = 0;
    /// `kCGAnyInputEventType`
    const ANY_INPUT: u32 = u32::MAX;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        safe fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
    }

    /// The system counts it for its own screen saver, and tells every program without asking the user.
    pub struct MacIdle;

    impl IdleTime for MacIdle {
        fn untouched(&self) -> Option<i64> {
            let seconds = CGEventSourceSecondsSinceLastEventType(SESSION, ANY_INPUT);
            (seconds.is_finite() && seconds >= 0.0).then_some((seconds * 1000.0) as i64)
        }
    }
}
