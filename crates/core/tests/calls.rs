//! A call of Meet that is written down out of its sound after it, in a folder as the user has it: what they read there,
//! and what the others get.

use std::fs::read_to_string;

use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::messenger::memory::MemoryMessenger;
use recorder_core::adapters::driven::recording_store::folder::FolderRecordingStore;
use recorder_core::adapters::driven::transcriber::memory::MemoryTranscriber;
use recorder_core::adapters::driven::video_maker::memory::MemoryVideoMaker;
use recorder_core::application::film::{film, FilmPorts};
use recorder_core::application::library::copied;
use recorder_core::application::send::{send, Errand, SendPorts};
use recorder_core::application::write_down::{write_down, Wishes, WritePorts};
use recorder_core::domain::caption::{CaptionChange, CaptionRow};
use recorder_core::domain::feed::FeedEvent;
use recorder_core::domain::language::Language::Portuguese;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::{Channel, ChannelId, Progress, Secret, Service};
use recorder_core::domain::recording::{Recording, RecordingId, RecordingState};
use recorder_core::domain::speech::{Engine, Speech, Word};
use recorder_core::domain::video::Stretch;
use recorder_core::ports::driven::catalog::Catalog;
use recorder_core::ports::driven::recording_store::RecordingStore;

/// 2026-12-23, 11:30 of the user's day.
const T0: i64 = 1_798_036_200_000;
const MINUTE: i64 = 60_000;
/// How long after it began a word is in Meet's captions.
const LATE: i64 = 1_200;

/// Words of 300 ms, one right after the other.
fn said(from: i64, text: &str) -> Vec<Word> {
    let word = |(i, text): (usize, &str)| {
        let start = from + i as i64 * 300;
        Word { start, end: start + 300, text: text.into() }
    };
    text.split(' ').enumerate().map(word).collect()
}

/// A caption for what was said from this moment on, which grows by one word at a time.
fn caption(speaker: &str, from: i64, text: &str) -> Vec<FeedEvent> {
    let words: Vec<&str> = text.split(' ').collect();
    let row = |(i, word): (usize, &Word)| {
        let rows = vec![CaptionRow { row: from as u64, speaker: speaker.into(), text: words[..=i].join(" ") }];
        FeedEvent::Captions(CaptionChange { t: T0 + word.start + LATE, rows, gone: Vec::new() })
    };
    said(from, text).iter().enumerate().map(row).collect()
}

/// Everything that was said in the call. The user mutes themselves at about 20 s, and is back at about 40 s.
fn speech() -> Speech {
    Speech {
        others: [
            said(1_000, "Bom dia, pessoal."),
            said(8_000, "Hoje a gente fecha o painel novo."),
            said(11_000, "Eu já revisei os alertas de ontem."),
        ]
        .concat(),
        user: [
            said(4_000, "Bom dia, Ana."),
            said(25_000, "Que reunião comprida."),
            said(45_000, "Eu aviso o cliente."),
        ]
        .concat(),
    }
}

struct Bench {
    folder: tempfile::TempDir,
    store: FolderRecordingStore,
    catalog: MemoryCatalog,
    clock: ManualClock,
    maker: MemoryVideoMaker,
    messenger: MemoryMessenger,
    id: RecordingId,
}

fn channel() -> Channel {
    Channel {
        id: ChannelId("daily".into()),
        service: Service::Discord,
        name: "daily".into(),
        team: String::new(),
        private: false,
        place: "daily".into(),
        key: Secret::new("the key"),
        limit: 20 * 1024 * 1024,
    }
}

/// A call that is over, with what Meet told of it. Meet writes nothing of who is muted.
fn bench() -> Bench {
    let folder = tempfile::tempdir().unwrap();
    let store = FolderRecordingStore::open(folder.path()).unwrap();
    let mut call = Recording::begin(MeetingCode::parse("abc-defg-hij").unwrap(), "Daily".into(), T0);
    (call.state, call.duration, call.seekable) = (RecordingState::Finished, MINUTE, true);
    call.words_due = true;
    store.create(&call).unwrap();
    let button = [(400, false), (20_000, true), (40_000, false)];
    let button = button.map(|(at, muted)| FeedEvent::Microphone { t: T0 + at, muted: Some(muted) });
    let mut events = [
        caption("Ana Lima", 1_000, "Bom dia pessoal"),
        caption("Você", 4_000, "Bom dia Ana"),
        caption("Ana Lima", 8_000, "Hoje a gente fecha o papel no ovo"),
        caption("Bia Costa", 11_000, "Eu já revisei os alertas de ontem"),
        caption("Você", 45_000, "Eu aviso cliente"),
        button.to_vec(),
    ]
    .concat();
    events.sort_by_key(FeedEvent::t);
    events.iter().for_each(|event| store.append_event(&call.id, event).unwrap());
    Bench {
        folder,
        store,
        catalog: MemoryCatalog::default(),
        clock: ManualClock::at(T0 + 10 * MINUTE),
        maker: MemoryVideoMaker::default(),
        messenger: MemoryMessenger::with("a webhook", vec![channel()]),
        id: call.id,
    }
}

impl Bench {
    fn written_down(self, speech: Speech) -> Self {
        let transcriber = MemoryTranscriber::hearing(speech);
        let (store, catalog, clock) = (&self.store, &self.catalog, &self.clock);
        let ports = WritePorts { store, catalog, clock, transcribers: &[(Engine::Apple, &transcriber)] };
        let wishes = Wishes { spoken: "pt-BR", own_name: "Davi Melo", language: Portuguese };
        write_down(&ports, &self.id, &wishes, &|_| true).unwrap();
        self
    }

    fn told(&self) -> Vec<String> {
        let transcript = self.store.transcript(&self.id).unwrap();
        transcript.lines.into_iter().map(|line| format!("{}: {}", line.speaker, line.text)).collect()
    }

    fn text_in_its_folder(&self) -> String {
        read_to_string(self.folder.path().join(self.id.as_str()).join("transcript.md")).unwrap()
    }

    /// The text that goes to the channel with the video.
    fn sent(&self) -> String {
        let (store, clock) = (&self.store, &self.clock);
        let ports = SendPorts { store, clock, maker: &self.maker, messenger: &self.messenger };
        let errand = Errand {
            id: &self.id,
            channel: &channel(),
            transcript: true,
            own_name: "Davi Melo",
            language: Portuguese,
            progress: Progress::default(),
        };
        send(&ports, &errand, &|_| true).unwrap();
        let posted = self.messenger.posted.lock().unwrap();
        let (_, text) = posted[0].files.iter().find(|(name, _)| name.ends_with(".md")).unwrap();
        String::from_utf8(text.clone()).unwrap()
    }

    /// When the user can be heard in the video that was made last, and when it shows them speaking.
    fn of_the_user_in_the_video(&self) -> [Vec<Stretch>; 2] {
        let made = &self.maker.made.lock().unwrap()[&self.id];
        let user = made.faces.iter().find(|face| face.is_user).unwrap();
        [made.own_voice.clone(), user.speaks.clone()]
    }
}

#[test]
fn it_has_the_words_of_its_sound_and_the_names_of_its_captions() {
    let b = bench().written_down(speech());
    assert_eq!(
        b.told(),
        [
            "Ana Lima: Bom dia, pessoal.",
            "Davi Melo: Bom dia, Ana.",
            "Ana Lima: Hoje a gente fecha o painel novo.",
            "Bia Costa: Eu já revisei os alertas de ontem.",
            "Davi Melo: Que reunião comprida.",
            "Davi Melo: Eu aviso o cliente.",
        ]
    );
    let text = b.text_in_its_folder();
    assert!(text.contains("**Bia Costa** [00:00:11]\nEu já revisei os alertas de ontem.\n"), "{text}");
    assert!(text.contains("Hoje a gente fecha o painel novo.") && text.contains("Que reunião comprida."), "{text}");
    let recording = b.store.load(&b.id).unwrap();
    assert_eq!((recording.words_due, recording.problems.len()), (false, 0), "Meet's button said when they were muted");
    assert_eq!([b.catalog.search("painel").unwrap().len(), b.catalog.search("papel").unwrap().len()], [1, 0]);
}

#[test]
fn what_the_user_said_while_muted_leaves_the_computer_in_nothing() {
    let b = bench().written_down(speech());
    let of_the_user =
        |text: &str| ["Bom dia, Ana.", "Que reunião comprida.", "Eu aviso o cliente."].map(|line| text.contains(line));
    let pasted = copied(&b.store, &b.clock, &b.id, "Davi Melo", Portuguese).unwrap();
    assert_eq!(of_the_user(&pasted), [true, false, true], "{pasted}");
    let sent = b.sent();
    assert_eq!(of_the_user(&sent), [true, false, true], "{sent}");
    let voice = [Stretch { from: 0, to: 18_500 }, Stretch { from: 39_200, to: MINUTE }];
    let speaks = [Stretch { from: 4_000, to: 4_900 }, Stretch { from: 45_000, to: 46_200 }];
    assert_eq!(b.of_the_user_in_the_video(), [voice.to_vec(), speaks.to_vec()]);
    let ports = FilmPorts { store: &b.store, clock: &b.clock, maker: &b.maker };
    b.maker.made.lock().unwrap().clear();
    film(&ports, &b.id, "Davi Melo", Portuguese, &|_| true).unwrap();
    assert_eq!(b.of_the_user_in_the_video(), [voice.to_vec(), speaks.to_vec()], "nor is it in the one they keep");
    assert_eq!(of_the_user(&b.text_in_its_folder()), [true; 3], "and here it is whole");
}

#[test]
fn it_keeps_its_captions_when_nothing_is_heard_in_it() {
    let b = bench().written_down(Speech::default());
    let captions = [
        "Ana Lima: Bom dia pessoal",
        "Davi Melo: Bom dia Ana",
        "Ana Lima: Hoje a gente fecha o papel no ovo",
        "Bia Costa: Eu já revisei os alertas de ontem",
        "Davi Melo: Eu aviso cliente",
    ];
    assert_eq!(b.told(), captions);
    assert!(b.sent().contains("Eu aviso cliente"), "what Meet wrote down they all heard");
}
