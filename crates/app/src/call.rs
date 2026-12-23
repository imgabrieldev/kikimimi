//! Meet's page: the web view that shows it, what it says to the app, and what the app asks of it.

use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use recorder_core::adapters::driving::desk::Desk;
use recorder_core::domain::feed::FeedEvent;
use recorder_core::ports::driven::meeting_feed::MeetingFeed;
use tauri::utils::config::BackgroundThrottlingPolicy;
use tauri::webview::{NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse, WebviewBuilder};
use tauri::{AppHandle, Manager, State, Url, Webview, WebviewUrl, Wry};

use crate::screens::open_outside;

pub const LABEL: &str = "meet";
pub const MEET: &str = "https://meet.google.com/landing";
const HOST: &str = "meet.google.com";
const PAGE_JS: &str = include_str!("../../../page/dist/page.js");
/// Meet checks for a browser it knows. The engine is Safari's, so it says so, and names the app after it.
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.5 Safari/605.1.15 Kikimimi/0.1";
/// Where the engine keeps the Google session. Another value is another, signed-out session.
const PROFILE: [u8; 16] =
    [0x3C, 0x51, 0xD0, 0x0E, 0x9A, 0x47, 0x4B, 0x62, 0xA1, 0x7D, 0x52, 0xF4, 0x0B, 0x8E, 0x66, 0x01];

enum Said {
    Event(FeedEvent),
    Piece { track: String, seq: u64, bytes: Vec<u8> },
    Lost,
}

/// What the page said, handled in the order it came and off the main thread, which never waits for the disk.
pub struct Inbox(Mutex<Sender<Said>>);

impl Inbox {
    pub fn open(desk: Arc<Desk>) -> Self {
        let (sender, receiver) = channel();
        thread::spawn(move || {
            for said in receiver {
                match said {
                    Said::Event(event) => desk.event(event),
                    Said::Piece { track, seq, bytes } => desk.piece(&track, seq, &bytes),
                    Said::Lost => desk.page_lost(),
                }
            }
        });
        Self(Mutex::new(sender))
    }

    fn put(&self, said: Said) -> Result<(), String> {
        self.0.lock().expect("the inbox's lock").send(said).map_err(|e| e.to_string())
    }
}

// Neither command is async: Tauri then calls them one after the other, in the order the page did.
#[tauri::command]
pub fn feed_event(event: FeedEvent, inbox: State<'_, Inbox>) -> Result<(), String> {
    inbox.put(Said::Event(event))
}

#[tauri::command]
pub fn feed_piece(track: String, seq: u64, data: &str, inbox: State<'_, Inbox>) -> Result<(), String> {
    let bytes = STANDARD.decode(data).map_err(|e| e.to_string())?;
    inbox.put(Said::Piece { track, seq, bytes })
}

/// Asks the script in the page.
pub struct PageFeed(pub AppHandle);

impl PageFeed {
    /// Opens a meeting by its card on Meet's first page.
    pub fn join(&self, card: &str) {
        self.ask(&format!("join({})", serde_json::json!(card)));
    }

    fn ask(&self, call: &str) {
        if let Some(page) = self.0.get_webview(LABEL) {
            let _ = page.eval(format!("window.__recorder && window.__recorder.{call}"));
        }
    }
}

impl MeetingFeed for PageFeed {
    fn begin(&self) {
        self.ask("begin()");
    }

    fn caption_language(&self, language: &str) {
        self.ask(&format!("captionLanguage({})", serde_json::json!(language)));
    }

    fn end(&self) {
        self.ask("end()");
    }

    fn check(&self, track: &str) {
        self.ask(&format!("check({})", serde_json::json!(track)));
    }
}

fn is_meet(url: &Url) -> bool {
    url.scheme() == "https" && url.host_str() == Some(HOST)
}

/// A link that wants a window of its own: Meet's pages and the sign-in's stay in the call's web view,
/// since the session is there, and everything else opens in the user's browser.
fn stays_inside(url: &Url) -> bool {
    is_meet(url) || (url.scheme() == "https" && url.host_str() == Some("accounts.google.com"))
}

pub fn webview(app: &AppHandle) -> WebviewBuilder<Wry> {
    let for_links = app.clone();
    WebviewBuilder::new(LABEL, WebviewUrl::External(MEET.parse().expect("Meet's address")))
        .user_agent(USER_AGENT)
        .profile_identifier(PROFILE)
        .initialization_script(PAGE_JS)
        // The call goes on, and is recorded, with another tab over it.
        .background_throttling(BackgroundThrottlingPolicy::Disabled)
        .on_page_load(|webview, load| {
            if matches!(load.event(), PageLoadEvent::Started) {
                lost(&webview);
            }
        })
        .on_permission_request(|webview, kind| {
            let asked = matches!(kind, PermissionKind::Microphone | PermissionKind::Camera);
            if asked && webview.url().is_ok_and(|url| is_meet(&url)) {
                PermissionResponse::Allow
            } else {
                PermissionResponse::Deny
            }
        })
        .on_new_window(move |url, _| {
            if stays_inside(&url) {
                go(&for_links, &url);
            } else if matches!(url.scheme(), "https" | "http") {
                open_outside(url.as_str());
            }
            NewWindowResponse::Deny
        })
}

/// The page and its recorders are gone.
pub fn lost(webview: &Webview) {
    let _ = webview.state::<Inbox>().put(Said::Lost);
}

/// Opens an address in the call's web view.
pub fn go(app: &AppHandle, url: &Url) {
    if let Some(page) = app.get_webview(LABEL) {
        let _ = page.navigate(url.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_googles_own_pages_stay_in_the_calls_web_view() {
        let stays = |link: &str| stays_inside(&link.parse().unwrap());
        assert!(stays("https://meet.google.com/abc-defg-hij"));
        assert!(stays("https://accounts.google.com/signin"));
        assert!(!stays("http://meet.google.com/abc-defg-hij"));
        assert!(!stays("https://meet.google.com.example.com/"));
        assert!(!stays("https://docs.google.com/document/d/1"));
    }
}
