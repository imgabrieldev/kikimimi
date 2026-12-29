//! What the accounts' pages are for at each moment. One at a time is read, where nobody sees it, and never during a call:
//! the call and its recording come first. The page of a call is in the call's tab for as long as it is of one.

use std::collections::{BTreeMap, BTreeSet};

use super::account::AccountId;
use super::meeting::MeetingCode;
use super::EpochMs;

/// How old what is known of an account's day may get.
const READ_EVERY_MS: i64 = 10 * 60_000;
/// How long after a question without an answer it is asked again, and twice as long each time after that. When a computer
/// wakes up, its network comes a moment later than the first question.
const AGAIN_MS: i64 = 60_000;
/// The page draws its meetings one after the other. When it has said nothing new for this long, that was all.
const SETTLES_MS: i64 = 3_000;
/// A page that said nothing of its meetings by then is not going to.
const TOO_LONG_MS: i64 = 45_000;
/// A session is renewed by passing through the sign-in's address. Whoever has to sign in stays there.
const ASKS_MS: i64 = 4_000;
/// The same with the user in front of it, who may already be typing there.
const ASKS_IN_SIGHT_MS: i64 = 2_000;
/// How long a meeting may take to open before the user sees its page as it is, and the reason with it.
const PATIENCE_MS: i64 = 8_000;
/// After this, a page that still has no call is one the user gave up on when they look elsewhere.
const ARRIVES_MS: i64 = 20_000;
/// How long a page may say that the user is not in its call any more before it is closed behind the other tabs. Meet says so
/// too while it looks for a connection that broke, and to close it then is to hang up. Somebody may also be back at the door.
const LEFT_MS: i64 = 5 * 60_000;
/// When somebody who is said to have left has, for whoever wants to close the app after the call.
const OVER_MS: i64 = 60_000;
/// How long the page of who has just signed in gets to say who that is.
const NAMES_MS: i64 = 8_000;

/// Which page of an account it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// The one that is read out of sight, or is in the call's tab.
    Own(AccountId),
    /// The window where somebody signs in.
    SignIn(AccountId),
}

/// Where a page is opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// The service's own first page, which has the day's meetings.
    Home,
    Call(MeetingCode),
    /// A meeting whose code only the first page knows, by its card there.
    Card(String),
    /// A call that is made by opening it.
    NewCall,
}

/// Where a page is, once it has loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landed {
    AtService,
    /// The sign-in, or whatever else the service shows to who has no session.
    Outside,
}

/// How a visit to an account ended, when that changes the account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    SignedOut,
    /// Somebody signed in, and the page does not say who.
    Nameless,
}

/// What has to be done, in this order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    Open(AccountId, Place),
    Close(AccountId),
    /// Whose page is in the call's tab. Without one, the app's own screen is there.
    Show(Option<AccountId>),
    SignIn(AccountId),
    EndSignIn(AccountId),
    Ended(AccountId, End),
}

#[derive(Debug, Clone)]
struct Reading {
    id: AccountId,
    since: EpochMs,
    /// When it last said something new of its meetings.
    heard: Option<EpochMs>,
    /// Since when it is at the sign-in.
    outside: Option<EpochMs>,
}

/// Where the user is with the call of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    NotYet,
    InIt,
    /// Since when the page says that they are not in it any more, or since they looked elsewhere after that.
    Left(EpochMs),
}

/// The page of a call that was asked for.
#[derive(Debug, Clone)]
struct Stage {
    id: AccountId,
    place: Place,
    since: EpochMs,
    /// The call its page is of: before it, in it or just after it.
    code: Option<MeetingCode>,
    part: Part,
    /// A page has come that said nothing yet. What the one before it said of the user was of that one.
    anew: bool,
    shown: bool,
    outside: Option<EpochMs>,
}

impl Stage {
    fn arrived(id: AccountId, code: MeetingCode, in_call: bool, now: EpochMs) -> Self {
        let place = Place::Call(code.clone());
        let part = if in_call { Part::InIt } else { Part::NotYet };
        Self { id, place, since: now, code: Some(code), part, anew: false, shown: true, outside: None }
    }

    /// Whether the user is in the very call that this opens.
    fn is_in(&self, place: &Place) -> bool {
        let same = match place {
            Place::Call(code) => self.code.as_ref() == Some(code),
            Place::Card(_) => self.place == *place,
            Place::Home | Place::NewCall => false,
        };
        same && self.part == Part::InIt
    }

    /// Whether its call may still open. Then the computer is left to it.
    fn is_on_its_way(&self, now: EpochMs) -> bool {
        self.code.is_none() && self.place != Place::Home && now - self.since < ARRIVES_MS
    }

    /// Whether a call may come of it, or is not surely over. `away` is since when the user looks at another tab.
    fn is_of_a_call(&self, away: Option<EpochMs>, now: EpochMs) -> bool {
        match (&self.code, self.part) {
            // From the service's own page they go to a call by themselves.
            (None, _) if self.place == Place::Home => away.is_none() && now - self.since < LEFT_MS,
            (None, _) => self.is_on_its_way(now),
            (Some(_), Part::Left(at)) => now - at < OVER_MS,
            // Nobody was there yet, and the user joined from a phone or not at all.
            (Some(_), Part::NotYet) => !lasts(away, LEFT_MS, now),
            (Some(_), Part::InIt) => true,
        }
    }

    /// Whether it has nothing more for somebody who looks elsewhere.
    fn is_over(&self, busy: bool, now: EpochMs) -> bool {
        match (&self.code, self.part) {
            (None, _) => !busy && !self.is_on_its_way(now),
            (Some(_), Part::Left(at)) => !busy && now - at >= LEFT_MS,
            (Some(_), _) => false,
        }
    }
}

#[derive(Debug, Clone)]
struct SigningIn {
    id: AccountId,
    /// Since when it is at the service, which is where a sign-in ends.
    there: Option<EpochMs>,
}

#[derive(Debug, Clone, Default)]
pub struct Pages {
    reading: Option<Reading>,
    stage: Option<Stage>,
    signing_in: Option<SigningIn>,
    /// Whose page the recorder listens to. It stays after the call, for the last pieces.
    calling: Option<AccountId>,
    /// Those whose page has come to where it was last sent. Until then the one before it still speaks, of another place.
    there: BTreeSet<AccountId>,
    /// When the last reading of each began, whatever came of it.
    last: BTreeMap<AccountId, EpochMs>,
    /// How many times in a row each gave no answer. That is no free day.
    unanswered: BTreeMap<AccountId, u32>,
    wanted: BTreeSet<AccountId>,
    /// The call that waits for a sign-in, and since when nobody does anything for it.
    pending: Option<(AccountId, Place, EpochMs)>,
    /// Since when the user looks at another tab than the call's.
    away: Option<EpochMs>,
    /// A call was on, or its recording still got its last pieces, a second ago.
    busy: bool,
}

impl Pages {
    /// The account on whose page the call is, or was last.
    pub fn calling(&self) -> Option<AccountId> {
        self.calling
    }

    /// Whether it is being read, or is about to be.
    pub fn is_reading(&self, id: AccountId) -> bool {
        let is_read = self.reading.as_ref().is_some_and(|reading| reading.id == id);
        is_read || (self.wanted.contains(&id) && !self.is_waiting(id))
    }

    /// Whether it is to be read, and a call is in the way: any that is on, or one that its own page is of.
    pub fn is_waiting(&self, id: AccountId) -> bool {
        self.wanted.contains(&id) && (self.busy || self.is_on_stage(id))
    }

    /// Whether it gave no answer the last time.
    pub fn is_silent(&self, id: AccountId) -> bool {
        self.unanswered.contains_key(&id)
    }

    fn is_on_stage(&self, id: AccountId) -> bool {
        self.stage.as_ref().is_some_and(|stage| stage.id == id)
    }

    /// The account whose call is open or on its way, and whether its page is in sight.
    pub fn stage(&self) -> Option<(AccountId, bool)> {
        self.stage.as_ref().map(|stage| (stage.id, stage.shown))
    }

    /// Whether the user is in the call whose page is open.
    pub fn is_in_call(&self) -> bool {
        self.stage.as_ref().is_some_and(|stage| stage.part == Part::InIt)
    }

    pub fn signing_in(&self) -> Option<AccountId> {
        self.signing_in.as_ref().map(|window| window.id)
    }

    /// Whether a call is open or may be in a moment, also one that waits for somebody to sign in.
    pub fn has_a_call_coming(&self, now: EpochMs) -> bool {
        let is_of_a_call = |stage: &Stage| stage.is_of_a_call(self.away, now);
        let is_waited_for = |(_, _, since): &(AccountId, Place, EpochMs)| now - since < LEFT_MS;
        self.signing_in.is_some()
            || self.pending.as_ref().is_some_and(is_waited_for)
            || self.stage.as_ref().is_some_and(is_of_a_call)
    }

    /// The account that has to sign in before its call can open.
    pub fn pending(&self) -> Option<AccountId> {
        self.pending.as_ref().map(|(id, ..)| *id)
    }

    /// Reads these as soon as it can.
    pub fn want(&mut self, ids: impl IntoIterator<Item = AccountId>) {
        self.wanted.extend(ids);
    }

    fn send(&mut self, id: AccountId, place: Place) -> Act {
        self.there.remove(&id);
        Act::Open(id, place)
    }

    fn close(&mut self, id: AccountId) -> Act {
        self.there.remove(&id);
        Act::Close(id)
    }

    /// Takes whoever is being read out of its turn, and keeps that turn for later.
    fn put_off_reading(&mut self) -> Option<AccountId> {
        let id = self.reading.take()?.id;
        self.wanted.insert(id);
        Some(id)
    }

    /// Opens a call, or the service's own page, in the call's tab, which the user goes to with it.
    pub fn open(&mut self, id: AccountId, place: Place, now: EpochMs) -> Vec<Act> {
        (self.pending, self.away) = (None, None);
        // To load the page of the call that the user is in is to hang up.
        if let Some(stage) = self.stage.as_ref().filter(|stage| stage.is_in(&place)) {
            return vec![Act::Show(Some(stage.id))];
        }
        let mut acts = Vec::new();
        if let Some(other) = self.put_off_reading().filter(|read| *read != id) {
            acts.push(self.close(other));
        }
        if let Some(stage) = self.stage.take().filter(|stage| stage.id != id) {
            acts.extend([Act::Show(None), self.close(stage.id)]);
        }
        // By a card it goes through the first page, which is none of the user's business.
        let shown = !matches!(place, Place::Card(_));
        acts.extend([self.send(id, place.clone()), Act::Show(shown.then_some(id))]);
        self.calling = Some(id);
        let (code, part, outside) = (None, Part::NotYet, None);
        self.stage = Some(Stage { id, place, since: now, code, part, anew: false, shown, outside });
        acts
    }

    /// A page has come, and whatever was there before it is gone.
    pub fn came(&mut self, id: AccountId) {
        self.there.insert(id);
        if let Some(stage) = self.stage.as_mut().filter(|stage| stage.id == id) {
            stage.anew = true;
        }
    }

    /// Shows the window where the user signs in to this account.
    pub fn sign_in(&mut self, id: AccountId) -> Vec<Act> {
        let mut acts = Vec::new();
        if self.reading.take_if(|reading| reading.id == id).is_some() {
            acts.push(self.close(id));
        }
        if let Some(other) = self.signing_in.take().filter(|window| window.id != id) {
            acts.push(Act::EndSignIn(other.id));
        }
        self.signing_in = Some(SigningIn { id, there: None });
        acts.push(Act::SignIn(id));
        acts
    }

    /// A page has loaded.
    pub fn landed(&mut self, page: Page, landed: Landed, now: EpochMs) {
        match page {
            Page::Own(id) => {
                let reading = self.reading.as_mut().filter(|reading| reading.id == id).map(|r| &mut r.outside);
                let stage = self.stage.as_mut().filter(|stage| stage.id == id).map(|s| &mut s.outside);
                for outside in reading.into_iter().chain(stage) {
                    *outside = (landed == Landed::Outside).then(|| outside.unwrap_or(now));
                }
            }
            Page::SignIn(id) => {
                if let Some(window) = self.signing_in.as_mut().filter(|window| window.id == id) {
                    window.there = (landed == Landed::AtService).then(|| window.there.unwrap_or(now));
                }
            }
        }
    }

    /// The page says which call its address is of, if any, and whether the user is in it.
    pub fn stands(&mut self, id: AccountId, code: Option<&MeetingCode>, in_call: bool, now: EpochMs) -> Vec<Act> {
        if !self.there.contains(&id) {
            let late = self.stage.as_mut().filter(|stage| stage.id == id && now - stage.since >= PATIENCE_MS);
            let (Some(stage), Some(code)) = (late, code) else { return Vec::new() };
            // What was asked for does not come, without a network for instance, and the page there was is still there. The
            // user may be in its call.
            (stage.place, stage.code, stage.part) = (Place::Call(code.clone()), Some(code.clone()), Part::InIt);
            self.there.insert(id);
        }
        match (&mut self.stage, code) {
            (Some(stage), Some(code)) if stage.id == id => {
                // One that came in its place has the user at the door again, also when it is of the same call.
                let same = !std::mem::take(&mut stage.anew) && stage.code.as_ref() == Some(code);
                if stage.code.as_ref().is_some_and(|known| known != code) {
                    stage.place = Place::Call(code.clone());
                }
                stage.part = match stage.part {
                    _ if in_call => Part::InIt,
                    Part::InIt if same => Part::Left(now),
                    left @ Part::Left(_) if same => left,
                    _ => Part::NotYet,
                };
                stage.code = Some(code.clone());
                if !std::mem::replace(&mut stage.shown, true) {
                    return vec![Act::Show(Some(id))];
                }
            }
            // The user left the call's page. What it shows now is the day's meetings, so it is read before it goes.
            (Some(stage), None) if stage.id == id && stage.code.is_some() => {
                self.stage = None;
                let mut acts = vec![Act::Show(None)];
                if let Some(other) = self.put_off_reading() {
                    acts.push(self.close(other));
                }
                self.read(id, now);
                return acts;
            }
            // A call that nobody asked for here is still a call, and is not to be missed.
            (None, Some(code)) => {
                if self.reading.as_ref().is_some_and(|reading| reading.id == id) {
                    self.put_off_reading();
                }
                self.calling = Some(id);
                self.stage = Some(Stage::arrived(id, code.clone(), in_call, now));
                return vec![Act::Show(Some(id))];
            }
            _ => {}
        }
        Vec::new()
    }

    /// The page said something new of its meetings.
    pub fn heard(&mut self, id: AccountId, now: EpochMs) {
        if let Some(reading) = self.reading.as_mut().filter(|reading| reading.id == id) {
            reading.heard = Some(now);
        }
    }

    /// Whether the user looks at the call's tab.
    pub fn look(&mut self, at_call: bool, now: EpochMs) {
        let goes = !at_call && self.away.is_none();
        self.away = (!at_call).then(|| self.away.unwrap_or(now));
        if let Some(Part::Left(at)) = self.stage.as_mut().filter(|_| goes).map(|stage| &mut stage.part) {
            *at = now;
        }
        // Somebody who closed the sign-in and went on to something else does not wait for that call.
        if self.away.is_some() && self.signing_in.is_none() {
            self.pending = None;
        }
    }

    /// The user leaves the call for good, and nobody listens to its page any more. A call that waits for a sign-in does
    /// not open either: nobody would see it.
    pub fn hang_up(&mut self) -> Vec<Act> {
        (self.pending, self.calling) = (None, None);
        let Some(stage) = self.stage.take() else { return Vec::new() };
        vec![Act::Show(None), self.close(stage.id)]
    }

    /// Somebody signed in to this account, which may have taken the place of another number. The call that waited for it
    /// opens.
    pub fn signed_in(&mut self, id: AccountId, before: Option<AccountId>, now: EpochMs) -> Vec<Act> {
        let mut acts = Vec::new();
        if self.signing_in.take_if(|window| window.id == id).is_some() {
            acts.push(Act::EndSignIn(id));
        }
        // Its meetings are read too: at once, or after that call.
        self.wanted.insert(id);
        self.unanswered.remove(&id);
        if let Some((_, place, _)) = self.pending.take_if(|(waits, ..)| *waits == id || Some(*waits) == before) {
            acts.extend(self.open(id, place, now));
        }
        acts
    }

    /// The user closed the window of a sign-in.
    pub fn sign_in_closed(&mut self, id: AccountId, now: EpochMs) {
        if self.signing_in.take_if(|window| window.id == id).is_none() {
            return;
        }
        // The call that waited for it waits on only where the user sees that it does.
        let is_seen = self.away.is_none();
        self.pending = self.pending.take().filter(|_| is_seen).map(|(id, place, _)| (id, place, now));
    }

    /// Its page could not be opened.
    pub fn gone(&mut self, id: AccountId) -> Vec<Act> {
        if self.reading.take_if(|reading| reading.id == id).is_some() {
            self.gave_no_answer(id);
        }
        self.stage.take_if(|stage| stage.id == id).map(|_| Act::Show(None)).into_iter().collect()
    }

    /// The account is not one of ours any more. Its page goes with its session, which is not done here.
    pub fn forget(&mut self, id: AccountId) -> Vec<Act> {
        self.reading.take_if(|reading| reading.id == id);
        self.pending.take_if(|(waits, ..)| *waits == id);
        self.there.remove(&id);
        self.wanted.remove(&id);
        self.last.remove(&id);
        self.unanswered.remove(&id);
        let mut acts = Vec::new();
        if self.signing_in.take_if(|window| window.id == id).is_some() {
            acts.push(Act::EndSignIn(id));
        }
        if self.stage.take_if(|stage| stage.id == id).is_some() {
            acts.push(Act::Show(None));
        }
        acts
    }

    /// Once a second. `ids` are the accounts with a session, in the user's order. `busy` is a call that is on, or a
    /// recording that still gets its last pieces.
    pub fn tick(&mut self, ids: &[AccountId], busy: bool, now: EpochMs) -> Vec<Act> {
        self.busy = busy;
        let mut acts: Vec<_> = self.follow_sign_in(now).into_iter().collect();
        acts.extend(self.follow_stage(busy, now));
        acts.extend(self.follow_reading(busy, now));
        let on_its_way = self.stage.as_ref().is_some_and(|stage| stage.is_on_its_way(now));
        if self.reading.is_none() && !busy && !on_its_way {
            if let Some(id) = self.due(ids, now) {
                self.read(id, now);
                acts.push(self.send(id, Place::Home));
            }
        }
        acts
    }

    fn read(&mut self, id: AccountId, now: EpochMs) {
        self.wanted.remove(&id);
        self.last.insert(id, now);
        self.reading = Some(Reading { id, since: now, heard: None, outside: None });
    }

    fn gave_no_answer(&mut self, id: AccountId) {
        *self.unanswered.entry(id).or_default() += 1;
    }

    fn follow_sign_in(&self, now: EpochMs) -> Option<Act> {
        let window = self.signing_in.as_ref().filter(|window| lasts(window.there, NAMES_MS, now))?;
        Some(Act::Ended(window.id, End::Nameless))
    }

    fn follow_stage(&mut self, busy: bool, now: EpochMs) -> Vec<Act> {
        let Some(stage) = &mut self.stage else { return Vec::new() };
        let id = stage.id;
        if lasts(stage.outside, ASKS_IN_SIGHT_MS, now) {
            // Whoever had left that call does not wait for it.
            let waits = !matches!(stage.part, Part::Left(_));
            let place = stage.code.take().map_or_else(|| stage.place.clone(), Place::Call);
            self.stage = None;
            let mut acts = vec![Act::Show(None), self.close(id), Act::Ended(id, End::SignedOut)];
            if waits {
                self.pending = Some((id, place, now));
                acts.extend(self.sign_in(id));
            }
            return acts;
        }
        if self.away.is_some() && stage.is_over(busy, now) {
            self.stage = None;
            return vec![Act::Show(None), self.close(id)];
        }
        if !stage.shown && now - stage.since >= PATIENCE_MS {
            stage.shown = true;
            return vec![Act::Show(Some(id))];
        }
        Vec::new()
    }

    fn follow_reading(&mut self, busy: bool, now: EpochMs) -> Vec<Act> {
        let Some(reading) = &mut self.reading else { return Vec::new() };
        let id = reading.id;
        if busy && self.calling == Some(id) {
            // It is the page of the call that has just ended, and its last pieces are on their way.
            reading.since = now;
            self.last.insert(id, now);
            return Vec::new();
        }
        if busy {
            self.put_off_reading();
            return vec![self.close(id)];
        }
        let signed_out = lasts(reading.outside, ASKS_MS, now);
        if signed_out || lasts(reading.heard, SETTLES_MS, now) {
            self.unanswered.remove(&id);
        } else if now - reading.since >= TOO_LONG_MS {
            self.gave_no_answer(id);
        } else {
            return Vec::new();
        }
        self.reading = None;
        let end = signed_out.then_some(Act::Ended(id, End::SignedOut));
        std::iter::once(self.close(id)).chain(end).collect()
    }

    /// The next to read: one that was asked for, or the one that waits the longest.
    fn due(&self, ids: &[AccountId], now: EpochMs) -> Option<AccountId> {
        let free = |id: &AccountId| !self.is_on_stage(*id) && self.signing_in() != Some(*id);
        let since = |id: &AccountId| self.last.get(id).copied();
        let every = |id: &AccountId| {
            self.unanswered.get(id).map_or(READ_EVERY_MS, |times| READ_EVERY_MS.min(AGAIN_MS << (times - 1).min(4)))
        };
        // A clock that was set back makes nobody wait for it to catch up.
        let old = |id: &AccountId| since(id).is_none_or(|at| now - at >= every(id) || at > now);
        let asked = self.wanted.iter().copied().find(free);
        asked.or_else(|| ids.iter().copied().filter(|id| free(id) && old(id)).min_by_key(since))
    }
}

/// Whether something that began then has gone on for so long.
fn lasts(since: Option<EpochMs>, long: i64, now: EpochMs) -> bool {
    since.is_some_and(|at| now - at >= long)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANA: AccountId = AccountId(1);
    const WORK: AccountId = AccountId(2);
    const BOTH: [AccountId; 2] = [ANA, WORK];
    const S: i64 = 1000;

    fn code() -> MeetingCode {
        MeetingCode::parse("abc-defg-hij").unwrap()
    }

    fn other() -> MeetingCode {
        MeetingCode::parse("xyz-abcd-efg").unwrap()
    }

    fn call() -> Place {
        Place::Call(code())
    }

    /// Every second from `from` until `to`, and what had to be done meanwhile.
    fn run(pages: &mut Pages, busy: bool, from: i64, to: i64) -> Vec<Act> {
        (from..to).flat_map(|second| pages.tick(&BOTH, busy, second * S)).collect()
    }

    /// A page that was asked for, and has come.
    fn open(pages: &mut Pages, id: AccountId, place: Place, at: i64) -> Vec<Act> {
        let acts = pages.open(id, place, at);
        pages.came(id);
        acts
    }

    /// Both read a moment ago, so that nothing is due.
    fn read_both() -> Pages {
        let mut pages = Pages::default();
        for (n, id) in BOTH.into_iter().enumerate() {
            pages.last.insert(id, -(n as i64));
        }
        pages
    }

    #[test]
    fn accounts_are_read_one_after_the_other_and_again_when_that_gets_old() {
        let mut pages = Pages::default();
        assert_eq!(pages.tick(&BOTH, false, 0), [Act::Open(ANA, Place::Home)]);
        pages.heard(ANA, 2 * S);
        pages.heard(ANA, 4 * S);
        assert_eq!(run(&mut pages, false, 1, 7), []);
        assert_eq!(pages.tick(&BOTH, false, 7 * S), [Act::Close(ANA), Act::Open(WORK, Place::Home)]);
        // What the first one still says does not end the reading of the second.
        pages.heard(ANA, 8 * S);
        assert_eq!(run(&mut pages, false, 8, 20), []);
        pages.heard(WORK, 20 * S);
        assert_eq!(run(&mut pages, false, 20, 30), [Act::Close(WORK)]);
        assert_eq!(run(&mut pages, false, 30, 600), []);
        assert_eq!(pages.tick(&BOTH, false, 600 * S), [Act::Open(ANA, Place::Home)]);
        // It is the turn of whoever waits the longest, and not of the first in the list.
        assert_eq!(read_both().tick(&BOTH, false, 600 * S), [Act::Open(WORK, Place::Home)]);
    }

    #[test]
    fn whoever_is_asked_for_goes_first() {
        let mut pages = read_both();
        pages.want([WORK]);
        assert!(pages.is_reading(WORK) && !pages.is_reading(ANA));
        assert_eq!(pages.tick(&BOTH, false, S), [Act::Open(WORK, Place::Home)]);
        assert!(pages.is_reading(WORK));
        pages.heard(WORK, S);
        assert_eq!(run(&mut pages, false, 2, 60), [Act::Close(WORK)], "and once");
        assert!(!pages.is_reading(WORK));
        // An account whose session ended is not among the ids, and is read when somebody asks.
        pages.want([AccountId(3)]);
        assert_eq!(pages.tick(&BOTH, false, 60 * S), [Act::Open(AccountId(3), Place::Home)]);
    }

    #[test]
    fn a_page_that_says_nothing_or_asks_for_a_sign_in_ends_its_turn() {
        let mut pages = Pages::default();
        pages.tick(&[ANA], false, 0);
        assert_eq!((1..45).flat_map(|s| pages.tick(&[ANA], false, s * S)).collect::<Vec<_>>(), []);
        assert!(!pages.is_silent(ANA));
        assert_eq!(pages.tick(&[ANA], false, 45 * S), [Act::Close(ANA)]);
        assert!(pages.is_silent(ANA));

        pages.tick(&[WORK], false, 50 * S);
        // The session is renewed on the way.
        pages.landed(Page::Own(WORK), Landed::Outside, 51 * S);
        pages.landed(Page::Own(WORK), Landed::AtService, 53 * S);
        assert_eq!((51..60).flat_map(|s| pages.tick(&[WORK], false, s * S)).collect::<Vec<_>>(), []);
        // One page of the sign-in after the other.
        pages.landed(Page::Own(WORK), Landed::Outside, 60 * S);
        pages.landed(Page::Own(WORK), Landed::Outside, 63 * S);
        assert_eq!(pages.tick(&[WORK], false, 63 * S), []);
        assert_eq!(pages.tick(&[WORK], false, 64 * S), [Act::Close(WORK), Act::Ended(WORK, End::SignedOut)]);
    }

    #[test]
    fn a_call_opens_with_its_own_account_and_whoever_was_being_read_waits() {
        let mut pages = Pages::default();
        pages.tick(&BOTH, false, 0);
        let acts = open(&mut pages, WORK, call(), S);
        assert_eq!(acts, [Act::Close(ANA), Act::Open(WORK, call()), Act::Show(Some(WORK))]);
        assert!(pages.calling() == Some(WORK) && pages.is_reading(ANA), "its turn is still to come");
        // Nobody is read while it opens, nor during the call.
        assert_eq!(pages.tick(&BOTH, false, 2 * S), []);
        assert_eq!(pages.stands(WORK, Some(&code()), true, 3 * S), []);
        assert_eq!(run(&mut pages, true, 3, 900), []);
        assert!(pages.is_waiting(ANA) && !pages.is_reading(ANA), "nobody looks for her meetings now");
        // The user left, and the last pieces are still on their way.
        assert_eq!(pages.stands(WORK, None, false, 900 * S), [Act::Show(None)]);
        assert_eq!(run(&mut pages, true, 900, 960), []);
        assert!(pages.calling() == Some(WORK) && pages.is_reading(WORK));
        pages.heard(WORK, 957 * S);
        assert_eq!(pages.tick(&BOTH, false, 960 * S), [Act::Close(WORK), Act::Open(ANA, Place::Home)]);
    }

    #[test]
    fn the_page_a_call_was_left_for_has_all_its_time_after_the_last_pieces() {
        let mut pages = read_both();
        open(&mut pages, ANA, call(), 0);
        pages.stands(ANA, Some(&code()), true, S);
        pages.stands(ANA, None, false, 2 * S);
        assert_eq!(run(&mut pages, true, 2, 120), []);
        assert_eq!(run(&mut pages, false, 120, 164), []);
        assert_eq!(pages.tick(&BOTH, false, 164 * S), [Act::Close(ANA)]);
        assert!(pages.is_silent(ANA));
        assert_eq!(run(&mut pages, false, 165, 179), [], "nor is it opened again at once");
    }

    #[test]
    fn a_reading_gives_way_when_the_call_begins() {
        let mut pages = Pages::default();
        open(&mut pages, WORK, call(), 0);
        pages.stands(WORK, Some(&code()), false, S);
        assert_eq!(pages.tick(&[WORK], false, S), [], "its page has the call");
        // Before the user is in it there is time.
        assert_eq!(pages.tick(&BOTH, false, 2 * S), [Act::Open(ANA, Place::Home)]);
        assert_eq!(pages.tick(&BOTH, true, 3 * S), [Act::Close(ANA)]);
        assert_eq!(run(&mut pages, true, 4, 100), []);
        assert_eq!(pages.tick(&BOTH, false, 100 * S), [Act::Open(ANA, Place::Home)]);
    }

    #[test]
    fn a_meeting_opened_by_its_card_is_seen_when_it_is_there() {
        let card = || Place::Card("d_1".into());
        let mut pages = read_both();
        assert_eq!(open(&mut pages, ANA, card(), 0), [Act::Open(ANA, card()), Act::Show(None)]);
        assert_eq!(pages.stands(ANA, None, false, S), []);
        assert_eq!(pages.stage(), Some((ANA, false)));
        assert_eq!(pages.stands(ANA, Some(&code()), false, 2 * S), [Act::Show(Some(ANA))]);
        assert_eq!(pages.stands(ANA, Some(&code()), false, 3 * S), []);
        // One that does not open shows why.
        open(&mut pages, ANA, card(), 10 * S);
        assert_eq!(run(&mut pages, false, 10, 18), []);
        assert_eq!(pages.tick(&BOTH, false, 18 * S), [Act::Show(Some(ANA))]);
        assert_eq!(pages.stage(), Some((ANA, true)));
    }

    #[test]
    fn a_call_of_another_account_takes_the_place_of_the_one_there_was() {
        let mut pages = Pages::default();
        pages.open(ANA, call(), 0);
        let acts = pages.open(WORK, Place::NewCall, S);
        assert_eq!(acts, [Act::Show(None), Act::Close(ANA), Act::Open(WORK, Place::NewCall), Act::Show(Some(WORK))]);
        assert_eq!(pages.open(WORK, call(), 2 * S), [Act::Open(WORK, call()), Act::Show(Some(WORK))]);
    }

    #[test]
    fn a_call_that_needs_a_sign_in_opens_after_it() {
        let mut pages = read_both();
        pages.open(ANA, call(), 0);
        pages.landed(Page::Own(ANA), Landed::Outside, S);
        assert_eq!(pages.tick(&BOTH, false, 2 * S), []);
        assert_eq!(
            pages.tick(&BOTH, false, 3 * S),
            [Act::Show(None), Act::Close(ANA), Act::Ended(ANA, End::SignedOut), Act::SignIn(ANA)]
        );
        assert_eq!((pages.pending(), pages.signing_in(), pages.stage()), (Some(ANA), Some(ANA), None));
        // Whoever signs in to another account meanwhile does not get that call.
        assert_eq!(pages.signed_in(WORK, None, 6 * S), []);
        // Looking elsewhere while the window is there changes nothing.
        pages.look(false, 6 * S);
        assert_eq!(
            pages.signed_in(ANA, None, 7 * S),
            [Act::EndSignIn(ANA), Act::Open(ANA, call()), Act::Show(Some(ANA))]
        );
        assert_eq!((pages.pending(), pages.signing_in()), (None, None));
        assert!(pages.is_waiting(ANA), "its meetings are read after that call");
    }

    #[test]
    fn a_call_that_waits_for_a_sign_in_is_given_up_when_another_opens() {
        let mut pages = read_both();
        pages.open(ANA, call(), 0);
        pages.landed(Page::Own(ANA), Landed::Outside, 0);
        pages.tick(&BOTH, false, 2 * S);
        assert_eq!(pages.pending(), Some(ANA));
        pages.open(WORK, Place::NewCall, 5 * S);
        assert_eq!(pages.signed_in(ANA, None, 9 * S), [Act::EndSignIn(ANA)]);
        assert_eq!(pages.stage(), Some((WORK, true)));
    }

    #[test]
    fn whoever_hangs_up_leaves_no_page_and_nobody_listens_to_what_it_still_says() {
        let mut pages = read_both();
        open(&mut pages, ANA, call(), 0);
        pages.stands(ANA, Some(&code()), true, S);
        assert_eq!(pages.hang_up(), [Act::Show(None), Act::Close(ANA)]);
        assert_eq!((pages.stage(), pages.calling()), (None, None));
        assert_eq!(pages.stands(ANA, Some(&code()), true, 2 * S), []);
        assert_eq!((pages.stage(), pages.hang_up()), (None, vec![]));
    }

    #[test]
    fn a_call_that_waits_for_a_sign_in_does_not_open_after_hanging_up() {
        let mut pages = read_both();
        pages.open(ANA, call(), 0);
        pages.landed(Page::Own(ANA), Landed::Outside, 0);
        pages.tick(&BOTH, false, 2 * S);
        assert_eq!(pages.hang_up(), []);
        assert_eq!(pages.signed_in(ANA, None, 9 * S), [Act::EndSignIn(ANA)]);
    }

    #[test]
    fn a_call_follows_the_person_to_their_new_number() {
        let mut pages = read_both();
        pages.open(ANA, call(), 0);
        pages.landed(Page::Own(ANA), Landed::Outside, 0);
        pages.tick(&BOTH, false, 2 * S);
        pages.sign_in(AccountId(3));
        let acts = pages.signed_in(AccountId(3), Some(ANA), 9 * S);
        assert_eq!(acts[1..], [Act::Open(AccountId(3), call()), Act::Show(Some(AccountId(3)))]);
    }

    #[test]
    fn a_sign_in_that_was_given_up_takes_its_call_with_it() {
        let mut pages = read_both();
        pages.open(ANA, call(), 0);
        pages.landed(Page::Own(ANA), Landed::Outside, 0);
        pages.tick(&BOTH, false, 2 * S);
        pages.sign_in_closed(WORK, 3 * S);
        assert_eq!(pages.signing_in(), Some(ANA), "that was another window");
        pages.sign_in_closed(ANA, 3 * S);
        assert_eq!((pages.signing_in(), pages.pending()), (None, Some(ANA)), "the user can still sign in");
        let closed = 3 * S;
        assert!(pages.has_a_call_coming(closed + LEFT_MS - 1) && !pages.has_a_call_coming(closed + LEFT_MS));
        let mut again = pages.clone();
        pages.look(false, 3 * S);
        assert_eq!(pages.pending(), None);
        assert_eq!(pages.signed_in(ANA, None, 60 * S), []);
        assert_eq!(pages.tick(&BOTH, false, 61 * S), [Act::Open(ANA, Place::Home)], "it is read");
        // Whoever looks elsewhere first, and closes the window there.
        again.sign_in(ANA);
        again.look(false, 3 * S);
        assert_eq!(again.pending(), Some(ANA), "the window is still there");
        again.sign_in_closed(ANA, 3 * S);
        assert_eq!(again.pending(), None);
    }

    #[test]
    fn there_is_one_sign_in_at_a_time_and_it_has_its_account_for_itself() {
        let mut pages = Pages::default();
        pages.tick(&BOTH, false, 0);
        assert_eq!(pages.sign_in(ANA), [Act::Close(ANA), Act::SignIn(ANA)]);
        assert_eq!(pages.tick(&BOTH, false, S), [Act::Open(WORK, Place::Home)]);
        assert_eq!(pages.sign_in(AccountId(3)), [Act::EndSignIn(ANA), Act::SignIn(AccountId(3))]);
        assert_eq!(pages.sign_in(AccountId(3)), [Act::SignIn(AccountId(3))], "it is brought to the front");
    }

    #[test]
    fn a_page_that_does_not_say_who_signed_in_is_not_waited_for() {
        let mut pages = read_both();
        pages.sign_in(ANA);
        pages.landed(Page::SignIn(ANA), Landed::Outside, 0);
        assert_eq!(run(&mut pages, false, 0, 300), [], "somebody looks for their password");
        pages.landed(Page::SignIn(ANA), Landed::AtService, 300 * S);
        pages.landed(Page::SignIn(ANA), Landed::AtService, 305 * S);
        assert_eq!(run(&mut pages, false, 300, 308), []);
        assert_eq!(pages.tick(&BOTH, false, 308 * S), [Act::Ended(ANA, End::Nameless)]);
        assert_eq!(pages.signed_in(ANA, None, 308 * S), [Act::EndSignIn(ANA)]);
    }

    #[test]
    fn the_services_own_page_stays_until_the_user_looks_elsewhere() {
        let mut pages = read_both();
        pages.look(false, 0);
        assert_eq!(open(&mut pages, ANA, Place::Home, 0), [Act::Open(ANA, Place::Home), Act::Show(Some(ANA))]);
        assert_eq!(pages.stands(ANA, None, false, S), []);
        assert_eq!(run(&mut pages, false, 1, 100), []);
        // It is no call, so the others are read beside it.
        pages.want([WORK]);
        assert_eq!(pages.tick(&BOTH, false, 100 * S), [Act::Open(WORK, Place::Home)]);
        pages.look(false, 100 * S);
        assert_eq!(pages.tick(&BOTH, false, 101 * S), [Act::Show(None), Act::Close(ANA)]);
        assert_eq!(pages.stage(), None);
    }

    #[test]
    fn a_call_stays_open_behind_the_other_tabs_until_it_is_over() {
        let mut pages = read_both();
        open(&mut pages, ANA, call(), 0);
        pages.look(false, 0);
        assert_eq!(run(&mut pages, false, 0, 10), [], "it is on its way");
        // Before it, the user may look for something in another tab for as long as they like.
        pages.stands(ANA, Some(&code()), false, 10 * S);
        assert_eq!(run(&mut pages, false, 10, 200), []);
        pages.stands(ANA, Some(&code()), true, 200 * S);
        assert_eq!(run(&mut pages, true, 200, 400), []);
        // Its page still has the call's address after the user left.
        pages.stands(ANA, Some(&code()), false, 400 * S);
        pages.stands(ANA, Some(&code()), false, 405 * S);
        assert_eq!(run(&mut pages, true, 400, 710), [], "the last pieces, however long they take");
        assert_eq!(pages.tick(&[], false, 710 * S), [Act::Show(None), Act::Close(ANA)]);
    }

    #[test]
    fn whoever_goes_from_one_call_to_the_door_of_the_next_has_not_left_that_one() {
        let mut pages = read_both();
        open(&mut pages, ANA, call(), 0);
        pages.stands(ANA, Some(&code()), true, S);
        pages.stands(ANA, Some(&code()), false, 2 * S);
        pages.stands(ANA, Some(&other()), false, 5 * S);
        pages.look(false, 5 * S);
        assert_eq!(pages.tick(&[], false, 900 * S), [], "they wait to be let in");
    }

    #[test]
    fn whoever_goes_back_to_the_door_of_the_call_they_left_has_time_there() {
        let mut pages = read_both();
        open(&mut pages, ANA, call(), 0);
        pages.stands(ANA, Some(&code()), true, S);
        pages.stands(ANA, Some(&code()), false, 2 * S);
        let mut again = pages.clone();
        // On the same page: the time is from when they look elsewhere, and is not begun again at each tab.
        pages.look(false, 400 * S);
        pages.look(false, 600 * S);
        assert_eq!((400..700).flat_map(|s| pages.tick(&[], false, s * S)).collect::<Vec<_>>(), []);
        assert_eq!(pages.tick(&[], false, 700 * S), [Act::Show(None), Act::Close(ANA)]);
        // On a new one they are as before a call, for as long as nobody lets them in.
        again.came(ANA);
        again.stands(ANA, Some(&code()), false, 400 * S);
        again.look(false, 401 * S);
        assert_eq!((401..1500).flat_map(|s| again.tick(&[], false, s * S)).collect::<Vec<_>>(), []);
        again.stands(ANA, Some(&code()), true, 1500 * S);
        again.stands(ANA, Some(&code()), false, 1600 * S);
        assert_eq!(again.tick(&[], false, 1900 * S), [Act::Show(None), Act::Close(ANA)]);
    }

    #[test]
    fn whoever_is_in_the_call_they_ask_for_stays_in_it() {
        let card = || Place::Card("d_1".into());
        let mut pages = read_both();
        open(&mut pages, ANA, call(), 0);
        pages.stands(ANA, Some(&code()), false, S);
        let again = open(&mut pages, ANA, call(), 2 * S);
        assert_eq!(again, [Act::Open(ANA, call()), Act::Show(Some(ANA))], "at the door its page is loaded again");
        pages.stands(ANA, Some(&code()), true, 3 * S);
        pages.look(false, 4 * S);
        assert_eq!(pages.open(WORK, call(), 5 * S), [Act::Show(Some(ANA))], "whichever account was said");
        assert_eq!((pages.stage(), pages.calling(), pages.is_in_call()), (Some((ANA, true)), Some(ANA), true));
        // By its card, for as long as the page is of the meeting it was opened with.
        assert_eq!(open(&mut pages, ANA, card(), 6 * S), [Act::Open(ANA, card()), Act::Show(None)]);
        pages.stands(ANA, Some(&code()), true, 8 * S);
        assert_eq!(pages.open(WORK, card(), 9 * S), [Act::Show(Some(ANA))]);
        pages.stands(ANA, Some(&other()), true, 10 * S);
        assert_eq!(pages.open(ANA, card(), 11 * S), [Act::Open(ANA, card()), Act::Show(None)]);
    }

    #[test]
    fn a_call_goes_on_when_the_page_asked_for_in_its_place_does_not_come() {
        let card = || Place::Card("d_1".into());
        let mut pages = read_both();
        open(&mut pages, ANA, call(), 0);
        pages.stands(ANA, Some(&code()), true, S);
        // There is no network, for that page nor for the call.
        pages.open(ANA, card(), 10 * S);
        pages.look(false, 11 * S);
        assert_eq!(pages.stands(ANA, Some(&code()), false, 17 * S), [], "it may still come");
        assert_eq!(pages.stands(ANA, Some(&code()), false, 18 * S), [Act::Show(Some(ANA))]);
        assert_eq!((18..317).flat_map(|s| pages.tick(&[], false, s * S)).collect::<Vec<_>>(), []);
        assert_eq!(pages.clone().tick(&[], false, 318 * S), [Act::Show(None), Act::Close(ANA)], "if it stays away");
        pages.stands(ANA, Some(&code()), true, 317 * S);
        assert_eq!((317..900).flat_map(|s| pages.tick(&[], false, s * S)).collect::<Vec<_>>(), [], "both are back");
        assert_eq!(pages.open(ANA, card(), 900 * S), [Act::Open(ANA, card()), Act::Show(None)], "it was never there");
        // While the recorder has the call, nothing that its page leaves out is a reason to close it.
        pages.look(false, 901 * S);
        assert!(!run(&mut pages, true, 901, 1000).contains(&Act::Close(ANA)));
        assert_eq!(pages.tick(&[], false, 1000 * S), [Act::Show(None), Act::Close(ANA)]);
    }

    #[test]
    fn a_call_whose_connection_breaks_is_not_hung_up() {
        let mut pages = read_both();
        open(&mut pages, ANA, call(), 0);
        pages.stands(ANA, Some(&code()), true, S);
        pages.look(false, S);
        // Nothing is recorded, so nobody is busy with it.
        pages.stands(ANA, Some(&code()), false, 10 * S);
        assert_eq!((10..309).flat_map(|s| pages.tick(&[], false, s * S)).collect::<Vec<_>>(), []);
        pages.stands(ANA, Some(&code()), true, 309 * S);
        assert_eq!((309..900).flat_map(|s| pages.tick(&[], false, s * S)).collect::<Vec<_>>(), [], "it is back");
        pages.stands(ANA, Some(&code()), false, 900 * S);
        assert_eq!((900..1200).flat_map(|s| pages.tick(&[], false, s * S)).collect::<Vec<_>>(), []);
        assert_eq!(pages.tick(&[], false, 1200 * S), [Act::Show(None), Act::Close(ANA)]);
    }

    #[test]
    fn a_page_that_was_sent_elsewhere_or_closed_is_not_believed_any_more() {
        let card = || Place::Card("d_1".into());
        let mut pages = read_both();
        open(&mut pages, ANA, call(), 0);
        pages.stands(ANA, Some(&code()), false, S);
        // The page of the first call still speaks while the second one is on its way.
        pages.open(ANA, card(), 2 * S);
        assert_eq!(pages.stands(ANA, Some(&code()), false, 2 * S), []);
        pages.came(ANA);
        assert_eq!(pages.stands(ANA, None, false, 3 * S), [], "it is at the first page, and the card is pressed there");
        assert_eq!(pages.stage(), Some((ANA, false)));
        // One that is closed, and whose last word comes after that.
        pages.look(false, 3 * S);
        assert_eq!(pages.tick(&BOTH, false, 40 * S), [Act::Show(None), Act::Close(ANA)]);
        assert_eq!(pages.stands(ANA, Some(&code()), true, 40 * S), []);
        pages.forget(ANA);
        assert_eq!((pages.stands(ANA, Some(&code()), true, 41 * S), pages.stage()), (vec![], None));
    }

    #[test]
    fn a_call_that_was_never_there_goes_when_the_user_looks_elsewhere() {
        let mut pages = read_both();
        pages.open(ANA, call(), 0);
        assert_eq!(run(&mut pages, false, 0, 30), [], "whoever looks at it sees why");
        // It keeps nobody from being read.
        pages.want([WORK]);
        assert_eq!(pages.tick(&BOTH, false, 30 * S), [Act::Open(WORK, Place::Home)]);
        pages.look(false, 30 * S);
        assert_eq!(pages.tick(&BOTH, false, 31 * S), [Act::Show(None), Act::Close(ANA)]);
        // The next call of the same page is another one, and was not joined yet.
        open(&mut pages, ANA, call(), 40 * S);
        pages.stands(ANA, Some(&code()), true, 41 * S);
        pages.stands(ANA, Some(&other()), false, 42 * S);
        pages.look(false, 42 * S);
        assert!(!run(&mut pages, false, 42, 500).contains(&Act::Close(ANA)));
    }

    #[test]
    fn a_call_nobody_asked_for_is_not_missed() {
        let mut pages = Pages::default();
        pages.tick(&BOTH, false, 0);
        pages.came(ANA);
        assert_eq!(pages.stands(ANA, Some(&code()), true, S), [Act::Show(Some(ANA))]);
        assert!(pages.calling() == Some(ANA) && pages.is_waiting(ANA), "it is read after the call");
    }

    #[test]
    fn leaving_a_call_for_the_days_page_reads_that_one_and_nobody_beside_it() {
        let mut pages = read_both();
        open(&mut pages, WORK, call(), 0);
        pages.stands(WORK, Some(&code()), true, S);
        pages.stands(WORK, Some(&code()), false, 700 * S);
        assert_eq!(pages.tick(&BOTH, false, 700 * S), [Act::Open(ANA, Place::Home)]);
        assert_eq!(pages.stands(WORK, None, false, 702 * S), [Act::Show(None), Act::Close(ANA)]);
        pages.heard(WORK, 703 * S);
        assert_eq!(run(&mut pages, false, 703, 707), [Act::Close(WORK), Act::Open(ANA, Place::Home)]);
    }

    #[test]
    fn whoever_had_left_the_call_is_not_asked_to_sign_in_for_it() {
        let mut pages = read_both();
        open(&mut pages, AccountId(3), Place::NewCall, 0);
        pages.stands(AccountId(3), Some(&code()), true, S);
        let mut back = pages.clone();
        // A guest leaves, and goes to the first page, which wants a sign-in.
        pages.stands(AccountId(3), Some(&code()), false, 60 * S);
        pages.landed(Page::Own(AccountId(3)), Landed::Outside, 62 * S);
        let gone = [Act::Show(None), Act::Close(AccountId(3)), Act::Ended(AccountId(3), End::SignedOut)];
        assert_eq!(pages.tick(&BOTH, false, 64 * S), gone);
        assert_eq!((pages.pending(), pages.signing_in()), (None, None));
        // Whoever is thrown out in the middle of it goes back to that same call.
        back.landed(Page::Own(AccountId(3)), Landed::Outside, 62 * S);
        assert_eq!(back.tick(&BOTH, false, 64 * S)[..3], gone);
        let acts = back.signed_in(AccountId(3), None, 90 * S);
        assert_eq!(acts[1..], [Act::Open(AccountId(3), call()), Act::Show(Some(AccountId(3)))]);
    }

    #[test]
    fn whoever_gave_no_answer_is_asked_again_soon_and_then_less_and_less() {
        let mut pages = Pages::default();
        let asked = |pages: &mut Pages, from: i64, to: i64| {
            let opens = |second: &i64| pages.tick(&[ANA], false, second * S).contains(&Act::Open(ANA, Place::Home));
            (from..to).filter(opens).collect::<Vec<_>>()
        };
        assert_eq!(asked(&mut pages, 0, 2110), [0, 60, 180, 420, 900, 1500, 2100]);
        assert!(pages.is_silent(ANA));
        pages.heard(ANA, 2110 * S);
        assert_eq!(asked(&mut pages, 2110, 2710), [2700], "one answer is enough");
        assert!(!pages.is_silent(ANA));
    }

    #[test]
    fn nothing_is_left_of_an_account_that_was_removed() {
        let mut pages = Pages::default();
        pages.open(ANA, call(), 0);
        pages.want([ANA]);
        pages.sign_in(ANA);
        assert_eq!(pages.forget(ANA), [Act::EndSignIn(ANA), Act::Show(None)]);
        assert_eq!(pages.forget(ANA), []);
        assert_eq!(pages.tick(&[WORK], false, S), [Act::Open(WORK, Place::Home)]);
        pages.tick(&[WORK], false, 46 * S);
        assert!(pages.is_silent(WORK));
        assert_eq!(pages.forget(WORK), []);
        assert!(!pages.is_silent(WORK));
        assert_eq!(pages.tick(&[], false, 47 * S), []);
    }

    #[test]
    fn a_call_is_coming_from_the_moment_it_is_asked_for_until_it_is_surely_over() {
        let mut pages = Pages::default();
        assert!(!pages.has_a_call_coming(0));
        open(&mut pages, ANA, call(), 0);
        assert!(pages.has_a_call_coming(ARRIVES_MS - 1) && !pages.has_a_call_coming(ARRIVES_MS), "it did not open");
        pages.stands(ANA, Some(&code()), false, S);
        assert!(pages.has_a_call_coming(9_000 * S), "somebody is at its door");
        let mut elsewhere = pages.clone();
        elsewhere.look(false, 5 * S);
        elsewhere.look(false, 60 * S);
        let given_up = 5 * S + LEFT_MS;
        assert!(elsewhere.has_a_call_coming(given_up - 1) && !elsewhere.has_a_call_coming(given_up));
        elsewhere.look(true, given_up);
        assert!(elsewhere.has_a_call_coming(given_up), "they are at the door again");
        elsewhere.stands(ANA, Some(&code()), true, given_up);
        elsewhere.look(false, given_up);
        assert!(elsewhere.has_a_call_coming(given_up + 9_000 * S), "and in the call, whatever else they look at");
        pages.stands(ANA, Some(&code()), true, 10 * S);
        pages.stands(ANA, Some(&code()), false, 20 * S);
        assert!(pages.has_a_call_coming(80 * S - 1) && !pages.has_a_call_coming(80 * S));
        pages.hang_up();
        pages.sign_in(WORK);
        assert!(pages.has_a_call_coming(90 * S), "whoever signs in is at it");
    }

    #[test]
    fn the_services_own_page_leads_to_a_call_for_as_long_as_somebody_looks_at_it() {
        let mut pages = Pages::default();
        open(&mut pages, ANA, Place::Home, 0);
        assert!(pages.has_a_call_coming(LEFT_MS - 1) && !pages.has_a_call_coming(LEFT_MS));
        pages.look(false, 60 * S);
        assert!(!pages.has_a_call_coming(60 * S));
    }

    #[test]
    fn a_page_that_did_not_open_is_not_waited_for() {
        let mut pages = Pages::default();
        pages.tick(&BOTH, false, 0);
        assert_eq!(pages.gone(ANA), []);
        assert!(pages.is_silent(ANA), "and nobody takes that for a free day");
        assert_eq!(pages.tick(&BOTH, false, S), [Act::Open(WORK, Place::Home)], "the next one, and not the same again");
        pages.open(ANA, call(), 2 * S);
        assert_eq!(pages.gone(ANA), [Act::Show(None)]);
        assert_eq!(pages.stage(), None);
    }

    #[test]
    fn a_clock_that_was_set_back_does_not_stop_the_readings() {
        let mut pages = Pages::default();
        pages.tick(&[ANA], false, 9_000 * S);
        pages.heard(ANA, 9_000 * S);
        pages.tick(&[ANA], false, 9_004 * S);
        assert_eq!(pages.tick(&[ANA], false, 100 * S), [Act::Open(ANA, Place::Home)]);
    }
}
