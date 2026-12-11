//! The report for support: ONE file, LoveAround-YYYY-MM-DD-HHMM.txt in
//! %TEMP%\me.lovearound.windows: a header (version, Windows, arch, locale,
//! local time with its offset, the account's uid and email, the person's own
//! words if any), then log.1.txt, then log.txt. Put on the clipboard as a
//! file (CF_HDROP), so Ctrl+V in Telegram or a mail attaches it. Reports
//! older than a day are deleted at startup.
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::applog;

/// @LoveAroundHelpBot: it forwards documents to the team.
pub const SUPPORT_BOT: &str = "https://t.me/LoveAroundHelpBot";
const KEEP: Duration = Duration::from_secs(24 * 3600);
/// The person's own words, at most this many characters.
const TEXT_LIMIT: usize = 4000;

pub fn dir() -> PathBuf {
    std::env::temp_dir().join("me.lovearound.windows")
}

/// LoveAround-2026-12-11-1405.txt
pub fn file_name(at: &chrono::DateTime<chrono::Local>) -> String {
    format!("LoveAround-{}.txt", at.format("%Y-%m-%d-%H%M"))
}

/// What goes above the logs.
pub struct Header {
    pub version: String,
    pub os: String,
    pub arch: String,
    pub locale: String,
    pub lang: String,
    pub time: String,
    /// uid and email, or None when signed out.
    pub account: Option<(String, Option<String>)>,
    pub crashed: bool,
}

pub fn assemble(header: &Header, text: Option<&str>, older: Option<&str>, current: Option<&str>) -> String {
    let mut out = String::new();
    fn push(out: &mut String, s: &str) {
        out.push_str(s);
        out.push_str("\r\n");
    }
    macro_rules! line {
        ($s:expr) => {
            push(&mut out, $s)
        };
    }
    line!("Love Around for Windows: a report for support");
    line!(&format!("App: {}", header.version));
    line!(&format!("OS: {}", header.os));
    line!(&format!("Arch: {}", header.arch));
    line!(&format!("Locale: {} (app language: {})", header.locale, header.lang));
    line!(&format!("Time: {}", header.time));
    line!(&match &header.account {
        Some((uid, email)) => format!("Account: uid {uid}, email {}", email.as_deref().unwrap_or("none")),
        None => "Account: not signed in".into(),
    });
    if header.crashed {
        line!("Made by: the crash window");
    }
    if let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) {
        line!("");
        line!("What happened, in the person's words:");
        let text: String = text.chars().take(TEXT_LIMIT).collect();
        line!(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
    }
    for (name, body) in [(applog::OLDER, older), (applog::CURRENT, current)] {
        line!("");
        match body {
            Some(body) => {
                line!(&format!("===== {name} ====="));
                out.push_str(body);
            }
            None => line!(&format!("===== {name}: none =====")),
        }
    }
    out
}

/// "Windows 11 Pro 24H2 (26100.2605)", from the registry; ProductName still
/// says "Windows 10" on 11, so the build decides.
#[cfg(windows)]
pub fn os_name() -> String {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
    const KEY: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let text = |name: PCWSTR| -> Option<String> {
        let mut buf = [0u16; 256];
        let mut size = std::mem::size_of_val(&buf) as u32;
        let result = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, KEY, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) };
        (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2)]).trim_end_matches('\0').trim().to_string())
    };
    let number = |name: PCWSTR| -> Option<u32> {
        let mut value = 0u32;
        let mut size = 4u32;
        let result = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, KEY, name, RRF_RT_REG_DWORD, None, Some((&mut value as *mut u32).cast()), Some(&mut size)) };
        (result == ERROR_SUCCESS).then_some(value)
    };
    let build = text(w!("CurrentBuildNumber")).unwrap_or_default();
    let mut product = text(w!("ProductName")).unwrap_or_else(|| "Windows".into());
    if build.parse::<u32>().is_ok_and(|b| b >= 22000) {
        product = product.replacen("Windows 10", "Windows 11", 1);
    }
    let display = text(w!("DisplayVersion")).map(|d| format!(" {d}")).unwrap_or_default();
    let ubr = number(w!("UBR")).map(|u| format!(".{u}")).unwrap_or_default();
    format!("{product}{display} ({build}{ubr})")
}

#[cfg(not(windows))]
pub fn os_name() -> String {
    std::env::consts::OS.to_string()
}

fn header(app: &AppHandle, crashed: bool) -> Header {
    // Only uid and email from the session file: its refresh token stays there.
    #[derive(serde::Deserialize)]
    struct Account {
        uid: String,
        email: Option<String>,
    }
    let account = app
        .path()
        .app_data_dir()
        .ok()
        .and_then(|d| std::fs::read(d.join("session.json")).ok())
        .and_then(|data| serde_json::from_slice::<Account>(&data).ok())
        .map(|a| (a.uid, a.email));
    Header {
        version: app.package_info().version.to_string(),
        os: os_name(),
        arch: std::env::consts::ARCH.to_string(),
        locale: sys_locale::get_locale().unwrap_or_else(|| "?".into()),
        lang: crate::i18n::lang().to_string(),
        time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S %:z").to_string(),
        account,
        crashed,
    }
}

/// Writes the report now; its path.
pub fn make(app: &AppHandle, text: Option<&str>) -> std::io::Result<PathBuf> {
    let logs = applog::dir().unwrap_or_default();
    let read = |name: &str| std::fs::read(logs.join(name)).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
    let body = assemble(&header(app, app.get_webview_window("crash").is_some()), text, read(applog::OLDER).as_deref(), read(applog::CURRENT).as_deref());
    let dir = dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(file_name(&chrono::Local::now()));
    std::fs::write(&path, body)?;
    alog!("report: made {} ({} bytes{})", file_name(&chrono::Local::now()), std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
        text.map(|t| format!(", the person's text: {} characters", t.trim().chars().count())).unwrap_or_default());
    Ok(path)
}

/// The report's card: its name and size.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub name: String,
    pub size: u64,
}

pub fn card(app: &AppHandle, text: Option<&str>) -> Card {
    match make(app, text) {
        Ok(path) => Card {
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            size: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
        },
        Err(e) => {
            alog!("report: could not be made: {e}");
            Card { name: file_name(&chrono::Local::now()), size: 0 }
        }
    }
}

/// «Скопировать отчёт»: made anew and put on the clipboard as a file.
/// `owner`: a window of the app, for the clipboard.
pub fn copy(app: &AppHandle, text: Option<&str>, owner: Option<isize>) -> Result<Card, String> {
    let path = make(app, text).map_err(|e| {
        alog!("report: could not be made: {e}");
        tr!("Не получилось собрать отчёт")
    })?;
    match clipboard::put_file(&path, owner.or_else(|| any_window(app))) {
        Ok(()) => alog!("report: copied to the clipboard as a file"),
        Err(e) => {
            alog!("report: the clipboard refused it: {e}");
            return Err(tr!("Не получилось скопировать отчёт"));
        }
    }
    Ok(Card {
        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        size: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
    })
}

/// «Написать в поддержку»: the report copied, then @LoveAroundHelpBot in Telegram.
pub fn support(app: &AppHandle, text: Option<&str>, owner: Option<isize>) -> Result<Card, String> {
    let card = copy(app, text, owner)?;
    match app.opener().open_url(SUPPORT_BOT, None::<&str>) {
        Ok(()) => alog!("report: opened the support bot"),
        Err(e) => alog!("report: the support bot did not open: {e}"),
    }
    Ok(card)
}

/// Any window of the app, as the clipboard's owner.
fn any_window(app: &AppHandle) -> Option<isize> {
    #[cfg(windows)]
    {
        app.webview_windows().values().find_map(|w| w.hwnd().ok().map(|h| h.0 as isize))
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        None
    }
}

/// Reports older than a day; the names deleted.
pub fn cleanup(dir: &Path, now: SystemTime) -> Vec<String> {
    let mut deleted = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return deleted };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.starts_with("LoveAround-") && name.ends_with(".txt")) {
            continue;
        }
        let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|at| now.duration_since(at).ok()).is_some_and(|age| age > KEEP);
        if old && std::fs::remove_file(entry.path()).is_ok() {
            deleted.push(name);
        }
    }
    deleted.sort();
    deleted
}

pub fn cleanup_now() {
    let deleted = cleanup(&dir(), SystemTime::now());
    if !deleted.is_empty() {
        alog!("report: deleted {} old report(s)", deleted.len());
    }
}

#[cfg(windows)]
mod clipboard {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::core::w;
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GHND};
    use windows::Win32::UI::Shell::DROPFILES;

    const CF_HDROP: u32 = 15;
    const DROPEFFECT_COPY: u32 = 1;

    /// CF_HDROP: a DROPFILES header, then the wide path, ended by two NULs.
    pub fn drop_files(path: &Path) -> Vec<u8> {
        let header = DROPFILES { pFiles: std::mem::size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
        let mut bytes = unsafe { std::slice::from_raw_parts((&header as *const DROPFILES).cast::<u8>(), std::mem::size_of::<DROPFILES>()) }.to_vec();
        for unit in path.as_os_str().encode_wide().chain([0, 0]) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    /// Movable global memory holding `data`; the clipboard owns it once set.
    unsafe fn global(data: &[u8]) -> windows::core::Result<HGLOBAL> {
        let memory = GlobalAlloc(GHND, data.len())?;
        let target = GlobalLock(memory);
        if target.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err(windows::core::Error::from_win32());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), target.cast::<u8>(), data.len());
        let _ = GlobalUnlock(memory);
        Ok(memory)
    }

    unsafe fn set(format: u32, data: &[u8]) -> windows::core::Result<()> {
        let memory = global(data)?;
        if let Err(e) = SetClipboardData(format, Some(HANDLE(memory.0))) {
            let _ = GlobalFree(Some(memory));
            return Err(e);
        }
        Ok(())
    }

    pub fn put_file(path: &Path, owner: Option<isize>) -> Result<(), String> {
        let owner = owner.map(|h| HWND(h as _));
        unsafe {
            // Another program may hold the clipboard for a moment.
            let mut opened = OpenClipboard(owner);
            for _ in 0..10 {
                if opened.is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
                opened = OpenClipboard(owner);
            }
            opened.map_err(|e| format!("open: {e}"))?;
            let result = (|| {
                EmptyClipboard()?;
                set(CF_HDROP, &drop_files(path))?;
                // Explorer and the chats read this: a copy, not a move.
                let effect = RegisterClipboardFormatW(w!("Preferred DropEffect"));
                if effect != 0 {
                    set(effect, &DROPEFFECT_COPY.to_le_bytes())?;
                }
                Ok::<(), windows::core::Error>(())
            })();
            let _ = CloseClipboard();
            result.map_err(|e| e.to_string())
        }
    }
}

#[cfg(not(windows))]
mod clipboard {
    use std::path::Path;

    pub fn put_file(_path: &Path, _owner: Option<isize>) -> Result<(), String> {
        Err("a file on the clipboard is for Windows only".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> Header {
        Header {
            version: "0.2.21".into(),
            os: "Windows 11 Pro 24H2 (26100.2605)".into(),
            arch: "x86_64".into(),
            locale: "ru-RU".into(),
            lang: "ru".into(),
            time: "2026-12-11 14:05:12 +03:00".into(),
            account: Some(("u1".into(), Some("a@b.c".into()))),
            crashed: false,
        }
    }

    #[test]
    fn the_report_is_the_header_then_the_older_log_then_the_current() {
        let report = assemble(&header(), Some("  Вошла через браузер,\nа приложение просит войти "), Some("old line\r\n"), Some("new line\r\n"));
        let at = |s: &str| report.find(s).unwrap_or_else(|| panic!("{s:?} not in {report}"));
        assert!(report.starts_with("Love Around for Windows: a report for support\r\nApp: 0.2.21\r\n"));
        assert!(at("OS: Windows 11 Pro") < at("Arch: x86_64"));
        at("Locale: ru-RU (app language: ru)");
        at("Time: 2026-12-11 14:05:12 +03:00");
        at("Account: uid u1, email a@b.c");
        at("Вошла через браузер,\r\nа приложение просит войти\r\n");
        assert!(at("===== log.1.txt =====\r\nold line") < at("===== log.txt =====\r\nnew line"));
        assert!(!report.contains("Made by"));
    }

    #[test]
    fn missing_parts_are_said() {
        let mut h = header();
        h.account = None;
        h.crashed = true;
        let report = assemble(&h, Some("   "), None, Some(""));
        assert!(report.contains("Account: not signed in\r\nMade by: the crash window\r\n"));
        assert!(!report.contains("in the person's words"));
        assert!(report.contains("===== log.1.txt: none ====="));
        assert!(report.contains("===== log.txt ====="));
        let long = assemble(&header(), Some(&"я".repeat(5000)), None, None);
        assert_eq!(long.matches('я').count(), TEXT_LIMIT);
    }

    #[test]
    fn the_name_has_the_minute() {
        use chrono::TimeZone;
        let at = chrono::Local.with_ymd_and_hms(2026, 12, 11, 9, 5, 59).unwrap();
        assert_eq!(file_name(&at), "LoveAround-2026-12-11-0905.txt");
    }

    #[test]
    fn reports_older_than_a_day_go() {
        let dir = std::env::temp_dir().join(format!("la-report-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("LoveAround-2026-12-10-0900.txt"), "r").unwrap();
        std::fs::write(dir.join("other.txt"), "o").unwrap();
        assert!(cleanup(&dir, SystemTime::now()).is_empty());
        let later = SystemTime::now() + KEEP + Duration::from_secs(60);
        assert_eq!(cleanup(&dir, later), vec!["LoveAround-2026-12-10-0900.txt".to_string()]);
        assert!(dir.join("other.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
