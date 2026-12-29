//! The pictures of one of Slack's windows. macOS draws a window for whoever films the screen that it is on, also where
//! others cover all of it, and Slack goes on drawing in it then. Whoever films the window by itself gets nothing in that case.
//! macOS says in its menu bar and in the window that this app films, and the user can end it there.

use std::io::Write;
use std::slice;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_media::{CMSampleBuffer, CMTime, CMTimeFlags};
use objc2_core_video::{
    kCVImageBufferYCbCrMatrix_ITU_R_709_2, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, CVPixelBuffer,
    CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight,
    CVPixelBufferGetHeightOfPlane, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol};
use objc2_screen_capture_kit::{
    SCContentFilter, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput,
    SCStreamOutputType,
};

use super::super::film::{Camera, Glance, PACE};
use super::super::frame::{black, Area, Cut, Drawn, Rows, Scene};
use crate::domain::video::Size;

/// How long macOS may take to say which windows there are.
const PATIENCE: Duration = Duration::from_secs(2);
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

/// Why there are no pictures is written down, if there is a place for that. Whoever holds the camera only needs to know
/// that it is over.
fn over(error: &NSError) -> Glance {
    let (code, why) = (error.code(), error.localizedDescription());
    let _ = writeln!(std::io::stderr(), "The huddle is not filmed ({code}): {why}");
    if BY_THE_USER.contains(&code) {
        Glance::Refused
    } else {
        Glance::Over
    }
}

/// Films one window until it is dropped.
pub struct Film {
    stream: Retained<SCStream>,
    /// The stream does not keep it, and goes on without anybody who hears of its pictures.
    _listener: Retained<Listener>,
    shown: Arc<Mutex<Shown>>,
}

// SAFETY: a stream can be used from any thread, and what comes of it is behind a lock.
unsafe impl Send for Film {}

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
            self.ivars().shown.lock().expect("the picture's lock").glance = over(error);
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

/// macOS hands it to whichever thread it likes.
struct Sent(Result<Retained<SCShareableContent>, Glance>);

// SAFETY: what ScreenCaptureKit tells of the windows and the screens never changes, and any thread can read it.
unsafe impl Send for Sent {}

/// All windows and screens there are now.
fn content() -> Result<Retained<SCShareableContent>, Glance> {
    let (tell, told) = channel();
    let answered = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
        // SAFETY: each of them is there for as long as the block runs, or it is null.
        let (content, error) = unsafe { (Retained::retain(content), error.as_ref()) };
        let _ = tell.send(Sent(content.ok_or_else(|| error.map_or(Glance::Over, over))));
    });
    // SAFETY: the block is copied before this returns.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, false, &answered,
        );
    }
    told.recv_timeout(PATIENCE).map_or(Err(Glance::Over), |content| content.0)
}

/// Nothing but the huddle's window: on its screen, or by itself when it is on none.
fn filter(scene: &Scene) -> Result<Retained<SCContentFilter>, Glance> {
    let (content, filter) = (content()?, SCContentFilter::alloc());
    // SAFETY: these only read what was told, and make something of it that keeps what it needs.
    unsafe {
        let window = content.windows().to_vec().into_iter().find(|window| window.windowID() == scene.window);
        let window = window.ok_or(Glance::Over)?;
        let Some(screen) = scene.screen else {
            return Ok(SCContentFilter::initWithDesktopIndependentWindow(filter, &window));
        };
        let display = content.displays().to_vec().into_iter().find(|display| display.displayID() == screen.number);
        let windows = NSArray::from_retained_slice(&[window]);
        Ok(SCContentFilter::initWithDisplay_includingWindows(filter, &*display.ok_or(Glance::Over)?, &windows))
    }
}

fn configuration(scene: &Scene, drawn: Size) -> Retained<SCStreamConfiguration> {
    let interval = CMTime { value: 1, timescale: PACE as i32, flags: CMTimeFlags::Valid, epoch: 0 };
    // SAFETY: these are plain settings, and all of them are there since macOS 14.
    unsafe {
        let how = SCStreamConfiguration::new();
        if scene.screen.is_some() {
            let Area { x, y, width, height } = scene.drawn();
            how.setSourceRect(CGRect { origin: CGPoint { x, y }, size: CGSize { width, height } });
        }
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
    fn aim(scene: &Scene) -> Result<Self, Glance> {
        let (filter, cut) = (filter(scene)?, Cut::of(scene));
        let shown = Arc::new(Mutex::new(Shown { cut, picture: black(), glance: Glance::Still }));
        let listener = Listener::new(shown.clone());
        // macOS may put a question to the user first, and nobody waits for that here.
        let film = shown.clone();
        let begun = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: it is there for as long as the block runs, or it is null.
            if let Some(error) = unsafe { error.as_ref() } {
                film.lock().expect("the picture's lock").glance = over(error);
            }
        });
        let queue = DispatchQueue::new("huddle.window", None);
        let output = ProtocolObject::from_ref(&*listener);
        // SAFETY: the stream keeps the filter and the settings for as long as it needs them, its listener is kept with it,
        // and the block is copied before this returns.
        let stream = unsafe {
            let how = configuration(scene, cut.drawn);
            let delegate = Some(ProtocolObject::from_ref(&*listener));
            let stream = SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, &how, delegate);
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(output, SCStreamOutputType::Screen, Some(&queue))
                .map_err(|error| over(&error))?;
            stream.startCaptureWithCompletionHandler(Some(&begun));
            stream
        };
        Ok(Self { stream, _listener: listener, shown })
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
