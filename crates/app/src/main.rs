//! The app: one window with its own screens in one web view and Meet in others, over the recorder's core.
//! This file only builds the parts and joins them.

mod inbox;
mod menu;
mod pages;
mod screens;
mod shell;

use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use recorder_core::adapters::driven::account_store::FileAccounts;
use recorder_core::adapters::driven::backup::folder::FolderBackup;
use recorder_core::adapters::driven::catalog::sqlite::SqliteCatalog;
use recorder_core::adapters::driven::clock::SystemClock;
use recorder_core::adapters::driven::downloads::FolderDownloads;
#[cfg(target_os = "macos")]
use recorder_core::adapters::driven::huddle_feed::mac::MacHuddles;
#[cfg(not(target_os = "macos"))]
use recorder_core::adapters::driven::huddle_feed::memory::MemoryHuddles;
#[cfg(target_os = "macos")]
use recorder_core::adapters::driven::idle_time::MacIdle;
#[cfg(not(target_os = "macos"))]
use recorder_core::adapters::driven::idle_time::MemoryIdle;
use recorder_core::adapters::driven::media_finisher::command::CommandFinisher;
use recorder_core::adapters::driven::messenger::discord::Discord;
use recorder_core::adapters::driven::messenger::slack::Slack;
use recorder_core::adapters::driven::outbox_store::FileOutbox;
use recorder_core::adapters::driven::recording_store::folder::FolderRecordingStore;
use recorder_core::adapters::driven::schedule::google::{Endpoints, GoogleSchedule};
use recorder_core::adapters::driven::settings_store::FileSettings;
use recorder_core::adapters::driven::transcriber::memory::MemoryTranscriber;
use recorder_core::adapters::driven::transcriber::parakeet::{self, Parakeet};
use recorder_core::adapters::driven::updates::github::{GithubUpdates, BEHIND, OUT_OF_SIGHT};
use recorder_core::adapters::driven::video_maker::ffmpeg::FfmpegVideoMaker;
use recorder_core::adapters::driving::desk::{Desk, DeskPorts};
use recorder_core::domain::language::{spoken, Language};
use recorder_core::domain::update::{Scene, Sight};
use recorder_core::ports::driven::huddle_feed::HuddleFeed;
use recorder_core::ports::driven::idle_time::IdleTime;
use recorder_core::ports::driven::transcriber::Obstacle;
use tauri::{AppHandle, Manager};

const AGENDA_EVERY: Duration = Duration::from_secs(5 * 60);
/// A backup folder that was not there may be back.
const BACKUP_EVERY: Duration = Duration::from_secs(10 * 60);

/// Slack's app, on a system where one app can hear another.
#[cfg(target_os = "macos")]
fn slack(data: &Path) -> Arc<dyn HuddleFeed> {
    Arc::new(MacHuddles::new(data.join("slack-windows.txt")))
}

#[cfg(not(target_os = "macos"))]
fn slack(_data: &Path) -> Arc<dyn HuddleFeed> {
    Arc::new(MemoryHuddles::default())
}

/// For how long nobody touched the computer, on a system that tells.
fn idle() -> Arc<dyn IdleTime> {
    #[cfg(target_os = "macos")]
    return Arc::new(MacIdle);
    #[cfg(not(target_os = "macos"))]
    return Arc::new(MemoryIdle::default());
}

fn desk(app: &AppHandle, pages: &Arc<pages::WebPages>, data: &Path, opens: Sight) -> Result<Arc<Desk>, String> {
    let recordings = data.join("recordings");
    let schedule = GoogleSchedule::new(
        data.join("google-client.json"),
        data.join("google-token.json"),
        Endpoints::default(),
        SystemClock,
    );
    let for_backup = recordings.clone();
    let (to_screens, with_a_window, to_end) = (app.clone(), app.clone(), app.clone());
    // The languages the computer's owner reads, the one they chose first before the others.
    let read: Vec<String> = sys_locale::get_locales().collect();
    Desk::open(DeskPorts {
        store: Arc::new(FolderRecordingStore::open(&recordings).map_err(|e| e.to_string())?),
        catalog: Arc::new(SqliteCatalog::open(&data.join("catalog.db")).map_err(|e| e.to_string())?),
        feed: pages.clone(),
        clock: Arc::new(SystemClock),
        finisher: Arc::new(CommandFinisher::new(&recordings)),
        schedule: Arc::new(schedule),
        accounts: Arc::new(FileAccounts(data.join("accounts.json"))),
        pages: pages.clone(),
        settings: Arc::new(FileSettings(data.join("settings.json"))),
        outbox: Arc::new(FileOutbox(data.join("sending.json"))),
        maker: Arc::new(FfmpegVideoMaker::new(&recordings, data.join("sending"))),
        downloads: Arc::new(FolderDownloads::new(app.path().download_dir().map_err(|e| e.to_string())?)),
        huddles: slack(data),
        apple: Arc::new(MemoryTranscriber::that_cannot(Obstacle::System)),
        parakeet: Arc::new(Parakeet::new(&recordings, data.join("speech"))),
        language: Language::first_of(read.iter().map(String::as_str)),
        spoken: spoken(read.iter().map(String::as_str)),
        discord: Arc::new(Discord::default()),
        slack: Arc::new(Slack::default()),
        updates: Arc::new(GithubUpdates::new(data.join("updates"))),
        idle: idle(),
        scene: Arc::new(move || {
            shell::scene(&with_a_window).unwrap_or_else(|| Scene { sight: opens, ..Scene::default() })
        }),
        quit: Arc::new(move || shell::quit(&to_end)),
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

fn start(app: &AppHandle, opens: Sight) -> Result<(), Box<dyn std::error::Error>> {
    let data = app.path().app_data_dir()?;
    std::fs::create_dir_all(&data)?;
    let pages = Arc::new(pages::WebPages::new(app.clone()));
    let desk = desk(app, &pages, &data, opens)?;
    app.asset_protocol_scope().allow_directory(data.join("recordings"), true)?;
    app.manage(pages);
    app.manage(desk.clone());
    app.manage(inbox::Inbox::open(desk.clone()));
    shell::open(app, opens, desk.last_scene().unwrap_or_default())?;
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
    // The app starts itself once more to write down a recording, and that one has no window.
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [command, home] = &args[..] {
        if command == parakeet::COMMAND {
            if let Err(why) = parakeet::serve(Path::new(home)) {
                eprintln!("{why}");
                std::process::exit(2);
            }
            return;
        }
    }
    let is_told = |what: &str| args.iter().any(|arg| arg == what);
    let opens = match () {
        () if is_told(OUT_OF_SIGHT) => Sight::Out,
        () if is_told(BEHIND) => Sight::Behind,
        () => Sight::InFront,
    };
    let app = tauri::Builder::default();
    // Whoever types in another app goes on typing there when this one comes back by itself.
    #[cfg(target_os = "macos")]
    let app = app.on_web_content_process_terminate(pages::lost).activate_ignoring_other_apps(opens == Sight::InFront);
    app.invoke_handler(tauri::generate_handler![
        inbox::feed_event,
        inbox::feed_piece,
        inbox::feed_portrait,
        screens::ui
    ])
    .setup(move |app| start(app.handle(), opens))
    .build(tauri::generate_context!())
    .expect("the app could not start")
    .run(|_app, _event| {
        // A click on the app in the Dock, where it goes on without its window.
        #[cfg(target_os = "macos")]
        if matches!(_event, tauri::RunEvent::Reopen { .. })
            && shell::scene(_app).is_some_and(|scene| scene.sight == Sight::Out)
        {
            shell::show(_app);
        }
    });
}
