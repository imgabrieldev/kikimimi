//! The app: one window with Meet in one web view and the screens in another, over the recorder's core.
//! This file only builds the parts and joins them.

mod call;
mod menu;
mod screens;
mod shell;

use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use recorder_core::adapters::driven::backup::folder::FolderBackup;
use recorder_core::adapters::driven::catalog::sqlite::SqliteCatalog;
use recorder_core::adapters::driven::clock::SystemClock;
use recorder_core::adapters::driven::downloads::FolderDownloads;
use recorder_core::adapters::driven::media_finisher::command::CommandFinisher;
use recorder_core::adapters::driven::messenger::discord::Discord;
use recorder_core::adapters::driven::messenger::slack::Slack;
use recorder_core::adapters::driven::outbox_store::FileOutbox;
use recorder_core::adapters::driven::recording_store::folder::FolderRecordingStore;
use recorder_core::adapters::driven::schedule::google::{Endpoints, GoogleSchedule};
use recorder_core::adapters::driven::settings_store::FileSettings;
use recorder_core::adapters::driven::video_maker::ffmpeg::FfmpegVideoMaker;
use recorder_core::adapters::driving::desk::{Desk, DeskPorts};
use recorder_core::domain::language::{spoken, Language};
use tauri::{AppHandle, Manager};

const AGENDA_EVERY: Duration = Duration::from_secs(5 * 60);
/// A backup folder that was not there may be back.
const BACKUP_EVERY: Duration = Duration::from_secs(10 * 60);

fn desk(app: &AppHandle, data: &Path) -> Result<Arc<Desk>, String> {
    let recordings = data.join("recordings");
    let schedule = GoogleSchedule::new(
        data.join("google-client.json"),
        data.join("google-token.json"),
        Endpoints::default(),
        SystemClock,
    );
    let for_backup = recordings.clone();
    let to_screens = app.clone();
    // The languages the computer's owner reads, the one they chose first before the others.
    let read: Vec<String> = sys_locale::get_locales().collect();
    Desk::open(DeskPorts {
        store: Arc::new(FolderRecordingStore::open(&recordings).map_err(|e| e.to_string())?),
        catalog: Arc::new(SqliteCatalog::open(&data.join("catalog.db")).map_err(|e| e.to_string())?),
        feed: Arc::new(call::PageFeed(app.clone())),
        clock: Arc::new(SystemClock),
        finisher: Arc::new(CommandFinisher::new(&recordings)),
        schedule: Arc::new(schedule),
        settings: Arc::new(FileSettings(data.join("settings.json"))),
        outbox: Arc::new(FileOutbox(data.join("sending.json"))),
        maker: Arc::new(FfmpegVideoMaker::new(&recordings, data.join("sending"))),
        downloads: Arc::new(FolderDownloads::new(app.path().download_dir().map_err(|e| e.to_string())?)),
        language: Language::first_of(read.iter().map(String::as_str)),
        spoken: spoken(read.iter().map(String::as_str)),
        discord: Arc::new(Discord::default()),
        slack: Arc::new(Slack::default()),
        backup_into: Box::new(move |target| Box::new(FolderBackup::new(&for_backup, target))),
        show: Box::new(screens::open_outside),
        tell: Arc::new(move |notice| shell::tell(&to_screens, &notice)),
        recordings,
    })
}

fn every(wait: Duration, act: impl Fn() + Send + 'static) {
    thread::spawn(move || loop {
        act();
        thread::sleep(wait);
    });
}

fn start(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let data = app.path().app_data_dir()?;
    std::fs::create_dir_all(&data)?;
    let desk = desk(app, &data)?;
    app.asset_protocol_scope().allow_directory(data.join("recordings"), true)?;
    app.manage(desk.clone());
    app.manage(call::Inbox::open(desk.clone()));
    shell::open(app)?;
    menu::set(app, desk.language())?;
    menu::listen(app);
    let (ticking, reading, copying) = (desk.clone(), desk.clone(), desk);
    every(Duration::from_secs(1), move || ticking.tick());
    // A calendar that is not connected or does not answer is said on the screen that shows it.
    every(AGENDA_EVERY, move || drop(reading.read_agenda()));
    every(BACKUP_EVERY, move || copying.complete_all());
    Ok(())
}

fn main() {
    let app = tauri::Builder::default();
    // The engine ended the page's process, for want of memory for one. The recording is closed or goes on in a new
    // generation of files, as after a reload.
    #[cfg(target_os = "macos")]
    let app = app.on_web_content_process_terminate(|webview| {
        if webview.label() == call::LABEL {
            call::lost(webview);
        }
        let _ = webview.reload();
    });
    app.invoke_handler(tauri::generate_handler![call::feed_event, call::feed_piece, screens::ui])
        .setup(|app| start(app.handle()))
        .run(tauri::generate_context!())
        .expect("the app could not start");
}
