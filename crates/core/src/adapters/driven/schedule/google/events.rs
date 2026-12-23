//! What the calendar answers, and the meeting in it.

use serde::Deserialize;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::domain::meeting::MeetingCode;
use crate::domain::schedule::ScheduledMeeting;
use crate::domain::EpochMs;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    #[serde(default)]
    pub items: Vec<Event>,
    pub next_page_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
pub struct Event {
    status: String,
    summary: String,
    start: When,
    end: When,
    hangout_link: Option<String>,
    conference_data: Conference,
    attendees: Vec<Attendee>,
}

/// An all-day event has a `date` and no `dateTime`. It is not a meeting.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct When {
    date_time: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Conference {
    entry_points: Vec<EntryPoint>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct EntryPoint {
    uri: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Attendee {
    email: String,
    display_name: Option<String>,
    response_status: String,
    #[serde(rename = "self")]
    is_self: bool,
    resource: bool,
}

impl Event {
    /// `None` for what is not a meeting of the user's: cancelled, declined or all day.
    pub fn into_meeting(self) -> Option<ScheduledMeeting> {
        let declined = self.attendees.iter().any(|a| a.is_self && a.response_status == "declined");
        if self.status == "cancelled" || declined {
            return None;
        }
        let links = self.hangout_link.iter().chain(self.conference_data.entry_points.iter().map(|e| &e.uri));
        let code = links.filter_map(|link| MeetingCode::parse(link)).next();
        let others = self.attendees.into_iter().filter(|a| !a.is_self && !a.resource);
        Some(ScheduledMeeting {
            title: self.summary.trim().to_string(),
            start: epoch(self.start.date_time?.as_str())?,
            end: epoch(self.end.date_time?.as_str())?,
            code,
            people: others.map(|a| a.display_name.filter(|n| !n.is_empty()).unwrap_or(a.email)).collect(),
            card: None,
        })
    }
}

fn epoch(text: &str) -> Option<EpochMs> {
    let at = OffsetDateTime::parse(text, &Rfc3339).ok()?;
    Some((at.unix_timestamp_nanos() / 1_000_000) as EpochMs)
}

pub fn rfc3339(at: EpochMs) -> String {
    let at = OffsetDateTime::from_unix_timestamp(at.div_euclid(1000)).unwrap_or(OffsetDateTime::UNIX_EPOCH);
    at.format(&Rfc3339).unwrap_or_default()
}
