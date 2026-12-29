//! What was said in a call of Meet, out of its log. Meet writes captions while it goes on, and says whose each of them
//! is. When something listened to the sound afterwards, the words are from there, and the captions say who said them.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use super::caption::CaptionChange;
use super::echo::{are_alike, without_echo};
use super::faces::others_in_sight;
use super::feed::FeedEvent;
use super::huddle::{between_silences, heard, Person};
use super::language::Language;
use super::recording::Recording;
use super::speaker::Speaker;
use super::speech::{Speech, Word};
use super::transcript::{by_speaker, key, Captions, Line, Transcript};
use super::turns::{cheapest, distance, lines, FAR_MS, NOBODY_MS};
use super::video::{joined, Stretch};
use super::OffsetMs;

/// A caption shows up to this long after its words were said, and whoever it is of spoke in that time.
const CAPTIONED_LATE_MS: OffsetMs = 2_000;
/// How much later than a word began its caption can show at all. It can seem to come earlier, because nobody can tell to
/// the tenth of a second when a word began.
const LATENESS_MS: RangeInclusive<OffsetMs> = -500..=4_000;
/// How late captions are most of the time.
const MOSTLY_LATE_MS: OffsetMs = 1_000;
/// What it costs to say that a word is somebody's when Meet wrote it down for nobody. How far it is from their captions
/// comes on top of it.
const UNWRITTEN_MS: OffsetMs = 250;
/// What it costs when Meet wrote it down for somebody else. It is less than two turns in the middle of a sentence cost:
/// one short word that two people are captioned with does not cut the sentence it is in, and two words do.
const OF_ANOTHER_MS: OffsetMs = 900;
/// How long before a line of the captions begins and after it ends one of its words can have been heard.
const HEARD_BEFORE_MS: OffsetMs = 3_000;
const HEARD_AFTER_MS: OffsetMs = 500;

/// The user goes by `own_name`, or by what Meet calls them when it is empty.
pub fn transcript(recording: &Recording, events: &[FeedEvent], own_name: &str, language: Language) -> Transcript {
    let Some(speech) = listened(events) else { return captioned(recording, events, own_name) };
    let written = by_speaker(changes(events), recording.started_at, &|name| recording.is_of_another(name));
    let user = (!written.is_empty()).then(|| user(&written, recording.duration));
    let (own, others): (Vec<_>, Vec<_>) = written.into_iter().partition(|one| one.speaker.is_self);
    let called = own.first().map_or("", |own| &own.speaker.name);
    let you = match language {
        Language::English => "You",
        Language::Portuguese => "Você",
    };
    let own_name = [own_name, called].into_iter().find(|name| !name.is_empty()).unwrap_or(you);
    let others = everybody(others, others_in_sight(recording, events, own_name));
    let name = |who: Option<usize>| who.map_or(somebody(language), |who| &others[who].speaker.name).to_string();
    let mut told = lines(&speech.others, &whose(&speech.others, &others), name, false);
    let said = without_echo(&speech.user, &speech.others, user.as_ref());
    told.extend(lines(&said, &between_silences(&said), |_| own_name.to_string(), true));
    told.extend(unheard(captioned(recording, events, own_name), &speech.others, &said));
    told.sort_by_key(|line| line.start);
    Transcript { lines: told }
}

/// What Meet wrote down.
pub fn captioned(recording: &Recording, events: &[FeedEvent], own_name: &str) -> Transcript {
    Transcript::from_changes(changes(events), recording.started_at, own_name, &|name| recording.is_of_another(name))
}

/// Whether the transcript is out of the sound. Then its times are those at which something was said, and what the user
/// said while they were muted is in it too.
pub fn is_out_of_the_sound(events: &[FeedEvent]) -> bool {
    listened(events).is_some()
}

/// Whether that stands for whoever nobody could tell from the others.
pub(super) fn is_nameless(name: &str) -> bool {
    [Language::English, Language::Portuguese].into_iter().any(|language| somebody(language) == name)
}

fn somebody(language: Language) -> &'static str {
    match language {
        Language::English => "Others",
        Language::Portuguese => "Outros",
    }
}

fn changes(events: &[FeedEvent]) -> impl Iterator<Item = &CaptionChange> {
    events.iter().filter_map(|event| match event {
        FeedEvent::Captions(change) => Some(change),
        _ => None,
    })
}

/// What was heard in its sound, unless that is not one word.
fn listened(events: &[FeedEvent]) -> Option<&Speech> {
    heard(events).filter(|speech| !speech.others.is_empty() || !speech.user.is_empty())
}

/// The user, by their captions. Meet writes them all the time, so whoever has none is silent.
fn user(written: &[Captions], length: OffsetMs) -> Person {
    let own = written.iter().filter(|one| one.speaker.is_self).flat_map(|one| &one.words);
    Person { name: String::new(), is_user: true, seen: vec![Stretch { from: 0, to: length }], spoke: spoke(own) }
}

/// When somebody spoke, by when each word of theirs was captioned.
fn spoke<'a>(words: impl IntoIterator<Item = &'a (String, OffsetMs)>) -> Vec<Stretch> {
    joined(words.into_iter().map(|(_, at)| Stretch { from: at - CAPTIONED_LATE_MS, to: *at }), 0)
}

/// The others, and whoever of them was only in sight has no words.
fn everybody(captioned: Vec<Captions>, in_sight: Vec<String>) -> Vec<Captions> {
    in_sight.into_iter().fold(captioned, |mut all, name| {
        if all.iter().all(|one| one.speaker.name != name) {
            all.push(Captions { speaker: Speaker { name, is_self: false }, words: Vec::new() });
        }
        all
    })
}

/// For each word of the others whose it is of these people, or `None` where nobody can tell. With one of them there every
/// word is theirs.
fn whose(words: &[Word], people: &[Captions]) -> Vec<Option<usize>> {
    if people.len() < 2 {
        return vec![(!people.is_empty()).then_some(0); words.len()];
    }
    let written = written(words, people);
    let spoke: Vec<_> = people.iter().map(|one| spoke(&one.words)).collect();
    // One more than there are people: nobody.
    let told = cheapest(words, people.len() + 1, |i, who| {
        let Some(spoke) = spoke.get(who) else { return NOBODY_MS };
        if written[who].contains(&i) {
            return 0;
        }
        let is_of_another = written.iter().any(|written| written.contains(&i));
        let far = distance(spoke, (words[i].start + words[i].end) / 2);
        (UNWRITTEN_MS + far).clamp(OF_ANOTHER_MS * OffsetMs::from(is_of_another), FAR_MS)
    });
    told.into_iter().map(|who| (who < people.len()).then_some(who)).collect()
}

/// Which of the words Meet wrote down for each of the people. A word of a caption is one that was heard, even when several
/// near it are alike: whoever answers "Fechou." to "Fechou o painel?" is captioned with the second.
fn written(words: &[Word], people: &[Captions]) -> Vec<BTreeSet<usize>> {
    let keys: Vec<String> = words.iter().map(|word| key(&word.text)).collect();
    // The ones it can be, and how much later than each it shows.
    let alike = |(said, at): &(String, OffsetMs)| -> Vec<(usize, OffsetMs)> {
        let first = words.partition_point(|word| word.start < at - LATENESS_MS.end());
        let late = (first..words.len()).map(|i| (i, at - words[i].start));
        let near = late.take_while(|(_, late)| LATENESS_MS.contains(late));
        near.filter(|(i, _)| are_alike(&keys[*i], said)).collect()
    };
    let alike: Vec<Vec<_>> = people.iter().map(|one| one.words.iter().map(alike).collect()).collect();
    let mostly = mostly_late(alike.iter().flatten());
    let nearest = |alike: &Vec<(usize, OffsetMs)>| alike.iter().min_by_key(|(_, late)| (late - mostly).abs()).copied();
    alike.iter().map(|of_one| of_one.iter().filter_map(nearest).map(|(i, _)| i).collect()).collect()
}

/// How late the captions of this call are, by those that can be of one word alone.
fn mostly_late<'a>(alike: impl Iterator<Item = &'a Vec<(usize, OffsetMs)>>) -> OffsetMs {
    let only = |alike: &Vec<(usize, OffsetMs)>| if let [(_, late)] = alike[..] { Some(late) } else { None };
    let mut lates: Vec<OffsetMs> = alike.filter_map(only).collect();
    lates.sort_unstable();
    lates.get(lates.len() / 2).copied().unwrap_or(MOSTLY_LATE_MS)
}

/// What Meet wrote down while not one word was heard on that side. A part of a sound can fail to be listened to, and then
/// these are the words there are.
fn unheard(captioned: Transcript, others: &[Word], user: &[Word]) -> Vec<Line> {
    let is_unheard = |line: &Line| {
        let (from, to) = (line.start - HEARD_BEFORE_MS, line.end + HEARD_AFTER_MS);
        let side = if line.is_self { user } else { others };
        !side.iter().any(|word| word.end >= from && word.start <= to)
    };
    // The other lines have the times at which they were said.
    let earlier = |line: Line| {
        let [start, end] = [line.start, line.end].map(|at| (at - MOSTLY_LATE_MS).max(0));
        Line { start, end, ..line }
    };
    captioned.lines.into_iter().filter(is_unheard).map(earlier).collect()
}

#[cfg(test)]
mod tests {
    use super::super::caption::CaptionRow;
    use super::super::feed::TrackMedia;
    use super::super::meeting::MeetingCode;
    use super::super::recording::Track;
    use super::super::speech::Engine;
    use super::super::EpochMs;
    use super::Language::{English, Portuguese};
    use super::*;

    const START: EpochMs = 1_000_000;

    fn call() -> Recording {
        let call = Recording::begin(MeetingCode::parse("abc-defg-hij").unwrap(), "Painel".into(), START);
        Recording { duration: 600_000, ..call }
    }

    fn camera(name: &str, (width, height): (u32, u32)) -> Track {
        let mime = "video/mp4".into();
        Track { name: name.into(), media: TrackMedia::Camera, mime, offset: 0, width, height, bytes: 1, end: 600_000 }
    }

    /// Words of 300 ms, one right after the other.
    fn said(from: OffsetMs, text: &str) -> Vec<Word> {
        let word = |(i, text): (usize, &str)| {
            let start = from + i as OffsetMs * 300;
            Word { start, end: start + 300, text: text.into() }
        };
        text.split(' ').enumerate().map(word).collect()
    }

    /// What was said in a call, and what Meet made of it. The user is Davi Melo.
    #[derive(Clone)]
    struct Talk {
        /// How long after it began a word is in the captions.
        late: OffsetMs,
        events: Vec<FeedEvent>,
        speech: Speech,
    }

    fn talk() -> Talk {
        Talk { late: 1_200, events: Vec::new(), speech: Speech::default() }
    }

    impl Talk {
        /// One of the others says something, and Meet writes it down in its own way.
        fn says(self, name: &str, from: OffsetMs, text: &str, caption: &str) -> Self {
            self.heard(from, text).wrote(name, from, caption)
        }

        /// The user does.
        fn user_says(self, from: OffsetMs, text: &str, caption: &str) -> Self {
            self.heard_of_the_user(from, text).wrote("Você", from, caption)
        }

        fn heard(mut self, from: OffsetMs, text: &str) -> Self {
            self.speech.others.extend(said(from, text));
            self
        }

        fn heard_of_the_user(mut self, from: OffsetMs, text: &str) -> Self {
            self.speech.user.extend(said(from, text));
            self
        }

        /// A caption that grows by one word at a time, for something that was said from this moment on.
        fn wrote(mut self, name: &str, from: OffsetMs, text: &str) -> Self {
            let row = self.events.len() as u64;
            let words: Vec<&str> = text.split(' ').collect();
            for (i, word) in said(from + self.late, text).iter().enumerate() {
                let rows = vec![CaptionRow { row, speaker: name.into(), text: words[..=i].join(" ") }];
                let change = CaptionChange { t: START + word.start, rows, gone: Vec::new() };
                self.events.push(FeedEvent::Captions(change));
            }
            self
        }

        fn has_tile(self, name: &str) -> Self {
            self.has_tile_on(name, None)
        }

        fn has_tile_on(mut self, name: &str, track: Option<&str>) -> Self {
            let track = track.map(String::from);
            self.events.push(FeedEvent::Tile { t: START, participant: name.into(), name: name.into(), track });
            self
        }

        fn log(&self) -> Vec<FeedEvent> {
            let mut events = self.events.clone();
            events.sort_by_key(FeedEvent::t);
            let mut speech = self.speech.clone();
            speech.others.sort_by_key(|word| word.start);
            events.push(FeedEvent::Speech { t: START + 700_000, speech, by: Engine::Apple });
            events
        }

        fn transcript(&self) -> Transcript {
            transcript(&call(), &self.log(), "Davi Melo", Portuguese)
        }

        fn told(&self) -> Vec<String> {
            told(&self.transcript())
        }
    }

    fn told(transcript: &Transcript) -> Vec<String> {
        transcript.lines.iter().map(|line| format!("{}: {}", line.speaker, line.text)).collect()
    }

    /// Ana and Bia, one after the other.
    fn turns(late: OffsetMs) -> Talk {
        Talk { late, ..talk() }
            .says(
                "Ana Lima",
                1_000,
                "Bom dia, pessoal. Hoje a gente fecha o painel novo.",
                "Bom dia pessoal. Hoje a gente fecha o papel no ovo",
            )
            .says(
                "Bia Costa",
                4_500,
                "Eu já revisei os alertas que chegaram ontem à noite.",
                "Eu já revistei os alertas que chegaram ontem a noite",
            )
            .says("Ana Lima", 8_000, "Ótimo, então falta o Caio.", "Ótimo então falta o caio")
    }

    const TURNS: [&str; 4] = [
        "Ana Lima: Bom dia, pessoal.",
        "Ana Lima: Hoje a gente fecha o painel novo.",
        "Bia Costa: Eu já revisei os alertas que chegaram ontem à noite.",
        "Ana Lima: Ótimo, então falta o Caio.",
    ];

    #[test]
    fn without_a_word_out_of_the_sound_it_is_what_meet_wrote() {
        let talk = turns(1_200).user_says(12_000, "Eu falo com ele.", "Eu falo com ele");
        let mut log = talk.log();
        assert!(is_out_of_the_sound(&log));
        // Whatever listens a second time can find nothing, and then Meet's own words are back.
        log.push(FeedEvent::Speech { t: START + 800_000, speech: Speech::default(), by: Engine::Apple });
        for events in [&log[..], &talk.events] {
            let lines = transcript(&call(), events, "Davi Melo", Portuguese);
            assert_eq!(lines, captioned(&call(), events, "Davi Melo"));
            assert!(!is_out_of_the_sound(events));
            let first = Line {
                start: 2_200,
                end: 2_800,
                speaker: "Ana Lima".into(),
                is_self: false,
                text: "Bom dia pessoal.".into(),
            };
            assert_eq!(lines.lines[0], first);
            assert_eq!(told(&lines)[4], "Davi Melo: Eu falo com ele");
        }
        assert_eq!(transcript(&call(), &[], "", English), Transcript::default());
    }

    #[test]
    fn two_people_in_turns_have_the_words_that_were_heard() {
        let transcript = turns(1_200).transcript();
        assert_eq!(told(&transcript), TURNS);
        let times: Vec<_> = transcript.lines.iter().map(|line| (line.start, line.end)).collect();
        assert_eq!(times, [(1_000, 1_900), (1_900, 4_000), (4_500, 7_500), (8_000, 9_500)], "and their times");
        assert!(transcript.lines.iter().all(|line| !line.is_self));
    }

    #[test]
    fn it_does_not_matter_how_late_the_captions_are() {
        // Nobody can tell to the tenth of a second when a word began, so it can seem to be there before it was said.
        for late in [-300, 200, 700, 2_000, 3_000] {
            assert_eq!(turns(late).told(), TURNS, "{late} ms");
        }
    }

    #[test]
    fn captions_in_another_language_still_say_who_speaks() {
        // Meet listens for English.
        let talk = talk()
            .says(
                "Ana Lima",
                1_000,
                "Bom dia, pessoal. Hoje a gente fecha o painel novo.",
                "Bone jeer pass soul oh jay",
            )
            .says("Bia Costa", 5_000, "Eu já revisei os alertas que chegaram ontem à noite.", "Hail job heavy say zoos")
            .says("Ana Lima", 9_000, "Ótimo, então falta o Caio.", "Watch him and town");
        assert_eq!(talk.told(), TURNS);
    }

    #[test]
    fn a_short_answer_between_two_sentences_is_of_whoever_gave_it() {
        let talk = talk()
            .says("Ana Lima", 1_000, "Dá para fechar o painel hoje ainda?", "Da para fechar o painel hoje ainda")
            .says("Bia Costa", 3_300, "Dá sim.", "Dá sim")
            .says("Ana Lima", 4_100, "Ótimo, então eu aviso o cliente.", "Ótimo então eu aviso cliente");
        assert_eq!(
            talk.told(),
            [
                "Ana Lima: Dá para fechar o painel hoje ainda?",
                "Bia Costa: Dá sim.",
                "Ana Lima: Ótimo, então eu aviso o cliente."
            ]
        );
    }

    #[test]
    fn whoever_answers_with_a_word_of_the_question_said_it_too() {
        // Both are near both captions, and only one is as long before each as captions are late in this call.
        for late in [400, 1_200, 2_500] {
            let talk = Talk { late, ..talk() }
                .says("Ana Lima", 1_000, "Fechou o painel?", "Fechou o painel")
                .says("Bia Costa", 2_000, "Fechou.", "Fechou")
                .says("Ana Lima", 2_400, "Que bom, eu aviso o cliente.", "Que bom eu aviso o cliente");
            assert_eq!(
                talk.told(),
                ["Ana Lima: Fechou o painel?", "Bia Costa: Fechou.", "Ana Lima: Que bom, eu aviso o cliente."],
                "{late} ms"
            );
        }
    }

    #[test]
    fn a_word_that_meet_ends_in_another_way_is_the_same_one() {
        let talk = talk()
            .says("Ana Lima", 1_000, "O painel novo já saiu?", "O painel novo já saiu")
            .says("Bia Costa", 2_600, "Terminei.", "Terminar")
            .says("Ana Lima", 3_000, "Que bom, eu aviso o cliente.", "Que bom eu aviso o cliente");
        assert_eq!(
            talk.told(),
            ["Ana Lima: O painel novo já saiu?", "Bia Costa: Terminei.", "Ana Lima: Que bom, eu aviso o cliente."]
        );
    }

    #[test]
    fn one_long_word_is_of_whoever_says_the_words_around_it() {
        // Meet writes the number down in another way, and nothing while it is read out.
        let number = Word { start: 1_900, end: 7_900, text: "11987654321,".into() };
        let mut talk = talk().says("Ana Lima", 1_000, "O número é", "O número é").has_tile("Bia Costa");
        talk.speech.others.push(number);
        let talk = talk.says("Ana Lima", 7_900, "anota aí.", "anota aí");
        assert_eq!(talk.told(), ["Ana Lima: O número é 11987654321,", "Ana Lima: anota aí."]);
    }

    #[test]
    fn two_who_speak_at_once_have_each_their_own_words() {
        // One sound has them both, and at every moment one of them can be heard.
        let talk = talk()
            .wrote("Ana Lima", 1_000, "Eu acho que a gente devia adiar o deploy de hoje")
            .wrote("Bia Costa", 2_500, "Não dá o cliente já sabe da data")
            .heard(1_000, "Eu acho que a gente")
            .heard(2_500, "não dá, o cliente")
            .heard(4_000, "de hoje.")
            .heard(4_600, "data.");
        assert_eq!(
            talk.told(),
            ["Ana Lima: Eu acho que a gente", "Bia Costa: não dá, o cliente", "Ana Lima: de hoje.", "Bia Costa: data."]
        );
    }

    #[test]
    fn one_word_that_was_captioned_for_somebody_else_does_not_cut_a_sentence() {
        let talk = |also: &str| {
            talk()
                .heard(1_000, "Eu queria que o time de dados visse isso antes.")
                .wrote("Ana Lima", 1_000, "Eu queria")
                .wrote("Ana Lima", 2_800, "dados visse isso antes")
                .wrote("Bia Costa", 1_600, also)
        };
        assert_eq!(talk("que").told(), ["Ana Lima: Eu queria que o time de dados visse isso antes."]);
        assert_eq!(
            talk("que o").told(),
            ["Ana Lima: Eu queria", "Bia Costa: que o", "Ana Lima: time de dados visse isso antes."]
        );
    }

    #[test]
    fn what_whoever_was_only_in_sight_said_is_not_given_to_somebody_else() {
        let talk = talk()
            .says("Ana Lima", 1_000, "Bom dia, pessoal.", "Bom dia pessoal")
            .heard(20_000, "Desculpa, o meu microfone estava desligado.");
        let with_bia = talk.clone().has_tile("Ana Lima").has_tile("Bia Costa").has_tile("Você");
        assert_eq!(
            with_bia.told(),
            ["Ana Lima: Bom dia, pessoal.", "Outros: Desculpa, o meu microfone estava desligado."]
        );
        let alone_with_ana = talk.has_tile("Ana Lima").has_tile("Você").has_tile("Davi Melo");
        assert_eq!(alone_with_ana.told()[1], "Ana Lima: Desculpa, o meu microfone estava desligado.");
    }

    #[test]
    fn a_shared_screen_is_one_person_less() {
        let mut recording = call();
        recording.tracks = vec![camera("camera-01", (1920, 1080)), camera("camera-02", (640, 360))];
        let log = |screen: &str| {
            let talk = talk().heard(1_000, "Bom dia, pessoal.").has_tile_on("Ana Lima", Some("camera-02"));
            talk.has_tile_on("A tela de Ana", Some(screen)).log()
        };
        let name = |events: &[FeedEvent]| transcript(&recording, events, "", Portuguese).lines[0].speaker.clone();
        assert_eq!([name(&log("camera-01")), name(&log("camera-02"))], ["Ana Lima", "Outros"]);
    }

    #[test]
    fn with_one_other_person_every_word_is_theirs() {
        let talk = talk()
            .has_tile("Você")
            .has_tile("Ana Lima")
            .heard(1_000, "Bom dia, Davi.")
            .heard_of_the_user(1_400, "Bom dia.")
            .heard(60_000, "Vamos começar?");
        assert_eq!(
            talk.told(),
            ["Ana Lima: Bom dia, Davi.", "Davi Melo: Bom dia.", "Ana Lima: Vamos começar?"],
            "without a single caption, and so without a word on whether the user was silent"
        );
    }

    #[test]
    fn a_guest_who_calls_themselves_you_is_one_of_the_others() {
        let mut recording = call();
        recording.tracks = vec![camera("camera-01", (640, 360))];
        recording.name_tile(0, "camera-01", "You");
        let talk = talk().says("You", 1_000, "Bom dia, Davi.", "Bom dia Davi").has_tile("Ana Lima");
        let lines = transcript(&recording, &talk.log(), "Davi Melo", Portuguese).lines;
        assert_eq!([(lines[0].speaker.as_str(), lines[0].is_self)], [("You", false)]);
        assert_eq!(lines.len(), 1, "and what they were captioned with was heard");
    }

    #[test]
    fn whoever_nobody_knows_has_a_word_for_it_in_the_users_language() {
        let log = talk().heard(1_000, "Bom dia, Davi.").heard_of_the_user(2_500, "Bom dia.").log();
        let told = |language| told(&transcript(&call(), &log, "", language));
        assert_eq!(told(Portuguese), ["Outros: Bom dia, Davi.", "Você: Bom dia."]);
        assert_eq!(told(English), ["Others: Bom dia, Davi.", "You: Bom dia."]);
    }

    #[test]
    fn a_word_is_of_nobody_when_it_is_far_from_every_caption() {
        // Ana is captioned until 3,100, and Bia from 58,000 on.
        let word_at = |at: OffsetMs| {
            let talk = talk().says("Ana Lima", 1_000, "Bom dia, pessoal. Vamos.", "Bom dia pessoal vamos");
            let talk = talk.heard(at, "Desculpa.").says("Bia Costa", 58_800, "Tudo certo.", "Tudo certo");
            talk.told()[2].clone()
        };
        // The middle of it counts.
        assert_eq!(word_at(3_590), "Ana Lima: Desculpa.");
        assert_eq!(word_at(3_610), "Outros: Desculpa.");
    }

    #[test]
    fn the_users_words_are_theirs_while_the_others_speak() {
        let over = "Espera, esse painel eu já fechei ontem.";
        let caption = "Espera esse painel eu já fechei ontem";
        let talk = talk().says(
            "Ana Lima",
            1_000,
            "Hoje a gente fecha o painel novo e depois olha os alertas.",
            "Hoje a gente fecha o painel novo e depois olha os alertas",
        );
        let ana = "Ana Lima: Hoje a gente fecha o painel novo e depois olha os alertas.".to_string();
        let both = [ana, format!("Davi Melo: {over}")];
        assert_eq!(talk.clone().user_says(2_200, over, caption).told(), both);
        // Meet writes nothing of who is muted, and the recording is the user's own.
        let muted = talk.heard_of_the_user(2_200, over).transcript();
        assert_eq!(told(&muted), both);
        assert!(!muted.lines[0].is_self && muted.lines[1].is_self);
    }

    /// The user's microphone hears what Ana says, a little later and one word of it badly.
    fn with_an_echo() -> Talk {
        let ana = "Hoje a gente fecha o painel novo e depois olha os alertas.";
        talk()
            .says("Ana Lima", 1_000, ana, "Hoje a gente fecha o painel novo e depois olha os alertas")
            .heard_of_the_user(1_120, "hoje a gente fecha o papel novo e depois olha os alertas")
    }

    #[test]
    fn what_the_microphone_hears_of_the_others_is_not_the_users() {
        let ana = "Ana Lima: Hoje a gente fecha o painel novo e depois olha os alertas.";
        assert_eq!(with_an_echo().told(), [ana]);
        let answered = with_an_echo().user_says(6_500, "Os alertas eu já olhei.", "Os alertas eu já olhei");
        assert_eq!(answered.told(), [ana, "Davi Melo: Os alertas eu já olhei."]);
    }

    #[test]
    fn a_word_that_both_say_at_once_is_the_users_too_when_meet_captions_them() {
        let talk =
            with_an_echo().says("Ana Lima", 9_000, "Combinado.", "Combinado").heard_of_the_user(9_100, "Combinado.");
        assert_eq!(talk.told()[1..], ["Ana Lima: Combinado."]);
        let both = talk.wrote("Você", 9_100, "Combinado");
        assert_eq!(both.told()[1..], ["Ana Lima: Combinado.", "Davi Melo: Combinado."]);
    }

    #[test]
    fn what_meet_wrote_and_nobody_heard_stays() {
        let talk = turns(1_200).says("Bia Costa", 60_000, "Então até amanhã.", "Então até amanhã");
        let talk = talk.wrote("Ana Lima", 30_000, "Alguém compartilha a tela").user_says(30_000, "Eu.", "Eu");
        let kept = Line {
            start: 30_200,
            end: 31_100,
            speaker: "Ana Lima".into(),
            is_self: false,
            text: "Alguém compartilha a tela".into(),
        };
        let lines = talk.transcript().lines;
        assert_eq!((lines[5].clone(), lines.len()), (kept, 7), "a second earlier, as it was said");
        assert_eq!((lines[4].speaker.as_str(), lines[4].text.as_str()), ("Davi Melo", "Eu."));
    }

    #[test]
    fn a_caption_at_the_very_beginning_does_not_begin_before_the_call() {
        let lines = talk().wrote("Ana Lima", -800, "Oi").heard(20_000, "Bom dia.").transcript().lines;
        assert_eq!((lines[0].start, lines[0].end, lines[0].text.as_str()), (0, 0, "Oi"));
    }

    #[test]
    fn a_silence_cuts_what_the_user_says() {
        // Of each line it is told whether the others heard it, and they can mute themselves in the silence.
        let talk = talk().heard_of_the_user(1_000, "Eu acho que").heard_of_the_user(3_400, "sim.");
        assert_eq!(talk.told(), ["Davi Melo: Eu acho que", "Davi Melo: sim."]);
        assert_eq!(talk.heard(1_000, "Eu acho que").heard(3_400, "sim.").told()[0], "Outros: Eu acho que sim.");
    }

    #[test]
    fn one_word_that_was_heard_around_it_is_enough_to_leave_a_caption_out() {
        // It is captioned from 31,200 to 32,100.
        let stays = |at: OffsetMs| {
            let talk = talk().wrote("Ana Lima", 30_000, "Alguém compartilha a tela").heard(at, "Oi.");
            talk.told().contains(&"Ana Lima: Alguém compartilha a tela".into())
        };
        assert_eq!([27_890, 27_910, 32_590, 32_610].map(stays), [true, false, false, true]);
        // One of the user's is on another side.
        let answer = talk().wrote("Ana Lima", 30_000, "Alguém compartilha a tela").heard_of_the_user(31_000, "Eu.");
        assert_eq!(answer.told(), ["Ana Lima: Alguém compartilha a tela", "Davi Melo: Eu."]);
    }

    #[test]
    fn of_a_side_that_nobody_heard_the_captions_stay() {
        let talk = turns(1_200).user_says(12_000, "Eu falo com ele.", "Eu falo com elas");
        let without = |side: fn(&mut Speech)| {
            let mut talk = talk.clone();
            side(&mut talk.speech);
            talk.told()
        };
        let others = without(|speech| speech.others.clear());
        assert_eq!(
            others[1..3],
            [
                "Ana Lima: Hoje a gente fecha o papel no ovo",
                "Bia Costa: Eu já revistei os alertas que chegaram ontem a noite"
            ]
        );
        assert_eq!(others[4], "Davi Melo: Eu falo com ele.");
        let user = without(|speech| speech.user.clear());
        assert_eq!(user[..4], TURNS);
        assert_eq!(user[4], "Davi Melo: Eu falo com elas");
    }

    #[test]
    fn the_user_goes_by_their_name_or_by_what_meet_calls_them() {
        let names = |label: &str, own_name: &str| {
            let talk = talk().heard_of_the_user(1_000, "Bom dia.").wrote(label, 1_000, "Bom dia");
            let talk = talk.wrote(label, 60_000, "Tchau").heard(2_000, "Bom dia, Davi.");
            let lines = transcript(&call(), &talk.log(), own_name, English).lines;
            let own = lines.into_iter().filter(|line| line.is_self);
            own.map(|line| line.speaker).collect::<Vec<_>>()
        };
        assert_eq!(names("Você", "Davi Melo"), ["Davi Melo"; 2]);
        assert_eq!(names("Você", ""), ["Você"; 2], "in the language of the call's page");
        assert_eq!(names("Davi Melo (You)", ""), ["Davi Melo"; 2]);
    }

    #[test]
    fn the_same_log_gives_the_same_transcript() {
        let log = turns(1_200).has_tile("Caio Reis").user_says(12_000, "Eu falo com ele.", "Eu falo com ele").log();
        let again = || transcript(&call(), &log, "Davi Melo", Portuguese);
        assert_eq!([again(), again()], [again(), again()]);
    }
}
