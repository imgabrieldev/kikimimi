//! The transcript as text a person reads.

use super::language::Language;
use super::message::{details, headline, Part};
use super::recording::Recording;
use super::transcript::Transcript;
use super::video::Stretch;
use super::OffsetMs;

pub fn timecode(at: OffsetMs) -> String {
    let s = at.max(0) / 1000;
    format!("{:02}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}

/// As it is kept beside the recording, with the name of its folder.
pub fn kept(recording: &Recording, transcript: &Transcript) -> String {
    let about = format!("{} · {}", recording.id.as_str(), timecode(recording.duration));
    let mut text = markdown(recording.name(), &about, transcript);
    if transcript.lines.is_empty() {
        text.push_str(match recording.code.is_huddle() {
            true => "Nothing that was said in this huddle is written down here.\n",
            false => "No captions were read in this call.\n",
        });
    }
    text
}

/// As it leaves the computer. The one that is kept begins with the recording's own name, which has the meeting's code in
/// it.
pub fn told(recording: &Recording, transcript: &Transcript, local_offset: i64, language: Language) -> String {
    let whole = Part { number: 1, of: 1, stretch: Stretch { from: 0, to: recording.duration } };
    markdown(headline(recording), &details(recording, transcript, local_offset, whole, language), transcript)
}

/// Markdown with one paragraph for each stretch of the same person. `about` says which call it was.
fn markdown(title: &str, about: &str, transcript: &Transcript) -> String {
    let mut out = format!("# {title}\n\n{about}\n");
    let mut speaker = None;
    for line in &transcript.lines {
        if speaker == Some(&line.speaker) {
            out.push(' ');
        } else {
            out.push_str(&format!("\n\n**{}** [{}]\n", line.speaker, timecode(line.start)));
            speaker = Some(&line.speaker);
        }
        out.push_str(&line.text);
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::super::meeting::MeetingCode;
    use super::super::transcript::Line;
    use super::*;

    #[test]
    fn one_paragraph_for_each_stretch_of_a_person() {
        let mut recording =
            Recording::begin(MeetingCode::parse("abc-defg-hij").unwrap(), "Weekly".into(), 1_798_036_200_000);
        recording.duration = 3_661_000;
        let line = |start, speaker: &str, text: &str| Line {
            start,
            end: start,
            speaker: speaker.into(),
            is_self: false,
            text: text.into(),
        };
        let transcript = Transcript {
            lines: vec![line(0, "Ana", "Oi."), line(900, "Ana", "Tudo bem?"), line(65_000, "Bia", "Tudo.")],
        };
        assert_eq!(
            kept(&recording, &transcript),
            "# Weekly\n\n20261223T143000Z-abc-defg-hij · 01:01:01\n\n\n**Ana** [00:00:00]\nOi. Tudo bem?\n\n**Bia** [00:01:05]\nTudo.\n"
        );
        let nothing = kept(&recording, &Transcript::default());
        assert!(nothing.ends_with(" · 01:01:01\n\nNo captions were read in this call.\n"), "{nothing}");
        recording.code = MeetingCode::huddle();
        let nothing = kept(&recording, &Transcript::default());
        assert!(nothing.ends_with("\n\nNothing that was said in this huddle is written down here.\n"), "{nothing}");
    }
}
