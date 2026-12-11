use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::model::{Model, Route};

/// The popover's width; its height follows the content (`fit`).
const POPOVER_WIDTH: f64 = 330.0;
/// Space between the popover and the taskbar or the screen edge, in logical px.
const MARGIN: f64 = 10.0;

/// Where the tray icon was last clicked, in physical px: the popover opens next to it.
static TRAY_RECT: Mutex<Option<(i32, i32, u32, u32)>> = Mutex::new(None);
/// A click on the tray icon first takes the focus from the popover, which
/// hides it: that click must not show it again right away.
static HIDDEN_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// When the popover was last shown. A focus lost right after it is not the
/// person clicking away: Windows handing the focus back to whoever had it
/// (Explorer after a click on the desktop shortcut, the login's own windows)
/// would hide it at once, a flicker with nothing to see.
static SHOWN_AT: Mutex<Option<Instant>> = Mutex::new(None);
const BLUR_GRACE: Duration = Duration::from_millis(700);
/// Show it in the middle of the screen, not at the tray: there is no heart to show it next to.
static CENTER: Mutex<bool> = Mutex::new(false);

fn popover(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(window) = app.get_webview_window("popover") {
        return Some(window);
    }
    let window = WebviewWindowBuilder::new(app, "popover", WebviewUrl::App("popover.html".into()))
        .title("Love Around")
        .additional_browser_args(BROWSER_ARGS)
        .inner_size(POPOVER_WIDTH, 420.0)
        .decorations(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .shadow(true)
        .visible(false)
        .build()
        .inspect_err(|e| alog!("popover: could not be made: {e}"))
        .ok()?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            let shown = SHOWN_AT.lock().unwrap().map(|at| at.elapsed());
            if shown.is_some_and(|since| since < BLUR_GRACE) {
                alog!("popover: lost the focus {} ms after showing, kept", shown.unwrap_or_default().as_millis());
                return;
            }
            hide_popover(&handle);
        }
    });
    Some(window)
}

pub fn toggle_popover(app: &AppHandle, rect: Option<(i32, i32, u32, u32)>) {
    let visible = app.get_webview_window("popover").is_some_and(|w| w.is_visible().unwrap_or(false));
    if visible {
        hide_popover(app);
        return;
    }
    if HIDDEN_AT.lock().unwrap().is_some_and(|at| at.elapsed() < Duration::from_millis(300)) {
        return;
    }
    show_popover(app, rect);
}

/// False when it could not be shown.
pub fn show_popover(app: &AppHandle, rect: Option<(i32, i32, u32, u32)>) -> bool {
    if rect.is_some() {
        *TRAY_RECT.lock().unwrap() = rect;
        *CENTER.lock().unwrap() = false;
    }
    if let Some(model) = app.try_state::<Arc<Model>>() {
        model.read_launch_at_login();
    }
    let Some(window) = popover(app) else { return false };
    place(&window);
    *SHOWN_AT.lock().unwrap() = Some(Instant::now());
    let shown = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
    match &shown {
        Ok(()) => alog!("popover: shown"),
        Err(e) => alog!("popover: show failed: {e}"),
    }
    shown.is_ok() && window.is_visible().unwrap_or(false)
}

/// A launch by hand while the app runs (the desktop shortcut, the Start
/// menu): the person wants to see it. If the heart is gone it is made again,
/// and the popover then opens in the middle of the screen; if the popover
/// can't be shown it is made anew once.
pub fn show_anyway(app: &AppHandle) {
    let remade = crate::tray::ensure(app, "second launch");
    if remade {
        *CENTER.lock().unwrap() = true;
    }
    if show_popover(app, None) {
        alog!("popover: shown for the second launch{}", if remade { ", centered" } else { "" });
        return;
    }
    alog!("popover: not shown for the second launch, making it again");
    if let Some(window) = app.get_webview_window("popover") {
        let _ = window.destroy();
    }
    *CENTER.lock().unwrap() = true;
    let shown = show_popover(app, None);
    alog!("popover: {}", if shown { "shown, centered" } else { "still not shown" });
}

/// Each opening starts on the people. Except a half-filled new contact: its
/// link is often being copied elsewhere.
pub fn hide_popover(app: &AppHandle) {
    let Some(window) = app.get_webview_window("popover") else { return };
    if !window.is_visible().unwrap_or(false) {
        return;
    }
    let _ = window.hide();
    alog!("popover: hidden");
    *HIDDEN_AT.lock().unwrap() = Some(Instant::now());
    let model = app.state::<Arc<Model>>();
    if !matches!(model.read(|s| s.route.clone()), Route::Add { .. }) {
        model.set_route(Route::Main);
    }
}

/// Next to the tray icon, inside the monitor's work area: above a taskbar at
/// the bottom, below one at the top. Without a click (a link, a launch) it
/// goes to the corner where the notification area usually is.
fn place(window: &WebviewWindow) {
    let rect = *TRAY_RECT.lock().unwrap();
    let monitor = match rect {
        Some((x, y, w, h)) => window.monitor_from_point(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0).ok().flatten(),
        None => None,
    }
    .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else { return };
    let scale = monitor.scale_factor();
    let work = monitor.work_area();
    let (wx, wy, ww, wh) = (work.position.x, work.position.y, work.size.width as i32, work.size.height as i32);
    let Ok(size) = window.outer_size() else { return };
    let (pw, ph) = (size.width as i32, size.height as i32);
    let margin = (MARGIN * scale) as i32;

    if *CENTER.lock().unwrap() {
        let _ = window.set_position(PhysicalPosition::new(wx + (ww - pw) / 2, wy + ((wh - ph) / 2).max(0)));
        return;
    }
    let (cx, below) = match rect {
        Some((x, y, w, h)) => (x + w as i32 / 2, y + h as i32 / 2 < wy + wh / 2),
        None => (wx + ww, false),
    };
    let x = (cx - pw / 2).clamp(wx + margin, (wx + ww - pw - margin).max(wx + margin));
    let y = if below { wy + margin } else { (wy + wh - ph - margin).max(wy) };
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// The content's height, from the page: the window follows it.
pub fn fit(window: &WebviewWindow, height: f64) {
    let width = match window.label() {
        "popover" => POPOVER_WIDTH,
        "settings" => SETTINGS_WIDTH,
        "report" => REPORT_WIDTH,
        "crash" => CRASH_WIDTH,
        _ => return,
    };
    let max = window
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.work_area().size.height as f64 / m.scale_factor() - 2.0 * MARGIN)
        .unwrap_or(900.0);
    let _ = window.set_size(LogicalSize::new(width, height.clamp(120.0, max)));
    if window.label() == "popover" {
        place(window);
    }
}

const SETTINGS_WIDTH: f64 = 420.0;
const REPORT_WIDTH: f64 = 420.0;
/// The crash window (`--crashed`, crash.rs).
pub const CRASH_WIDTH: f64 = 460.0;

/// The same for every window, or WebView2 refuses to make the second one:
/// Tauri's defaults plus sound without a click, for the chime in the overlay.
pub const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required";

/// The settings and the book: ordinary windows, for what takes longer than a
/// glance. Each is brought to the front when it is asked for.
fn window(app: &AppHandle, label: &str, title: &str, page: &str, size: (f64, f64), min: Option<(f64, f64)>) -> Option<WebviewWindow> {
    if let Some(window) = app.get_webview_window(label) {
        return Some(window);
    }
    let mut builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title(title)
        .additional_browser_args(BROWSER_ARGS)
        .inner_size(size.0, size.1)
        .resizable(min.is_some())
        .maximizable(min.is_some())
        .center()
        .visible(false);
    if let Some((w, h)) = min {
        builder = builder.min_inner_size(w, h);
    }
    match builder.build() {
        Ok(window) => {
            alog!("window: {label} opened");
            let label = label.to_string();
            window.on_window_event(move |event| {
                if let WindowEvent::Destroyed = event {
                    alog!("window: {label} closed");
                }
            });
            Some(window)
        }
        Err(e) => {
            alog!("window: {label} could not be made: {e}");
            None
        }
    }
}

fn bring(app: &AppHandle, window: &WebviewWindow) {
    hide_popover(app);
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
}

pub fn show_settings(app: &AppHandle) {
    let model = app.state::<Arc<Model>>();
    if !model.read(|s| s.signed_in) {
        return;
    }
    // Shown by the page once it has its size, so it does not jump.
    let fresh = app.get_webview_window("settings").is_none();
    let Some(window) = window(app, "settings", &tr!("Настройки"), "settings.html", (SETTINGS_WIDTH, 640.0), None) else { return };
    if fresh {
        hide_popover(app);
    } else {
        bring(app, &window);
    }
}

/// `contact`: the one to show on the right ("Изменить" in the popover).
pub fn show_book(app: &AppHandle, contact: Option<String>) {
    let model = app.state::<Arc<Model>>();
    if !model.read(|s| s.signed_in) {
        return;
    }
    if contact.is_some() {
        model.update(|s| s.book_selection = contact);
    }
    let Some(window) = window(app, "book", &tr!("Книга"), "book.html", (700.0, 540.0), Some((620.0, 440.0))) else { return };
    bring(app, &window);
}

/// «Сообщить о проблеме…»: a small window, signed in or not.
pub fn show_report(app: &AppHandle) {
    let fresh = app.get_webview_window("report").is_none();
    let Some(window) = window(app, "report", &tr!("Сообщить о проблеме"), "report.html", (REPORT_WIDTH, 360.0), None) else { return };
    if fresh {
        hide_popover(app);
    } else {
        bring(app, &window);
    }
}

/// The page is drawn: a fresh window is shown only now.
pub fn ready(app: &AppHandle, window: &WebviewWindow) {
    if window.label() != "popover" && !window.is_visible().unwrap_or(true) {
        bring(app, window);
    }
}

/// The open windows' titles in the language just chosen (the pages reload themselves).
pub fn retitle(app: &AppHandle) {
    for (label, title) in [("settings", tr!("Настройки")), ("book", tr!("Книга")), ("report", tr!("Сообщить о проблеме"))] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.set_title(&title);
        }
    }
}

/// Nothing to show once signed out (or the account is gone).
pub fn close_windows(app: &AppHandle) {
    for label in ["settings", "book"] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.close();
        }
    }
}

/// The popover, the book or the settings are in use: an update waits.
pub fn in_use(app: &AppHandle) -> bool {
    ["popover", "settings", "book", "report"]
        .iter()
        .filter_map(|label| app.get_webview_window(label))
        .any(|w| w.is_visible().unwrap_or(false))
}
