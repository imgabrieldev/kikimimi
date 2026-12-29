//! The engine as the rest of the app sees it: a process that takes the samples of a piece and answers with its words.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::iter;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use super::Answer;
use crate::adapters::driven::ffmpeg::{other, Running};
use crate::adapters::driven::storage_error;
use crate::domain::outbox::Trouble;
use crate::domain::speech::Word;

/// How long to wait for the last words of a process that is over.
const LAST_WORDS: Duration = Duration::from_secs(1);

pub(super) struct Engine {
    running: Running,
    /// What goes in and what comes out has threads of its own, so that an engine that hangs holds up nobody.
    pieces: Sender<Vec<u8>>,
    answers: Receiver<String>,
    complaints: Receiver<String>,
    patience: Duration,
}

impl Engine {
    /// After everything else on the computer. A call that is going on comes first.
    pub(super) fn start(command: &[OsString], patience: Duration) -> Result<Self, Trouble> {
        let mut nice = Command::new("nice");
        nice.args(["-n", "10"]).args(command);
        nice.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut running = Running::start(&mut nice).map_err(storage_error)?;
        let mut input = running.0.stdin.take().expect("it was asked for");
        let answers = lines(running.0.stdout.take().expect("it was asked for"));
        let complaints = lines(running.0.stderr.take().expect("it was asked for"));
        let (pieces, to_send) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || to_send.iter().try_for_each(|samples| send(&mut input, &samples)));
        Ok(Self { running, pieces, answers, complaints, patience })
    }

    /// The words in a piece.
    pub(super) fn words(&mut self, samples: Vec<u8>) -> Result<Vec<Word>, Trouble> {
        // When the engine is over nobody takes this, and there is no answer either.
        let _ = self.pieces.send(samples);
        let seen = match self.answers.recv_timeout(self.patience) {
            Ok(answer) => match serde_json::from_str::<Answer>(&answer) {
                Ok(answer) => return Ok(answer.words),
                Err(_) => "its answer cannot be read".to_string(),
            },
            Err(RecvTimeoutError::Timeout) => "it did not answer".to_string(),
            Err(RecvTimeoutError::Disconnected) => format!("it ended, {}", self.end()),
        };
        Err(self.gave_up(&seen))
    }

    /// Makes sure that it is over, and tells how that came.
    fn end(&mut self) -> String {
        let _ = self.running.0.kill();
        self.running.0.wait().map_or_else(|error| error.to_string(), |status| status.to_string())
    }

    /// What was seen of it, and what it said last.
    fn gave_up(&mut self, seen: &str) -> Trouble {
        self.end();
        let said = iter::from_fn(|| self.complaints.recv_timeout(LAST_WORDS).ok());
        let last = said.filter(|line| !line.trim().is_empty()).last();
        other(&format!("speech: {}", last.map_or(seen.to_string(), |last| format!("{seen}: {last}"))))
    }
}

/// Waits for whoever may hold up the work. An engine that has nothing to do for longer than `idle` is ended meanwhile,
/// for the memory it takes, and the next piece gets another one.
pub(super) fn held_up<T>(engine: &mut Option<Engine>, idle: Duration, wait: impl FnOnce() -> T) -> T {
    let (over, until_over) = mpsc::channel::<()>();
    thread::scope(|scope| {
        scope.spawn(move || {
            if until_over.recv_timeout(idle) == Err(RecvTimeoutError::Timeout) {
                *engine = None;
            }
        });
        let answer = wait();
        drop(over);
        answer
    })
}

/// How many samples there are, and then all of them.
fn send(input: &mut impl Write, samples: &[u8]) -> io::Result<()> {
    input.write_all(&((samples.len() / 2) as u32).to_le_bytes())?;
    input.write_all(samples)?;
    input.flush()
}

/// What a process says, line by line, until it ends. A letter that cannot be read is no reason to miss the rest.
fn lines(said: impl Read + Send + 'static) -> Receiver<String> {
    let (tell, hear) = mpsc::channel();
    let mut lines = BufReader::new(said).split(b'\n').map_while(Result::ok);
    thread::spawn(move || lines.try_for_each(|line| tell.send(String::from_utf8_lossy(&line).into_owned())));
    hear
}
