use std::path::Path;
use std::sync::Arc;

use recorder_core::adapters::driven::backup::folder::FolderBackup;
use recorder_core::adapters::driven::catalog::sqlite::SqliteCatalog;
use recorder_core::adapters::driven::clock::SystemClock;
use recorder_core::adapters::driven::media_finisher::command::CommandFinisher;
use recorder_core::adapters::driven::recording_store::folder::FolderRecordingStore;
use recorder_core::adapters::driven::schedule::memory::MemorySchedule;
use recorder_core::adapters::driven::settings_store::FileSettings;
use recorder_core::adapters::driving::desk::{Desk, DeskPorts};
use recorder_core::adapters::driving::{cli, feed};
use serde_json::json;

fn desk(folder: &Path) -> Result<Arc<Desk>, String> {
    let recordings = folder.to_path_buf();
    Desk::open(DeskPorts {
        store: Arc::new(FolderRecordingStore::open(folder).map_err(|e| e.to_string())?),
        catalog: Arc::new(SqliteCatalog::open(&folder.join("catalog.db")).map_err(|e| e.to_string())?),
        feed: Arc::new(feed::PrintedFeed),
        clock: Arc::new(SystemClock),
        finisher: Arc::new(CommandFinisher::new(folder)),
        schedule: Arc::new(MemorySchedule::default()),
        settings: Arc::new(FileSettings(folder.join("settings.json"))),
        backup_into: Box::new(move |target| Box::new(FolderBackup::new(&recordings, target))),
        show: Box::new(|address| feed::print(&json!({ "show": address }))),
        tell: Box::new(|notice| feed::print(&json!({ "notice": notice }))),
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
