//! What both services need of HTTP: sending files without holding them, and errors that never carry an address.

use std::io::{self, Read};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::domain::outbox::Trouble;
use crate::ports::driven::messenger::{GoOn, MessengerError};

/// Two megabytes a second. A call that is going on needs the rest of the connection.
const FASTEST_BYTES_A_SECOND: u64 = 2_000_000;
const PIECE: usize = 64 * 1024;

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        // For each read and write, and not for a whole file. A service takes its time to store a large one.
        .timeout_read(Duration::from_secs(180))
        .timeout_write(Duration::from_secs(60))
        // ⚠️ `ureq` 2 takes both limits off a connection that it keeps for the next request. An answer that got lost on
        // one of those would be waited for until the app is closed, and with it everything else there is to send.
        .max_idle_connections(0)
        // An address here has a key in it, and is followed nowhere else.
        .redirects(0)
        .user_agent(concat!("Kikimimi/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// A body on its way: no faster than it should be, and only while somebody wants it.
pub struct Upload<'a, R> {
    body: R,
    go_on: GoOn<'a>,
    sent: u64,
    /// How much has to be there for the next question.
    asks_at: u64,
    started: Instant,
    pub stopped: bool,
}

impl<'a, R: Read> Upload<'a, R> {
    pub fn new(body: R, go_on: GoOn<'a>) -> Self {
        Self { body, go_on, sent: 0, asks_at: 0, started: Instant::now(), stopped: false }
    }
}

impl<R: Read> Read for Upload<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let most = buffer.len().min(PIECE);
        let read = self.body.read(&mut buffer[..most])?;
        if read == 0 {
            // All of it is there, and nobody can take it back: what matters now is what the service answers.
            (self.go_on)(self.sent);
            return Ok(0);
        }
        // Once for each piece, however little is read at a time. During a call every question is a pause.
        if self.sent >= self.asks_at {
            if !(self.go_on)(self.sent) {
                self.stopped = true;
                return Err(io::Error::other("stopped"));
            }
            self.asks_at = self.sent + PIECE as u64;
        }
        self.sent += read as u64;
        let due = Duration::from_millis(self.sent * 1000 / FASTEST_BYTES_A_SECOND);
        if let Some(early) = due.checked_sub(self.started.elapsed()) {
            std::thread::sleep(early);
        }
        Ok(read)
    }
}

/// What a service answered, or that it did not.
pub enum Answer {
    Body(Value),
    /// With the seconds it asked to wait.
    Status(u16, Value, Option<f64>),
    /// ⚠️ Never with `ureq`'s own message, which has the address in it.
    Nothing,
}

pub fn read(result: Result<ureq::Response, ureq::Error>) -> Answer {
    match result {
        // A redirect is an answer to `ureq`, and here it is a refusal: nothing was posted.
        Ok(response) if response.status() >= 300 => Answer::Status(response.status(), Value::Null, None),
        Ok(response) => Answer::Body(response.into_json().unwrap_or(Value::Null)),
        Err(ureq::Error::Status(status, response)) => {
            let wait = response.header("Retry-After").and_then(|seconds| seconds.trim().parse().ok());
            Answer::Status(status, response.into_json().unwrap_or(Value::Null), wait)
        }
        Err(ureq::Error::Transport(_)) => Answer::Nothing,
    }
}

/// The wait a service asked for, in milliseconds.
pub fn wait(seconds: Option<f64>) -> Option<i64> {
    seconds.filter(|s| s.is_finite() && *s >= 0.0).map(|s| (s.min(3600.0) * 1000.0).ceil() as i64)
}

/// What a status means wherever it comes from. `None` when only the service's own words tell.
pub fn trouble(status: u16, seconds: Option<f64>) -> Option<MessengerError> {
    match status {
        429 => Some(MessengerError::Failed { why: Trouble::Busy, after: wait(seconds) }),
        413 => Some(Trouble::TooBig.into()),
        408 | 500.. => Some(Trouble::Busy.into()),
        _ => None,
    }
}

/// A status that says nothing of what the user could do.
pub fn unknown(status: u16) -> MessengerError {
    said(&format!("HTTP {status}"))
}

/// Words of a service, short enough to show.
pub fn said(text: &str) -> MessengerError {
    Trouble::Other { said: text.chars().take(200).collect() }.into()
}
