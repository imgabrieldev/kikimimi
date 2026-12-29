//! A channel's webhook, as in <https://docs.discord.com/developers/resources/webhook>, read on 2026-12-28.

use std::io::{Cursor, Read};

use serde_json::{json, Value};

use super::http::{self, Answer, Upload};
use crate::domain::language::Language;
use crate::domain::outbox::{Channel, ChannelId, Secret, Service, Trouble};
use crate::ports::driven::messenger::{GoOn, Messenger, MessengerError, Post};

/// What everybody may send. A boosted server takes more, and does not say so to a webhook.
pub const USUAL_LIMIT: u64 = 20 * 1024 * 1024;
const MOST_WORDS: usize = 2000;
/// Discord asks every program to call itself this way.
const NAME: &str = concat!("DiscordBot (https://github.com/imgabrieldev/kikimimi, ", env!("CARGO_PKG_VERSION"), ")");
const HOSTS: [&str; 4] = ["discord.com", "discordapp.com", "ptb.discord.com", "canary.discord.com"];

pub struct Discord {
    base: String,
    http: ureq::Agent,
}

impl Default for Discord {
    fn default() -> Self {
        Self::at("https://discord.com/api/v10")
    }
}

impl Discord {
    pub fn at(base: impl Into<String>) -> Self {
        Self { base: base.into(), http: http::agent(NAME) }
    }

    fn address(&self, webhook: &str, token: &str) -> String {
        format!("{}/webhooks/{webhook}/{token}", self.base)
    }
}

/// A webhook, and the thread that its messages go to when the address names one. In a forum they have to.
#[derive(Debug, PartialEq, Eq)]
struct Webhook<'a> {
    id: &'a str,
    token: &'a str,
    thread: Option<&'a str>,
}

/// What is in the address that Discord copies. Nothing else is ever asked or sent a file.
fn webhook(pasted: &str) -> Option<Webhook<'_>> {
    let (host, rest) = pasted.trim().split('#').next()?.strip_prefix("https://")?.split_once('/')?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let mut parts = path.split('/').skip_while(|part| *part != "webhooks").skip(1);
    let (id, token) = (parts.next()?, parts.next()?);
    let thread = query.split('&').find_map(|pair| pair.strip_prefix("thread_id="));
    let is_token = !token.is_empty() && token.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    let is_id = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    // One with a thread that cannot be read is refused. Without it, the whole channel would get what was for a few.
    let is_whole = path.starts_with("api/") && is_id(id) && is_token && thread.is_none_or(is_id);
    (HOSTS.contains(&host) && is_whole).then_some(Webhook { id, token, thread })
}

fn error(answer: Answer) -> MessengerError {
    let Answer::Status(status, body, seconds) = answer else { return Trouble::Offline.into() };
    let code = body["code"].as_i64().unwrap_or(0);
    match (status, code) {
        (_, 40005 | 50045) => Trouble::TooBig.into(),
        (404, _) | (_, 10003 | 10015) => Trouble::Gone.into(),
        // Not every 403: what stands before Discord says that too, to a network it does not like, and the key is good.
        (401, _) | (_, 50027) => Trouble::Refused.into(),
        _ => http::trouble(status, seconds.or_else(|| body["retry_after"].as_f64()))
            .unwrap_or_else(|| body["message"].as_str().map_or_else(|| http::unknown(status), http::said)),
    }
}

/// So that a meeting's name is read as it is, whatever is in it. With its slashes marked an address is no link, and a
/// guest can type one as their name.
fn plain(text: &str) -> String {
    let marks = |c: char| "\\*_~`|>#[]()<@-/".contains(c);
    text.chars().flat_map(|c| marks(c).then_some('\\').into_iter().chain([c])).collect()
}

fn words(post: &Post) -> String {
    let text = format!("**{}**\n{}", plain(&post.headline), plain(&post.details));
    text.chars().take(MOST_WORDS).collect()
}

impl Messenger for Discord {
    fn page_for_key(&self, _: Language) -> String {
        "https://support.discord.com/hc/en-us/articles/228383668-Intro-to-Webhooks".into()
    }

    fn open(&self, pasted: &str) -> Result<Vec<Channel>, MessengerError> {
        let Webhook { id, token, thread } = webhook(pasted).ok_or(MessengerError::from(Trouble::Refused))?;
        let place = thread.map_or_else(|| id.to_string(), |thread| format!("{id}/{thread}"));
        match http::read(self.http.get(&self.address(id, token)).call()) {
            Answer::Body(found) if found["id"].as_str() == Some(id) => Ok(vec![Channel {
                // Two threads of one webhook are two places.
                id: ChannelId(format!("discord-{}", place.replace('/', "-"))),
                service: Service::Discord,
                // The channel's own name is not told to a webhook.
                name: found["name"].as_str().unwrap_or("Discord").to_string(),
                team: String::new(),
                private: false,
                place,
                key: Secret::new(token),
                limit: USUAL_LIMIT,
            }]),
            Answer::Body(_) => Err(Trouble::Gone.into()),
            other => Err(error(other)),
        }
    }

    fn post(&self, channel: &Channel, post: &Post, go_on: GoOn) -> Result<(), MessengerError> {
        let (webhook, thread) = match channel.place.split_once('/') {
            Some((webhook, thread)) => (webhook, format!("&thread_id={thread}")),
            None => (channel.place.as_str(), String::new()),
        };
        let address = format!("{}?wait=true{thread}", self.address(webhook, channel.key.reveal()));
        // Nobody is called by a name or a meeting's title.
        let mut payload = json!({ "content": words(post), "allowed_mentions": { "parse": [] } });
        if post.files.is_empty() {
            return posted(http::read(self.http.post(&address).send_json(payload)));
        }
        let listed = post.files.iter().enumerate().map(|(i, file)| json!({ "id": i, "filename": file.name }));
        payload["attachments"] = Value::Array(listed.collect());

        let boundary = format!("kikimimi-{:032x}", random()?);
        let broken = |e: std::io::Error| MessengerError::from(Trouble::Other { said: e.to_string() });
        let mut pieces: Vec<Piece> = vec![words_of_the_form(format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{payload}\r\n"
        ))];
        for (i, file) in post.files.iter().enumerate() {
            pieces.push(words_of_the_form(format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"files[{i}]\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
                file.name, file.kind
            )));
            pieces.push((file.content.length().map_err(broken)?, file.content.read().map_err(broken)?));
            pieces.push(words_of_the_form("\r\n".into()));
        }
        pieces.push(words_of_the_form(format!("--{boundary}--\r\n")));
        let length: u64 = pieces.iter().map(|(length, _)| length).sum();
        let nothing: Box<dyn Read + Send + '_> = Box::new(std::io::empty());
        let body = pieces.into_iter().fold(nothing, |before, (_, piece)| Box::new(before.chain(piece)));

        let mut upload = Upload::new(body, go_on);
        let request = self
            .http
            .post(&address)
            .set("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
            .set("Content-Length", &length.to_string());
        let answer = http::read(request.send(&mut upload));
        if upload.stopped {
            return Err(MessengerError::Stopped);
        }
        posted(answer)
    }
}

/// A piece of a form, with its length. The whole of it is told before the first byte goes.
type Piece<'a> = (u64, Box<dyn Read + Send + 'a>);

fn words_of_the_form(text: String) -> Piece<'static> {
    (text.len() as u64, Box::new(Cursor::new(text.into_bytes())))
}

/// With `wait=true` Discord answers with the message it made. Anything else is not a message in the channel.
fn posted(answer: Answer) -> Result<(), MessengerError> {
    match answer {
        Answer::Body(message) if message["id"].is_string() => Ok(()),
        Answer::Body(_) => Err(Trouble::Busy.into()),
        other => Err(error(other)),
    }
}

/// The line between the parts must not be in any of them.
fn random() -> Result<u128, MessengerError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| MessengerError::from(Trouble::Other { said: e.to_string() }))?;
    Ok(u128::from_be_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_address_that_discord_copies() {
        for (pasted, thread) in [
            ("https://discord.com/api/webhooks/123/ab-C_d", None),
            (" https://discordapp.com/api/webhooks/123/ab-C_d\n", None),
            ("https://canary.discord.com/api/v10/webhooks/123/ab-C_d?wait=true", None),
            ("https://discord.com/api/webhooks/123/ab-C_d?thread_id=456", Some("456")),
            ("https://discord.com/api/webhooks/123/ab-C_d?wait=true&thread_id=456#x", Some("456")),
        ] {
            assert_eq!(webhook(pasted), Some(Webhook { id: "123", token: "ab-C_d", thread }), "{pasted}");
        }
    }

    #[test]
    fn sends_nothing_to_an_address_that_is_not_discords() {
        for pasted in [
            "",
            "123/ab",
            "http://discord.com/api/webhooks/123/ab",
            "https://discord.com.example.com/api/webhooks/123/ab",
            "https://example.com/discord.com/api/webhooks/123/ab",
            "https://discord.com@example.com/api/webhooks/123/ab",
            "https://discord.com/channels/123/456",
            "https://discord.com/api/webhooks/123",
            "https://discord.com/api/webhooks/12a/ab",
            "https://discord.com/api/webhooks/123/a%2Fb",
            "https://discord.com/api/webhooks/123/ab?thread_id=",
            "https://discord.com/api/webhooks/123/ab?thread_id=4x&wait=true",
        ] {
            assert_eq!(webhook(pasted), None, "{pasted}");
        }
    }

    #[test]
    fn a_title_is_shown_as_it_is() {
        assert_eq!(plain("Daily *do* time_1 @everyone"), "Daily \\*do\\* time\\_1 \\@everyone");
        assert_eq!(plain("https://example.com/x"), "https:\\/\\/example.com\\/x", "nor is it a link");
    }
}
