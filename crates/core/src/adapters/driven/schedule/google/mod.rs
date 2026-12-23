//! The user's primary Google calendar, read only.
//!
//! The sign-in is Google's for desktop apps: the browser asks the user, and the answer comes back to a
//! port this computer opened on itself. The shape follows meeting-assistant's; see NOTICE.

mod consent;
mod events;

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::Deserialize;

use crate::adapters::driven::recording_store::folder::replace_private;
use crate::adapters::driven::storage_error;
use crate::domain::schedule::ScheduledMeeting;
use crate::domain::EpochMs;
use crate::ports::driven::clock::Clock;
use crate::ports::driven::schedule::{Schedule, ScheduleError};

/// Asks for a new token this long before Google says the old one ends.
const EXPIRY_MARGIN_MS: i64 = 60_000;
/// 250 events a page: a day never fills one, so this only ends a loop that Google keeps going.
const PAGES: usize = 5;

/// The "Desktop app" client from Google's console, as its `client_secret_….json` holds it. Google does
/// not treat the secret of a desktop client as one.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GoogleClient {
    pub client_id: String,
    pub client_secret: String,
}

impl GoogleClient {
    pub fn from_file(bytes: &[u8]) -> Option<Self> {
        #[derive(Deserialize)]
        struct File {
            installed: GoogleClient,
        }
        serde_json::from_slice::<File>(bytes).ok().map(|file| file.installed)
    }
}

#[derive(Debug, Clone)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    pub events: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            authorize: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            events: "https://www.googleapis.com/calendar/v3/calendars/primary/events".into(),
        }
    }
}

struct Access {
    token: String,
    until: EpochMs,
}

pub struct GoogleSchedule<C: Clock> {
    /// The file the client comes in. Read at each use, so putting it there needs no restart.
    client_file: PathBuf,
    /// Holds the refresh token, readable by the user alone.
    token_file: PathBuf,
    endpoints: Endpoints,
    clock: C,
    access: Mutex<Option<Access>>,
    http: ureq::Agent,
}

#[derive(Deserialize)]
struct Granted {
    access_token: String,
    expires_in: i64,
    refresh_token: Option<String>,
}

impl<C: Clock> GoogleSchedule<C> {
    pub fn new(client_file: PathBuf, token_file: PathBuf, endpoints: Endpoints, clock: C) -> Self {
        let http = ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).build();
        Self { client_file, token_file, endpoints, clock, access: Mutex::new(None), http }
    }

    /// Whether the client's file is there, without which nobody can sign in.
    pub fn configured(&self) -> bool {
        self.client().is_ok()
    }

    fn client(&self) -> Result<GoogleClient, ScheduleError> {
        let bytes = std::fs::read(&self.client_file).map_err(|_| ScheduleError::NotConnected)?;
        GoogleClient::from_file(&bytes).ok_or(ScheduleError::NotConnected)
    }

    fn refresh_token(&self) -> Option<String> {
        std::fs::read_to_string(&self.token_file).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
    }

    fn grant(&self, form: &[(&str, &str)]) -> Result<String, ScheduleError> {
        let granted: Granted = match self.http.post(&self.endpoints.token).send_form(form) {
            Ok(response) => response.into_json().map_err(|e| ScheduleError::Unreachable(e.to_string()))?,
            // 400 `invalid_grant` is how Google says the user took the permission back.
            Err(ureq::Error::Status(400 | 401, _)) => return Err(ScheduleError::Refused),
            Err(error) => return Err(unreachable(error)),
        };
        // Google changes the refresh token for some clients. Losing the new one would look, a day later,
        // as if the user had taken the permission back.
        if let Some(refresh) = &granted.refresh_token {
            replace_private(&self.token_file, refresh.as_bytes())
                .map_err(|e| ScheduleError::Unreachable(e.to_string()))?;
        }
        let until = self.clock.now() + granted.expires_in * 1000 - EXPIRY_MARGIN_MS;
        *self.access.lock().expect("the token's lock") = Some(Access { token: granted.access_token.clone(), until });
        Ok(granted.access_token)
    }

    fn access_token(&self) -> Result<String, ScheduleError> {
        let kept = self.access.lock().expect("the token's lock");
        if let Some(access) = kept.as_ref().filter(|access| self.clock.now() < access.until) {
            return Ok(access.token.clone());
        }
        drop(kept);
        let client = self.client()?;
        let refresh = self.refresh_token().ok_or(ScheduleError::NotConnected)?;
        self.grant(&[
            ("client_id", &client.client_id),
            ("client_secret", &client.client_secret),
            ("refresh_token", &refresh),
            ("grant_type", "refresh_token"),
        ])
    }

    fn page(&self, from: EpochMs, to: EpochMs, page: Option<&str>) -> Result<events::Page, ScheduleError> {
        #[allow(clippy::result_large_err)] // `ureq`'s own error, looked at right here.
        let ask = |token: &str| {
            let mut request = self
                .http
                .get(&self.endpoints.events)
                .set("Authorization", &format!("Bearer {token}"))
                .query("singleEvents", "true")
                .query("orderBy", "startTime")
                .query("maxResults", "250")
                .query("timeMin", &events::rfc3339(from))
                .query("timeMax", &events::rfc3339(to));
            if let Some(page) = page {
                request = request.query("pageToken", page);
            }
            request.call()
        };
        let mut answer = ask(&self.access_token()?);
        // Once: a token can be dead before its time, and a permission taken back stays so.
        if matches!(answer, Err(ureq::Error::Status(401, _))) {
            *self.access.lock().expect("the token's lock") = None;
            answer = ask(&self.access_token()?);
        }
        match answer {
            Ok(response) => response.into_json().map_err(|e| ScheduleError::Unreachable(e.to_string())),
            Err(ureq::Error::Status(401, _)) => Err(ScheduleError::Refused),
            Err(error) => Err(unreachable(error)),
        }
    }
}

impl<C: Clock> Schedule for GoogleSchedule<C> {
    fn connected(&self) -> bool {
        self.refresh_token().is_some()
    }

    fn connect(&self, show: &dyn Fn(&str)) -> Result<(), ScheduleError> {
        let client = self.client()?;
        let asking = consent::Asking::open(&self.endpoints.authorize, &client.client_id)?;
        show(&asking.address);
        let code = asking.answer(Duration::from_secs(300))?;
        self.grant(&[
            ("code", &code),
            ("client_id", &client.client_id),
            ("client_secret", &client.client_secret),
            ("redirect_uri", &asking.redirect),
            ("code_verifier", &asking.verifier),
            ("grant_type", "authorization_code"),
        ])?;
        self.connected().then_some(()).ok_or(ScheduleError::Refused)
    }

    fn disconnect(&self) -> Result<(), ScheduleError> {
        *self.access.lock().expect("the token's lock") = None;
        match std::fs::remove_file(&self.token_file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(ScheduleError::Unreachable(storage_error(e).to_string()))
            }
            _ => Ok(()),
        }
    }

    fn between(&self, from: EpochMs, to: EpochMs) -> Result<Vec<ScheduledMeeting>, ScheduleError> {
        let (mut found, mut next) = (Vec::new(), None);
        for _ in 0..PAGES {
            let page = self.page(from, to, next.as_deref())?;
            found.extend(page.items.into_iter().filter_map(events::Event::into_meeting));
            next = page.next_page_token;
            if next.is_none() {
                break;
            }
        }
        found.sort_by_key(|meeting: &ScheduledMeeting| meeting.start);
        Ok(found)
    }
}

/// ⚠️ Never the address asked, which `ureq` puts in its own message: it can carry the page's token.
fn unreachable(error: ureq::Error) -> ScheduleError {
    ScheduleError::Unreachable(match error {
        ureq::Error::Status(status, _) => format!("it answered {status}"),
        ureq::Error::Transport(transport) => transport.kind().to_string(),
    })
}
