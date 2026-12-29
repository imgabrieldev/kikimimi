//! A program that works for a transcriber, as the rest of the app sees it: what goes in, and what it says.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::iter;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use super::listening::Answer;
use crate::adapters::driven::ffmpeg::{other, Running};
use crate::adapters::driven::storage_error;
use crate::domain::outbox::Trouble;
use crate::domain::speech::Word;

/// How long to wait for the last words of a process that is over.
const LAST_WORDS: Duration = Duration::from_secs(1);
const LOOK_AGAIN: Duration = Duration::from_millis(10);

/// A process that is ended with whoever has this.
pub(super) struct Program {
    running: Running,
    /// What it says, line by line. One that hangs holds up nobody.
    pub(super) answers: Receiver<String>,
    complaints: Receiver<String>,
}

impl Program {
    /// After everything else on the computer. A call that is going on comes first.
    pub(super) fn start(command: &[OsString], input: Stdio) -> Result<Self, Trouble> {
        let mut nice = Command::new("nice");
        nice.args(["-n", "10"]).args(command);
        nice.stdin(input).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut running = Running::start(&mut nice).map_err(storage_error)?;
        let answers = lines(running.0.stdout.take().expect("it was asked for"));
        let complaints = lines(running.0.stderr.take().expect("it was asked for"));
        Ok(Self { running, answers, complaints })
    }

    /// What it ends with, after it has said all it had to say.
    pub(super) fn code(&mut self) -> Option<i32> {
        let began = Instant::now();
        while began.elapsed() < LAST_WORDS {
            if let Ok(Some(status)) = self.running.0.try_wait() {
                return status.code();
            }
            thread::sleep(LOOK_AGAIN);
        }
        None
    }

    /// Makes sure that it is over, and tells how that came.
    fn end(&mut self) -> String {
        let _ = self.running.0.kill();
        self.running.0.wait().map_or_else(|error| error.to_string(), |status| status.to_string())
    }

    /// It ended before it was done.
    pub(super) fn ended(&mut self) -> Trouble {
        let seen = format!("it ended, {}", self.end());
        self.gave_up(&seen)
    }

    /// What was seen of it, and what it said last.
    pub(super) fn gave_up(&mut self, seen: &str) -> Trouble {
        self.end();
        let said = iter::from_fn(|| self.complaints.recv_timeout(LAST_WORDS).ok());
        let last = said.filter(|line| !line.trim().is_empty()).last();
        other(&format!("speech: {}", last.map_or(seen.to_string(), |last| format!("{seen}: {last}"))))
    }
}

/// A program that takes the samples of a piece and answers with its words, one piece after another.
pub(super) struct Engine {
    program: Program,
    /// This has a thread of its own, for the same reason.
    pieces: Sender<Vec<u8>>,
    patience: Duration,
}

impl Engine {
    pub(super) fn start(command: &[OsString], patience: Duration) -> Result<Self, Trouble> {
        let mut program = Program::start(command, Stdio::piped())?;
        let mut input = program.running.0.stdin.take().expect("it was asked for");
        let (pieces, to_send) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || to_send.iter().try_for_each(|samples| send(&mut input, &samples)));
        Ok(Self { program, pieces, patience })
    }

    /// The words in a piece.
    pub(super) fn words(&mut self, samples: Vec<u8>) -> Result<Vec<Word>, Trouble> {
        // When the engine is over nobody takes this, and there is no answer either.
        let _ = self.pieces.send(samples);
        match self.program.answers.recv_timeout(self.patience) {
            Ok(answer) => match serde_json::from_str::<Answer>(&answer) {
                Ok(answer) => Ok(answer.words),
                Err(_) => Err(self.program.gave_up("its answer cannot be read")),
            },
            Err(RecvTimeoutError::Timeout) => Err(self.program.gave_up("it did not answer")),
            Err(RecvTimeoutError::Disconnected) => Err(self.program.ended()),
        }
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
