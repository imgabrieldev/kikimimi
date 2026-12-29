//! The threads of a recording, one for each side and one for the film. To open a device can take seconds, and closing one
//! has been seen to never end. Neither may hold up the others, or whoever stops.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

/// How long whoever stops waits for the devices to be closed.
const PATIENCE: Duration = Duration::from_secs(2);

pub struct Threads {
    /// Each thread goes on for as long as its own one of these is there.
    go_on: Vec<Sender<()>>,
    /// Each thread has a copy, and lets go of it when it is over.
    over: Sender<()>,
    are_over: Receiver<()>,
}

impl Threads {
    pub fn new() -> Self {
        let (over, are_over) = channel();
        Self { go_on: Vec::new(), over, are_over }
    }

    /// Has `tend` called again and again with the number of each turn, and as long as `turn` in between. What it holds is
    /// closed on its thread. `None` when the system gives no thread.
    pub fn begin(&mut self, turn: Duration, mut tend: impl FnMut(usize) + Send + 'static) -> Option<()> {
        let (goes_on, end) = channel();
        let over = self.over.clone();
        let work = move || {
            for number in 0.. {
                tend(number);
                if end.recv_timeout(turn) != Err(RecvTimeoutError::Timeout) {
                    break;
                }
            }
            drop(tend);
            drop(over);
        };
        thread::Builder::new().name("huddle".into()).spawn(work).ok()?;
        self.go_on.push(goes_on);
        Some(())
    }

    /// One that hangs is left behind.
    pub fn stop(self) {
        let Self { go_on, over, are_over } = self;
        drop((go_on, over));
        let _ = are_over.recv_timeout(PATIENCE);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// Says when it is seen to, and when it is closed, which takes a moment.
    struct Side(&'static str, Sender<String>);

    impl Side {
        fn says(&self, what: impl std::fmt::Display) {
            let _ = self.1.send(format!("{} {what}", self.0));
        }
    }

    impl Drop for Side {
        fn drop(&mut self) {
            thread::sleep(Duration::from_millis(100));
            self.says("closed");
        }
    }

    /// The next thing that is said. Nothing here takes longer than this.
    fn next(said: &Receiver<String>) -> String {
        said.recv_timeout(Duration::from_secs(5)).expect("nothing more is said")
    }

    #[test]
    fn a_side_that_hangs_holds_up_neither_the_other_one_nor_whoever_stops() {
        let (says, said) = channel();
        let (lets_go, hangs) = channel::<()>();
        let [others, user] = ["others", "user"].map(|name| Side(name, says.clone()));
        let mut threads = Threads::new();
        let hang = move |turn| {
            others.says(turn);
            let _ = hangs.recv();
        };
        let began = Instant::now();
        threads.begin(Duration::from_millis(500), hang).unwrap();
        threads.begin(Duration::from_millis(500), move |turn| user.says(turn)).unwrap();
        while next(&said) != "user 2" {}
        assert_eq!(began.elapsed().as_secs(), 1, "it is seen to twice a second");
        let asked = Instant::now();
        threads.stop();
        assert_eq!(asked.elapsed().as_secs(), 2, "that is the most that anybody waits");
        assert_eq!(said.try_iter().last().unwrap(), "user closed");
        drop(lets_go);
        assert_eq!(next(&said), "others closed", "without another turn");
    }

    #[test]
    fn whoever_stops_waits_until_both_sides_are_closed_and_no_longer() {
        let (says, said) = channel();
        let mut threads = Threads::new();
        for name in ["others", "user"] {
            let side = Side(name, says.clone());
            threads.begin(Duration::from_millis(500), move |turn| side.says(turn)).unwrap();
        }
        let began = Instant::now();
        threads.stop();
        assert!(began.elapsed() < PATIENCE);
        let mut said: Vec<_> = said.try_iter().collect();
        said.sort();
        assert_eq!(said, ["others 0", "others closed", "user 0", "user closed"]);
    }
}
