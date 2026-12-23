//! A Meet code, and the links it comes in.

use serde::{Deserialize, Serialize};

/// The `abc-defg-hij` of a Meet link. Recurring meetings reuse it, so it does not identify a call.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MeetingCode(String);

impl MeetingCode {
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
    fn refuses_what_is_not_a_meet_call() {
        for text in [
            "",
            "landing",
            "https://meet.google.com/landing",
            "https://example.com/abc-defg-hij",
            "https://meet.google.com.example.com/abc-defg-hij",
            "abc-defg-hi1",
            "abcd-efg-hij",
        ] {
            assert_eq!(MeetingCode::parse(text), None, "{text}");
        }
    }
}
