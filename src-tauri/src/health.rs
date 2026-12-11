//! Did the last start live? A start leaves logs\starting.txt, and the file
//! goes once the app has run for two minutes, or at a clean exit. Found at the
//! next start, it means the last one ended early: a crash of any kind,
//! including the ones no hook sees (an access violation in a DLL, as with
//! Avest CSP, kills the process without a line in the log). Such a start
//! looks for an update before anything else (`updates::first_after_crash`),
//! so a fixed build reaches a PC where the installed one keeps crashing.
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::applog;

const FILE: &str = "starting.txt";
/// How long a start must run to count as one that lived.
pub const LIVED: Duration = Duration::from_secs(120);

fn file() -> Option<PathBuf> {
    applog::dir().map(|d| d.join(FILE))
}

/// At the start of a normal run: true when the last start ended early.
pub fn begin() -> bool {
    file().is_some_and(|f| begin_at(&f))
}

/// The start lived, or ends as it should: nothing to look into next time.
pub fn lived() {
    if let Some(f) = file() {
        let _ = std::fs::remove_file(f);
    }
}

/// The file is left behind by the start before, and made for this one.
fn begin_at(file: &Path) -> bool {
    let ended_early = file.exists();
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, chrono::Utc::now().to_rfc3339());
    ended_early
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_that_did_not_live_is_seen_by_the_next() {
        let dir = std::env::temp_dir().join(format!("la-health-{}", std::process::id()));
        let file = dir.join("logs").join(FILE);
        let _ = std::fs::remove_dir_all(&dir);
        // The first start ever, then one after it that never reached `lived`.
        assert!(!begin_at(&file));
        assert!(begin_at(&file));
        // It lived: the next start is a normal one.
        std::fs::remove_file(&file).unwrap();
        assert!(!begin_at(&file));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
