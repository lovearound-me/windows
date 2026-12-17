use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;
use tokio::time::{interval_at, sleep, sleep_until, Instant, MissedTickBehavior};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message};

use crate::auth::Auth;
use crate::{anyone_wait, config, own_device};

pub enum Cmd {
    Start,
    Stop,
    /// After sleep or a network change the old socket is likely dead.
    Restart,
    /// Take signals to anyone too: a plain socket reconnects with the new
    /// choice; a device's socket has the device's own.
    Anyone(bool),
}

pub enum Event {
    /// True once the server said "ready" on the current socket, false when it is gone.
    Online(bool),
    /// The address book may have changed: on every (re)connect, since events
    /// could be missed while offline, and on a "sync" hint from the server.
    Sync,
    /// A signal, with the server's event id when it gave one.
    Signal(Option<String>),
    /// `limits`: how long until the next signal to anyone, and when the socket
    /// that says so was opened (`anyone_wait::clock`).
    Limits { seconds: u64, opened_at: i64 },
    AuthLost,
    /// Before each connect: this PC's device id, made first if there is none
    /// yet; None for a plain socket.
    Device(oneshot::Sender<Option<String>>),
    /// The handshake refused this device id (400): it is no computer of the
    /// account any more. The next connect makes the device again.
    DeviceGone(String),
}

/// How a socket's life ended.
enum End {
    Stopped,
    Restart,
    AuthLost,
    /// Why, for the log.
    Failed(&'static str),
}

/// WS /v1/stream: incoming events, reconnecting with backoff. Runs as one
/// task; commands go in, events come out.
pub fn spawn(auth: Arc<Auth>, client: String, anyone: bool, events: UnboundedSender<Event>) -> UnboundedSender<Cmd> {
    let (tx, rx) = unbounded_channel();
    tauri::async_runtime::spawn(run(auth, client, anyone, events, rx));
    tx
}

async fn run(auth: Arc<Auth>, client: String, mut anyone: bool, events: UnboundedSender<Event>, mut cmds: UnboundedReceiver<Cmd>) {
    let mut running = false;
    let mut backoff = 1.0f64;
    // The server turned the last handshake down: the cached token is stale.
    let mut refresh = false;
    // Failures in a row: the log takes the first and every tenth.
    let mut failures = 0u32;
    loop {
        if !running {
            match cmds.recv().await {
                Some(Cmd::Start) => {
                    running = true;
                    backoff = 1.0;
                }
                Some(Cmd::Anyone(a)) => anyone = a,
                Some(_) => {}
                None => return,
            }
            continue;
        }
        let end = socket(&auth, &client, &mut anyone, &mut refresh, &mut backoff, &events, &mut cmds).await;
        let _ = events.send(Event::Online(false));
        // 1 again: this socket got "ready" (or it was the first try).
        if backoff == 1.0 {
            failures = 0;
        }
        match end {
            // A long outage: the first failure and every tenth, each with its wait.
            End::Failed(why) => {
                if failures % 10 == 0 {
                    alog!("stream: closed or failed: {why} ({} in a row), again in {backoff:.0} s", failures + 1);
                }
                failures += 1;
            }
            End::Stopped => alog!("stream: stopped"),
            End::Restart => alog!("stream: restarting"),
            End::AuthLost => alog!("stream: sign-in lost"),
        }
        match end {
            End::Stopped => running = false,
            End::Restart => backoff = 1.0,
            End::AuthLost => {
                let _ = events.send(Event::AuthLost);
                running = false;
            }
            End::Failed(_) => {
                let delay = backoff;
                backoff = (backoff * 2.0).min(60.0);
                tokio::select! {
                    _ = sleep(Duration::from_secs_f64(delay)) => {}
                    cmd = cmds.recv() => match cmd {
                        Some(Cmd::Stop) | None => running = false,
                        Some(Cmd::Anyone(a)) => { anyone = a; backoff = 1.0 }
                        Some(_) => backoff = 1.0,
                    }
                }
            }
        }
    }
}

async fn socket(
    auth: &Auth,
    client: &str,
    anyone: &mut bool,
    refresh: &mut bool,
    backoff: &mut f64,
    events: &UnboundedSender<Event>,
    cmds: &mut UnboundedReceiver<Cmd>,
) -> End {
    // This PC's device, made first if need be (the model answers; meanwhile a
    // command may come).
    let (ask, answer) = oneshot::channel();
    if events.send(Event::Device(ask)).is_err() {
        return End::Stopped;
    }
    let device = tokio::select! {
        id = answer => id.ok().flatten(),
        cmd = cmds.recv() => return command(cmd, anyone),
    };
    let token = match auth.token(*refresh).await {
        Ok(token) => {
            *refresh = false;
            token
        }
        Err(e) if e.ends_session() => return End::AuthLost,
        Err(_) => return End::Failed("no token"),
    };
    let url = format!(
        "{}/v1/stream{}",
        config::API_BASE.replacen("https://", "wss://", 1),
        own_device::stream_query(device.as_deref(), *anyone)
    );
    let Ok(mut req) = url.into_client_request() else { return End::Failed("bad address") };
    let headers = req.headers_mut();
    if let Ok(v) = format!("Bearer {token}").parse() {
        headers.insert("Authorization", v);
    }
    if let Ok(v) = client.parse() {
        headers.insert("X-Client", v);
    }

    // Not on every try of a long outage: those are counted in run().
    if *backoff == 1.0 {
        alog!("stream: connecting ({})", match device.as_deref() {
            Some(id) => format!("device {id}"),
            None => format!("plain, anyone {}", *anyone),
        });
    }
    let opened_at = anyone_wait::clock();
    let connect = tokio::time::timeout(Duration::from_secs(20), tokio_tungstenite::connect_async(req));
    let mut ws = tokio::select! {
        result = connect => match result {
            Ok(Ok((ws, _))) => ws,
            Ok(Err(tungstenite::Error::Http(resp))) => {
                alog!("stream: handshake refused: {}", resp.status().as_u16());
                match (resp.status().as_u16(), device.as_ref()) {
                    (401, _) => *refresh = true,
                    // The sign-in is good: only the id is wrong (removed from
                    // another app). After the usual wait it is made again.
                    (400, Some(id)) => {
                        let _ = events.send(Event::DeviceGone(id.clone()));
                    }
                    _ => {}
                }
                return End::Failed("handshake refused");
            }
            Ok(Err(_)) => return End::Failed("could not connect"),
            Err(_) => return End::Failed("no connection in 20 s"),
        },
        cmd = cmds.recv() => return command(cmd, anyone),
    };

    // A socket can die without an error (Wi-Fi gone, a router dropped it):
    // TCP would notice only minutes later, so no pong in 10 s means reconnect.
    let mut ping = interval_at(Instant::now() + Duration::from_secs(30), Duration::from_secs(30));
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut pong_due: Option<Instant> = None;
    let since = Instant::now();
    let mut ready = false;
    // A socket that got "ready" says how it ended, whatever the count of failures.
    let lost = |why: &'static str, ready: bool| {
        if ready {
            alog!("stream: disconnected after {} s: {why}", since.elapsed().as_secs());
        }
        End::Failed(why)
    };
    loop {
        let deadline = pong_due.unwrap_or_else(|| Instant::now() + Duration::from_secs(3600));
        tokio::select! {
            msg = ws.next() => match msg {
                Some(Ok(Message::Text(text))) => {
                    if handle(&text, opened_at, events) {
                        *backoff = 1.0;
                        ready = true;
                    }
                }
                Some(Ok(Message::Pong(_))) => pong_due = None,
                Some(Ok(Message::Close(frame))) => {
                    if ready {
                        alog!("stream: the server closed it: {}", frame.map(|f| format!("{} {}", u16::from(f.code), f.reason.as_str())).unwrap_or_else(|| "no reason".into()));
                    }
                    return lost("closed by the server", ready);
                }
                Some(Err(_)) => return lost("socket error", ready),
                None => return lost("socket ended", ready),
                Some(Ok(_)) => {}
            },
            _ = ping.tick() => {
                if ws.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return lost("a ping could not be sent", ready);
                }
                pong_due.get_or_insert(Instant::now() + Duration::from_secs(10));
            }
            _ = sleep_until(deadline), if pong_due.is_some() => return lost("no pong in 10 s", ready),
            cmd = cmds.recv() => {
                // The device's own setting decides; the server closes its socket
                // when that changes.
                if let (Some(Cmd::Anyone(a)), Some(_)) = (&cmd, &device) {
                    *anyone = *a;
                    continue;
                }
                let end = command(cmd, anyone);
                let _ = ws.close(None).await;
                return end;
            }
        }
    }
}

fn command(cmd: Option<Cmd>, anyone: &mut bool) -> End {
    match cmd {
        Some(Cmd::Stop) | None => End::Stopped,
        Some(Cmd::Anyone(a)) => {
            *anyone = a;
            End::Restart
        }
        Some(_) => End::Restart,
    }
}

/// True on "ready".
fn handle(text: &str, opened_at: i64, events: &UnboundedSender<Event>) -> bool {
    let Ok(msg) = serde_json::from_str::<Value>(text) else { return false };
    match msg["type"].as_str() {
        Some("ready") => {
            alog!("stream: ready");
            let _ = events.send(Event::Online(true));
            let _ = events.send(Event::Sync);
            true
        }
        Some("sync") => {
            alog!("stream: sync");
            let _ = events.send(Event::Sync);
            false
        }
        Some("limits") => {
            match anyone_wait::limits_seconds(&msg) {
                Some(seconds) => {
                    alog!("stream: limits: the next signal to anyone in {seconds} s");
                    let _ = events.send(Event::Limits { seconds, opened_at });
                }
                None => alog!("stream: limits without a time this version can read"),
            }
            false
        }
        Some("event") => {
            // Unknown types and versions are ignored, so old apps survive new events.
            let event = &msg["event"];
            if event["type"] == "signal" && event["v"] == 1 {
                let id = event["id"].as_str().or(msg["id"].as_str()).map(str::to_string);
                let _ = events.send(Event::Signal(id));
            } else {
                alog!("stream: an event not for this version ({} v{}), ignored", event["type"].as_str().unwrap_or("?"), event["v"]);
            }
            false
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_go_on_with_the_time_the_socket_opened() {
        let (tx, mut rx) = unbounded_channel();
        assert!(!handle(r#"{"type":"limits","anyone_in":3540}"#, 7, &tx));
        assert!(matches!(rx.try_recv(), Ok(Event::Limits { seconds: 3540, opened_at: 7 })));
        for bad in [r#"{"type":"limits"}"#, r#"{"type":"limits","anyone_in":-1}"#, r#"{"type":"limits","anyone_in":"0"}"#, r#"{"type":"later","anyone_in":0}"#] {
            assert!(!handle(bad, 7, &tx));
            assert!(rx.try_recv().is_err(), "{bad}");
        }
    }
}
