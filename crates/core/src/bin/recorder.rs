use std::path::Path;
use std::sync::Arc;

use recorder_core::adapters::driven::catalog::sqlite::SqliteCatalog;
use recorder_core::adapters::driven::clock::SystemClock;
use recorder_core::adapters::driven::recording_store::folder::FolderRecordingStore;
use recorder_core::adapters::driving::{cli, feed};
use recorder_core::application::live::{LivePorts, LiveRecorder};
use recorder_core::domain::settings::Settings;

fn record(folder: &Path) -> Result<(), String> {
    let ports = LivePorts {
        store: Arc::new(FolderRecordingStore::open(folder).map_err(|e| e.to_string())?),
        catalog: Arc::new(SqliteCatalog::open(&folder.join("catalog.db")).map_err(|e| e.to_string())?),
        feed: Arc::new(feed::PrintedFeed),
        clock: Arc::new(SystemClock),
    };
    feed::run(LiveRecorder::new(ports, Settings::default()), std::io::stdin().lock())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match &args[..] {
        [command, folder] if command == "record" => record(Path::new(folder)),
        _ => cli::run(&args).map(|text| print!("{text}")),
    };
    if let Err(why) = done {
        eprintln!("{why}");
        std::process::exit(2);
    }
}
