//! A client for the song engine (new in this fork): the Python service in `engine/` that makes a song from an audio
//! file (stems with Demucs, a beat grid with Beat This) and finds the beats of a song that has none. Every task is a
//! job with a state, a named step and a fraction done; this crate starts jobs, reads where they are, cancels them.
//!
//! The engine runs on this computer and answers on the loopback address. A job names files by their paths: nothing
//! is uploaded, and nothing leaves the computer.

pub mod tokens;
pub mod worker;

use std::fmt;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

/// Where a local engine answers unless told otherwise.
pub const LOCAL: &str = "http://127.0.0.1:47616";

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// No engine answers there (it isn't running, or isn't installed).
    Offline(String),
    /// The engine said no, in its own words.
    Refused { status: u16, message: String },
    /// An answer that isn't what the engine gives.
    Malformed(String),
    /// An address a job's file paths would mean nothing to: only this computer's own engine is a local one.
    NotLocal(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Offline(m) => write!(f, "the song engine isn't answering ({m})"),
            Error::Refused { message, .. } => write!(f, "{message}"),
            Error::Malformed(m) => write!(f, "the song engine's answer made no sense: {m}"),
            Error::NotLocal(b) => write!(f, "{b} isn't this computer's own address"),
        }
    }
}

impl std::error::Error for Error {}

/// Where a job is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl State {
    pub fn finished(self) -> bool {
        matches!(self, State::Done | State::Failed | State::Cancelled)
    }
}

/// A job as the engine reports it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Job {
    pub id: String,
    pub kind: String,
    pub state: State,
    /// What it is doing now, in words ("Separating the instruments").
    pub step: String,
    /// 0 to 1.
    pub progress: f32,
    /// Why it failed, or what it made.
    #[serde(default)]
    pub message: String,
    /// What a finished job made (an import: `pack`, `title`, `stems`...).
    #[serde(default)]
    pub result: Value,
    /// A transcription's notes written so far, by stem: [start, end, MIDI pitch, loudness] each (new in this fork).
    #[serde(default)]
    pub notes: std::collections::HashMap<String, Vec<[f64; 4]>>,
    /// How far each stem has been written, 0 to 1.
    #[serde(default)]
    pub notes_done: std::collections::HashMap<String, f64>,
}

impl Job {
    /// The song package a finished import or beat job wrote.
    pub fn pack(&self) -> Option<&str> {
        self.result.get("pack").and_then(Value::as_str)
    }
}

/// What the engine says of itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Health {
    pub version: String,
    /// The models that are installed, by name ("demucs", "beat_this").
    pub installed: Vec<String>,
    /// Those that are missing (the defaults' only: a model chosen by hand, such as YourMT3+, is not missing when
    /// it is left out).
    pub missing: Vec<String>,
    pub busy: bool,
    /// It can search YouTube and SoundCloud and fetch a result (its `online` extra is installed).
    pub online: bool,
}

/// One result of an online search.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Hit {
    /// "youtube" or "soundcloud".
    pub site: String,
    #[serde(default)]
    pub id: String,
    pub title: String,
    /// Who put it up (not always the artist).
    #[serde(default)]
    pub channel: String,
    /// Its length in seconds, when the site says.
    #[serde(default)]
    pub duration: Option<f64>,
    /// Its page: what a download is asked for by.
    pub url: String,
}

/// One model the engine can use for a step.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Model {
    pub step: String,
    pub id: String,
    pub name: String,
    pub licence: String,
    /// The licence allows commercial use (only these are ever a default).
    pub commercial: bool,
    pub default: bool,
    pub installed: bool,
    #[serde(default)]
    pub about: String,
    /// For a model whose licence forbids commercial use: what that means for the person, to show before the
    /// model is first used.
    #[serde(default)]
    pub terms: String,
}

/// What an import makes besides the song's audio.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportOptions {
    pub stems: bool,
    pub beats: bool,
    /// The stem model's id (None: the engine's default).
    pub stem_model: Option<String>,
    /// The beat model's id (None: the engine's default).
    pub beat_model: Option<String>,
    /// The ids of models licensed for non-commercial use only that the person agreed to use. The engine refuses
    /// such a model in a job that doesn't list it.
    pub noncommercial_ok: Vec<String>,
    /// A song of this name is there already: make "Title (2)" beside it (false: the job fails, saying so).
    pub copy: bool,
    /// What the page a song was downloaded from calls it: (title, artist), either may be empty. Ranked under
    /// the file's own tags and over its name.
    pub lookup: Option<(String, String)>,
    /// The page a downloaded song came from, recorded in the song.
    pub source_url: Option<String>,
}

impl Default for ImportOptions {
    fn default() -> ImportOptions {
        ImportOptions {
            stems: true,
            beats: true,
            stem_model: None,
            beat_model: None,
            noncommercial_ok: Vec::new(),
            copy: false,
            lookup: None,
            source_url: None,
        }
    }
}

impl ImportOptions {
    /// As the engine takes them.
    pub fn to_json(&self) -> Value {
        let mut opts = json!({"stems": self.stems, "beats": self.beats});
        if let Some(m) = &self.stem_model {
            opts["stem_model"] = json!(m);
        }
        if let Some(m) = &self.beat_model {
            opts["beat_model"] = json!(m);
        }
        if !self.noncommercial_ok.is_empty() {
            opts["noncommercial_ok"] = json!(self.noncommercial_ok);
        }
        if self.copy {
            opts["if_exists"] = json!("copy");
        }
        if let Some((title, artist)) = &self.lookup {
            let mut found = serde_json::Map::new();
            for (key, value) in [("title", title), ("artist", artist)] {
                if !value.trim().is_empty() {
                    found.insert(key.into(), json!(value));
                }
            }
            if !found.is_empty() {
                opts["lookup"] = Value::Object(found);
            }
        }
        if let Some(url) = &self.source_url {
            opts["source_url"] = json!(url);
        }
        opts
    }
}

pub struct Client {
    agent: ureq::Agent,
    base: String,
}

impl Client {
    /// The engine on this computer, at its usual address.
    pub fn local() -> Client {
        Client::at(LOCAL).expect("the usual address is local")
    }

    /// An engine at another loopback address (another port, the tests' stand-in).
    pub fn at(base: &str) -> Result<Client, Error> {
        let base = base.trim_end_matches('/').to_string();
        let local = ["http://127.0.0.1", "http://localhost", "http://[::1]"]
            .iter()
            .any(|p| base == *p || base.starts_with(&format!("{p}:")));
        if !local {
            return Err(Error::NotLocal(base));
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(2)))
            .timeout_global(Some(Duration::from_secs(15)))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        Ok(Client { agent, base })
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, Error> {
        let url = format!("{}{path}", self.base);
        let sent = match (method, body) {
            ("GET", _) => self.agent.get(&url).call(),
            ("DELETE", _) => self.agent.delete(&url).call(),
            (_, Some(b)) => self
                .agent
                .post(&url)
                .header("Content-Type", "application/json")
                .send(b.to_string().as_bytes()),
            (_, None) => self.agent.post(&url).send_empty(),
        };
        let mut resp = sent.map_err(|e| Error::Offline(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp
            .body_mut()
            .with_config()
            .limit(4 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| Error::Offline(e.to_string()))?;
        let v: Value = serde_json::from_str(&text).map_err(|e| Error::Malformed(e.to_string()))?;
        if !(200..300).contains(&status) || v.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(Error::Refused {
                status,
                message: v
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("the engine refused")
                    .to_string(),
            });
        }
        Ok(v)
    }

    fn job_of(v: &Value) -> Result<Job, Error> {
        serde_json::from_value(v["job"].clone()).map_err(|e| Error::Malformed(e.to_string()))
    }

    pub fn health(&self) -> Result<Health, Error> {
        let v = self.call("GET", "/v1/health", None)?;
        // (another program can hold the port: only the engine says it is the engine)
        if v["name"].as_str() != Some("songengine") {
            return Err(Error::Malformed("another program answers at that address".into()));
        }
        let mut h = Health {
            version: v["version"].as_str().unwrap_or_default().to_string(),
            busy: v["busy"].as_bool().unwrap_or(false),
            online: v["online"].as_bool().unwrap_or(false),
            ..Default::default()
        };
        if let Some(m) = v["models"].as_object() {
            for (name, have) in m {
                if have.as_bool() == Some(true) {
                    h.installed.push(name.clone());
                } else if !crate::OPTIONAL_MODELS.contains(&name.as_str()) {
                    h.missing.push(name.clone());
                }
            }
        }
        Ok(h)
    }

    /// Search a site ("youtube", "soundcloud") for words. Answers in a second or two; nothing is downloaded.
    pub fn search(&self, query: &str, site: &str, limit: usize) -> Result<Vec<Hit>, Error> {
        let v = self.call(
            "POST",
            "/v1/search",
            Some(json!({"query": query, "site": site, "limit": limit})),
        )?;
        serde_json::from_value(v["results"].clone()).map_err(|e| Error::Malformed(e.to_string()))
    }

    /// Fetch one search result's audio into `out_dir` (a full path on this computer). The job's result names
    /// the file and what the page calls the song.
    pub fn download(&self, url: &str, out_dir: &str) -> Result<Job, Error> {
        let v = self.call(
            "POST",
            "/v1/jobs",
            Some(json!({"kind": "download", "url": url, "out_dir": out_dir})),
        )?;
        Client::job_of(&v)
    }

    pub fn models(&self) -> Result<Vec<Model>, Error> {
        let v = self.call("GET", "/v1/models", None)?;
        serde_json::from_value(v["models"].clone()).map_err(|e| Error::Malformed(e.to_string()))
    }

    /// Make a song from an audio file, into `out_dir`. Both are full paths on this computer.
    pub fn import(&self, source: &str, out_dir: &str, options: &ImportOptions) -> Result<Job, Error> {
        let opts = options.to_json();
        let v = self.call(
            "POST",
            "/v1/jobs",
            Some(json!({"kind": "import", "source": source, "out_dir": out_dir, "options": opts})),
        )?;
        Client::job_of(&v)
    }

    /// Find the beats of a song that exists (a folder pack or a zipped one), written into the pack.
    pub fn find_beats(&self, pack: &str) -> Result<Job, Error> {
        let v = self.call("POST", "/v1/jobs", Some(json!({"kind": "beats", "pack": pack})))?;
        Client::job_of(&v)
    }

    /// Find the chords of a song that exists, written into the pack as its harmony track. A track that came from a
    /// chord chart is never replaced: the job fails with that reason.
    pub fn find_chords(&self, pack: &str) -> Result<Job, Error> {
        let v = self.call("POST", "/v1/jobs", Some(json!({"kind": "chords", "pack": pack})))?;
        Client::job_of(&v)
    }

    /// Write the notes of a song's stems as parts (`options`: `notes_model`, `noncommercial_ok`, `muscriptor_url`).
    pub fn transcribe(&self, pack: &str, options: Value) -> Result<Job, Error> {
        let v = self.call(
            "POST",
            "/v1/jobs",
            Some(json!({"kind": "transcribe", "pack": pack, "options": options})),
        )?;
        Client::job_of(&v)
    }

    /// Put the song's own beats back.
    pub fn restore_beats(&self, pack: &str) -> Result<Job, Error> {
        let v = self.call(
            "POST",
            "/v1/jobs",
            Some(json!({"kind": "beats_undo", "pack": pack})),
        )?;
        Client::job_of(&v)
    }

    pub fn job(&self, id: &str) -> Result<Job, Error> {
        Client::job_of(&self.call("GET", &format!("/v1/jobs/{id}"), None)?)
    }

    pub fn cancel(&self, id: &str) -> Result<Job, Error> {
        Client::job_of(&self.call("POST", &format!("/v1/jobs/{id}/cancel"), None)?)
    }

    /// Have the engine forget a finished job.
    pub fn forget(&self, id: &str) -> Result<(), Error> {
        self.call("DELETE", &format!("/v1/jobs/{id}"), None).map(|_| ())
    }
}

/// Models an engine may be installed without and still be whole: chosen by hand on the Models card, installed when
/// they are (YourMT3+), or a server named by address (MuScriptor).
pub const OPTIONAL_MODELS: &[&str] = &["yourmt3", "muscriptor_server", "lv_chordia"];

/// A model's name as people know it, from the engine's key for it ("beat_this" -> "Beat This").
pub fn model_name(key: &str) -> String {
    match key {
        "demucs" => "Demucs".into(),
        "beat_this" => "Beat This".into(),
        "basic_pitch" => "Basic Pitch".into(),
        "lv_chordia" => "lv-chordia".into(),
        "yourmt3" => "YourMT3+".into(),
        "muscriptor_server" => "MuScriptor".into(),
        k => k.replace('_', " "),
    }
}

/// A list of model keys as people read them: "Demucs, Beat This".
pub fn model_names(keys: &[String]) -> String {
    keys.iter().map(|k| model_name(k)).collect::<Vec<_>>().join(", ")
}
