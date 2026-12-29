use std::path::Path;
use std::sync::Arc;

use recorder_core::adapters::driven::account_pages::MemoryPages;
use recorder_core::adapters::driven::account_store::FileAccounts;
use recorder_core::adapters::driven::backup::folder::FolderBackup;
use recorder_core::adapters::driven::catalog::sqlite::SqliteCatalog;
use recorder_core::adapters::driven::clock::SystemClock;
use recorder_core::adapters::driven::downloads::FolderDownloads;
use recorder_core::adapters::driven::idle_time::MemoryIdle;
use recorder_core::adapters::driven::media_finisher::command::CommandFinisher;
use recorder_core::adapters::driven::messenger::discord::Discord;
use recorder_core::adapters::driven::messenger::slack::Slack;
use recorder_core::adapters::driven::outbox_store::FileOutbox;
use recorder_core::adapters::driven::recording_store::folder::FolderRecordingStore;
use recorder_core::adapters::driven::schedule::memory::MemorySchedule;
use recorder_core::adapters::driven::settings_store::FileSettings;
use recorder_core::adapters::driven::transcriber::parakeet::{self, Parakeet};
use recorder_core::adapters::driven::video_maker::ffmpeg::FfmpegVideoMaker;
use recorder_core::adapters::driving::cli;
use recorder_core::adapters::driving::desk::{Desk, DeskPorts};
use recorder_core::adapters::driving::feed::{self, StandIns};
use recorder_core::domain::language::{spoken, Language};
use recorder_core::domain::update::{Scene, Sight};
use recorder_core::ports::driven::transcriber::Transcriber;
use serde_json::json;

/// Where a service is, for a run that has a stand-in for it. ⚠️ Only here: the app has no such door.
fn elsewhere(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn desk(folder: &Path, stand_ins: &StandIns) -> Result<Arc<Desk>, String> {
    let recordings = folder.to_path_buf();
    // The real one, for a run that says where its model is.
    let parakeet: Arc<dyn Transcriber> = match elsewhere("SPEECH") {
        Some(home) => Arc::new(Parakeet::new(folder, home)),
        None => stand_ins.parakeet.clone(),
    };
    Desk::open(DeskPorts {
        store: Arc::new(FolderRecordingStore::open(folder).map_err(|e| e.to_string())?),
        catalog: Arc::new(SqliteCatalog::open(&folder.join("catalog.db")).map_err(|e| e.to_string())?),
        feed: Arc::new(feed::PrintedFeed),
        clock: Arc::new(SystemClock),
        finisher: Arc::new(CommandFinisher::new(folder)),
        schedule: Arc::new(MemorySchedule::default()),
        accounts: Arc::new(FileAccounts(folder.join("accounts.json"))),
        pages: Arc::new(MemoryPages::default()),
        settings: Arc::new(FileSettings(folder.join("settings.json"))),
        outbox: Arc::new(FileOutbox(folder.join("sending.json"))),
        maker: Arc::new(FfmpegVideoMaker::new(folder, folder.join("sending"))),
        downloads: Arc::new(FolderDownloads::new(folder.join("downloads"))),
        huddles: stand_ins.slack.clone(),
        apple: stand_ins.apple.clone(),
        parakeet,
        language: Language::first_of(elsewhere("LANG").as_deref()),
        spoken: spoken(elsewhere("LANG").as_deref()),
        discord: Arc::new(elsewhere("DISCORD_API").map_or_else(Discord::default, Discord::at)),
        slack: Arc::new(elsewhere("SLACK_API").map_or_else(Slack::default, Slack::at)),
        updates: stand_ins.updates.clone(),
        idle: Arc::new(MemoryIdle::default()),
        scene: Arc::new(|| Scene { sight: Sight::InFront, ..Scene::default() }),
        quit: Arc::new(|| feed::print(&json!({ "quit": null }))),
        backup_into: Box::new(move |target| Box::new(FolderBackup::new(&recordings, target))),
        show: Box::new(|address| feed::print(&json!({ "show": address }))),
        tell: Arc::new(|notice| feed::print(&json!({ "notice": notice }))),
        recordings: folder.to_path_buf(),
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match &args[..] {
        [command, folder] if command == parakeet::COMMAND => parakeet::serve(Path::new(folder)),
        [command, folder] if command == "record" => {
            let stand_ins = StandIns::default();
            desk(Path::new(folder), &stand_ins).and_then(|desk| feed::run(desk, &stand_ins, std::io::stdin().lock()))
        }
        _ => cli::run(&args).map(|text| print!("{text}")),
    };
    if let Err(why) = done {
        eprintln!("{why}");
        std::process::exit(2);
    }
}
