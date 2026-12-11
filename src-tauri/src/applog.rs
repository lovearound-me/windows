//! A small log for testers to send: %APPDATA%\me.lovearound.windows\log.txt,
//! about 256 KB, the older half in log.old.txt. Startup, sign-in steps,
//! links, updates, the tray and the popover, server errors, and a panic's
//! message (the release build aborts on panic, so the hook writes it at once).
//!
//! Never written here: refresh or ID tokens, device tokens, request bodies.
//!
//!     alog!("update: {version} found");
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// Past this the file becomes log.old.txt and a new one starts.
const LIMIT: u64 = 256 * 1024;

static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The app's data folder, the same one Tauri gives (`app_data_dir`): known
/// before the app is built, so a failure that early is in the log too.
pub fn dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"));
    base.map(|b| b.join("me.lovearound.windows"))
}

pub fn path() -> Option<PathBuf> {
    FILE.lock().ok()?.clone()
}

/// Starts the log and catches panics into it.
pub fn init() {
    if let Some(dir) = dir() {
        let _ = std::fs::create_dir_all(&dir);
        *FILE.lock().unwrap() = Some(dir.join("log.txt"));
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        // try_lock: a panic while this thread writes must not wait for itself.
        let file = match FILE.try_lock() {
            Ok(file) => file.clone(),
            Err(_) => dir().map(|d| d.join("log.txt")),
        };
        if let Some(file) = file {
            append(&file, &format!("PANIC on thread {thread}: {info}"));
        }
        default(info);
    }));
}

pub fn write(message: &str) {
    let Ok(file) = FILE.lock() else { return };
    let Some(file) = file.as_ref() else { return };
    if std::fs::metadata(file).is_ok_and(|m| m.len() > LIMIT) {
        let _ = std::fs::rename(file, file.with_file_name("log.old.txt"));
    }
    append(file, message);
}

fn append(file: &PathBuf, message: &str) {
    let line = format!("{} [{}] {message}\r\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f %:z"), std::process::id());
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(file) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// «Открыть папку с логом»: Explorer, with log.txt selected.
pub fn open_folder(app: &tauri::AppHandle) {
    use tauri_plugin_opener::OpenerExt;
    let Some(file) = path() else { return };
    write("log: the folder is opened");
    let result = if file.exists() {
        app.opener().reveal_item_in_dir(&file)
    } else {
        app.opener().open_path(file.parent().unwrap_or(&file).to_string_lossy(), None::<&str>)
    };
    if let Err(e) = result {
        write(&format!("log: could not open the folder: {e}"));
    }
}

/// A command-line argument as it may go in the log: a lovearound:// link
/// keeps its host and the names of its parameters, with their lengths.
pub fn redact(arg: &str) -> String {
    let Ok(url) = url::Url::parse(arg) else { return arg.to_string() };
    if !crate::config::URL_SCHEMES.contains(&url.scheme()) {
        return arg.to_string();
    }
    let params: Vec<String> = url.query_pairs().map(|(k, v)| format!("{k}({})", v.len())).collect();
    let host = url.host_str().unwrap_or("");
    if params.is_empty() {
        format!("{}://{host}{}", url.scheme(), if host == "add" { "/…" } else { "" })
    } else {
        format!("{}://{host}?{}", url.scheme(), params.join(","))
    }
}

pub fn args(args: impl IntoIterator<Item = String>) -> String {
    args.into_iter().map(|a| redact(&a)).collect::<Vec<_>>().join(" ")
}

#[macro_export]
macro_rules! alog {
    ($($arg:tt)*) => {
        $crate::applog::write(&format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn links_lose_their_values() {
        assert_eq!(redact("lovearound://signin?state=ABC&epk=xyz12&box=sealed"), "lovearound://signin?state(3),epk(5),box(6)");
        assert_eq!(redact("needed://add/GSSV7-A33HN"), "needed://add/…");
        assert_eq!(redact("--autostart"), "--autostart");
        assert_eq!(redact("C:\\Program Files\\LoveAround.exe"), "C:\\Program Files\\LoveAround.exe");
    }
}
