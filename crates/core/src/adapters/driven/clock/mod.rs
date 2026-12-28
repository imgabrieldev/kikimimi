use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::domain::EpochMs;
use crate::ports::driven::clock::Clock;

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> EpochMs {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
    }

    #[cfg(unix)]
    fn local_offset(&self, at: EpochMs) -> i64 {
        let seconds = at.div_euclid(1000) as libc::time_t;
        let mut local = std::mem::MaybeUninit::<libc::tm>::zeroed();
        // SAFETY: both pointers are to values that outlive the call. A `tm` of zeros is a valid one, so it can be read
        // even if the system could not fill it.
        let local = unsafe {
            libc::localtime_r(&seconds, local.as_mut_ptr());
            local.assume_init()
        };
        local.tm_gmtoff * 1000
    }

    #[cfg(not(unix))]
    fn local_offset(&self, _at: EpochMs) -> i64 {
        0
    }
}

/// Moves only when told to, three hours behind UTC.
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

    fn local_offset(&self, _at: EpochMs) -> i64 {
        -3 * 3_600_000
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// `date` is the other opinion.
    #[test]
    fn the_local_time_is_the_one_date_shows() {
        for at in [0_i64, 1_798_036_200_000, 1_782_000_000_000] {
            let shown = std::process::Command::new("date")
                .args(if cfg!(target_os = "macos") { ["-r"].as_slice() } else { &["-d"] })
                .arg(if cfg!(target_os = "macos") { format!("{}", at / 1000) } else { format!("@{}", at / 1000) })
                .arg("+%z")
                .output()
                .unwrap();
            let zone: i64 = String::from_utf8(shown.stdout).unwrap().trim().parse().unwrap();
            assert_eq!(SystemClock.local_offset(at), (zone / 100 * 60 + zone % 100) * 60_000, "{at}");
        }
    }
}
