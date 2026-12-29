use std::sync::{Mutex, MutexGuard};

use crate::domain::update::{Came, Fault, May, Release, Scene, Version};
use crate::ports::driven::updates::{UpdateError, Updates};

/// A version is out when it is told so, and in place as soon as it is wanted. The app that opens next is the same one.
pub struct MemoryUpdates(Mutex<Shelf>);

type Act = Box<dyn FnOnce() + Send>;

struct Shelf {
    mine: Version,
    may: May,
    newest: Option<Release>,
    fetched: Option<Release>,
    came: Option<Came>,
    fell_back: Option<Version>,
    /// The next one that is put in place does not start.
    is_broken: bool,
    /// What the next work meets. After it everything works again.
    fault: Option<Fault>,
    /// Happens in the middle of the next download.
    meanwhile: Option<Act>,
    asked_for_leave: usize,
    is_open: bool,
    /// How the app was when each one was put in place.
    placed: Vec<Scene>,
    scene: Option<Scene>,
}

impl Default for MemoryUpdates {
    fn default() -> Self {
        Self::at(Version::parse(env!("CARGO_PKG_VERSION")).expect("the app has a version"))
    }
}

impl MemoryUpdates {
    pub fn at(mine: Version) -> Self {
        Self(Mutex::new(Shelf {
            mine,
            may: May::Replace,
            newest: None,
            fetched: None,
            came: None,
            fell_back: None,
            is_broken: false,
            fault: None,
            meanwhile: None,
            asked_for_leave: 0,
            is_open: false,
            placed: Vec::new(),
            scene: None,
        }))
    }

    fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.0.lock().expect("the shelf's lock")
    }

    pub fn publish(&self, release: Option<Release>) {
        self.shelf().newest = release;
    }

    pub fn allow(&self, may: May) {
        self.shelf().may = may;
    }

    pub fn fail_next(&self, why: Fault) {
        self.shelf().fault = Some(why);
    }

    pub fn break_next(&self) {
        self.shelf().is_broken = true;
    }

    pub fn meanwhile(&self, act: impl FnOnce() + Send + 'static) {
        self.shelf().meanwhile = Some(Box::new(act));
    }

    pub fn is_here(&self) -> bool {
        self.shelf().fetched.is_some()
    }

    pub fn placed(&self) -> Vec<Scene> {
        self.shelf().placed.clone()
    }

    pub fn is_open(&self) -> bool {
        self.shelf().is_open
    }

    pub fn asked_for_leave(&self) -> usize {
        self.shelf().asked_for_leave
    }

    fn work(&self) -> Result<MutexGuard<'_, Shelf>, Fault> {
        let mut shelf = self.shelf();
        shelf.fault.take().map_or(Ok(shelf), Err)
    }
}

impl Updates for MemoryUpdates {
    fn mine(&self) -> Version {
        self.shelf().mine
    }

    fn may(&self) -> May {
        self.shelf().may
    }

    fn newest(&self) -> Result<Option<Release>, Fault> {
        self.work().map(|shelf| shelf.newest.clone())
    }

    fn page_of(&self, version: Version) -> String {
        format!("https://example.com/releases/tag/v{version}")
    }

    fn fetch(&self, release: &Release, go_on: &dyn Fn(u32) -> bool) -> Result<(), UpdateError> {
        for share in [0, 50, 99] {
            // Asked without the lock: whoever hears of it may ask something back.
            if !go_on(share) {
                return Err(UpdateError::Stopped);
            }
            let act = self.shelf().meanwhile.take();
            act.into_iter().for_each(|act| act());
        }
        self.work().map_err(UpdateError::Failed)?.fetched = Some(release.clone());
        Ok(())
    }

    fn put_in_place(&self, release: &Release, scene: &Scene) -> Result<(), Fault> {
        let mut shelf = self.work()?;
        if shelf.fetched.take().as_ref() != Some(release) {
            return Err(Fault::Other { said: "it is not here".into() });
        }
        let version = release.version;
        shelf.placed.push(scene.clone());
        shelf.scene = Some(scene.clone());
        if std::mem::take(&mut shelf.is_broken) {
            (shelf.came, shelf.fell_back) = (Some(Came::FellBack { version }), Some(version));
        } else {
            (shelf.came, shelf.mine) = (Some(Came::Updated { version }), version);
        }
        Ok(())
    }

    fn take_scene(&self) -> Option<Scene> {
        self.shelf().scene.take()
    }

    fn has_opened(&self) {
        self.shelf().is_open = true;
    }

    fn came_of_the_last(&self) -> Option<Came> {
        self.shelf().came
    }

    fn forget_the_last(&self) {
        self.shelf().came = None;
    }

    fn fell_back(&self) -> Option<Version> {
        self.shelf().fell_back
    }

    fn ask_for_leave(&self) {
        self.shelf().asked_for_leave += 1;
    }
}
