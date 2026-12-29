//! A huddle of Slack as it is seen from the outside. Slack runs it in an app of its own and tells nobody of it, so there
//! is only what that app does with the sound, and what stands in the huddle's window.

use serde::{Deserialize, Serialize};

use super::echo::without_echo;
use super::feed::FeedEvent;
use super::language::Language;
use super::recording::Recording;
use super::sign::Sign;
use super::speaker::read_speaker;
use super::speech::{Speech, Word};
use super::transcript::Transcript;
use super::turns::{lines, whose};
use super::video::{joined, Size, Stretch};
use super::{EpochMs, OffsetMs};

/// How long the sign that somebody speaks can be away and still be the same one. Slack drops it between two words.
const BLINK_MS: OffsetMs = 600;
/// A silence after which what the user says is a line of its own. Of each line Slack's sign tells whether the others heard
/// it, and that is away while somebody stops to think.
const THINKS_MS: OffsetMs = 1_500;

/// What is noted of a huddle in which not one sound of the others was heard, or not one word while they spoke.
pub const OTHERS_UNHEARD: &str = "Nothing was heard of the others.";
/// How long Slack shows them as speaking before it is strange that no word of theirs was heard.
const STRANGE_MS: OffsetMs = 5_000;

/// The two sounds of a huddle. The others come out of Slack and the user goes into the microphone, so nobody has to find
/// out which of them it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Others,
    User,
}

/// A piece of one side, in one channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub side: Side,
    /// When its first sample was in the air, and not when it was handed over.
    pub at: EpochMs,
    /// How many samples make a second.
    pub rate: u32,
    pub samples: Vec<i16>,
}

/// A piece of a film of the huddle's window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// Which film it goes on with. There is another one after the window was out of sight for long.
    pub film: usize,
    /// When the first picture of that film was there.
    pub from: EpochMs,
    /// How far the film goes with this piece, or a little further.
    pub to: EpochMs,
    pub size: Size,
    /// What comes next in its file.
    pub bytes: Vec<u8>,
}

/// What came of a huddle since the last time. Each side and each film is in its order. The end of a film can come after the
/// next one began.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Caught {
    pub heard: Vec<Heard>,
    pub shown: Vec<Shown>,
    /// When its window went out of sight, and when it was back. A film goes on in between, with nothing new in it.
    pub sights: Vec<(EpochMs, bool)>,
}

/// Somebody's place in a huddle's window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tile {
    /// Empty when Slack shows none.
    pub name: String,
    pub is_user: bool,
    /// Slack shows them as speaking.
    pub speaks: bool,
}

/// What stands in Slack's windows. Without a tile none of them has a huddle in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub title: String,
    pub tiles: Vec<Tile>,
}

impl Window {
    /// The channel or the person a huddle is with, out of "Huddle: #deploy - Acme - Slack". The word before it is in the
    /// language of Slack. It can be missing, and then it is the people in it that make the window one of a huddle. Empty for
    /// one that says something else, as Slack's own does while the huddle is in it: "deploy (Channel) - Acme - Slack".
    pub fn subject(&self) -> &str {
        let (kind, rest) = self.title.split_once(": ").unwrap_or_default();
        let is_one_word = !kind.is_empty() && kind.chars().all(char::is_alphabetic);
        let mut parts = if is_one_word { rest } else { &self.title }.split(" - ");
        let first = parts.next().unwrap_or_default().trim();
        let is_told = is_one_word || !self.tiles.is_empty() && !first.ends_with(')') && parts.nth(1) == Some("Slack");
        if is_told {
            first
        } else {
            ""
        }
    }

    /// Somebody other than the user is shown as speaking, so there is something to hear.
    pub fn has_others_speaking(&self) -> bool {
        self.tiles.iter().any(|tile| tile.speaks && !tile.is_user)
    }
}

/// Slack at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sighting {
    /// It listens to a microphone.
    pub microphone: bool,
    /// It plays something.
    pub playing: bool,
    /// `None` when it could not be read to the end, or this app may not read it.
    pub window: Option<Window>,
}

/// Somebody who was in a huddle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub is_user: bool,
    /// When they were in sight.
    pub seen: Vec<Stretch>,
    /// When they spoke, as far as what Slack showed tells it.
    pub spoke: Vec<Stretch>,
}

impl Person {
    fn is(&self, tile: &Tile) -> bool {
        self.is_user == tile.is_user && (tile.is_user || self.name == tile.name)
    }
}

/// What was said in a huddle, out of its log. The user goes by `own_name`, or by what Slack calls them when it is empty.
pub fn transcript(recording: &Recording, events: &[FeedEvent], own_name: &str, language: Language) -> Transcript {
    let Some(speech) = heard(events) else { return Transcript::default() };
    let people = people(recording, events);
    let (user, others): (Vec<&Person>, Vec<&Person>) = people.iter().partition(|person| person.is_user);
    let [you, somebody] = match language {
        Language::English => ["You", "Others"],
        Language::Portuguese => ["Você", "Outros"],
    };
    let shown_as = user.first().map(|user| read_speaker(&user.name).name).unwrap_or_default();
    let own_name = [own_name, &shown_as, you].into_iter().find(|name| !name.is_empty()).unwrap_or(you);
    let name = |who: Option<usize>| {
        let name = who.map(|who| others[who].name.as_str()).filter(|name| !name.is_empty());
        name.unwrap_or(somebody).to_string()
    };
    let mut told = lines(&speech.others, &whose(&speech.others, &others), name, false);
    let said = without_echo(&speech.user, &speech.others, user.first().copied());
    told.extend(lines(&said, &between_silences(&said), |_| own_name.to_string(), true));
    told.sort_by_key(|line| line.start);
    Transcript { lines: told }
}

/// Whether Slack showed the others as speaking and not one word of theirs was heard.
pub fn are_others_unheard(recording: &Recording, events: &[FeedEvent]) -> bool {
    let people = people(recording, events);
    let spoke = people.iter().filter(|person| !person.is_user).flat_map(|person| &person.spoke);
    let all: OffsetMs = spoke.map(|stretch| stretch.to - stretch.from).sum();
    all >= STRANGE_MS && heard(events).is_some_and(|speech| speech.others.is_empty())
}

/// What was heard in it, as it was written down the last time.
pub(super) fn heard(events: &[FeedEvent]) -> Option<&Speech> {
    events.iter().rev().find_map(|event| match event {
        FeedEvent::Speech { speech, .. } => Some(speech),
        _ => None,
    })
}

/// For each word of the user's, after how many silences it comes.
pub(super) fn between_silences(words: &[Word]) -> Vec<Option<usize>> {
    let (mut after, mut last) = (0, None);
    let place = |word: &Word| {
        after += usize::from(last.replace(word.end).is_some_and(|last| word.start - last >= THINKS_MS));
        Some(after)
    };
    words.iter().map(place).collect()
}

/// Everybody who was seen in a huddle, in the order they came into sight.
pub fn people(recording: &Recording, events: &[FeedEvent]) -> Vec<Person> {
    let all = in_sight(recording, events);
    // The user's microphone may hear the others too, so only their side is a measure.
    let others = || all.iter().filter(|(person, _)| !person.is_user);
    let seen = others().flat_map(|(person, _)| person.seen.iter().copied());
    let shown = others().flat_map(|(_, shown)| shown.iter().copied());
    let sign = Sign::measured(heard(events).map_or(&[], |speech| &speech.others), seen, shown);
    all.into_iter().map(|(person, shown)| Person { spoke: sign.spoke(shown), ..person }).collect()
}

/// The same, each with when Slack showed them as speaking. The log has a line for each change, so what one says holds until
/// the next. Whoever has no name there is somebody else only when they speak beside somebody who has one. By themselves they
/// are whoever it is with, and the name is not there yet.
fn in_sight(recording: &Recording, events: &[FeedEvent]) -> Vec<(Person, Vec<Stretch>)> {
    let mut sightings = events.iter().filter_map(|event| match event {
        FeedEvent::Huddle { t, seen } => Some((t - recording.started_at, seen)),
        _ => None,
    });
    let mut all: Vec<(Person, Vec<Stretch>)> = Vec::new();
    let mut now = sightings.next();
    while let Some((from, seen)) = now {
        now = sightings.next();
        // The clock can have been put right meanwhile.
        let to = now.map_or(recording.duration, |(next, _)| next).max(from);
        let tiles: Vec<&Tile> = seen.window.iter().flat_map(|window| &window.tiles).collect();
        let has_company = tiles.iter().any(|tile| !tile.is_user);
        let is_named = |tile: &Tile| !tile.is_user && !tile.name.is_empty();
        let beside_a_name = tiles.iter().any(|tile| is_named(tile));
        let is_somebody = |tile: &&Tile| tile.is_user || is_named(tile) || (tile.speaks && beside_a_name);
        for tile in tiles.into_iter().filter(is_somebody) {
            let known = all.iter().position(|(person, _)| person.is(tile)).unwrap_or_else(|| {
                let (seen, spoke) = (Vec::new(), Vec::new());
                all.push((Person { name: tile.name.clone(), is_user: tile.is_user, seen, spoke }, Vec::new()));
                all.len() - 1
            });
            let (person, shown) = &mut all[known];
            person.seen.push(Stretch { from, to });
            // Nobody hears a user who is alone in there.
            if tile.speaks && has_company {
                shown.push(Stretch { from, to });
            }
        }
    }
    let whole = |(person, shown): (Person, Vec<Stretch>)| {
        (Person { seen: joined(person.seen, BLINK_MS), ..person }, joined(shown, BLINK_MS))
    };
    all.into_iter().map(whole).collect()
}

#[cfg(test)]
mod tests {
    use super::super::meeting::MeetingCode;
    use super::super::speech::{Engine, Speech};
    use super::*;

    const START: EpochMs = 1_000_000;

    fn huddle() -> Recording {
        Recording { duration: 60_000, ..Recording::begin(MeetingCode::huddle(), String::new(), START) }
    }

    fn sighting(at: OffsetMs, tiles: Vec<Tile>) -> FeedEvent {
        let window = Some(Window { title: String::new(), tiles });
        FeedEvent::Huddle { t: START + at, seen: Sighting { window, ..Sighting::default() } }
    }

    /// `Ana` for somebody in sight, `Ana!` for somebody who speaks. The user is `Davi (you)`.
    fn seen(at: OffsetMs, tiles: &[&str]) -> FeedEvent {
        let tile = |text: &&str| {
            let name = text.trim_end_matches('!');
            Tile { name: name.into(), is_user: name == "Davi (you)", speaks: text.ends_with('!') }
        };
        sighting(at, tiles.iter().map(tile).collect())
    }

    type Pairs = Vec<(OffsetMs, OffsetMs)>;

    fn pairs(stretches: &[Stretch]) -> Pairs {
        stretches.iter().map(|stretch| (stretch.from, stretch.to)).collect()
    }

    fn spoke(events: &[FeedEvent]) -> Vec<(String, Pairs)> {
        people(&huddle(), events).into_iter().map(|person| (person.name, pairs(&person.spoke))).collect()
    }

    #[test]
    fn who_it_is_with_stands_in_the_windows_title() {
        for (title, subject) in [
            ("Huddle: #deploy - Acme - Slack", "#deploy"),
            ("Círculo: Ana Lima - Acme - Slack", "Ana Lima"),
            ("Huddle: Ana Lima, Bia", "Ana Lima, Bia"),
            ("Huddle mini window", ""),
            ("deploy (Channel) - Acme - Slack", ""),
            ("2 new: deploy - Acme - Slack", ""),
            ("Huddle: ", ""),
            ("", ""),
        ] {
            assert_eq!(Window { title: title.into(), tiles: Vec::new() }.subject(), subject, "{title}");
        }
        for (title, subject) in [
            ("Ana Lima - Acme - Slack", "Ana Lima"),
            ("deploy - Acme - Slack", "deploy"),
            ("Huddle: Bia - Acme - Slack", "Bia"),
            ("deploy (Channel) - Acme - Slack", ""),
            ("Huddle mini window", ""),
            ("Ana Lima - Slack", ""),
            ("Ana Lima - Acme - Browser", ""),
            ("", ""),
        ] {
            let tiles = vec![Tile { name: "Ana".into(), is_user: false, speaks: false }];
            assert_eq!(Window { title: title.into(), tiles }.subject(), subject, "{title}");
            assert_eq!(Window { title: "Ana Lima - Acme - Slack".into(), tiles: Vec::new() }.subject(), "");
        }
    }

    #[test]
    fn the_user_is_none_of_the_others_who_speak() {
        let has = |tiles: [(bool, bool); 2]| {
            let tiles = tiles.map(|(is_user, speaks)| Tile { name: String::new(), is_user, speaks }).into();
            Window { title: String::new(), tiles }.has_others_speaking()
        };
        assert!(has([(true, false), (false, true)]));
        assert!(!has([(true, true), (false, false)]));
    }

    #[test]
    fn what_the_log_says_holds_until_it_says_something_else() {
        let events = [
            seen(0, &["Davi (you)", "Ana"]),
            seen(2000, &["Davi (you)", "Ana!"]),
            seen(5000, &["Davi (you)!", "Ana", "Bia!"]),
            seen(9000, &[]),
        ];
        assert_eq!(
            spoke(&events),
            [
                ("Davi (you)".into(), vec![(4500, 7500)]),
                ("Ana".into(), vec![(1500, 3500)]),
                ("Bia".into(), vec![(4500, 7500)])
            ]
        );
        assert_eq!(spoke(&events[..2])[1], ("Ana".into(), vec![(1500, 58_500)]), "to the end, when nothing follows");
        let in_sight: Vec<_> = people(&huddle(), &events).iter().map(|person| pairs(&person.seen)).collect();
        assert_eq!(in_sight, [[(0, 9000)], [(0, 9000)], [(5000, 9000)]]);
    }

    #[test]
    fn a_sign_that_blinks_is_one_sign() {
        let events = [
            seen(1000, &["Ana!"]),
            seen(3000, &["Ana"]),
            seen(3000 + BLINK_MS, &["Ana!"]),
            seen(5000, &["Ana"]),
            seen(5001 + BLINK_MS, &["Ana!"]),
            seen(9000, &["Ana"]),
        ];
        assert_eq!(spoke(&events), [("Ana".into(), vec![(500, 3500), (5101, 7500)])]);
    }

    #[test]
    fn a_window_nobody_could_read_shows_nobody() {
        let blind = FeedEvent::Huddle { t: START + 4000, seen: Sighting { microphone: true, ..Sighting::default() } };
        let events = [seen(1000, &["Ana!"]), blind, seen(9000, &["Ana"])];
        assert_eq!(spoke(&events), [("Ana".into(), vec![(500, 2500)])]);
        assert_eq!(pairs(&people(&huddle(), &events)[0].seen), [(1000, 4000), (9000, 60_000)]);
        let blinks = [events[0].clone(), events[1].clone(), seen(4000 + BLINK_MS, &["Ana!"])];
        assert_eq!(pairs(&people(&huddle(), &blinks)[0].seen), [(1000, 60_000)], "one look that failed is nothing");
    }

    #[test]
    fn the_user_is_one_person_whatever_slack_calls_them_and_a_tile_without_a_name_is_nobody() {
        let tile = |name: &str, is_user| Tile { name: name.into(), is_user, speaks: true };
        let events = [
            sighting(0, vec![tile("", true), tile("", false)]),
            sighting(1000, vec![tile("Davi", true), tile("Davi", false)]),
        ];
        assert_eq!(spoke(&events), [(String::new(), vec![(-500, 58_500)]), ("Davi".into(), vec![(500, 58_500)])]);
    }

    fn word(start: OffsetMs, text: &str) -> Word {
        Word { start, end: start + 300, text: text.into() }
    }

    #[test]
    fn who_speaks_beside_somebody_and_has_no_name_is_somebody_else() {
        let told = |sightings: &[FeedEvent]| {
            let speech = Speech { others: vec![word(2000, "Sou"), word(2300, "eu.")], user: Vec::new() };
            said(
                &[sightings, &[FeedEvent::Speech { t: START, speech, by: Engine::Parakeet }]].concat(),
                "",
                Language::Portuguese,
            )
        };
        assert_eq!(
            told(&[seen(0, &["Ana", ""]), seen(2500, &["Ana", "!"]), seen(4100, &["Ana", ""])]),
            ["2000 Outros: Sou eu."]
        );
        assert_eq!(told(&[seen(0, &["Ana", ""])]), ["2000 Ana: Sou eu."], "who never speaks takes nothing from Ana");
        // By themselves it is Ana, whose name is not there yet.
        assert_eq!(told(&[seen(0, &[""]), seen(2500, &["!"]), seen(4100, &["Ana"])]), ["2000 Ana: Sou eu."]);
    }

    #[test]
    fn nobody_hears_who_is_alone_in_there() {
        let events =
            [seen(0, &["Davi (you)!"]), seen(9000, &["Davi (you)!", "Ana"]), seen(12_000, &["Davi (you)", "Ana"])];
        let user = &people(&huddle(), &events)[0];
        assert_eq!((pairs(&user.seen), pairs(&user.spoke)), (vec![(0, 60_000)], vec![(8500, 10_500)]));
    }

    #[test]
    fn how_slack_shows_it_is_measured_by_what_the_others_said() {
        // Ana and Bia take turns, and their signs follow them by 200 ms. The user answers at once each time, and shows
        // for three seconds.
        let mut events = vec![seen(0, &["Davi (you)", "Bia", "Ana"])];
        let mut others = Vec::new();
        for i in 0..5 {
            let at = 3000 + i * 10_000;
            let speaks = if i % 2 == 0 { ["Davi (you)", "Bia", "Ana!"] } else { ["Davi (you)", "Bia!", "Ana"] };
            events.extend([
                seen(at + 200, &speaks),
                seen(at + 500, &["Davi (you)!", "Bia", "Ana"]),
                seen(at + 3500, &["Davi (you)", "Bia", "Ana"]),
            ]);
            others.push(word(at, "Sim."));
        }
        assert_eq!(spoke(&events)[2].1[0], (2700, 3200), "nobody has listened to it yet");
        events.push(FeedEvent::Speech { t: START, speech: Speech { others, user: Vec::new() }, by: Engine::Parakeet });
        let told = spoke(&events);
        assert_eq!(told[1], ("Bia".into(), vec![(13_000, 13_300), (33_000, 33_300)]));
        assert_eq!(told[2], ("Ana".into(), vec![(3000, 3300), (23_000, 23_300), (43_000, 43_300)]));
        assert_eq!(told[0].1[0], (3300, 6300), "the user's sign follows them as the others' do");
    }

    #[test]
    fn a_clock_that_is_put_right_takes_nobodys_words() {
        // Ana is shown for a moment, and then the clock goes back three seconds and a half.
        let others = (0..200).map(|i| word(i * 300, "a")).collect();
        let events = [
            seen(0, &["Davi (you)", "Ana"]),
            seen(31_000, &["Davi (you)", "Ana!"]),
            seen(27_500, &["Davi (you)", "Ana"]),
            FeedEvent::Speech { t: START, speech: Speech { others, user: Vec::new() }, by: Engine::Parakeet },
        ];
        assert_eq!(spoke(&events)[1], ("Ana".into(), vec![(30_500, 31_000)]));
    }

    fn said(events: &[FeedEvent], own_name: &str, language: Language) -> Vec<String> {
        let line = |line: super::super::transcript::Line| {
            let own = if line.is_self { "*" } else { "" };
            format!("{} {own}{}: {}", line.start, line.speaker, line.text)
        };
        transcript(&huddle(), events, own_name, language).lines.into_iter().map(line).collect()
    }

    #[test]
    fn what_the_user_says_after_a_silence_is_a_line_of_its_own() {
        let words = |silence: OffsetMs| {
            vec![word(2000, "Eu"), word(2300, "acho"), word(2600 + silence, "que"), word(9000, "sim.")]
        };
        let told = |silence| {
            let speech = Speech { others: words(silence), user: words(silence) };
            let lines =
                said(&[FeedEvent::Speech { t: START, speech, by: Engine::Parakeet }], "Davi", Language::English);
            lines.into_iter().partition::<Vec<_>, _>(|line| line.contains('*'))
        };
        let theirs = vec!["2000 Others: Eu acho que".to_string(), "9000 Others: sim.".into()];
        assert_eq!(told(1499), (vec!["2000 *Davi: Eu acho que".into(), "9000 *Davi: sim.".into()], theirs.clone()));
        let own = vec!["2000 *Davi: Eu acho".into(), "4100 *Davi: que".into(), "9000 *Davi: sim.".into()];
        assert_eq!(told(1500), (own, theirs), "nobody asks who heard the others");
    }

    #[test]
    fn what_the_microphone_hears_of_the_others_is_not_said_a_second_time() {
        let ana = "Hoje a gente fecha o painel e depois olha tudo.";
        let sentence = |from: OffsetMs| -> Vec<Word> {
            ana.split(' ').enumerate().map(|(i, text)| word(from + i as OffsetMs * 300, text)).collect()
        };
        // Without headphones it comes back a moment later. Then the user repeats her last word, and Slack shows them.
        let (others, user) = (sentence(1000), [sentence(1120), vec![word(4400, "Tudo?")]].concat());
        let events = [
            seen(0, &["Davi (you)", "Ana"]),
            seen(1500, &["Davi (you)", "Ana!"]),
            seen(4900, &["Davi (you)!", "Ana"]),
            seen(6200, &["Davi (you)", "Ana"]),
            FeedEvent::Speech { t: START, speech: Speech { others, user }, by: Engine::Parakeet },
        ];
        let told = said(&events, "Davi", Language::Portuguese);
        assert_eq!(told, [format!("1000 Ana: {ana}"), "4400 *Davi: Tudo?".into()]);
    }

    #[test]
    fn its_transcript_has_both_sides_in_the_order_they_were_said() {
        let speech = |others: Vec<Word>, user: Vec<Word>| FeedEvent::Speech {
            t: START,
            speech: Speech { others, user },
            by: Engine::Parakeet,
        };
        let events = [
            seen(0, &["Davi (you)", "Ana", "Bia"]),
            seen(1500, &["Davi (you)", "Ana!", "Bia"]),
            seen(3900, &["Davi (you)!", "Ana", "Bia"]),
            seen(6500, &["Davi (you)", "Ana", "Bia!"]),
            seen(9000, &["Davi (you)", "Ana", "Bia"]),
            // Listened to twice: the last time counts.
            speech(vec![word(1000, "Ruído")], vec![]),
            speech(
                vec![
                    word(1000, "Bom"),
                    word(1300, "dia."),
                    word(6000, "Oi,"),
                    word(6300, "gente."),
                    word(40_000, "Tchau."),
                ],
                vec![word(3500, "Bom"), word(3800, "dia!")],
            ),
        ];
        assert_eq!(
            said(&events, "Davi Melo", Language::Portuguese),
            ["1000 Ana: Bom dia.", "3500 *Davi Melo: Bom dia!", "6000 Bia: Oi, gente.", "40000 Outros: Tchau."]
        );
        assert_eq!(said(&events, "", Language::Portuguese)[1], "3500 *Davi: Bom dia!", "as Slack calls them");
        let blind = [events[6].clone()];
        assert_eq!(said(&blind, "", Language::English)[..2], ["1000 Others: Bom dia.", "3500 *You: Bom dia!"]);
        assert_eq!(said(&events[..5], "Davi", Language::English), [] as [&str; 0], "nobody has listened to it yet");
    }
}
