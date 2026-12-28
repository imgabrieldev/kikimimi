//! The accounts' pages: a web view in the window for each one that is open, and a window of its own for a sign-in. Each
//! account has a session that no other one's page sees.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use recorder_core::adapters::driving::desk::Desk;
use recorder_core::domain::account::AccountId;
use recorder_core::domain::language::Language;
use recorder_core::domain::pages::{Landed, Page, Place};
use recorder_core::ports::driven::account_pages::{AccountPages, PageError};
use recorder_core::ports::driven::meeting_feed::MeetingFeed;
use tauri::utils::config::BackgroundThrottlingPolicy;
use tauri::webview::{NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse, WebviewBuilder};
use tauri::{AppHandle, Manager, Url, Webview, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry};

use crate::inbox::{Inbox, Said};
use crate::screens::open_outside;
use crate::shell;

const HOME: &str = "https://meet.google.com/landing";
const NEW_CALL: &str = "https://meet.google.com/new";
const SIGN_IN: &str = "https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fmeet.google.com%2Flanding";
const SIGN_OUT: &str = "https://accounts.google.com/Logout";
const HOST: &str = "meet.google.com";
const PAGE_JS: &str = include_str!("../../../page/dist/page.js");
/// Meet checks for a browser it knows. The engine is Safari's, so it says so, and names the app after it.
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.5 Safari/605.1.15 Kikimimi/0.1";
/// Where the engine keeps the session of the first account. The last four bytes are a number, and the ones after it are
/// the other accounts'.
const PROFILE: [u8; 16] =
    [0x3C, 0x51, 0xD0, 0x0E, 0x9A, 0x47, 0x4B, 0x62, 0xA1, 0x7D, 0x52, 0xF4, 0x0B, 0x8E, 0x66, 0x01];

/// How long Google's sign-out page has to end the session before what it left here is erased.
const SIGNING_OUT: Duration = Duration::from_secs(5);
/// The engine erases in the background and does not say when it ends.
const ERASING: Duration = Duration::from_secs(2);

fn label(id: AccountId) -> String {
    format!("account-{}", id.0)
}

fn sign_in_label(id: AccountId) -> String {
    format!("sign-in-{}", id.0)
}

/// Which page a web view shows, by its label.
pub fn page_of(label: &str) -> Option<Page> {
    let number = |before: &str| label.strip_prefix(before)?.parse().ok().map(AccountId);
    number("account-").map(Page::Own).or_else(|| number("sign-in-").map(Page::SignIn))
}

fn profile(id: AccountId) -> [u8; 16] {
    let mut profile = PROFILE;
    let (_, last) = profile.split_at_mut(12);
    let first = u32::from_be_bytes([PROFILE[12], PROFILE[13], PROFILE[14], PROFILE[15]]);
    last.copy_from_slice(&first.wrapping_add(id.0 - AccountId::FIRST.0).to_be_bytes());
    profile
}

fn address(of: &str) -> Url {
    of.parse().expect("an address of the service")
}

fn is_meet(url: &Url) -> bool {
    url.scheme() == "https" && url.host_str() == Some(HOST)
}

/// A link that wants a window of its own: Meet's pages and the sign-in's stay in the web view, since the session is
/// there, and everything else opens in the user's browser.
fn stays_inside(url: &Url) -> bool {
    is_meet(url) || (url.scheme() == "https" && url.host_str() == Some("accounts.google.com"))
}

pub struct WebPages {
    app: AppHandle,
    /// Whose page is in the call's tab.
    shown: Mutex<Option<AccountId>>,
    /// Whose page the recorder asks: the last one that was in the call's tab.
    calling: Mutex<Option<AccountId>>,
    /// The meetings to open by their cards, once the first page is there.
    cards: Mutex<BTreeMap<AccountId, String>>,
}

impl WebPages {
    pub fn new(app: AppHandle) -> Self {
        Self { app, shown: Mutex::default(), calling: Mutex::default(), cards: Mutex::default() }
    }

    pub fn shown(&self) -> Option<AccountId> {
        *self.shown.lock().expect("the lock of what is shown")
    }

    fn cards(&self) -> MutexGuard<'_, BTreeMap<AccountId, String>> {
        self.cards.lock().expect("the cards' lock")
    }

    /// The web views of the accounts, wherever they are now.
    pub fn views(&self) -> Vec<(AccountId, Webview)> {
        let own = |(label, view): (String, Webview)| match page_of(&label) {
            Some(Page::Own(id)) => Some((id, view)),
            _ => None,
        };
        self.app.webviews().into_iter().filter_map(own).collect()
    }

    fn ask(&self, call: &str) {
        let calling = *self.calling.lock().expect("the lock of who is calling");
        if let Some(page) = calling.and_then(|id| self.app.get_webview(&label(id))) {
            let _ = page.eval(format!("window.__recorder && window.__recorder.{call}"));
        }
    }

    fn go(&self, id: AccountId, url: Url) -> Result<(), PageError> {
        match self.app.get_webview(&label(id)) {
            Some(page) => page.navigate(url).map_err(broken),
            None => shell::add_out_of_sight(&self.app, self.web_view(id, url)).map_err(broken),
        }
    }

    fn web_view(&self, id: AccountId, url: Url) -> WebviewBuilder<Wry> {
        let for_links = self.app.clone();
        let view = WebviewBuilder::new(label(id), WebviewUrl::External(url))
            .user_agent(USER_AGENT)
            .profile_identifier(profile(id))
            .initialization_script(PAGE_JS)
            // Nobody asked to type in it. The one in the call's tab gets the keys when it is shown.
            .focused(false)
            // The call goes on, and is recorded, with another tab in front of it.
            .background_throttling(BackgroundThrottlingPolicy::Disabled)
            .on_page_load(|view, load| loaded(&view, load.url(), load.event()))
            .on_permission_request(|view, kind| {
                let asked = matches!(kind, PermissionKind::Microphone | PermissionKind::Camera);
                if asked && view.url().is_ok_and(|url| is_meet(&url)) {
                    PermissionResponse::Allow
                } else {
                    PermissionResponse::Deny
                }
            })
            .on_new_window(move |url, _| {
                if let Some(page) = for_links.get_webview(&label(id)).filter(|_| stays_inside(&url)) {
                    let _ = page.navigate(url);
                } else {
                    elsewhere(&url);
                }
                NewWindowResponse::Deny
            });
        // Only the Mac's engine knows a session by its number.
        match session_folder(&self.app, id) {
            Some(folder) => view.data_directory(folder),
            None => view,
        }
    }

    fn sign_in_window(&self, id: AccountId) -> tauri::Result<()> {
        let title = match self.app.state::<Arc<Desk>>().language() {
            Language::English => "Connect a Google account",
            Language::Portuguese => "Conectar uma conta do Google",
        };
        let for_links = self.app.clone();
        let window = WebviewWindowBuilder::new(&self.app, sign_in_label(id), WebviewUrl::External(address(SIGN_IN)))
            .title(title)
            .inner_size(520.0, 720.0)
            .center()
            .user_agent(USER_AGENT)
            .profile_identifier(profile(id))
            .initialization_script(PAGE_JS)
            // A company's own sign-in may be in it. Without an answer here, the engine says yes to whatever a page asks.
            .on_permission_request(|_, _| PermissionResponse::Deny)
            .on_page_load(|window, load| loaded(window.as_ref(), load.url(), load.event()))
            .on_new_window(move |url, _| {
                if let Some(page) = for_links.get_webview(&sign_in_label(id)).filter(|_| stays_inside(&url)) {
                    let _ = page.navigate(url);
                } else {
                    elsewhere(&url);
                }
                NewWindowResponse::Deny
            });
        let window = match session_folder(&self.app, id) {
            Some(folder) => window.data_directory(folder),
            None => window,
        };
        let (window, app) = (window.build()?, self.app.clone());
        window.on_window_event(move |event| {
            // The user's own hand. When the app takes the window away, it is gone without this.
            if matches!(event, WindowEvent::CloseRequested { .. }) {
                let _ = app.state::<Inbox>().put(Said::SignInClosed(id));
            }
        });
        Ok(())
    }
}

fn session_folder(app: &AppHandle, id: AccountId) -> Option<std::path::PathBuf> {
    let data = app.path().app_data_dir().ok().filter(|_| !cfg!(target_os = "macos"))?;
    Some(data.join("sessions").join(id.0.to_string()))
}

fn broken(error: tauri::Error) -> PageError {
    PageError(error.to_string())
}

fn elsewhere(url: &Url) {
    if matches!(url.scheme(), "https" | "http") {
        open_outside(url.as_str());
    }
}

/// On the main thread, which only puts it down for the desk to read.
fn loaded(view: &Webview, url: &Url, event: PageLoadEvent) {
    let Some(page) = page_of(view.label()).filter(|_| matches!(url.scheme(), "https" | "http")) else { return };
    let inbox = view.state::<Inbox>();
    if let (PageLoadEvent::Started, Page::Own(id)) = (event, page) {
        let _ = inbox.put(Said::Lost(id));
    }
    // A session that is renewed passes through the sign-in, and is good from the moment Meet's page comes. Whatever else
    // comes may be on its way there, and counts once it is whole.
    let landed = match (event, page) {
        (PageLoadEvent::Finished, _) if !is_meet(url) => Some(Landed::Outside),
        (PageLoadEvent::Finished, _) => Some(Landed::AtService),
        (PageLoadEvent::Started, Page::Own(_)) if is_meet(url) => Some(Landed::AtService),
        (PageLoadEvent::Started, _) => None,
    };
    if let Some(landed) = landed {
        let _ = inbox.put(Said::Landed(page, landed));
    }
    if let (PageLoadEvent::Finished, Page::Own(id), true) = (event, page, is_meet(url)) {
        if let Some(card) = view.state::<Arc<WebPages>>().cards().remove(&id) {
            let card = serde_json::json!(card);
            let _ = view.eval(format!("window.__recorder && window.__recorder.join({card})"));
        }
    }
}

/// The engine ended the page's process, for want of memory for one. The recording is closed, and a call that goes on gets
/// another one, as after a reload.
#[cfg(target_os = "macos")]
pub fn lost(view: &Webview) {
    if let Some(Page::Own(id)) = page_of(view.label()) {
        let _ = view.state::<Inbox>().put(Said::Lost(id));
    }
    let _ = view.reload();
}

impl AccountPages for WebPages {
    fn open(&self, id: AccountId, place: &Place) -> Result<(), PageError> {
        self.cards().remove(&id);
        let url = match place {
            Place::Home => address(HOME),
            Place::Call(code) => address(&code.link()),
            Place::NewCall => address(NEW_CALL),
            Place::Card(card) => {
                self.cards().insert(id, card.clone());
                address(HOME)
            }
        };
        self.go(id, url)
    }

    fn close(&self, id: AccountId) {
        if let Some(page) = self.app.get_webview(&label(id)) {
            let _ = page.close();
        }
    }

    fn show(&self, id: Option<AccountId>) {
        *self.shown.lock().expect("the lock of what is shown") = id;
        if id.is_some() {
            *self.calling.lock().expect("the lock of who is calling") = id;
        }
        shell::lay_out_again(&self.app, true);
    }

    fn sign_in(&self, id: AccountId) -> Result<(), PageError> {
        match self.app.get_webview_window(&sign_in_label(id)) {
            Some(window) => window.set_focus().map_err(broken),
            None => self.sign_in_window(id).map_err(broken),
        }
    }

    fn end_sign_in(&self, id: AccountId) {
        if let Some(window) = self.app.get_webview_window(&sign_in_label(id)) {
            let _ = window.destroy();
        }
    }

    fn forget(&self, id: AccountId) -> Result<(), PageError> {
        self.go(id, address(SIGN_OUT))?;
        thread::sleep(SIGNING_OUT);
        let page = self.app.get_webview(&label(id)).ok_or_else(|| PageError("its page is gone".into()))?;
        page.clear_all_browsing_data().map_err(broken)?;
        thread::sleep(ERASING);
        page.close().map_err(broken)?;
        // What is left is an empty place. When the engine still holds it, it stays there, and nobody gets that number.
        #[cfg(target_os = "macos")]
        drop(tauri::async_runtime::block_on(self.app.remove_profile(profile(id))));
        if let Some(folder) = session_folder(&self.app, id) {
            let _ = std::fs::remove_dir_all(folder);
        }
        Ok(())
    }
}

/// Asks the script in the page of the call.
impl MeetingFeed for WebPages {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_googles_own_pages_stay_in_the_web_view() {
        let stays = |link: &str| stays_inside(&link.parse().unwrap());
        assert!(stays("https://meet.google.com/abc-defg-hij"));
        assert!(stays("https://accounts.google.com/signin"));
        assert!(!stays("http://meet.google.com/abc-defg-hij"));
        assert!(!stays("https://meet.google.com.example.com/"));
        assert!(!stays("https://docs.google.com/document/d/1"));
    }

    #[test]
    fn a_label_says_whose_page_it_is() {
        assert_eq!(page_of(&label(AccountId(12))), Some(Page::Own(AccountId(12))));
        assert_eq!(page_of(&sign_in_label(AccountId(3))), Some(Page::SignIn(AccountId(3))));
        for other in ["ui", "account-", "account-x", "sign-in", "my-account-1"] {
            assert_eq!(page_of(other), None, "{other}");
        }
    }

    #[test]
    fn each_account_has_a_session_whose_number_never_changes() {
        // WebKit keeps a session under it: with another number everybody would have to sign in again.
        let first: [u8; 16] = *b"\x3C\x51\xD0\x0E\x9A\x47\x4B\x62\xA1\x7D\x52\xF4\x0B\x8E\x66\x01";
        assert_eq!(profile(AccountId::FIRST), first);
        let [two, three] = [profile(AccountId(2)), profile(AccountId(3))];
        assert_eq!((two[..15].to_vec(), two[15], three[15]), (PROFILE[..15].to_vec(), 2, 3));
        assert_eq!(profile(AccountId(256))[14..], [0x67, 0x00], "and it goes on after the last byte is full");
    }
}
