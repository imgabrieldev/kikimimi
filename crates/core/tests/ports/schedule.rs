use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::schedule::google::{Endpoints, GoogleSchedule};
use recorder_core::adapters::driven::schedule::memory::MemorySchedule;
use recorder_core::domain::language::Language;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::schedule::ScheduledMeeting;
use recorder_core::ports::driven::schedule::{Schedule, ScheduleError};

use super::START;

const HOUR: i64 = 3_600_000;

fn weekly() -> ScheduledMeeting {
    ScheduledMeeting {
        title: "Weekly".into(),
        start: START,
        end: START + HOUR,
        code: MeetingCode::parse("aaa-aaaa-aaa"),
        people: vec!["Bia".into()],
        card: None,
    }
}

fn contract(schedule: &dyn Schedule, show: &dyn Fn(&str)) {
    assert!(schedule.can_connect() && !schedule.connected());
    assert_eq!(schedule.between(START, START + HOUR), Err(ScheduleError::NotConnected));
    schedule.connect(show, Language::English).unwrap();
    assert!(schedule.connected());
    assert_eq!(schedule.between(START - HOUR, START + HOUR).unwrap(), [weekly()]);
    schedule.disconnect().unwrap();
    assert!(!schedule.connected());
    assert_eq!(schedule.between(START, START + HOUR), Err(ScheduleError::NotConnected));
}

#[test]
fn memory() {
    contract(&MemorySchedule::with(vec![weekly()]), &|_| {});
}

/// Answers each request with the next of what it was given, and keeps what was asked.
struct Google {
    address: String,
    asked: Arc<Mutex<Vec<String>>>,
}

fn read_request(stream: &mut TcpStream) -> String {
    let (mut request, mut buffer) = (Vec::new(), [0; 4096]);
    loop {
        let text = String::from_utf8_lossy(&request).to_ascii_lowercase();
        if let Some(head) = text.find("\r\n\r\n") {
            let length =
                text.split("content-length: ").nth(1).and_then(|r| r.lines().next()?.parse().ok()).unwrap_or(0);
            if request.len() >= head + 4 + length {
                return String::from_utf8(request).unwrap();
            }
        }
        let read = stream.read(&mut buffer).unwrap();
        request.extend_from_slice(&buffer[..read]);
    }
}

fn google(answers: Vec<(u16, String)>) -> Google {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (kept, mut answers) = (asked.clone(), VecDeque::from(answers));
    std::thread::spawn(move || {
        while let Some((status, body)) = answers.pop_front() {
            let (mut stream, _) = listener.accept().unwrap();
            kept.lock().unwrap().push(read_request(&mut stream));
            let length = body.len();
            write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}").unwrap();
        }
    });
    Google { address, asked }
}

fn schedule(google: &Google, dir: &std::path::Path, clock: ManualClock) -> GoogleSchedule<ManualClock> {
    let client = dir.join("google-client.json");
    std::fs::write(&client, r#"{"installed":{"client_id":"me","client_secret":"not secret"}}"#).unwrap();
    let endpoints = Endpoints {
        authorize: "https://browser.example/auth".into(),
        token: format!("{}/token", google.address),
        events: format!("{}/events", google.address),
    };
    GoogleSchedule::new(client, dir.join("google-token"), endpoints, clock)
}

/// The user agrees in the browser: a stranger knocks first, then the real answer comes back.
fn agree(address: &str) {
    let value = |name: &str| address.split(&format!("{name}=")).nth(1).unwrap().split('&').next().unwrap().to_string();
    let (state, port) = (value("state"), value("redirect_uri").rsplit("%3A").next().unwrap().to_string());
    assert!(address.contains("code_challenge_method=S256"));
    std::thread::spawn(move || {
        for (query, expected) in
            [("code=stolen&state=x".to_string(), "404"), (format!("state={state}&code=the%2Fcode"), "200")]
        {
            let mut stream = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
            write!(stream, "GET /?{query} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).unwrap();
            assert!(answer.starts_with(&format!("HTTP/1.1 {expected}")), "{answer}");
        }
    });
}

fn token(access: &str, refresh: Option<&str>) -> (u16, String) {
    let refresh = refresh.map(|r| format!(r#","refresh_token":"{r}""#)).unwrap_or_default();
    (200, format!(r#"{{"access_token":"{access}","expires_in":3600{refresh}}}"#))
}

const EVENTS: &str = r#"{"items":[
 {"status":"confirmed","summary":" Weekly ","start":{"dateTime":"2026-12-23T11:30:00-03:00"},"end":{"dateTime":"2026-12-23T15:30:00Z"},
  "hangoutLink":"https://meet.google.com/aaa-aaaa-aaa",
  "attendees":[{"email":"me@x.example","self":true,"responseStatus":"accepted"},{"email":"bia@x.example","displayName":"Bia"},{"email":"room@x.example","resource":true}]},
 {"status":"confirmed","summary":"Holiday","start":{"date":"2026-12-23"},"end":{"date":"2026-12-24"}},
 {"status":"cancelled","summary":"Gone","start":{"dateTime":"2026-12-23T14:30:00Z"},"end":{"dateTime":"2026-12-23T15:30:00Z"}},
 {"summary":"No thanks","start":{"dateTime":"2026-12-23T14:30:00Z"},"end":{"dateTime":"2026-12-23T15:30:00Z"},
  "attendees":[{"email":"me@x.example","self":true,"responseStatus":"declined"}]}]}"#;

#[test]
fn google_calendar() {
    let dir = tempfile::tempdir().unwrap();
    let google = google(vec![token("one", Some("keep")), (200, EVENTS.into())]);
    contract(&schedule(&google, dir.path(), ManualClock::at(START)), &agree);
    let asked = google.asked.lock().unwrap();
    assert!(asked[0].contains("code=the%2Fcode") && asked[0].contains("code_verifier="), "{}", asked[0]);
    assert!(asked[1].contains("Authorization: Bearer one"), "{}", asked[1]);
    assert!(asked[1].contains("timeMin=2026-12-23T13%3A30%3A00Z"), "{}", asked[1]);
}

#[test]
fn a_dead_token_is_renewed_once_and_the_new_refresh_token_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("google-token"), "old").unwrap();
    let answers = vec![token("one", None), (401, "{}".into()), token("two", Some("new")), (200, EVENTS.into())];
    let google = google(answers);
    let schedule = schedule(&google, dir.path(), ManualClock::at(START));
    assert_eq!(schedule.between(START, START + HOUR).unwrap(), [weekly()]);
    assert_eq!(std::fs::read_to_string(dir.path().join("google-token")).unwrap(), "new");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join("google-token")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn a_permission_taken_back_is_not_an_empty_day() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("google-token"), "old").unwrap();
    let google = google(vec![(400, r#"{"error":"invalid_grant"}"#.into())]);
    let schedule = schedule(&google, dir.path(), ManualClock::at(START));
    assert_eq!(schedule.between(START, START + HOUR), Err(ScheduleError::Refused));
}

#[test]
fn a_calendar_that_does_not_answer_is_not_an_empty_day() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("google-token"), "old").unwrap();
    let google = google(vec![token("one", None), (503, "secret-in-body".into())]);
    let schedule = schedule(&google, dir.path(), ManualClock::at(START));
    assert_eq!(schedule.between(START, START + HOUR), Err(ScheduleError::Unreachable("it answered 503".into())));
}

#[test]
fn a_token_is_used_until_shortly_before_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("google-token"), "old").unwrap();
    let google = google(vec![token("one", None), (200, "{}".into()), (200, "{}".into())]);
    let schedule = schedule(&google, dir.path(), ManualClock::at(START));
    schedule.between(START, START + HOUR).unwrap();
    schedule.between(START, START + HOUR).unwrap();
    assert_eq!(google.asked.lock().unwrap().iter().filter(|r| r.starts_with("POST")).count(), 1);
}
