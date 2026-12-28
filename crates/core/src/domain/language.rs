//! The languages the app is written in, and those that Meet's captions listen for.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "pt-BR")]
    Portuguese,
}

impl Language {
    /// The first of these that the app is written in, or English. Computers say them in their own ways: `pt-BR`,
    /// `en_GB.UTF-8`, `C`.
    pub fn first_of<'a>(read: impl IntoIterator<Item = &'a str>) -> Self {
        let known = |tag: &str| match tag.split(['-', '_', '.']).next()?.to_ascii_lowercase().as_str() {
            "en" => Some(Self::English),
            "pt" => Some(Self::Portuguese),
            _ => None,
        };
        read.into_iter().find_map(known).unwrap_or_default()
    }

    /// As a web page has it.
    pub fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Portuguese => "pt-BR",
        }
    }
}

/// What the settings offer for the captions, as Meet writes it. Of two for one language, first the one with more people.
const CAPTIONS: [&str; 10] = ["pt-BR", "pt-PT", "en-US", "en-GB", "es-MX", "es-ES", "fr-FR", "de-DE", "it-IT", "ja-JP"];

/// What the captions listen for until somebody chooses, from the languages the computer's owner reads: what is spoken
/// where they are, since many computers in Brazil are in English, or else the language they read first. Empty, which
/// leaves Meet's own choice alone, when the captions here have neither.
pub fn spoken<'a>(read: impl IntoIterator<Item = &'a str>) -> &'static str {
    let Some(first) = read.into_iter().next() else { return "" };
    let mut parts = first.split(['-', '_', '.']);
    let language = parts.next().unwrap_or_default().to_ascii_lowercase();
    let of = |tag: &&'static str| tag.split_once('-').expect("a language and a region");
    let there = parts.find_map(|part| CAPTIONS.iter().find(|tag| of(tag).1 == part));
    there.or_else(|| CAPTIONS.iter().find(|tag| of(tag).0 == language)).copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_language_that_the_app_has_is_the_one() {
        use Language::{English, Portuguese};
        for (read, found) in [
            (vec!["pt-BR", "en-US"], Portuguese),
            (vec!["en-BR", "pt-BR"], English),
            (vec!["ja-JP", "pt-PT", "en"], Portuguese),
            (vec!["pt_BR.UTF-8"], Portuguese),
            (vec!["es-419", "de"], English),
            (vec!["C"], English),
            (vec![], English),
        ] {
            assert_eq!(Language::first_of(read.iter().copied()), found, "{read:?}");
        }
    }

    #[test]
    fn the_captions_listen_for_what_is_spoken_where_the_computer_is() {
        for (read, found) in [
            (vec!["pt-BR", "en-US"], "pt-BR"),
            (vec!["en-BR", "pt-BR"], "pt-BR"),
            (vec!["en-US", "pt-BR"], "en-US"),
            (vec!["en_GB.UTF-8"], "en-GB"),
            (vec!["de-AT", "en-US"], "de-DE"),
            (vec!["es-419"], "es-MX"),
            (vec!["es-ES"], "es-ES"),
            (vec!["pt"], "pt-BR"),
            (vec!["zh-Hans-CN", "en-US"], ""),
            (vec!["C"], ""),
            (vec![], ""),
        ] {
            assert_eq!(spoken(read.iter().copied()), found, "{read:?}");
        }
    }

    #[test]
    fn it_is_kept_and_told_by_the_same_tag() {
        for language in [Language::English, Language::Portuguese] {
            assert_eq!(serde_json::to_value(language).unwrap(), language.tag());
        }
    }
}
