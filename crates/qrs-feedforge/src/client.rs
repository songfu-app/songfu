//! FeedForge's v1 plugin API: the account check, a catalog page, the removals feed and a song's download link.
//!
//! Every request carries the access key as a Bearer token and an honest client name. The key is only ever sent
//! to the base address the client was made with, which must be https (plain http is allowed on this computer's
//! own loopback address, for tests).

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// FeedForge's own address.
pub const BASE: &str = "https://feedforge.org";
/// A catalog page's size (the most the walk asks for at once).
pub const PAGE: u32 = 50;
/// No answer from the API is anywhere near this big; more is refused.
const MAX_JSON: u64 = 8 * 1024 * 1024;

/// What can go wrong, in the player's terms.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// FeedForge doesn't accept this key (wrong, revoked or expired).
    KeyRejected(String),
    /// Too many requests: wait this long (when FeedForge says how long).
    RateLimited { wait: Option<Duration> },
    /// FeedForge's firewall refused this client. Never worked around: it is reported and the caller stops.
    Blocked,
    /// The song is no longer on FeedForge.
    Gone,
    /// No connection, or it broke.
    Offline(String),
    /// FeedForge answered with an error of its own.
    Server { status: u16, message: String },
    /// An answer that isn't what the API gives.
    Malformed(String),
    /// A base address that would send the key in the clear.
    Insecure(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::KeyRejected(m) => write!(f, "FeedForge didn't accept the access key ({m})"),
            Error::RateLimited { wait: Some(w) } => {
                write!(
                    f,
                    "FeedForge asked to slow down: try again in {} s",
                    w.as_secs().max(1)
                )
            }
            Error::RateLimited { wait: None } => {
                write!(f, "FeedForge asked to slow down: try again in a minute")
            }
            Error::Blocked => write!(f, "FeedForge's firewall refused quickRS"),
            Error::Gone => write!(f, "that song is no longer on FeedForge"),
            Error::Offline(m) => write!(f, "couldn't reach FeedForge: {m}"),
            Error::Server { status, message } => write!(f, "FeedForge answered {status}: {message}"),
            Error::Malformed(m) => write!(f, "FeedForge's answer made no sense: {m}"),
            Error::Insecure(b) => write!(f, "{b} isn't an https address: the access key isn't sent there"),
        }
    }
}

impl std::error::Error for Error {}

/// The account a key belongs to.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Account {
    pub username: String,
    pub display_name: String,
    /// When the key stops working (an ISO time), as FeedForge gives it.
    pub expires_at: String,
    pub scopes: Vec<String>,
}

/// One listing of the catalog. Unknown fields are ignored and missing ones are empty, so a change on FeedForge's
/// side doesn't lose the catalog.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: Option<i64>,
    pub duration_sec: Option<f64>,
    pub tuning: String,
    pub version: String,
    /// A path on FeedForge's own address. (`coverUrl` isn't kept: the API has been seen giving it an address
    /// that leads nowhere.)
    pub cover_path: String,
    pub chart_author: String,
    pub uploader: String,
    pub parts: Vec<String>,
    pub stems: Vec<String>,
    /// The API gives this as text.
    #[serde(deserialize_with = "number_or_text")]
    pub file_size_bytes: Option<u64>,
    pub created_at: String,
    pub updated_at: String,
}

fn number_or_text<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    })
}

/// A page of the catalog.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SongsPage {
    pub songs: Vec<Song>,
    /// Where the next page starts, when there is one.
    pub next: Option<String>,
    pub etag: Option<String>,
}

/// A page of the removals feed: (song id, when it was removed).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DeletionsPage {
    pub removed: Vec<(String, String)>,
    pub next: Option<String>,
}

/// What a catalog request is for.
#[derive(Debug, Clone, Default)]
pub struct SongsQuery<'a> {
    /// Continue a walk from here.
    pub cursor: Option<&'a str>,
    /// Only songs changed after this ISO time.
    pub updated_after: Option<&'a str>,
    /// The last answer's ETag: an unchanged catalog then comes back as `None`.
    pub etag: Option<&'a str>,
}

pub struct Client {
    agent: ureq::Agent,
    base: String,
    key: String,
}

impl Client {
    /// A client for FeedForge itself.
    pub fn new(key: &str) -> Result<Client, Error> {
        Client::with_base(BASE, key)
    }

    /// A client for another address: https, or http on this computer's loopback (the tests' server).
    pub fn with_base(base: &str, key: &str) -> Result<Client, Error> {
        let base = base.trim_end_matches('/').to_string();
        let loopback = ["http://127.0.0.1", "http://localhost", "http://[::1]"]
            .iter()
            .any(|p| base == *p || base.starts_with(&format!("{p}:")));
        if !(base.starts_with("https://") || loopback) {
            return Err(Error::Insecure(base));
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent(Client::user_agent())
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        Ok(Client {
            agent,
            base,
            key: key.trim().to_string(),
        })
    }

    /// The name this client gives itself: what it is and its version, nothing borrowed.
    pub fn user_agent() -> String {
        format!("quickRS-feedforge/{}", env!("CARGO_PKG_VERSION"))
    }

    /// Check the key and say whose it is.
    pub fn me(&self) -> Result<Account, Error> {
        let (v, _) = self
            .json("GET", "/api/v1/me", None)?
            .ok_or(Error::Malformed("no account".into()))?;
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let (user, token) = (&v["data"]["user"], &v["data"]["token"]);
        if !user.is_object() {
            return Err(Error::Malformed("no user in the account answer".into()));
        }
        Ok(Account {
            username: text(&user["username"]),
            display_name: text(&user["displayName"]),
            expires_at: text(&token["expiresAt"]),
            scopes: token["scopes"]
                .as_array()
                .map(|a| a.iter().map(text).collect())
                .unwrap_or_default(),
        })
    }

    /// A page of the catalog, newest first. `None` when the ETag given still matches (nothing changed).
    pub fn songs(&self, q: &SongsQuery) -> Result<Option<SongsPage>, Error> {
        let mut path = format!("/api/v1/songs?sort=newest&limit={PAGE}");
        if let Some(c) = q.cursor {
            path += &format!("&cursor={}", encode(c));
        }
        if let Some(t) = q.updated_after {
            path += &format!("&updatedAfter={}", encode(t));
        }
        let Some((v, etag)) = self.json("GET", &path, q.etag)? else {
            return Ok(None);
        };
        let songs = match &v["data"] {
            Value::Array(items) => items
                .iter()
                .filter_map(|s| serde_json::from_value::<Song>(s.clone()).ok())
                .filter(|s| !s.id.is_empty())
                .collect(),
            _ => return Err(Error::Malformed("no song list in the catalog answer".into())),
        };
        Ok(Some(SongsPage {
            songs,
            next: next_cursor(&v),
            etag,
        }))
    }

    /// Songs removed from FeedForge after this ISO time.
    pub fn deletions(&self, deleted_after: &str, cursor: Option<&str>) -> Result<DeletionsPage, Error> {
        let mut path = format!("/api/v1/deletions?deletedAfter={}", encode(deleted_after));
        if let Some(c) = cursor {
            path += &format!("&cursor={}", encode(c));
        }
        let (v, _) = self
            .json("GET", &path, None)?
            .ok_or(Error::Malformed("no removals".into()))?;
        let removed = match &v["data"] {
            Value::Array(items) => items
                .iter()
                .filter_map(|d| {
                    Some((
                        d["songId"].as_str()?.to_string(),
                        d["deletedAt"].as_str()?.to_string(),
                    ))
                })
                .collect(),
            _ => return Err(Error::Malformed("no list in the removals answer".into())),
        };
        Ok(DeletionsPage {
            removed,
            next: next_cursor(&v),
        })
    }

    /// Where a song's file is, asked at the moment of the download (FeedForge counts it). The link points at an
    /// outside host and is the caller's to fetch, without the key.
    pub fn download_link(&self, id: &str) -> Result<String, Error> {
        let path = format!("/api/v1/songs/{}/download", encode(id));
        let (v, _) = match self.json("POST", &path, None) {
            Err(Error::Server { status: 404, .. }) => return Err(Error::Gone),
            r => r?.ok_or(Error::Malformed("no link".into()))?,
        };
        match v["url"].as_str() {
            Some(u) if u.starts_with("https://") => Ok(u.to_string()),
            Some(_) => Err(Error::Malformed(
                "the download link isn't an https address".into(),
            )),
            None => Err(Error::Malformed("no link in the download answer".into())),
        }
    }

    /// One request: the JSON and its ETag, or `None` for 304.
    fn json(
        &self,
        method: &str,
        path: &str,
        etag: Option<&str>,
    ) -> Result<Option<(Value, Option<String>)>, Error> {
        let url = format!("{}{}", self.base, path);
        let auth = format!("Bearer {}", self.key);
        let sent = if method == "POST" {
            self.agent
                .post(&url)
                .header("Authorization", &auth)
                .header("Accept", "application/json")
                .send_empty()
        } else {
            let mut r = self
                .agent
                .get(&url)
                .header("Authorization", &auth)
                .header("Accept", "application/json");
            if let Some(e) = etag {
                r = r.header("If-None-Match", e);
            }
            r.call()
        };
        let resp = sent.map_err(|e| Error::Offline(e.to_string()))?;
        let status = resp.status().as_u16();
        let header = |name: &str| {
            resp.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let (etag, retry, kind) = (header("etag"), header("retry-after"), header("content-type"));
        if status == 304 {
            return Ok(None);
        }
        let body = resp
            .into_body()
            .into_with_config()
            .limit(MAX_JSON)
            .read_to_string()
            .map_err(|e| Error::Offline(e.to_string()))?;
        let parsed: Option<Value> = serde_json::from_str(&body).ok();
        let message = parsed
            .as_ref()
            .and_then(|v| v["error"].as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("status {status}"));
        match status {
            200..=299 => match parsed {
                Some(v) if v["ok"].as_bool() != Some(false) => Ok(Some((v, etag))),
                Some(_) => Err(Error::Server { status, message }),
                None => Err(Error::Malformed(format!(
                    "not JSON ({})",
                    kind.unwrap_or_default()
                ))),
            },
            401 => Err(Error::KeyRejected(message)),
            429 => Err(Error::RateLimited {
                wait: retry
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .map(Duration::from_secs),
            }),
            // the firewall answers with a page, the API with JSON
            403 if parsed.is_none() => Err(Error::Blocked),
            _ => Err(Error::Server { status, message }),
        }
    }
}

fn next_cursor(v: &Value) -> Option<String> {
    let p = &v["pagination"];
    match (p["hasMore"].as_bool(), p["nextCursor"].as_str()) {
        (Some(true), Some(c)) if !c.is_empty() => Some(c.to_string()),
        _ => None,
    }
}

/// Percent-encode a query value or path segment.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_never_sent_over_plain_http_to_another_machine() {
        assert!(matches!(
            Client::with_base("http://feedforge.org", "k"),
            Err(Error::Insecure(_))
        ));
        assert!(matches!(
            Client::with_base("http://127.0.0.1.evil.example", "k"),
            Err(Error::Insecure(_))
        ));
        assert!(Client::with_base("https://feedforge.org/", "k").is_ok());
        assert!(Client::with_base("http://127.0.0.1:4010", "k").is_ok());
    }

    #[test]
    fn the_client_names_itself_and_nothing_else() {
        let ua = Client::user_agent();
        assert!(ua.starts_with("quickRS-feedforge/"), "{ua}");
        assert!(!ua.to_lowercase().contains("mozilla"), "{ua}");
    }

    #[test]
    fn query_values_are_encoded() {
        assert_eq!(encode("2026-01-01T00:00:00.000Z"), "2026-01-01T00%3A00%3A00.000Z");
        assert_eq!(encode("a b/c"), "a%20b%2Fc");
    }

    #[test]
    fn a_song_reads_with_its_size_as_text_and_without_unknown_fields() {
        let s: Song = serde_json::from_str(
            r#"{"id":"x","title":"T","durationSec":215,"fileSizeBytes":"12345678","parts":["lead","bass"],
                "somethingNew":{"a":1}}"#,
        )
        .unwrap();
        assert_eq!(
            (s.id.as_str(), s.file_size_bytes, s.parts.len()),
            ("x", Some(12_345_678), 2)
        );
        assert_eq!(s.artist, "");
    }
}
