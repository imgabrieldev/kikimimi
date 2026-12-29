//! A bot of the user's own workspace. Files go up in three steps, as in
//! <https://docs.slack.dev/messaging/working-with-files/>, read on 2026-12-28.

use serde_json::{json, Value};

use super::http::{self, Answer, Upload};
use crate::domain::language::Language;
use crate::domain::outbox::{Channel, ChannelId, Secret, Service, Trouble};
use crate::ports::driven::messenger::{Attachment, GoOn, Messenger, MessengerError, Post};

/// "Members and guests can add files up to 1GB in size." An owner may allow less.
pub const USUAL_LIMIT: u64 = 1_000_000_000;
/// Has to be under 1000.
const CHANNELS_A_PAGE: &str = "999";
const MOST_PAGES: usize = 20;

pub struct Slack {
    base: String,
    http: ureq::Agent,
}

impl Default for Slack {
    fn default() -> Self {
        Self::at("https://slack.com/api")
    }
}

/// Slack's page for making a bot, with everything filled in. ⚠️ Slack shows these scopes to who installs it, and a bot
/// made before a change here has to be installed again.
fn page_for_a_bot(language: Language) -> String {
    let description = match language {
        Language::English => "Sends the recordings of the meetings you choose to the channel.",
        Language::Portuguese => "Envia para o canal as gravações das reuniões que você escolher.",
    };
    let manifest = json!({
        "display_information": { "name": "Kikimimi", "description": description },
        "features": { "bot_user": { "display_name": "Kikimimi", "always_online": false } },
        "oauth_config": {
            "scopes": { "bot": ["files:write", "chat:write", "channels:read", "channels:join", "groups:read"] }
        },
        "settings": { "org_deploy_enabled": false, "socket_mode_enabled": false, "token_rotation_enabled": false }
    });
    let escaped: String = manifest
        .to_string()
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    format!("https://api.slack.com/apps?new_app=1&manifest_json={escaped}")
}

impl Slack {
    pub fn at(base: impl Into<String>) -> Self {
        Self { base: base.into(), http: http::agent(concat!("Kikimimi/", env!("CARGO_PKG_VERSION"))) }
    }

    fn ask(&self, token: &str, method: &str, form: &[(&str, &str)]) -> Result<Value, MessengerError> {
        let request =
            self.http.post(&format!("{}/{method}", self.base)).set("Authorization", &format!("Bearer {token}"));
        match http::read(request.send_form(form)) {
            Answer::Body(body) if body["ok"] == true => Ok(body),
            // Without a word of what went wrong it is an answer that was cut on its way.
            Answer::Body(body) => Err(body["error"].as_str().map_or_else(|| Trouble::Busy.into(), error)),
            Answer::Status(status, _, seconds) => {
                Err(http::trouble(status, seconds).unwrap_or_else(|| http::unknown(status)))
            }
            Answer::Nothing => Err(Trouble::Offline.into()),
        }
    }

    /// The file is in Slack after this, and nobody sees it.
    fn upload(&self, token: &str, file: &Attachment, before: u64, go_on: GoOn) -> Result<String, MessengerError> {
        let broken = |e: std::io::Error| MessengerError::from(Trouble::Other { said: e.to_string() });
        let length = file.content.length().map_err(broken)?.to_string();
        let form = [("filename", file.name.as_str()), ("length", length.as_str())];
        let place = self.ask(token, "files.getUploadURLExternal", &form)?;
        let (Some(address), Some(id)) = (place["upload_url"].as_str(), place["file_id"].as_str()) else {
            return Err(Trouble::Busy.into());
        };
        if !self.is_slacks(address) {
            return Err(http::said("the upload address is not Slack's"));
        }
        let mine = |sent: u64| go_on(before + sent);
        let mut upload = Upload::new(file.content.read().map_err(broken)?, &mine);
        let request =
            self.http.post(address).set("Content-Type", "application/octet-stream").set("Content-Length", &length);
        let answer = request.send(&mut upload);
        if upload.stopped {
            return Err(MessengerError::Stopped);
        }
        match answer {
            Ok(response) if response.status() == 200 => Ok(id.to_string()),
            answer => Err(match http::read(answer) {
                Answer::Nothing => Trouble::Offline.into(),
                Answer::Body(_) => Trouble::Busy.into(),
                Answer::Status(status, _, seconds) => {
                    http::trouble(status, seconds).unwrap_or_else(|| http::unknown(status))
                }
            }),
        }
    }

    fn is_slacks(&self, address: &str) -> bool {
        let host = address.strip_prefix("https://").and_then(|rest| rest.split(['/', '?', '#']).next());
        host.is_some_and(|host| host.ends_with(".slack.com") && !host.contains(['@', ':', '\\']))
            || address.starts_with(&format!("{}/", self.base))
    }
}

fn error(name: &str) -> MessengerError {
    match name {
        "invalid_auth"
        | "not_authed"
        | "token_revoked"
        | "token_expired"
        | "account_inactive"
        | "missing_scope"
        | "not_allowed_token_type"
        | "team_access_not_granted"
        | "access_denied"
        | "org_login_required"
        | "two_factor_setup_required"
        | "app_access_restricted" => Trouble::Refused.into(),
        "not_in_channel" | "no_permission" => Trouble::NotInvited.into(),
        "channel_not_found" | "invalid_channel" | "is_archived" => Trouble::Gone.into(),
        "file_upload_size_restricted" => Trouble::TooBig.into(),
        "ratelimited"
        | "rate_limited"
        | "internal_error"
        | "fatal_error"
        | "service_unavailable"
        | "request_timeout"
        | "team_added_to_org" => Trouble::Busy.into(),
        other => http::said(other),
    }
}

/// Nobody sees it. With one inside, an address is no link.
const JOINER: char = '\u{2060}';

/// The three characters Slack reads as its own, without which `<!channel>` in a title calls nobody. A guest can type an
/// address as their name, and Slack finds one with no `https://` too.
fn plain(text: &str) -> String {
    let (mut plain, mut before) = (String::new(), ' ');
    for c in text.chars() {
        if before == ':' && c == '/' || before == '.' && c.is_alphanumeric() {
            plain.push(JOINER);
        }
        match c {
            '&' => plain.push_str("&amp;"),
            '<' => plain.push_str("&lt;"),
            '>' => plain.push_str("&gt;"),
            _ => plain.push(c),
        }
        before = c;
    }
    plain
}

fn words(post: &Post) -> String {
    // An asterisk in a name would end the bold early.
    format!("*{}*\n{}", plain(&post.headline).replace('*', "∗"), plain(&post.details))
}

impl Messenger for Slack {
    fn page_for_key(&self, language: Language) -> String {
        page_for_a_bot(language)
    }

    fn open(&self, pasted: &str) -> Result<Vec<Channel>, MessengerError> {
        let token = pasted.trim();
        if !token.starts_with("xoxb-") || !token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(Trouble::Refused.into());
        }
        let who = self.ask(token, "auth.test", &[])?;
        let team = who["team"].as_str().unwrap_or("").to_string();
        let team_id = who["team_id"].as_str().unwrap_or("").to_string();
        let (mut channels, mut cursor) = (Vec::new(), String::new());
        for _ in 0..MOST_PAGES {
            let form = [
                ("types", "public_channel,private_channel"),
                ("exclude_archived", "true"),
                ("limit", CHANNELS_A_PAGE),
                ("cursor", cursor.as_str()),
            ];
            let page = self.ask(token, "conversations.list", &form)?;
            for found in page["channels"].as_array().into_iter().flatten() {
                let (Some(id), Some(name)) = (found["id"].as_str(), found["name"].as_str()) else { continue };
                channels.push(Channel {
                    id: ChannelId(format!("slack-{team_id}-{id}")),
                    service: Service::Slack,
                    name: format!("#{name}"),
                    team: team.clone(),
                    private: found["is_private"] == true,
                    place: id.to_string(),
                    key: Secret::new(token),
                    limit: USUAL_LIMIT,
                });
            }
            cursor = page["response_metadata"]["next_cursor"].as_str().unwrap_or("").to_string();
            if cursor.is_empty() {
                break;
            }
        }
        channels.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(channels)
    }

    fn post(&self, channel: &Channel, post: &Post, go_on: GoOn) -> Result<(), MessengerError> {
        let (token, place, words) = (channel.key.reveal(), channel.place.as_str(), words(post));
        if !channel.private {
            // A bot walks into a public channel by itself. Where it cannot, the message says so.
            match self.ask(token, "conversations.join", &[("channel", place)]) {
                Err(MessengerError::Failed { why, .. }) if why == Trouble::Refused || why == Trouble::Gone => {
                    return Err(why.into())
                }
                _ => {}
            }
        }
        if post.files.is_empty() {
            let form = [("channel", place), ("text", &words), ("unfurl_links", "false")];
            return self.ask(token, "chat.postMessage", &form).map(drop);
        }
        let (mut files, mut before) = (Vec::new(), 0);
        for file in &post.files {
            files.push(json!({ "id": self.upload(token, file, before, go_on)?, "title": file.name }));
            before += file.content.length().unwrap_or(0);
        }
        if !go_on(before) {
            return Err(MessengerError::Stopped);
        }
        let files = Value::Array(files).to_string();
        let form = [("files", files.as_str()), ("channel_id", place), ("initial_comment", &words)];
        self.ask(token, "files.completeUploadExternal", &form).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_goes_up_to_slack_and_nowhere_else() {
        let slack = Slack::default();
        for good in ["https://files.slack.com/upload/v1/ABC", "https://files.slack.com?x=1"] {
            assert!(slack.is_slacks(good), "{good}");
        }
        for bad in [
            "http://files.slack.com/upload",
            "https://files.slack.com.example.com/upload",
            "https://example.com/files.slack.com/",
            "https://files.slack.com@example.com/upload",
            "https://example.com#.slack.com",
            "https://example.com\\.slack.com/",
        ] {
            assert!(!slack.is_slacks(bad), "{bad}");
        }
    }

    #[test]
    fn a_title_calls_nobody() {
        let post = Post { headline: "A *b* <!channel>".into(), details: "R&D".into(), files: vec![] };
        assert_eq!(words(&post), "*A ∗b∗ &lt;!channel&gt;*\nR&amp;D");
    }

    #[test]
    fn a_name_that_is_an_address_is_no_link() {
        let seen = |text: &str| plain(text).replace(JOINER, "|");
        assert_eq!(seen("https://example.com/x"), "https:|//example.|com/x");
        assert_eq!(seen("www.example.com"), "www.|example.|com");
        assert_eq!(seen("Dr. Silva: 11:30."), "Dr. Silva: 11:30.");
    }

    #[test]
    fn the_page_that_makes_the_bot_asks_for_what_the_app_uses() {
        let address = page_for_a_bot(Language::Portuguese);
        assert!(address.starts_with("https://api.slack.com/apps?new_app=1&manifest_json=%7B%22"));
        let mut bytes = Vec::new();
        let mut rest = address.split_once("manifest_json=").unwrap().1.bytes();
        while let Some(byte) = rest.next() {
            let hex = |r: &mut std::str::Bytes| String::from_utf8(vec![r.next().unwrap(), r.next().unwrap()]).unwrap();
            bytes.push(if byte == b'%' { u8::from_str_radix(&hex(&mut rest), 16).unwrap() } else { byte });
        }
        let manifest: Value = serde_json::from_slice(&bytes).unwrap();
        let scopes = &manifest["oauth_config"]["scopes"]["bot"];
        assert_eq!(*scopes, json!(["files:write", "chat:write", "channels:read", "channels:join", "groups:read"]));
        // The limits of Slack's own schema.
        assert!(manifest["display_information"]["name"].as_str().unwrap().len() <= 35);
        let description = manifest["display_information"]["description"].as_str().unwrap();
        assert!(description.starts_with("Envia") && description.chars().count() <= 140);
    }
}
