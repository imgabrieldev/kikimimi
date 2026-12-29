//! Without headphones the microphone hears the others too, and what they say comes a second time, as the user's. Two
//! things give that away: the others said the same words at that moment, and Slack does not show the user as speaking,
//! because it takes the echo out of what it hears. While it does show them, what is heard is theirs.

use super::huddle::Person;
use super::speech::Word;
use super::transcript::key;
use super::turns::{cheapest, distance, FAR_MS};
use super::OffsetMs;

/// How much earlier or later than here a word of the others may begin and still be the same one. The sound takes a moment
/// through the room, and nobody can tell to the tenth of a second when a word began.
const EARLIER_MS: OffsetMs = 800;
const LATER_MS: OffsetMs = 400;
/// With headphones on, the microphone hears nobody else, and the same word on both sides is an answer. So first it has to
/// be clear that it does hear them, from so many of the same words in a minute before and after, and from their share in
/// all that was heard while the others spoke: one in so many.
const AROUND_MS: OffsetMs = 60_000;
const LEAST_SAME: usize = 8;
const ONE_IN: usize = 3;
/// What it costs to take a word that both sides have for an echo while that is not clear. Slack has to show the user
/// silent for it, and a word stays that stands among others that only the user said.
const UNCLEAR_MS: OffsetMs = 1_800;
/// What it costs to take a word for an echo when the others were speaking and said another one. A bad echo is misheard.
const OTHER_WORD_MS: OffsetMs = 500;
/// What it costs to take a word for the user's while Slack's window was out of sight. By the cost above, six of ten words
/// have to be the same then.
const UNSEEN_MS: OffsetMs = 200;
/// What cannot be.
const NEVER_MS: OffsetMs = 2 * FAR_MS;

/// What the others did while a word was heard here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Others {
    Silent,
    Speaking,
    SayingIt,
}

/// What the user said, out of all that their microphone heard.
pub fn without_echo(heard: &[Word], others: &[Word], user: Option<&Person>) -> Vec<Word> {
    let meanwhile: Vec<Others> = heard.iter().map(|word| while_heard(word, others)).collect();
    let hears_them = hears_them(heard, &meanwhile);
    // What it costs to take a word for the user's: nothing while they were shown.
    let of_the_user = |word: &Word| {
        let middle = (word.start + word.end) / 2;
        let in_sight = |user: &&Person| user.seen.iter().any(|seen| (seen.from..seen.to).contains(&middle));
        user.filter(in_sight).map_or(UNSEEN_MS, |user| distance(&user.spoke, middle).min(FAR_MS))
    };
    let echo = |i: usize| match (meanwhile[i], of_the_user(&heard[i])) {
        (_, 0) | (Others::Silent, _) => NEVER_MS,
        (Others::Speaking, _) if hears_them[i] => OTHER_WORD_MS,
        (Others::Speaking, _) => NEVER_MS,
        (Others::SayingIt, _) if hears_them[i] => 0,
        (Others::SayingIt, _) => UNCLEAR_MS,
    };
    let is_echo = cheapest(heard, 2, |i, which| if which == 0 { of_the_user(&heard[i]) } else { echo(i) });
    heard.iter().zip(is_echo).filter(|(_, is_echo)| *is_echo == 0).map(|(word, _)| word.clone()).collect()
}

fn while_heard(word: &Word, others: &[Word]) -> Others {
    let first = others.partition_point(|other| other.end + EARLIER_MS < word.start);
    let near = others[first..].iter().take_while(|other| other.start - LATER_MS <= word.end);
    let began = word.start - EARLIER_MS..=word.start + LATER_MS;
    near.fold(Others::Silent, |before, other| match before {
        Others::SayingIt => before,
        _ if began.contains(&other.start) && are_alike(&key(&other.text), &key(&word.text)) => Others::SayingIt,
        _ => Others::Speaking,
    })
}

/// The same word, or one that only ends in another way, as a word that is heard badly often does.
pub(super) fn are_alike(one: &str, other: &str) -> bool {
    let shared = one.chars().zip(other.chars()).take_while(|(a, b)| a == b).count();
    one == other || (shared >= 3 && shared * 2 >= one.chars().count().max(other.chars().count()))
}

/// For each word, whether the microphone hears the others at that time.
fn hears_them(heard: &[Word], meanwhile: &[Others]) -> Vec<bool> {
    let around = |word: &Word| {
        let from = heard.partition_point(|other| other.start < word.start - AROUND_MS);
        let to = heard.partition_point(|other| other.start <= word.start + AROUND_MS);
        let count = |what: fn(&Others) -> bool| meanwhile[from..to].iter().filter(|others| what(others)).count();
        let same = count(|others| *others == Others::SayingIt);
        same >= LEAST_SAME && same * ONE_IN >= count(|others| *others != Others::Silent)
    };
    heard.iter().map(around).collect()
}

#[cfg(test)]
mod tests {
    use super::super::video::Stretch;
    use super::*;

    /// Words of 300 ms, one right after the other.
    fn said(from: OffsetMs, text: &str) -> Vec<Word> {
        let word = |(i, text): (usize, &str)| {
            let start = from + i as OffsetMs * 300;
            Word { start, end: start + 300, text: text.into() }
        };
        text.split(' ').enumerate().map(word).collect()
    }

    /// The user, in sight for ten minutes, and shown while they spoke.
    fn user(spoke: &[(OffsetMs, OffsetMs)]) -> Person {
        let spoke = spoke.iter().map(|(from, to)| Stretch { from: *from, to: *to }).collect();
        Person { name: "Davi".into(), is_user: true, seen: vec![Stretch { from: 0, to: 600_000 }], spoke }
    }

    fn text(words: &[Word]) -> String {
        words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    const LONG: &str = "Hoje a gente fecha o painel novo e depois olha os alertas que chegaram.";

    /// The microphone hears what the others say a little later, and one word in five in another way.
    fn echo(others: &[Word]) -> Vec<Word> {
        let later = |(i, word): (usize, &Word)| {
            let text = if i % 5 == 4 { "hum".into() } else { word.text.to_lowercase() };
            Word { start: word.start + 120, end: word.end + 120, text }
        };
        others.iter().enumerate().map(later).collect()
    }

    #[test]
    fn what_the_loudspeakers_say_is_not_the_users() {
        let others = said(1000, LONG);
        assert_eq!(text(&without_echo(&echo(&others), &others, Some(&user(&[])))), "");
        assert_eq!(text(&without_echo(&echo(&others), &others, None)), "", "nor when nobody saw Slack's window");
    }

    #[test]
    fn an_answer_right_after_it_is_the_users() {
        let others = said(1000, LONG);
        let answer = said(5300, "Pode deixar comigo.");
        let heard = [echo(&others), answer].concat();
        assert_eq!(text(&without_echo(&heard, &others, Some(&user(&[(5300, 6200)])))), "Pode deixar comigo.");
        assert_eq!(text(&without_echo(&heard, &others, None)), "Pode deixar comigo.");
    }

    #[test]
    fn a_short_answer_in_a_pause_of_the_others_is_the_users_while_slack_shows_them() {
        for answer in ["Sim.", "Pode ser.", "Acho que pode sim."] {
            for pause in [150, 300, 800] {
                let before = said(1000, LONG);
                let mine = said(before.last().unwrap().end + pause, answer);
                let (from, to) = (mine[0].start, mine.last().unwrap().end);
                let after = said(to + pause, LONG);
                let heard = [echo(&before), mine, echo(&after)].concat();
                let kept = without_echo(&heard, &[before, after].concat(), Some(&user(&[(from, to)])));
                assert_eq!(text(&kept), answer, "{pause} ms after it");
            }
        }
    }

    #[test]
    fn a_word_that_the_user_repeats_is_theirs_while_slack_shows_them() {
        let before = said(1000, &format!("{LONG} E amanhã."));
        let again = said(before.last().unwrap().end + 200, "Amanhã?");
        let later = said(20_000, LONG);
        let heard = [echo(&before), again.clone(), echo(&later)].concat();
        let others = [before, later].concat();
        let shown = user(&[(again[0].start, again[0].end)]);
        assert_eq!(text(&without_echo(&heard, &others, Some(&shown))), "Amanhã?");
        assert_eq!(text(&without_echo(&heard, &others, Some(&user(&[])))), "", "and else it is one more echo");
    }

    #[test]
    fn what_the_user_says_over_somebody_stays() {
        let others = said(1000, LONG);
        // They speak from the sixth word on, and louder than the loudspeakers.
        let over = said(2600, "espera que esse painel eu já fechei ontem");
        let heard = [echo(&others[..4]), over.clone()].concat();
        let more = said(20_000, LONG);
        let (all, others) = ([heard, echo(&more)].concat(), [others, more].concat());
        assert_eq!(text(&without_echo(&all, &others, Some(&user(&[(2600, 5000)])))), text(&over));
    }

    #[test]
    fn an_echo_that_is_heard_badly_is_not_the_users_while_slack_shows_them_silent() {
        let (before, later) = (said(1000, LONG), said(20_000, LONG));
        let badly = said(20_120, "hoje até vende flecha aos papéis bobos de pólen ontem");
        let (heard, others) = ([echo(&before), badly.clone()].concat(), [before, later].concat());
        assert_eq!(text(&without_echo(&heard, &others, Some(&user(&[])))), "");
        assert_eq!(text(&without_echo(&heard, &others, None)), text(&badly), "nobody saw it, so nobody can tell");
    }

    #[test]
    fn an_echo_whose_words_end_in_another_way_is_an_echo_all_the_same() {
        let others = said(1000, LONG);
        let bent = |word: Word| Word { text: format!("{}s", word.text.trim_end_matches('.')), ..word };
        let heard: Vec<_> = echo(&others).into_iter().map(bent).collect();
        assert_eq!(text(&without_echo(&heard, &others, Some(&user(&[])))), "");
    }

    #[test]
    fn while_the_window_is_hidden_nothing_speaks_against_the_user() {
        let (before, later) = (said(1000, LONG), said(20_000, LONG));
        let over = said(21_600, "espera que esse painel eu já fechei ontem");
        let heard = [echo(&before), echo(&later[..4]), over.clone()].concat();
        let hidden = Person { seen: vec![Stretch { from: 0, to: 10_000 }], ..user(&[]) };
        assert_eq!(text(&without_echo(&heard, &[before, later].concat(), Some(&hidden))), text(&over));
    }

    #[test]
    fn with_headphones_on_the_same_words_are_an_answer() {
        // Both greet each other, and that is all of the same words there are in two minutes.
        let others = [said(1000, "Bom dia, tudo bem?"), said(10_000, LONG)].concat();
        let heard = [said(1700, "Bom dia, tudo bem?"), said(16_000, "Tudo certo por aqui.")].concat();
        assert_eq!(text(&without_echo(&heard, &others, None)), text(&heard));
        let shown = user(&[(1700, 2900), (16_000, 17_200)]);
        assert_eq!(text(&without_echo(&heard, &others, Some(&shown))), text(&heard));
        // Many words on both sides at once, and of those only the common ones are the same.
        let over =
            said(10_000, "Hoje a outra parte da equipe olha isso a tarde e a gente depois fala com o cliente deles");
        assert!(text(&without_echo(&over, &others, Some(&user(&[])))) == text(&over));
    }

    #[test]
    fn a_few_words_of_the_others_are_no_answer_while_slack_shows_the_user_silent() {
        let others = [said(1000, "Oi, tudo bem?"), said(4000, "Me liga depois.")].concat();
        let heard = [echo(&others[..3]), echo(&others[3..])].concat();
        assert_eq!(text(&without_echo(&heard, &others, Some(&user(&[])))), "");
        assert_eq!(text(&without_echo(&heard, &others, None)), text(&heard), "nobody saw it");
        // The user speaks for minutes, and somebody says a word now and then.
        let (mut others, mut heard, mut spoke) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..12 {
            let (from, word) = (i * 10_000, said(i * 10_000 + 7000, "Certo."));
            heard.extend(said(from, LONG));
            spoke.push((from, from + 4200));
            heard.extend(echo(&word));
            others.extend(word);
        }
        assert_eq!(text(&without_echo(&heard, &others, Some(&user(&spoke)))), [LONG; 12].join(" "));
    }

    #[test]
    fn small_words_that_both_sides_say_all_the_time_are_no_echo() {
        // Everybody talks at once. Two words of each sentence are the same at the same moment, and there are four.
        let talk = |text: &str| (0..4).flat_map(|i| said(i * 10_000, text)).collect::<Vec<_>>();
        let others = talk("que bom porque assim que der a gente fecha isso e manda que eles já estão pedindo faz dias");
        let heard =
            talk("que eu saiba nada disso foi visto e também que falta uma parte que ninguém escreveu ainda hoje");
        assert_eq!(text(&without_echo(&heard, &others, Some(&user(&[])))), text(&heard));
    }

    #[test]
    fn headphones_can_come_on_and_off_in_the_middle() {
        let greeting = |at| said(at, "Bom dia, tudo bem?");
        for (aloud, with_headphones) in [(1000, 90_000), (90_000, 1000)] {
            let (long, answer) = (said(aloud, LONG), greeting(with_headphones + 700));
            let mut others = [long.clone(), greeting(with_headphones)].concat();
            let mut heard = [echo(&long), answer.clone()].concat();
            others.sort_by_key(|word| word.start);
            heard.sort_by_key(|word| word.start);
            assert_eq!(text(&without_echo(&heard, &others, None)), text(&answer));
        }
    }

    #[test]
    fn what_was_said_while_the_others_were_silent_is_the_users_even_when_slack_had_them_muted() {
        let others = said(1000, LONG);
        let aside = said(30_000, "já vou descer");
        let heard = [echo(&others), aside].concat();
        assert_eq!(text(&without_echo(&heard, &others, Some(&user(&[])))), "já vou descer");
    }

    #[test]
    fn a_word_is_the_same_when_it_is_heard_a_little_different() {
        for (one, other, alike) in [
            ("painel", "painel", true),
            ("painel", "painéis", true),
            ("fecha", "fechar", true),
            ("a", "a", true),
            ("a", "as", false),
            ("com", "como", true),
            ("não", "nada", false),
            ("para", "paralelepípedo", false),
        ] {
            assert_eq!((are_alike(one, other), are_alike(other, one)), (alike, alike), "{one} {other}");
        }
    }

    #[test]
    fn a_word_is_an_echo_only_near_the_moment_it_was_said() {
        let others = said(10_000, "painel");
        let at = |start: OffsetMs| while_heard(&Word { start, end: start + 300, text: "Painel!".into() }, &others);
        // The sound is 0.8 s on its way at the most, and either word can be told a little early.
        assert_eq!([at(9_600), at(10_000), at(10_800)], [Others::SayingIt; 3]);
        assert_eq!([at(9_599), at(10_801)], [Others::Speaking; 2]);
        assert_eq!([at(9_000), at(11_101)], [Others::Silent; 2]);
    }
}
