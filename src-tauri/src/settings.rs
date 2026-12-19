use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::own_device::OwnDevice;

/// How many emoji float up per signal unless the receiver set otherwise.
pub const DEFAULT_EMOJI_COUNT: i64 = 40;

/// Everything kept on this PC only: the server keeps the contacts with their
/// names and colors, never the own color, a pause or how a signal looks.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub my_color: i64,
    pub sound: bool,
    pub calm: bool,
    /// How many emoji float up with a signal; 0 is the glow alone.
    pub emoji_count: i64,
    /// No signals while something is full screen or a presentation is on.
    pub quiet_when_presenting: bool,
    /// An incoming signal glows at most once per this many seconds, one of `GAPS`.
    pub min_gap: f64,
    /// "Сердечки от кого-нибудь на свете": the stream asks for signals to anyone.
    pub accept_anyone: bool,
    /// "Получать сердечки на этом компьютере": off, this PC shows no signal at
    /// all and its stream asks for none to anyone; it still sends.
    pub receive_here: bool,
    /// "Кружки в меню": each circle with its name under it, not only on hover.
    pub circle_names: bool,
    /// When the last signal to anyone went (ms since the epoch), by what is known of
    /// the next: one an hour, from any device. The app counts by `anyone_wait.rs`.
    pub anyone_sent_at: Option<i64>,
    /// When each contact was last sent a signal from this PC, for sorting the list on opening.
    pub last_sent: HashMap<String, i64>,
    /// Ms since the epoch; `FOREVER` until resumed.
    pub paused_until: Option<i64>,
    pub login_item_set_up: bool,
    /// A code from `i18n::CODES`, or "" for Windows' language.
    pub language: String,
    /// This PC as a device of the signed-in account, once made. «Получать
    /// сердечки» and «от кого угодно» above are then a copy of its settings.
    pub device: Option<OwnDevice>,
}

pub const FOREVER: i64 = i64::MAX;

/// The steps of "Свечение не чаще раза в".
pub const GAPS: [f64; 8] = [1.0, 5.0, 15.0, 30.0, 60.0, 300.0, 900.0, 3600.0];

/// The step nearest to `gap`, so the slider shows what is in effect.
pub fn nearest_gap(gap: f64) -> f64 {
    GAPS.iter().copied().min_by(|a, b| (a - gap).abs().total_cmp(&(b - gap).abs())).unwrap_or(1.0)
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            my_color: 1,
            sound: false,
            calm: false,
            emoji_count: DEFAULT_EMOJI_COUNT,
            quiet_when_presenting: true,
            min_gap: 1.0,
            accept_anyone: true,
            receive_here: true,
            circle_names: false,
            anyone_sent_at: None,
            last_sent: HashMap::new(),
            paused_until: None,
            login_item_set_up: false,
            language: String::new(),
            device: None,
        }
    }
}

impl Settings {
    pub fn load(file: &PathBuf) -> Self {
        let mut settings: Settings = match std::fs::read(file) {
            Ok(data) => serde_json::from_slice(&data).inspect_err(|e| alog!("settings: settings.json not readable ({e}), the defaults")).unwrap_or_default(),
            Err(_) => Settings::default(),
        };
        settings.min_gap = nearest_gap(settings.min_gap);
        settings
    }

    /// What the stream asks for: signals to anyone only while this PC shows them.
    pub fn takes_anyone(&self) -> bool {
        self.accept_anyone && self.receive_here
    }

    pub fn save(&self, file: &PathBuf) {
        if let Ok(data) = serde_json::to_vec_pretty(self) {
            let tmp = file.with_extension("tmp");
            if let Err(e) = std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, file)) {
                alog!("settings: settings.json could not be saved: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::own_device::OwnDevice;

    #[test]
    fn a_file_from_before_devices_loads() {
        let old = br#"{"myColor": 3, "acceptAnyone": false, "receiveHere": true, "pausedUntil": null}"#;
        let settings: Settings = serde_json::from_slice(old).unwrap();
        assert_eq!(settings.my_color, 3);
        assert!(!settings.accept_anyone);
        assert_eq!(settings.device, None);
    }

    #[test]
    fn the_device_is_kept() {
        let mut settings = Settings::default();
        settings.device = Some(OwnDevice { uid: "u1".into(), id: "d1".into(), settled: true });
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["device"], serde_json::json!({ "uid": "u1", "id": "d1", "settled": true }));
        let back: Settings = serde_json::from_value(saved).unwrap();
        assert_eq!(back.device, settings.device);
        let unsettled: OwnDevice = serde_json::from_value(serde_json::json!({ "uid": "u1", "id": "d1" })).unwrap();
        assert!(!unsettled.settled);
    }
}
