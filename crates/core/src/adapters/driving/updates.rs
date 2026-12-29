//! The desk's part for newer versions of the app: it looks for one, brings it here and puts it in place, on a thread of
//! its own, when nothing else goes on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use crate::domain::update::{Came, May, Moment, Release, Scene, Sight, Step, UpdatePlan};
use crate::domain::EpochMs;
use crate::ports::driven::updates::{UpdateError, Updates};

/// How often it is looked at whether anything is still in the way of one that is about to be put in place.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

pub struct UpdatingPorts {
    pub updates: Arc<dyn Updates>,
    pub tell: Arc<dyn Fn(Value) + Send + Sync>,
    /// How the app's window is.
    pub scene: Arc<dyn Fn() -> Scene + Send + Sync>,
    /// Ends the app, for the newer one to open.
    pub quit: Arc<dyn Fn() + Send + Sync>,
}

pub struct Updating {
    ports: UpdatingPorts,
    may: May,
    plan: Mutex<UpdatePlan>,
    /// Until the user was told.
    came: Mutex<Option<Came>>,
    /// The screens have asked something, so the app is open for whoever uses it.
    has_opened: AtomicBool,
    /// What went on when it was last looked at. A question is answered with it: to look takes locks that others may hold
    /// for a while.
    seen: Mutex<Moment>,
    told: Mutex<Value>,
}

impl Updating {
    pub fn new(ports: UpdatingPorts, by_itself: bool, moment: Moment) -> Self {
        let updates = &ports.updates;
        let (may, opened) = (updates.may(), ((ports.scene)().sight != Sight::Out).then_some(moment.now));
        let plan = UpdatePlan::new(updates.mine(), updates.fell_back(), by_itself, opened);
        let plan = if may == May::Tell { plan.that_only_tells() } else { plan };
        Self {
            may,
            plan: Mutex::new(plan),
            came: Mutex::new(updates.came_of_the_last()),
            has_opened: AtomicBool::new(false),
            seen: Mutex::new(moment),
            told: Mutex::default(),
            ports,
        }
    }

    fn plan(&self) -> MutexGuard<'_, UpdatePlan> {
        self.plan.lock().expect("the plan's lock")
    }

    /// The screens ask something, so they are there. Whoever put this version in place waits for it.
    pub fn is_open(&self) {
        if !self.has_opened.swap(true, Ordering::Relaxed) {
            self.ports.updates.has_opened();
        }
    }

    /// Does the next thing there is to do. `false` when there is none.
    pub fn turn(&self, look: &dyn Fn() -> Moment) -> bool {
        if self.may == May::Nothing || !self.has_opened.load(Ordering::Relaxed) {
            return false;
        }
        let moment = look();
        let step = self.plan().next(&moment);
        self.saw(moment);
        let is_done = match step {
            None => return self.waits_for_its_moment(),
            Some(Step::Look) => {
                let found = self.ports.updates.newest();
                self.plan().looked(found, &look());
                true
            }
            Some(Step::Fetch(release)) => {
                self.fetch(&release, look);
                true
            }
            Some(Step::PutInPlace(release)) => self.put_in_place(&release),
        };
        self.saw(look());
        is_done
    }

    fn waits_for_its_moment(&self) -> bool {
        let is_near = self.plan().is_about_to_be_placed();
        if is_near {
            thread::sleep(LOOK_AGAIN);
        }
        is_near
    }

    fn fetch(&self, release: &Release, look: &dyn Fn() -> Moment) {
        let before = Mutex::new(None);
        let done = self.ports.updates.fetch(release, &|share| {
            self.plan().coming(share);
            // A call has the network to itself, and one can begin at any moment.
            let is_free = before.lock().expect("the share's lock").replace(share) == Some(share) || {
                let moment = look();
                self.saw(moment);
                !moment.in_a_call
            };
            is_free && self.plan().is_wanted()
        });
        let now = look().now;
        let mut plan = self.plan();
        match done {
            Ok(()) => plan.fetched(),
            Err(UpdateError::Stopped) => plan.stopped(),
            Err(UpdateError::Failed(why)) => plan.not_fetched(why, now),
        }
    }

    /// `false` when the app is about to end: there is nothing more to do in it.
    fn put_in_place(&self, release: &Release) -> bool {
        match self.ports.updates.put_in_place(release, &(self.ports.scene)()) {
            Ok(()) => (self.ports.quit)(),
            Err(why) => {
                self.plan().not_placed(why);
                return true;
            }
        }
        false
    }

    fn saw(&self, moment: Moment) {
        *self.seen.lock().expect("the moment's lock") = moment;
        self.tell_what_is_new();
    }

    fn tell_what_is_new(&self) {
        let state = self.state();
        let before = std::mem::replace(&mut *self.told.lock().expect("the lock of what was told"), state.clone());
        if before != state {
            (self.ports.tell)(json!({ "kind": "updates" }));
        }
    }

    fn state(&self) -> Value {
        let moment = *self.seen.lock().expect("the moment's lock");
        let came = *self.came.lock().expect("the lock of what came of it");
        let plan = self.plan();
        json!({
            "mine": plan.mine(),
            "can": self.may != May::Nothing,
            "only_tells": self.may == May::Tell,
            "newest": plan.newer(),
            "how": plan.how(&moment),
            "window": plan.has_a_window(),
            "asked": plan.is_asked_for(),
            "by_itself": plan.is_taken_by_itself(),
            "came": came,
        })
    }

    pub fn leave_it_to_the_app(&self, by_itself: bool) {
        self.plan().leave_it_to_the_app(by_itself);
        self.tell_what_is_new();
    }

    pub fn opens_again(&self, moment: &Moment) {
        self.plan().opens_again(moment);
        self.tell_what_is_new();
    }

    /// Answers a screen. `None` for a question that is not of this place.
    pub fn ask(&self, what: &str, data: &Value, now: EpochMs, show: &dyn Fn(&str)) -> Option<Value> {
        let updates = &self.ports.updates;
        match what {
            "updates" => return Some(self.state()),
            "look-for-updates" => self.plan().look_now(),
            "update-now" => self.plan().update_now(),
            "not-now" => self.plan().not_now(),
            "update-seen" => self.plan().window_is_seen(data["on"] == true, now),
            "what-is-new" => {
                let version = self.plan().newer().unwrap_or_else(|| updates.mine());
                show(&updates.page_of(version));
            }
            "allow-updates" => updates.ask_for_leave(),
            "seen-update" => {
                updates.forget_the_last();
                *self.came.lock().expect("the lock of what came of it") = None;
            }
            _ => return None,
        }
        self.tell_what_is_new();
        Some(Value::Null)
    }
}
