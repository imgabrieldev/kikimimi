//! The accounts the app reads meetings from and opens calls with. Each one has a session of its own, and its number says
//! which.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AccountId(pub u32);

impl AccountId {
    /// The one that is there from the start, for whoever signs in first.
    pub const FIRST: Self = Self(1);
}

/// What an account is of. Each has its own way to sign in, to say whose session it is, and to show its meetings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    Google,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: AccountId,
    pub service: Service,
    /// What the service's own page says. Both are empty until the page said it once.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub address: String,
    /// Its session is over, and only the user can begin another one.
    #[serde(default)]
    pub signed_out: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accounts {
    /// The number of the next one. None is given twice: what an account left behind is not for another one.
    next: AccountId,
    list: Vec<Account>,
}

impl Account {
    fn has(&self, address: &str) -> bool {
        !address.is_empty() && self.address == address
    }
}

impl Accounts {
    /// When nobody has signed in yet, as far as the app knows. The page of the one account says whether that is so.
    pub fn first(name: &str) -> Self {
        let account = Account {
            id: AccountId::FIRST,
            service: Service::Google,
            name: name.into(),
            address: String::new(),
            signed_out: false,
        };
        Self { next: AccountId(2), list: vec![account] }
    }

    pub fn list(&self) -> &[Account] {
        &self.list
    }

    pub fn get(&self, id: AccountId) -> Option<&Account> {
        self.list.iter().find(|account| account.id == id)
    }

    /// The number a new account signs in with. It is the same until somebody did.
    pub fn next(&self) -> AccountId {
        self.next
    }

    /// Somebody signed in. Without an address, the page did not say who. When the same person was already here, one of the
    /// two sessions is one too many, and this gives its number: the older one, or the new one while the older is `in_call`.
    pub fn signed_in(
        &mut self,
        id: AccountId,
        service: Service,
        name: &str,
        address: &str,
        in_call: Option<AccountId>,
    ) -> Option<AccountId> {
        self.next = self.next.max(AccountId(id.0 + 1));
        let twin = self.list.iter().position(|account| account.id != id && account.has(address));
        if twin.is_some_and(|at| Some(self.list[at].id) == in_call) {
            return Some(id);
        }
        let before = twin.map(|at| self.list.remove(at).id);
        match self.list.iter_mut().find(|account| account.id == id) {
            Some(account) => {
                account.signed_out = false;
                if !address.is_empty() {
                    account.name = name.into();
                    account.address = address.into();
                }
            }
            None => {
                let account = Account { id, service, name: name.into(), address: address.into(), signed_out: false };
                self.list.push(account);
            }
        }
        before
    }

    /// The page of an account says whose it is. `false` when that is nothing new. A session can hold a second person beside
    /// its own, whose page may be in front: that makes nobody of the one that is known here.
    pub fn says(&mut self, id: AccountId, service: Service, name: &str, address: &str) -> bool {
        if address.is_empty() || self.list.iter().any(|account| account.id != id && account.has(address)) {
            return false;
        }
        let Some(known) = self.get(id) else {
            self.signed_in(id, service, name, address, None);
            return true;
        };
        let same = known.address.is_empty() || known.has(address);
        let new = known.address.is_empty() || known.signed_out || known.name != name;
        if same && new {
            self.signed_in(id, service, name, address, None);
        }
        same && new
    }

    /// Which account a call opens with, when nobody chose: the first that has a session, of those that are not `leaving`.
    /// Whoever connected none enters as a guest, with the session the next one will have.
    pub fn for_call(&self, leaving: &BTreeSet<AccountId>) -> AccountId {
        let mut here = self.list.iter().filter(|account| !leaving.contains(&account.id));
        let first = here.clone().next();
        here.find(|account| !account.signed_out).or(first).map_or(self.next, |account| account.id)
    }

    /// The page asks for a sign-in. An account whose address nobody ever read was never there.
    pub fn signed_out(&mut self, id: AccountId) {
        let Some(at) = self.list.iter().position(|account| account.id == id) else { return };
        if self.list[at].address.is_empty() {
            self.list.remove(at);
            // Nothing was left behind, so its number is as good as new.
            if self.list.is_empty() {
                self.next = id;
            }
        } else {
            self.list[at].signed_out = true;
        }
    }

    pub fn remove(&mut self, id: AccountId) {
        self.list.retain(|account| account.id != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: AccountId = AccountId(2);

    /// Signs in with nobody in a call.
    fn sign_in(accounts: &mut Accounts, id: u32, name: &str, address: &str) -> Option<AccountId> {
        accounts.signed_in(AccountId(id), Service::Google, name, address, None)
    }

    fn ana_and_her_work() -> Accounts {
        let mut accounts = Accounts::first("Ana");
        sign_in(&mut accounts, 1, "Ana", "ana@example.com");
        sign_in(&mut accounts, 2, "Ana Lima", "ana@work.example");
        accounts
    }

    fn numbers(accounts: &Accounts) -> Vec<u32> {
        accounts.list().iter().map(|account| account.id.0).collect()
    }

    #[test]
    fn the_first_account_learns_whose_it_is() {
        let mut accounts = Accounts::first("Ana");
        assert_eq!((numbers(&accounts), accounts.next()), (vec![1], TWO));
        assert!(accounts.says(AccountId::FIRST, Service::Google, "Ana Lima", "ana@example.com"));
        assert_eq!(accounts.get(AccountId::FIRST).unwrap().address, "ana@example.com");
        assert!(!accounts.says(AccountId::FIRST, Service::Google, "Ana Lima", "ana@example.com"));
        assert!(!accounts.says(AccountId::FIRST, Service::Google, "", ""));
        assert!(accounts.says(AccountId::FIRST, Service::Google, "Ana Souza", "ana@example.com"), "a new name");
        assert_eq!(accounts.get(AccountId::FIRST).unwrap().name, "Ana Souza");
    }

    #[test]
    fn who_opens_the_app_for_the_first_time_has_none() {
        let mut accounts = Accounts::first("");
        accounts.signed_out(AccountId::FIRST);
        assert_eq!((numbers(&accounts), accounts.next()), (vec![], AccountId::FIRST));
        sign_in(&mut accounts, 1, "Ana", "ana@example.com");
        assert_eq!((numbers(&accounts), accounts.next()), (vec![1], TWO));
    }

    #[test]
    fn a_session_that_ended_keeps_its_account() {
        let mut accounts = ana_and_her_work();
        accounts.signed_out(TWO);
        assert!(accounts.get(TWO).unwrap().signed_out && !accounts.get(AccountId::FIRST).unwrap().signed_out);
        assert!(accounts.says(TWO, Service::Google, "Ana Lima", "ana@work.example"), "it was signed in after all");
        assert!(!accounts.get(TWO).unwrap().signed_out);
        // The page of who signs in again may not say who that is.
        accounts.signed_out(TWO);
        assert_eq!(sign_in(&mut accounts, 2, "", ""), None);
        let two = accounts.get(TWO).unwrap();
        assert_eq!((two.address.as_str(), two.signed_out), ("ana@work.example", false));
    }

    #[test]
    fn somebody_who_is_signed_in_beside_an_account_does_not_become_it() {
        let mut accounts = ana_and_her_work();
        assert!(!accounts.says(AccountId::FIRST, Service::Google, "Bia", "bia@example.com"));
        assert!(!accounts.says(AccountId::FIRST, Service::Google, "Ana Lima", "ana@work.example"));
        assert_eq!(accounts, ana_and_her_work());
        // Whoever went to a call as a guest and signed in there is an account like the others.
        assert!(accounts.says(accounts.next(), Service::Google, "Bia", "bia@example.com"));
        assert_eq!((numbers(&accounts), accounts.next()), (vec![1, 2, 3], AccountId(4)));
        // One that nobody could name does not take the place of another by what its page says later.
        sign_in(&mut accounts, 4, "", "");
        assert!(!accounts.says(AccountId(4), Service::Google, "Ana", "ana@example.com"));
        assert_eq!(numbers(&accounts), [1, 2, 3, 4]);
    }

    #[test]
    fn a_call_that_nobody_chose_an_account_for_opens_with_the_first_that_can_enter() {
        let mut accounts = ana_and_her_work();
        let (nobody, first) = (BTreeSet::new(), BTreeSet::from([AccountId::FIRST]));
        assert_eq!(accounts.for_call(&nobody), AccountId::FIRST);
        assert_eq!(accounts.for_call(&first), TWO, "the first one is being removed");
        accounts.signed_out(AccountId::FIRST);
        assert_eq!(accounts.for_call(&nobody), TWO, "it can enter at once");
        accounts.signed_out(TWO);
        assert_eq!(accounts.for_call(&nobody), AccountId::FIRST);
        assert_eq!(accounts.for_call(&first), TWO);
        accounts.remove(TWO);
        assert_eq!(accounts.for_call(&first), AccountId(3), "a guest");
    }

    #[test]
    fn a_number_is_never_given_twice() {
        let mut accounts = ana_and_her_work();
        accounts.remove(TWO);
        assert_eq!((numbers(&accounts), accounts.next()), (vec![1], AccountId(3)));
        accounts.remove(AccountId::FIRST);
        assert_eq!(accounts.next(), AccountId(3));
    }

    #[test]
    fn the_same_person_twice_is_one_account_with_the_new_session() {
        let mut accounts = ana_and_her_work();
        accounts.signed_out(AccountId::FIRST);
        assert_eq!(sign_in(&mut accounts, 3, "Ana", "ana@example.com"), Some(AccountId::FIRST));
        assert_eq!(numbers(&accounts), [2, 3]);
        // Two that nobody could read an address of are not the same one.
        assert_eq!([sign_in(&mut accounts, 4, "", ""), sign_in(&mut accounts, 5, "", "")], [None, None]);
        assert_eq!(numbers(&accounts), [2, 3, 4, 5]);
    }

    #[test]
    fn a_call_keeps_the_session_it_has() {
        let mut accounts = ana_and_her_work();
        let again = accounts.signed_in(AccountId(3), Service::Google, "Ana", "ana@example.com", Some(AccountId::FIRST));
        assert_eq!(again, Some(AccountId(3)), "the new one is the one too many");
        assert_eq!((numbers(&accounts), accounts.next()), (vec![1, 2], AccountId(4)));
    }
}
