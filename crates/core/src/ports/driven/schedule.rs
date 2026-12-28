use std::fmt;

use crate::domain::language::Language;
use crate::domain::schedule::ScheduledMeeting;
use crate::domain::EpochMs;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleError {
    /// Nobody signed in to a calendar yet.
    NotConnected,
    /// The calendar refused the sign-in it was given: it has to be done again.
    Refused,
    /// The calendar did not answer. This is not an empty day.
    Unreachable(String),
}

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConnected => write!(f, "no calendar is connected"),
            Self::Refused => write!(f, "the calendar asks for a new sign-in"),
            Self::Unreachable(why) => write!(f, "the calendar did not answer: {why}"),
        }
    }
}

impl std::error::Error for ScheduleError {}

pub trait Schedule: Send + Sync {
    /// Whether this computer has what it takes to sign in.
    fn can_connect(&self) -> bool;
    /// Whether someone signed in, as far as this computer knows.
    fn connected(&self) -> bool;
    /// Signs in. `show` gets the address where the user agrees, and the call waits for the answer. What they read when
    /// it is done is in their language.
    fn connect(&self, show: &dyn Fn(&str), language: Language) -> Result<(), ScheduleError>;
    fn disconnect(&self) -> Result<(), ScheduleError>;
    /// Meetings that touch the interval, in the order they start.
    fn between(&self, from: EpochMs, to: EpochMs) -> Result<Vec<ScheduledMeeting>, ScheduleError>;
}
