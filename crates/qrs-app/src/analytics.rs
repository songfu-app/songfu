//! Anonymous usage counts (new in SongFu): how many people open the app, which kinds of parts they play, and how song
//! engine jobs end (the job's kind, ok or failed, a kind of error from a fixed list, rounded seconds, this computer
//! or the worker: `enginejobs::Outcome`), sent to
//! SongFu's PostHog project through songfu.app/ingest (the site's Worker passes them on to PostHog's US cloud).
//!
//! What goes out, and nothing else: the event's name, the app's version, the OS and CPU family, and a random install
//! id made on this computer (it names no person and no account; PostHog makes no person profile from it). Never a
//! song's title, artist or file, a folder, a link, a key, or anything typed. `analytics` in config.json (Settings >
//! About, "Send anonymous usage counts") turns it off, and so does `SONGFU_NO_ANALYTICS=1`. The test and screenshot
//! modes never send.
//!
//! Events are queued to one background thread that sends them in small batches; a failed send is dropped, never
//! retried or saved to disk.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use qrs_library::Config;
use serde_json::{Map, Value, json};

/// The "SongFu app" project's token: public by design (it can only send events, never read them).
const TOKEN: &str = "phc_ncStjpRKzynPGaBVgQ5QnbQvt76ZEPELnciiEhYZRoyd";
/// songfu.app's PostHog pass-through (`SONGFU_ANALYTICS_URL` points it elsewhere: tests).
const HOST: &str = "https://songfu.app/ingest";
/// config.json: on or off (bool, default on).
pub const KEY_ON: &str = "analytics";
/// config.json: this install's random id (32 hex digits).
const KEY_ID: &str = "analytics_id";
/// How long the sender waits for more events before it sends a batch.
const GATHER: Duration = Duration::from_secs(3);

pub struct Analytics {
    tx: Option<Sender<Value>>,
    id: String,
}

impl Analytics {
    /// Sends nothing (tests, screenshots, `SONGFU_NO_ANALYTICS`).
    pub fn off() -> Analytics {
        Analytics {
            tx: None,
            id: String::new(),
        }
    }

    /// Starts the sender; makes this install's id the first time.
    pub fn start(config: &mut Config) -> Analytics {
        if std::env::var("SONGFU_NO_ANALYTICS").is_ok_and(|v| !v.is_empty() && v != "0") {
            return Analytics::off();
        }
        let mut id = config.str(KEY_ID, "");
        if !valid_id(&id) {
            id = new_id();
            config.set(KEY_ID, id.clone());
            let _ = config.save();
        }
        let url = std::env::var("SONGFU_ANALYTICS_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| HOST.to_string());
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("analytics".into())
            .spawn(move || sender(rx, &url));
        Analytics {
            tx: spawned.is_ok().then_some(tx),
            id,
        }
    }

    /// Queues one event, when the switch is on. `props` must hold counts and kinds only (see the module's notes).
    pub fn capture(&self, config: &Config, event: &str, props: &[(&str, Value)]) {
        let Some(tx) = &self.tx else { return };
        if !config.bool(KEY_ON, true) {
            return;
        }
        let _ = tx.send(event_json(&self.id, event, props));
    }
}

/// A part's kind from a fixed list, so no name from a song's files ever goes out.
pub fn part_kind(part: &str) -> &'static str {
    let p = part.to_ascii_lowercase();
    for k in [
        "lead", "rhythm", "bass", "combo", "chords", "keys", "piano", "vocals", "drums", "horn", "sax",
        "trumpet",
    ] {
        if p.starts_with(k) {
            return k;
        }
    }
    "other"
}

/// One event in the shape PostHog's `/batch/` takes.
fn event_json(id: &str, event: &str, props: &[(&str, Value)]) -> Value {
    let mut p = Map::new();
    p.insert("distinct_id".into(), id.into());
    p.insert("$process_person_profile".into(), false.into());
    p.insert("$lib".into(), "songfu-app".into());
    p.insert("$app_version".into(), env!("CARGO_PKG_VERSION").into());
    p.insert("$os".into(), os_name().into());
    p.insert("arch".into(), std::env::consts::ARCH.into());
    for (k, v) in props {
        p.insert((*k).into(), v.clone());
    }
    json!({
        "event": event,
        "properties": p,
        "timestamp": chrono::Utc::now().to_rfc3339(),
    })
}

fn os_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "Mac OS X",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    }
}

fn valid_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn new_id() -> String {
    let mut b = [0u8; 16];
    if getrandom::fill(&mut b).is_err() {
        // (no system randomness: the clock's nanoseconds, still no person in it)
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        b = n.to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The background thread: waits for an event, gathers what follows for a moment, sends them together.
fn sender(rx: Receiver<Value>, url: &str) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(format!("SongFu/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let endpoint = format!("{}/batch/", url.trim_end_matches('/'));
    while let Ok(first) = rx.recv() {
        let mut batch = vec![first];
        while let Ok(more) = rx.recv_timeout(GATHER) {
            batch.push(more);
            if batch.len() >= 50 {
                break;
            }
        }
        let body = json!({ "api_key": TOKEN, "batch": batch });
        if let Some(path) = endpoint.strip_prefix("file://") {
            // tests: append the body to a local file instead
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path.trim_end_matches("/batch/"))
            {
                let _ = writeln!(f, "{body}");
            }
            continue;
        }
        if let Err(e) = agent
            .post(&endpoint)
            .header("Content-Type", "application/json")
            .send(body.to_string())
        {
            crate::applog::write(&format!("usage counts not sent: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_carry_no_more_than_listed() {
        let v = event_json(
            "0123456789abcdef0123456789abcdef",
            "song opened",
            &[("part", "bass".into())],
        );
        assert_eq!(v["event"], "song opened");
        let p = v["properties"].as_object().unwrap();
        let mut keys: Vec<&str> = p.keys().map(String::as_str).collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "$app_version",
                "$lib",
                "$os",
                "$process_person_profile",
                "arch",
                "distinct_id",
                "part"
            ]
        );
        assert_eq!(p["$process_person_profile"], false);
    }

    #[test]
    fn parts_map_to_a_fixed_list() {
        assert_eq!(part_kind("Lead2"), "lead");
        assert_eq!(part_kind("bass"), "bass");
        assert_eq!(part_kind("My Secret Song Title"), "other");
    }

    #[test]
    fn ids_are_random_hex() {
        let (a, b) = (new_id(), new_id());
        assert!(valid_id(&a) && valid_id(&b));
        assert_ne!(a, b);
        assert!(!valid_id("not-an-id"));
    }
}
