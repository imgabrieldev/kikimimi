//! The desk's reception: who the accounts are, when the page of each is read, and with which one a call opens.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{json, Value};

use crate::domain::account::{Account, AccountId, Accounts, Service};
use crate::domain::agenda::{beside, together, SharedMeeting};
use crate::domain::civil::day_of;
use crate::domain::feed::FeedEvent;
use crate::domain::meeting::MeetingCode;
use crate::domain::pages::{Act, End, Landed, Page, Pages, Place};
use crate::domain::schedule::ScheduledMeeting;
use crate::domain::EpochMs;
use crate::ports::driven::account_pages::AccountPages;
use crate::ports::driven::account_store::AccountStore;
use crate::ports::driven::clock::Clock;

pub struct ReceptionPorts {
    pub pages: Arc<dyn AccountPages>,
    pub store: Arc<dyn AccountStore>,
    pub clock: Arc<dyn Clock>,
    pub tell: Arc<dyn Fn(Value) + Send + Sync>,
}

/// The meetings an account's page showed, and when.
struct Day {
    at: EpochMs,
    meetings: Vec<ScheduledMeeting>,
}

struct Book {
    accounts: Accounts,
    pages: Pages,
    days: BTreeMap<AccountId, Day>,
    /// Those whose page said, since it was opened, whose it is.
    named: BTreeSet<AccountId>,
    /// Those whose session is being ended.
    leaving: BTreeSet<AccountId>,
}

pub struct Reception {
    ports: ReceptionPorts,
    book: Mutex<Book>,
}

impl Reception {
    /// Everybody is read when the app opens, also those whose session had ended: they may have signed in since.
    pub fn new(ports: ReceptionPorts, own_name: &str) -> Self {
        let accounts = ports.store.load().ok().flatten().unwrap_or_else(|| Accounts::first(own_name));
        let mut pages = Pages::default();
        pages.want(accounts.list().iter().map(|account| account.id));
        let book = Book { accounts, pages, days: BTreeMap::new(), named: BTreeSet::new(), leaving: BTreeSet::new() };
        Self { ports, book: Mutex::new(book) }
    }

    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().expect("the reception's lock")
    }

    /// Changes something, does what comes of it, and tells the screens when it is something they show. The pages are asked
    /// with the book closed to everybody else, so that they are asked in the order things were decided.
    fn change(&self, act: impl FnOnce(&mut Book, EpochMs) -> Vec<Act>) {
        let now = self.ports.clock.now();
        let changed = {
            let mut book = self.book();
            let before = book.view();
            let acts = act(&mut book, now);
            self.perform(&mut book, acts, now);
            book.view() != before
        };
        if changed {
            (self.ports.tell)(json!({ "kind": "accounts" }));
        }
    }

    fn perform(&self, book: &mut Book, acts: Vec<Act>, now: EpochMs) {
        let mut acts = VecDeque::from(acts);
        while let Some(act) = acts.pop_front() {
            match act {
                Act::Open(id, place) => {
                    book.named.remove(&id);
                    if self.ports.pages.open(id, &place).is_err() {
                        acts.extend(book.pages.gone(id));
                    }
                }
                Act::Close(id) => self.ports.pages.close(id),
                Act::Show(id) => self.ports.pages.show(id),
                Act::SignIn(id) => {
                    if self.ports.pages.sign_in(id).is_err() {
                        book.pages.sign_in_closed(id, now);
                    }
                }
                Act::EndSignIn(id) => self.ports.pages.end_sign_in(id),
                Act::Ended(id, end) => acts.extend(self.ended(book, id, end, now)),
            }
        }
    }

    fn ended(&self, book: &mut Book, id: AccountId, end: End, now: EpochMs) -> Vec<Act> {
        match end {
            End::SignedOut => {
                book.accounts.signed_out(id);
                self.save(book);
            }
            End::Nameless => return self.signed_in(book, id, "", "", now),
        }
        Vec::new()
    }

    fn signed_in(&self, book: &mut Book, id: AccountId, name: &str, address: &str, now: EpochMs) -> Vec<Act> {
        let in_call = book.pages.stage().map(|(id, _)| id);
        let too_many = book.accounts.signed_in(id, Service::Google, name, address, in_call);
        self.save(book);
        let mut acts = book.pages.signed_in(id, too_many, now);
        if let Some(gone) = too_many {
            acts.extend(book.pages.forget(gone));
            book.days.remove(&gone);
            // Nobody waits for it: the same person is here with the other session.
            let pages = self.ports.pages.clone();
            std::thread::spawn(move || drop(pages.forget(gone)));
        }
        acts
    }

    fn save(&self, book: &Book) {
        // Without it, whoever signed in is asked to again the next time, and is known by their session then.
        let _ = self.ports.store.save(&book.accounts);
    }

    /// Takes what a page says. `true` when it is the recorder's business too.
    pub fn hears(&self, from: Page, event: &FeedEvent) -> bool {
        match (from, event) {
            (Page::Own(id) | Page::SignIn(id), FeedEvent::Agenda { t, meetings }) => {
                self.has_a_day(id, *t, meetings);
                return false;
            }
            (Page::Own(id), FeedEvent::Account { name, address, .. }) => self.change(|book, _| {
                book.named.insert(id);
                if book.accounts.says(id, Service::Google, name, address) {
                    self.save(book);
                }
                Vec::new()
            }),
            (Page::SignIn(id), FeedEvent::Account { name, address, .. }) => self.change(|book, now| {
                book.named.insert(id);
                self.signed_in(book, id, name, address, now)
            }),
            (Page::Own(id), event) => {
                if let FeedEvent::Presence { code, in_call, .. } = event {
                    let code = code.as_deref().and_then(MeetingCode::parse);
                    self.change(|book, now| book.pages.stands(id, code.as_ref(), *in_call, now));
                }
                return self.is_calling(id);
            }
            (Page::SignIn(_), _) => return false,
        }
        true
    }

    fn has_a_day(&self, id: AccountId, at: EpochMs, meetings: &[ScheduledMeeting]) {
        self.change(|book, now| {
            // A page with no meetings and nobody's name on it is not somebody's free day.
            if book.accounts.get(id).is_some() && (!meetings.is_empty() || book.named.contains(&id)) {
                book.days.insert(id, Day { at, meetings: meetings.to_vec() });
                book.pages.heard(id, now);
            }
            Vec::new()
        });
    }

    /// A page of this account has come in the place of the one there was.
    pub fn came(&self, id: AccountId) {
        self.book().pages.came(id);
    }

    /// A page has loaded.
    pub fn landed(&self, page: Page, landed: Landed) {
        self.change(|book, now| {
            book.pages.landed(page, landed, now);
            Vec::new()
        });
    }

    /// The user closed the window of a sign-in.
    pub fn sign_in_closed(&self, id: AccountId) {
        self.change(|book, now| {
            book.pages.sign_in_closed(id, now);
            Vec::new()
        });
    }

    /// Whether the user looks at the call's tab.
    pub fn look(&self, at_call: bool) {
        self.change(|book, now| {
            book.pages.look(at_call, now);
            Vec::new()
        });
    }

    /// The user leaves the call for good.
    pub fn hang_up(&self) {
        self.change(|book, _| book.pages.hang_up());
    }

    /// Once a second. `busy` is a call that is on, or a recording that still gets its last pieces.
    pub fn tick(&self, busy: bool) {
        self.change(|book, now| {
            let ready = |account: &&Account| !account.signed_out && !book.leaving.contains(&account.id);
            let ids: Vec<_> = book.accounts.list().iter().filter(ready).map(|account| account.id).collect();
            book.pages.tick(&ids, busy, now)
        });
    }

    /// The account on whose page the call is, or was last.
    pub fn calling(&self) -> Option<AccountId> {
        self.book().pages.calling()
    }

    /// The name of that account. Empty when its page never said it.
    pub fn name_of_calling(&self) -> String {
        let book = self.book();
        let account = book.pages.calling().and_then(|id| book.accounts.get(id));
        account.map(|account| account.name.clone()).unwrap_or_default()
    }

    pub fn is_calling(&self, id: AccountId) -> bool {
        self.calling() == Some(id)
    }

    /// The meetings of every account that was read today.
    pub fn meetings(&self) -> Vec<SharedMeeting> {
        let book = self.book();
        together(self.today(&book).map(|(id, day)| (id, &day.meetings[..])))
    }

    /// The day as a calendar gave it, with the accounts that have each of its meetings too. It is of one account: what the
    /// others have is not in it. With a single account it is taken for that one's, and knows more than Meet's page.
    pub fn whose(&self, calendar: Vec<ScheduledMeeting>) -> Vec<SharedMeeting> {
        let [mut day, others] = beside(calendar, self.meetings());
        if self.book().accounts.list().len() > 1 {
            day.extend(others);
            day.sort_by_key(|shared| shared.meeting.start);
        }
        day
    }

    /// Whether the user is in the call whose page is open.
    pub fn is_in_call(&self) -> bool {
        self.book().pages.is_in_call()
    }

    /// Whether a call is open or may be in a moment, also one that waits for somebody to sign in.
    pub fn has_a_call_coming(&self) -> bool {
        self.book().pages.has_a_call_coming(self.ports.clock.now())
    }

    /// Whether there is nothing to wait for before the day's meetings are known.
    pub fn has_read_the_day(&self) -> bool {
        self.agenda()["state"] != "reading"
    }

    /// In the order of the accounts. What a page showed on another day says nothing of this one.
    fn today<'a>(&self, book: &'a Book) -> impl Iterator<Item = (AccountId, &'a Day)> {
        let clock = self.ports.clock.clone();
        let on = move |at: EpochMs| day_of(at + clock.local_offset(at));
        let today = on(self.ports.clock.now());
        let days = book.accounts.list().iter().filter_map(|account| Some((account.id, book.days.get(&account.id)?)));
        days.filter(move |(_, day)| on(day.at) == today)
    }

    /// Never an empty day in place of one that nobody could read.
    pub fn agenda(&self) -> Value {
        let meetings = self.meetings();
        let book = self.book();
        let list = book.accounts.list();
        let read = self.today(&book).map(|(_, day)| day.at).min();
        let state = match read {
            Some(at) => return json!({ "state": "read", "from": "meet", "at": at, "meetings": meetings }),
            None if list.is_empty() => "not_connected",
            None if list.iter().any(|account| book.pages.is_reading(account.id)) => "reading",
            None if list.iter().any(|account| book.pages.is_waiting(account.id)) => "waiting",
            None if list.iter().all(|account| account.signed_out) => "signed_out",
            None if list.iter().any(|account| book.pages.is_silent(account.id)) => "no_answer",
            // Another day has just begun, and each is read again when its turn comes.
            None => "reading",
        };
        json!({ "state": state })
    }

    /// Answers a screen. `None` for a question that is not of this place.
    pub fn ask(&self, what: &str, data: &Value) -> Option<Result<Value, String>> {
        let place = match what {
            "accounts" => return Some(Ok(self.book().view())),
            "connect-account" => {
                let new = {
                    let book = self.book();
                    // A call may be waiting for somebody who is not known here yet.
                    let waited_for = book.pages.pending().filter(|id| book.accounts.get(*id).is_none());
                    waited_for.unwrap_or(book.accounts.next())
                };
                return Some(self.sign_in(new));
            }
            "sign-in" => return Some(self.account(data).and_then(|id| self.sign_in(id))),
            "read-accounts" => {
                self.change(|book, _| {
                    let here = book.accounts.list().iter().map(|account| account.id);
                    book.pages.want(here.filter(|id| !book.leaving.contains(id)));
                    Vec::new()
                });
                return Some(Ok(Value::Null));
            }
            "open" => match data["link"].as_str().and_then(MeetingCode::parse) {
                Some(code) => Place::Call(code),
                None => return Some(Err("that is not a Meet call".into())),
            },
            "join" => match data["card"].as_str() {
                Some(card) => Place::Card(card.into()),
                None => return Some(Err("that is not a meeting".into())),
            },
            "new-call" => Place::NewCall,
            "meet-page" => Place::Home,
            _ => return None,
        };
        let chosen = (!data["account"].is_null()).then(|| self.account(data)).transpose();
        Some(chosen.map(|account| self.open(account, place)))
    }

    /// The account a question is about.
    fn account(&self, data: &Value) -> Result<AccountId, String> {
        let id = data["account"].as_u64().and_then(|number| u32::try_from(number).ok()).map(AccountId);
        let book = self.book();
        let known = |id: &AccountId| book.accounts.get(*id).is_some() && !book.leaving.contains(id);
        id.filter(known).ok_or_else(|| "that is not an account".into())
    }

    fn open(&self, account: Option<AccountId>, place: Place) -> Value {
        self.change(|book, now| {
            let id = account.unwrap_or_else(|| book.accounts.for_call(&book.leaving));
            book.pages.open(id, place, now)
        });
        Value::Null
    }

    fn sign_in(&self, id: AccountId) -> Result<Value, String> {
        self.change(|book, _| book.pages.sign_in(id));
        let there = self.book().pages.signing_in() == Some(id);
        there.then_some(Value::Null).ok_or_else(|| "the window of the sign-in did not open".into())
    }

    /// Ends the session of an account and erases what it left here. `true` when it was the last one.
    pub fn remove(&self, data: &Value) -> Result<bool, String> {
        let id = self.account(data)?;
        self.change(|book, _| {
            book.leaving.insert(id);
            book.pages.forget(id)
        });
        let erased = self.ports.pages.forget(id);
        self.change(|book, _| {
            book.leaving.remove(&id);
            if erased.is_ok() {
                book.accounts.remove(id);
                book.days.remove(&id);
                self.save(book);
            }
            Vec::new()
        });
        erased.map(|()| self.book().accounts.list().is_empty()).map_err(|error| error.to_string())
    }
}

impl Book {
    /// What the screens show of it.
    fn view(&self) -> Value {
        let accounts = self.accounts.list().iter().map(|account| {
            let id = account.id;
            let is = match () {
                () if self.leaving.contains(&id) => "leaving",
                () if self.pages.signing_in() == Some(id) => "signing_in",
                () if account.signed_out => "signed_out",
                () if self.pages.is_waiting(id) => "waiting",
                () if self.pages.is_silent(id) => "silent",
                () if self.pages.is_reading(id) => "reading",
                () => "connected",
            };
            json!({
                "id": id, "service": account.service, "name": account.name, "address": account.address,
                // What is wrong with it stays so while it is looked at again.
                "is": is, "reading": self.pages.is_reading(id), "read_at": self.days.get(&id).map(|day| day.at)
            })
        });
        json!({
            "accounts": accounts.collect::<Vec<_>>(),
            "signing_in": self.pages.signing_in(),
            "waits_for": self.pages.pending(),
            "call": self.pages.stage().map(|(id, shown)| json!({ "account": id, "shown": shown })),
        })
    }
}
