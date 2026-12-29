use super::Content;
use crate::domain::faces::Face;
use crate::domain::outbox::Trouble;
use crate::domain::recording::{CameraOff, Recording, RecordingId};
use crate::domain::video::{Plan, Stretch};

/// Everything a video is made from.
pub struct VideoOrder<'a> {
    pub recording: &'a Recording,
    /// What the user's own tile is called.
    pub own_name: &'a str,
    /// Who was there and when they spoke. It is who is in sight without a camera, and whose tile has the border.
    pub faces: &'a [Face],
    /// When the call was. It stands where nobody is in sight.
    pub when: &'a str,
    /// When their microphone may be heard. It is silent the rest of the time.
    pub own_voice: &'a [Stretch],
    pub plan: &'a Plan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    /// One for each part of the plan.
    pub files: Vec<Content>,
    /// What was found out about the cameras on the way.
    pub cameras_off: Vec<CameraOff>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoError {
    Failed(Trouble),
    /// The caller stopped it.
    Stopped,
}

/// Makes one video of a recording's sound, its cameras and the faces of who has none.
pub trait VideoMaker: Send + Sync {
    /// Whether this computer has what it takes.
    fn can_make(&self) -> bool;
    /// None of the files is over the plan's limit. `go_on` hears how much is done, in hundredths, and its `false` ends
    /// the work. The files stay until [`keep_only`](Self::keep_only).
    fn make(&self, order: &VideoOrder, go_on: &dyn Fn(u32) -> bool) -> Result<Made, VideoError>;
    /// Erases the files of every other recording.
    fn keep_only(&self, ids: &[RecordingId]);
}
