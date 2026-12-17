//! The hour between signals to anyone: how long until this account's next one.
//! The server says it on the socket (`limits`) and in its answers to a send,
//! and these come in any order. Pure, so the tests run anywhere; all times in
//! ms, `now` by `clock()`.
use serde_json::Value;

const HOUR: i64 = 3_600_000;

/// Ms since Windows started, sleep included: setting the time doesn't move it.
#[cfg(windows)]
pub fn clock() -> i64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() as i64 }
}

#[cfg(not(windows))]
pub fn clock() -> i64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as i64
}

/// `anyone_in` of the socket's `limits`. None for anything but whole seconds
/// within the hour: what is known stays.
pub fn limits_seconds(msg: &Value) -> Option<u64> {
    msg["anyone_in"].as_u64().filter(|s| *s <= 3600)
}

#[derive(Default)]
pub struct AnyoneWait {
    /// When the next one can go; None: now, as far as is known.
    until: Option<i64>,
    /// When the server last answered a send: a socket opened before that may
    /// still bring older news.
    answered_at: Option<i64>,
    /// When one last went from this PC, for "Улетело".
    flew_at: Option<i64>,
}

impl AnyoneWait {
    /// From the settings: `sent_at` and `wall` by the clock on the wall.
    pub fn saved(sent_at: Option<i64>, now: i64, wall: i64) -> Self {
        // Over an hour: the clock was set back since.
        let left = sent_at.map_or(0, |at| at.saturating_add(HOUR).saturating_sub(wall).min(HOUR));
        AnyoneWait { until: (left > 0).then_some(now + left), ..Default::default() }
    }

    /// For the settings and the pages: when the last one went by the clock on
    /// the wall, as every version has kept it.
    pub fn sent_at(&self, now: i64, wall: i64) -> Option<i64> {
        self.until.filter(|until| *until > now).map(|until| wall + until - now - HOUR)
    }

    /// When one last went from this PC by the clock on the wall.
    pub fn flew_at(&self, now: i64, wall: i64) -> Option<i64> {
        self.flew_at.map(|at| wall - (now - at))
    }

    pub fn waits(&self, now: i64) -> bool {
        self.until.is_some_and(|until| until > now)
    }

    /// The socket's `limits`: replaces what was known. Only a socket opened
    /// before the last answer to a send can't shorten the wait: what it says
    /// may have been true before that send.
    pub fn told(&mut self, seconds: u64, opened_at: i64, now: i64) {
        let until = now + seconds as i64 * 1000;
        let older = self.answered_at.is_some_and(|at| opened_at <= at);
        if !older || Some(until) > self.until {
            self.until = Some(until);
        }
    }

    /// 202 to a send begun at `started_at`: the hour began somewhere between
    /// then and now. If `limits` has already said when, that stays.
    pub fn accepted(&mut self, started_at: i64, now: i64) {
        self.answered_at = Some(now);
        self.flew_at = Some(now);
        if self.until < Some(started_at + HOUR) {
            self.until = Some(now + HOUR);
        }
    }

    /// 429: one went from elsewhere this hour. Never shortens a wait that
    /// `limits` brought while the answer was on its way. Without a time in it,
    /// a whole hour, unless something better is known.
    pub fn refused(&mut self, retry_after: Option<u64>, now: i64) {
        let Some(secs) = retry_after else {
            if !self.waits(now) {
                self.until = Some(now + HOUR);
            }
            return;
        };
        self.answered_at = Some(now);
        self.until = self.until.max(Some(now + secs.min(3600) as i64 * 1000));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Since Windows started, and on the wall: only the second one jumps.
    const NOW: i64 = 1_000_000;
    const WALL: i64 = 1_790_000_000_000;

    fn left(wait: &AnyoneWait, now: i64) -> i64 {
        wait.sent_at(now, WALL).map_or(0, |at| (at + HOUR - WALL) / 1000)
    }

    #[test]
    fn only_whole_seconds_within_the_hour_are_read() {
        for good in [3540, 0, 3600] {
            assert_eq!(limits_seconds(&json!({ "type": "limits", "anyone_in": good })), Some(good));
        }
        for bad in [json!("0"), json!(null), json!(true), json!(0.5), json!(-1), json!(3601), json!(1e99), json!({}), json!([0])] {
            assert_eq!(limits_seconds(&json!({ "type": "limits", "anyone_in": bad })), None, "{bad}");
        }
        assert_eq!(limits_seconds(&json!({ "type": "limits" })), None);
    }

    #[test]
    fn the_servers_seconds_replace_what_was_known() {
        let mut wait = AnyoneWait::default();
        for seconds in [3540, 61, 0] {
            wait.told(seconds, NOW, NOW);
            assert_eq!(left(&wait, NOW), seconds as i64);
            assert_eq!(wait.waits(NOW), seconds > 0);
        }
    }

    #[test]
    fn it_counts_down_to_nothing() {
        let mut wait = AnyoneWait::default();
        wait.told(120, NOW, NOW);
        assert_eq!(left(&wait, NOW + 60_000), 60);
        assert!(!wait.waits(NOW + 120_000));
        assert_eq!(wait.sent_at(NOW + 120_000, WALL), None);
    }

    #[test]
    fn the_next_start_goes_on_from_the_saved_time() {
        let mut wait = AnyoneWait::default();
        wait.told(1800, NOW, NOW);
        let saved = wait.sent_at(NOW, WALL);
        // Windows was restarted: its own clock starts from nothing.
        assert_eq!(left(&AnyoneWait::saved(saved, 5_000, WALL + 600_000), 5_000), 1200);
        // The clock was set back since: an hour at most.
        assert_eq!(left(&AnyoneWait::saved(saved, 5_000, WALL - 30 * HOUR), 5_000), 3600);
        assert!(!AnyoneWait::saved(saved, 5_000, WALL + HOUR).waits(5_000));
        assert!(!AnyoneWait::saved(None, 5_000, WALL).waits(5_000));
    }

    #[test]
    fn accepted_is_a_whole_hour_and_flew_from_here() {
        let mut wait = AnyoneWait::default();
        wait.accepted(NOW, NOW);
        assert_eq!(left(&wait, NOW), 3600);
        assert_eq!(wait.flew_at(NOW + 5_000, WALL), Some(WALL - 5_000));
    }

    #[test]
    fn a_signal_from_elsewhere_did_not_fly_from_here() {
        let mut wait = AnyoneWait::default();
        wait.told(3600, NOW, NOW);
        wait.refused(Some(3600), NOW);
        wait.refused(None, NOW);
        assert_eq!(left(&wait, NOW), 3600);
        assert_eq!(wait.flew_at(NOW, WALL), None);
    }

    #[test]
    fn a_late_answer_does_not_begin_the_hour_again() {
        let mut wait = AnyoneWait::default();
        wait.told(3600, NOW - 5_000, NOW + 1_000);
        wait.accepted(NOW, NOW + 31_000);
        assert_eq!(left(&wait, NOW + 31_000), 3570);
        assert!(wait.flew_at(NOW + 31_000, WALL).is_some());
    }

    #[test]
    fn an_old_zero_gives_way_to_the_answer() {
        // During the send, then after the answer.
        let mut wait = AnyoneWait::default();
        wait.told(0, NOW - 5_000, NOW);
        wait.accepted(NOW, NOW);
        assert_eq!(left(&wait, NOW), 3600);
        wait.told(0, NOW - 5_000, NOW);
        assert_eq!(left(&wait, NOW), 3600);
    }

    #[test]
    fn a_socket_opened_after_the_answer_is_believed() {
        let mut wait = AnyoneWait::default();
        wait.accepted(NOW, NOW);
        wait.told(0, NOW + 60_000, NOW + 60_000);
        assert!(!wait.waits(NOW + 60_000));
    }

    #[test]
    fn refused_waits_what_the_server_says_within_the_hour() {
        let mut wait = AnyoneWait::default();
        wait.refused(Some(1500), NOW);
        assert_eq!(left(&wait, NOW), 1500);
        wait.told(0, NOW - 1_000, NOW);
        assert_eq!(left(&wait, NOW), 1500);
        wait.refused(Some(9000), NOW);
        assert_eq!(left(&wait, NOW), 3600);
    }

    #[test]
    fn refused_without_a_time() {
        let mut wait = AnyoneWait::default();
        wait.refused(None, NOW);
        assert_eq!(left(&wait, NOW), 3600);
        wait.told(1200, NOW - 1_000, NOW);
        wait.refused(None, NOW);
        assert_eq!(left(&wait, NOW), 1200);
    }

    #[test]
    fn a_late_refusal_does_not_shorten_a_newer_hour() {
        let mut wait = AnyoneWait::default();
        wait.told(3600, NOW - 5_000, NOW);
        wait.refused(Some(1), NOW);
        assert_eq!(left(&wait, NOW), 3600);
    }

    #[test]
    fn the_clock_goes_forward() {
        let before = clock();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(clock() >= before + 10);
    }
}
