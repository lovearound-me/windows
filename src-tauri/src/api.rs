use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::Auth;
use crate::config;
use crate::error::{Error, Result};
use crate::{limits, own_device};

/// A contact from the server. Its color is not here: colors live on this PC.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Contact {
    /// The server's id for this entry; the person's own id never leaves it.
    pub id: String,
    pub label: String,
    pub position: i64,
    /// Optional: a server older than the field leaves it out.
    #[serde(default)]
    pub close: Option<bool>,
    /// The link they were added by, to pass on; none for older entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite_url: Option<String>,
    /// The owner's color for them, an index into the palette, kept on the
    /// server so every device shows the same one. Optional: a server older
    /// than the field leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<i64>,
}

impl Contact {
    /// A close person: a circle on top of the menu, first on a board.
    pub fn is_close(&self) -> bool {
        self.close.unwrap_or(false)
    }
}

/// One place the hearts go: a phone, a computer, Telegram, a watch, a lamp, a board.
#[derive(Clone, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub capabilities: Vec<String>,
    pub last_seen_at: Option<String>,
    /// Everything else the server says of it (kind, online, quiet_hours, paused_until,
    /// blocked, book, …), passed to the settings page as it came: the page draws the card.
    #[serde(flatten)]
    pub rest: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
pub struct Me {
    pub uid: String,
    pub invite_url: String,
}

/// needed-server REST API; see docs/schema.md.
pub struct Api {
    auth: Arc<Auth>,
    http: reqwest::Client,
    /// Sent as `X-Client` with every request, so the server logs which version sent what.
    pub client: String,
}

impl Api {
    pub fn new(auth: Arc<Auth>, http: reqwest::Client, client: String) -> Self {
        Api { auth, http, client }
    }

    pub async fn me(&self) -> Result<Me> {
        decode(self.request("GET", "v1/me", None).await?)
    }

    pub async fn contacts(&self) -> Result<Vec<Contact>> {
        #[derive(Deserialize)]
        struct List {
            contacts: Vec<Contact>,
        }
        Ok(decode::<List>(self.request("GET", "v1/contacts", None).await?)?.contacts)
    }

    /// Always answers the same whether or not the code belongs to anyone.
    pub async fn add_contact(&self, code: &str, label: &str, close: bool, color: i64) -> Result<Contact> {
        decode(self.request("POST", "v1/contacts", Some(json!({ "code": code, "label": label, "close": close, "color": color }))).await?)
    }

    pub async fn update_contact(&self, id: &str, label: Option<&str>, position: Option<i64>, close: Option<bool>, color: Option<i64>) -> Result<()> {
        let mut body = serde_json::Map::new();
        if let Some(label) = label {
            body.insert("label".into(), json!(label));
        }
        if let Some(position) = position {
            body.insert("position".into(), json!(position));
        }
        if let Some(close) = close {
            body.insert("close".into(), json!(close));
        }
        if let Some(color) = color {
            body.insert("color".into(), json!(color));
        }
        self.request("PATCH", &format!("v1/contacts/{id}"), Some(Value::Object(body))).await?;
        Ok(())
    }

    pub async fn delete_contact(&self, id: &str) -> Result<()> {
        self.request("DELETE", &format!("v1/contacts/{id}"), None).await?;
        Ok(())
    }

    pub async fn signal(&self, contact_id: &str) -> Result<()> {
        self.request("POST", "v1/events", Some(json!({ "type": "signal", "to": { "contact": contact_id } }))).await?;
        Ok(())
    }

    /// 202 even with nobody online to take it; 429 if one already went this hour.
    pub async fn signal_anyone(&self) -> Result<()> {
        self.request("POST", "v1/events", Some(json!({ "type": "signal", "to": { "anyone": true } }))).await?;
        Ok(())
    }

    pub async fn devices(&self) -> Result<Vec<Device>> {
        #[derive(Deserialize)]
        struct List {
            devices: Vec<Device>,
        }
        Ok(decode::<List>(self.request("GET", "v1/devices", None).await?)?.devices)
    }

    /// The token comes back only here, once.
    pub async fn add_device(&self, name: &str, capabilities: &[String]) -> Result<(Device, String)> {
        #[derive(Deserialize)]
        struct Created {
            device: Device,
            token: String,
        }
        let body = json!({ "name": name, "kind": "custom", "capabilities": capabilities });
        let created: Created = decode(self.request("POST", "v1/devices", Some(body)).await?)?;
        Ok((created.device, created.token))
    }

    /// This PC as a device of the account: no token, it signs in as its person.
    pub async fn make_own_device(&self, name: &str) -> Result<Device> {
        #[derive(Deserialize)]
        struct Created {
            device: Device,
        }
        Ok(decode::<Created>(self.request("POST", "v1/devices", Some(own_device::new_device(name))).await?)?.device)
    }

    pub async fn delete_device(&self, id: &str) -> Result<()> {
        self.request("DELETE", &format!("v1/devices/{id}"), None).await?;
        Ok(())
    }

    /// Name, capabilities, accept_anyone, quiet_hours or book: the device as it is after.
    pub async fn change_device(&self, id: &str, change: serde_json::Value) -> Result<Device> {
        decode(self.request("PATCH", &format!("v1/devices/{id}"), Some(change)).await?)
    }

    /// A board's new token, shown once; the old one stops at once.
    pub async fn new_device_token(&self, id: &str) -> Result<String> {
        #[derive(Deserialize)]
        struct Token {
            token: String,
        }
        Ok(decode::<Token>(self.request("POST", &format!("v1/devices/{id}/token"), None).await?)?.token)
    }

    pub async fn delete_me(&self) -> Result<()> {
        self.request("DELETE", "v1/me", None).await?;
        Ok(())
    }

    /// Retries once with a fresh token on 401.
    async fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Vec<u8>> {
        let method = reqwest::Method::from_bytes(method.as_bytes()).expect("method");
        let started = std::time::Instant::now();
        // Method, path, status, the server's code and the time taken; never a body or a token.
        let ms = || started.elapsed().as_millis();
        for attempt in 0..2 {
            let token = self.auth.token(attempt > 0).await.inspect_err(|e| alog!("api: {method} /{path}: no token: {e:?}"))?;
            let mut req = self
                .http
                .request(method.clone(), format!("{}/{path}", config::API_BASE))
                .bearer_auth(token)
                .header("X-Client", &self.client);
            if let Some(body) = &body {
                req = req.json(body);
            }
            let resp = req.send().await.inspect_err(|e| alog!("api: {method} /{path}: no answer ({}), {} ms", crate::auth::net_reason(e), ms()))?;
            let status = resp.status().as_u16();
            if status == 401 && attempt == 0 {
                alog!("api: {method} /{path}: 401, again with a fresh token, {} ms", ms());
                continue;
            }
            let retry_header = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(str::to_string);
            let data = resp.bytes().await.inspect_err(|e| alog!("api: {method} /{path}: {status}, the body broke off ({})", crate::auth::net_reason(e)))?.to_vec();
            if !(200..300).contains(&status) {
                let json: Value = serde_json::from_slice(&data).unwrap_or(Value::Null);
                if status == 429 {
                    let retry_after = limits::retry_after(&json, retry_header.as_deref());
                    alog!("api: {method} /{path}: 429, retry after {retry_after:?} s, {} ms", ms());
                    return Err(Error::TooMany(retry_after));
                }
                // `code` is for programs; `error` is the same in words and may change.
                let said = json["code"].as_str().or(json["error"].as_str()).unwrap_or("");
                alog!("api: {method} /{path}: {status} {said}, {} ms", ms());
                return Err(Error::Status(status, said.to_string()));
            }
            alog!("api: {method} /{path}: {status}, {} ms", ms());
            return Ok(data);
        }
        Err(Error::Status(401, "unauthorized".into()))
    }
}

fn decode<T: serde::de::DeserializeOwned>(data: Vec<u8>) -> Result<T> {
    // The error's place in the JSON, never the body itself.
    serde_json::from_slice(&data).map_err(|e| {
        alog!("api: an answer not understood: line {} column {} ({:?})", e.line(), e.column(), e.classify());
        Error::Status(0, "bad response".into())
    })
}

#[cfg(test)]
mod tests {
    use super::Device;
    use serde_json::json;

    #[test]
    fn a_device_passes_on_what_it_does_not_know() {
        let server = json!({
            "id": "a2", "name": "iPhone", "capabilities": ["receive"], "last_seen_at": null, "kind": "ios",
            "paused_until": "2026-12-10T18:00:00Z", "quiet_hours": { "from": "23:00", "to": "08:00", "tz": "UTC" },
        });
        let device: Device = serde_json::from_value(server.clone()).unwrap();
        assert_eq!(serde_json::to_value(&device).unwrap(), server);
    }
}
