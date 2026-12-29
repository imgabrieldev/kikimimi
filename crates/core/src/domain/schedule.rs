//! The user's meetings, and which one a call is.

use serde::{Deserialize, Serialize};

use super::meeting::MeetingCode;
use super::EpochMs;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledMeeting {
    pub title: String,
    pub start: EpochMs,
    pub end: EpochMs,
    pub code: Option<MeetingCode>,
    #[serde(default)]
    pub people: Vec<String>,
    /// What opens it on Meet's own page, when only that page knows its code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<String>,
}

/// How long before a meeting its people come to join it, and how long after that the last of them do.
const PEOPLE_JOIN_MS: i64 = 5 * 60_000;

/// Whether a call of the day is about to begin, or has just begun. What has no call is joined nowhere.
pub fn is_one_near(meetings: &[ScheduledMeeting], now: EpochMs) -> bool {
    let has_a_call = |meeting: &&ScheduledMeeting| meeting.code.is_some() || meeting.card.is_some();
    meetings.iter().filter(has_a_call).any(|meeting| (meeting.start - now).abs() <= PEOPLE_JOIN_MS)
}

/// The meeting a call belongs to. The link decides; of several with the same link, the nearest in time,
/// because a series reuses its link.
pub fn meeting_for<'a>(
    meetings: &'a [ScheduledMeeting],
    code: &MeetingCode,
    at: EpochMs,
) -> Option<&'a ScheduledMeeting> {
    meetings.iter().filter(|m| m.code.as_ref() == Some(code)).min_by_key(|m| {
        if (m.start..m.end).contains(&at) {
            0
        } else {
            (m.start - at).abs().min((m.end - at).abs())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meeting(title: &str, start: i64, end: i64, code: &str) -> ScheduledMeeting {
        ScheduledMeeting { title: title.into(), start, end, code: MeetingCode::parse(code), people: vec![], card: None }
    }

    #[test]
    fn of_two_meetings_at_once_the_link_decides() {
        let day = [
            meeting("Daily", 0, 100, "aaa-aaaa-aaa"),
            meeting("Weekly", 0, 100, "bbb-bbbb-bbb"),
            meeting("Focus", 0, 100, ""),
        ];
        let code = MeetingCode::parse("bbb-bbbb-bbb").unwrap();
        assert_eq!(meeting_for(&day, &code, 50).unwrap().title, "Weekly");
        assert_eq!(meeting_for(&day, &MeetingCode::parse("ccc-cccc-ccc").unwrap(), 50), None);
    }

    #[test]
    fn a_meeting_is_near_from_five_minutes_before_it_until_five_after_it_began() {
        let hour = 3_600_000;
        let near = |code: &str, card: Option<&str>, now: i64| {
            let card = card.map(String::from);
            is_one_near(&[ScheduledMeeting { card, ..meeting("Daily", hour, 2 * hour, code) }], now)
        };
        for (now, is_near) in [(-300_001, false), (-300_000, true), (0, true), (300_000, true), (300_001, false)] {
            assert_eq!(near("aaa-aaaa-aaa", None, hour + now), is_near, "{now}");
        }
        assert!(near("", Some("Daily"), hour), "its code is known to its card alone");
        assert!(!near("", None, hour), "an hour that somebody keeps for themselves");
    }

    #[test]
    fn a_series_is_the_occurrence_nearest_the_call() {
        let day = [meeting("morning", 0, 100, "aaa-aaaa-aaa"), meeting("evening", 1000, 1100, "aaa-aaaa-aaa")];
        let code = MeetingCode::parse("aaa-aaaa-aaa").unwrap();
        assert_eq!(meeting_for(&day, &code, 130).unwrap().title, "morning");
        assert_eq!(meeting_for(&day, &code, 990).unwrap().title, "evening");
    }
}
