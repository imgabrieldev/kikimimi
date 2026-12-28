//! Reads the transcript again out of what the page told, to see what a change in the rules does to a
//! call that already happened.

use crate::domain::feed::FeedEvent;
use crate::domain::transcript::Transcript;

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
    let mut changes = Vec::new();
    let mut start = None;
    for (number, line) in events.lines().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
        let event: FeedEvent = serde_json::from_str(line).map_err(|e| format!("line {}: {e}", number + 1))?;
        start.get_or_insert(event.t());
        if let FeedEvent::Captions(change) = event {
            changes.push(change);
        }
    }
    let transcript = Transcript::from_changes(&changes, start.unwrap_or(0), own_name, &|_| false);
    let line =
        |l: &crate::domain::transcript::Line| format!("{:>7.1} {}: {}\n", l.start as f64 / 1000.0, l.speaker, l.text);
    Ok(transcript.lines.iter().map(line).collect())
}
