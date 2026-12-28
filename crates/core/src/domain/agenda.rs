//! The meetings of every account in one list. One that two accounts have is there once.

use serde::Serialize;

use super::account::AccountId;
use super::schedule::ScheduledMeeting;

/// The way into a meeting for one account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Way {
    pub account: AccountId,
    /// What opens it on that account's page, when only the page knows the meeting's code.
    pub card: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SharedMeeting {
    #[serde(flatten)]
    pub meeting: ScheduledMeeting,
    pub ways: Vec<Way>,
}

impl SharedMeeting {
    /// A calendar gives the copies of one event the same card and the same code, whoever was invited. Where neither is
    /// known of both, it is the title and the hours that say so, and the hours alone when one of them has no title: Meet's
    /// page has words of its own for that.
    fn is(&self, other: &ScheduledMeeting) -> bool {
        let one = &self.meeting;
        let by_code = one.code.as_ref().zip(other.code.as_ref()).map(|(a, b)| a == b);
        let by_card = || {
            let mut cards = self.ways.iter().filter_map(|way| way.card.as_ref()).peekable();
            other.card.as_ref().filter(|_| cards.peek().is_some()).map(|card| cards.any(|one| one == card))
        };
        let titles = one.title == other.title || one.title.is_empty() || other.title.is_empty();
        let by_name = || titles && one.end == other.end;
        one.start == other.start && by_code.or_else(by_card).unwrap_or_else(by_name)
    }

    fn has_a_way_for(&self, account: AccountId) -> bool {
        self.ways.iter().any(|way| way.account == account)
    }
}

/// The meetings of every account, in the order they start. The account that comes first gives a meeting its name.
pub fn together<'a>(accounts: impl IntoIterator<Item = (AccountId, &'a [ScheduledMeeting])>) -> Vec<SharedMeeting> {
    let mut all: Vec<SharedMeeting> = Vec::new();
    for (account, meetings) in accounts {
        for meeting in meetings {
            let way = Way { account, card: meeting.card.clone() };
            match all.iter_mut().find(|shared| shared.is(meeting) && !shared.has_a_way_for(account)) {
                Some(shared) => {
                    shared.meeting.code = shared.meeting.code.take().or_else(|| meeting.code.clone());
                    shared.ways.push(way);
                }
                // The card is of the way, and not of the meeting.
                None => all.push(SharedMeeting {
                    meeting: ScheduledMeeting { card: None, ..meeting.clone() },
                    ways: vec![way],
                }),
            }
        }
    }
    all.sort_by_key(|shared| shared.meeting.start);
    all
}

/// The meetings that a calendar gave, each with the ways into it that the accounts have, and beside them what only the
/// accounts have.
pub fn beside(calendar: Vec<ScheduledMeeting>, mut of_the_accounts: Vec<SharedMeeting>) -> [Vec<SharedMeeting>; 2] {
    let mut ways = |meeting: &ScheduledMeeting| {
        let same = of_the_accounts.iter().position(|shared| shared.is(meeting));
        same.map_or_else(Vec::new, |at| of_the_accounts.remove(at).ways)
    };
    let of_it = calendar.into_iter().map(|meeting| SharedMeeting { ways: ways(&meeting), meeting }).collect();
    [of_it, of_the_accounts]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::meeting::MeetingCode;

    const HOME: AccountId = AccountId(1);
    const WORK: AccountId = AccountId(2);

    fn meeting(title: &str, start: i64, code: &str, card: &str) -> ScheduledMeeting {
        ScheduledMeeting {
            title: title.into(),
            start,
            end: start + 100,
            code: MeetingCode::parse(code),
            people: vec![],
            card: (!card.is_empty()).then(|| card.into()),
        }
    }

    fn titles(shared: &[SharedMeeting]) -> Vec<(&str, Vec<u32>)> {
        let ways = |s: &SharedMeeting| s.ways.iter().map(|way| way.account.0).collect();
        shared.iter().map(|s| (s.meeting.title.as_str(), ways(s))).collect()
    }

    #[test]
    fn two_accounts_make_one_day() {
        let home = [meeting("Dentist", 300, "", "d_1"), meeting("Choir", 900, "", "c_1")];
        let work = [meeting("Daily", 100, "aaa-aaaa-aaa", ""), meeting("Weekly", 500, "", "w_1")];
        let day = together([(HOME, &home[..]), (WORK, &work[..])]);
        assert_eq!(titles(&day), [("Daily", vec![2]), ("Dentist", vec![1]), ("Weekly", vec![2]), ("Choir", vec![1])]);
    }

    #[test]
    fn a_meeting_of_both_is_there_once_with_the_way_in_of_each() {
        let one = |home: ScheduledMeeting, work: ScheduledMeeting| {
            let day = together([(HOME, &[home][..]), (WORK, &[work][..])]);
            day.iter().map(|shared| shared.ways.len()).collect::<Vec<_>>()
        };
        let by_code = one(meeting("Daily", 0, "aaa-aaaa-aaa", ""), meeting("Daily (you)", 0, "aaa-aaaa-aaa", ""));
        let by_card = one(meeting("Daily", 0, "", "d_1"), meeting("Busy", 0, "", "d_1"));
        let by_its_name = one(meeting("Daily", 0, "", "d_1"), meeting("Daily", 0, "aaa-aaaa-aaa", ""));
        let the_other_way_round = one(meeting("Daily", 0, "aaa-aaaa-aaa", ""), meeting("Daily", 0, "", "d_1"));
        assert_eq!([by_code, by_card, by_its_name, the_other_way_round], [[2], [2], [2], [2]]);
        let untitled = one(meeting("", 0, "aaa-aaaa-aaa", ""), meeting("(No title)", 0, "", "d_1"));
        assert_eq!(untitled, [2]);
        // The next one of a series, and another meeting under the same name.
        assert_eq!(one(meeting("Daily", 0, "aaa-aaaa-aaa", ""), meeting("Daily", 60, "aaa-aaaa-aaa", "")), [1, 1]);
        assert_eq!(one(meeting("1:1", 0, "aaa-aaaa-aaa", ""), meeting("1:1", 0, "bbb-bbbb-bbb", "")), [1, 1]);
        assert_eq!(one(meeting("1:1", 0, "", "a_1"), meeting("Lunch", 0, "", "b_1")), [1, 1]);
        // Another one that has only the name and the hour in common.
        assert_eq!(one(meeting("Daily", 0, "", "d_1"), meeting("Daily", 0, "", "e_9")), [1, 1]);
        let longer = ScheduledMeeting { end: 900, ..meeting("1:1", 0, "bbb-bbbb-bbb", "") };
        assert_eq!(one(meeting("1:1", 0, "", "a_1"), longer), [1, 1]);
        assert_eq!(
            one(meeting("1:1", 0, "aaa-aaaa-aaa", ""), meeting("Lunch", 0, "", "")),
            [1, 1],
            "neither has a card"
        );
    }

    #[test]
    fn a_code_that_one_account_knows_is_the_meetings() {
        let (home, work) = ([meeting("Daily", 0, "", "d_1")], [meeting("Daily", 0, "aaa-aaaa-aaa", "")]);
        let day = together([(HOME, &home[..]), (WORK, &work[..])]);
        assert_eq!(day[0].meeting.code, MeetingCode::parse("aaa-aaaa-aaa"));
        assert_eq!(day[0].ways[0].card.as_deref(), Some("d_1"));
        // Two of one account at the same hour, under the same name, are two.
        let twice = [meeting("1:1", 0, "", ""), meeting("1:1", 0, "", "")];
        assert_eq!(together([(HOME, &twice[..])]).len(), 2);
    }

    #[test]
    fn a_calendars_meeting_has_the_ways_of_the_accounts() {
        let (home, work) =
            ([meeting("Daily", 0, "", "d_1")], [meeting("Daily", 0, "", "d_1"), meeting("Lunch", 50, "", "l_1")]);
        let day = together([(HOME, &home[..]), (WORK, &work[..])]);
        let [of_it, others] = beside(vec![meeting("Daily", 0, "aaa-aaaa-aaa", ""), meeting("Gym", 50, "", "")], day);
        assert_eq!(titles(&of_it), [("Daily", vec![1, 2]), ("Gym", vec![])]);
        assert_eq!(of_it[0].meeting.code, MeetingCode::parse("aaa-aaaa-aaa"));
        assert_eq!(titles(&others), [("Lunch", vec![2])], "and what the calendar does not have is not lost");
    }
}
