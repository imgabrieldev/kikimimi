//! Whose words they are. The user's come from a side of their own. All the others share one, so there the words are held
//! against the moments at which Slack showed each person as speaking.

use super::huddle::Person;
use super::speech::Word;
use super::transcript::{ends_sentence, sentences, Line};
use super::video::Stretch;
use super::OffsetMs;

/// What it costs to say that a word is somebody's: how far it is from the moments they spoke in, and no more than this.
pub(super) const FAR_MS: OffsetMs = 2_000;
/// What it costs to say that nobody knows whose it is.
pub(super) const NOBODY_MS: OffsetMs = 900;
/// What it costs when Slack showed two people at that moment and this one for longer. Whoever says a word while another
/// one speaks is shown for that word alone.
const LONGER_MS: OffsetMs = 300;
/// What it costs to say that somebody else goes on: much in the middle of a sentence, and nothing after a pause.
const TURNS: [(OffsetMs, OffsetMs); 3] = [(1_000, 0), (300, 100), (OffsetMs::MIN, 600)];
/// Who ended a sentence can be answered at once, as if there had been this pause.
const ENDED_MS: OffsetMs = 300;

/// For each word its place among the people, or `None` where nobody can tell. With one person there every word is theirs.
pub fn whose(words: &[Word], people: &[&Person]) -> Vec<Option<usize>> {
    if people.len() < 2 {
        return vec![(!people.is_empty()).then_some(0); words.len()];
    }
    let how_long = |who: usize, at: OffsetMs| over(&people[who].spoke, at).map(|one| one.to - one.from);
    // One more than there are people: nobody.
    let told = cheapest(words, people.len() + 1, |i, who| {
        let middle = (words[i].start + words[i].end) / 2;
        let Some(person) = people.get(who) else { return NOBODY_MS };
        let Some(own) = how_long(who, middle) else { return distance(&person.spoke, middle).min(FAR_MS) };
        let is_longer = (0..people.len()).any(|other| how_long(other, middle).is_some_and(|one| one < own));
        LONGER_MS * OffsetMs::from(is_longer)
    });
    told.into_iter().map(|who| (who < people.len()).then_some(who)).collect()
}

/// Which of so many each word is, when `cost` says what it costs to say so of the word at a place, and another one than
/// for the word before costs a turn. It is the cheapest way to tell all of them at once, so that a word between two others
/// goes with them. Of two that cost the same it is the first.
pub(super) fn cheapest(words: &[Word], count: usize, cost: impl Fn(usize, usize) -> OffsetMs) -> Vec<usize> {
    let least = |costs: &[OffsetMs]| (0..costs.len()).min_by_key(|which| costs[*which]).unwrap_or(0);
    let mut so_far = vec![0; count];
    let mut came_from: Vec<Vec<usize>> = Vec::with_capacity(words.len());
    for (i, word) in words.iter().enumerate() {
        let pause = i.checked_sub(1).map_or(OffsetMs::MAX, |before| pause(&words[before], word));
        let turn = TURNS.iter().find(|(least, _)| pause >= *least).map_or(0, |(_, turn)| *turn);
        let best = least(&so_far);
        let from = |which: usize| if so_far[which] <= so_far[best] + turn { which } else { best };
        let before: Vec<usize> = (0..count).map(from).collect();
        let reach = |which: usize| {
            let change = if before[which] == which { 0 } else { turn };
            so_far[before[which]] + change + cost(i, which)
        };
        so_far = (0..count).map(reach).collect();
        came_from.push(before);
    }
    let mut which = least(&so_far);
    let mut told = vec![which; words.len()];
    for (i, before) in came_from.iter().enumerate().rev() {
        told[i] = which;
        which = before[which];
    }
    told
}

fn pause(before: &Word, word: &Word) -> OffsetMs {
    let silence = word.start - before.end;
    if ends_sentence(&before.text, Some(&word.text)) {
        silence.max(ENDED_MS)
    } else {
        silence
    }
}

/// The one of these that a moment is in. They are in order and apart from each other.
fn over(stretches: &[Stretch], at: OffsetMs) -> Option<&Stretch> {
    stretches.get(stretches.partition_point(|stretch| stretch.to < at)).filter(|stretch| stretch.from <= at)
}

/// How far a moment is from the nearest of these.
pub(super) fn distance(stretches: &[Stretch], at: OffsetMs) -> OffsetMs {
    let next = stretches.partition_point(|stretch| stretch.to < at);
    let to_next = stretches.get(next).map_or(FAR_MS, |stretch| (stretch.from - at).max(0));
    let to_last = next.checked_sub(1).map_or(FAR_MS, |last| at - stretches[last].to);
    to_next.min(to_last)
}

/// The words as lines, a new one for each sentence and whenever somebody else speaks. `speaker` tells the name for each
/// place that [`whose`] gave.
pub fn lines(
    words: &[Word],
    whose: &[Option<usize>],
    speaker: impl Fn(Option<usize>) -> String,
    is_self: bool,
) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut rest = words;
    for turn in whose.chunk_by(|one, other| one == other) {
        let (said, later) = rest.split_at(turn.len());
        rest = later;
        let spoken: Vec<_> = said.iter().map(|word| (word.text.as_str(), word.start)).collect();
        for sentence in sentences(&spoken) {
            let words = &said[sentence];
            lines.push(Line {
                start: words[0].start,
                end: words[words.len() - 1].end,
                speaker: speaker(turn[0]),
                is_self,
                text: words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" "),
            });
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str, spoke: &[(OffsetMs, OffsetMs)]) -> Person {
        let spoke = spoke.iter().map(|(from, to)| Stretch { from: *from, to: *to }).collect();
        Person { name: name.into(), is_user: false, seen: Vec::new(), spoke }
    }

    /// Words of 300 ms, one right after the other.
    fn run(from: OffsetMs, count: i64) -> Vec<Word> {
        let word = |i| Word { start: from + i * 300, end: from + i * 300 + 300, text: format!("w{i}") };
        (0..count).map(word).collect()
    }

    /// The words of `text`, as [`run`] has them.
    fn said(from: OffsetMs, text: &str) -> Vec<Word> {
        let texts: Vec<&str> = text.split(' ').collect();
        let words = run(from, texts.len() as i64);
        words.into_iter().zip(texts).map(|(word, text)| Word { text: text.into(), ..word }).collect()
    }

    /// `A` and `B` for the first two people, and `-` for nobody.
    fn told(words: &[Word], people: &[Person]) -> String {
        let people: Vec<&Person> = people.iter().collect();
        whose(words, &people).iter().map(|who| who.map_or('-', |who| char::from(b'A' + who as u8))).collect()
    }

    #[test]
    fn with_one_person_there_every_word_is_theirs() {
        assert_eq!(told(&run(0, 3), &[person("Ana", &[])]), "AAA");
        assert_eq!(told(&run(0, 3), &[]), "---");
    }

    #[test]
    fn a_word_is_of_whoever_was_shown_while_it_was_said() {
        let people = [person("Ana", &[(0, 3000)]), person("Bia", &[(3300, 6300)])];
        assert_eq!(told(&[run(0, 10), run(3300, 10)].concat(), &people), "AAAAAAAAAABBBBBBBBBB");
    }

    #[test]
    fn a_word_that_slack_missed_goes_with_the_sentence_it_is_in() {
        let people = [person("Ana", &[(0, 1800), (4500, 7500)]), person("Bia", &[(19_500, 20_500)])];
        assert_eq!(told(&run(0, 25), &people), "A".repeat(25), "Ana was not shown for a second in the middle of it");
    }

    #[test]
    fn who_says_one_word_over_somebody_does_not_take_the_ones_around_it() {
        let people = [person("Ana", &[(0, 6000)]), person("Bia", &[(3000, 3700)])];
        assert_eq!(told(&run(0, 20), &people), "A".repeat(20));
        // After a pause it is a turn of its own.
        let answered = [run(0, 5), run(2600, 1), run(4000, 5)].concat();
        let people = [person("Ana", &[(0, 1500), (4000, 5500)]), person("Bia", &[(2500, 3000)])];
        assert_eq!(told(&answered, &people), "AAAAABAAAAA");
    }

    #[test]
    fn after_a_pause_a_word_is_of_whoever_is_nearer_and_in_a_sentence_it_is_not() {
        // Ana speaks until 3,000, and Bia from 5,000 on.
        let people = [person("Ana", &[(0, 3000)]), person("Bia", &[(5000, 7500)])];
        assert_eq!(told(&[run(0, 10), run(4050, 1)].concat(), &people), "AAAAAAAAAAB");
        assert_eq!(told(&run(0, 14), &people), "A".repeat(14));
        // After a shorter pause Ana goes on, unless Bia is nearer by more than a tenth of a second.
        let with_bia_from = |from: OffsetMs| {
            let people = [person("Ana", &[(0, 3000)]), person("Bia", &[(from, 7500)])];
            told(&[run(0, 10), run(3700, 1)].concat(), &people)
        };
        assert_eq!([4650, 4550].map(with_bia_from), ["AAAAAAAAAAA", "AAAAAAAAAAB"]);
    }

    #[test]
    fn what_is_far_from_everybody_is_of_nobody() {
        let people = [person("Ana", &[(0, 3000)]), person("Bia", &[(29_500, 30_500)])];
        assert_eq!(told(&[run(0, 5), run(10_000, 5)].concat(), &people), "AAAAA-----");
        // The middle of a word counts, 150 ms after it began.
        let near = |late: OffsetMs| told(&run(3000 + late, 1), &people);
        assert_eq!([near(700), near(800)], ["A", "-"]);
    }

    #[test]
    fn one_long_word_is_of_whoever_says_the_words_around_it() {
        // A number is one word, however long it takes to read it out. Slack shows Ana only where it begins and ends.
        let number = Word { start: 1500, end: 7500, text: "11987654321".into() };
        let words = [run(0, 5), vec![number], run(7500, 5)].concat();
        let people = [person("Ana", &[(0, 1500), (7500, 9000)]), person("Bia", &[(19_500, 20_500)])];
        assert_eq!(told(&words, &people), "A".repeat(11));
    }

    #[test]
    fn a_short_answer_between_two_sentences_is_of_whoever_gave_it() {
        // Ana asks, Bia answers 200 ms later, and Ana goes on 200 ms after that. Slack shows Ana all the time.
        let words = [
            said(0, "Hoje a gente fecha o painel e depois olha tudo?"),
            said(3200, "Sim."),
            said(3700, "Ótimo, então."),
        ];
        let people = [person("Ana", &[(0, 7000)]), person("Bia", &[(3200, 3700)])];
        assert_eq!(told(&words.concat(), &people), "AAAAAAAAAABAA");
        let the_other_way_round = [person("Ana", &[(3200, 3700)]), person("Bia", &[(0, 7000)])];
        assert_eq!(told(&words.concat(), &the_other_way_round), "BBBBBBBBBBABB");
        // Nothing tells two apart who are shown for as long, and whoever was speaking goes on.
        let both = [person("Ana", &[(0, 7000)]), person("Bia", &[(0, 7000)])];
        assert_eq!(told(&words.concat(), &both), "A".repeat(13));
    }

    #[test]
    fn nobody_takes_a_word_in_the_middle_of_a_sentence_without_a_pause() {
        let people = [person("Ana", &[(0, 7000)]), person("Bia", &[(1800, 2300)])];
        let middle = |pause: OffsetMs| [run(0, 6), run(1800 + pause, 1), run(2100 + 2 * pause, 6)].concat();
        assert_eq!(told(&middle(0), &people), "A".repeat(13));
        let later = [person("Ana", &[(0, 7000)]), person("Bia", &[(2200, 2700)])];
        assert_eq!(told(&middle(400), &later), "AAAAAABAAAAAA", "with one of 400 ms on both sides it is a turn");
    }

    #[test]
    fn a_line_ends_with_its_sentence_and_when_somebody_else_speaks() {
        let word = |start, text: &str| Word { start, end: start + 200, text: text.into() };
        let words = [word(0, "Bom"), word(300, "dia."), word(600, "Tudo"), word(900, "bem?"), word(1200, "Tudo.")];
        let whose = [Some(0), Some(0), Some(0), Some(1), Some(1)];
        let name = |who: Option<usize>| who.map_or("?", |who| ["Ana", "Bia"][who]).to_string();
        let told: Vec<_> = lines(&words, &whose, name, false)
            .into_iter()
            .map(|l| (l.start, l.end, l.speaker + ": " + &l.text))
            .collect();
        assert_eq!(
            told,
            [
                (0, 500, "Ana: Bom dia.".into()),
                (600, 800, "Ana: Tudo".into()),
                (900, 1100, "Bia: bem?".into()),
                (1200, 1400, "Bia: Tudo.".into())
            ]
        );
        assert!(lines(&[], &[], name, true).is_empty());
    }
}
