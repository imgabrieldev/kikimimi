//! Makes the transcript again out of a recording's log, to see what a change in the rules does to a call or a huddle that
//! already happened.

use crate::domain::feed::FeedEvent;
use crate::domain::huddle;
use crate::domain::language::Language;
use crate::domain::meeting::MeetingCode;
use crate::domain::recording::Recording;
use crate::domain::transcript::{Line, Transcript};

pub const USAGE: &str = "recorder replay <events.jsonl> [your name]\nrecorder record <folder>";

/// What to print, or why not.
pub fn run(args: &[String]) -> Result<String, String> {
    match args {
        [command, file, rest @ ..] if command == "replay" && rest.len() <= 1 => {
            let events = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
            replay(&events, rest.first().map_or("", String::as_str))
        }
        _ => Err(USAGE.into()),
    }
}

fn replay(events: &str, own_name: &str) -> Result<String, String> {
    let lines = events.lines().enumerate().filter(|(_, line)| !line.trim().is_empty());
    let read = |(at, line): (usize, &str)| serde_json::from_str(line).map_err(|e| format!("line {}: {e}", at + 1));
    let events: Vec<FeedEvent> = lines.map(read).collect::<Result<_, String>>()?;
    let [start, end] = [events.first(), events.last()].map(|event| event.map_or(0, FeedEvent::t));
    let transcript = if events.iter().any(|event| matches!(event, FeedEvent::Speech { .. })) {
        let recording =
            Recording { duration: end - start, ..Recording::begin(MeetingCode::huddle(), String::new(), start) };
        huddle::transcript(&recording, &events, own_name, Language::English)
    } else {
        let captions = events.iter().filter_map(|event| match event {
            FeedEvent::Captions(change) => Some(change),
            _ => None,
        });
        Transcript::from_changes(captions, start, own_name, &|_| false)
    };
    let line = |line: &Line| format!("{:>7.1} {}: {}\n", line.start as f64 / 1000.0, line.speaker, line.text);
    Ok(transcript.lines.iter().map(line).collect())
}
