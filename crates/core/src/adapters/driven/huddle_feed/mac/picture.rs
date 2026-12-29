//! The pictures of one of Slack's windows, as macOS draws it: also while other windows lie on top of it. macOS says in its
//! menu bar that this app films, and the user can end it there.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{ptr, slice};

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_core_foundation::CFString;
use objc2_core_media::{CMSampleBuffer, CMTime, CMTimeFlags};
use objc2_core_video::{
    kCVImageBufferYCbCrMatrix_ITU_R_709_2, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, CVPixelBuffer,
    CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight,
    CVPixelBufferGetHeightOfPlane, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSError, NSObject, NSObjectProtocol};
use objc2_screen_capture_kit::{
    SCContentFilter, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput,
    SCStreamOutputType, SCWindow,
};

use super::super::film::{Camera, Glance, PACE};
use super::super::frame::{black, Cut, Drawn, Rows, Scene};
use crate::domain::video::Size;

/// How long macOS may take to say which windows there are, and to begin.
const PATIENCE: Duration = Duration::from_secs(5);
/// How many pictures macOS may have on their way at once. With fewer it leaves some out.
const ON_THEIR_WAY: isize = 4;
/// What macOS says when the user ended it in the menu bar, or never allowed it.
const BY_THE_USER: [isize; 2] = [-3817, -3801];

/// What the last picture shows, for whoever comes for it.
struct Shown {
    cut: Cut,
    picture: Vec<u8>,
    glance: Glance,
}

/// Films one window until it is dropped.
pub struct Film {
    stream: Retained<SCStream>,
    shown: Arc<Mutex<Shown>>,
}

struct Told {
    shown: Arc<Mutex<Shown>>,
}

define_class!(
    // SAFETY: NSObject asks nothing of who comes from it, and this one is not dropped in any way of its own.
    #[unsafe(super(NSObject))]
    #[ivars = Told]
    struct Listener;

    // SAFETY: it asks for nothing.
    unsafe impl NSObjectProtocol for Listener {}

    // SAFETY: the method has the form that the protocol says.
    unsafe impl SCStreamOutput for Listener {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn gives(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            // SAFETY: any sample can be asked for its picture. One that says that nothing moved has none.
            let picture = unsafe { sample.image_buffer() }.filter(|_| kind == SCStreamOutputType::Screen);
            let Some(picture) = picture else { return };
            let mut shown = self.ivars().shown.lock().expect("the picture's lock");
            let Shown { cut, picture: drawn, glance } = &mut *shown;
            if with_drawn(&picture, |window| cut.draw(window, drawn)) {
                *glance = Glance::Moved;
            }
        }
    }

    // SAFETY: the method has the form that the protocol says.
    unsafe impl SCStreamDelegate for Listener {
        #[unsafe(method(stream:didStopWithError:))]
        fn ends(&self, _stream: &SCStream, error: &NSError) {
            let is_by_user = BY_THE_USER.contains(&error.code());
            let glance = if is_by_user { Glance::Refused } else { Glance::Over };
            self.ivars().shown.lock().expect("the picture's lock").glance = glance;
        }
    }
);

impl Listener {
    fn new(shown: Arc<Mutex<Shown>>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Told { shown });
        // SAFETY: it is NSObject's own, which takes nothing.
        unsafe { msg_send![super(this), init] }
    }
}

/// Lets somebody read a picture where macOS has it. `false` when it cannot be read.
fn with_drawn(picture: &CVPixelBuffer, read: impl FnOnce(&Drawn) -> bool) -> bool {
    let only_read = CVPixelBufferLockFlags::ReadOnly;
    // SAFETY: it is let go of below, with the same words.
    if unsafe { CVPixelBufferLockBaseAddress(picture, only_read) } != 0 {
        return false;
    }
    let rows = |plane: usize| {
        let each = CVPixelBufferGetBytesPerRowOfPlane(picture, plane);
        let first = CVPixelBufferGetBaseAddressOfPlane(picture, plane).cast::<u8>();
        let bytes = if first.is_null() {
            &[][..]
        } else {
            // SAFETY: the plane has so many rows of so many bytes, and stays where it is while the picture is locked.
            unsafe { slice::from_raw_parts(first, each * CVPixelBufferGetHeightOfPlane(picture, plane)) }
        };
        Rows { bytes, each }
    };
    let size = Size { width: CVPixelBufferGetWidth(picture) as u32, height: CVPixelBufferGetHeight(picture) as u32 };
    let is_read = read(&Drawn { size, light: rows(0), colour: rows(1) });
    // SAFETY: it was locked above, and nobody has what is in it any more.
    unsafe { CVPixelBufferUnlockBaseAddress(picture, only_read) };
    is_read
}

/// macOS hands these to whichever thread it likes, and nothing in them is bound to one.
struct Sent<T>(T);

// SAFETY: a window that ScreenCaptureKit tells of never changes, and its object can be used from any thread.
unsafe impl<T> Send for Sent<T> {}

/// The window with that number.
fn window(number: u32) -> Option<Retained<SCWindow>> {
    let (tell, told): (Sender<Option<Sent<_>>>, Receiver<_>) = channel();
    let answered = RcBlock::new(move |content: *mut SCShareableContent, _: *mut NSError| {
        // SAFETY: it is there for as long as the block runs, or it is null.
        let windows = unsafe { content.as_ref().map(|content| content.windows()) };
        // SAFETY: a window can always be asked for its number.
        let is_it = |window: &Retained<SCWindow>| unsafe { window.windowID() } == number;
        let _ = tell.send(windows.and_then(|windows| windows.to_vec().into_iter().find(is_it)).map(Sent));
    });
    // SAFETY: the block is copied before this returns.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, false, &answered,
        );
    }
    told.recv_timeout(PATIENCE).ok()?.map(|window| window.0)
}

fn configuration(drawn: Size) -> Retained<SCStreamConfiguration> {
    let interval = CMTime { value: 1, timescale: PACE as i32, flags: CMTimeFlags::Valid, epoch: 0 };
    // SAFETY: these are plain settings, and all of them are there since macOS 14.
    unsafe {
        let how = SCStreamConfiguration::new();
        how.setWidth(drawn.width as usize);
        how.setHeight(drawn.height as usize);
        how.setMinimumFrameInterval(interval);
        how.setPixelFormat(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange);
        how.setColorMatrix(kCVImageBufferYCbCrMatrix_ITU_R_709_2);
        how.setQueueDepth(ON_THEIR_WAY);
        how.setShowsCursor(false);
        // A small window is drawn as large as a large one, and in its own shape.
        how.setScalesToFit(true);
        how.setPreservesAspectRatio(true);
        how.setIgnoreShadowsSingleWindow(true);
        how
    }
}

impl Camera for Film {
    fn aim(scene: &Scene) -> Option<Self> {
        let window = window(scene.window)?;
        let cut = Cut::of(scene);
        let shown = Arc::new(Mutex::new(Shown { cut, picture: black(), glance: Glance::Still }));
        let listener = Listener::new(shown.clone());
        let (tell, told) = channel();
        let begun = RcBlock::new(move |error: *mut NSError| {
            let _ = tell.send(error.is_null());
        });
        let output = ProtocolObject::from_ref(&*listener);
        // SAFETY: the stream keeps the filter, the settings and its listener for as long as it needs them, and the block is
        // copied before this returns.
        let stream = unsafe {
            let filter = SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window);
            let delegate = Some(ProtocolObject::from_ref(&*listener));
            let (stream, how) = (SCStream::alloc(), configuration(cut.drawn));
            let stream = SCStream::initWithFilter_configuration_delegate(stream, &filter, &how, delegate);
            let queue = DispatchQueue::new("huddle.window", None);
            stream.addStreamOutput_type_sampleHandlerQueue_error(output, SCStreamOutputType::Screen, Some(&queue)).ok()?;
            stream.startCaptureWithCompletionHandler(Some(&begun));
            stream
        };
        let film = Self { stream, shown };
        told.recv_timeout(PATIENCE).ok().filter(|has_begun| *has_begun)?;
        Some(film)
    }

    fn glance(&mut self, picture: &mut Vec<u8>) -> Glance {
        let mut shown = self.shown.lock().expect("the picture's lock");
        if shown.glance == Glance::Moved {
            picture.clone_from(&shown.picture);
            return std::mem::replace(&mut shown.glance, Glance::Still);
        }
        shown.glance
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        // SAFETY: a stream that has not begun, or is over already, says so to nobody.
        unsafe { self.stream.stopCaptureWithCompletionHandler(None) };
    }
}
