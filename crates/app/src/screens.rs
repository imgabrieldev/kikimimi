//! What the app's own screens ask: the window's questions are answered here, and the rest by the desk.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use recorder_core::adapters::driving::desk::Desk;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::menu;
use crate::shell::{self, Shell};

/// Opens a page or a folder with the program the user has for it.
pub fn open_outside(what: &str) {
    let program = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" };
    let _ = Command::new(program).arg(what).spawn();
}

/// Shows a file in its folder.
fn show_in_folder(file: &Path) {
    if cfg!(target_os = "macos") {
        let _ = Command::new("/usr/bin/open").arg("-R").arg(file).spawn();
    } else if let Some(folder) = file.parent() {
        open_outside(&folder.to_string_lossy());
    }
}

/// The folders that Google Drive for desktop keeps in step, one for each account.
fn drives(home: &Path) -> Vec<String> {
    let inside = |folder: &Path| -> Vec<_> {
        std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).collect()
    };
    let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut found: Vec<_> = inside(&home.join("Library/CloudStorage"))
        .iter()
        .filter(|account| name(account).starts_with("GoogleDrive-"))
        // "My Drive" in the user's language. Beside it are the shared drives, which are not one person's.
        .flat_map(|account| inside(account))
        .filter(|drive| ["My Drive", "Meu Drive"].contains(&name(drive).as_str()))
        .map(|drive| drive.to_string_lossy().into_owned())
        .collect();
    found.sort();
    found
}

fn answer(app: &AppHandle, what: &str, data: &Value) -> Result<Value, String> {
    let (desk, shell) = (app.state::<Arc<Desk>>(), app.state::<Shell>());
    match what {
        "window" => return Ok(shell.state()),
        "tab" => shell::set_tab(app, data["tab"].as_str().unwrap_or(""), false),
        "showing" => shell.shows(data["id"].as_str()),
        "viewport" => shell.measured(data["seq"].as_u64().unwrap_or(0), data["h"].as_f64().unwrap_or(0.0)),
        "open" | "join" | "new-call" | "meet-page" => {
            desk.ask(what, data).ok_or("nobody answers")??;
            shell::set_tab(app, "call", true);
        }
        "reveal" => {
            let recording = desk.ask("recording", data).ok_or("nobody answers")??;
            open_outside(recording["folder"].as_str().ok_or("that recording has no folder")?);
        }
        "show-download" => {
            let file = Path::new(data["path"].as_str().unwrap_or(""));
            let downloads = app.path().download_dir().map_err(|e| e.to_string())?;
            if file.parent() != Some(downloads.as_path()) || !file.is_file() {
                return Err("it is not in the downloads".into());
            }
            show_in_folder(file);
        }
        "drives" => return Ok(json!(drives(&app.path().home_dir().map_err(|e| e.to_string())?))),
        "save-settings" => {
            let before = desk.language();
            desk.ask(what, data).ok_or("nobody answers")??;
            shell::dress(app, desk.look());
            if desk.language() != before {
                menu::set(app, desk.language()).map_err(|e| e.to_string())?;
            }
        }
        _ => return desk.ask(what, data).unwrap_or_else(|| Err(format!("nobody answers {what}"))),
    }
    Ok(Value::Null)
}

/// Every question of the screens. On a thread of its own, since one may wait for the network or for the user.
#[tauri::command]
pub async fn ui(what: String, data: Value, app: AppHandle) -> Result<Value, String> {
    let asked = tauri::async_runtime::spawn_blocking(move || answer(&app, &what, &data));
    asked.await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_each_accounts_own_drive_and_not_the_shared_ones() {
        let home = std::env::temp_dir().join(format!("recorder-drives-{}", std::process::id()));
        for folder in
            ["GoogleDrive-a/My Drive", "GoogleDrive-a/Shared drives", "GoogleDrive-b/Meu Drive", "Dropbox/My Drive"]
        {
            std::fs::create_dir_all(home.join("Library/CloudStorage").join(folder)).unwrap();
        }
        let found = drives(&home);
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(found.len(), 2);
        assert!(found[0].ends_with("GoogleDrive-a/My Drive") && found[1].ends_with("GoogleDrive-b/Meu Drive"));
        assert_eq!(drives(Path::new("/nowhere")), Vec::<String>::new());
    }
}
