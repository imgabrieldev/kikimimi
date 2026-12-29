//! What was said in a call of Meet, out of its log. Meet writes captions while it goes on, and says whose each of them is.
//! When something listened to the sound afterwards, the words are from there and the names still from the captions.

use super::feed::FeedEvent;
use super::language::Language;
use super::recording::Recording;
use super::transcript::Transcript;

/// The user goes by `own_name`, or by what Meet calls them when it is empty.
pub fn transcript(recording: &Recording, events: &[FeedEvent], own_name: &str, _language: Language) -> Transcript {
    captioned(recording, events, own_name)
}

/// What Meet wrote down.
pub fn captioned(recording: &Recording, events: &[FeedEvent], own_name: &str) -> Transcript {
    let captions = events.iter().filter_map(|event| match event {
        FeedEvent::Captions(change) => Some(change),
        _ => None,
    });
    Transcript::from_changes(captions, recording.started_at, own_name, &|name| recording.is_of_another(name))
}
