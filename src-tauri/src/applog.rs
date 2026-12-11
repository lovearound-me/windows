//! The log for support: %LOCALAPPDATA%\me.lovearound.windows\logs\log.txt
//! (machine-local, so Roaming never carries it), up to 512 KB, then it becomes
//! log.1.txt and a new one starts: one older file kept, about 1 MB in all.
//! Files not written for 14 days are deleted at startup. A line: local time
//! with its offset, pid, thread, message; written and flushed one by one, so a
//! crash loses nothing before it.
//!
//! Never written here: refresh, ID or device tokens, Authorization headers,
//! request or response bodies, invite codes past their first 3 characters,
//! contact names. Email and uid are (support needs them).
//!
//!     alog!("update: {version} found");
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// Past this the file becomes log.1.txt and a new one starts.
pub const LIMIT: u64 = 512 * 1024;
pub const CURRENT: &str = "log.txt";
pub const OLDER: &str = "log.1.txt";
/// Log files not written for this long are deleted at startup.
pub const KEEP: Duration = Duration::from_secs(14 * 24 * 3600);

static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// %LOCALAPPDATA%\me.lovearound.windows, the same one Tauri gives
/// (`app_local_data_dir`): known before the app is built, so a failure that
/// early is in the log too.
pub fn local_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state"));
    base.map(|b| b.join("me.lovearound.windows"))
}

/// `logs` in it: Tauri's `app_log_dir()` on Windows.
pub fn dir() -> Option<PathBuf> {
    local_dir().map(|d| d.join("logs"))
}

/// Where the log was before 0.2.21: %APPDATA%\me.lovearound.windows.
fn roaming_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"));
    base.map(|b| b.join("me.lovearound.windows"))
}

pub fn path() -> Option<PathBuf> {
    FILE.lock().ok()?.clone()
}

/// The same without waiting: for the panic hook, whose thread may hold the lock.
pub fn path_now() -> Option<PathBuf> {
    match FILE.try_lock() {
        Ok(file) => file.clone(),
        Err(_) => dir().map(|d| d.join(CURRENT)),
    }
}

/// Starts the log: moves the old one over from %APPDATA% once, deletes what
/// is older than 14 days. The panic hook is `crash::install`'s.
pub fn init() {
    let Some(dir) = dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let moved = roaming_dir().map(|old| migrate(&old, &dir)).unwrap_or_default();
    *FILE.lock().unwrap() = Some(dir.join(CURRENT));
    for name in moved {
        write(&format!("log: moved {name} here from %APPDATA%"));
    }
    for name in cleanup(&dir, SystemTime::now()) {
        write(&format!("log: deleted {name}, not written for 14 days"));
    }
}

/// The old log.txt and log.old.txt into `dir` (as log.txt and log.1.txt,
/// unless those exist already), then deleted from `old`. The names moved.
pub fn migrate(old: &Path, dir: &Path) -> Vec<String> {
    let mut moved = Vec::new();
    for (from, to) in [("log.old.txt", OLDER), ("log.txt", CURRENT)] {
        let source = old.join(from);
        if !source.is_file() {
            continue;
        }
        let target = dir.join(to);
        if !target.exists() && (std::fs::rename(&source, &target).is_ok() || std::fs::copy(&source, &target).is_ok()) {
            moved.push(from.to_string());
        }
        let _ = std::fs::remove_file(&source);
    }
    moved
}

/// Deletes the log files in `dir` last written more than 14 days before
/// `now`; the names deleted.
pub fn cleanup(dir: &Path, now: SystemTime) -> Vec<String> {
    let mut deleted = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return deleted };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.starts_with("log") && name.ends_with(".txt")) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age > KEEP);
        if old && std::fs::remove_file(entry.path()).is_ok() {
            deleted.push(name);
        }
    }
    deleted.sort();
    deleted
}

pub fn write(message: &str) {
    let Ok(file) = FILE.lock() else { return };
    let Some(file) = file.as_ref() else { return };
    rotate(file, LIMIT);
    append(file, message);
}

/// The current file past `limit` becomes the older one, which goes.
pub fn rotate(file: &Path, limit: u64) {
    if std::fs::metadata(file).is_ok_and(|m| m.len() > limit) {
        let _ = std::fs::rename(file, file.with_file_name(OLDER));
    }
}

/// One line, written and closed at once: a crash right after loses nothing.
pub fn append(file: &Path, message: &str) {
    let thread = std::thread::current();
    let line = format!(
        "{} [{}] [{}] {message}\r\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f %:z"),
        std::process::id(),
        thread.name().unwrap_or("?")
    );
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(file) {
        let _ = f.write_all(line.as_bytes());
        let _ = f.flush();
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

/// An invite code as it may go in the log: its first 3 characters.
pub fn code(code: &str) -> String {
    format!("{}…", code.chars().take(3).collect::<String>())
}

#[macro_export]
macro_rules! alog {
    ($($arg:tt)*) => {
        $crate::applog::write(&format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("la-applog-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn links_lose_their_values() {
        assert_eq!(redact("lovearound://signin?state=ABC&epk=xyz12&box=sealed"), "lovearound://signin?state(3),epk(5),box(6)");
        assert_eq!(redact("needed://add/GSSV7-A33HN"), "needed://add/…");
        assert_eq!(redact("--autostart"), "--autostart");
        assert_eq!(redact("C:\\Program Files\\LoveAround.exe"), "C:\\Program Files\\LoveAround.exe");
        assert_eq!(code("GSSV7-A33HN"), "GSS…");
    }

    #[test]
    fn rotation_keeps_one_older_file() {
        let dir = temp("rotate");
        let file = dir.join(CURRENT);
        std::fs::write(dir.join(OLDER), "oldest").unwrap();
        std::fs::write(&file, "x".repeat(100)).unwrap();
        rotate(&file, 200);
        assert!(file.exists(), "under the limit it stays");
        append(&file, "a line");
        std::fs::write(&file, "y".repeat(300)).unwrap();
        rotate(&file, 200);
        assert!(!file.exists());
        assert_eq!(std::fs::read_to_string(dir.join(OLDER)).unwrap(), "y".repeat(300), "the oldest is gone");
        append(&file, "after");
        let line = std::fs::read_to_string(&file).unwrap();
        assert!(line.ends_with("] after\r\n"), "{line}");
        assert!(line.contains(&format!("[{}]", std::process::id())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_files_are_deleted_after_14_days() {
        let dir = temp("cleanup");
        std::fs::write(dir.join(CURRENT), "now").unwrap();
        std::fs::write(dir.join(OLDER), "then").unwrap();
        std::fs::write(dir.join("crashes.txt"), "1").unwrap();
        assert!(cleanup(&dir, SystemTime::now()).is_empty());
        let later = SystemTime::now() + KEEP + Duration::from_secs(60);
        assert_eq!(cleanup(&dir, later), vec![OLDER.to_string(), CURRENT.to_string()]);
        assert!(dir.join("crashes.txt").exists(), "only log files");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_old_log_moves_once() {
        let (old, new) = (temp("migrate-old"), temp("migrate-new"));
        std::fs::write(old.join("log.txt"), "current").unwrap();
        std::fs::write(old.join("log.old.txt"), "older").unwrap();
        std::fs::write(old.join("session.json"), "{}").unwrap();
        assert_eq!(migrate(&old, &new), vec!["log.old.txt".to_string(), "log.txt".to_string()]);
        assert_eq!(std::fs::read_to_string(new.join(CURRENT)).unwrap(), "current");
        assert_eq!(std::fs::read_to_string(new.join(OLDER)).unwrap(), "older");
        assert!(!old.join("log.txt").exists() && !old.join("log.old.txt").exists());
        assert!(old.join("session.json").exists(), "the rest stays");
        assert!(migrate(&old, &new).is_empty());
        let _ = std::fs::remove_dir_all(&old);
        let _ = std::fs::remove_dir_all(&new);
    }
}
