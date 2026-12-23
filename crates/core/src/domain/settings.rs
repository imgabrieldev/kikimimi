use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Stands in for "You" in transcripts. Empty until the page or the user says it.
    pub own_name: String,
    /// Every call is recorded unless this is off.
    pub record_automatically: bool,
    /// Where finished recordings are copied. Empty means no backup.
    pub backup_folder: String,
    /// What the captions are asked to listen for, as Meet writes it: `pt-BR`. Empty leaves Meet's choice alone.
    pub caption_language: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            own_name: String::new(),
            record_automatically: true,
            backup_folder: String::new(),
            caption_language: "pt-BR".into(),
        }
    }
}
