use std::sync::Mutex;

use crate::domain::language::Language;
use crate::domain::schedule::ScheduledMeeting;
use crate::domain::EpochMs;
use crate::ports::driven::schedule::{Schedule, ScheduleError};

/// Holds the meetings it was given, for whoever connects.
#[derive(Default)]
pub struct MemorySchedule {
    meetings: Vec<ScheduledMeeting>,
    connected: Mutex<bool>,
}

impl MemorySchedule {
    pub fn with(meetings: Vec<ScheduledMeeting>) -> Self {
        Self { meetings, connected: Mutex::new(false) }
    }
}

impl Schedule for MemorySchedule {
    fn can_connect(&self) -> bool {
        true
    }

    fn connected(&self) -> bool {
        *self.connected.lock().expect("the schedule's lock")
    }

    fn connect(&self, _show: &dyn Fn(&str), _: Language) -> Result<(), ScheduleError> {
        *self.connected.lock().expect("the schedule's lock") = true;
        Ok(())
    }

    fn disconnect(&self) -> Result<(), ScheduleError> {
        *self.connected.lock().expect("the schedule's lock") = false;
        Ok(())
    }

    fn between(&self, from: EpochMs, to: EpochMs) -> Result<Vec<ScheduledMeeting>, ScheduleError> {
        if !self.connected() {
            return Err(ScheduleError::NotConnected);
        }
        let mut found: Vec<_> = self.meetings.iter().filter(|m| m.end > from && m.start < to).cloned().collect();
        found.sort_by_key(|m| m.start);
        Ok(found)
    }
}
