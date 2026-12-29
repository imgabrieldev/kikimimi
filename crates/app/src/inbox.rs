//! What the accounts' pages say, handled in the order it came and off the main thread, which never waits for the disk nor
//! for the desk.

use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use recorder_core::adapters::driving::desk::Desk;
use recorder_core::domain::account::AccountId;
use recorder_core::domain::feed::FeedEvent;
use recorder_core::domain::pages::{Landed, Page};
use recorder_core::domain::portrait::MOST_BYTES;
use tauri::{State, Webview};

use crate::pages::page_of;

pub enum Said {
    Event(Page, FeedEvent),
    Piece {
        from: AccountId,
        track: String,
        seq: u64,
        bytes: Vec<u8>,
    },
    Portrait {
        from: AccountId,
        name: String,
        bytes: Vec<u8>,
    },
    /// The page and its recorders are gone.
    Lost(AccountId),
    Landed(Page, Landed),
    SignInClosed(AccountId),
}

pub struct Inbox(Mutex<Sender<Said>>);

impl Inbox {
    pub fn open(desk: Arc<Desk>) -> Self {
        let (sender, receiver) = channel();
        thread::spawn(move || {
            for said in receiver {
                match said {
                    Said::Event(from, event) => desk.event(from, event),
                    Said::Piece { from, track, seq, bytes } => desk.piece(from, &track, seq, &bytes),
                    Said::Portrait { from, name, bytes } => desk.portrait(from, &name, &bytes),
                    Said::Lost(from) => desk.page_lost(from),
                    Said::Landed(page, landed) => desk.landed(page, landed),
                    Said::SignInClosed(id) => desk.sign_in_closed(id),
                }
            }
        });
        Self(Mutex::new(sender))
    }

    pub fn put(&self, said: Said) -> Result<(), String> {
        self.0.lock().expect("the inbox's lock").send(said).map_err(|e| e.to_string())
    }
}

// None of the commands is async: Tauri then calls them one after the other, in the order the page did.
#[tauri::command]
pub fn feed_event(event: FeedEvent, webview: Webview, inbox: State<'_, Inbox>) -> Result<(), String> {
    let from = page_of(webview.label()).ok_or("that is not an account's page")?;
    inbox.put(Said::Event(from, event))
}

#[tauri::command]
pub fn feed_piece(
    track: String,
    seq: u64,
    data: &str,
    webview: Webview,
    inbox: State<'_, Inbox>,
) -> Result<(), String> {
    let Some(Page::Own(from)) = page_of(webview.label()) else { return Err("no call is recorded there".into()) };
    let bytes = STANDARD.decode(data).map_err(|e| e.to_string())?;
    inbox.put(Said::Piece { from, track, seq, bytes })
}

#[tauri::command]
pub fn feed_portrait(name: String, data: &str, webview: Webview, inbox: State<'_, Inbox>) -> Result<(), String> {
    let Some(Page::Own(from)) = page_of(webview.label()) else { return Err("no call is recorded there".into()) };
    if data.len() > MOST_BYTES * 2 {
        return Err("that is no small picture".into());
    }
    let bytes = STANDARD.decode(data).map_err(|e| e.to_string())?;
    inbox.put(Said::Portrait { from, name, bytes })
}
