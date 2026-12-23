//! A call over standard input and output, one JSON a line, for a page that is not in the app's window:
//! the simulated call uses it.
//!
//! In: `{"event": …}`, `{"piece": {"track", "seq", "data"}}`, `{"lost": null}`.
//! Out: `{"ask": "begin"}` and the rest of what the feed is asked, and `{"notice": …}`.

use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::Deserialize;
use serde_json::json;

use crate::application::live::{LiveRecorder, Notice};
use crate::domain::feed::FeedEvent;
use crate::ports::driven::meeting_feed::MeetingFeed;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Said {
    Event(FeedEvent),
    Piece { track: String, seq: u64, data: String },
    Lost(()),
}

/// Asks by printing.
pub struct PrintedFeed;

impl PrintedFeed {
    fn ask(&self, what: &str) {
        print(&json!({ "ask": what }));
    }
}

impl MeetingFeed for PrintedFeed {
    fn begin(&self) {
        self.ask("begin");
    }

    fn end(&self) {
        self.ask("end");
    }

    fn check(&self, track: &str) {
        print(&json!({ "ask": "check", "track": track }));
    }
}

fn print(line: &serde_json::Value) {
    let mut out = std::io::stdout().lock();
    // Nobody reading is no reason to lose the recording.
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

/// Runs until the input ends, and closes what is still being recorded.
pub fn run(recorder: LiveRecorder, input: impl BufRead) -> Result<(), String> {
    let recorder = Arc::new(Mutex::new(recorder));
    let ticking = Arc::downgrade(&recorder);
    std::thread::spawn(move || {
        while let Some(recorder) = ticking.upgrade() {
            tell(recorder.lock().expect("the recorder's lock").tick());
            drop(recorder);
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    for line in input.lines() {
        let said = serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let mut recorder = recorder.lock().expect("the recorder's lock");
        tell(match said {
            Said::Event(event) => recorder.event(event),
            Said::Piece { track, seq, data } => {
                recorder.piece(&track, seq, &STANDARD.decode(data).map_err(|e| e.to_string())?)
            }
            Said::Lost(()) => recorder.page_lost(),
        });
    }
    tell(recorder.lock().expect("the recorder's lock").page_lost());
    Ok(())
}

fn tell(notices: Vec<Notice>) {
    for notice in notices {
        print(&json!({ "notice": notice }));
    }
}
