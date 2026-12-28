use std::collections::VecDeque;
use std::io::Read;
use std::sync::Mutex;

use crate::domain::language::Language;
use crate::domain::outbox::{Channel, Trouble};
use crate::ports::driven::messenger::{GoOn, Messenger, MessengerError, Post};

const PIECE: u64 = 64 * 1024;

/// A message as the channel has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posted {
    pub channel: String,
    pub headline: String,
    pub details: String,
    /// Each file's name and bytes.
    pub files: Vec<(String, Vec<u8>)>,
}

/// Channels that open with a word, and what was posted to them.
#[derive(Default)]
pub struct MemoryMessenger {
    word: String,
    channels: Vec<Channel>,
    pub posted: Mutex<Vec<Posted>>,
    /// What the next messages meet, one each. After them everything works again.
    troubles: Mutex<VecDeque<Option<MessengerError>>>,
}

impl MemoryMessenger {
    pub fn with(word: &str, channels: Vec<Channel>) -> Self {
        Self { word: word.into(), channels, ..Self::default() }
    }

    pub fn fail_next(&self, error: impl Into<MessengerError>) {
        self.fail_after(0, error);
    }

    /// The same, after so many that go well.
    pub fn fail_after(&self, count: usize, error: impl Into<MessengerError>) {
        let mut troubles = self.troubles.lock().expect("the troubles' lock");
        troubles.extend(std::iter::repeat_n(None, count));
        troubles.push_back(Some(error.into()));
    }

    fn next_trouble(&self) -> Option<MessengerError> {
        self.troubles.lock().expect("the troubles' lock").pop_front().flatten()
    }
}

impl Messenger for MemoryMessenger {
    fn page_for_key(&self, _: Language) -> String {
        "https://example.com/key".into()
    }

    fn open(&self, pasted: &str) -> Result<Vec<Channel>, MessengerError> {
        match self.next_trouble() {
            Some(error) => Err(error),
            None if pasted.trim() == self.word => Ok(self.channels.clone()),
            None => Err(Trouble::Refused.into()),
        }
    }

    fn post(&self, channel: &Channel, post: &Post, go_on: GoOn) -> Result<(), MessengerError> {
        if let Some(error) = self.next_trouble() {
            return Err(error);
        }
        let known = self.channels.iter().find(|known| known.id == channel.id).ok_or(Trouble::Gone)?;
        let (mut files, mut sent) = (Vec::new(), 0);
        for file in &post.files {
            let mut bytes = Vec::new();
            let broken = |e: std::io::Error| Trouble::Other { said: e.to_string() };
            let mut content = file.content.read().map_err(broken)?;
            loop {
                let read = content.by_ref().take(PIECE).read_to_end(&mut bytes).map_err(broken)? as u64;
                sent += read;
                if !go_on(sent) {
                    return Err(MessengerError::Stopped);
                }
                if read < PIECE {
                    break;
                }
            }
            if bytes.len() as u64 > known.limit {
                return Err(Trouble::TooBig.into());
            }
            files.push((file.name.clone(), bytes));
        }
        self.posted.lock().expect("the messages' lock").push(Posted {
            channel: channel.id.0.clone(),
            headline: post.headline.clone(),
            details: post.details.clone(),
            files,
        });
        Ok(())
    }
}
