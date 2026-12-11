use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::model::{Model, PauseLength, State};
use crate::{ui, updates};

const ID: &str = "main";

/// What the tray shows: the icon and the right-click menu follow it.
#[derive(Clone, PartialEq)]
pub struct Look {
    signed_in: bool,
    paused: bool,
    pause_text: String,
    /// "Получать сердечки на этом компьютере" is off.
    off: bool,
    lang: &'static str,
}

impl Look {
    pub fn of(state: &State) -> Self {
        // Not receiving here looks like a pause that is never lifted.
        let off = !state.settings.receive_here;
        let pause_text = if off { tr!("Не получает сердечки") } else { state.pause_text() };
        Look { signed_in: state.signed_in, paused: state.is_paused() || off, pause_text, off, lang: crate::i18n::lang() }
    }
}

static LAST: Mutex<Option<Look>> = Mutex::new(None);
/// The signal color the heart briefly takes, with a counter so a newer flash wins.
static FLASH: Mutex<Option<u32>> = Mutex::new(None);
static FLASH_GEN: AtomicU64 = AtomicU64::new(0);

/// The heart in the notification area: a click opens the popover, a right
/// click a small menu with the pause, the book, settings, updates and quitting.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    build(app)?;
    // The menu comes with the look: built now, not left for the next change
    // (the model's first changes were made before there was a tray).
    *LAST.lock().unwrap() = None;
    if let Some(model) = app.try_state::<Arc<Model>>() {
        refresh(app, model.read(Look::of));
    }
    Ok(())
}

/// The heart is in the notification area, or made again. Windows can lose it
/// without telling: Explorer busy or not there yet when it was added (the
/// tray only re-adds it on Explorer's "TaskbarCreated", which then never
/// comes). A change of the tooltip fails exactly when the icon isn't there.
/// True when it had to be made again.
pub fn ensure(app: &AppHandle, why: &str) -> bool {
    let tooltip = LAST.lock().unwrap().as_ref().map(tooltip).unwrap_or_else(|| "Love Around".into());
    match tray(app) {
        Some(tray) if tray.set_tooltip(Some(&tooltip)).is_ok() => return false,
        Some(_) => alog!("tray: the icon is gone ({why}), making it again"),
        None => alog!("tray: no icon ({why}), making it"),
    }
    // On the main thread, which owns the icon's window: the old one is
    // dropped (and its window destroyed) there. Right away when already on it.
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        drop(handle.remove_tray_by_id(ID));
        match create(&handle) {
            Ok(()) => alog!("tray: icon made"),
            Err(e) => alog!("tray: could not make the icon: {e}"),
        }
    });
    true
}

/// Looks for the heart now and then; the first look soon after launch, when
/// Explorer may still have been starting.
pub fn watch(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for wait in [10, 30].into_iter().chain(std::iter::repeat(120)) {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            ensure(&app, "check");
        }
    });
}

fn tooltip(look: &Look) -> String {
    if look.paused {
        format!("Love Around — {}", look.pause_text.to_lowercase())
    } else {
        "Love Around".into()
    }
}

fn build(app: &AppHandle) -> tauri::Result<()> {
    TrayIconBuilder::with_id(ID)
        .icon(icon(false, None))
        .tooltip("Love Around")
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = event {
                let scale = tray.app_handle().primary_monitor().ok().flatten().map(|m| m.scale_factor()).unwrap_or(1.0);
                let position = rect.position.to_physical::<i32>(scale);
                let size = rect.size.to_physical::<u32>(scale);
                ui::toggle_popover(tray.app_handle(), Some((position.x, position.y, size.width, size.height)));
            }
        })
        .on_menu_event(|app, event| {
            let model = app.state::<Arc<Model>>();
            alog!("tray: menu {}", event.id().as_ref());
            match event.id().as_ref() {
                "resume" => model.resume(),
                "receive-on" => model.set_receive_here(true),
                "pause-hour" => model.pause(PauseLength::Hour),
                "pause-morning" => model.pause(PauseLength::UntilMorning),
                "pause-resumed" => model.pause(PauseLength::UntilResumed),
                "book" => ui::show_book(app, None),
                "settings" => ui::show_settings(app),
                "updates" => updates::check_now(app),
                "report" => ui::show_report(app),
                "copy-report" => copy_report(app),
                "log" => crate::applog::open_folder(app),
                "quit" => {
                    alog!("quit: by hand, from the tray menu");
                    app.exit(0)
                }
                _ => {}
            }
        })
        .build(app)?;
    Ok(())
}

fn tray(app: &AppHandle) -> Option<TrayIcon<Wry>> {
    app.tray_by_id(ID)
}

/// Rebuilt only when something it shows has changed.
pub fn refresh(app: &AppHandle, look: Look) {
    {
        let mut last = LAST.lock().unwrap();
        if last.as_ref() == Some(&look) {
            return;
        }
        *last = Some(look.clone());
    }
    let Some(tray) = tray(app) else { return };
    let flash = *FLASH.lock().unwrap();
    let _ = tray.set_icon(Some(icon(look.paused, flash)));
    let _ = tray.set_tooltip(Some(tooltip(&look)));
    if let Ok(menu) = menu(app, &look) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn menu(app: &AppHandle, look: &Look) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    let item = |id: &str, title: &str| MenuItem::with_id(app, id, title, true, None::<&str>);
    if look.signed_in {
        if look.off {
            menu.append(&MenuItem::with_id(app, "pause-text", &look.pause_text, false, None::<&str>)?)?;
            menu.append(&item("receive-on", &tr!("Получать сердечки снова"))?)?;
        } else if look.paused {
            // No action: shown greyed, as a status line.
            menu.append(&MenuItem::with_id(app, "pause-text", &look.pause_text, false, None::<&str>)?)?;
            menu.append(&item("resume", &tr!("Снять паузу"))?)?;
        } else {
            menu.append(&item("pause-hour", &tr!("Пауза на час"))?)?;
            menu.append(&item("pause-morning", &tr!("Пауза до утра"))?)?;
            menu.append(&item("pause-resumed", &tr!("Пауза, пока не сниму"))?)?;
        }
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        menu.append(&item("book", &tr!("Книга…"))?)?;
        menu.append(&item("settings", &tr!("Настройки…"))?)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    menu.append(&item("updates", &tr!("Проверить обновления…"))?)?;
    menu.append(&item("report", &tr!("Сообщить о проблеме…"))?)?;
    menu.append(&item("copy-report", &tr!("Скопировать отчёт для поддержки"))?)?;
    menu.append(&item("log", &tr!("Открыть папку с логом"))?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&item("quit", &tr!("Закрыть приложение"))?)?;
    Ok(menu)
}

/// «Скопировать отчёт для поддержки»: copied at once, then the popover opens
/// with a short line at its foot saying so (the app has no notifications of
/// its own, and a balloon from the tray would stay in the Action Center).
fn copy_report(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let notice = match crate::report::copy(&app, None, None) {
            Ok(_) => tr!("Отчёт скопирован — вставь его в чат поддержки (Ctrl+V)"),
            Err(problem) => problem,
        };
        app.state::<Arc<Model>>().notify(notice);
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            ui::show_popover(&handle, None);
        });
    });
}

/// The icon briefly takes the signal color when a signal arrives.
pub fn flash(app: &AppHandle, color: u32) {
    let generation = FLASH_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    *FLASH.lock().unwrap() = Some(color);
    let paused = LAST.lock().unwrap().as_ref().is_some_and(|l| l.paused);
    if let Some(tray) = tray(app) {
        let _ = tray.set_icon(Some(icon(paused, Some(color))));
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1400)).await;
        if FLASH_GEN.load(Ordering::SeqCst) != generation {
            return;
        }
        *FLASH.lock().unwrap() = None;
        let paused = LAST.lock().unwrap().as_ref().is_some_and(|l| l.paused);
        if let Some(tray) = tray(&app) {
            let _ = tray.set_icon(Some(icon(paused, None)));
        }
    });
}

/// A heart in a circle, drawn at 32 px (Windows scales it to the tray):
/// pink and filled, grey and crossed out on pause, the signal color in a flash.
fn icon(paused: bool, flash: Option<u32>) -> Image<'static> {
    const SIZE: u32 = 32;
    let s = SIZE as f32;
    let mut pixmap = Pixmap::new(SIZE, SIZE).expect("pixmap");
    let rgb = |c: u32| Color::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, 255);
    let paint = |color: Color| {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        paint
    };
    let circle = PathBuilder::from_circle(s / 2.0, s / 2.0, s / 2.0 - 1.0).expect("circle");
    let heart = heart(s);

    if paused && flash.is_none() {
        let grey = rgb(0x8A8A8A);
        let stroke = Stroke { width: 2.2, ..Stroke::default() };
        let inner = PathBuilder::from_circle(s / 2.0, s / 2.0, s / 2.0 - 2.1).expect("circle");
        pixmap.stroke_path(&inner, &paint(grey), &stroke, Transform::identity(), None);
        pixmap.fill_path(&heart, &paint(grey), FillRule::Winding, Transform::identity(), None);
        let mut slash = PathBuilder::new();
        slash.move_to(s * 0.22, s * 0.22);
        slash.line_to(s * 0.78, s * 0.78);
        let slash = slash.finish().expect("slash");
        // A clear gap around the slash, then the slash itself.
        let mut clear = Paint::default();
        clear.set_color(Color::TRANSPARENT);
        clear.blend_mode = tiny_skia::BlendMode::Clear;
        pixmap.stroke_path(&slash, &clear, &Stroke { width: 5.0, ..Stroke::default() }, Transform::identity(), None);
        pixmap.stroke_path(&slash, &paint(grey), &Stroke { width: 2.2, ..Stroke::default() }, Transform::identity(), None);
    } else {
        let fill = rgb(flash.unwrap_or(0xE0596B));
        pixmap.fill_path(&circle, &paint(fill), FillRule::Winding, Transform::identity(), None);
        pixmap.fill_path(&heart, &paint(rgb(0xFFFFFF)), FillRule::Winding, Transform::identity(), None);
    }
    // tiny-skia keeps premultiplied pixels; the tray wants straight RGBA.
    let rgba: Vec<u8> = pixmap.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }).collect();
    Image::new_owned(rgba, SIZE, SIZE)
}

fn heart(s: f32) -> tiny_skia::Path {
    let p = |x: f32, y: f32| (s * (0.2 + x * 0.6), s * (0.2 + y * 0.6));
    let mut b = PathBuilder::new();
    let (x, y) = p(0.5, 0.92);
    b.move_to(x, y);
    let curve = |b: &mut PathBuilder, a: (f32, f32), c: (f32, f32), d: (f32, f32)| {
        let (a, c, d) = (p(a.0, a.1), p(c.0, c.1), p(d.0, d.1));
        b.cubic_to(a.0, a.1, c.0, c.1, d.0, d.1);
    };
    curve(&mut b, (0.12, 0.62), (-0.04, 0.38), (0.1, 0.18));
    curve(&mut b, (0.24, 0.0), (0.44, 0.04), (0.5, 0.24));
    curve(&mut b, (0.56, 0.04), (0.76, 0.0), (0.9, 0.18));
    curve(&mut b, (1.04, 0.38), (0.88, 0.62), (0.5, 0.92));
    b.close();
    b.finish().expect("heart")
}
