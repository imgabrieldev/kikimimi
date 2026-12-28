//! A huddle of Slack, as the program that heard it tells of it, and the recording it becomes here.

use serde::{Deserialize, Serialize};

use super::language::Language;
use super::meeting::MeetingCode;
use super::recording::Recording;
use super::transcript::{Line, Transcript};
use super::video::Stretch;
use super::voice::{is_heard, join};
use super::{EpochMs, OffsetMs};

/// How long the user may have been speaking when Slack is first seen to show it. Slack shows it about half a second late,
/// and its window is looked at twice a second.
const SHOWN_LATE_MS: OffsetMs = 1_000;
/// Its sound goes on for so long after a huddle, with whatever is said in the room and played by the computer.
const GOES_ON_MS: OffsetMs = 33_000;
/// How much before that Slack's window may have gone for its going to be the end of the huddle.
const GONE_BEFORE_MS: OffsetMs = 7_000;
/// Slack's window is looked at twice a second, and a word can be under way when it closes.
const LAST_WORD_MS: OffsetMs = 1_000;

/// What the program that recorded a huddle calls it. It never changes, so each is brought in once.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct HuddleKey(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Voice {
    User,
    /// Somebody else, by name when it was seen whose turn it was.
    Other(Option<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub start: OffsetMs,
    pub end: OffsetMs,
    pub by: Voice,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Huddle {
    pub started_at: EpochMs,
    /// How long its sound is.
    pub length: OffsetMs,
    /// The name a person gave it. Mostly there is none.
    pub title: String,
    pub said: Vec<Said>,
    /// The moments at which Slack was seen to show the user as speaking, in order. It does not while they are muted.
    pub user_shown: Vec<OffsetMs>,
    /// The last moment at which Slack was seen to show the huddle. `None` when nobody could see it.
    pub seen_until: Option<OffsetMs>,
    /// What went wrong, in the words of the program that recorded it.
    pub problems: Vec<String>,
}

impl Huddle {
    /// When it was over, as far into it. Somebody can hide Slack's window while they talk, so it counts only when the sound
    /// ends soon after, and nobody else was heard before that began to go on by itself.
    fn over(&self) -> OffsetMs {
        let alone = self.length - GOES_ON_MS;
        let went_on = |at| self.said.iter().any(|said| said.by != Voice::User && (at + 1..alone).contains(&said.start));
        let last = self.seen_until.map(|at| at + LAST_WORD_MS);
        last.filter(|at| alone - at <= GONE_BEFORE_MS && !went_on(*at)).map_or(self.length, |at| at.min(self.length))
    }

    /// The recording it becomes, which has no sound yet, and its transcript. The microphone was recorded also while Slack
    /// had it muted, so the others heard only what Slack showed.
    pub fn recorded(&self, own_name: &str, language: Language) -> (Recording, Transcript) {
        let [you, others] = match language {
            Language::English => ["You", "Others"],
            Language::Portuguese => ["Você", "Outros"],
        };
        let own_name = if own_name.is_empty() { you } else { own_name };
        let line = |said: &Said| {
            let (speaker, is_self) = match &said.by {
                Voice::User => (own_name, true),
                Voice::Other(name) => (name.as_deref().unwrap_or(others), false),
            };
            Line { start: said.start, end: said.end, speaker: speaker.into(), is_self, text: said.text.trim().into() }
        };
        let over = self.over();
        let in_it = |said: &&Said| said.start < over && !said.text.trim().is_empty();
        let mut lines: Vec<Line> = self.said.iter().filter(in_it).map(line).collect();
        lines.sort_by_key(|line| line.start);

        let mut recording = Recording::begin(MeetingCode::huddle(), self.title.trim().into(), self.started_at);
        recording.duration = over;
        recording.problems.clone_from(&self.problems);
        let shown = self.user_shown.iter().map(|at| Stretch { from: at - SHOWN_LATE_MS, to: *at });
        let own_voice = join(shown.collect(), over);
        if lines.iter().any(|line| line.is_self && !is_heard(line, &own_voice)) {
            recording.note_problem("Slack did not show the user as speaking in all they said.");
        }
        recording.own_voice = Some(own_voice);
        (recording, Transcript { lines })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: EpochMs = 1_798_036_200_000;

    fn said(start: OffsetMs, by: Voice, text: &str) -> Said {
        Said { start, end: start + 2000, by, text: text.into() }
    }

    fn huddle(said: Vec<Said>, user_shown: &[OffsetMs]) -> Huddle {
        let user_shown = user_shown.to_vec();
        Huddle { started_at: START, length: 60_000, said, user_shown, ..Huddle::default() }
    }

    #[test]
    fn it_is_a_recording_with_the_names_that_were_seen() {
        let ana = || Voice::Other(Some("Ana".into()));
        let said = vec![said(9000, Voice::Other(None), "Oi."), said(4000, ana(), " Bom dia. "), said(6000, ana(), " ")];
        let (recording, transcript) = huddle(said, &[]).recorded("Davi", Language::Portuguese);
        assert_eq!(recording.id.as_str(), "20261223T143000Z-slack-huddle");
        assert_eq!((recording.duration, recording.video_due, recording.problems.len()), (60_000, true, 0));
        let read: Vec<_> = transcript.lines.iter().map(|l| (l.start, l.end, l.speaker.as_str(), &*l.text)).collect();
        assert_eq!(
            read,
            [(4000, 6000, "Ana", "Bom dia."), (9000, 11_000, "Outros", "Oi.")],
            "in the order it was said"
        );
    }

    #[test]
    fn the_user_goes_by_their_name_when_it_is_known() {
        let spoke = huddle(vec![said(4000, Voice::User, "Oi.")], &[4500, 5000, 5500, 6000]);
        let name = |own: &str, language| {
            let (_, transcript) = spoke.recorded(own, language);
            assert!(transcript.lines[0].is_self);
            transcript.lines[0].speaker.clone()
        };
        assert_eq!(name("Davi", Language::English), "Davi");
        assert_eq!([name("", Language::English), name("", Language::Portuguese)], ["You", "Você"]);
    }

    #[test]
    fn the_others_heard_the_user_only_where_slack_showed_it() {
        let own = |start| said(start, Voice::User, "Oi.");
        let voice = |said, shown: &[OffsetMs]| {
            let (recording, _) = huddle(said, shown).recorded("Davi", Language::English);
            let stretches: Vec<_> = recording.own_voice.unwrap().iter().map(|s| (s.from, s.to)).collect();
            (stretches, recording.problems.len())
        };
        let shown = [500, 20_000, 20_500, 21_000, 22_600];
        assert_eq!(voice(vec![own(20_000)], &shown), (vec![(0, 500), (19_000, 21_000), (21_600, 22_600)], 0));
        // They were muted, or nobody could see Slack's window.
        assert_eq!(voice(vec![own(20_000), own(40_000)], &shown).1, 1, "what they said there is told apart");
        assert_eq!(voice(vec![own(20_000)], &[]), (vec![], 1));
        assert_eq!(voice(vec![], &[]), (vec![], 0));
    }

    #[test]
    fn it_is_over_when_its_window_closes_and_not_when_somebody_hides_it() {
        let ends = |seen_until: Option<OffsetMs>, said: Vec<Said>| {
            let (recording, transcript) =
                Huddle { seen_until, ..huddle(said, &[]) }.recorded("Davi", Language::English);
            (recording.duration, transcript.lines.len())
        };
        let ana = |start| said(start, Voice::Other(None), "Tchau.");
        let own = |start| said(start, Voice::User, "Que fome.");
        assert_eq!(
            ends(Some(27_000), vec![ana(26_500), own(27_500), own(28_000)]),
            (28_000, 2),
            "then the user is alone"
        );
        assert_eq!(ends(Some(24_000), vec![ana(26_999), own(30_000)]), (60_000, 2), "somebody else is still there");
        assert_eq!(ends(Some(24_000), vec![ana(25_000)]), (25_000, 0), "they said it as the window closed");
        assert_eq!(ends(Some(24_000), vec![ana(27_000)]), (25_000, 0), "the computer plays something else by then");
        assert_eq!(ends(Some(19_000), vec![own(25_000), own(30_000)]), (20_000, 0), "only the user, in the room");
        assert_eq!(ends(Some(18_999), vec![own(30_000)]), (60_000, 1), "too long before the end");
        assert_eq!(ends(Some(59_800), vec![own(59_000)]), (60_000, 1));
        assert_eq!(ends(None, vec![own(30_000)]), (60_000, 1), "nobody could see it");
    }

    #[test]
    fn what_went_wrong_for_whoever_recorded_it_is_kept() {
        let deaf =
            Huddle { problems: vec!["nothing was heard".into()], title: " Deploy ".into(), ..huddle(vec![], &[]) };
        let (recording, transcript) = deaf.recorded("Davi", Language::English);
        assert_eq!((recording.problems, recording.title.as_str()), (deaf.problems, "Deploy"));
        assert!(transcript.lines.is_empty());
    }
}
