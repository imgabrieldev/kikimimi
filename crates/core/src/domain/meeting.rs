//! What a call goes by: a Meet code, and the links it comes in, or the one name of Slack's huddles.

use serde::{Deserialize, Serialize};

const HUDDLE: &str = "slack-huddle";
/// What a huddle is called when nobody gave it a title.
pub const UNNAMED_HUDDLE: &str = "Slack huddle";

/// The `abc-defg-hij` of a Meet link. Recurring meetings reuse it, so it does not identify a call.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MeetingCode(String);

impl MeetingCode {
    /// What every huddle of Slack goes by. Nothing tells which one of them it was, and none has a link.
    pub fn huddle() -> Self {
        Self(HUDDLE.into())
    }

    pub fn is_huddle(&self) -> bool {
        self.0 == HUDDLE
    }

    /// Reads one that this app wrote down itself, which can be a huddle's. A person cannot paste that one.
    pub fn kept(text: &str) -> Option<Self> {
        if text == HUDDLE {
            Some(Self::huddle())
        } else {
            Self::parse(text)
        }
    }

    /// Reads a code from what a person pastes: the code alone, or a link with or without its scheme.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let rest = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")).unwrap_or(text);
        let path = match rest.strip_prefix("meet.google.com/") {
            Some(path) => path,
            None if rest == text => rest,
            None => return None,
        };
        let code = path.split(['?', '#', '/']).next().unwrap_or("").to_ascii_lowercase();
        Self::is_code(&code).then_some(Self(code))
    }

    fn is_code(code: &str) -> bool {
        let lengths: Vec<usize> = code.split('-').map(str::len).collect();
        lengths == [3, 4, 3] && code.chars().all(|c| c == '-' || c.is_ascii_lowercase())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn link(&self) -> String {
        format!("https://meet.google.com/{}", self.0)
    }
}

/// The meeting's name out of the page's title, "Meet - Weekly". A call without one is titled by its code.
pub fn title_from_page(page_title: &str, code: &MeetingCode) -> String {
    let title = page_title.trim();
    let name = ["Meet - ", "Meet – ", "Google Meet - "].iter().find_map(|p| title.strip_prefix(p)).unwrap_or("").trim();
    if MeetingCode::parse(name).as_ref() == Some(code) {
        String::new()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_form_a_person_pastes() {
        for text in [
            "abc-defg-hij",
            " ABC-defg-hij ",
            "meet.google.com/abc-defg-hij",
            "https://meet.google.com/abc-defg-hij?authuser=1&pli=1",
            "https://meet.google.com/abc-defg-hij#x",
        ] {
            assert_eq!(MeetingCode::parse(text).unwrap().as_str(), "abc-defg-hij", "{text}");
        }
    }

    #[test]
    fn the_pages_title_gives_the_meetings_name_or_nothing() {
        let code = MeetingCode::parse("abc-defg-hij").unwrap();
        assert_eq!(title_from_page("Meet - Weekly", &code), "Weekly");
        assert_eq!(title_from_page("Meet – abc-defg-hij", &code), "");
        assert_eq!(title_from_page("Google Meet", &code), "");
    }

    #[test]
    fn refuses_what_is_not_a_meet_call() {
        for text in [
            "",
            "landing",
            "https://meet.google.com/landing",
            "https://example.com/abc-defg-hij",
            "https://meet.google.com.example.com/abc-defg-hij",
            "abc-defg-hi1",
            "abcd-efg-hij",
            "slack-huddle",
        ] {
            assert_eq!(MeetingCode::parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_huddle_is_read_where_it_was_kept_and_nowhere_else() {
        let kept = MeetingCode::kept(MeetingCode::huddle().as_str()).unwrap();
        assert!(kept.is_huddle());
        assert!(MeetingCode::kept("abc-defg-hij").is_some_and(|code| !code.is_huddle()));
        assert_eq!(MeetingCode::kept("huddle"), None);
    }
}
