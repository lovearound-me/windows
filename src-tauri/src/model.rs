use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{Local, TimeZone, Timelike};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::anyone_wait::{self, AnyoneWait};
use crate::api::{Api, Contact, Device};
use crate::auth::Auth;
use crate::error::{Error, Result};
use crate::settings::{self, Settings, FOREVER};
use crate::stream::{self, Cmd, Event};
use crate::own_device::{self, OwnDevice};
use crate::{config, overlay, presenting, tray, ui};

/// The popover's screens. The book and the settings are windows of their own.
#[derive(Clone, PartialEq, Serialize, serde::Deserialize)]
#[serde(tag = "name", rename_all = "camelCase")]
pub enum Route {
    Main,
    Add { invite: Option<String> },
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PauseLength {
    Hour,
    UntilMorning,
    UntilResumed,
}

/// The twelve palette colors, by index, as in the UI's palette.js: the glow
/// takes them. Indices are what settings store.
const PALETTE: [u32; 12] = [
    0xF07A62, 0xE86A9A, 0x4E9BD8, 0x6FAE7C, 0x9B83DD, 0xE5A93B, 0x3FB3A8, 0xC94A5E, 0xC98B5E, 0x9DA24A, 0x6474D6, 0x7E8C99,
];

fn palette_at(index: i64) -> u32 {
    PALETTE[index.rem_euclid(PALETTE.len() as i64) as usize]
}

/// The sender of a signal to anyone sees stars in this color.
const STAR_COLOR: u32 = 0xF2C46B;
/// How long an open sign-in holds an update back.
const SIGN_IN_WAIT: Duration = Duration::from_secs(15 * 60);
/// "Рядом" holds 12 at most: the server refuses a 13th.
const MAX_CLOSE: usize = 12;

pub struct State {
    pub signed_in: bool,
    pub email: Option<String>,
    /// How the account signed in ("google.com", "apple.com", "password"), for Settings → Аккаунт.
    pub provider: Option<String>,
    pub invite_url: Option<String>,
    pub contacts: Vec<Contact>,
    pub route: Route,
    /// The contact that was just sent a signal, for "Улетело ♥".
    pub sent: Option<String>,
    sent_gen: u64,
    pub problem: Option<String>,
    /// A sign-in that did not finish, in words: the sign-in screen shows it
    /// as a block with «Написать нам» and «Скопировать отчёт».
    pub sign_in_failure: Option<String>,
    /// A short line at the popover's foot («Отчёт скопирован…»), for a moment.
    pub notice: Option<String>,
    notice_gen: u64,
    pub waiting_for_browser: bool,
    /// When the sign-in page was last opened: an update waits for it (`updates.rs`).
    waiting_since: Option<Instant>,
    /// The stream is connected. A reconnect of a few seconds (after sleep, a
    /// new network, a settings change) does not count.
    pub online: bool,
    /// No connection for a while (or none since launch): the menu says signals
    /// won't arrive. Not just `!online`, which would flash on every launch.
    pub offline: bool,
    offline_gen: u64,
    /// The device just made in Settings → Устройства: its token is shown once,
    /// so it outlives the window closing.
    pub created_device: Option<(String, String)>,
    pub settings: Settings,
    /// The hour between signals to anyone.
    anyone: AnyoneWait,
    pub anyone_sending: bool,
    /// Signed out while one is on its way: its answer is nobody's.
    anyone_gen: u64,
    last_shown: Option<Instant>,
    pending_add: Option<String>,
    reorder_gen: u64,
    pub launch_at_login: bool,
    /// The contact the book shows on the right.
    pub book_selection: Option<String>,
    /// The server said this account has computers enough (409
    /// too_many_devices): a plain socket until the next launch.
    device_refused: bool,
}

impl State {
    pub fn is_paused(&self) -> bool {
        self.settings.paused_until.is_some_and(|until| until > now_ms())
    }

    pub fn pause_text(&self) -> String {
        let Some(until) = self.settings.paused_until.filter(|_| self.is_paused()) else { return String::new() };
        if until == FOREVER {
            return tr!("Пауза, пока не снимешь");
        }
        let Some(at) = Local.timestamp_millis_opt(until).single() else { return String::new() };
        let time = at.format("%H:%M");
        if at.date_naive() == Local::now().date_naive() {
            tr!("Пауза до {time}", time = time)
        } else {
            tr!("Пауза до завтра, {time}", time = time)
        }
    }

    fn close_contacts(&self) -> Vec<Contact> {
        self.contacts.iter().filter(|c| c.is_close()).cloned().collect()
    }

    /// A contact's color is kept on the contact, so every device shows the same one.
    fn color_for(&self, contact: &Contact) -> u32 {
        palette_at(contact.color.unwrap_or(0))
    }

    /// Changes the hour of signals to anyone and keeps it for the next start.
    fn anyone(&mut self, f: impl FnOnce(&mut AnyoneWait, i64)) {
        let now = anyone_wait::clock();
        f(&mut self.anyone, now);
        self.settings.anyone_sent_at = self.anyone.sent_at(now, now_ms());
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot<'a> {
    signed_in: bool,
    email: &'a Option<String>,
    provider: &'a Option<String>,
    invite_url: &'a Option<String>,
    contacts: Vec<SnapshotContact<'a>>,
    route: &'a Route,
    sent: &'a Option<String>,
    problem: &'a Option<String>,
    sign_in_failure: &'a Option<String>,
    notice: &'a Option<String>,
    waiting_for_browser: bool,
    offline: bool,
    created_device: Option<serde_json::Value>,
    /// Without `device`: the account's uid stays out of the pages. With
    /// `anyone_sent_at` by the clock as it is now, whatever it was set to since.
    settings: Settings,
    /// When one last went to anyone from this PC, for "Улетело" (ms since the epoch).
    anyone_flew_at: Option<i64>,
    /// This PC's id in «Устройства», so its card is «это устройство».
    own_device: Option<&'a str>,
    anyone_sending: bool,
    paused: bool,
    pause_text: String,
    launch_at_login: bool,
    book_selection: &'a Option<String>,
    version: String,
    lang: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotContact<'a> {
    id: &'a str,
    label: &'a str,
    position: i64,
    close: bool,
    invite_url: &'a Option<String>,
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// App state behind the menu. Contact colors, the own signal color and all
/// settings stay on this PC: the server only knows contacts and labels.
pub struct Model {
    app: AppHandle,
    auth: Arc<Auth>,
    pub api: Api,
    stream: UnboundedSender<Cmd>,
    state: Mutex<State>,
    settings_file: PathBuf,
    /// No settings file yet: the app's first launch on this PC.
    pub first_launch: bool,
    /// Saves go to the server one after another, in the order made, and a
    /// reload waits for them: halfway through it would show a new order half-applied.
    saving: tokio::sync::Mutex<()>,
    /// Making this PC's device, changing its switches and mirroring them back
    /// go one at a time, so an old answer never undoes a newer change.
    device_lock: tokio::sync::Mutex<()>,
}

impl Model {
    pub fn new(app: AppHandle) -> Arc<Self> {
        let dir = app.path().app_data_dir().expect("app data dir");
        let _ = std::fs::create_dir_all(&dir);
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .expect("http client");
        let auth = Arc::new(Auth::new(dir.clone(), http.clone()));
        let client = format!("windows/{}", app.package_info().version);
        let settings_file = dir.join("settings.json");
        let first_launch = !settings_file.exists();
        let settings = Settings::load(&settings_file);
        if first_launch {
            // So the next launch isn't a first one too.
            settings.save(&settings_file);
        }
        crate::i18n::set(&settings.language);
        let anyone = AnyoneWait::saved(settings.anyone_sent_at, anyone_wait::clock(), now_ms());
        let (events_tx, mut events) = unbounded_channel();
        let stream = stream::spawn(auth.clone(), client.clone(), settings.takes_anyone(), events_tx);

        let model = Arc::new(Model {
            api: Api::new(auth.clone(), http, client),
            app: app.clone(),
            auth,
            stream,
            settings_file,
            first_launch,
            saving: tokio::sync::Mutex::new(()),
            device_lock: tokio::sync::Mutex::new(()),
            state: Mutex::new(State {
                signed_in: false,
                email: None,
                provider: None,
                invite_url: None,
                contacts: Vec::new(),
                route: Route::Main,
                sent: None,
                sent_gen: 0,
                problem: None,
                sign_in_failure: None,
                notice: None,
                notice_gen: 0,
                waiting_for_browser: false,
                waiting_since: None,
                online: false,
                offline: false,
                offline_gen: 0,
                created_device: None,
                settings,
                anyone,
                anyone_sending: false,
                anyone_gen: 0,
                last_shown: None,
                pending_add: None,
                reorder_gen: 0,
                launch_at_login: false,
                book_selection: None,
                device_refused: false,
            }),
        });

        let weak = Arc::downgrade(&model);
        tauri::async_runtime::spawn(async move {
            while let Some(event) = events.recv().await {
                let Some(model) = weak.upgrade() else { return };
                match event {
                    Event::Online(up) => model.connection_changed(up),
                    Event::Signal(id) => model.receive(id.as_deref()),
                    Event::Limits { seconds, opened_at } => {
                        model.update(|s| s.anyone(|wait, now| wait.told(seconds, opened_at, now)));
                    }
                    Event::AuthLost => model.sign_out_because("the stream's session can no longer be refreshed"),
                    Event::Sync => {
                        let model = model.clone();
                        tauri::async_runtime::spawn(async move {
                            drop(model.saving.lock().await);
                            model.reload().await;
                            model.mirror_own_device().await;
                        });
                    }
                    Event::Device(answer) => {
                        let model = model.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = answer.send(model.own_device().await);
                        });
                    }
                    Event::DeviceGone(id) => model.update(|s| {
                        alog!("device: this PC's {id} is gone from the account, made again at the next connect");
                        if s.settings.device.as_ref().is_some_and(|d| d.id == id) {
                            s.settings.device = None;
                        }
                    }),
                }
            }
        });

        // A pause ends by itself.
        let weak = Arc::downgrade(&model);
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                let Some(model) = weak.upgrade() else { return };
                let ended = model.read(|s| s.settings.paused_until.is_some() && !s.is_paused());
                if ended {
                    alog!("pause: over");
                    model.update(|s| s.settings.paused_until = None);
                }
            }
        });

        // After sleep the old socket is likely dead: a timer that wakes up far
        // later than it asked to means the PC was asleep. The pages get the
        // minutes as they are now, also when the clock was set back.
        let weak = Arc::downgrade(&model);
        tauri::async_runtime::spawn(async move {
            let mut last = chrono::Utc::now();
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let Some(model) = weak.upgrade() else { return };
                let now = chrono::Utc::now();
                if (now - last).num_seconds() > 30 {
                    alog!("wake: the PC was asleep about {} s, the stream restarts", (now - last).num_seconds());
                    model.restart_stream();
                }
                if (now - last).num_seconds().abs() > 30 {
                    model.update(|_| {});
                }
                last = now;
            }
        });

        let first_launch = !model.read(|s| s.settings.login_item_set_up);
        if first_launch {
            match app.autolaunch().enable() {
                Ok(()) => alog!("autostart: on, the first launch turns it on"),
                Err(e) => alog!("autostart: could not be turned on at the first launch: {e}"),
            }
            model.update(|s| s.settings.login_item_set_up = true);
        }
        let on = app.autolaunch().is_enabled().unwrap_or(false);
        alog!("autostart: {}", if on { "on" } else { "off" });
        model.update(|s| s.launch_at_login = on);
        model
    }

    // ---- state --------------------------------------------------------------

    pub fn read<R>(&self, f: impl FnOnce(&State) -> R) -> R {
        f(&self.state.lock().unwrap())
    }

    /// Changes the state, saves the settings if they changed and shows the
    /// change everywhere.
    pub fn update<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let (result, snapshot) = {
            let mut state = self.state.lock().unwrap();
            let before = state.settings.clone();
            let result = f(&mut state);
            if state.settings != before {
                state.settings.save(&self.settings_file);
            }
            (result, (self.snapshot_of(&state), tray::Look::of(&state)))
        };
        // Outside the lock: the tray waits for the main thread, which may be waiting for the lock.
        tray::refresh(&self.app, snapshot.1);
        let _ = self.app.emit("state", snapshot.0);
        result
    }

    pub fn snapshot(&self) -> serde_json::Value {
        self.snapshot_of(&self.state.lock().unwrap())
    }

    fn snapshot_of(&self, s: &State) -> serde_json::Value {
        let (now, wall) = (anyone_wait::clock(), now_ms());
        let snapshot = Snapshot {
            signed_in: s.signed_in,
            email: &s.email,
            provider: &s.provider,
            invite_url: &s.invite_url,
            contacts: s
                .contacts
                .iter()
                .map(|c| SnapshotContact { id: &c.id, label: &c.label, position: c.position, close: c.is_close(), invite_url: &c.invite_url })
                .collect(),
            route: &s.route,
            sent: &s.sent,
            problem: &s.problem,
            sign_in_failure: &s.sign_in_failure,
            notice: &s.notice,
            waiting_for_browser: s.waiting_for_browser,
            offline: s.offline,
            created_device: s.created_device.as_ref().map(|(name, token)| serde_json::json!({ "name": name, "token": token })),
            settings: Settings { device: None, anyone_sent_at: s.anyone.sent_at(now, wall), ..s.settings.clone() },
            anyone_flew_at: s.anyone.flew_at(now, wall),
            own_device: s.settings.device.as_ref().map(|d| d.id.as_str()),
            anyone_sending: s.anyone_sending,
            paused: s.is_paused(),
            pause_text: s.pause_text(),
            launch_at_login: s.launch_at_login,
            book_selection: &s.book_selection,
            version: self.version(),
            lang: crate::i18n::lang(),
        };
        serde_json::to_value(snapshot).unwrap_or_default()
    }

    pub fn version(&self) -> String {
        self.app.package_info().version.to_string()
    }

    /// The popover's line at its foot, gone after 5 seconds.
    pub fn notify(self: &Arc<Self>, text: String) {
        let gen = self.update(|s| {
            s.notice = Some(text);
            s.notice_gen += 1;
            s.notice_gen
        });
        let model = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            model.update(|s| {
                if s.notice_gen == gen {
                    s.notice = None;
                }
            });
        });
    }

    // ---- session ------------------------------------------------------------

    pub fn start(self: &Arc<Self>) {
        let Some(session) = self.auth.session() else {
            alog!("start: signed out");
            return;
        };
        alog!("start: signed in as {}", session.uid);
        self.update(|s| {
            s.signed_in = true;
            s.email = session.email.clone();
        });
        // The stream reloads the contacts once it is connected.
        let _ = self.stream.send(Cmd::Start);
        let online = self.read(|s| s.online);
        self.connection_changed(online);
    }

    pub fn restart_stream(&self) {
        let _ = self.stream.send(Cmd::Restart);
    }

    pub async fn reload(&self) {
        let result: Result<_> = async { Ok((self.api.me().await?, self.api.contacts().await?)) }.await;
        // The calls above refreshed the ID token, which says how the account signed in.
        let provider = self.auth.provider();
        match result {
            Ok((me, contacts)) => self.update(|s| {
                alog!("reload: {} contacts, {} close", contacts.len(), contacts.iter().filter(|c| c.is_close()).count());
                let _ = me.uid;
                s.provider = provider;
                s.invite_url = Some(me.invite_url);
                s.contacts = contacts;
                s.problem = None;
            }),
            Err(e) if e.ends_session() => {
                alog!("reload: the session ended: {e:?}");
                self.sign_out_because("the session ended at a reload");
            }
            Err(e) => {
                alog!("reload failed: {e:?}");
                self.update(|s| s.problem = Some(tr!("Нет связи с сервером. Попробуем ещё раз чуть позже.")));
            }
        }
    }

    fn connection_changed(self: &Arc<Self>, up: bool) {
        let gen = self.update(|s| {
            s.offline_gen += 1;
            if up && s.offline {
                alog!("connection: back");
            }
            if up {
                s.online = true;
                s.offline = false;
            }
            s.offline_gen
        });
        if !up {
            let model = self.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(5)).await;
                model.update(|s| {
                    if s.offline_gen == gen {
                        if s.signed_in && !s.offline {
                            alog!("connection: none for 5 s, the popover says signals won't arrive");
                        }
                        s.online = false;
                        s.offline = s.signed_in;
                    }
                });
            });
        }
    }

    // ---- signals ------------------------------------------------------------

    pub fn send(self: &Arc<Self>, contact_id: &str) {
        let Some((color, gen, count, calm)) = self.update(|s| {
            let contact = s.contacts.iter().find(|c| c.id == contact_id)?.clone();
            s.sent = Some(contact.id.clone());
            s.sent_gen += 1;
            s.settings.last_sent.insert(contact.id.clone(), now_ms());
            Some((s.color_for(&contact), s.sent_gen, s.settings.emoji_count, s.settings.calm))
        }) else {
            alog!("signal: to {contact_id}: no such contact here");
            return;
        };
        alog!("signal: to {contact_id}");
        let model = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            model.update(|s| {
                if s.sent_gen == gen {
                    s.sent = None;
                }
            });
        });
        // The sender sees the glow too, in the contact's color: silent, and even on pause.
        overlay::play(&self.app, color, overlay::Emoji::Warm, count, calm, false);
        let model = self.clone();
        let id = contact_id.to_string();
        tauri::async_runtime::spawn(async move {
            let result = model.api.signal(&id).await;
            match &result {
                Ok(()) => alog!("signal: to {id}: sent"),
                Err(e) => alog!("signal: to {id}: not sent: {e:?}"),
            }
            match result {
                Ok(()) => model.update(|s| s.problem = None),
                Err(e) if e.ends_session() => {
                    model.sign_out_because("a signal found the session ended");
                    model.update(|s| s.problem = Some(tr!("Нужно войти заново")));
                }
                Err(Error::Network) => model.update(|s| {
                    s.sent = None;
                    s.problem = Some(tr!("Не улетело, проверь интернет"));
                }),
                // The server's own reason: a login it refused, or a person
                // removed from the book on another device (then gone here too).
                Err(e) => {
                    if e.status() == 404 {
                        model.reload().await;
                    }
                    model.update(|s| {
                        s.sent = None;
                        s.problem = Some(e.message());
                    });
                }
            }
        });
    }

    /// "Кому-нибудь на свете": one random person online who takes them. The
    /// server spends the hour on the try and accepts it even with nobody
    /// online, so "Улетело" is all the sender ever learns.
    pub fn send_to_anyone(self: &Arc<Self>) {
        let started_at = anyone_wait::clock();
        let go = self.update(|s| {
            if s.anyone.waits(started_at) || s.anyone_sending {
                return None;
            }
            s.anyone_sending = true;
            s.anyone_gen += 1;
            Some(s.anyone_gen)
        });
        let Some(gen) = go else {
            alog!("signal: to anyone: not now (one went this hour, or one is on its way)");
            return;
        };
        alog!("signal: to anyone");
        let model = self.clone();
        tauri::async_runtime::spawn(async move {
            let result = model.api.signal_anyone().await;
            match &result {
                Ok(()) => alog!("signal: to anyone: sent"),
                Err(e) => alog!("signal: to anyone: not sent: {e:?}"),
            }
            let calm = model.read(|s| s.settings.calm);
            // What `limits` said meanwhile is in `anyone` already; a failure
            // leaves that as it is.
            let own = model.update(|s| {
                if s.anyone_gen != gen {
                    return false;
                }
                s.anyone_sending = false;
                match &result {
                    Ok(()) => s.anyone(|wait, now| wait.accepted(started_at, now)),
                    // Sent from another device this hour: the server says how
                    // much of the hour is left.
                    Err(e) if e.status() == 429 => {
                        let retry_after = if let Error::TooMany(secs) = e { *secs } else { None };
                        s.anyone(|wait, now| wait.refused(retry_after, now));
                    }
                    Err(_) => return true,
                }
                s.problem = None;
                true
            });
            if !own {
                return;
            }
            match result {
                Ok(()) => {
                    overlay::play(&model.app, STAR_COLOR, overlay::Emoji::Stars, settings::DEFAULT_EMOJI_COUNT, calm, false);
                }
                Err(e) if e.ends_session() => {
                    model.sign_out_because("a signal to anyone found the session ended");
                    model.update(|s| s.problem = Some(tr!("Нужно войти заново")));
                }
                Err(e) if e.status() == 429 => {}
                Err(Error::Network) => model.update(|s| s.problem = Some(tr!("Не улетело, проверь интернет"))),
                Err(e) => model.update(|s| s.problem = Some(e.message())),
            }
        });
    }

    /// `id`: the server's event id, for the log.
    fn receive(&self, id: Option<&str>) {
        let skipped = self.update(|s| {
            if s.is_paused() {
                return Some("paused");
            }
            if !s.settings.receive_here {
                return Some("this PC does not receive");
            }
            // Not shown, and not saved for later: a signal is about the moment.
            if s.settings.quiet_when_presenting && presenting::now() {
                return Some("something is full screen");
            }
            // The server lets one signal per sender through each second; a rarer
            // glow is this PC's own choice, and the ones in between are not shown.
            if s.last_shown.is_some_and(|at| at.elapsed().as_secs_f64() < s.settings.min_gap) {
                return Some("sooner than the gap set in Settings");
            }
            s.last_shown = Some(Instant::now());
            None
        });
        let id = id.unwrap_or("?");
        match skipped {
            None => {
                alog!("signal: received {id}, shown");
                self.play_effect();
            }
            Some(why) => alog!("signal: received {id}, not shown: {why}"),
        }
    }

    /// The incoming-signal effect, also used by "Показать, как это выглядит".
    pub fn play_effect(&self) {
        let (color, count, calm, sound) =
            self.read(|s| (palette_at(s.settings.my_color), s.settings.emoji_count, s.settings.calm, s.settings.sound));
        overlay::play(&self.app, color, overlay::Emoji::Warm, count, calm, sound);
        tray::flash(&self.app, color);
    }

    // ---- pause --------------------------------------------------------------

    pub fn pause(&self, length: PauseLength) {
        let until = match length {
            PauseLength::Hour => now_ms() + 3_600_000,
            PauseLength::UntilMorning => {
                let now = Local::now();
                let today8 = now.with_hour(8).and_then(|t| t.with_minute(0)).and_then(|t| t.with_second(0)).unwrap_or(now);
                let at = if today8 > now { today8 } else { today8 + chrono::Duration::days(1) };
                at.timestamp_millis()
            }
            PauseLength::UntilResumed => FOREVER,
        };
        match length {
            PauseLength::UntilResumed => alog!("pause: until resumed"),
            _ => alog!("pause: until {}", Local.timestamp_millis_opt(until).single().map(|t| t.format("%Y-%m-%d %H:%M %:z").to_string()).unwrap_or_default()),
        }
        self.update(|s| s.settings.paused_until = Some(until));
    }

    pub fn resume(&self) {
        alog!("pause: lifted by hand");
        self.update(|s| s.settings.paused_until = None);
    }

    // ---- contacts -----------------------------------------------------------

    pub async fn add_contact(&self, code: &str, label: &str, color: i64, close: bool) -> Result<String> {
        alog!("contacts: adding by code {}, close {close}, color {color}", crate::applog::code(code));
        let mut contact = self.api.add_contact(code, label, close, color).await.inspect_err(|e| alog!("contacts: not added: {e:?}"))?;
        contact.color.get_or_insert(color);
        let id = contact.id.clone();
        alog!("contacts: added {id}");
        self.update(|s| s.contacts.push(contact));
        Ok(id)
    }

    pub async fn update_contact(&self, id: &str, label: &str, color: i64) -> Result<()> {
        let current = self.read(|s| s.contacts.iter().find(|c| c.id == id).cloned());
        let Some(current) = current else { return Err(Error::Status(404, String::new())) };
        let label_changed = label != current.label;
        let color_changed = current.color != Some(color);
        if label_changed || color_changed {
            alog!("contacts: {id}:{}{}", if label_changed { " renamed" } else { "" }, if color_changed { format!(" color {color}") } else { String::new() });
            let _guard = self.saving.lock().await;
            self.api
                .update_contact(id, label_changed.then_some(label), None, None, color_changed.then_some(color))
                .await
                .inspect_err(|e| alog!("contacts: {id}: not saved: {e:?}"))?;
        }
        self.update(|s| {
            if let Some(c) = s.contacts.iter_mut().find(|c| c.id == id) {
                c.label = label.to_string();
                c.color = Some(color);
            }
        });
        Ok(())
    }

    /// Into "Рядом" or out of it: shown at once, saved behind.
    pub fn set_close(self: &Arc<Self>, id: &str, close: bool) {
        alog!("contacts: {id}: {}", if close { "into «Рядом»" } else { "out of «Рядом»" });
        self.update(|s| {
            if let Some(c) = s.contacts.iter_mut().find(|c| c.id == id) {
                c.close = Some(close);
            }
        });
        let model = self.clone();
        let id = id.to_string();
        tauri::async_runtime::spawn(async move {
            let guard = model.saving.lock().await;
            if let Err(err) = model.api.update_contact(&id, None, None, Some(close), None).await {
                alog!("contacts: {id}: «Рядом» not saved: {err:?}");
                drop(guard);
                let full = matches!(&err, Error::Status(409, text) if text == "too_many_close");
                let problem = if full { err.message() } else { tr!("Не получилось сохранить") };
                model.update(|s| s.problem = Some(problem));
                model.reload().await;
            }
        });
    }

    pub async fn remove(&self, id: &str) -> Result<()> {
        alog!("contacts: removing {id}");
        self.api.delete_contact(id).await.inspect_err(|e| alog!("contacts: {id}: not removed: {e:?}"))?;
        self.update(|s| {
            s.contacts.retain(|c| c.id != id);
            s.settings.last_sent.remove(id);
            if s.book_selection.as_deref() == Some(id) {
                s.book_selection = None;
            }
        });
        Ok(())
    }

    /// Puts a close contact in the target's circle, the others shift.
    pub fn move_circle(self: &Arc<Self>, id: &str, target: &str) {
        let mut close = self.read(|s| s.close_contacts());
        let (Some(from), Some(to)) = (close.iter().position(|c| c.id == id), close.iter().position(|c| c.id == target)) else {
            return;
        };
        if from == to {
            return;
        }
        let person = close.remove(from);
        close.insert(to, person);
        self.reorder_close(close);
    }

    /// A drag in the book: into "Рядом" at this place among the circles,
    /// or out of it with None.
    pub fn place(self: &Arc<Self>, id: &str, close_at: Option<usize>) {
        let Some(contact) = self.read(|s| s.contacts.iter().find(|c| c.id == id).cloned()) else { return };
        let Some(index) = close_at else {
            if contact.is_close() {
                self.set_close(id, false);
            }
            return;
        };
        if !contact.is_close() {
            // "Рядом" is full: the book says so and asks for nothing.
            if self.read(|s| s.close_contacts().len()) >= MAX_CLOSE {
                return;
            }
            self.set_close(id, true);
        }
        let (mut close, person) = self.read(|s| {
            (s.close_contacts().into_iter().filter(|c| c.id != id).collect::<Vec<_>>(), s.contacts.iter().find(|c| c.id == id).cloned())
        });
        let Some(person) = person else { return };
        let at = index.min(close.len());
        close.insert(at, person);
        self.reorder_close(close);
    }

    /// Shown at once; saved a moment after the last change, so a drag across
    /// several circles is one save.
    fn reorder_close(self: &Arc<Self>, close: Vec<Contact>) {
        let gen = self.update(|s| {
            // The close ones keep their slots in the whole list, in the new order.
            let slots: Vec<usize> = (0..s.contacts.len()).filter(|&i| s.contacts[i].is_close()).collect();
            for (slot, person) in slots.into_iter().zip(close) {
                s.contacts[slot] = person;
            }
            s.reorder_gen += 1;
            s.reorder_gen
        });
        let model = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(700)).await;
            if model.read(|s| s.reorder_gen) == gen {
                model.save_positions().await;
            }
        });
    }

    async fn save_positions(self: &Arc<Self>) {
        let guard = self.saving.lock().await;
        let updates = self.update(|s| {
            let mut updates = Vec::new();
            for (index, contact) in s.contacts.iter_mut().enumerate() {
                if contact.position != index as i64 {
                    contact.position = index as i64;
                    updates.push((contact.id.clone(), index as i64));
                }
            }
            updates
        });
        if !updates.is_empty() {
            alog!("contacts: reordered, {} moved: {}", updates.len(), updates.iter().map(|(id, at)| format!("{id}→{at}")).collect::<Vec<_>>().join(" "));
        }
        for (id, position) in updates {
            if let Err(e) = self.api.update_contact(&id, None, Some(position), None, None).await {
                alog!("contacts: the order not saved: {e:?}");
                drop(guard);
                self.update(|s| s.problem = Some(tr!("Не получилось сохранить порядок")));
                self.reload().await;
                return;
            }
        }
    }

    /// The code of an invite link on the clipboard, unless it is this user's own.
    pub fn pasted_invite(&self, clipboard: Option<String>) -> Option<String> {
        let code = invite_id(&clipboard?)?;
        let bare = |code: &str| code.to_uppercase().replace('-', "");
        let own = self.read(|s| s.invite_url.clone()).and_then(|url| invite_id(&url));
        if own.is_some_and(|own| bare(&own) == bare(&code)) {
            alog!("clipboard: holds the own invite {}, not offered", crate::applog::code(&code));
            return None;
        }
        alog!("clipboard: holds an invite {}", crate::applog::code(&code));
        Some(code)
    }

    // ---- links --------------------------------------------------------------

    /// `via`: how the link came, for the log (launch, deep-link, second launch, clipboard).
    pub fn handle_url(self: &Arc<Self>, link: &str, via: &str) {
        alog!("link via {via}: {}", crate::applog::redact(link));
        let Ok(url) = url::Url::parse(link) else {
            alog!("link: not a URL");
            return;
        };
        if !config::URL_SCHEMES.contains(&url.scheme()) {
            return;
        }
        match url.host_str() {
            Some("add") => {
                // The whole link, not the path: its leading "/" would leave an empty id.
                let Some(invite) = invite_id(link) else { return };
                self.update(|s| {
                    if s.signed_in {
                        s.route = Route::Add { invite: Some(invite) };
                    } else {
                        s.pending_add = Some(invite);
                    }
                });
                ui::show_popover(&self.app, None);
            }
            Some("signin") => {
                // The browser can hand over the same link twice (the page's own
                // redirect, then its "back" button, or a restored tab): the first
                // one signs in and uses up the state, so a late copy is no news.
                if self.read(|s| s.signed_in && !s.waiting_for_browser) {
                    alog!("signin: already signed in and not waiting: a late copy of the link, ignored");
                    return;
                }
                let model = self.clone();
                tauri::async_runtime::spawn(async move {
                    match model.auth.complete_sign_in(&url).await {
                        Ok(()) => {
                            alog!("signin: done");
                            model.did_sign_in();
                        }
                        // Unless it's a copy that lost the race to the first one.
                        Err(e) => model.update(|s| {
                            if !s.signed_in {
                                alog!("signin: failed: {e:?}");
                                s.sign_in_failure = Some(e.sign_in_reason());
                            } else {
                                alog!("signin: a copy that lost the race ({e:?}), ignored");
                            }
                        }),
                    }
                    model.update(|s| {
                        s.waiting_for_browser = false;
                        s.waiting_since = None;
                    });
                    ui::show_popover(&model.app, None);
                });
            }
            other => alog!("link: unknown kind {}", other.unwrap_or("(none)")),
        }
    }

    // ---- account ------------------------------------------------------------

    /// Google, Apple and email all happen on the site's /signin/ page.
    pub fn sign_in_in_browser(&self) {
        self.update(|s| {
            s.problem = None;
            s.sign_in_failure = None;
            s.waiting_for_browser = true;
            s.waiting_since = Some(Instant::now());
        });
        let url = self.auth.sign_in_url();
        match self.app.opener().open_url(url, None::<&str>) {
            Ok(()) => alog!("signin: asked the browser to open the sign-in page"),
            Err(e) => {
                alog!("signin: the browser did not open: {e}");
                self.update(|s| {
                    s.waiting_for_browser = false;
                    s.waiting_since = None;
                    s.sign_in_failure = Some(tr!("Браузер не открылся."));
                });
            }
        }
    }

    /// The sign-in page was opened in the last 15 minutes and has not come
    /// back: an update now would restart the app and lose its one-time key.
    pub fn signing_in(&self) -> bool {
        self.read(|s| s.waiting_for_browser && s.waiting_since.is_some_and(|at| at.elapsed() < SIGN_IN_WAIT))
    }

    pub fn open_sign_in_methods(&self) {
        if let Err(e) = self.app.opener().open_url(config::SIGN_IN_METHODS, None::<&str>) {
            alog!("account: the sign-in methods page did not open: {e}");
        }
    }

    fn did_sign_in(self: &Arc<Self>) {
        self.update(|s| {
            s.problem = None;
            s.sign_in_failure = None;
        });
        self.start();
        self.update(|s| {
            s.route = match s.pending_add.take() {
                Some(invite) => Route::Add { invite: Some(invite) },
                None => Route::Main,
            };
        });
    }

    /// «Выйти»: this PC leaves the account's devices first (best effort, while
    /// the session still works), then signs out.
    pub async fn sign_out_here(&self) {
        alog!("account: sign out by hand");
        let _ = self.stream.send(Cmd::Stop);
        let _guard = self.device_lock.lock().await;
        let device = self.update(|s| s.settings.device.take());
        if let Some(device) = device {
            match tokio::time::timeout(Duration::from_secs(10), self.api.delete_device(&device.id)).await {
                Ok(Ok(())) => alog!("device: this PC's {} left the account", device.id),
                Ok(Err(e)) => alog!("device: this PC's {} could not leave the account: {e:?}", device.id),
                Err(_) => alog!("device: this PC's {} could not leave the account: no answer in 10 s", device.id),
            }
        }
        self.sign_out();
    }

    /// The session ended by itself (a refresh refused): signed out, and why in the log.
    pub fn sign_out_because(&self, why: &str) {
        alog!("account: signed out: {why}");
        self.sign_out();
    }

    /// Also when the session ends by itself: then the device stays remembered,
    /// and the same account signing in again goes on with it (another
    /// account makes its own).
    pub fn sign_out(&self) {
        let _ = self.stream.send(Cmd::Stop);
        self.auth.sign_out();
        self.update(|s| {
            s.device_refused = false;
            s.anyone_gen += 1;
            s.anyone_sending = false;
            s.anyone(|wait, _| *wait = AnyoneWait::default());
            s.offline_gen += 1;
            s.offline = false;
            s.online = false;
            s.created_device = None;
            s.signed_in = false;
            s.email = None;
            s.provider = None;
            s.invite_url = None;
            s.contacts.clear();
            s.route = Route::Main;
            s.book_selection = None;
        });
        ui::close_windows(&self.app);
    }

    pub async fn delete_account(&self) -> Result<()> {
        alog!("account: delete asked");
        self.api.delete_me().await.inspect_err(|e| alog!("account: not deleted: {e:?}"))?;
        alog!("account: deleted");
        // Nothing of the old account carries over to the next one on this PC:
        // not when it last sent, not a pause (nor the hour of "Кому-нибудь":
        // signing out clears it).
        self.update(|s| {
            s.settings.last_sent.clear();
            s.settings.paused_until = None;
            // Gone with the account.
            s.settings.device = None;
        });
        self.sign_out();
        Ok(())
    }

    pub fn set_launch_at_login(&self, on: bool) {
        let autolaunch = self.app.autolaunch();
        let result = if on { autolaunch.enable() } else { autolaunch.disable() };
        let now = autolaunch.is_enabled().unwrap_or(false);
        match &result {
            Ok(()) => alog!("autostart: turned {} by hand, now {}", if on { "on" } else { "off" }, if now { "on" } else { "off" }),
            Err(e) => alog!("autostart: could not be turned {}: {e}", if on { "on" } else { "off" }),
        }
        self.update(|s| {
            if result.is_err() {
                s.problem = Some(tr!("Windows не дал поменять автозапуск"));
            }
            s.launch_at_login = now;
        });
    }

    /// Autostart can also be switched off outside the app (Task Manager, Settings).
    pub fn read_launch_at_login(&self) {
        let on = self.app.autolaunch().is_enabled().unwrap_or(false);
        if self.read(|s| s.launch_at_login) != on {
            alog!("autostart: changed outside the app, now {}", if on { "on" } else { "off" });
            self.update(|s| s.launch_at_login = on);
        }
    }

    /// Shown at once; with a device, saved on it behind, and put back if that fails.
    pub fn set_accept_anyone(self: &Arc<Self>, on: bool) {
        let (before, anyone) = self.update(|s| {
            let before = s.settings.accept_anyone;
            s.settings.accept_anyone = on;
            (before, s.settings.takes_anyone())
        });
        let _ = self.stream.send(Cmd::Anyone(anyone));
        self.save_switch(own_device::anyone_change(on), move |s| s.settings.accept_anyone = before);
    }

    pub fn set_receive_here(self: &Arc<Self>, on: bool) {
        let (before, anyone) = self.update(|s| {
            let before = s.settings.receive_here;
            s.settings.receive_here = on;
            (before, s.settings.takes_anyone())
        });
        let _ = self.stream.send(Cmd::Anyone(anyone));
        self.save_switch(own_device::receive_change(on), move |s| s.settings.receive_here = before);
    }

    // ---- this PC as a device ------------------------------------------------

    /// The id for the socket: the remembered one, or one made now. None: a
    /// plain socket (signed out, the account has computers enough, or making
    /// it failed: then it is tried again at the next connect).
    async fn own_device(&self) -> Option<String> {
        let uid = self.auth.session()?.uid;
        let _guard = self.device_lock.lock().await;
        let known = self.update(|s| {
            // Another account's, left from before.
            if s.settings.device.as_ref().is_some_and(|d| d.uid != uid) {
                s.settings.device = None;
            }
            s.settings.device.clone()
        });
        let device = match known {
            Some(device) => device,
            None => {
                if self.read(|s| s.device_refused) {
                    return None;
                }
                let name = own_device::name(std::env::var("COMPUTERNAME").ok());
                match self.api.make_own_device(&name).await {
                    Ok(made) => {
                        alog!("device: this PC made as {}", made.id);
                        let device = OwnDevice { uid, id: made.id, settled: false };
                        self.update(|s| s.settings.device = Some(device.clone()));
                        device
                    }
                    Err(Error::Status(409, code)) if code == "too_many_devices" => {
                        alog!("device: the account has computers enough, a plain socket until the next launch");
                        self.update(|s| s.device_refused = true);
                        return None;
                    }
                    Err(e) => {
                        alog!("device: this PC could not be made: {e:?}, a plain socket for now");
                        return None;
                    }
                }
            }
        };
        if device.settled {
            return Some(device.id);
        }
        // Made just now (or the carrying failed last time): the switches as
        // they are here go over to it, once.
        let (receive, anyone) = self.read(|s| (s.settings.receive_here, s.settings.accept_anyone));
        if let Err(e) = self.api.change_device(&device.id, own_device::carry_over(receive, anyone)).await {
            alog!("device: the switches did not go over to {}: {e:?}", device.id);
            if e.status() == 404 {
                self.forget_device(&device.id);
            }
            return None;
        }
        alog!("device: the switches went over to {} (receive {receive}, anyone {anyone})", device.id);
        self.update(|s| {
            if let Some(d) = s.settings.device.as_mut().filter(|d| d.id == device.id) {
                d.settled = true;
            }
        });
        Some(device.id)
    }

    fn forget_device(&self, id: &str) {
        alog!("device: {id} forgotten here");
        self.update(|s| {
            if s.settings.device.as_ref().is_some_and(|d| d.id == id) {
                s.settings.device = None;
            }
        });
    }

    fn settled_device(&self) -> Option<String> {
        self.read(|s| s.settings.device.as_ref().filter(|d| d.settled).map(|d| d.id.clone()))
    }

    /// A switch changed here goes to the device (after any change still on its
    /// way). Without a device it stays local: a device made later gets it.
    fn save_switch(self: &Arc<Self>, change: serde_json::Value, put_back: impl FnOnce(&mut State) + Send + 'static) {
        let model = self.clone();
        tauri::async_runtime::spawn(async move {
            let guard = model.device_lock.lock().await;
            let Some(id) = model.settled_device() else { return };
            match model.api.change_device(&id, change).await {
                Ok(device) => model.mirror(&device),
                // Removed from another app: made again, with the switches as they are here.
                Err(e) if e.status() == 404 => {
                    model.forget_device(&id);
                    drop(guard);
                    model.restart_stream();
                }
                Err(e) => {
                    alog!("device: a switch not saved on {id}: {e:?}, put back");
                    let anyone = model.update(|s| {
                        put_back(s);
                        s.problem = Some(save_problem(&e));
                        s.settings.takes_anyone()
                    });
                    let _ = model.stream.send(Cmd::Anyone(anyone));
                }
            }
        });
    }

    /// The device's two switches into the local copy, which shows before the
    /// list comes and works without a device. The caller holds `device_lock`.
    fn mirror(&self, device: &Device) {
        let Ok(entry) = serde_json::to_value(device) else { return };
        let (receive, anyone) = own_device::switches(&entry);
        let changed = self.update(|s| {
            if !s.settings.device.as_ref().is_some_and(|d| d.settled && d.id == device.id) {
                return None;
            }
            let before = s.settings.takes_anyone();
            if receive.is_some_and(|r| r != s.settings.receive_here) || anyone.is_some_and(|a| a != s.settings.accept_anyone) {
                alog!("device: the switches changed elsewhere: receive {receive:?}, anyone {anyone:?}");
            }
            if let Some(receive) = receive {
                s.settings.receive_here = receive;
            }
            if let Some(anyone) = anyone {
                s.settings.accept_anyone = anyone;
            }
            let after = s.settings.takes_anyone();
            (after != before).then_some(after)
        });
        if let Some(anyone) = changed {
            let _ = self.stream.send(Cmd::Anyone(anyone));
        }
    }

    /// At every connect and `sync`: another app may have changed the switches.
    /// Skipped while a change made here is on its way.
    async fn mirror_own_device(&self) {
        let Some(id) = self.settled_device() else { return };
        let Ok(_guard) = self.device_lock.try_lock() else { return };
        if let Ok(list) = self.api.devices().await {
            if let Some(device) = list.iter().find(|d| d.id == id) {
                self.mirror(device);
            }
        }
    }

    /// GET /v1/devices for «Устройства», mirroring this PC's entry.
    pub async fn devices(&self) -> Result<Vec<Device>> {
        let guard = self.device_lock.try_lock().ok();
        let list = self.api.devices().await?;
        if guard.is_some() {
            if let Some(device) = self.settled_device().and_then(|id| list.iter().find(|d| d.id == id)) {
                self.mirror(device);
            }
        }
        Ok(list)
    }

    /// A change from a device's card; this PC's own is mirrored here too.
    pub async fn change_device(&self, id: &str, change: serde_json::Value) -> Result<Device> {
        let own = self.read(|s| s.settings.device.as_ref().is_some_and(|d| d.id == id));
        let _guard = if own { Some(self.device_lock.lock().await) } else { None };
        let device = self.api.change_device(id, change).await?;
        if own {
            self.mirror(&device);
        }
        Ok(device)
    }

    /// Everything in the language just chosen: the tray at once, the pages
    /// reload when they see `lang` change.
    pub fn set_language(&self, choice: &str) {
        crate::i18n::set(choice);
        self.update(|s| s.settings.language = choice.to_string());
        crate::ui::retitle(&self.app);
    }

    pub fn set_route(&self, route: Route) {
        self.update(|s| s.route = route);
    }
}

/// A change that did not save: the limit's own words, or «Не получилось сохранить».
pub fn save_problem(e: &Error) -> String {
    match e {
        Error::TooMany(_) | Error::SignedOut | Error::Network => e.message(),
        _ => tr!("Не получилось сохранить"),
    }
}

/// The code from an invite link (or the bare code), as typed.
pub fn invite_id(text: &str) -> Option<String> {
    let mut text = text.trim().to_string();
    for marker in ["/i/", "lovearound://add/", "needed://add/"] {
        if let Some(at) = text.rfind(marker) {
            text = text[at + marker.len()..].to_string();
        }
    }
    // The link ends at a space, a new line or a dot after it in a message:
    // "…/i/GSSV7-A33HN.", "…/i/GSSV7-A33HN\nДобавь меня…".
    let text = text.split(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace()).next().unwrap_or("");
    let text = text.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    // 10 characters of the server's alphabet, dashes anywhere (`GSSV7-A33HN`).
    // The server never says whether a code is taken, so this is the only
    // check a typo gets: no 0, 1, I, L, O or U.
    const ALPHABET: &str = "23456789ABCDEFGHJKMNPQRSTVWXYZ";
    let code: String = text.to_uppercase().chars().filter(|&c| c != '-').collect();
    (code.chars().count() == 10 && code.chars().all(|c| ALPHABET.contains(c))).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::invite_id;

    #[test]
    fn invite_codes() {
        assert_eq!(invite_id("https://lovearound.me/i/GSSV7-A33HN").as_deref(), Some("GSSV7-A33HN"));
        assert_eq!(invite_id("lovearound://add/GSSV7-A33HN").as_deref(), Some("GSSV7-A33HN"));
        assert_eq!(invite_id("needed://add/gssv7a33hn").as_deref(), Some("gssv7a33hn"));
        assert_eq!(invite_id(" lovearound.me/i/GSSV7A33HN?x=1 ").as_deref(), Some("GSSV7A33HN"));
        assert_eq!(invite_id("Вот: https://lovearound.me/i/GSSV7-A33HN.").as_deref(), Some("GSSV7-A33HN"));
        assert_eq!(invite_id("lovearound.me/i/GSSV7-A33HN, жду!").as_deref(), Some("GSSV7-A33HN"));
        assert_eq!(invite_id("https://lovearound.me/i/GSSV7-A33HN\nДобавь меня").as_deref(), Some("GSSV7-A33HN"));
        assert_eq!(invite_id("«GSSV7-A33HN»").as_deref(), Some("GSSV7-A33HN"));
        assert_eq!(invite_id("K7Q0M-9XWPA"), None);
        assert_eq!(invite_id("hello"), None);
    }
}
