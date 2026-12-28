//! The meetings that repeat. Meet gives every occurrence of a series the same code, so a code recorded on two days is
//! a series. The rhythm is a guess out of those days, and gets better with each one.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::civil::{day_of, minute_of, weekday};
use super::meeting::MeetingCode;
use super::EpochMs;

/// Days older than this, counted from the last one, say nothing of the rhythm there is now.
const LOOK_BACK_DAYS: i64 = 60;
/// The usual time is the one of the last days, so that a meeting that moves shows its new time within the week.
const LAST_STARTS: usize = 6;
/// How far from its usual time an occurrence can begin and still count for it.
const PUNCTUAL_MINUTES: u32 = 30;

/// One recording of a meeting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    pub code: MeetingCode,
    pub title: String,
    pub at: EpochMs,
    /// The same moment, moved to what the user's clock showed.
    pub local: EpochMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "every", rename_all = "snake_case")]
pub enum Rhythm {
    /// Every working day.
    Day,
    /// These weekdays, every week. 0 is Monday.
    Week { days: Vec<u8> },
    /// It came back, in no rhythm that shows yet.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Series {
    pub code: MeetingCode,
    /// The last name it had.
    pub title: String,
    pub rhythm: Rhythm,
    /// When it usually starts, in minutes of the user's day, to the quarter of an hour.
    pub minute: Option<u32>,
    /// On how many days it was recorded.
    pub days: usize,
    pub last: EpochMs,
}

/// Every meeting recorded on more than one day, and the ones the user `chose` whatever is known of them. The latest
/// first.
pub fn find(mut occurrences: Vec<Occurrence>, chose: &[MeetingCode]) -> Vec<Series> {
    occurrences.sort_by_key(|o| o.at);
    let mut by_code: BTreeMap<MeetingCode, Vec<Occurrence>> = BTreeMap::new();
    for code in chose {
        by_code.entry(code.clone()).or_default();
    }
    for occurrence in occurrences {
        by_code.entry(occurrence.code.clone()).or_default().push(occurrence);
    }
    let mut found: Vec<Series> = by_code.into_iter().map(|(code, held)| series_of(code, &held)).collect();
    found.retain(|series| series.days > 1 || chose.contains(&series.code));
    found.sort_by_key(|series| std::cmp::Reverse(series.last));
    found
}

fn series_of(code: MeetingCode, held: &[Occurrence]) -> Series {
    // The first of each day: a call left and joined again is one occurrence.
    let mut starts: BTreeMap<i64, u32> = BTreeMap::new();
    for occurrence in held {
        starts.entry(day_of(occurrence.local)).or_insert_with(|| minute_of(occurrence.local));
    }
    Series {
        code,
        title: held.iter().rev().map(|o| o.title.clone()).find(|title| !title.is_empty()).unwrap_or_default(),
        rhythm: rhythm(&starts.keys().copied().collect()),
        minute: usual_minute(starts.values().rev().take(LAST_STARTS).copied().collect()),
        days: starts.len(),
        last: held.last().map_or(0, |o| o.at),
    }
}

fn rhythm(days: &BTreeSet<i64>) -> Rhythm {
    let last = days.last().copied().unwrap_or_default();
    let days: Vec<i64> = days.iter().copied().filter(|day| last - day <= LOOK_BACK_DAYS).collect();
    // A weekday that came back a week later is part of the rhythm.
    let regular: BTreeSet<u8> = days.iter().filter(|day| days.contains(&(*day + 7))).map(|day| weekday(*day)).collect();
    let strays = days.iter().filter(|day| !regular.contains(&weekday(**day))).count();
    if (1..=3).contains(&regular.len()) && strays * 3 <= days.len() {
        return Rhythm::Week { days: regular.into_iter().collect() };
    }
    if regular.len() > 3 || one_after_the_other(&days) {
        Rhythm::Day
    } else {
        Rhythm::Unknown
    }
}

/// Whether two working days with no other between them are here. A Friday and a Monday are, a weekend is not.
fn one_after_the_other(days: &[i64]) -> bool {
    let works = |day: &i64| weekday(*day) < 5;
    let working: Vec<i64> = days.iter().copied().filter(works).collect();
    working.windows(2).any(|pair| !(pair[0] + 1..pair[1]).any(|day| works(&day)))
}

fn usual_minute(mut minutes: Vec<u32>) -> Option<u32> {
    minutes.sort_unstable();
    let middle = *minutes.get(minutes.len() / 2)?;
    let punctual = minutes.iter().filter(|minute| minute.abs_diff(middle) <= PUNCTUAL_MINUTES).count();
    (punctual * 3 >= minutes.len() * 2).then(|| (middle + 7) / 15 * 15 % 1440)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(occurrences: Vec<Occurrence>) -> Vec<Series> {
        super::find(occurrences, &[])
    }

    /// 2026-12-28, a Monday, at midnight.
    const MONDAY: EpochMs = 1_798_416_000_000;
    const DAY: EpochMs = 86_400_000;

    fn held(day: i64, clock: &str, title: &str) -> Occurrence {
        let (hour, minute) = clock.split_once(':').unwrap();
        let minutes: i64 = hour.parse::<i64>().unwrap() * 60 + minute.parse::<i64>().unwrap();
        let local = MONDAY + day * DAY + minutes * 60_000;
        let code = MeetingCode::parse("aaa-aaaa-aaa").unwrap();
        Occurrence { code, title: title.into(), at: local + 3 * 3_600_000, local }
    }

    fn rhythm_of(days: &[i64]) -> Option<Rhythm> {
        find(days.iter().map(|day| held(*day, "9:30", "Daily")).collect()).pop().map(|series| series.rhythm)
    }

    fn weekly(days: &[u8]) -> Option<Rhythm> {
        Some(Rhythm::Week { days: days.to_vec() })
    }

    #[test]
    fn a_meeting_of_one_day_is_not_a_series() {
        assert_eq!(find(vec![held(0, "9:30", "Daily"), held(0, "9:50", "Daily")]), []);
    }

    #[test]
    fn a_meeting_the_user_chose_is_there_whatever_is_known_of_it() {
        let code = |text| MeetingCode::parse(text).unwrap();
        let found = super::find(vec![held(0, "9:30", "Kickoff")], &[code("aaa-aaaa-aaa"), code("bbb-bbbb-bbb")]);
        assert_eq!((found[0].title.as_str(), found[0].days, &found[0].rhythm), ("Kickoff", 1, &Rhythm::Unknown));
        assert_eq!((found[1].code.as_str(), found[1].days, found[1].minute), ("bbb-bbbb-bbb", 0, None));
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn working_days_one_after_the_other_are_a_daily() {
        assert_eq!(rhythm_of(&[0, 1]), Some(Rhythm::Day));
        assert_eq!(rhythm_of(&[4, 7]), Some(Rhythm::Day), "a Friday and the Monday after it");
        assert_eq!(rhythm_of(&[0, 1, 2, 3, 4, 7, 8]), Some(Rhythm::Day), "two weekdays came back, and five did not");
        assert_eq!(rhythm_of(&[0, 1, 2, 3, 4, 7, 8, 9, 10, 11]), Some(Rhythm::Day));
        assert_eq!(rhythm_of(&[0, 1, 3, 9, 10, 14]), Some(Rhythm::Day), "with days that were not recorded");
    }

    #[test]
    fn the_same_weekdays_a_week_later_are_a_weekly() {
        assert_eq!(rhythm_of(&[0, 7]), weekly(&[0]));
        assert_eq!(rhythm_of(&[1, 3, 8, 10]), weekly(&[1, 3]), "Tuesdays and Thursdays");
        assert_eq!(rhythm_of(&[0, 7, 14, 22, 28]), weekly(&[0]), "one that was moved to a Tuesday changes nothing");
        assert_eq!(rhythm_of(&[1, 2, 8, 9]), weekly(&[1, 2]), "days in a row do not make it a daily");
    }

    #[test]
    fn what_shows_no_rhythm_is_said_to_have_none() {
        assert_eq!(rhythm_of(&[0, 2]), Some(Rhythm::Unknown));
        assert_eq!(rhythm_of(&[0, 14, 28]), Some(Rhythm::Unknown), "every other week");
        for weekend in [[5, 6], [4, 5], [6, 7]] {
            assert_eq!(rhythm_of(&weekend), Some(Rhythm::Unknown), "{weekend:?}: that is not every working day");
        }
    }

    #[test]
    fn an_old_rhythm_gives_way_to_the_new_one() {
        assert_eq!(rhythm_of(&[0, 1, 2, 3, 4, 7, 8, 80, 87]), weekly(&[3]), "it was a daily, and is on Thursdays");
    }

    #[test]
    fn a_series_has_its_last_name_and_its_usual_time() {
        let days =
            [held(0, "9:31", "Daily"), held(1, "9:28", "Daily do time"), held(2, "9:36", ""), held(3, "15:00", "")];
        let series = find(days.to_vec()).pop().unwrap();
        assert_eq!((series.title.as_str(), series.minute, series.days), ("Daily do time", Some(9 * 60 + 30), 4));
        assert_eq!(series.last, days[3].at);
        let loose = find(vec![held(0, "9:00", ""), held(1, "11:00", ""), held(2, "15:00", "")]);
        assert_eq!(loose[0].minute, None, "a room used at any time has no usual one");
    }

    #[test]
    fn a_meeting_that_moves_shows_its_new_time_within_the_week() {
        let minute = |moved: i64| {
            let old = (0..90).map(|day| held(day, "9:30", "Daily"));
            find(old.chain((90..90 + moved).map(|day| held(day, "15:00", "Daily"))).collect())[0].minute
        };
        assert_eq!([minute(2), minute(3), minute(4)], [Some(9 * 60 + 30), None, Some(15 * 60)]);
    }

    #[test]
    fn the_latest_series_comes_first() {
        let other =
            |day| Occurrence { code: MeetingCode::parse("bbb-bbbb-bbb").unwrap(), ..held(day, "14:00", "Weekly") };
        let found = find(vec![other(8), held(0, "9:30", ""), held(1, "9:30", ""), other(1)]);
        assert_eq!(found.iter().map(|s| s.code.as_str()).collect::<Vec<_>>(), ["bbb-bbbb-bbb", "aaa-aaaa-aaa"]);
    }
}
