//! The window: where its web views go, which tab is in front, and what is left when it is closed.
//!
//! In a wide window the call's page is beside the sidebar, in a narrow one under the bar of tabs, and the app's own screens
//! have the rest. Every other page, and the call's own on another tab, is beside the window, where nobody sees it. It is
//! moved and never hidden, so the engine keeps it going, and a page that is opened later never covers the screens.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use recorder_core::adapters::driving::desk::Desk;
use recorder_core::domain::settings::Look;
use serde_json::{json, Value};
use tauri::webview::{Color, WebviewBuilder};
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Theme, WebviewUrl, WindowEvent, Wry};

use crate::pages::WebPages;

pub const SCREENS: &str = "ui";
const WINDOW: &str = "main";
const TABS: [&str; 5] = ["home", "call", "library", "agenda", "settings"];

const SIDEBAR: f64 = 236.0;
const TAB_BAR: f64 = 44.0;
const WIDE: f64 = 960.0;
const TITLE_BAR: f64 = 32.0;
/// How far to the left of the window a page nobody should see begins: further than any window is wide.
const OUT_OF_SIGHT: f64 = 10_000.0;
/// How long the last pieces and the transcript may take when the window is closed in the middle of a call.
const LAST_PIECES: Duration = Duration::from_secs(10);
/// How long a Mac takes to bring a window out of full screen. One that is hidden meanwhile leaves a black screen there.
const OUT_OF_FULL_SCREEN: Duration = Duration::from_millis(1500);

/// What the last layout gave the screens. `seq` grows with every layout.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Shape {
    wide: bool,
    pad: f64,
    seq: u64,
    height: f64,
}

/// Where each web view goes, in points: x, y, width, height.
#[derive(Debug, PartialEq)]
struct Layout {
    /// The page in the call's tab. The others are as large.
    call: (f64, f64, f64, f64),
    screens: (f64, f64),
    wide: bool,
    /// The room the screens leave at the top for the title bar drawn over them.
    pad: f64,
}

impl Layout {
    /// Where the page in the call's tab begins, or one that nobody should see.
    fn corner(&self, in_sight: bool) -> (f64, f64) {
        (if in_sight { self.call.0 } else { -OUT_OF_SIGHT }, self.call.1)
    }
}

/// `covered` is what the engine already took off the top of the page for the title bar.
fn layout(width: f64, height: f64, covered: f64, overlay: bool, on_call: bool) -> Option<Layout> {
    let pad = if overlay { (TITLE_BAR - covered).max(0.0) } else { 0.0 };
    let head = covered + pad;
    if width < 1.0 || height <= head + TAB_BAR {
        return None;
    }
    let wide = width >= WIDE;
    let (call, uncovered) = if wide {
        ((SIDEBAR, head, width - SIDEBAR, height - head), (SIDEBAR, height))
    } else {
        ((0.0, head + TAB_BAR, width, height - head - TAB_BAR), (width, head + TAB_BAR))
    };
    Some(Layout { call, screens: if on_call { uncovered } else { (width, height) }, wide, pad })
}

pub struct Shell {
    tab: Mutex<String>,
    shape: Mutex<Shape>,
    covered: Mutex<f64>,
    again: Sender<bool>,
    closing: AtomicBool,
    ending: AtomicBool,
}

impl Shell {
    /// What the screens ask when they open. The layout is redone, which tells them the window's shape once more.
    pub fn state(&self) -> Value {
        let _ = self.again.send(false);
        let shape = *self.shape.lock().expect("the shape's lock");
        let tab = self.tab.lock().expect("the tab's lock").clone();
        json!({ "tab": tab, "wide": shape.wide, "pad": shape.pad, "seq": shape.seq })
    }

    /// The screens say how high they find themselves for the layout `seq`. What is missing is under the title bar.
    pub fn measured(&self, seq: u64, height: f64) {
        let shape = *self.shape.lock().expect("the shape's lock");
        let cover = shape.height - height;
        if seq != shape.seq || !(-0.5..=120.0).contains(&cover) {
            return;
        }
        let was = std::mem::replace(&mut *self.covered.lock().expect("the cover's lock"), cover.max(0.0));
        if (was - cover.max(0.0)).abs() >= 0.5 {
            let _ = self.again.send(false);
        }
    }

    fn lay_out(&self, app: &AppHandle, focus: bool) {
        let Some(screens) = app.get_webview(SCREENS) else { return };
        let window = screens.window();
        let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) else { return };
        let size = size.to_logical::<f64>(scale);
        let pages = app.state::<Arc<WebPages>>();
        let in_call_tab = self.tab.lock().expect("the tab's lock").as_str() == "call";
        // Without a page there, the call's tab is a screen like the others.
        let shown = pages.shown().filter(|_| in_call_tab);
        let views = pages.views();
        let call = views.iter().find(|(id, _)| Some(*id) == shown).map(|(_, view)| view);
        let on_call = call.is_some();
        let overlay = cfg!(target_os = "macos") && !window.is_fullscreen().unwrap_or(false);
        let covered = *self.covered.lock().expect("the cover's lock");
        let Some(to) = layout(size.width, size.height, covered, overlay, on_call) else { return };
        for (id, view) in &views {
            let (left, top) = to.corner(Some(*id) == shown);
            let _ = view.set_position(LogicalPosition::new(left, top));
            let _ = view.set_size(LogicalSize::new(to.call.2, to.call.3));
        }
        let _ = screens.set_position(LogicalPosition::new(0.0, 0.0));
        let _ = screens.set_size(LogicalSize::new(to.screens.0, to.screens.1));
        let seq = {
            let mut shape = self.shape.lock().expect("the shape's lock");
            *shape = Shape { wide: to.wide, pad: to.pad, seq: shape.seq + 1, height: to.screens.1 };
            shape.seq
        };
        tell(app, &json!({ "kind": "shape", "wide": to.wide, "pad": to.pad, "seq": seq }));
        if focus {
            let _ = call.unwrap_or(&screens).set_focus();
        }
    }
}

/// Tells the screens something they did not ask.
pub fn tell(app: &AppHandle, what: &Value) {
    if let Some(screens) = app.get_webview(SCREENS) {
        let _ = screens.eval(format!("window.__shell && window.__shell.on({what})"));
    }
}

/// Brings a tab to the front. `from_app` when the screens do not know it yet.
pub fn set_tab(app: &AppHandle, tab: &str, from_app: bool) {
    if !TABS.contains(&tab) {
        return;
    }
    *app.state::<Shell>().tab.lock().expect("the tab's lock") = tab.to_string();
    lay_out_again(app, true);
    if from_app {
        tell(app, &json!({ "kind": "tab", "tab": tab }));
    }
    app.state::<Arc<Desk>>().look_at_call(tab == "call");
}

/// Puts every web view where it goes now. `focus` gives the keys to whatever is in front.
pub fn lay_out_again(app: &AppHandle, focus: bool) {
    // A page can be asked for before there is a window.
    if let Some(shell) = app.try_state::<Shell>() {
        let _ = shell.again.send(focus);
    }
}

/// Puts a web view in the window without anybody seeing it. The next layout gives it its size.
pub fn add_out_of_sight(app: &AppHandle, view: WebviewBuilder<Wry>) -> tauri::Result<()> {
    let window = app.get_window(WINDOW).ok_or(tauri::Error::WindowNotFound)?;
    let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
    let beside = LogicalPosition::new(-OUT_OF_SIGHT, 0.0);
    window.add_child(view, beside, LogicalSize::new(size.width, size.height))?;
    lay_out_again(app, false);
    Ok(())
}

/// The sidebar's colour, `--rail` in `ui/style.css`. The window's ground is seen in the strip under the title bar, above
/// the call.
fn ground(theme: Theme) -> Color {
    match theme {
        Theme::Dark => Color(29, 24, 59, 255),
        _ => Color(224, 223, 255, 255),
    }
}

/// Makes the window light or dark, and with it what its pages are told: as the user chose, or as the computer is.
pub fn dress(app: &AppHandle, look: Look) {
    let Some(window) = app.get_window(WINDOW) else { return };
    let _ = window.set_theme(match look {
        Look::System => None,
        Look::Light => Some(Theme::Light),
        Look::Dark => Some(Theme::Dark),
    });
    if let Ok(theme) = window.theme() {
        let _ = window.set_background_color(Some(ground(theme)));
    }
}

/// Opens the window. Out of sight, everything in it is there, and it comes when somebody clicks on the app.
pub fn open(app: &AppHandle, in_sight: bool) -> tauri::Result<()> {
    let (again, asked) = channel::<bool>();
    app.manage(Shell {
        tab: Mutex::new("home".into()),
        shape: Mutex::default(),
        covered: Mutex::new(0.0),
        again: again.clone(),
        closing: AtomicBool::new(false),
        ending: AtomicBool::new(false),
    });
    let window = tauri::window::WindowBuilder::new(app, WINDOW)
        .title("Kikimimi")
        .inner_size(1180.0, 780.0)
        .min_inner_size(380.0, 320.0)
        .visible(in_sight)
        .focused(in_sight)
        .background_color(ground(Theme::Light));
    #[cfg(target_os = "macos")]
    let window = window.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    let window = window.build()?;
    dress(app, app.state::<Arc<Desk>>().look());
    let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
    let screens = format!("index.html?lang={}", app.state::<Arc<Desk>>().language().tag());
    let screens = WebviewBuilder::new(SCREENS, WebviewUrl::App(screens.into())).focused(in_sight);
    window.add_child(screens, LogicalPosition::new(0.0, 0.0), LogicalSize::new(size.width, size.height))?;

    // Off the main thread, where the window's events arrive, and once for a burst of them.
    let for_layout = app.clone();
    thread::spawn(move || {
        while let Ok(mut focus) = asked.recv() {
            while let Ok(more) = asked.try_recv() {
                focus |= more;
            }
            for_layout.state::<Shell>().lay_out(&for_layout, focus);
        }
    });
    let _ = again.send(in_sight);
    let (for_events, dressed) = (app.clone(), window.clone());
    window.on_window_event(move |event| match event {
        // The computer went from light to dark, or back.
        WindowEvent::ThemeChanged(theme) => {
            let _ = dressed.set_background_color(Some(ground(*theme)));
        }
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            let _ = again.send(false);
        }
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            close(&for_events);
        }
        _ => {}
    });
    Ok(())
}

/// What the window's own button does. The call ends with it: nobody is left in one that they do not see. The app goes on
/// when it still has something to do.
fn close(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        let desk = app.state::<Arc<Desk>>();
        if !desk.waits_for_huddles() {
            return quit(&app);
        }
        // A second click would hide the window while it is still on its way out of full screen.
        let shell = app.state::<Shell>();
        if shell.closing.swap(true, Ordering::SeqCst) {
            return;
        }
        desk.leave_call(LAST_PIECES);
        hide(&app);
        shell.closing.store(false, Ordering::SeqCst);
    });
}

fn hide(app: &AppHandle) {
    let Some(window) = app.get_window(WINDOW) else { return };
    if window.is_fullscreen().unwrap_or(false) {
        let _ = window.set_fullscreen(false);
        thread::sleep(OUT_OF_FULL_SCREEN);
    }
    tell(app, &json!({ "kind": "hidden" }));
    let _ = window.hide();
}

/// Whether the window is there to be seen, or `None` before there is one. Bringing it back then would lay it over the one
/// that somebody signs in with.
pub fn is_in_sight(app: &AppHandle) -> Option<bool> {
    let of = |window: tauri::Window| Ok::<_, tauri::Error>(window.is_visible()? && !window.is_minimized()?);
    app.get_window(WINDOW).map(|window| of(window).unwrap_or(false))
}

/// Brings the window back, wherever it is.
pub fn show(app: &AppHandle) {
    let Some(window) = app.get_window(WINDOW) else { return };
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
}

/// Ends the app, after what is being recorded is whole on the disk.
pub fn quit(app: &AppHandle) {
    if app.state::<Shell>().ending.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    thread::spawn(move || {
        app.state::<Arc<Desk>>().close(LAST_PIECES);
        app.exit(0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_window_has_the_call_beside_the_sidebar() {
        let to = layout(1180.0, 780.0, 0.0, true, true).unwrap();
        assert_eq!(to.call, (236.0, 32.0, 944.0, 748.0));
        assert_eq!((to.screens, to.wide, to.pad), ((236.0, 780.0), true, 32.0));
    }

    #[test]
    fn a_narrow_window_has_the_call_under_the_tabs() {
        let to = layout(700.0, 780.0, 32.0, true, true).unwrap();
        assert_eq!(to.call, (0.0, 76.0, 700.0, 704.0));
        assert_eq!((to.screens, to.wide, to.pad), ((700.0, 76.0), false, 0.0));
    }

    #[test]
    fn another_tab_has_the_whole_window_and_the_call_keeps_its_size() {
        let (on, off) = (layout(1180.0, 780.0, 0.0, false, true), layout(1180.0, 780.0, 0.0, false, false));
        assert_eq!(on.unwrap().call, off.as_ref().unwrap().call);
        assert_eq!(off.unwrap().screens, (1180.0, 780.0));
    }

    #[test]
    fn a_page_nobody_should_see_is_past_the_windows_edge() {
        for width in [380.0, 1180.0, 5120.0] {
            let to = layout(width, 780.0, 0.0, true, true).unwrap();
            assert_eq!(to.corner(true), (to.call.0, to.call.1));
            assert!(to.corner(false).0 + to.call.2 < 0.0, "{to:?}");
        }
    }

    #[test]
    fn a_window_with_no_room_is_left_as_it_is() {
        assert_eq!(layout(0.0, 780.0, 0.0, true, true), None);
        assert_eq!(layout(700.0, 70.0, 0.0, true, true), None);
    }
}
