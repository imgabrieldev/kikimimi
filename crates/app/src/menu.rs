//! The menu bar.

use std::sync::Arc;
use std::thread;

use recorder_core::adapters::driving::desk::Desk;
use tauri::menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{AppHandle, Manager};

use crate::{call, shell};

pub fn set(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str, keys: &str| MenuItemBuilder::with_id(id, text).accelerator(keys).build(app);
    // Quit is an item of ours: the system's own ends the app at once, in the middle of a recording.
    let quit = item("quit", "Encerrar o Kikimimi", "CmdOrCtrl+Q")?;
    let menu = MenuBuilder::new(app)
        .item(
            &SubmenuBuilder::new(app, "Kikimimi")
                .about_with_text("Sobre o Kikimimi", None)
                .separator()
                .item(&item("tab-settings", "Ajustes…", "CmdOrCtrl+,")?)
                .separator()
                .hide_with_text("Ocultar o Kikimimi")
                .hide_others_with_text("Ocultar os outros")
                .show_all_with_text("Mostrar tudo")
                .separator()
                .item(&quit)
                .build()?,
        )
        .item(
            // Without it, copy and paste have no keys in the web views.
            &SubmenuBuilder::new(app, "Editar")
                .undo_with_text("Desfazer")
                .redo_with_text("Refazer")
                .separator()
                .cut_with_text("Recortar")
                .copy_with_text("Copiar")
                .paste_with_text("Colar")
                .select_all_with_text("Selecionar tudo")
                .build()?,
        )
        .item(
            &SubmenuBuilder::new(app, "Abas")
                .item(&item("tab-home", "Início", "CmdOrCtrl+1")?)
                .item(&item("tab-call", "Chamada", "CmdOrCtrl+2")?)
                .item(&item("tab-library", "Gravações", "CmdOrCtrl+3")?)
                .item(&item("tab-agenda", "Agenda", "CmdOrCtrl+4")?)
                .build()?,
        )
        .item(
            &SubmenuBuilder::new(app, "Chamada")
                .text("record", "Gravar")
                .text("stop", "Parar de gravar")
                .separator()
                .text("meet", "Voltar ao início do Meet")
                .build()?,
        )
        .item(
            &SubmenuBuilder::new(app, "Janela")
                .minimize_with_text("Minimizar")
                .fullscreen_with_text("Tela cheia")
                .build()?,
        )
        .build()?;
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| {
        let (app, id) = (app.clone(), event.id().0.clone());
        // Off the main thread, where the menu's event arrives.
        thread::spawn(move || match id.as_str() {
            "quit" => shell::quit(&app),
            "record" => app.state::<Arc<Desk>>().record(true),
            "stop" => app.state::<Arc<Desk>>().record(false),
            "meet" => {
                call::go(&app, &call::MEET.parse().expect("Meet's address"));
                shell::set_tab(&app, "call", true);
            }
            other => {
                if let Some(tab) = other.strip_prefix("tab-") {
                    shell::set_tab(&app, tab, true);
                }
            }
        });
    });
    Ok(())
}
