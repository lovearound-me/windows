//! Never vanish silently. A panic (the release build aborts on one, so this
//! is a hook, not catch_unwind) is written to the log with its place, thread
//! and backtrace, noted in logs\crashes.txt, and then this same program is
//! started again with `--crashed`, detached, before the abort ends this one.
//! That copy skips the single instance, the tray, the updater and the network,
//! and shows only the crash window (ui/crash.html): a report for support, and
//! «Запустить снова» unless it crashed 3 times in 10 minutes.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{AppHandle, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::{applog, report, ui};

pub const FLAG: &str = "--crashed";
/// 3 crashes in 10 minutes: a loop, so no «Запустить снова».
const LOOP_COUNT: usize = 3;
const LOOP_SECS: i64 = 10 * 60;
/// Lines kept in crashes.txt.
const HISTORY: usize = 10;
const HISTORY_FILE: &str = "crashes.txt";

/// Set in `--crashed` mode: a panic there is only logged.
static CRASHED_MODE: AtomicBool = AtomicBool::new(false);

fn history_file() -> Option<PathBuf> {
    applog::dir().map(|d| d.join(HISTORY_FILE))
}

/// One crash: when (seconds since the epoch) and the first line of why.
#[derive(Clone, Debug, PartialEq)]
pub struct Crash {
    pub at: i64,
    pub reason: String,
}

/// crashes.txt: "<seconds>\t<reason>" per line, oldest first.
pub fn parse(text: &str) -> Vec<Crash> {
    text.lines()
        .filter_map(|line| {
            let (at, reason) = line.split_once('\t').unwrap_or((line, ""));
            Some(Crash { at: at.trim().parse().ok()?, reason: reason.to_string() })
        })
        .collect()
}

/// The history with this crash added, the last `HISTORY` kept.
pub fn add(history: &str, crash: &Crash) -> String {
    let mut list = parse(history);
    list.push(Crash { at: crash.at, reason: crash.reason.replace(['\t', '\r', '\n'], " ") });
    let skip = list.len().saturating_sub(HISTORY);
    list[skip..].iter().map(|c| format!("{}\t{}\n", c.at, c.reason)).collect()
}

/// 3 or more crashes in the 10 minutes up to `now`.
pub fn in_loop(list: &[Crash], now: i64) -> bool {
    list.iter().filter(|c| c.at <= now && now - c.at < LOOP_SECS).count() >= LOOP_COUNT
}

fn record(reason: &str) {
    let Some(file) = history_file() else { return };
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    let crash = Crash { at: chrono::Utc::now().timestamp(), reason: reason.to_string() };
    let _ = std::fs::write(&file, add(&before, &crash));
}

/// Before anything else in main(): panics go to the log, then to the crash window.
pub fn install(crashed_mode: bool) {
    CRASHED_MODE.store(crashed_mode, Ordering::SeqCst);
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "?".into());
        let place = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_else(|| "?".into());
        let backtrace = std::backtrace::Backtrace::force_capture();
        let reason = format!("PANIC on thread {thread}: {message} at {place}");
        // Not through applog::write: its lock may be held by this very thread.
        if let Some(file) = applog::path_now() {
            applog::append(&file, &format!("{reason}\r\nbacktrace:\r\n{backtrace}"));
        }
        if !CRASHED_MODE.load(Ordering::SeqCst) {
            record(&reason);
            // Only when the panic ends the process: a debug build unwinds, and
            // a panic in a task does not take the app down there.
            #[cfg(panic = "abort")]
            relaunch(&[FLAG]);
        }
        default(info);
    }));
}

/// This program again, detached from this one, which is about to end.
pub fn relaunch(args: &[&str]) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut command = std::process::Command::new(exe);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    let result = command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    if let (Err(e), Some(file)) = (result, applog::path_now()) {
        applog::append(&file, &format!("crash: could not start the app again: {e}"));
    }
}

/// What the crash window shows.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    version: String,
    os: String,
    reason: String,
    /// 3 crashes in 10 minutes: no «Запустить снова».
    in_loop: bool,
    report: report::Card,
}

pub fn info(app: &AppHandle) -> Info {
    let list = history_file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| parse(&t)).unwrap_or_default();
    let in_loop = in_loop(&list, chrono::Utc::now().timestamp());
    let reason = list.last().map(|c| c.reason.clone()).unwrap_or_default();
    Info {
        version: app.package_info().version.to_string(),
        os: report::os_name(),
        reason,
        in_loop,
        report: report::card(app, None),
    }
}

/// `--crashed`: only the window, then the process ends with it.
pub fn window(app: &AppHandle) -> Option<WebviewWindow> {
    let built = WebviewWindowBuilder::new(app, "crash", WebviewUrl::App("crash.html".into()))
        .title("Love Around")
        .additional_browser_args(ui::BROWSER_ARGS)
        .inner_size(ui::CRASH_WIDTH, 520.0)
        .resizable(false)
        .maximizable(false)
        .minimizable(true)
        .center()
        .focused(true)
        .visible(false)
        .build();
    match built {
        Ok(window) => {
            alog!("crash: the window is made");
            Some(window)
        }
        Err(e) => {
            alog!("crash: the window could not be made: {e}");
            None
        }
    }
}

/// «Запустить снова»: the app as usual, and this window goes.
pub fn start_again(app: &AppHandle) {
    alog!("crash: started again by hand");
    relaunch(&[]);
    app.exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_history_keeps_the_last_ten() {
        let mut text = String::new();
        for i in 0..12 {
            text = add(&text, &Crash { at: 1000 + i, reason: format!("PANIC\tno. {i}\nmore") });
        }
        let list = parse(&text);
        assert_eq!(list.len(), 10);
        assert_eq!(list[0].at, 1002);
        assert_eq!(list[9], Crash { at: 1011, reason: "PANIC no. 11 more".into() });
        assert!(parse("garbage\n\n").is_empty());
    }

    #[test]
    fn three_in_ten_minutes_is_a_loop() {
        let at = |t| Crash { at: t, reason: String::new() };
        let now = 100_000;
        assert!(!in_loop(&[], now));
        assert!(!in_loop(&[at(now - 60), at(now - 30)], now));
        assert!(in_loop(&[at(now - 590), at(now - 60), at(now)], now));
        // One of them older than 10 minutes.
        assert!(!in_loop(&[at(now - 600), at(now - 60), at(now)], now));
        assert!(in_loop(&[at(now - 5000), at(now - 300), at(now - 200), at(now - 100)], now));
    }
}
