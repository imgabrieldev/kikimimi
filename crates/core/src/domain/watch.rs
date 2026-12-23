//! A recorder in the page can stop giving pieces, with no error, while it still says that it records: silence is what
//! has to be noticed.

use std::collections::BTreeMap;

use super::EpochMs;

/// The page's recorders hand over a piece a second.
pub const SILENCE_MS: i64 = 5_000;

#[derive(Debug, Clone, Default)]
pub struct TrackWatch {
    last_piece: BTreeMap<String, EpochMs>,
}

impl TrackWatch {
    pub fn started(&mut self, track: &str, now: EpochMs) {
        self.last_piece.insert(track.to_string(), now);
    }

    pub fn piece(&mut self, track: &str, now: EpochMs) {
        if let Some(last) = self.last_piece.get_mut(track) {
            *last = now;
        }
    }

    pub fn ended(&mut self, track: &str) {
        self.last_piece.remove(track);
    }

    /// The tracks that went silent. Each is named once: its recorder comes back under another name.
    pub fn silent(&mut self, now: EpochMs) -> Vec<String> {
        let silent: Vec<String> = self
            .last_piece
            .iter()
            .filter(|(_, &last)| now - last >= SILENCE_MS)
            .map(|(track, _)| track.clone())
            .collect();
        for track in &silent {
            self.last_piece.remove(track);
        }
        silent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_that_goes_silent_is_named_once() {
        let mut watch = TrackWatch::default();
        watch.started("sound", 0);
        watch.started("camera-00", 0);
        watch.piece("sound", 4000);
        assert!(watch.silent(SILENCE_MS - 1).is_empty());
        assert_eq!(watch.silent(SILENCE_MS), ["camera-00"]);
        assert!(watch.silent(SILENCE_MS + 1).is_empty());
    }

    #[test]
    fn a_track_that_ended_is_not_silent() {
        let mut watch = TrackWatch::default();
        watch.started("camera-00", 0);
        watch.ended("camera-00");
        watch.piece("camera-00", 10);
        assert!(watch.silent(60_000).is_empty());
    }
}
