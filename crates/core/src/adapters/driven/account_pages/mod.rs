//! The web views are in the app's crate, because they are Tauri's. This one only remembers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::domain::account::AccountId;
use crate::domain::pages::Place;
use crate::ports::driven::account_pages::{AccountPages, PageError};

#[derive(Default)]
pub struct MemoryPages {
    asked: Mutex<Vec<String>>,
    broken: AtomicBool,
    meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl MemoryPages {
    /// What was asked since the last time, in order.
    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().expect("the pages' lock"))
    }

    /// A machine where no page opens, or where they do again.
    pub fn is_broken(&self, broken: bool) {
        self.broken.store(broken, Ordering::Relaxed);
    }

    /// What goes on elsewhere while the next session is being ended. A real one takes seconds.
    pub fn while_it_forgets(&self, act: impl FnOnce() + Send + 'static) {
        *self.meanwhile.lock().expect("the pages' lock") = Some(Box::new(act));
    }

    fn note(&self, what: String) {
        self.asked.lock().expect("the pages' lock").push(what);
    }

    fn try_to(&self, what: String) -> Result<(), PageError> {
        self.note(what);
        if self.broken.load(Ordering::Relaxed) {
            return Err(PageError("no page opens here".into()));
        }
        Ok(())
    }
}

impl AccountPages for MemoryPages {
    fn open(&self, id: AccountId, place: &Place) -> Result<(), PageError> {
        let at = match place {
            Place::Home => "home".into(),
            Place::Call(code) => code.as_str().into(),
            Place::Card(card) => format!("card {card}"),
            Place::NewCall => "new".to_string(),
        };
        self.try_to(format!("open {} {at}", id.0))
    }

    fn close(&self, id: AccountId) {
        self.note(format!("close {}", id.0));
    }

    fn show(&self, id: Option<AccountId>) {
        self.note(id.map_or("show none".into(), |id| format!("show {}", id.0)));
    }

    fn sign_in(&self, id: AccountId) -> Result<(), PageError> {
        self.try_to(format!("sign in {}", id.0))
    }

    fn end_sign_in(&self, id: AccountId) {
        self.note(format!("end sign in {}", id.0));
    }

    fn forget(&self, id: AccountId) -> Result<(), PageError> {
        self.try_to(format!("forget {}", id.0))?;
        let meanwhile = self.meanwhile.lock().expect("the pages' lock").take();
        meanwhile.into_iter().for_each(|act| act());
        Ok(())
    }
}
