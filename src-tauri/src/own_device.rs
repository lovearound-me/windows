//! This PC as a device of the account (kind `windows`): «Получать сердечки» and
//! «от кого угодно» live on the server, so any app can change them; the pause,
//! sound and the rest stay here. The server's
//! docs/superpowers/specs/2026-12-10-apps-as-devices-design.md, part A. Pure,
//! so the tests run anywhere; model.rs makes the calls.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const KIND: &str = "windows";

/// The device this PC made, kept in the settings with the account it belongs to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnDevice {
    pub uid: String,
    pub id: String,
    /// The local switches went over to it (the PATCH right after making it).
    /// Until then the socket stays a plain one and nothing is mirrored back.
    #[serde(default)]
    pub settled: bool,
}

/// The name it is made with: the computer's name (COMPUTERNAME), else «Windows»;
/// the server takes 1-64 characters.
pub fn name(computer: Option<String>) -> String {
    let name: String = computer.unwrap_or_default().trim().chars().take(64).collect();
    let name = name.trim().to_string();
    if name.is_empty() { "Windows".into() } else { name }
}

/// POST /v1/devices.
pub fn new_device(name: &str) -> Value {
    json!({ "kind": KIND, "name": name, "capabilities": ["receive"] })
}

/// The PATCH that carries the local switches over to a device just made. It is
/// made receiving, so `capabilities` only goes when «Получать» is off here.
/// `accept_anyone` always goes: unset, the server takes signals to anyone for
/// it, yet every app's card would show the switch off.
pub fn carry_over(receive_here: bool, accept_anyone: bool) -> Value {
    let mut change = json!({ "accept_anyone": accept_anyone });
    if !receive_here {
        change["capabilities"] = json!([]);
    }
    change
}

/// «Получать сердечки» on or off.
pub fn receive_change(on: bool) -> Value {
    json!({ "capabilities": if on { vec!["receive"] } else { vec![] } })
}

/// «Сердечки от кого-нибудь на свете» on or off.
pub fn anyone_change(on: bool) -> Value {
    json!({ "accept_anyone": on })
}

/// What the device's entry says of the two switches: (receive, accept_anyone),
/// each None when the entry leaves it out.
pub fn switches(device: &Value) -> (Option<bool>, Option<bool>) {
    let receive = device["capabilities"].as_array().map(|caps| caps.iter().any(|c| c == "receive"));
    (receive, device["accept_anyone"].as_bool())
}

/// The query of `WS /v1/stream`: the device's socket, whose settings decide; or
/// a plain one, which asks for signals to anyone unless told not to.
pub fn stream_query(device: Option<&str>, anyone: bool) -> String {
    match device {
        Some(id) => format!("?device={}", escape(id)),
        None if !anyone => "?anyone=false".into(),
        None => String::new(),
    }
}

fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_the_computers() {
        assert_eq!(name(Some("DESKTOP-7F3K2".into())), "DESKTOP-7F3K2");
        assert_eq!(name(Some("  Kitchen PC ".into())), "Kitchen PC");
        assert_eq!(name(Some("   ".into())), "Windows");
        assert_eq!(name(None), "Windows");
        assert_eq!(name(Some("ж".repeat(80))).chars().count(), 64);
    }

    #[test]
    fn it_is_made_as_a_windows_receiver() {
        assert_eq!(new_device("PC"), json!({ "kind": "windows", "name": "PC", "capabilities": ["receive"] }));
    }

    #[test]
    fn the_switches_are_carried_over() {
        // Unset, the server's «от кого угодно» is yes, yet every card would show it off.
        assert_eq!(carry_over(true, true), json!({ "accept_anyone": true }));
        assert_eq!(carry_over(false, true), json!({ "capabilities": [], "accept_anyone": true }));
        assert_eq!(carry_over(true, false), json!({ "accept_anyone": false }));
        assert_eq!(carry_over(false, false), json!({ "capabilities": [], "accept_anyone": false }));
    }

    #[test]
    fn switch_changes() {
        assert_eq!(receive_change(true), json!({ "capabilities": ["receive"] }));
        assert_eq!(receive_change(false), json!({ "capabilities": [] }));
        assert_eq!(anyone_change(false), json!({ "accept_anyone": false }));
    }

    #[test]
    fn the_entry_says_the_switches() {
        let entry = json!({ "id": "d1", "kind": "windows", "capabilities": ["receive"], "accept_anyone": false });
        assert_eq!(switches(&entry), (Some(true), Some(false)));
        assert_eq!(switches(&json!({ "capabilities": [], "accept_anyone": true })), (Some(false), Some(true)));
        assert_eq!(switches(&json!({ "id": "d1" })), (None, None));
    }

    #[test]
    fn the_socket_query() {
        assert_eq!(stream_query(Some("Ab3-x_9"), false), "?device=Ab3-x_9");
        assert_eq!(stream_query(Some("a b/c"), true), "?device=a%20b%2Fc");
        assert_eq!(stream_query(None, false), "?anyone=false");
        assert_eq!(stream_query(None, true), "");
    }
}
