use std::fs::{self, File};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use recorder_core::adapters::driven::huddle_recorder::hex::Hex;
use recorder_core::adapters::driven::huddle_recorder::memory::MemoryHuddles;
use recorder_core::domain::huddle::{Huddle, HuddleKey, Said, Voice};
use recorder_core::ports::driven::huddle_recorder::{HuddleRecorder, Readiness, SoundError};
use recorder_core::ports::driven::StorageError;
use serde_json::{json, Value};
use tempfile::TempDir;

use super::video_maker::{length, loudness_in};
use super::START;

const ONE: &str = "1798036200000-431";
const ANOTHER: &str = "1798122600000-77";
const LATER: i64 = 1_798_122_600_000;
const HOUR: Duration = Duration::from_secs(3600);

fn key(text: &str) -> HuddleKey {
    HuddleKey(text.into())
}

/// For a recorder that has two huddles which are over, `ONE` and `ANOTHER`, each of four seconds in which Ana spoke.
fn contract(recorder: &dyn HuddleRecorder) {
    assert_eq!(recorder.finished().unwrap(), [key(ONE), key(ANOTHER)], "the oldest first");
    let huddle = recorder.read(&key(ONE)).unwrap();
    assert_eq!((huddle.started_at, huddle.length), (START, 4000));
    assert_eq!(huddle.said[0].by, Voice::Other(Some("Ana".into())));
    assert!(!recorder.sound(&key(ONE), &|| true).unwrap().is_empty());
    assert_eq!(recorder.sound(&key(ONE), &|| false), Err(SoundError::Stopped));
    let gone = key("1798036200001-1");
    assert_eq!(recorder.read(&gone), Err(StorageError::Missing));
    assert!(matches!(recorder.sound(&gone, &|| true), Err(SoundError::Failed(_))));
    assert_eq!(recorder.finished().unwrap().len(), 2, "it was only read");
}

#[test]
fn memory() {
    let recorder = MemoryHuddles::default();
    let ana = Said { start: 500, end: 2000, by: Voice::Other(Some("Ana".into())), text: "Bom dia.".into() };
    for (key, started_at) in [(ANOTHER, LATER), (ONE, START)] {
        recorder.finish(key, Huddle { started_at, length: 4000, said: vec![ana.clone()], ..Huddle::default() });
    }
    contract(&recorder);
}

#[test]
fn hex() {
    let home = Home::new();
    home.huddle(ANOTHER, LATER);
    home.huddle(ONE, START);
    contract(&home.hex());
}

/// A folder like hex's, made up after what its source writes. The others sound at 440 Hz and the user at 880.
struct Home(TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        fs::create_dir_all(home.folder("")).unwrap();
        home
    }

    fn hex(&self) -> Hex {
        Hex::open(self.0.path().join("hex"), self.0.path().join("work"))
    }

    fn folder(&self, key: &str) -> PathBuf {
        self.0.path().join("hex").join("meetings").join(key)
    }

    /// Two minutes ago it was finished.
    fn huddle(&self, key: &str, started_at: i64) {
        fs::create_dir_all(self.folder(key)).unwrap();
        let track = |file: &str, rate: u32| json!({ "file": file, "sample_rate": rate, "samples": rate * 4 });
        let manifest = json!({
            "schema_version": 1, "id": key, "title": "Slack huddle, 11:30", "title_source": "default",
            "status": "complete", "created_at_ms": started_at, "ended_at_ms": started_at + 4000, "duration_ms": 4000,
            "system": track("system.wav", 16_000), "microphone": track("microphone.wav", 48_000),
            "error": null, "app": "Slack huddle", "retention_applies": true,
            "speakers": [{ "key": "p1", "id": "s1", "name": "Ana", "from": "call_app" }],
        });
        self.write(key, "manifest.json", manifest.to_string());
        let ana = json!({ "source": "system", "start_ms": 500, "end_ms": 2000, "text": "Bom dia.", "speaker": "s1" });
        self.write(key, "transcript.ndjson", format!("{ana}\n"));
        self.write(key, "system.wav", tone(16_000, 4, 440.0));
        self.write(key, "microphone.wav", tone(48_000, 4, 880.0));
        self.leave(key, 2 * HOUR / 60);
    }

    fn write(&self, key: &str, file: &str, what: impl AsRef<[u8]>) {
        fs::write(self.folder(key).join(file), what).unwrap();
    }

    /// Changes its manifest, two minutes ago too.
    fn change(&self, key: &str, what: &Value) {
        let manifest = fs::read(self.folder(key).join("manifest.json")).unwrap();
        let mut manifest: Value = serde_json::from_slice(&manifest).unwrap();
        for (field, value) in what.as_object().unwrap() {
            manifest[field] = value.clone();
        }
        self.write(key, "manifest.json", manifest.to_string());
        self.leave(key, 2 * HOUR / 60);
    }

    /// As if nothing had been written there since.
    fn leave(&self, key: &str, ago: Duration) {
        for file in fs::read_dir(self.folder(key)).unwrap() {
            let file = File::options().append(true).open(file.unwrap().path()).unwrap();
            file.set_modified(SystemTime::now() - ago).unwrap();
        }
    }

    /// Everything hex has, to see that nothing changed.
    fn everything(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let files = fs::read_dir(self.folder(ONE)).unwrap().map(|file| file.unwrap().path());
        let mut files: Vec<_> = files.map(|file| (file.clone(), fs::read(file).unwrap())).collect();
        files.sort();
        files
    }

    /// Something that is open under this name until it is closed. Each test has a name of its own for hex, since the real
    /// one may be open here.
    fn program(&self, name: &str) -> Child {
        let program = self.0.path().join(name);
        fs::copy("/bin/sh", &program).unwrap();
        // It cannot be started while another test, starting something too, holds the file it was written in.
        let start = |_| {
            sleep(Duration::from_millis(5));
            Command::new(&program).args(["-c", "read line"]).stdin(Stdio::piped()).spawn().ok()
        };
        (0..200).find_map(start).unwrap()
    }

    /// The sound of a huddle, where it can be listened to.
    fn sound(&self) -> PathBuf {
        let made = self.0.path().join("heard.mp4");
        fs::write(&made, self.hex().sound(&key(ONE), &|| true).unwrap()).unwrap();
        made
    }
}

fn close(mut program: Child) {
    program.kill().unwrap();
    program.wait().unwrap();
}

fn head(rate: u32, samples: u32) -> Vec<u8> {
    let mut head = b"RIFF".to_vec();
    head.extend((36 + samples * 4).to_le_bytes());
    head.extend(b"WAVEfmt ");
    head.extend(16u32.to_le_bytes());
    head.extend([3u16, 1].iter().flat_map(|n| n.to_le_bytes()));
    head.extend([rate, rate * 4].iter().flat_map(|n| n.to_le_bytes()));
    head.extend([4u16, 32].iter().flat_map(|n| n.to_le_bytes()));
    head.extend(b"data");
    head.extend((samples * 4).to_le_bytes());
    head
}

fn tone(rate: u32, seconds: u32, hertz: f32) -> Vec<u8> {
    let wave = |n: u32| 0.3 * (n as f32 / rate as f32 * hertz * std::f32::consts::TAU).sin();
    let mut sound = head(rate, rate * seconds);
    sound.extend((0..rate * seconds).flat_map(|n| wave(n).to_le_bytes()));
    sound
}

#[test]
fn only_a_huddle_of_slack_that_is_over_comes_in() {
    let found = |change: Value| {
        let home = Home::new();
        home.huddle(ONE, START);
        home.change(ONE, &change);
        let hex = home.hex();
        (hex.finished().unwrap().len(), hex.readiness().stuck)
    };
    for (change, expected) in [
        (json!({}), (1, 0)),
        // The word was written with a capital before, and may be again.
        (json!({ "app": "Slack Huddle" }), (1, 0)),
        (json!({ "app": "Zoom" }), (0, 0)),
        (json!({ "app": null }), (0, 0)),
        (json!({ "imported": true }), (0, 0)),
        (json!({ "status": "starting" }), (0, 0)),
        (json!({ "status": "recording" }), (0, 0)),
        (json!({ "status": "transcribing" }), (0, 0)),
        (json!({ "status": "interrupted" }), (0, 1)),
        (json!({ "status": "failed" }), (0, 1)),
        (json!({ "audio_removed_at_ms": LATER }), (0, 0)),
        // Ways of writing it that are not known.
        (json!({ "status": "paused" }), (0, 1)),
        (json!({ "created_at_ms": null }), (0, 1)),
        (json!({ "schema_version": 2 }), (0, 1)),
        (json!({ "schema_version": 2, "app": "Zoom" }), (0, 0)),
    ] {
        assert_eq!(found(change.clone()), expected, "{change}");
    }
}

#[test]
fn one_that_hex_still_writes_waits() {
    let home = Home::new();
    home.huddle(ONE, START);
    let is_over = || home.hex().finished().unwrap().len() == 1;
    home.write(ONE, "final.pending", "");
    home.leave(ONE, HOUR);
    assert!(!is_over(), "its last transcript is still to be made");
    fs::remove_file(home.folder(ONE).join("final.pending")).unwrap();
    assert!(is_over());
    home.leave(ONE, Duration::from_secs(30));
    assert!(!is_over(), "hex may be at its title");
    home.leave(ONE, Duration::from_secs(61));
    assert!(is_over());
    home.write(ONE, "manifest.json", r#"{ "schema_version": 1, "app": "Sla"#);
    assert!(!is_over());
}

#[test]
fn one_that_hex_never_finished_comes_in_as_it_is_after_a_day() {
    let (home, name) = (Home::new(), format!("hex{}-1", std::process::id()));
    let open = home.program(&name);
    for status in ["interrupted", "failed", "recording", "transcribing"] {
        let home = Home::new();
        let hex = home.hex().running_as(&name).with_patience(Duration::ZERO);
        home.huddle(ONE, START);
        home.change(ONE, &json!({ "status": status, "duration_ms": null }));
        fs::remove_file(home.folder(ONE).join("transcript.ndjson")).unwrap();
        home.leave(ONE, 23 * HOUR);
        assert_eq!(hex.finished().unwrap(), [], "{status}: hex may still take it up");
        home.leave(ONE, 25 * HOUR);
        assert_eq!((hex.finished().unwrap().len(), hex.readiness().stuck), (1, 0), "{status}");
        assert_eq!(hex.readiness().left, [key(ONE)], "{status}: whoever asks knows whether it came in");
        let huddle = hex.read(&key(ONE)).unwrap();
        assert_eq!((huddle.length, huddle.said.len()), (4000, 0), "its sound says how long it was");
        assert_eq!(huddle.problems, ["hex did not finish this huddle."]);

        for side in ["system.wav", "microphone.wav"] {
            home.write(ONE, side, head(16_000, 0));
        }
        home.leave(ONE, 25 * HOUR);
        assert_eq!((hex.finished().unwrap().len(), hex.readiness().stuck), (0, 0), "{status}: there is nothing in it");
        assert_eq!(hex.readiness().left, []);
    }
    close(open);
}

/// It does that when it is opened, and it can have been closed for days, with this app or without it.
#[test]
fn what_hex_can_still_take_up_is_left_to_it() {
    let (home, name) = (Home::new(), format!("hex{}-2", std::process::id()));
    home.huddle(ONE, START);
    home.change(ONE, &json!({ "status": "interrupted" }));
    home.leave(ONE, 63 * HOUR);
    let (patience, hex) = (Duration::from_millis(100), home.hex().running_as(&name));
    let hex = hex.with_patience(patience);
    let comes = || hex.finished().unwrap().len() == 1;
    let comes_later = || {
        sleep(patience);
        comes()
    };
    assert!(!comes() && !comes_later(), "it is closed");
    let open = home.program(&name);
    assert!(!comes(), "it was only just opened");
    assert!(comes_later(), "it leaves it alone");
    home.write(ONE, "final.pending", "");
    assert!(!comes_later(), "it took it up after all");
    home.leave(ONE, 25 * HOUR);
    assert!(!comes(), "and left it again, a day ago");
    assert!(comes_later());

    // hex takes nothing up while it is at another call, of whatever program.
    home.huddle(ANOTHER, LATER);
    for status in ["starting", "recording", "transcribing"] {
        home.change(ANOTHER, &json!({ "app": "Zoom", "status": status }));
        assert!(!comes() && !comes_later(), "{status}");
        home.change(ANOTHER, &json!({ "status": "complete" }));
        assert!(!comes(), "{status}: it has only just ended");
        assert!(comes_later(), "{status}");
    }
    home.change(ANOTHER, &json!({ "status": "recording" }));
    home.leave(ANOTHER, 25 * HOUR);
    assert!(comes(), "one that broke off long ago keeps nobody waiting");
    close(open);
    assert!(!comes());
}

#[test]
fn a_line_has_a_name_when_somebody_saw_or_typed_it() {
    let home = Home::new();
    home.huddle(ONE, START);
    let speaker = |id: &str, name: &str, from: &str| json!({ "id": id, "name": name, "from": from });
    home.change(
        ONE,
        &json!({ "speakers": [
            speaker("s1", "Ana", "call_app"), speaker("s2", "Bia ", "user"), speaker("s3", "Caio", "calendar"),
            speaker("s4", "Speaker 1", "voice"), speaker("s5", "Them", "call_app"),
        ] }),
    );
    let said = |source: &str, start: i64, speaker: Value| json!({ "source": source, "start_ms": start, "end_ms": start + 400, "text": "Oi.", "speaker": speaker });
    let ids = ["s1", "s2", "s3", "s4", "s5", "s9"];
    let mut lines: Vec<String> = ids.iter().map(|id| said("system", 500, json!(id)).to_string()).collect();
    lines.push(said("system", 1000, Value::Null).to_string());
    lines.push(said("microphone", 1500, Value::Null).to_string());
    home.write(ONE, "transcript.ndjson", lines.join("\n"));
    let huddle = home.hex().read(&key(ONE)).unwrap();
    let named = |name: &str| Voice::Other(Some(name.into()));
    let nobody = || Voice::Other(None);
    let by: Vec<Voice> = huddle.said.iter().map(|said| said.by.clone()).collect();
    assert_eq!(by, [named("Ana"), named("Bia"), nobody(), nobody(), nobody(), nobody(), nobody(), Voice::User]);
    let last = huddle.said.last().unwrap();
    assert_eq!((last.start, last.end, last.text.as_str()), (1500, 1900, "Oi."));
}

/// A later hex may write it in another way. Without its text, or with a line under the wrong name, a huddle would be here
/// for good.
#[test]
fn a_text_that_is_not_understood_keeps_its_huddle_out() {
    let home = Home::new();
    home.huddle(ONE, START);
    let fine = r#"{"source":"system","start_ms":500,"end_ms":900,"text":"Oi."}"#;
    let read = |last: &str| {
        home.write(ONE, "transcript.ndjson", format!("{fine}\n{last}\n"));
        home.hex().read(&key(ONE)).map(|huddle| huddle.said.len())
    };
    assert_eq!((read(""), read(fine)), (Ok(1), Ok(2)));
    let not_known = Err(StorageError::Broken("hex wrote its text in a way that is not known here".into()));
    for other in [
        r#"{"source":"room","start_ms":500,"end_ms":900,"text":"Oi."}"#,
        r#"{"source":"system","start_ms":"500","end_ms":900,"text":"Oi."}"#,
        r#"{"source":"system","start_ms":500,"end_ms":900,"text":"Oi.","speaker":1}"#,
        r#"{"source":"system","start_ms":5"#,
    ] {
        assert_eq!(read(other), not_known, "{other}");
    }
    fs::remove_file(home.folder(ONE).join("transcript.ndjson")).unwrap();
    assert_eq!(home.hex().read(&key(ONE)).map(|huddle| huddle.said.len()), not_known, "it went by another name");
}

#[test]
fn the_user_spoke_where_slack_lit_their_own_tile() {
    let home = Home::new();
    home.huddle(ONE, START);
    let person =
        |key: &str, is_local: bool| json!({ "kind": "participant", "key": key, "name": "x", "is_local": is_local });
    let look = |at: i64, holder: Value| json!({ "kind": "floor", "at_ms": at, "holder": holder, "took_ms": 40 });
    let mut both = look(1500, json!("p1"));
    both["local_speaking"] = json!(true);
    let looks = [
        person("p1", false),
        person("p2", true),
        look(500, Value::Null),
        look(1000, json!("p1")),
        both,
        look(2000, json!("p2")),
        json!({ "kind": "untrusted", "at_ms": 2500, "reason": "window_hidden" }),
        look(3000, json!("p9")),
    ];
    let seen = || home.hex().read(&key(ONE)).unwrap();
    assert_eq!((seen().user_shown, seen().seen_until), (vec![], None), "hex was not allowed to look");
    home.write(ONE, "speakers.ndjson", looks.map(|look| look.to_string()).join("\n"));
    assert_eq!((seen().user_shown, seen().seen_until), (vec![1500, 2000], Some(3000)));
}

#[test]
fn only_a_title_that_a_person_gave_is_one() {
    let home = Home::new();
    home.huddle(ONE, START);
    for (source, title) in [("default", ""), ("call", ""), ("calendar", "Deploy"), ("user", "Deploy")] {
        home.change(ONE, &json!({ "title": "Deploy", "title_source": source }));
        assert_eq!(home.hex().read(&key(ONE)).unwrap().title, title, "{source}");
    }
}

#[test]
fn what_hex_missed_is_told() {
    let home = Home::new();
    home.huddle(ONE, START);
    assert_eq!(home.hex().read(&key(ONE)).unwrap().problems, Vec::<String>::new());
    let deaf = json!({ "file": "x.wav", "samples": 1, "warning": "digital_silence" });
    home.change(ONE, &json!({ "system": deaf, "microphone": deaf, "warnings": ["2 chunks could not be decoded"] }));
    let told = [
        "hex could not turn all of the sound into text.",
        "hex heard nothing of the others for a while.",
        "hex heard nothing of the microphone for a while.",
    ];
    assert_eq!(home.hex().read(&key(ONE)).unwrap().problems, told);
}

#[test]
fn it_says_what_is_missing_for_every_huddle_to_be_recorded() {
    let home = Home::new();
    let says = |settings: &Value| {
        fs::write(home.0.path().join("hex").join("settings.json"), settings.to_string()).unwrap();
        let Readiness { there, records, ends, .. } = home.hex().readiness();
        (there, records, ends)
    };
    let of = |enabled: bool, by_default: &str, slack: Value| json!({ "meetings": { "enabled": enabled, "default_policy": by_default, "providers": slack } });
    let slack = |policy: &str| {
        json!([{ "key": "us.zoom.xos", "label": "Zoom", "policy": "ask" },
               { "key": "com.tinyspeck.slackmacgap", "label": "Slack", "policy": policy }])
    };
    assert_eq!(says(&json!({})), (true, false, false));
    assert_eq!(says(&of(true, "ask", slack("always_record"))), (true, true, false));
    assert_eq!(says(&of(false, "ask", slack("always_record"))), (true, false, false));
    assert_eq!(says(&of(true, "always_record", json!([]))), (true, true, false), "as every other program");
    assert_eq!(says(&of(true, "always_record", slack("ask"))), (true, false, false));
    let stops = json!({ "meetings": { "enabled": false, "stop_when_call_ends": true } });
    assert_eq!(says(&stops), (true, false, true));

    let nowhere = Hex::open(home.0.path().join("nothing"), home.0.path().join("work")).running_as("no-such-thing");
    assert_eq!(nowhere.readiness(), Readiness::default());
    assert_eq!(nowhere.finished(), Ok(vec![]));
}

#[test]
fn it_is_seen_whether_hex_is_open() {
    let home = Home::new();
    let name = format!("hex{}-3", std::process::id());
    let hex = home.hex().running_as(&name);
    assert!(!hex.readiness().open);
    let program = home.program(&name);
    let open = hex.readiness().open;
    let nowhere = Hex::open(home.0.path().join("nothing"), home.0.path().join("work")).running_as(&name);
    let looked_for = nowhere.readiness().open;
    close(program);
    assert!(open);
    assert!(!looked_for, "where it never was, nobody looks for it every few seconds");
    assert!(!hex.readiness().open);
}

#[test]
fn the_others_are_on_the_left_and_the_user_on_the_right() {
    let home = Home::new();
    home.huddle(ONE, START);
    let before = home.everything();
    let sound = home.sound();
    assert!((length(&sound) - 4.0).abs() < 0.1, "{}", length(&sound));
    let loud = |side: usize, tone: f64| loudness_in(side, &sound, tone, 0.2, 3.8);
    assert!(loud(0, 440.0) > 0.25 && loud(1, 880.0) > 0.25, "{} {}", loud(0, 440.0), loud(1, 880.0));
    assert!(loud(0, 880.0) < 0.002 && loud(1, 440.0) < 0.002, "{} {}", loud(0, 880.0), loud(1, 440.0));
    let made = fs::read(&sound).unwrap();
    let place = |name: &[u8]| made.windows(4).position(|four| four == name).unwrap();
    assert!(place(b"moov") < place(b"mdat"), "it can be played from any moment on");
    assert_eq!(home.everything(), before, "what is hex's stays as it is");
    let left: Vec<_> =
        fs::read_dir(home.0.path().join("work")).unwrap().map(|file| file.unwrap().file_name()).collect();
    assert_eq!(left, ["sound.log"], "and the sound is nowhere else");
}

/// hex begins a file when its first sound comes, and nobody else may be in the huddle for a while.
#[test]
fn a_side_that_began_later_is_heard_where_it_was() {
    let side = |first: u64| json!({ "file": "x.wav", "samples": 1, "first_arrival_us": first });
    let after_a_crash = [false, true].into_iter();
    let began = [(5_250_000, 3_250_000, [2.0, 0.0]), (700_900, 3_700_900, [0.0, 3.0])];
    for (crashed, (others, user, begins)) in after_a_crash.flat_map(|crashed| began.map(|began| (crashed, began))) {
        let home = Home::new();
        home.huddle(ONE, START);
        if crashed {
            home.write(ONE, "system.origin", others.to_string());
            home.write(ONE, "microphone.origin", user.to_string());
        } else {
            home.change(ONE, &json!({ "system": side(others), "microphone": side(user) }));
        }
        let whole = 4.0 + f64::max(begins[0], begins[1]);
        assert_eq!(home.hex().read(&key(ONE)).unwrap().length as f64, whole * 1000.0);
        let sound = home.sound();
        assert!((length(&sound) - whole).abs() < 0.1, "{}", length(&sound));
        for (channel, tone) in [(0, 440.0), (1, 880.0)] {
            let from: f64 = begins[channel];
            let loud = |from, to| loudness_in(channel, &sound, tone, from, to);
            assert!(loud(from + 0.1, from + 3.9) > 0.25, "{channel} {from}");
            assert!(from == 0.0 || loud(0.1, from - 0.1) < 0.002, "{channel} {from}");
        }
    }
}

#[test]
fn a_sound_is_taken_whole_whatever_its_head_says() {
    // hex was closed before it wrote how long they are, or a while after it last did.
    for seconds_told in [0, 1] {
        let home = Home::new();
        home.huddle(ONE, START);
        for (side, rate, tone_of) in [("system.wav", 16_000, 440.0), ("microphone.wav", 48_000, 880.0)] {
            let whole = tone(rate, 4, tone_of);
            home.write(ONE, side, [head(rate, rate * seconds_told), whole[44..].to_vec()].concat());
        }
        let sound = home.sound();
        assert!((length(&sound) - 4.0).abs() < 0.1, "{}", length(&sound));
        assert!(loudness_in(0, &sound, 440.0, 2.0, 3.8) > 0.25 && loudness_in(1, &sound, 880.0, 2.0, 3.8) > 0.25);
    }
}

#[test]
fn a_side_that_ends_early_or_is_not_there_is_silent() {
    let home = Home::new();
    home.huddle(ONE, START);
    home.write(ONE, "microphone.wav", tone(48_000, 2, 880.0));
    let sound = home.sound();
    assert!((length(&sound) - 4.0).abs() < 0.1, "{}", length(&sound));
    let own = |from, to| loudness_in(1, &sound, 880.0, from, to);
    assert!(own(0.2, 1.8) > 0.25 && own(2.2, 3.8) < 0.002, "{} {}", own(0.2, 1.8), own(2.2, 3.8));
    for nothing in [Some(head(48_000, 0)), None] {
        let file = home.folder(ONE).join("microphone.wav");
        match nothing {
            Some(head) => fs::write(file, head).unwrap(),
            None => fs::remove_file(file).unwrap(),
        }
        let sound = home.sound();
        assert!(loudness_in(0, &sound, 440.0, 0.2, 3.8) > 0.25 && loudness_in(1, &sound, 880.0, 0.2, 3.8) < 0.002);
    }
}

#[test]
fn a_sound_that_the_app_left_half_made_is_erased() {
    let home = Home::new();
    let left = home.0.path().join("work").join("sound.mp4");
    fs::create_dir_all(left.parent().unwrap()).unwrap();
    fs::write(&left, "somebody's words").unwrap();
    home.hex();
    assert!(!left.exists());
}

#[test]
fn a_key_leads_nowhere_else() {
    let home = Home::new();
    home.huddle(ONE, START);
    for outside in ["", "..", "../meetings/1798036200000-431", "/etc"] {
        assert_eq!(home.hex().read(&key(outside)), Err(StorageError::Missing), "{outside}");
    }
}
