//! The menu bar.

use std::sync::Arc;
use std::thread;

use recorder_core::adapters::driving::desk::Desk;
use recorder_core::domain::language::Language;
use serde_json::{json, Value};
use tauri::menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{AppHandle, Manager};

use crate::shell;

/// Puts the bar there, in place of the one there was.
pub fn set(app: &AppHandle, language: Language) -> tauri::Result<()> {
    let say = |english: &'static str, portuguese: &'static str| match language {
        Language::English => english,
        Language::Portuguese => portuguese,
    };
    let item = |id: &str, text: &str, keys: &str| MenuItemBuilder::with_id(id, text).accelerator(keys).build(app);
    // Quit is an item of ours: the system's own ends the app at once, in the middle of a recording.
    let quit = item("quit", say("Quit Kikimimi", "Encerrar o Kikimimi"), "CmdOrCtrl+Q")?;
    let menu = MenuBuilder::new(app)
        .item(
            &SubmenuBuilder::new(app, "Kikimimi")
                .about_with_text(say("About Kikimimi", "Sobre o Kikimimi"), None)
                .separator()
                .item(&item("tab-settings", say("Settings…", "Ajustes…"), "CmdOrCtrl+,")?)
                .separator()
                .hide_with_text(say("Hide Kikimimi", "Ocultar o Kikimimi"))
                .hide_others_with_text(say("Hide Others", "Ocultar os outros"))
                .show_all_with_text(say("Show All", "Mostrar tudo"))
                .separator()
                .item(&quit)
                .build()?,
        )
        .item(
            // Without it, copy and paste have no keys in the web views.
            &SubmenuBuilder::new(app, say("Edit", "Editar"))
                .undo_with_text(say("Undo", "Desfazer"))
                .redo_with_text(say("Redo", "Refazer"))
                .separator()
                .cut_with_text(say("Cut", "Recortar"))
                .copy_with_text(say("Copy", "Copiar"))
                .paste_with_text(say("Paste", "Colar"))
                .select_all_with_text(say("Select All", "Selecionar tudo"))
                .build()?,
        )
        .item(
            &SubmenuBuilder::new(app, say("Tabs", "Abas"))
                .item(&item("tab-home", say("Home", "Início"), "CmdOrCtrl+1")?)
                .item(&item("tab-call", say("Call", "Chamada"), "CmdOrCtrl+2")?)
                .item(&item("tab-library", say("Recordings", "Gravações"), "CmdOrCtrl+3")?)
                .item(&item("tab-agenda", say("Meetings", "Agenda"), "CmdOrCtrl+4")?)
                .build()?,
        )
        .item(
            &SubmenuBuilder::new(app, say("Call", "Chamada"))
                .text("record", say("Record", "Gravar"))
                .text("stop", say("Stop Recording", "Parar de gravar"))
                .separator()
                .text("new-call", say("New Meeting", "Nova reunião"))
                .text("meet-page", say("Open Meet’s Own Page", "Abrir a página do Meet"))
                .build()?,
        )
        .item(
            &SubmenuBuilder::new(app, say("Accounts", "Contas"))
                .text("connect-account", say("Connect a Google Account…", "Conectar uma conta do Google…"))
                .text("read-accounts", say("Look for Meetings Now", "Procurar reuniões agora"))
                .separator()
                .text("accounts", say("Manage Accounts…", "Gerenciar contas…"))
                .build()?,
        )
        .item(
            &SubmenuBuilder::new(app, say("Window", "Janela"))
                .minimize_with_text(say("Minimize", "Minimizar"))
                .fullscreen_with_text(say("Full Screen", "Tela cheia"))
                .build()?,
        )
        .build()?;
    app.set_menu(menu).map(drop)
}

/// Does what the bar says. Once: it is the same for every bar.
pub fn listen(app: &AppHandle) {
    app.on_menu_event(|app, event| {
        let (app, id) = (app.clone(), event.id().0.clone());
        // The bar is there without the window too.
        let go_to = |app: &AppHandle, tab: &str| {
            shell::show(app);
            shell::set_tab(app, tab, true);
        };
        // Off the main thread, where the menu's event arrives.
        thread::spawn(move || match id.as_str() {
            "quit" => shell::quit(&app),
            "record" => {
                // That no call is open is said there.
                shell::show(&app);
                app.state::<Arc<Desk>>().record(true);
            }
            "stop" => app.state::<Arc<Desk>>().record(false),
            // What the screens ask too.
            "new-call" | "meet-page" => {
                let _ = app.state::<Arc<Desk>>().ask(&id, &Value::Null);
                go_to(&app, "call");
            }
            "connect-account" => drop(app.state::<Arc<Desk>>().ask(&id, &Value::Null)),
            "read-accounts" => {
                // So are the meetings that it finds.
                shell::show(&app);
                let _ = app.state::<Arc<Desk>>().ask(&id, &Value::Null);
            }
            "accounts" => {
                go_to(&app, "settings");
                shell::tell(&app, &json!({ "kind": "show_accounts" }));
            }
            other => {
                if let Some(tab) = other.strip_prefix("tab-") {
                    go_to(&app, tab);
                }
            }
        });
    });
}
