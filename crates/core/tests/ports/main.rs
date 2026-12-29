//! One suite for each port, run against every implementation of it.

mod account_store;
mod backup;
mod catalog;
mod downloads;
mod huddle_feed;
mod idle_time;
mod media_finisher;
mod messenger;
mod outbox_store;
mod recording_store;
mod schedule;
mod settings_store;
mod transcriber;
mod updates;
mod video_maker;

use recorder_core::domain::caption::CaptionChange;
use recorder_core::domain::feed::{FeedEvent, TrackMedia};
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::recording::{Recording, Track};
use recorder_core::domain::transcript::{Line, Transcript};

const START: i64 = 1_798_036_200_000;

fn recording(code: &str, minutes_later: i64) -> Recording {
    Recording::begin(MeetingCode::parse(code).unwrap(), format!("Meeting {code}"), START + minutes_later * 60_000)
}

fn track(name: &str) -> Track {
    Track {
        name: name.into(),
        media: TrackMedia::Sound,
        mime: "audio/mp4".into(),
        offset: 0,
        width: 0,
        height: 0,
        bytes: 0,
        end: 0,
    }
}

fn said(lines: &[(i64, &str, &str)]) -> Transcript {
    let line = |&(start, speaker, text): &(i64, &str, &str)| Line {
        start,
        end: start + 1000,
        speaker: speaker.into(),
        is_self: false,
        text: text.into(),
    };
    Transcript { lines: lines.iter().map(line).collect() }
}

fn captions(t: i64) -> FeedEvent {
    FeedEvent::Captions(CaptionChange { t, rows: vec![], gone: vec![1] })
}
