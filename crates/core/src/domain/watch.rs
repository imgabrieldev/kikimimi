//! A recorder in the page can stop giving pieces, with no error, while it still says that it records: silence is what
//! has to be noticed.

use std::collections::BTreeMap;

use super::EpochMs;

/// The page's recorders hand over a piece a second. On a computer short of memory a healthy one can be some seconds
/// late.
pub const SILENCE_MS: i64 = 10_000;

#[derive(Debug, Clone, Copy)]
struct Heard {
    last: EpochMs,
    told: bool,
}

#[derive(Debug, Clone, Default)]
pub struct TrackWatch {
    tracks: BTreeMap<String, Heard>,
}

impl TrackWatch {
    pub fn started(&mut self, track: &str, now: EpochMs) {
        self.tracks.insert(track.to_string(), Heard { last: now, told: false });
    }

    pub fn piece(&mut self, track: &str, now: EpochMs) {
        if let Some(heard) = self.tracks.get_mut(track) {
            *heard = Heard { last: now, told: false };
        }
    }

    pub fn ended(&mut self, track: &str) {
        self.tracks.remove(track);
    }

    /// The tracks that went silent, each told once until it is heard again. Silence alone does not say
    /// that a recorder died: a camera that is paused gives no pieces either, and only the page can tell.
    pub fn silent(&mut self, now: EpochMs) -> Vec<String> {
        let mut silent = Vec::new();
        for (track, heard) in &mut self.tracks {
            if !heard.told && now - heard.last >= SILENCE_MS {
                heard.told = true;
                silent.push(track.clone());
            }
        }
        silent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_that_goes_silent_is_told_once_until_it_is_heard_again() {
        let mut watch = TrackWatch::default();
        watch.started("sound", 0);
        watch.started("camera-00", 0);
        watch.piece("sound", 6000);
        assert!(watch.silent(SILENCE_MS - 1).is_empty());
        assert_eq!(watch.silent(SILENCE_MS), ["camera-00"]);
        assert!(watch.silent(SILENCE_MS + 1).is_empty());
        watch.piece("camera-00", SILENCE_MS + 2);
        assert_eq!(watch.silent(2 * SILENCE_MS + 2), ["camera-00", "sound"]);
    }

    #[test]
    fn a_track_that_ended_is_not_silent() {
        let mut watch = TrackWatch::default();
        watch.started("sound", 0);
        watch.ended("sound");
        assert!(watch.silent(100_000).is_empty());
    }
}
