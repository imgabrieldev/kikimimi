//! What is written with a recording in a channel, in the language of the app.

use super::civil::{day_of, minute_of, utc, weekday};
use super::language::Language;
use super::meeting::UNNAMED_HUDDLE;
use super::recording::Recording;
use super::search::fold;
use super::transcript::Transcript;
use super::video::Stretch;
use super::OffsetMs;

const WEEKDAYS: [[&str; 7]; 2] = [
    ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
    ["segunda", "terça", "quarta", "quinta", "sexta", "sábado", "domingo"],
];
#[rustfmt::skip]
const MONTHS: [[&str; 12]; 2] = [
    ["January", "February", "March", "April", "May", "June",
     "July", "August", "September", "October", "November", "December"],
    ["janeiro", "fevereiro", "março", "abril", "maio", "junho",
     "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"],
];
/// More names than this make a list nobody reads.
const MOST_NAMES: usize = 8;
const LONGEST_FILE_NAME: usize = 60;

/// One file of several, counted from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub number: u32,
    pub of: u32,
    pub stretch: Stretch,
}

/// What the user sees in a channel when they try it.
pub fn trial(language: Language) -> [&'static str; 2] {
    match language {
        Language::English => {
            ["Kikimimi reaches this channel", "Just a test. The meetings chosen in the app show up here when they end."]
        }
        Language::Portuguese => [
            "O Kikimimi chega neste canal",
            "É só um teste. As reuniões escolhidas no app aparecem aqui quando terminam.",
        ],
    }
}

pub fn headline(recording: &Recording) -> &str {
    match recording.title.trim() {
        "" => untitled(recording),
        title => title,
    }
}

/// What a call without a title goes by, in either language. Never by its code: whoever has it can knock at the next call
/// of the same meeting.
fn untitled(recording: &Recording) -> &'static str {
    if recording.code.is_huddle() {
        UNNAMED_HUDDLE
    } else {
        "Google Meet"
    }
}

/// The day and the hour a call began. `local_offset` is what moves them to the user's own time.
pub fn moment(recording: &Recording, local_offset: i64, language: Language) -> String {
    let start = recording.started_at + local_offset;
    let (date, minute) = (utc(start), minute_of(start));
    let day = WEEKDAYS[language as usize][usize::from(weekday(day_of(start)))];
    let month = MONTHS[language as usize][date.month as usize - 1];
    let day = match language {
        Language::English => format!("{day}, {month} {}", date.day),
        Language::Portuguese => format!("{day}, {} de {month}", date.day),
    };
    format!("{day}, {}:{:02}", minute / 60, minute % 60)
}

/// Who recorded, for the others in the channel.
pub fn who_recorded(own_name: &str, language: Language) -> &str {
    match language {
        _ if !own_name.is_empty() => own_name,
        Language::English => "Who recorded",
        Language::Portuguese => "Quem gravou",
    }
}

pub fn details(
    recording: &Recording,
    transcript: &Transcript,
    local_offset: i64,
    part: Part,
    language: Language,
) -> String {
    let mut text = format!("{} · {}", moment(recording, local_offset, language), span(recording.duration));
    let speakers = transcript.speakers();
    if !speakers.is_empty() {
        text.push_str(&format!(" · {}", names(&speakers, language)));
    }
    if part.of > 1 {
        let Part { number, of, stretch: Stretch { from, to } } = part;
        let (from, to) = (clock(from), clock(to));
        text.push_str(&match language {
            Language::English => format!("\nPart {number} of {of}, from {from} to {to}"),
            Language::Portuguese => format!("\nParte {number} de {of}, de {from} a {to}"),
        });
    }
    text
}

/// A name for the files that a person finds again: the meeting's and the day's.
pub fn file_name(recording: &Recording, local_offset: i64) -> String {
    let date = utc(recording.started_at + local_offset);
    let plain = |text: &str| -> String {
        let letters: String = fold(text).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
        letters.split_whitespace().collect::<Vec<_>>().join("-")
    };
    let mut words = plain(headline(recording));
    if words.is_empty() {
        words = plain(untitled(recording));
    }
    words.truncate(LONGEST_FILE_NAME);
    format!("{}-{:04}-{:02}-{:02}", words.trim_end_matches('-'), date.year, date.month, date.day)
}

/// What the name of one file of several ends with. Nothing for a file that has the whole call.
pub fn which(part: Part, language: Language) -> String {
    match language {
        _ if part.of == 1 => String::new(),
        Language::English => format!("-part-{}-of-{}", part.number, part.of),
        Language::Portuguese => format!("-parte-{}-de-{}", part.number, part.of),
    }
}

fn names(people: &[String], language: Language) -> String {
    let shown = if people.len() > MOST_NAMES { &people[..MOST_NAMES - 1] } else { people };
    let (more, list) = (people.len() - shown.len(), shown.join(", "));
    match (language, shown) {
        (Language::English, _) if more > 0 => format!("{list} and {more} more"),
        (Language::Portuguese, _) if more > 0 => format!("{list} e mais {more}"),
        (Language::English, [first @ .., last]) if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        (Language::Portuguese, [first @ .., last]) if !first.is_empty() => format!("{} e {last}", first.join(", ")),
        _ => list,
    }
}

fn span(length: OffsetMs) -> String {
    let seconds = length.max(0) / 1000;
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        _ if seconds < 60 => format!("{seconds} s"),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes:02} min"),
    }
}

fn clock(at: OffsetMs) -> String {
    let seconds = at.max(0) / 1000;
    match seconds / 3600 {
        0 => format!("{}:{:02}", seconds / 60, seconds % 60),
        hours => format!("{hours}:{:02}:{:02}", seconds % 3600 / 60, seconds % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::super::meeting::MeetingCode;
    use super::super::transcript::Line;
    use super::Language::{English, Portuguese};
    use super::*;

    const MINUTE: OffsetMs = 60_000;
    /// Three hours behind UTC.
    const BRASILIA: i64 = -3 * 60 * MINUTE;
    const WHOLE: Part = Part { number: 1, of: 1, stretch: Stretch { from: 0, to: 14 * MINUTE } };

    /// Starts at 00:31 UTC of Tuesday, 29 December 2026.
    fn call(title: &str) -> Recording {
        let code = MeetingCode::parse("aaa-aaaa-aaa").unwrap();
        let mut recording = Recording::begin(code, title.into(), 1_798_504_260_000);
        recording.duration = 14 * MINUTE;
        recording
    }

    fn said_by(names: &[&str]) -> Transcript {
        let line =
            |name: &&str| Line { start: 0, end: 1, speaker: name.to_string(), is_self: false, text: "Oi.".into() };
        Transcript { lines: names.iter().map(line).collect() }
    }

    #[test]
    fn the_day_and_the_hour_are_the_users_own() {
        let written = |language| {
            let speakers = said_by(&["Ana Lima", "Bia", "Ana Lima", "Caio"]);
            details(&call("Daily"), &speakers, BRASILIA, WHOLE, language)
        };
        assert_eq!(written(Portuguese), "segunda, 28 de dezembro, 21:31 · 14 min · Ana Lima, Bia e Caio");
        assert_eq!(written(English), "Monday, December 28, 21:31 · 14 min · Ana Lima, Bia and Caio");
        assert_eq!(details(&call(""), &said_by(&[]), 0, WHOLE, Portuguese), "terça, 29 de dezembro, 0:31 · 14 min");
    }

    #[test]
    fn one_file_of_several_says_which() {
        let part = Part { number: 2, of: 3, stretch: Stretch { from: 65_000, to: 3_725_000 } };
        let written = |language| details(&call("Daily"), &said_by(&["Bia"]), 0, part, language);
        assert!(written(Portuguese).ends_with("Bia\nParte 2 de 3, de 1:05 a 1:02:05"));
        assert!(written(English).ends_with("Bia\nPart 2 of 3, from 1:05 to 1:02:05"));
        assert_eq!([English, Portuguese].map(|language| which(part, language)), ["-part-2-of-3", "-parte-2-de-3"]);
        assert_eq!(which(WHOLE, English), "");
    }

    #[test]
    fn many_people_are_counted() {
        let ten: Vec<String> = (0..10).map(|i| format!("P{i}")).collect();
        assert_eq!(names(&ten, Portuguese), "P0, P1, P2, P3, P4, P5, P6 e mais 3");
        assert_eq!(names(&ten, English), "P0, P1, P2, P3, P4, P5, P6 and 3 more");
        assert_eq!(names(&ten[..8], Portuguese), "P0, P1, P2, P3, P4, P5, P6 e P7");
    }

    #[test]
    fn lengths_are_read_as_a_person_says_them() {
        assert_eq!([45_000, 90_000, 60 * MINUTE, 65 * MINUTE].map(span), ["45 s", "2 min", "1 h", "1 h 05 min"]);
    }

    #[test]
    fn the_files_are_named_for_the_meeting_and_its_day() {
        assert_eq!(file_name(&call("Reunião: Orçamento/março 🎉"), BRASILIA), "reuniao-orcamento-marco-2026-12-28");
        assert_eq!(file_name(&call("../../x"), 0), "x-2026-12-29");
        assert_eq!(file_name(&call("日本"), 0), "google-meet-2026-12-29");
        assert_eq!(file_name(&call(&"abc ".repeat(40)), 0).len(), 59 + 11);
    }

    #[test]
    fn a_call_without_a_name_does_not_go_by_its_code() {
        assert_eq!((headline(&call(" ")), headline(&call(" Daily "))), ("Google Meet", "Daily"));
        assert_eq!(file_name(&call(" "), BRASILIA), "google-meet-2026-12-28");
        let huddle = |title: &str| Recording { code: MeetingCode::huddle(), ..call(title) };
        assert_eq!((headline(&huddle("")), headline(&huddle("Deploy"))), ("Slack huddle", "Deploy"));
        assert_eq!(file_name(&huddle(""), BRASILIA), "slack-huddle-2026-12-28");
        assert_eq!(
            file_name(&huddle("日本"), BRASILIA),
            "slack-huddle-2026-12-28",
            "no letter of it fits a file's name"
        );
    }
}
