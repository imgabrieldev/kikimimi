use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::domain::EpochMs;
use crate::ports::driven::clock::Clock;

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> EpochMs {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
    }
}

/// Moves only when told to.
#[derive(Default)]
pub struct ManualClock(AtomicI64);

impl ManualClock {
    pub fn at(now: EpochMs) -> Self {
        Self(AtomicI64::new(now))
    }

    pub fn set(&self, now: EpochMs) {
        self.0.store(now, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> EpochMs {
        self.0.load(Ordering::SeqCst)
    }
}
