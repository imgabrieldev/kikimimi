//! Everybody who was in a call, and when each of them spoke: what the player and the one video show of whoever has no
//! camera in sight, and whom they mark.

use std::collections::BTreeSet;

use serde::Serialize;

use super::call::{is_nameless, is_out_of_the_sound};
use super::feed::{FeedEvent, TrackMedia};
use super::huddle::people;
use super::mosaic::is_screen;
use super::recording::{Recording, Track};
use super::speaker::read_speaker;
use super::transcript::{Line, Transcript};
use super::video::{joined, Size, Stretch};
use super::OffsetMs;

/// How much later than it was said a caption shows. It is up to two seconds, and a border has to be right most of the
/// time, where what decides of the user's microphone has to be right at the worst of times.
const CAPTIONED_LATE_MS: OffsetMs = 1_000;
/// How long a word takes. A short caption comes whole, and then its end is no later than its start.
const WORD_MS: OffsetMs = 300;
/// A silence this long is a breath, and whoever takes one still speaks.
const BREATH_MS: OffsetMs = 1_000;
/// Even a "yes" is seen.
const SHORTEST_MS: OffsetMs = 500;
/// Whoever is out of a huddle's window for less than this was there all along.
const AWAY_MS: OffsetMs = 5_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Face {
    /// As it stands on their tile and in the transcript. The user's is their own name.
    pub name: String,
    pub is_user: bool,
    /// When they were there, in the recording's time, in order and apart from each other.
    pub here: Vec<Stretch>,
    /// When they spoke, the same way.
    pub speaks: Vec<Stretch>,
    /// The file of their picture in the recording's folder. `None` for their initials.
    pub picture: Option<String>,
}

/// In the order in which they came.
pub fn faces(recording: &Recording, events: &[FeedEvent], transcript: &Transcript, own_name: &str) -> Vec<Face> {
    let met = if recording.code.is_huddle() {
        in_huddle(recording, events, transcript, own_name)
    } else {
        in_meet(recording, events, transcript, own_name)
    };
    let mut faces: Vec<Face> = met.into_iter().map(|one| one.face(recording)).collect();
    faces.retain(|face| !face.here.is_empty());
    faces.sort_by_key(|face| face.here[0].from);
    faces
}

/// Whether a file has a shared screen and nobody's face. The film of a huddle's window has everybody's.
pub fn shows_screen(track: &Track) -> bool {
    track.media != TrackMedia::Window && is_screen(Size { width: track.width, height: track.height })
}

/// What is known of one person, before it is put in order.
struct Met {
    name: String,
    is_user: bool,
    here: Vec<Stretch>,
    speaks: Vec<Stretch>,
    /// What stood on their tile.
    label: String,
}

impl Met {
    fn new(name: &str, is_user: bool) -> Self {
        Self { name: name.into(), is_user, here: Vec::new(), speaks: Vec::new(), label: name.into() }
    }

    fn face(self, recording: &Recording) -> Face {
        let length = recording.duration;
        let whole = Stretch { from: 0, to: length };
        // It is a recording of a call that the user is in, whether Meet shows them to themselves or not.
        let here = if self.is_user { vec![whole] } else { self.here };
        let picture = recording.portraits.iter().find(|one| one.name == self.label || one.name == self.name);
        Face {
            here: inside(joined(here, AWAY_MS), length),
            speaks: inside(joined(self.speaks.into_iter().map(|one| seen(one, length)), BREATH_MS), length),
            picture: picture.map(|one| one.file.clone()),
            name: self.name,
            is_user: self.is_user,
        }
    }
}

/// The same, for long enough to be seen. What is said at the very end begins earlier for that.
fn seen(said: Stretch, length: OffsetMs) -> Stretch {
    let from = said.from.min(length - SHORTEST_MS).max(0);
    Stretch { from, to: said.to.max(from + SHORTEST_MS) }
}

fn inside(stretches: Vec<Stretch>, length: OffsetMs) -> Vec<Stretch> {
    let inside = stretches.into_iter().map(|one| Stretch { from: one.from.max(0), to: one.to.min(length) });
    inside.filter(|one| one.from < one.to).collect()
}

/// The one of this name among them, who is met here if nobody of it was. The user is one, whatever they are called.
/// They can be in there twice, and on the other device Meet calls them by their name.
fn met<'a>(all: &'a mut Vec<Met>, name: &str, is_user: bool) -> &'a mut Met {
    let is_same = |one: &Met| one.name == name || (is_user && one.is_user);
    let place = all.iter().position(is_same).unwrap_or_else(|| {
        all.push(Met::new(name, is_user));
        all.len() - 1
    });
    &mut all[place]
}

/// The names that stood on the tiles of the others in a call.
pub(super) fn others_in_sight(recording: &Recording, events: &[FeedEvent], own_name: &str) -> Vec<String> {
    let tiles = tiles(recording, events).into_iter();
    let others = tiles.filter(|tile| !is_of_the_user(tile, recording, own_name));
    others.map(|tile| read_speaker(tile.name).name).collect()
}

fn is_of_the_user(tile: &Tile, recording: &Recording, own_name: &str) -> bool {
    let is_label = read_speaker(tile.name).is_self && !recording.is_of_another(tile.name);
    tile.is_own || is_label || recording.own_names(own_name).contains(&tile.name)
}

/// By their tiles, and by what was said by whoever had none.
fn in_meet(recording: &Recording, events: &[FeedEvent], transcript: &Transcript, own_name: &str) -> Vec<Met> {
    let own_names = recording.own_names(own_name);
    let is_exact = is_out_of_the_sound(events);
    let mut all = Vec::new();
    for tile in tiles(recording, events) {
        let is_user = is_of_the_user(&tile, recording, own_name);
        let shown = read_speaker(tile.name).name;
        let name = if is_user && !own_name.is_empty() { own_name } else { &shown };
        let one = met(&mut all, name, is_user);
        one.label = tile.name.to_string();
        one.here.push(Stretch { from: tile.from, to: tile.to.unwrap_or(recording.duration) });
    }
    for line in &transcript.lines {
        let is_user = line.is_self || own_names.contains(&line.speaker.as_str());
        let one = met(&mut all, &line.speaker, is_user);
        let said = if is_exact { Stretch { from: line.start, to: line.end } } else { captioned(line) };
        one.speaks.push(said);
        one.here.push(said);
    }
    // Meet takes people off its page in a large call, and beside a shared screen. Whoever comes back was there
    // meanwhile.
    for one in &mut all {
        one.here = ends(&one.here);
    }
    let (nameless, mut all): (Vec<Met>, Vec<Met>) = all.into_iter().partition(|one| is_nameless(&one.name));
    let in_sight = joined(all.iter().filter(|one| !one.is_user).flat_map(|one| one.here.clone()), 0);
    // Beside somebody with a name they would be one more than there were.
    all.extend(nameless.into_iter().map(|one| Met {
        here: without(one.here, &in_sight),
        speaks: without(one.speaks, &in_sight),
        ..one
    }));
    all
}

/// When a line was said. Whoever goes to its start in the player sees who says it.
fn captioned(line: &Line) -> Stretch {
    let from = line.start - CAPTIONED_LATE_MS;
    let words = line.text.split_whitespace().count() as OffsetMs;
    Stretch { from, to: line.end.max(from + words * WORD_MS).max(line.start + SHORTEST_MS) }
}

/// From the first of these to the last.
fn ends(stretches: &[Stretch]) -> Vec<Stretch> {
    let from = stretches.iter().map(|one| one.from).min();
    let to = stretches.iter().map(|one| one.to).max();
    from.zip(to).map(|(from, to)| Stretch { from, to }).into_iter().collect()
}

/// A name on a tile of Meet's page, for as long as it stood there.
struct Tile<'a> {
    participant: &'a str,
    name: &'a str,
    /// It is where the user's own camera was.
    is_own: bool,
    from: OffsetMs,
    /// `None` for one that stood there to the end.
    to: Option<OffsetMs>,
}

/// The tiles in which there was a person. A shared screen has one too, and that is nobody.
fn tiles<'a>(recording: &Recording, events: &'a [FeedEvent]) -> Vec<Tile<'a>> {
    let of_tile = |what: &dyn Fn(&Track) -> bool| -> BTreeSet<&str> {
        let is = |name: &str| recording.tracks.iter().any(|track| track.tile() == name && what(track));
        let told = events.iter().filter_map(|event| match event {
            FeedEvent::Tile { participant, track: Some(track), .. } if is(track) => Some(participant.as_str()),
            _ => None,
        });
        told.collect()
    };
    let screens = of_tile(&shows_screen);
    let own = of_tile(&|track| track.media == TrackMedia::OwnCamera);
    let mut tiles: Vec<Tile> = Vec::new();
    for event in events {
        let at = event.t() - recording.started_at;
        let (participant, name) = match event {
            FeedEvent::Tile { participant, name, .. } if !name.is_empty() => (participant.as_str(), Some(name)),
            FeedEvent::TileGone { participant, .. } => (participant.as_str(), None),
            _ => continue,
        };
        if screens.contains(participant) {
            continue;
        }
        let open = tiles.iter_mut().rfind(|tile| tile.participant == participant && tile.to.is_none());
        if let Some(open) = open {
            open.to = Some(at);
        }
        if let Some(name) = name {
            tiles.push(Tile { participant, name, is_own: own.contains(participant), from: at, to: None });
        }
    }
    tiles
}

/// By what stood in Slack's window, and by what was heard. Of whoever had no words written down, Slack's own sign says
/// when they spoke.
fn in_huddle(recording: &Recording, events: &[FeedEvent], transcript: &Transcript, own_name: &str) -> Vec<Met> {
    let has_words = |is_user: bool| transcript.lines.iter().any(|line| line.is_self == is_user);
    let hidden = hidden(recording, events);
    let mut all: Vec<Met> = Vec::new();
    for person in people(recording, events).into_iter().filter(|person| person.is_user || !person.name.is_empty()) {
        let shown = if person.is_user { read_speaker(&person.name).name } else { person.name };
        let name = if person.is_user && !own_name.is_empty() { own_name } else { &shown };
        let one = met(&mut all, name, person.is_user);
        one.here.extend(person.seen.into_iter().map(|seen| through(seen, &hidden)));
        if !has_words(person.is_user) {
            one.speaks.extend(person.spoke);
        }
    }
    let named = all.len();
    for line in &transcript.lines {
        let said = Stretch { from: line.start, to: line.end };
        let one = met(&mut all, &line.speaker, line.is_self);
        one.speaks.push(said);
        one.here.push(said);
    }
    let in_sight: Vec<Stretch> =
        all[..named].iter().filter(|one| !one.is_user).flat_map(|one| one.here.clone()).collect();
    let in_sight = joined(in_sight, 0);
    // Nobody saw who that was. Beside somebody who was seen they would be one more than there were.
    for nameless in all[named..].iter_mut().filter(|one| !one.is_user) {
        nameless.here = without(ends(&nameless.here), &in_sight);
        nameless.speaks = nameless.speaks.iter().flat_map(|said| without(vec![*said], &in_sight)).collect();
    }
    all
}

/// When no window of Slack's had the huddle in it. Whoever closes it is still in there, and macOS lists only the
/// windows of the desktop in sight.
fn hidden(recording: &Recording, events: &[FeedEvent]) -> Vec<Stretch> {
    let has_people = |event: &FeedEvent| match event {
        FeedEvent::Huddle { t, seen } => {
            Some((t - recording.started_at, seen.window.as_ref().is_some_and(|window| !window.tiles.is_empty())))
        }
        _ => None,
    };
    let sightings: Vec<_> = events.iter().filter_map(has_people).collect();
    let ends = sightings.iter().skip(1).map(|(at, _)| *at).chain([recording.duration]);
    let each = sightings.iter().zip(ends).filter(|((_, has_people), _)| !has_people);
    joined(each.map(|((from, _), to)| Stretch { from: *from, to: to.max(*from) }), 0)
}

/// Whoever was in sight until the window went is taken to be there until it is back, and says who is.
fn through(seen: Stretch, hidden: &[Stretch]) -> Stretch {
    let went = hidden.iter().filter(|hidden| (seen.from..=seen.to).contains(&hidden.from)).map(|hidden| hidden.to);
    Stretch { to: went.fold(seen.to, OffsetMs::max), ..seen }
}

/// What is left of these when the others are taken out of them.
fn without(stretches: Vec<Stretch>, others: &[Stretch]) -> Vec<Stretch> {
    others.iter().fold(stretches, |left, other| {
        let around = |one: Stretch| {
            [Stretch { to: one.to.min(other.from), ..one }, Stretch { from: one.from.max(other.to), ..one }]
        };
        left.into_iter().flat_map(around).filter(|one| one.from < one.to).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::super::huddle::{Sighting, Window};
    use super::super::meeting::MeetingCode;
    use super::super::portrait::Portrait;
    use super::super::speech::{Engine, Speech, Word};
    use super::super::transcript::Line;
    use super::super::EpochMs;
    use super::*;

    const START: EpochMs = 1_000_000;
    const LENGTH: OffsetMs = 60_000;

    type Pairs = Vec<(OffsetMs, OffsetMs)>;

    fn begun(code: MeetingCode) -> Recording {
        Recording { duration: LENGTH, ..Recording::begin(code, String::new(), START) }
    }

    fn call() -> Recording {
        begun(MeetingCode::parse("abc-defg-hij").unwrap())
    }

    fn track(name: &str, media: TrackMedia, (width, height): (u32, u32)) -> Track {
        Track { name: name.into(), media, mime: "video/mp4".into(), offset: 0, width, height, bytes: 1, end: LENGTH }
    }

    /// Somebody's tile, which has their name for a participant too.
    fn tile(at: OffsetMs, name: &str) -> FeedEvent {
        tile_of(at, name, name, None)
    }

    fn tile_of(at: OffsetMs, participant: &str, name: &str, track: Option<&str>) -> FeedEvent {
        let track = track.map(String::from);
        FeedEvent::Tile { t: START + at, participant: participant.into(), name: name.into(), track }
    }

    fn gone(at: OffsetMs, participant: &str) -> FeedEvent {
        FeedEvent::TileGone { t: START + at, participant: participant.into() }
    }

    /// `Davi` is the user.
    fn said(lines: &[(OffsetMs, OffsetMs, &str)]) -> Transcript {
        let line = |(start, end, speaker): &(OffsetMs, OffsetMs, &str)| Line {
            start: *start,
            end: *end,
            speaker: speaker.to_string(),
            is_self: *speaker == "Davi",
            text: "Oi".into(),
        };
        Transcript { lines: lines.iter().map(line).collect() }
    }

    fn pairs(stretches: &[Stretch]) -> Pairs {
        stretches.iter().map(|one| (one.from, one.to)).collect()
    }

    fn here(faces: &[Face]) -> Vec<(&str, Pairs)> {
        faces.iter().map(|face| (face.name.as_str(), pairs(&face.here))).collect()
    }

    fn speaks(faces: &[Face]) -> Vec<(&str, Pairs)> {
        faces.iter().map(|face| (face.name.as_str(), pairs(&face.speaks))).collect()
    }

    fn in_call(events: &[FeedEvent], lines: &[(OffsetMs, OffsetMs, &str)]) -> Vec<Face> {
        faces(&call(), events, &said(lines), "Davi")
    }

    #[test]
    fn whoever_has_a_tile_is_there_until_it_goes() {
        let events = [
            tile(0, "Você"),
            tile(10_000, "Bia"),
            tile(20_000, "Ana"),
            gone(30_000, "Bia"),
            tile(50_000, "Bia"),
            gone(55_000, "Caio"),
        ];
        let whole = vec![(0, LENGTH)];
        assert_eq!(
            here(&in_call(&events, &[])),
            [("Davi", whole.clone()), ("Bia", vec![(10_000, LENGTH)]), ("Ana", vec![(20_000, LENGTH)])],
            "Meet takes whoever is there off its page too, and only who does not come back is gone"
        );
        assert_eq!(here(&in_call(&events[..4], &[]))[1], ("Bia", vec![(10_000, 30_000)]));
        let never_told = here(&in_call(&events[..3], &[])).into_iter().map(|(_, here)| here[0].1).collect::<Vec<_>>();
        assert_eq!(never_told, [LENGTH; 3], "a log that says nothing of who went");
    }

    #[test]
    fn a_tile_that_moves_or_has_another_name_for_a_moment_was_there_all_along() {
        let events = [
            tile(0, "Ana"),
            gone(10_000, "Ana"),
            tile(15_000, "Ana"),
            tile_of(20_000, "Ana", "Bia", None),
            tile(21_000, "Ana"),
        ];
        assert_eq!(here(&in_call(&events, &[])), [("Ana", vec![(0, LENGTH)]), ("Bia", vec![(20_000, 21_000)])]);
    }

    #[test]
    fn a_tile_without_a_name_is_nobody() {
        assert_eq!(in_call(&[tile_of(0, "x", "", None)], &[]), []);
    }

    #[test]
    fn one_name_is_one_person() {
        let events = [tile_of(0, "phone", "Ana", None), tile_of(9000, "laptop", "Ana", None), gone(20_000, "phone")];
        assert_eq!(here(&in_call(&events, &[])), [("Ana", vec![(0, LENGTH)])]);
    }

    #[test]
    fn the_user_is_one_whatever_their_tile_says() {
        let mut recording = call();
        recording.tracks = vec![track("camera-00", TrackMedia::OwnCamera, (640, 360))];
        for label in ["Você", "You", "Davi (You)", "Davi", "Davi M."] {
            let events = [tile(0, "Ana"), tile_of(3000, "me", label, Some("camera-00")), gone(9000, "me")];
            let all = faces(&recording, &events, &said(&[(20_000, 21_000, "Davi")]), "Davi");
            let user: Vec<_> = all.iter().map(|face| (face.name.as_str(), face.is_user)).collect();
            assert_eq!(user, [("Ana", false), ("Davi", true)], "{label}");
            assert_eq!(pairs(&all[1].here), [(0, LENGTH)], "it is their call, and Meet can hide them from themselves");
        }
        for label in ["Você", "Davi"] {
            assert!(in_call(&[tile(0, label)], &[])[0].is_user, "{label}, without a camera");
        }
        let unnamed = faces(&call(), &[tile(0, "Você")], &said(&[]), "");
        assert_eq!((unnamed[0].name.as_str(), unnamed[0].is_user), ("Você", true));
        let on_two = faces(&call(), &[tile(0, "Davi (You)"), tile_of(0, "phone", "Davi", None)], &said(&[]), "");
        assert_eq!((on_two.len(), on_two[0].is_user), (1, true), "nor does anybody know their name");
        let renamed = faces(&call(), &[tile(0, "Você")], &said(&[(9000, 9000, "Davi")]), "Davi Melo");
        assert_eq!(speaks(&renamed), [("Davi Melo", vec![(8000, 9500)])], "a transcript has the name of its day");
        let mut lines = said(&[(9000, 9000, "Davi"), (20_000, 20_000, "Davi")]);
        lines.lines[1].is_self = false;
        let twice = faces(&call(), &[tile(0, "Você"), tile_of(0, "phone", "Davi", None)], &lines, "Davi");
        assert_eq!(speaks(&twice), [("Davi", vec![(8000, 9500), (19_000, 20_500)])], "with a phone in there too");
        lines.lines[1].speaker = "Davi Melo".into();
        let account = Recording { account_name: "Davi Melo".into(), ..call() };
        let elsewhere = faces(&account, &[tile(0, "Davi Melo")], &lines, "Davi");
        assert_eq!(speaks(&elsewhere), speaks(&twice), "and Meet shows the name of the account");
    }

    #[test]
    fn a_guest_who_calls_themselves_you_is_not_the_user() {
        let mut recording = call();
        recording.tracks = vec![track("camera-01", TrackMedia::Camera, (640, 360))];
        recording.name_tile(0, "camera-01", "You");
        let all = faces(&recording, &[tile_of(0, "guest", "You", Some("camera-01"))], &said(&[]), "Davi");
        assert_eq!((all[0].name.as_str(), all[0].is_user), ("You", false));
    }

    #[test]
    fn a_shared_screen_is_nobody() {
        let mut recording = call();
        recording.tracks = vec![
            track("camera-01", TrackMedia::Camera, (1920, 1080)),
            track("camera-02", TrackMedia::Camera, (640, 360)),
            track("camera-03", TrackMedia::Camera, (0, 0)),
            track("sound", TrackMedia::Sound, (0, 0)),
        ];
        let events = [
            tile_of(0, "screen", "Ana's screen", None),
            tile_of(1000, "screen", "Ana's screen", Some("camera-01")),
            tile_of(1000, "ana", "Ana", Some("camera-02")),
            tile_of(1000, "bia", "Bia", Some("camera-03")),
        ];
        let all = faces(&recording, &events, &said(&[]), "Davi");
        assert_eq!(all.iter().map(|face| face.name.as_str()).collect::<Vec<_>>(), ["Ana", "Bia"]);
        assert_eq!(recording.tracks.iter().map(shows_screen).collect::<Vec<_>>(), [true, false, false, false]);
    }

    #[test]
    fn whoever_only_spoke_is_there_from_the_first_line_to_the_last() {
        let lines = [(10_000, 12_000, "Caio"), (30_000, 31_000, "Ana"), (40_000, 45_000, "Caio")];
        let all = in_call(&[tile(0, "Ana"), gone(20_000, "Ana")], &lines);
        assert_eq!(
            here(&all),
            [("Ana", vec![(0, 31_000)]), ("Caio", vec![(9000, 45_000)])],
            "and whoever speaks after their tile went had not gone"
        );
    }

    #[test]
    fn a_border_comes_before_the_caption_and_does_not_blink() {
        let lines = [
            (10_000, 12_000, "Ana"),
            (13_900, 15_000, "Ana"),
            (17_100, 18_000, "Ana"),
            (200, 200, "Ana"),
            (30_000, 30_000, "Ana"),
        ];
        let all = in_call(&[tile(0, "Ana"), tile(0, "Bia")], &lines);
        let spoke = vec![(0, 700), (9000, 15_000), (16_100, 18_000), (29_000, 30_500)];
        assert_eq!(speaks(&all), [("Ana", spoke), ("Bia", vec![])]);
    }

    #[test]
    fn a_caption_that_came_whole_has_a_border_for_as_long_as_its_words_take() {
        let mut lines = said(&[(9000, 9000, "Ana"), (20_000, 20_000, "Ana"), (30_000, 35_000, "Ana")]);
        lines.lines[1].text = "Eu vejo isso com a Bia hoje à tarde".into();
        lines.lines[2].text = lines.lines[1].text.clone();
        let all = faces(&call(), &[tile(0, "Ana")], &lines, "Davi");
        assert_eq!(speaks(&all), [("Ana", vec![(8000, 9500), (19_000, 21_700), (29_000, 35_000)])]);
    }

    /// Something listened to the sound of the call afterwards.
    fn listened() -> FeedEvent {
        let word = Word { start: 9000, end: 9300, text: "Oi".into() };
        let speech = Speech { others: vec![word], user: Vec::new() };
        FeedEvent::Speech { t: START + LENGTH, speech, by: Engine::Apple }
    }

    #[test]
    fn a_border_is_as_exact_as_the_words_are() {
        let lines = [(9000, 12_000, "Ana"), (20_000, 20_100, "Davi")];
        let of_captions = in_call(&[tile(0, "Você"), tile(0, "Ana")], &lines);
        assert_eq!(speaks(&of_captions), [("Davi", vec![(19_000, 20_500)]), ("Ana", vec![(8000, 12_000)])]);
        let of_the_sound = in_call(&[tile(0, "Você"), tile(0, "Ana"), listened()], &lines);
        assert_eq!(speaks(&of_the_sound), [("Davi", vec![(20_000, 20_500)]), ("Ana", vec![(9000, 12_000)])]);
    }

    #[test]
    fn whoever_nobody_could_tell_has_a_face_only_while_nobody_else_is_there() {
        let events = [tile(20_000, "Ana"), gone(40_000, "Ana"), listened()];
        let lines = [(5000, 8000, "Outros"), (30_000, 31_000, "Outros"), (39_000, 45_000, "Outros")];
        let all = in_call(&events, &lines);
        assert_eq!(here(&all), [("Outros", vec![(5000, 20_000), (40_000, 45_000)]), ("Ana", vec![(20_000, 40_000)])]);
        assert_eq!(speaks(&all)[0].1, [(5000, 8000), (40_000, 45_000)]);
        assert_eq!(in_call(&events, &lines[1..2]).len(), 1, "one more than there were");
        assert_eq!(in_call(&events[1..], &[(5000, 8000, "Others")]).len(), 1, "in the other language too");
    }

    #[test]
    fn nothing_of_a_face_is_outside_the_call() {
        let events = [tile(-3000, "Ana"), tile(LENGTH + 1000, "Bia")];
        let all = in_call(&events, &[(59_900, LENGTH + 4000, "Ana")]);
        assert_eq!(here(&all), [("Ana", vec![(0, LENGTH)])]);
        assert_eq!(speaks(&all), [("Ana", vec![(58_900, LENGTH)])]);
        let unfinished = Recording { duration: 0, ..call() };
        assert_eq!(faces(&unfinished, &events, &said(&[]), "Davi"), []);
    }

    #[test]
    fn a_picture_is_of_the_name_it_came_with() {
        let mut recording = call();
        let portrait = |name: &str, file: &str| Portrait { name: name.into(), file: file.into() };
        recording.portraits = vec![portrait("Você", "face-00.jpg"), portrait("Ana", "face-01.png")];
        let all = faces(&recording, &[tile(0, "Você"), tile(0, "Ana"), tile(0, "Bia")], &said(&[]), "Davi");
        let files: Vec<_> = all.iter().map(|face| face.picture.as_deref()).collect();
        assert_eq!(files, [Some("face-00.jpg"), Some("face-01.png"), None]);
    }

    /// `Ana` for somebody in sight, `Ana!` for somebody who speaks. The user is `Davi (you)`.
    fn seen(at: OffsetMs, tiles: &[&str]) -> FeedEvent {
        let tile = |text: &&str| {
            let name = text.trim_end_matches('!');
            super::super::huddle::Tile { name: name.into(), is_user: name == "Davi (you)", speaks: text.ends_with('!') }
        };
        let window = Some(Window { title: String::new(), tiles: tiles.iter().map(tile).collect() });
        FeedEvent::Huddle { t: START + at, seen: Sighting { window, ..Sighting::default() } }
    }

    fn in_a_huddle(events: &[FeedEvent], lines: &[(OffsetMs, OffsetMs, &str)]) -> Vec<Face> {
        faces(&begun(MeetingCode::huddle()), events, &said(lines), "Davi")
    }

    #[test]
    fn a_huddle_has_who_was_in_its_window_and_their_exact_words() {
        let events = [seen(0, &["Davi (you)"]), seen(5000, &["Davi (you)!", "Ana!"]), seen(20_000, &["Davi (you)"])];
        let all = in_a_huddle(&events, &[(7000, 7100, "Ana"), (30_000, 31_000, "Ana"), (9000, 11_000, "Davi")]);
        assert_eq!(here(&all), [("Davi", vec![(0, LENGTH)]), ("Ana", vec![(5000, 20_000), (30_000, 31_000)])]);
        assert_eq!(speaks(&all), [("Davi", vec![(9000, 11_000)]), ("Ana", vec![(7000, 7500), (30_000, 31_000)])]);
        assert!(all[0].is_user && !all[1].is_user);
        let last = in_a_huddle(&events, &[(LENGTH - 100, LENGTH, "Ana")]);
        assert_eq!(speaks(&last)[1].1, [(LENGTH - 500, LENGTH)], "a word at the very end is seen too");
    }

    #[test]
    fn nobody_leaves_a_huddle_when_its_window_does() {
        let FeedEvent::Huddle { t, seen: mut nothing } = seen(20_000, &[]) else { unreachable!() };
        nothing.window = None;
        let unread = FeedEvent::Huddle { t, seen: nothing };
        let away = [seen(0, &["Davi (you)", "Ana", "Bia"]), seen(10_000, &[]), unread];
        let whole = |name| (name, vec![(0, LENGTH)]);
        assert_eq!(here(&in_a_huddle(&away, &[])), [whole("Davi"), whole("Ana"), whole("Bia")]);
        let back = [&away[..], &[seen(40_000, &["Davi (you)", "Ana"])]].concat();
        let all = in_a_huddle(&back, &[(30_000, 31_000, "Outros")]);
        assert_eq!(here(&all), [whole("Davi"), whole("Ana"), ("Bia", vec![(0, 40_000)])], "until it says who left");
        let alone = [seen(0, &["Davi (you)", "Ana"]), seen(5000, &["Davi (you)"]), seen(10_000, &[])];
        assert_eq!(here(&in_a_huddle(&alone, &[]))[1], ("Ana", vec![(0, 5000)]), "who left before that did leave");
    }

    #[test]
    fn whoever_is_out_of_a_huddles_window_for_a_moment_was_there_all_along() {
        let away = |back| [seen(0, &["Davi (you)", "Ana"]), seen(10_000, &["Davi (you)"]), seen(back, &["Ana"])];
        assert_eq!(here(&in_a_huddle(&away(15_000), &[]))[1], ("Ana", vec![(0, LENGTH)]));
        assert_eq!(here(&in_a_huddle(&away(15_001), &[]))[1], ("Ana", vec![(0, 10_000), (15_001, LENGTH)]));
    }

    #[test]
    fn without_words_slacks_own_sign_says_who_spoke() {
        let events = [seen(0, &["Davi (you)!", "Ana"]), seen(5000, &["Davi (you)", "Ana!"]), seen(20_000, &["Ana"])];
        let all = in_a_huddle(&events, &[]);
        assert_eq!(speaks(&all), [("Davi", vec![(0, 3500)]), ("Ana", vec![(4500, 18_500)])]);
        let all = in_a_huddle(&events, &[(1000, 2000, "Davi")]);
        assert_eq!(speaks(&all), [("Davi", vec![(1000, 2000)]), ("Ana", vec![(4500, 18_500)])], "of each side");
    }

    #[test]
    fn whoever_has_no_name_has_a_face_while_nobody_with_one_is_there() {
        let events = [seen(20_000, &["Davi (you)", "Ana"]), seen(40_000, &["Davi (you)"])];
        let lines = [
            (5000, 8000, "Outros"),
            (30_000, 31_000, "Outros"),
            (39_000, 45_000, "Outros"),
            (50_000, 52_000, "Outros"),
        ];
        let all = in_a_huddle(&events, &lines);
        assert_eq!(here(&all)[1], ("Outros", vec![(5000, 20_000), (40_000, 52_000)]));
        assert_eq!(speaks(&all)[1], ("Outros", vec![(5000, 8000), (40_000, 45_000), (50_000, 52_000)]));
        assert_eq!(in_a_huddle(&events, &lines[1..2]).len(), 2, "one more than there were");
        assert_eq!(here(&in_a_huddle(&[seen(0, &["Ana", "!"])], &[])), [("Ana", vec![(0, LENGTH)])]);
        assert_eq!(here(&in_a_huddle(&[], &lines[..1])), [("Outros", vec![(5000, 8000)])]);
    }
}
