use serde::{Deserialize, Serialize};

use super::language::Language;

/// Whether the app is light or dark.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    /// As the computer is.
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Stands in for "You" in transcripts. Empty until the page or the user says it.
    pub own_name: String,
    /// Every call is recorded unless this is off.
    pub record_automatically: bool,
    /// Every huddle of Slack is recorded unless this is off.
    pub huddles: bool,
    /// Where finished recordings are copied. Empty means no backup.
    pub backup_folder: String,
    /// What the captions are asked to listen for, as Meet writes it: `pt-BR`. Empty leaves Meet's choice alone.
    pub caption_language: String,
    pub look: Look,
    /// What the app itself is read in. Nothing here is the computer's own.
    pub language: Option<Language>,
    /// A newer version is put in place without anybody asking unless this is off.
    pub update_by_itself: bool,
}

impl Settings {
    /// For somebody who opens the app for the first time. `spoken` is what their calls are most likely in.
    pub fn first(spoken: &str) -> Self {
        Self { caption_language: spoken.into(), ..Self::default() }
    }
}

/// What a file does not say.
impl Default for Settings {
    fn default() -> Self {
        Self {
            own_name: String::new(),
            record_automatically: true,
            huddles: true,
            backup_folder: String::new(),
            caption_language: "pt-BR".into(),
            look: Look::System,
            language: None,
            update_by_itself: true,
        }
    }
}
