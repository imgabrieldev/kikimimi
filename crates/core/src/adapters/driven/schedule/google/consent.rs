//! The question in the browser and its answer on a port of this computer.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use sha2::{Digest, Sha256};

use crate::domain::language::Language;
use crate::ports::driven::schedule::ScheduleError;

const SCOPE: &str = "https://www.googleapis.com/auth/calendar.events.readonly";

pub struct Asking {
    pub address: String,
    pub redirect: String,
    /// Proves, when the code is exchanged, that whoever asked is who got the answer.
    pub verifier: String,
    state: String,
    listener: TcpListener,
}

impl Asking {
    pub fn open(authorize: &str, client_id: &str) -> Result<Self, ScheduleError> {
        let no_port = |e: std::io::Error| ScheduleError::Unreachable(format!("no port for the answer: {e}"));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(no_port)?;
        let port = listener.local_addr().map_err(no_port)?.port();
        listener.set_nonblocking(true).map_err(no_port)?;
        let redirect = format!("http://127.0.0.1:{port}");
        let (state, verifier) = (secret()?, secret()?);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        let query = [
            ("client_id", client_id),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            // Both are needed for a token that outlives the hour, also the second time a user agrees.
            ("access_type", "offline"),
            ("prompt", "consent"),
        ];
        let query: Vec<String> = query.iter().map(|(name, value)| format!("{name}={}", escape(value))).collect();
        Ok(Self { address: format!("{authorize}?{}", query.join("&")), redirect, verifier, state, listener })
    }

    /// Waits for the browser to come back. Anything on this computer can knock on the port, so what does
    /// not carry the state is turned away and the wait goes on.
    pub fn answer(&self, patience: Duration, language: Language) -> Result<String, ScheduleError> {
        let deadline = Instant::now() + patience;
        while Instant::now() < deadline {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if let Some(answer) = self.serve(stream, language) {
                        return answer;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => return Err(ScheduleError::Unreachable(e.to_string())),
            }
        }
        Err(ScheduleError::Unreachable("nobody answered in the browser".into()))
    }

    fn serve(&self, mut stream: TcpStream, language: Language) -> Option<Result<String, ScheduleError>> {
        stream.set_nonblocking(false).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let target = request_target(&mut stream)?;
        let answer = read_answer(&target, &self.state);
        let (status, text) = match &answer {
            Some(answer) => ("200 OK", said(answer.is_ok(), language)),
            None => ("404 Not Found", ""),
        };
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
            text.len()
        );
        answer
    }
}

/// What the browser shows when the user comes back from Google.
fn said(connected: bool, language: Language) -> &'static str {
    match (language, connected) {
        (Language::English, true) => "The calendar is connected. You can close this tab.",
        (Language::English, false) => "The calendar was not connected. You can close this tab.",
        (Language::Portuguese, true) => "Agenda conectada. Pode fechar esta aba.",
        (Language::Portuguese, false) => "A agenda não foi conectada. Pode fechar esta aba.",
    }
}

/// `/?code=…` out of the request's first line.
fn request_target(stream: &mut TcpStream) -> Option<String> {
    let (mut request, mut buffer) = (Vec::new(), [0; 1024]);
    while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < 16 * 1024 {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => request.extend_from_slice(&buffer[..read]),
        }
    }
    let request = String::from_utf8_lossy(&request);
    let mut words = request.lines().next()?.split(' ');
    (words.next()? == "GET").then(|| words.next().map(str::to_string))?
}

fn read_answer(target: &str, state: &str) -> Option<Result<String, ScheduleError>> {
    let query = target.split_once('?')?.1;
    let value = |name: &str| {
        query.split('&').filter_map(|pair| pair.split_once('=')).find(|(n, _)| *n == name).map(|(_, v)| unescape(v))
    };
    if value("state").as_deref() != Some(state) {
        return None;
    }
    Some(value("code").filter(|code| !code.is_empty()).ok_or(ScheduleError::Refused))
}

fn secret() -> Result<String, ScheduleError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| ScheduleError::Unreachable(e.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn escape(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn unescape(text: &str) -> String {
    let (bytes, mut out, mut at) = (text.as_bytes(), Vec::new(), 0);
    while at < bytes.len() {
        let coded =
            bytes.get(at + 1..at + 3).and_then(|h| std::str::from_utf8(h).ok()).map(|h| u8::from_str_radix(h, 16));
        match (bytes[at], coded) {
            (b'%', Some(Ok(byte))) => {
                out.push(byte);
                at += 3;
                continue;
            }
            (b'+', _) => out.push(b' '),
            (byte, _) => out.push(byte),
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_without_the_state_is_not_an_answer() {
        assert_eq!(read_answer("/?code=stolen&state=other", "mine"), None);
        assert_eq!(read_answer("/?code=stolen", "mine"), None);
        assert_eq!(read_answer("/favicon.ico", "mine"), None);
        assert_eq!(read_answer("/?state=mine&code=4%2F0Ab", "mine"), Some(Ok("4/0Ab".into())));
    }

    #[test]
    fn a_user_who_says_no_is_heard() {
        assert_eq!(read_answer("/?error=access_denied&state=mine", "mine"), Some(Err(ScheduleError::Refused)));
    }

    #[test]
    fn the_browser_says_how_it_went_in_the_users_language() {
        let shown = |language, query: &'static str| {
            let asking = Asking::open("https://browser.example/auth", "me").unwrap();
            let (address, state) = (asking.redirect.trim_start_matches("http://").to_string(), asking.state.clone());
            let browser = std::thread::spawn(move || {
                let (mut stream, mut answer) = (TcpStream::connect(address).unwrap(), String::new());
                write!(stream, "GET /?{query}&state={state} HTTP/1.1\r\n\r\n").unwrap();
                stream.read_to_string(&mut answer).unwrap();
                answer
            });
            let _ = asking.answer(Duration::from_secs(5), language);
            browser.join().unwrap()
        };
        assert!(shown(Language::English, "code=1").ends_with("The calendar is connected. You can close this tab."));
        assert!(shown(Language::Portuguese, "code=1").ends_with("Agenda conectada. Pode fechar esta aba."));
        assert!(shown(Language::Portuguese, "error=no").ends_with("A agenda não foi conectada. Pode fechar esta aba."));
    }

    #[test]
    fn escaping_goes_there_and_back() {
        let text = "a b/c?d=é&%";
        assert_eq!(unescape(&escape(text)), text);
        assert_eq!(unescape("100%"), "100%");
    }
}
