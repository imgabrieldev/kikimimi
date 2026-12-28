use std::path::Path;
use std::sync::Arc;

use recorder_core::adapters::driven::account_pages::MemoryPages;
use recorder_core::adapters::driven::account_store::FileAccounts;
use recorder_core::adapters::driven::backup::folder::FolderBackup;
use recorder_core::adapters::driven::catalog::sqlite::SqliteCatalog;
use recorder_core::adapters::driven::clock::SystemClock;
use recorder_core::adapters::driven::downloads::FolderDownloads;
use recorder_core::adapters::driven::huddle_log::FileHuddleLog;
use recorder_core::adapters::driven::huddle_recorder::hex::Hex;
use recorder_core::adapters::driven::media_finisher::command::CommandFinisher;
use recorder_core::adapters::driven::messenger::discord::Discord;
use recorder_core::adapters::driven::messenger::slack::Slack;
use recorder_core::adapters::driven::outbox_store::FileOutbox;
use recorder_core::adapters::driven::recording_store::folder::FolderRecordingStore;
use recorder_core::adapters::driven::schedule::memory::MemorySchedule;
use recorder_core::adapters::driven::settings_store::FileSettings;
use recorder_core::adapters::driven::video_maker::ffmpeg::FfmpegVideoMaker;
use recorder_core::adapters::driving::desk::{Desk, DeskPorts};
use recorder_core::adapters::driving::{cli, feed};
use recorder_core::domain::language::{spoken, Language};
use serde_json::json;

/// Where a service is, for a run that has a stand-in for it. ⚠️ Only here: the app has no such door.
fn elsewhere(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn desk(folder: &Path) -> Result<Arc<Desk>, String> {
    let recordings = folder.to_path_buf();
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
        huddles: Arc::new(Hex::open(folder.join("hex"), folder.join("huddles"))),
        huddle_log: Arc::new(FileHuddleLog(folder.join("huddles.json"))),
        language: Language::first_of(elsewhere("LANG").as_deref()),
        spoken: spoken(elsewhere("LANG").as_deref()),
        discord: Arc::new(elsewhere("DISCORD_API").map_or_else(Discord::default, Discord::at)),
        slack: Arc::new(elsewhere("SLACK_API").map_or_else(Slack::default, Slack::at)),
        backup_into: Box::new(move |target| Box::new(FolderBackup::new(&recordings, target))),
        show: Box::new(|address| feed::print(&json!({ "show": address }))),
        tell: Arc::new(|notice| feed::print(&json!({ "notice": notice }))),
        recordings: folder.to_path_buf(),
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match &args[..] {
        [command, folder] if command == "record" => {
            desk(Path::new(folder)).and_then(|desk| feed::run(desk, std::io::stdin().lock()))
        }
        _ => cli::run(&args).map(|text| print!("{text}")),
    };
    if let Err(why) = done {
        eprintln!("{why}");
        std::process::exit(2);
    }
}
