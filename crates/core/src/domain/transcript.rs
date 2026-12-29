//! The transcript: a fold of the caption changes. The same log gives the same transcript every time.
//!
//! Meet rewrites a row while the person speaks, two rows can grow at once, a long row can lose its
//! beginning, and Meet can redraw every row. So nothing is final until the end: the last state of each
//! row wins, and every word remembers when it was first seen.

use std::collections::BTreeMap;
use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::caption::CaptionChange;
use super::speaker::{is_self_label, read_speaker, Speaker};
use super::{EpochMs, OffsetMs};

/// A silence that starts a new line even without punctuation.
const PAUSE_MS: i64 = 4_000;
/// A line without punctuation is cut here, so that it can still be found and jumped to.
const MAX_WORDS_PER_LINE: usize = 60;
/// Words in a row that must agree before a text is taken for the rest of an older one.
const MIN_OVERLAP_WORDS: usize = 4;
/// A text shorter than the old one by this many words, and unlike it, is Meet starting the row over.
const RESTART_SHRINK_WORDS: usize = 40;
/// How long after a row went away the same words can come back in a new row and still be that row.
const REDRAW_MS: i64 = 3_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub start: OffsetMs,
    pub end: OffsetMs,
    pub speaker: String,
    pub is_self: bool,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transcript {
    pub lines: Vec<Line>,
}

impl Transcript {
    /// Folds the changes in the order they were written. `own_name` replaces what Meet calls the local user, unless it is
    /// empty. What Meet wrote under a name that `is_of_another` is nobody's to tell, and stays under that name.
    pub fn from_changes<'a>(
        changes: impl IntoIterator<Item = &'a CaptionChange>,
        started_at: EpochMs,
        own_name: &str,
        is_of_another: &dyn Fn(&str) -> bool,
    ) -> Self {
        Fold::of(changes, is_of_another).finish(started_at, own_name)
    }

    /// For somebody else to read. "You", as Meet calls a user whose name nobody knew, would be whoever reads it.
    pub fn told_by(mut self, name: &str) -> Self {
        for line in self.lines.iter_mut().filter(|line| line.is_self && is_self_label(&line.speaker)) {
            line.speaker = name.to_string();
        }
        self
    }

    /// The people who spoke, in the order they first did.
    pub fn speakers(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for line in &self.lines {
            if !names.contains(&line.speaker) {
                names.push(line.speaker.clone());
            }
        }
        names
    }
}

/// What Meet wrote down of one person.
#[derive(Debug)]
pub(super) struct Captions {
    pub speaker: Speaker,
    /// What each word is compared by, and when it was first seen.
    pub words: Vec<(String, OffsetMs)>,
}

/// Word by word what Meet wrote down, of each person in the order in which it first did.
pub(super) fn by_speaker<'a>(
    changes: impl IntoIterator<Item = &'a CaptionChange>,
    started_at: EpochMs,
    is_of_another: &dyn Fn(&str) -> bool,
) -> Vec<Captions> {
    let mut all: Vec<Captions> = Vec::new();
    for stretch in Fold::of(changes, is_of_another).stretches {
        let words = stretch.settled.into_iter().chain(stretch.words).map(|word| (word.key, word.at - started_at));
        match all.iter_mut().find(|one| one.speaker == stretch.speaker) {
            Some(one) => one.words.extend(words),
            None => all.push(Captions { speaker: stretch.speaker, words: words.collect() }),
        }
    }
    all
}

#[derive(Debug, Clone)]
struct Word {
    text: String,
    /// Lower case, letters and digits only: "promete." and "Promete" are the same word rewritten.
    key: String,
    at: EpochMs,
}

/// What a word is compared by.
pub(super) fn key(word: &str) -> String {
    let key: String = word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    if key.is_empty() {
        word.to_string()
    } else {
        key
    }
}

fn words_of(text: &str, at: EpochMs) -> Vec<Word> {
    text.split_whitespace().map(|word| Word { text: word.to_string(), key: key(word), at }).collect()
}

fn shared_prefix(a: &[Word], b: &[Word]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x.key == y.key).count()
}

fn shared_suffix(a: &[Word], b: &[Word]) -> usize {
    a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x.key == y.key).count()
}

#[derive(Debug)]
struct Stretch {
    speaker: Speaker,
    /// Words Meet dropped from the beginning of the row. They were said, so they stay.
    settled: Vec<Word>,
    words: Vec<Word>,
    gone_at: Option<EpochMs>,
}

#[derive(Debug, Default)]
struct Fold {
    stretches: Vec<Stretch>,
    open: BTreeMap<u64, usize>,
    /// When every row last went away at once, which is what a redraw does and an old row leaving does not.
    wiped_at: Option<EpochMs>,
}

impl Fold {
    fn of<'a>(changes: impl IntoIterator<Item = &'a CaptionChange>, is_of_another: &dyn Fn(&str) -> bool) -> Self {
        let mut fold = Self::default();
        for change in changes {
            fold.apply(change, is_of_another);
        }
        fold
    }

    fn apply(&mut self, change: &CaptionChange, is_of_another: &dyn Fn(&str) -> bool) {
        for row in &change.gone {
            if let Some(index) = self.open.remove(row) {
                self.stretches[index].gone_at = Some(change.t);
                if self.open.is_empty() {
                    self.wiped_at = Some(change.t);
                }
            }
        }
        for row in &change.rows {
            let mut speaker = read_speaker(&row.speaker);
            speaker.is_self &= !is_of_another(&row.speaker);
            let words = words_of(&row.text, change.t);
            if words.is_empty() || (speaker.name.is_empty() && !speaker.is_self) {
                continue;
            }
            let index = match self.open.get(&row.row) {
                Some(&index) if self.stretches[index].speaker == speaker => index,
                _ => self.redrawn(&speaker, &words, change.t).unwrap_or_else(|| self.begin(speaker)),
            };
            let index = match self.stretches[index].rewrite(words) {
                Ok(()) => index,
                Err(words) => {
                    let next = self.begin(self.stretches[index].speaker.clone());
                    self.stretches[next].words = words;
                    next
                }
            };
            self.open.insert(row.row, index);
        }
    }

    fn begin(&mut self, speaker: Speaker) -> usize {
        self.stretches.push(Stretch { speaker, settled: Vec::new(), words: Vec::new(), gone_at: None });
        self.stretches.len() - 1
    }

    /// The stretch a new row continues, when Meet threw the old row away and drew it again.
    fn redrawn(&mut self, speaker: &Speaker, words: &[Word], t: EpochMs) -> Option<usize> {
        let wiped = self.wiped_at.is_some_and(|at| t - at <= REDRAW_MS);
        let index = self.stretches.iter().rposition(|s| {
            let shared = shared_prefix(&s.words, words);
            s.speaker == *speaker
                && s.gone_at.is_some_and(|gone| t - gone <= REDRAW_MS)
                && (shared >= MIN_OVERLAP_WORDS || (wiped && shared > 0 && shared >= s.words.len().min(words.len())))
        })?;
        self.stretches[index].gone_at = None;
        Some(index)
    }

    fn finish(self, started_at: EpochMs, own_name: &str) -> Transcript {
        let mut lines: Vec<Line> = Vec::new();
        for stretch in &self.stretches {
            let name = match &stretch.speaker {
                Speaker { is_self: true, .. } if !own_name.is_empty() => own_name,
                Speaker { name, .. } => name,
            };
            let words: Vec<&Word> = stretch.settled.iter().chain(&stretch.words).collect();
            let said: Vec<_> = words.iter().map(|word| (word.text.as_str(), word.at)).collect();
            for sentence in sentences(&said).into_iter().map(|sentence| &words[sentence]) {
                lines.push(Line {
                    start: (sentence[0].at - started_at).max(0),
                    end: (sentence[sentence.len() - 1].at - started_at).max(0),
                    speaker: name.to_string(),
                    is_self: stretch.speaker.is_self,
                    text: sentence.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
                });
            }
        }
        // Stable: lines that began together keep the order Meet drew them in.
        lines.sort_by_key(|line| line.start);
        Transcript { lines }
    }
}

impl Stretch {
    /// Takes the row's new text, keeping when each word was first seen. Gives the words back when the
    /// text is a new beginning and not this one rewritten.
    fn rewrite(&mut self, mut new: Vec<Word>) -> Result<(), Vec<Word>> {
        let old = &self.words;
        if old.is_empty() {
            self.words = new;
            return Ok(());
        }
        let prefix = shared_prefix(old, &new);
        if prefix < MIN_OVERLAP_WORDS.min(new.len()) {
            if let Some(cut) = lost_beginning(old, &new, prefix) {
                let rest = self.words.split_off(cut);
                self.settled.append(&mut self.words);
                self.words = rest;
                return self.rewrite(new);
            }
            if old.len() >= new.len() + RESTART_SHRINK_WORDS {
                return Err(new);
            }
        }
        let room = old.len().min(new.len()) - prefix;
        let suffix = shared_suffix(old, &new).min(room);
        let (old_end, new_end) = (old.len() - suffix, new.len() - suffix);
        let mut latest = EpochMs::MIN;
        for (i, word) in new.iter_mut().enumerate() {
            let twin = if i < new_end { Some(i).filter(|&i| i < old_end) } else { Some(i - new_end + old_end) };
            if let Some(twin) = twin {
                word.at = old[twin].at;
            }
            latest = latest.max(word.at);
            word.at = latest;
        }
        self.words = new;
        Ok(())
    }
}

/// Where in `old` the text of `new` begins, when Meet dropped the words before it.
fn lost_beginning(old: &[Word], new: &[Word], prefix: usize) -> Option<usize> {
    let enough = MIN_OVERLAP_WORDS.max(prefix + 1);
    (1..old.len()).find(|&cut| {
        let run = shared_prefix(&old[cut..], new);
        run >= enough
    })
}

/// Titles Meet writes with a full stop that does not end a sentence.
const TITLES: &[&str] = &["sr", "sra", "srta", "dr", "dra", "prof", "profa", "mr", "mrs", "ms", "st", "vs"];

pub(super) fn ends_sentence(word: &str, next: Option<&str>) -> bool {
    let bare = word.trim_end_matches(['"', '\'', '”', '’', '»', ')', ']']);
    if bare.ends_with(['?', '!', '…']) {
        return true;
    }
    bare.ends_with('.')
        && !TITLES.contains(&key(word).as_str())
        && next.is_none_or(|next| !next.starts_with(char::is_lowercase))
}

/// Which of the words each sentence has, out of what one person said and when each word of it began.
pub(super) fn sentences(words: &[(&str, i64)]) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = 0;
    for (i, (word, at)) in words.iter().enumerate() {
        let next = words.get(i + 1);
        let pause = next.is_some_and(|(_, next)| next - at >= PAUSE_MS);
        let ends = ends_sentence(word, next.map(|(next, _)| *next));
        if next.is_none() || pause || ends || i + 1 - start >= MAX_WORDS_PER_LINE {
            found.push(start..i + 1);
            start = i + 1;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::super::caption::CaptionRow;
    use super::*;

    const START: EpochMs = 1_000_000;

    /// `(offset, rows, gone)`
    type Step<'a> = (i64, &'a [(u64, &'a str, &'a str)], &'a [u64]);

    fn changes(steps: &[Step]) -> Vec<CaptionChange> {
        steps
            .iter()
            .map(|(t, rows, gone)| CaptionChange {
                t: START + t,
                rows: rows
                    .iter()
                    .map(|(row, speaker, text)| CaptionRow {
                        row: *row,
                        speaker: speaker.to_string(),
                        text: text.to_string(),
                    })
                    .collect(),
                gone: gone.to_vec(),
            })
            .collect()
    }

    fn told(steps: &[Step]) -> Vec<(i64, String)> {
        Transcript::from_changes(&changes(steps), START, "Davi", &|_| false)
            .lines
            .into_iter()
            .map(|l| (l.start, format!("{}: {}", l.speaker, l.text)))
            .collect()
    }

    fn said(steps: &[Step]) -> Vec<String> {
        told(steps).into_iter().map(|(_, text)| text).collect()
    }

    #[test]
    fn a_line_meet_rewrites_as_it_grows_comes_out_once() {
        assert_eq!(
            said(&[
                (0, &[(1, "Ana", "A feira abre.")], &[]),
                (500, &[(1, "Ana", "A feira abre cedo.")], &[]),
                (900, &[(1, "Ana", "A feira abre cedo no sábado.")], &[]),
                (1500, &[(1, "Ana", "A feira abre cedo no sábado que vem.")], &[]),
            ]),
            ["Ana: A feira abre cedo no sábado que vem."]
        );
    }

    #[test]
    fn two_people_talking_at_once_both_come_out_whole() {
        assert_eq!(
            said(&[
                (0, &[(1, "Ana", "Eu acho que a gente")], &[]),
                (400, &[(2, "Bia", "Sim")], &[]),
                (900, &[(1, "Ana", "Eu acho que a gente devia adiar o deploy.")], &[]),
                (
                    1300,
                    &[
                        (1, "Ana", "Eu acho que a gente devia adiar o deploy. Até segunda."),
                        (2, "Bia", "Sim, concordo.")
                    ],
                    &[]
                ),
            ]),
            ["Ana: Eu acho que a gente devia adiar o deploy.", "Bia: Sim, concordo.", "Ana: Até segunda."]
        );
    }

    #[test]
    fn a_row_meet_takes_away_keeps_the_last_text_it_had() {
        assert_eq!(
            said(&[(0, &[(1, "Ana", "Bom dia a todos")], &[]), (9000, &[(2, "Bia", "Oi.")], &[1])]),
            ["Ana: Bom dia a todos", "Bia: Oi."]
        );
    }

    #[test]
    fn a_long_row_is_cut_into_sentences_with_the_time_each_began() {
        assert_eq!(
            told(&[
                (100, &[(1, "Ana", "Bom dia")], &[]),
                (900, &[(1, "Ana", "Bom dia. Vamos")], &[]),
                (2000, &[(1, "Ana", "Bom dia. Vamos começar? Eu")], &[]),
                (2600, &[(1, "Ana", "Bom dia. Vamos começar? Eu falo com o Dr. Silva.")], &[]),
            ]),
            [
                (100, "Ana: Bom dia.".into()),
                (900, "Ana: Vamos começar?".into()),
                (2000, "Ana: Eu falo com o Dr. Silva.".into())
            ]
        );
    }

    #[test]
    fn a_correction_early_in_the_row_does_not_move_the_words_after_it() {
        let lines = told(&[
            (0, &[(1, "Ana", "O deploy do Cai foi ontem.")], &[]),
            (5000, &[(1, "Ana", "O deploy do Cai foi ontem. Subiu bem.")], &[]),
            (9000, &[(1, "Ana", "O deploy do Caio foi ontem. Subiu bem. Tudo certo.")], &[]),
        ]);
        assert_eq!(
            lines,
            [
                (0, "Ana: O deploy do Caio foi ontem.".into()),
                (5000, "Ana: Subiu bem.".into()),
                (9000, "Ana: Tudo certo.".into())
            ]
        );
    }

    #[test]
    fn a_pause_starts_a_new_line_when_there_is_no_punctuation() {
        assert_eq!(
            told(&[
                (0, &[(1, "Ana", "então é isso")], &[]),
                (PAUSE_MS, &[(1, "Ana", "então é isso valeu gente")], &[])
            ]),
            [(0, "Ana: então é isso".into()), (PAUSE_MS, "Ana: valeu gente".into())]
        );
        assert_eq!(
            said(&[
                (0, &[(1, "Ana", "então é isso")], &[]),
                (PAUSE_MS - 1, &[(1, "Ana", "então é isso valeu gente")], &[])
            ])
            .len(),
            1
        );
    }

    #[test]
    fn the_beginning_meet_drops_from_a_long_row_is_kept() {
        assert_eq!(
            said(&[
                (0, &[(1, "Ana", "Primeiro o orçamento. Depois a gente olha o cronograma.")], &[]),
                (800, &[(1, "Ana", "Depois a gente olha o cronograma. E fecha.")], &[]),
                (1200, &[(1, "Ana", "Depois a gente olha o cronograma. E fecha hoje.")], &[]),
            ]),
            ["Ana: Primeiro o orçamento.", "Ana: Depois a gente olha o cronograma.", "Ana: E fecha hoje."]
        );
    }

    #[test]
    fn a_row_meet_empties_and_starts_over_does_not_erase_what_was_said() {
        let long = (0..60).map(|i| format!("palavra{i}")).collect::<Vec<_>>().join(" ") + ".";
        let lines = said(&[(0, &[(1, "Ana", &long)], &[]), (900, &[(1, "Ana", "Outro assunto agora.")], &[])]);
        assert_eq!(lines, [format!("Ana: {long}"), "Ana: Outro assunto agora.".into()]);
    }

    #[test]
    fn rows_redrawn_with_new_numbers_are_not_said_twice() {
        assert_eq!(
            said(&[
                (0, &[(1, "Ana", "Vamos começar pelo deploy"), (2, "Bia", "Ok.")], &[]),
                (500, &[(3, "Ana", "Vamos começar pelo deploy de ontem."), (4, "Bia", "Ok.")], &[1, 2]),
            ]),
            ["Ana: Vamos começar pelo deploy de ontem.", "Bia: Ok."]
        );
    }

    #[test]
    fn the_same_short_answer_given_again_is_another_line() {
        // The third "Sim." arrives as the first row leaves, with another row still on screen.
        assert_eq!(
            said(&[
                (0, &[(1, "Bia", "Sim.")], &[]),
                (8000, &[(2, "Ana", "Certeza?")], &[]),
                (9000, &[(3, "Bia", "Sim.")], &[1]),
            ]),
            ["Bia: Sim.", "Ana: Certeza?", "Bia: Sim."]
        );
    }

    #[test]
    fn a_row_given_to_somebody_else_is_a_new_line() {
        assert_eq!(
            said(&[(0, &[(1, "Ana", "Oi gente.")], &[]), (700, &[(1, "Bia", "Oi Ana.")], &[])]),
            ["Ana: Oi gente.", "Bia: Oi Ana."]
        );
    }

    #[test]
    fn the_local_user_gets_the_accounts_name_in_either_language() {
        assert_eq!(
            said(&[(0, &[(1, "You", "Morning.")], &[]), (5000, &[(2, "Você", "Bom dia.")], &[])]),
            ["Davi: Morning.", "Davi: Bom dia."]
        );
        let nameless = changes(&[(0, &[(1, "Você", "Bom dia.")], &[])]);
        let lines = Transcript::from_changes(&nameless, START, "", &|_| false).lines;
        assert_eq!((lines[0].speaker.as_str(), lines[0].is_self), ("Você", true), "in the language of the call's page");
    }

    #[test]
    fn a_user_whose_name_nobody_knew_has_one_for_the_others() {
        let rows = [(1, "You", "Morning."), (2, "Ana Lima (You)", "Hi."), (3, "Você", "Bom dia."), (4, "Bia", "Oi.")];
        let told = Transcript::from_changes(&changes(&[(0, &rows, &[])]), START, "", &|name| name == "Você");
        let told = told.told_by("Who recorded");
        let names: Vec<_> = told.lines.iter().map(|line| line.speaker.as_str()).collect();
        assert_eq!(names, ["Who recorded", "Ana Lima", "Você", "Bia"], "a guest keeps the name they typed");
    }

    #[test]
    fn what_a_guest_who_typed_you_said_is_not_the_users() {
        let both = changes(&[(0, &[(1, "You", "Morning.")], &[]), (5000, &[(2, "Você", "Bom dia.")], &[])]);
        let lines = Transcript::from_changes(&both, START, "Davi", &|name| name == "You").lines;
        let whose = |line: &Line| (line.speaker.clone(), line.is_self);
        assert_eq!([whose(&lines[0]), whose(&lines[1])], [("You".into(), false), ("Davi".into(), true)]);
    }

    #[test]
    fn what_somebody_was_captioned_with_is_told_word_by_word() {
        let steps = changes(&[
            (0, &[(1, "Ana", "Primeiro o orçamento. Depois a gente olha.")], &[]),
            (800, &[(1, "Ana", "Depois a gente olha. Certo?"), (2, "You", "Sim.")], &[]),
            (900, &[(3, "Ana", "Ótimo.")], &[1]),
        ]);
        let told = by_speaker(&steps, START, &|_| false);
        let of = |who: usize| told[who].words.iter().map(|(word, at)| (word.as_str(), *at)).collect::<Vec<_>>();
        let first = ["primeiro", "o", "orçamento", "depois", "a", "gente", "olha"].map(|word| (word, 0));
        assert_eq!(of(0), [&first[..], &[("certo", 800), ("ótimo", 900)]].concat());
        assert_eq!((of(1), told[1].speaker.is_self, told.len()), (vec![("sim", 800)], true, 2));
        assert!(!by_speaker(&steps, START, &|name| name == "You")[1].speaker.is_self);
    }

    #[test]
    fn words_seen_before_the_recording_started_sit_at_its_beginning() {
        assert_eq!(told(&[(-3000, &[(1, "Ana", "Oi.")], &[])]), [(0, "Ana: Oi.".into())]);
    }

    #[test]
    fn a_row_with_no_name_is_not_a_line() {
        assert!(said(&[(0, &[(1, "", "Jump to bottom")], &[])]).is_empty());
    }
}
