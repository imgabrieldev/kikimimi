//! The app without its window: a call and the screens' questions over standard input and output, one JSON a line. The
//! simulated call uses it. It is all of the first account.
//!
//! In: `{"event": …}`, `{"piece": {"track", "seq", "data"}}`, `{"portrait": {"name", "data"}}`, `{"lost": null}` and
//! `{"question": {"number", "what", "data"}}`. Of Slack, for which there is a stand-in: `{"slack": …}` with what the user
//! allows, `{"look": …}` with how it is now, `{"heard": {"side", "at", "rate", "data"}}`, and `{"speech": …}` with the words
//! that are found in it later. `{"release": …}` is a version of the app that is out now.
//! Out: `{"ask": "begin"}` and the rest of what the feed is asked, `{"notice": …}`, `{"answer": 1, "value": …}`, and
//! `{"quit": null}` where the app would end for its newer version.

use std::io::{BufRead, Write};
use std::sync::Arc;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::Deserialize;
use serde_json::json;

use super::desk::Desk;
use crate::adapters::driven::huddle_feed::memory::MemoryHuddles;
use crate::adapters::driven::transcriber::memory::MemoryTranscriber;
use crate::adapters::driven::updates::memory::MemoryUpdates;
use crate::domain::account::AccountId;
use crate::domain::feed::FeedEvent;
use crate::domain::huddle::{Heard, Side, Sighting};
use crate::domain::pages::Page;
use crate::domain::speech::Speech;
use crate::domain::update::Release;
use crate::domain::EpochMs;
use crate::ports::driven::huddle_feed::Access;
use crate::ports::driven::meeting_feed::MeetingFeed;
use crate::ports::driven::transcriber::Obstacle;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Said {
    Event(FeedEvent),
    Piece {
        track: String,
        seq: u64,
        data: String,
    },
    Portrait {
        name: String,
        data: String,
    },
    Lost(()),
    Question {
        number: u64,
        what: String,
        #[serde(default)]
        data: serde_json::Value,
    },
    Slack(Access),
    Look(Sighting),
    Heard {
        side: Side,
        at: EpochMs,
        rate: u32,
        data: String,
    },
    Speech(Speech),
    /// Whether this computer has a transcriber of its own.
    Apple(bool),
    Release(Option<Release>),
}

/// What is told from outside how Slack is, what is said in it, and which version of the app is out.
pub struct StandIns {
    pub slack: Arc<MemoryHuddles>,
    /// It cannot listen until it is said that it can.
    pub apple: Arc<MemoryTranscriber>,
    pub parakeet: Arc<MemoryTranscriber>,
    pub updates: Arc<MemoryUpdates>,
}

impl Default for StandIns {
    fn default() -> Self {
        let apple = Arc::new(MemoryTranscriber::that_cannot(Obstacle::System));
        Self { slack: Arc::default(), apple, parakeet: Arc::default(), updates: Arc::default() }
    }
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

    fn caption_language(&self, language: &str) {
        print(&json!({ "ask": "captionLanguage", "language": language }));
    }

    fn end(&self) {
        self.ask("end");
    }

    fn check(&self, track: &str) {
        print(&json!({ "ask": "check", "track": track }));
    }
}

pub fn print(line: &serde_json::Value) {
    let mut out = std::io::stdout().lock();
    // Nobody reading is no reason to lose the recording.
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

/// Runs until the input ends, and closes what is still being recorded.
pub fn run(desk: Arc<Desk>, stand_ins: &StandIns, input: impl BufRead) -> Result<(), String> {
    let decoded = |data: String| STANDARD.decode(data).map_err(|e| e.to_string());
    let ticking = Arc::downgrade(&desk);
    std::thread::spawn(move || {
        while let Some(desk) = ticking.upgrade() {
            desk.tick();
            drop(desk);
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    for line in input.lines() {
        match serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| e.to_string())? {
            Said::Event(event) => {
                // The one page there is here never goes anywhere, whatever the desk asks of it.
                desk.page_came(AccountId::FIRST);
                desk.event(Page::Own(AccountId::FIRST), event);
            }
            Said::Piece { track, seq, data } => {
                desk.piece(AccountId::FIRST, &track, seq, &decoded(data)?);
            }
            Said::Portrait { name, data } => desk.portrait(AccountId::FIRST, &name, &decoded(data)?),
            Said::Lost(()) => desk.page_lost(AccountId::FIRST),
            Said::Question { number, what, data } => {
                let answer = desk.ask(&what, &data).unwrap_or_else(|| Err(format!("nobody answers {what}")));
                print(&match answer {
                    Ok(value) => json!({ "answer": number, "value": value }),
                    Err(why) => json!({ "answer": number, "error": why }),
                });
            }
            Said::Slack(access) => stand_ins.slack.allow(access),
            Said::Look(now) => {
                stand_ins.slack.show(now);
                desk.look_at_slack();
            }
            Said::Heard { side, at, rate, data } => {
                let samples = decoded(data)?.as_chunks().0.iter().map(|pair| i16::from_le_bytes(*pair)).collect();
                stand_ins.slack.say(Heard { side, at, rate, samples });
            }
            Said::Speech(speech) => {
                stand_ins.apple.hear(speech.clone());
                stand_ins.parakeet.hear(speech);
            }
            Said::Apple(can) => stand_ins.apple.meet((!can).then_some(Obstacle::System)),
            Said::Release(release) => stand_ins.updates.publish(release),
        }
    }
    desk.close(Duration::ZERO);
    Ok(())
}
