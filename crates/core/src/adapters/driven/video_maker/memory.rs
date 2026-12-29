use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::domain::faces::Face;
use crate::domain::outbox::Trouble;
use crate::domain::recording::{CameraOff, RecordingId};
use crate::domain::video::{Plan, Stretch};
use crate::ports::driven::video_maker::{Made, VideoError, VideoMaker, VideoOrder};
use crate::ports::driven::Content;

/// The largest file it gives.
const MOST_BYTES: u64 = 32 * 1024 * 1024;

/// Files with nothing to see in them, as large as a real one may be.
#[derive(Default)]
pub struct MemoryVideoMaker {
    missing: AtomicBool,
    /// What the next video meets. After it everything works again.
    trouble: Mutex<Option<Trouble>>,
    /// What it was asked to make last, for each recording it keeps.
    pub made: Mutex<BTreeMap<RecordingId, Asked>>,
    /// What it finds in the cameras of every recording.
    pub cameras_off: Mutex<Vec<CameraOff>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub plan: Plan,
    pub faces: Vec<Face>,
    pub own_voice: Vec<Stretch>,
    pub when: String,
}

impl MemoryVideoMaker {
    /// A computer without the tool.
    pub fn missing() -> Self {
        Self { missing: AtomicBool::new(true), ..Self::default() }
    }

    pub fn install(&self) {
        self.missing.store(false, Ordering::Relaxed);
    }

    pub fn fail_next(&self, why: Trouble) {
        *self.trouble.lock().expect("the trouble's lock") = Some(why);
    }
}

impl VideoMaker for MemoryVideoMaker {
    fn can_make(&self) -> bool {
        !self.missing.load(Ordering::Relaxed)
    }

    fn make(&self, order: &VideoOrder, go_on: &dyn Fn(u32) -> bool) -> Result<Made, VideoError> {
        if !self.can_make() {
            return Err(VideoError::Failed(Trouble::NoTool));
        }
        if ![0, 50, 100].into_iter().all(go_on) {
            return Err(VideoError::Stopped);
        }
        if let Some(why) = self.trouble.lock().expect("the trouble's lock").take() {
            return Err(VideoError::Failed(why));
        }
        let mut made = self.made.lock().expect("the videos' lock");
        let VideoOrder { recording, faces, own_voice, when, plan, .. } = order;
        let (faces, own_voice) = (faces.to_vec(), own_voice.to_vec());
        let asked = Asked { plan: (*plan).clone(), faces, own_voice, when: when.to_string() };
        made.insert(recording.id.clone(), asked);
        let size = order.plan.limit.min(MOST_BYTES) as usize;
        let files = order.plan.parts.iter().map(|_| Content::Here(vec![0; size])).collect();
        Ok(Made { files, cameras_off: self.cameras_off.lock().expect("the cameras' lock").clone() })
    }

    fn keep_only(&self, ids: &[RecordingId]) {
        self.made.lock().expect("the videos' lock").retain(|id, _| ids.contains(id));
    }
}
