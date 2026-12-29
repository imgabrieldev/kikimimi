use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use recorder_core::adapters::driven::messenger::discord::Discord;
use recorder_core::adapters::driven::messenger::memory::MemoryMessenger;
use recorder_core::adapters::driven::messenger::slack::Slack;
use recorder_core::domain::language::Language;
use recorder_core::domain::outbox::{Channel, ChannelId, Secret, Service, Trouble};
use recorder_core::ports::driven::messenger::{Attachment, Messenger, MessengerError, Post};
use recorder_core::ports::driven::Content;
use serde_json::{json, Value};

/// The most bytes a file may have in each of the services here.
const LIMIT: usize = 200_000;

/// What is in a channel: the words, and each file's name and bytes.
type Message = (String, Vec<(String, Vec<u8>)>);

/// A service, and what a test needs to know of it.
struct Bench<'a> {
    messenger: &'a dyn Messenger,
    /// What the user pastes.
    key: &'a str,
    posted: &'a dyn Fn() -> Vec<Message>,
}

fn post(files: Vec<Attachment>) -> Post {
    Post { headline: "Daily".into(), details: "segunda, 28 de dezembro".into(), files }
}

fn file(name: &str, bytes: Vec<u8>) -> Attachment {
    Attachment { name: name.into(), kind: "video/mp4", content: Content::Here(bytes) }
}

fn why(result: Result<(), MessengerError>) -> Trouble {
    match result {
        Err(MessengerError::Failed { why, .. }) => why,
        other => panic!("{other:?}"),
    }
}

fn contract(bench: &Bench) {
    let Bench { messenger, key, posted } = bench;
    assert!(messenger.page_for_key(Language::English).starts_with("https://"));
    assert_eq!(why(messenger.open("something else").map(drop)), Trouble::Refused);
    let channel = messenger.open(&format!(" {key}\n")).unwrap().into_iter().next().unwrap();
    assert!(!channel.name.is_empty() && channel.limit > 0);

    messenger.post(&channel, &post(vec![]), &|_| true).unwrap();
    let (words, files) = posted().pop().unwrap();
    assert!(words.contains("Daily") && words.contains("28 de dezembro") && files.is_empty(), "{words}");

    // Bytes that would break a form, and more than one piece of them.
    let video: Vec<u8> = (0..150_000_u32).map(|i| (i % 251) as u8).chain(*b"\r\n--kikimimi--\r\n").collect();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("video"), &video).unwrap();
    let on_disk = Attachment { content: Content::OnDisk(dir.path().join("video")), ..file("daily.mp4", vec![]) };
    let heard = Mutex::new(vec![0]);
    let hear = |sent| {
        heard.lock().unwrap().push(sent);
        true
    };
    messenger.post(&channel, &post(vec![on_disk, file("daily.md", b"# Daily".to_vec())]), &hear).unwrap();
    let there = posted();
    assert_eq!(there.len(), 2, "one message, with both files");
    assert_eq!(there[1].1, [("daily.mp4".to_string(), video.clone()), ("daily.md".to_string(), b"# Daily".to_vec())]);
    let heard = heard.into_inner().unwrap();
    assert!(heard.windows(2).all(|two| two[0] <= two[1]) && heard.len() > 3, "{heard:?}");
    assert!(*heard.last().unwrap() >= video.len() as u64, "{heard:?}");
    assert!(heard.len() < 10, "once for each piece, since every question is a pause during a call: {heard:?}");

    let stop = |sent| sent < 100_000;
    let long = post(vec![file("a.mp4", video.clone())]);
    assert_eq!(messenger.post(&channel, &long, &stop), Err(MessengerError::Stopped));
    let large = post(vec![file("a.mp4", vec![0; LIMIT + 1])]);
    assert_eq!(why(messenger.post(&channel, &large, &|_| true)), Trouble::TooBig);
    let gone = Channel { id: ChannelId("gone".into()), place: "404".into(), ..channel.clone() };
    assert_eq!(why(messenger.post(&gone, &post(vec![]), &|_| true)), Trouble::Gone);
    assert_eq!(posted().len(), 2, "none of those is in the channel");

    // Stopped when all of it went: it is there or it is not, and what is said of it is so.
    let said = messenger.post(&channel, &long, &|sent| sent < video.len() as u64);
    if said.is_err() {
        // What went may still be on its way into the channel.
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(posted().len(), if said.is_ok() { 3 } else { 2 }, "{said:?}");
}

#[test]
fn memory() {
    let channel = Channel {
        id: ChannelId("memory".into()),
        service: Service::Discord,
        name: "daily".into(),
        team: String::new(),
        private: false,
        place: "1".into(),
        key: Secret::new("word"),
        limit: LIMIT as u64,
    };
    let messenger = MemoryMessenger::with("word", vec![channel]);
    let posted = || {
        let posted = messenger.posted.lock().unwrap();
        posted.iter().map(|m| (format!("{}\n{}", m.headline, m.details), m.files.clone())).collect()
    };
    contract(&Bench { messenger: &messenger, key: "word", posted: &posted });
}

struct Request {
    /// `POST /webhooks/1`
    line: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

impl Request {
    fn read(stream: &TcpStream) -> Option<Self> {
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let line = line.rsplit_once(' ')?.0.to_string();
        let mut headers = BTreeMap::new();
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).ok()?;
            let Some((name, value)) = header.trim_end().split_once(": ") else { break };
            headers.insert(name.to_ascii_lowercase(), value.to_string());
        }
        let length = headers.get("content-length").map_or(0, |n| n.parse().unwrap());
        let mut body = vec![0; length];
        // A caller that stops in the middle leaves no request.
        reader.read_exact(&mut body).ok()?;
        Some(Self { line, headers, body })
    }

    /// A value of a form that is not made of files.
    fn value(&self, name: &str) -> String {
        let text = String::from_utf8(self.body.clone()).unwrap();
        let found = text.split('&').find_map(|pair| pair.strip_prefix(&format!("{name}="))).unwrap_or("");
        let mut bytes = found.bytes();
        let mut value = Vec::new();
        while let Some(byte) = bytes.next() {
            value.push(match byte {
                b'+' => b' ',
                b'%' => {
                    let digits = [bytes.next().unwrap(), bytes.next().unwrap()];
                    u8::from_str_radix(std::str::from_utf8(&digits).unwrap(), 16).unwrap()
                }
                other => other,
            });
        }
        String::from_utf8(value).unwrap()
    }

    /// The parts of a form with files: name, file name and bytes.
    fn parts(&self) -> Vec<(String, String, Vec<u8>)> {
        let boundary = self.headers["content-type"].split("boundary=").nth(1).unwrap();
        let line = format!("--{boundary}").into_bytes();
        let at: Vec<usize> = (0..self.body.len()).filter(|i| self.body[*i..].starts_with(&line)).collect();
        let part = |two: &[usize]| {
            let part = &self.body[two[0] + line.len() + 2..two[1] - 2];
            let head = part.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            let words = String::from_utf8(part[..head].to_vec()).unwrap();
            let after =
                |name: &str| words.split(name).nth(1).and_then(|r| r.split('"').next()).unwrap_or("").to_string();
            (after(" name=\""), after("filename=\""), part[head + 4..].to_vec())
        };
        assert!(self.body.ends_with(b"--\r\n"));
        at.windows(2).map(part).collect()
    }
}

/// Answers every request with what `answer` says: a status, more headers and a body.
fn serve(answer: impl Fn(&Request, &str) -> (u16, &'static str, String) + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (mine, answer) = (address.clone(), Arc::new(answer));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, answer, mine) = (stream.unwrap(), answer.clone(), mine.clone());
            std::thread::spawn(move || {
                let Some(request) = Request::read(&stream) else { return };
                let (status, headers, body) = answer(&request, &mine);
                let length = body.len();
                let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {length}\r\n{headers}Connection: close\r\n\r\n{body}");
            });
        }
    });
    address
}

const WEBHOOK: &str = "https://discord.com/api/webhooks/123/key-1";

/// Discord, as its documentation says it answers.
fn discord() -> (Discord, Arc<Mutex<Vec<Message>>>) {
    let posted = Arc::new(Mutex::new(Vec::new()));
    let kept = posted.clone();
    let address = serve(move |request, _| {
        let name = &request.headers["user-agent"];
        assert!(name.starts_with("DiscordBot (https://") && name.ends_with(')'), "{name}");
        if request.line == "GET /webhooks/123/key-1" {
            return (200, "", json!({ "id": "123", "name": "Daily", "type": 1, "token": "key-1" }).to_string());
        }
        let to = request.line.strip_prefix("POST /webhooks/123/key-1?wait=true");
        if !to.is_some_and(|thread| ["", "&thread_id=456"].contains(&thread)) {
            return (404, "", json!({ "code": 10015, "message": "Unknown Webhook" }).to_string());
        }
        let is_form = request.headers["content-type"].starts_with("multipart/form-data");
        let parts = if is_form { request.parts() } else { vec![] };
        let payload: Value = serde_json::from_slice(parts.first().map_or(&request.body, |part| &part.2)).unwrap();
        assert_eq!(payload["allowed_mentions"], json!({ "parse": [] }), "nobody is called");
        let files: Vec<_> = parts.into_iter().skip(1).map(|(_, name, bytes)| (name, bytes)).collect();
        for (i, (name, _)) in files.iter().enumerate() {
            assert_eq!(payload["attachments"][i], json!({ "id": i, "filename": name }));
        }
        if files.iter().any(|(_, bytes)| bytes.len() > LIMIT) {
            return (400, "", json!({ "code": 40005, "message": "Request entity too large" }).to_string());
        }
        let words = format!("{}{}", payload["content"].as_str().unwrap(), to.unwrap());
        kept.lock().unwrap().push((words, files));
        (200, "", json!({ "id": "9" }).to_string())
    });
    (Discord::at(address), posted)
}

#[test]
fn discord_webhook() {
    let (messenger, posted) = discord();
    contract(&Bench { messenger: &messenger, key: WEBHOOK, posted: &|| posted.lock().unwrap().clone() });
    assert_eq!(messenger.open(WEBHOOK).unwrap()[0].id, ChannelId("discord-123".into()));
    assert!(posted.lock().unwrap()[0].0.starts_with("**Daily**\n"));
}

#[test]
fn a_webhook_with_a_thread_in_its_address_posts_in_that_thread() {
    let (messenger, posted) = discord();
    let thread = messenger.open(&format!("{WEBHOOK}?thread_id=456")).unwrap().remove(0);
    assert_eq!(thread.id, ChannelId("discord-123-456".into()), "beside the whole channel, and not in its place");
    messenger.post(&thread, &post(vec![]), &|_| true).unwrap();
    messenger.post(&thread, &post(vec![file("a.mp4", vec![1])]), &|_| true).unwrap();
    assert!(posted.lock().unwrap().iter().all(|(words, _)| words.ends_with("&thread_id=456")));
    assert_eq!(posted.lock().unwrap().len(), 2);
}

#[test]
fn no_connection_is_kept_for_the_next_request() {
    // One that is kept has no time limits any more, and nothing after a lost answer would ever be sent.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (connections, count) = (Arc::new(Mutex::new(0)), Arc::new(Mutex::new(0)));
    let (opened, answered) = (connections.clone(), count.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, answered) = (stream.unwrap(), answered.clone());
            *opened.lock().unwrap() += 1;
            std::thread::spawn(move || {
                // It would take more requests for as long as they come.
                while Request::read(&stream).is_some() {
                    *answered.lock().unwrap() += 1;
                    let body = json!({ "id": "9" }).to_string();
                    let length = body.len();
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {length}");
                    let _ = write!(stream, "{head}\r\n\r\n{body}");
                }
            });
        }
    });
    let [(_, channel), _] = broken(200, "", "");
    let messenger = Discord::at(address);
    for _ in 0..3 {
        messenger.post(&channel, &post(vec![]), &|_| true).unwrap();
    }
    assert_eq!((*count.lock().unwrap(), *connections.lock().unwrap()), (3, 3));
}

#[test]
fn a_block_before_discord_is_not_a_dead_key() {
    let blocked = |status: u16, body: &str| {
        let [(messenger, channel), _] = broken(status, "", body);
        error(&*messenger, &channel).0
    };
    // As it answered on 2026-12-28 to a program it does not like.
    assert_eq!(blocked(403, "error code: 1010"), Trouble::Other { said: "HTTP 403".into() });
    let words = r#"{"code":40333,"message":"Cloudflare is blocking your request."}"#;
    assert_eq!(blocked(403, words), Trouble::Other { said: "Cloudflare is blocking your request.".into() });
    assert_eq!(blocked(401, r#"{"code":50027,"message":"Invalid Webhook Token"}"#), Trouble::Refused);
    assert_eq!(blocked(400, r#"{"code":50045,"message":"File uploaded exceeds the maximum size"}"#), Trouble::TooBig);
}

type Kept<T> = Arc<Mutex<Vec<T>>>;

/// Slack, as its documentation says it answers. With what was posted, and the methods that were called.
fn slack() -> (Slack, Kept<Message>, Kept<String>) {
    let (posted, asked) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())));
    let (kept, noted) = (posted.clone(), asked.clone());
    let files = Mutex::new(Vec::<(String, Vec<u8>)>::new());
    let address = serve(move |request, mine| {
        let method = request.line.trim_start_matches("POST /").to_string();
        let mut files = files.lock().unwrap();
        if let Some(number) = method.strip_prefix("upload/") {
            files[number.parse::<usize>().unwrap()].1.clone_from(&request.body);
            return (200, "", "OK".into());
        }
        noted.lock().unwrap().push(format!("{method} {}", request.value("channel")).trim().to_string());
        if request.headers["authorization"] != "Bearer xoxb-1-key" {
            return (200, "", json!({ "ok": false, "error": "invalid_auth" }).to_string());
        }
        let known = |id: &str| ["C1", "C2"].contains(&id);
        let refuse = |error: &str| json!({ "ok": false, "error": error });
        let answer = match method.as_str() {
            "auth.test" => json!({ "ok": true, "team": "Time", "team_id": "T1" }),
            "conversations.list" if request.value("cursor").is_empty() => json!({
                "ok": true, "channels": [{ "id": "C2", "name": "geral" }],
                "response_metadata": { "next_cursor": "more=" }
            }),
            "conversations.list" => {
                assert_eq!(request.value("cursor"), "more=");
                json!({ "ok": true, "channels": [{ "id": "C1", "name": "daily", "is_private": true }] })
            }
            "conversations.join" if known(&request.value("channel")) => json!({ "ok": true }),
            "chat.postMessage" if known(&request.value("channel")) => {
                kept.lock().unwrap().push((request.value("text"), vec![]));
                json!({ "ok": true })
            }
            "files.getUploadURLExternal" if request.value("length").parse::<usize>().unwrap() > LIMIT => {
                refuse("file_upload_size_restricted")
            }
            "files.getUploadURLExternal" => {
                files.push((request.value("filename"), vec![]));
                let number = files.len() - 1;
                json!({ "ok": true, "upload_url": format!("{mine}/upload/{number}"), "file_id": number.to_string() })
            }
            "files.completeUploadExternal" if known(&request.value("channel_id")) => {
                let listed: Vec<Value> = serde_json::from_str(&request.value("files")).unwrap();
                let of = |file: &Value| files[file["id"].as_str().unwrap().parse::<usize>().unwrap()].clone();
                kept.lock().unwrap().push((request.value("initial_comment"), listed.iter().map(of).collect()));
                json!({ "ok": true })
            }
            _ => refuse("channel_not_found"),
        };
        (200, "", answer.to_string())
    });
    (Slack::at(address), posted, asked)
}

#[test]
fn slack_bot() {
    let (messenger, posted, asked) = slack();
    contract(&Bench { messenger: &messenger, key: "xoxb-1-key", posted: &|| posted.lock().unwrap().clone() });
    let channels = messenger.open("xoxb-1-key").unwrap();
    let shown: Vec<_> = channels.iter().map(|c| (c.id.0.as_str(), c.name.as_str(), c.private)).collect();
    assert_eq!(shown, [("slack-T1-C1", "#daily", true), ("slack-T1-C2", "#geral", false)], "of every page");
    assert!(posted.lock().unwrap()[0].0.starts_with("*Daily*\n"));

    asked.lock().unwrap().clear();
    for channel in &channels {
        messenger.post(channel, &post(vec![]), &|_| true).unwrap();
    }
    let joined = asked.lock().unwrap().clone();
    assert_eq!(joined, ["chat.postMessage C1", "conversations.join C2", "chat.postMessage C2"], "only a public one");
}

/// A service that answers everything the same way, and a channel in it.
fn broken(status: u16, headers: &'static str, body: &str) -> [(Box<dyn Messenger>, Channel); 2] {
    let body = body.to_string();
    let address = serve(move |_, _| (status, headers, body.clone()));
    let channel = |service| Channel {
        id: ChannelId("x".into()),
        service,
        name: "x".into(),
        team: String::new(),
        private: true,
        place: "123".into(),
        key: Secret::new("key-1"),
        limit: 1000,
    };
    [
        (Box::new(Discord::at(&address)) as Box<dyn Messenger>, channel(Service::Discord)),
        (Box::new(Slack::at(&address)) as Box<dyn Messenger>, channel(Service::Slack)),
    ]
}

fn error(messenger: &dyn Messenger, channel: &Channel) -> (Trouble, Option<i64>) {
    match messenger.post(channel, &post(vec![]), &|_| true) {
        Err(MessengerError::Failed { why, after }) => (why, after),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_service_that_asks_to_wait_says_for_how_long() {
    for (messenger, channel) in broken(429, "Retry-After: 2.5\r\n", "{}") {
        assert_eq!(error(&*messenger, &channel), (Trouble::Busy, Some(2500)));
    }
    for (messenger, channel) in broken(503, "", "busy") {
        assert_eq!(error(&*messenger, &channel), (Trouble::Busy, None));
    }
}

#[test]
fn an_answer_that_is_not_the_services_is_not_a_message_in_the_channel() {
    // A hotel's page before one pays for the network, and a door to another address.
    for (messenger, channel) in broken(200, "", "<html>Welcome</html>") {
        assert_eq!(error(&*messenger, &channel).0, Trouble::Busy, "and it is tried again");
    }
    for (messenger, channel) in broken(302, "Location: http://127.0.0.1:1/\r\n", "") {
        assert!(matches!(error(&*messenger, &channel).0, Trouble::Other { .. }));
    }
}

#[test]
fn nobody_there_is_a_trouble_that_passes_and_no_error_has_the_key() {
    for messenger in [&Discord::at("http://127.0.0.1:1") as &dyn Messenger, &Slack::at("http://127.0.0.1:1")] {
        let [(_, channel), _] = broken(200, "", "");
        let said = messenger.post(&channel, &post(vec![]), &|_| true).unwrap_err();
        assert_eq!(said, Trouble::Offline.into());
    }
    for (status, body) in [(400, r#"{"code":1,"message":"Nope"}"#), (200, r#"{"ok":false,"error":"nope"}"#), (404, "")]
    {
        for (messenger, channel) in broken(status, "", body) {
            let said = format!("{:?}", messenger.post(&channel, &post(vec![]), &|_| true).unwrap_err());
            assert!(!said.contains("key-1") && !said.contains("127.0.0.1"), "{said}");
        }
    }
}

#[test]
fn slacks_own_words_become_what_the_user_can_do_about_it() {
    for (word, trouble) in [
        ("not_in_channel", Trouble::NotInvited),
        ("is_archived", Trouble::Gone),
        ("token_revoked", Trouble::Refused),
        ("missing_scope", Trouble::Refused),
        ("ratelimited", Trouble::Busy),
        ("something_new", Trouble::Other { said: "something_new".into() }),
    ] {
        let [_, (messenger, channel)] = broken(200, "", &json!({ "ok": false, "error": word }).to_string());
        assert_eq!(error(&*messenger, &channel).0, trouble, "{word}");
    }
}

#[test]
fn a_recording_is_not_uploaded_where_slack_is_not() {
    let answer = json!({ "ok": true, "upload_url": "https://files.example.com/x", "file_id": "F1" }).to_string();
    let [_, (messenger, channel)] = broken(200, "", &answer);
    let said = messenger.post(&channel, &post(vec![file("a.mp4", vec![1])]), &|_| true).unwrap_err();
    assert_eq!(said, Trouble::Other { said: "the upload address is not Slack's".into() }.into());
}
