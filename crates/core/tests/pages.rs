//! The accounts' pages under a hand that presses anything, for hours, against a browser made of a few rules. What is
//! pressed comes out of a number, so a walk that goes wrong goes wrong again.

use std::collections::{BTreeMap, BTreeSet};

use recorder_core::domain::account::AccountId;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::pages::{Act, End, Landed, Page, Pages, Place};

const S: i64 = 1000;
const IDS: [AccountId; 3] = [AccountId(1), AccountId(2), AccountId(3)];
/// How long the recorder waits for who left a call to come back, and then for the last pieces.
const STILL_BUSY: i64 = 30 * S;

/// What a page says of itself.
#[derive(Debug, Clone, Default)]
struct Shows {
    code: Option<MeetingCode>,
    /// The user is in its call.
    in_call: bool,
    /// They were, and are not any more.
    left: bool,
    /// Until then Meet looks for a connection that broke, and says that nobody is in the call.
    broken_until: i64,
}

#[derive(Debug)]
struct Open {
    going_to: Place,
    /// It has come there. Until then the page before it speaks.
    came: bool,
    /// There is no network, and it never comes. The page before it, and its call, stay.
    stuck: bool,
    /// It is at the sign-in, and says nothing.
    outside: bool,
    shows: Shows,
}

#[derive(Default)]
struct Walk {
    seed: u64,
    now: i64,
    pages: Pages,
    open: BTreeMap<AccountId, Open>,
    /// Those whose first page the app opened by itself.
    read: BTreeSet<AccountId>,
    /// When the recorder last heard that the user is in the call.
    in_call_at: i64,
    trace: Vec<String>,
}

impl Walk {
    fn any(&mut self, of: u64) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed % of
    }

    fn once_in(&mut self, times: u64) -> bool {
        self.any(times) == 0
    }

    fn check(&self, right: bool, what: &str) {
        let last = &self.trace[self.trace.len().saturating_sub(30)..];
        assert!(right, "{what} at {} s:\n{}", self.now / S, last.join("\n"));
    }

    /// Does what the rules say. Only the user's own hand may take them out of a call.
    fn does(&mut self, acts: Vec<Act>, by_hand: bool) {
        for act in acts {
            self.trace.push(format!("{} s, by hand: {by_hand}: {act:?}", self.now / S));
            // A page that was sent elsewhere has left its call already.
            let still = |page: &Open| (page.came || page.stuck) && page.shows.in_call;
            let is_in_call = |id: &AccountId| self.open.get(id).is_some_and(still);
            match act {
                Act::Open(id, place) => {
                    self.check(by_hand || !is_in_call(&id), "a call was left for another page");
                    if !by_hand && place == Place::Home {
                        self.read.insert(id);
                    }
                    let shows = self.open.remove(&id).map(|page| page.shows).unwrap_or_default();
                    let stuck = self.once_in(8);
                    self.open.insert(id, Open { going_to: place, came: false, stuck, outside: false, shows });
                }
                Act::Close(id) => {
                    self.check(by_hand || !is_in_call(&id), "a call was hung up");
                    self.open.remove(&id);
                }
                Act::Ended(id, End::Nameless) => {
                    let acts = self.pages.signed_in(id, None, self.now);
                    self.does(acts, true);
                }
                Act::Ended(_, End::SignedOut) | Act::Show(_) | Act::SignIn(_) | Act::EndSignIn(_) => {}
            }
        }
        let stage = self.pages.stage().map(|(id, _)| id);
        self.check(stage.is_none_or(|id| self.open.contains_key(&id)), "the call's tab waits for no page at all");
        let others = self.open.keys().filter(|id| Some(**id) != stage).count();
        self.check(others <= 1, "two pages are read at once, or one was forgotten open");
    }

    /// Something the user does, now and then.
    fn hand(&mut self) {
        let id = IDS[self.any(3) as usize];
        let acts = match self.any(400) {
            0..4 => {
                let code = ["abc-defg-hij", "xyz-abcd-efg"][self.any(2) as usize];
                let place = match self.any(4) {
                    0 => Place::Home,
                    1 => Place::Card("d_1".into()),
                    2 => Place::NewCall,
                    _ => Place::Call(MeetingCode::parse(code).unwrap()),
                };
                self.pages.open(id, place, self.now)
            }
            4..10 => return self.pages.look(true, self.now),
            10..20 => return self.pages.look(false, self.now),
            20..23 => return self.pages.want(IDS),
            23..25 => self.pages.sign_in(id),
            25..27 => return self.pages.sign_in_closed(id, self.now),
            27..29 => self.pages.signed_in(id, None, self.now),
            29..32 => {
                // Leaves the call, and sometimes goes on to the first page from there.
                let to_the_first_page = self.once_in(2);
                for shows in self.open.values_mut().map(|page| &mut page.shows).filter(|shows| shows.in_call) {
                    (shows.in_call, shows.left) = (false, true);
                    shows.code.take_if(|_| to_the_first_page);
                }
                return;
            }
            32..36 => {
                // The next one breaks once the one before is back.
                let (now, long) = (self.now, self.any(280) as i64 * S);
                let whole = self.open.values_mut().map(|page| &mut page.shows).filter(|shows| shows.broken_until < now);
                whole.for_each(|shows| shows.broken_until = now + long);
                return;
            }
            _ => return,
        };
        self.does(acts, true);
    }

    /// A page loads, or its user goes on with it, and then it says where it is.
    fn page(&mut self, id: AccountId, quiet: bool) {
        let [loads, joins, asks] = [self.once_in(3), !quiet && self.once_in(5), !quiet && self.once_in(12)];
        let Some(page) = self.open.get_mut(&id) else { return };
        let its_code = match &page.going_to {
            Place::Home | Place::Card(_) => None,
            Place::Call(code) => Some(code.clone()),
            Place::NewCall => MeetingCode::parse("new-call-one"),
        };
        if !page.came && !page.stuck && loads {
            (page.came, page.outside) = (true, asks);
            page.shows = Shows { code: its_code, ..Shows::default() };
            self.pages.came(id);
            let landed = if asks { Landed::Outside } else { Landed::AtService };
            self.pages.landed(Page::Own(id), landed, self.now);
        } else if page.came && !page.outside && joins {
            match page.going_to {
                Place::Card(_) if page.shows.code.is_none() => {
                    page.going_to = Place::Call(MeetingCode::parse("abc-defg-hij").unwrap());
                    page.came = false;
                }
                // Nobody enters without a connection.
                _ => page.shows.in_call |= page.shows.code.is_some() && self.now >= page.shows.broken_until,
            }
        }
        if page.outside {
            return;
        }
        let in_call = page.shows.in_call && self.now >= page.shows.broken_until;
        let (code, came) = (page.shows.code.clone(), page.came);
        let acts = self.pages.stands(id, code.as_ref(), in_call, self.now);
        self.does(acts, false);
        if in_call && self.pages.calling() == Some(id) {
            self.in_call_at = self.now;
        }
        if came && code.is_none() && self.once_in(2) {
            self.pages.heard(id, self.now);
        }
    }

    fn second(&mut self, quiet: bool) {
        self.now += S;
        if !quiet {
            self.hand();
        }
        for id in IDS {
            self.page(id, quiet);
        }
        let busy = self.now - self.in_call_at < STILL_BUSY;
        let acts = self.pages.tick(&IDS, busy, self.now);
        self.does(acts, false);
    }
}

#[test]
fn whatever_the_user_does_no_call_is_hung_up_and_no_page_is_forgotten() {
    let mut calls = 0;
    for walk in 1..=120 {
        let mut walk = Walk { seed: walk, in_call_at: -STILL_BUSY, ..Walk::default() };
        for _ in 0..3000 {
            walk.second(false);
            calls += i64::from(walk.open.values().any(|page| page.shows.in_call));
        }
        // Then they leave the call, or give up the one they never entered, and leave the app alone.
        for shows in walk.open.values_mut().map(|page| &mut page.shows).filter(|shows| shows.in_call) {
            (shows.in_call, shows.left) = (false, true);
        }
        if walk.pages.stage().is_some_and(|(id, _)| !walk.open[&id].came || !walk.open[&id].shows.left) {
            let acts = walk.pages.open(IDS[0], Place::Home, walk.now);
            walk.does(acts, true);
        }
        IDS.into_iter().for_each(|id| walk.pages.sign_in_closed(id, walk.now));
        walk.pages.look(false, walk.now);
        walk.read.clear();
        let mut free = 0;
        for _ in 0..1300 {
            walk.second(true);
            free += usize::from(walk.open.is_empty());
        }
        walk.check(walk.read.len() == IDS.len(), "somebody was not read");
        walk.check(free > 600, "a page was left open");
    }
    assert!(calls > 60_000, "the walks went through few calls: {calls} s");
}
