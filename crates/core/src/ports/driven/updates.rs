use crate::domain::update::{Came, Fault, Release, Version};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    Failed(Fault),
    /// The caller stopped it.
    Stopped,
}

/// Newer versions of this app: which one is out, how it comes here, and how it takes this one's place.
pub trait Updates: Send + Sync {
    /// The version that runs.
    fn mine(&self) -> Version;
    /// Whether it can be replaced at all. It cannot when it is no installed app, or its user may not change what is there.
    fn can_update(&self) -> bool;
    /// The newest version that is out. `None` when none is yet.
    fn newest(&self) -> Result<Option<Release>, Fault>;
    /// Where a person reads what is new in a version.
    fn page_of(&self, version: Version) -> String;
    /// Brings it here, looks whether it is what was promised, and makes it ready. It goes on from where it was when it was
    /// stopped before. `go_on` hears how much is here, in hundredths, and its `false` ends the work.
    fn fetch(&self, release: &Release, go_on: &dyn Fn(u32) -> bool) -> Result<(), UpdateError>;
    /// Puts the one that was fetched in this one's place, and has it open as soon as this app has ended, in sight or not.
    /// When it does not open, this version comes back by itself. After a fault everything is as it was.
    fn put_in_place(&self, release: &Release, in_sight: bool) -> Result<(), Fault>;
    /// The app is open, and somebody could use it. Without this word it is taken for one that does not start.
    fn has_opened(&self);
    /// What came of the last one that was put in place, until it is forgotten.
    fn came_of_the_last(&self) -> Option<Came>;
    /// The user was told.
    fn forget_the_last(&self);
    /// The last version that was put in place and did not start. It is not forgotten.
    fn fell_back(&self) -> Option<Version>;
    /// Shows the user where the system lets them allow it.
    fn ask_for_leave(&self);
}
