//! When a call starts and when it ends.
//!
//! The page can say "not in the call" for a moment while Meet redraws, so a departure has to last
//! before it counts. One meeting cut into six recordings is what happens otherwise.

use super::meeting::MeetingCode;
use super::EpochMs;

/// How long a departure has to last.
pub const LEAVING_MS: i64 = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub t: EpochMs,
    pub code: Option<MeetingCode>,
    pub in_call: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallSignal {
    Started {
        code: MeetingCode,
        at: EpochMs,
    },
    /// `at` is when the user left, not when it was confirmed.
    Ended {
        at: EpochMs,
    },
}

#[derive(Debug, Clone, Default)]
pub struct CallPresence {
    current: Option<MeetingCode>,
    left_at: Option<EpochMs>,
}

impl CallPresence {
    pub fn current(&self) -> Option<&MeetingCode> {
        self.current.as_ref()
    }

    /// The call the page is in now. While a departure is not confirmed there is a current call and none here.
    pub fn here(&self) -> Option<&MeetingCode> {
        self.current().filter(|_| self.left_at.is_none())
    }

    /// Since when the page is not in the current call, while that is not confirmed.
    pub fn left_at(&self) -> Option<EpochMs> {
        self.left_at
    }

    pub fn observe(&mut self, reading: &Reading) -> Vec<CallSignal> {
        let mut signals = self.tick(reading.t);
        let here = reading.code.as_ref().filter(|_| reading.in_call);
        match (&self.current, here) {
            (Some(current), Some(code)) if current == code => self.left_at = None,
            (Some(_), Some(code)) => {
                signals.push(CallSignal::Ended { at: self.left_at.unwrap_or(reading.t) });
                signals.push(self.start(code.clone(), reading.t));
            }
            (None, Some(code)) => signals.push(self.start(code.clone(), reading.t)),
            (Some(_), None) => {
                self.left_at.get_or_insert(reading.t);
            }
            (None, None) => {}
        }
        signals
    }

    /// Time passing. The page may be gone, so a departure is confirmed without hearing from it.
    pub fn tick(&mut self, now: EpochMs) -> Vec<CallSignal> {
        match self.left_at {
            Some(at) if now - at >= LEAVING_MS => {
                self.current = None;
                self.left_at = None;
                vec![CallSignal::Ended { at }]
            }
            _ => Vec::new(),
        }
    }

    /// The page went away: closed, reloaded or crashed. A reload comes back within the confirmation.
    pub fn lost(&mut self, now: EpochMs) {
        if self.current.is_some() {
            self.left_at.get_or_insert(now);
        }
    }

    fn start(&mut self, code: MeetingCode, at: EpochMs) -> CallSignal {
        self.current = Some(code.clone());
        self.left_at = None;
        CallSignal::Started { code, at }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(text: &str) -> MeetingCode {
        MeetingCode::parse(text).unwrap()
    }

    fn reading(t: EpochMs, name: Option<&str>, in_call: bool) -> Reading {
        Reading { t, code: name.map(code), in_call }
    }

    const A: &str = "aaa-aaaa-aaa";
    const B: &str = "bbb-bbbb-bbb";

    #[test]
    fn the_lobby_is_not_the_call() {
        let mut presence = CallPresence::default();
        assert!(presence.observe(&reading(0, Some(A), false)).is_empty());
        assert_eq!(presence.observe(&reading(5000, Some(A), true)), [CallSignal::Started { code: code(A), at: 5000 }]);
        assert!(presence.observe(&reading(7000, Some(A), true)).is_empty());
    }

    #[test]
    fn a_page_that_blinks_does_not_end_the_call() {
        let mut presence = CallPresence::default();
        presence.observe(&reading(0, Some(A), true));
        assert!(presence.observe(&reading(10_000, Some(A), false)).is_empty());
        assert!(presence.tick(10_000 + LEAVING_MS - 1).is_empty());
        assert!(presence.observe(&reading(10_000 + LEAVING_MS - 1, Some(A), true)).is_empty());
        assert!(presence.tick(10_000 + 3 * LEAVING_MS).is_empty());
    }

    #[test]
    fn a_departure_that_lasts_ends_the_call_when_the_user_left() {
        let mut presence = CallPresence::default();
        presence.observe(&reading(0, Some(A), true));
        presence.observe(&reading(10_000, Some(A), false));
        presence.observe(&reading(12_000, Some(A), false));
        assert_eq!(presence.tick(10_000 + LEAVING_MS), [CallSignal::Ended { at: 10_000 }]);
        assert_eq!(presence.current(), None);
        assert!(presence.tick(900_000).is_empty());
    }

    #[test]
    fn another_code_ends_one_call_and_starts_the_next() {
        let mut presence = CallPresence::default();
        presence.observe(&reading(0, Some(A), true));
        assert_eq!(
            presence.observe(&reading(9000, Some(B), true)),
            [CallSignal::Ended { at: 9000 }, CallSignal::Started { code: code(B), at: 9000 }]
        );
    }

    #[test]
    fn a_reload_is_the_same_call_and_a_closed_page_is_not() {
        let mut presence = CallPresence::default();
        presence.observe(&reading(0, Some(A), true));
        presence.lost(1000);
        assert!(presence.observe(&reading(8000, Some(A), true)).is_empty());
        presence.lost(20_000);
        assert_eq!(presence.tick(20_000 + LEAVING_MS), [CallSignal::Ended { at: 20_000 }]);
    }

    #[test]
    fn coming_back_after_the_end_is_a_new_call() {
        let mut presence = CallPresence::default();
        presence.observe(&reading(0, Some(A), true));
        presence.lost(1000);
        let late = 1000 + LEAVING_MS + 1;
        assert_eq!(
            presence.observe(&reading(late, Some(A), true)),
            [CallSignal::Ended { at: 1000 }, CallSignal::Started { code: code(A), at: late }]
        );
    }
}
