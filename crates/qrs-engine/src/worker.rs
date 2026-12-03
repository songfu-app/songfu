//! A worker: the song engine on another machine you own (new in this fork). The app pairs with it once, with a
//! code the worker shows, and from then on sends a song's audio there, follows the job, and collects the finished
//! song as one feedpak file. The worker keeps neither the audio nor the song afterwards.
//!
//! Plain http is taken only for addresses on your own network (and this computer); anything else must be https.
//! The token travels on every request: on a network you don't trust, reach the worker through an SSH tunnel or a
//! private network such as Tailscale.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::{Error, Health, ImportOptions, Job};

/// The largest finished song taken back (a pack is audio: tens of megabytes).
pub const MAX_RESULT: u64 = 1024 * 1024 * 1024;

/// Is `host` (no scheme, with or without a port) on this computer or your own network: a loopback, private,
/// link-local or carrier-grade (Tailscale's) address, a `.local` name, or a bare name with no dots?
pub fn own_network(host: &str) -> bool {
    let host = host.trim_start_matches('[');
    let name = match host.split_once(']') {
        Some((v6, _)) => v6,
        None => host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host),
    }
    .to_lowercase();
    if name == "localhost" || name == "::1" || name.ends_with(".local") {
        return true;
    }
    let parts: Vec<&str> = name.split('.').collect();
    if let [a, b, _, _] = parts[..]
        && let (Ok(a), Ok(b)) = (a.parse::<u8>(), b.parse::<u8>())
    {
        return a == 127
            || a == 10
            || (a == 172 && (16..=31).contains(&b))
            || (a == 192 && b == 168)
            || (a == 169 && b == 254)
            || (a == 100 && (64..=127).contains(&b));
    }
    // a bare machine name ("spark"): only your own network's names resolve without a domain
    !name.is_empty() && !name.contains('.') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// A worker's address made whole: "spark" or "192.168.1.20" becomes "http://spark:47616".
pub fn address(typed: &str) -> Result<String, Error> {
    let typed = typed.trim().trim_end_matches('/');
    if typed.is_empty() {
        return Err(Error::NotLocal("no address".into()));
    }
    let (scheme, rest) = match typed.split_once("://") {
        Some((s, r)) => (s.to_lowercase(), r),
        None => ("http".to_string(), typed),
    };
    let host = rest.split('/').next().unwrap_or(rest);
    let ok = match scheme.as_str() {
        "https" => !host.is_empty(),
        "http" => own_network(host),
        _ => false,
    };
    if !ok {
        return Err(Error::NotLocal(format!(
            "{typed} isn't on your own network: a worker elsewhere needs an https address"
        )));
    }
    let has_port = host
        .rsplit_once(':')
        .is_some_and(|(_, p)| p.parse::<u16>().is_ok());
    Ok(if has_port || scheme == "https" {
        format!("{scheme}://{host}")
    } else {
        format!("{scheme}://{host}:47616")
    })
}

pub struct Worker {
    agent: ureq::Agent,
    base: String,
    token: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(3)))
        // (a long song's upload or download on a slow link: the whole exchange, not a step of it)
        .timeout_global(Some(Duration::from_secs(30 * 60)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into()
}

fn refused(status: u16, text: &str) -> Error {
    let message = serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| "the worker refused".into());
    Error::Refused { status, message }
}

/// Pair with a worker: the code it shows, traded for a token to keep (in the system's credential store, not a
/// file). `name` is what the worker will call this computer.
pub fn pair(base: &str, code: &str, name: &str) -> Result<String, Error> {
    let base = address(base)?;
    let mut resp = agent()
        .post(format!("{base}/v1/pair"))
        .header("Content-Type", "application/json")
        .send(json!({"code": code.trim(), "name": name}).to_string().as_bytes())
        .map_err(|e| Error::Offline(e.to_string()))?;
    let status = resp.status().as_u16();
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| Error::Offline(e.to_string()))?;
    if status != 200 {
        return Err(refused(status, &text));
    }
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v["token"].as_str().map(str::to_string))
        .filter(|t| !t.is_empty())
        .ok_or_else(|| Error::Malformed("no token in the worker's answer".into()))
}

impl Worker {
    pub fn at(base: &str, token: &str) -> Result<Worker, Error> {
        Ok(Worker {
            agent: agent(),
            base: address(base)?,
            token: token.trim().to_string(),
        })
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    fn auth(&self) -> String {
        format!("Bearer {}", self.token)
    }

    fn json(&self, method: &str, path: &str, body: Option<Value>, quick: bool) -> Result<Value, Error> {
        let url = format!("{}{path}", self.base);
        let auth = self.auth();
        let cfg_timeout = quick.then_some(Duration::from_secs(4));
        let sent = match (method, body) {
            ("GET", _) => {
                let mut r = self.agent.get(&url).header("Authorization", &auth);
                if let Some(t) = cfg_timeout {
                    r = r.config().timeout_global(Some(t)).build();
                }
                r.call()
            }
            ("DELETE", _) => self.agent.delete(&url).header("Authorization", &auth).call(),
            (_, Some(b)) => self
                .agent
                .post(&url)
                .header("Authorization", &auth)
                .header("Content-Type", "application/json")
                .send(b.to_string().as_bytes()),
            (_, None) => self.agent.post(&url).header("Authorization", &auth).send_empty(),
        };
        let mut resp = sent.map_err(|e| Error::Offline(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp
            .body_mut()
            .with_config()
            .limit(4 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| Error::Offline(e.to_string()))?;
        if !(200..300).contains(&status) {
            return Err(refused(status, &text));
        }
        serde_json::from_str(&text).map_err(|e| Error::Malformed(e.to_string()))
    }

    /// Is the worker there and does it know this computer? Answers within a few seconds either way.
    pub fn health(&self) -> Result<Health, Error> {
        let v = self.json("GET", "/v1/health", None, true)?;
        if v["name"].as_str() != Some("songengine") {
            return Err(Error::Malformed("another program answers at that address".into()));
        }
        if v["worker"].as_bool() != Some(true) {
            return Err(Error::Malformed(
                "that engine isn't running as a worker (start it with --lan)".into(),
            ));
        }
        let mut h = Health {
            version: v["version"].as_str().unwrap_or_default().to_string(),
            busy: v["busy"].as_bool().unwrap_or(false),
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

    /// What the worker has for each step, with licences.
    pub fn models(&self) -> Result<Vec<crate::Model>, Error> {
        let v = self.json("GET", "/v1/models", None, true)?;
        serde_json::from_value(v["models"].clone()).map_err(|e| Error::Malformed(e.to_string()))
    }

    /// Send a song's audio. `progress` gets (bytes sent, the file's size). Returns the upload's id.
    pub fn upload(&self, file: &Path, progress: &dyn Fn(u64, u64)) -> Result<String, Error> {
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "song".into());
        let f =
            std::fs::File::open(file).map_err(|e| Error::Offline(format!("couldn't read {name}: {e}")))?;
        let size = f.metadata().map(|m| m.len()).unwrap_or(0);
        struct Counting<'a, R> {
            inner: R,
            sent: u64,
            size: u64,
            progress: &'a dyn Fn(u64, u64),
        }
        impl<R: Read> Read for Counting<'_, R> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let n = self.inner.read(buf)?;
                self.sent += n as u64;
                (self.progress)(self.sent, self.size);
                Ok(n)
            }
        }
        let mut reader = Counting {
            inner: f,
            sent: 0,
            size,
            progress,
        };
        // (the name as plain ASCII: header values can't carry every character, and the worker only shows it)
        let header_name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii() && !c.is_ascii_control() {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let mut resp = self
            .agent
            .post(format!("{}/v1/uploads", self.base))
            .header("Authorization", self.auth())
            .header("Content-Type", "application/octet-stream")
            .header("Content-Length", size.to_string())
            .header("X-File-Name", header_name)
            .send(ureq::SendBody::from_reader(&mut reader))
            .map_err(|e| Error::Offline(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| Error::Offline(e.to_string()))?;
        if status != 201 {
            return Err(refused(status, &text));
        }
        serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v["upload"].as_str().map(str::to_string))
            .ok_or_else(|| Error::Malformed("no upload id in the worker's answer".into()))
    }

    /// Make a song from an upload.
    pub fn import(&self, upload: &str, options: &ImportOptions) -> Result<Job, Error> {
        let opts = options.to_json();
        let v = self.json(
            "POST",
            "/v1/jobs",
            Some(json!({"kind": "import", "upload": upload, "options": opts})),
            false,
        )?;
        serde_json::from_value(v["job"].clone()).map_err(|e| Error::Malformed(e.to_string()))
    }

    pub fn job(&self, id: &str) -> Result<Job, Error> {
        let v = self.json("GET", &format!("/v1/jobs/{id}"), None, false)?;
        serde_json::from_value(v["job"].clone()).map_err(|e| Error::Malformed(e.to_string()))
    }

    pub fn cancel(&self, id: &str) -> Result<(), Error> {
        self.json("POST", &format!("/v1/jobs/{id}/cancel"), None, false)
            .map(|_| ())
    }

    /// Have the worker forget a job and delete whatever of it is still there.
    pub fn forget(&self, id: &str) -> Result<(), Error> {
        self.json("DELETE", &format!("/v1/jobs/{id}"), None, false)
            .map(|_| ())
    }

    /// Take the finished song back into `songs_dir` as one feedpak file named `pack_name`. It is downloaded
    /// under a hidden name, checked (a zip with a manifest, and no member that points outside itself), then
    /// renamed. A song of that name already there is left alone, and said. `progress`: (bytes, the size).
    pub fn collect(
        &self,
        job_id: &str,
        pack_name: &str,
        songs_dir: &Path,
        progress: &dyn Fn(u64, Option<u64>),
    ) -> Result<PathBuf, Error> {
        // the worker names the song: only a plain file name ending .feedpak is taken from it
        let name = Path::new(pack_name)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".feedpak") && !n.starts_with('.') && n.len() > 8)
            .unwrap_or_else(|| "Song from the worker.feedpak".into());
        let dest = songs_dir.join(&name);
        if dest.exists() {
            return Err(Error::Refused {
                status: 409,
                message: format!(
                    "{} is in your songs folder already",
                    name.trim_end_matches(".feedpak")
                ),
            });
        }
        let resp = self
            .agent
            .get(format!("{}/v1/jobs/{job_id}/result", self.base))
            .header("Authorization", self.auth())
            .call()
            .map_err(|e| Error::Offline(e.to_string()))?;
        let status = resp.status().as_u16();
        if status != 200 {
            let mut resp = resp;
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(refused(status, &text));
        }
        let total = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        std::fs::create_dir_all(songs_dir).map_err(|e| Error::Offline(e.to_string()))?;
        let part = songs_dir.join(format!(".{name}.part"));
        let result = (|| -> Result<(), Error> {
            let io = |e: std::io::Error| Error::Offline(format!("the download broke off: {e}"));
            let mut out = std::fs::File::create(&part).map_err(io)?;
            let mut reader = resp.into_body().into_with_config().limit(MAX_RESULT).reader();
            let mut buf = vec![0u8; 256 * 1024];
            let mut got = 0u64;
            loop {
                let n = reader.read(&mut buf).map_err(io)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n]).map_err(io)?;
                got += n as u64;
                progress(got, total);
            }
            out.flush().map_err(io)?;
            if total.is_some_and(|t| t != got) {
                return Err(Error::Offline("the download broke off part-way".into()));
            }
            check_pack(&part)?;
            std::fs::rename(&part, &dest).map_err(io)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        result.map(|()| dest)
    }
}

/// A downloaded file is a song only if it is a zip with a manifest and no member that points outside itself.
fn check_pack(file: &Path) -> Result<(), Error> {
    let bad = |m: &str| Error::Malformed(format!("what the worker sent isn't a song package ({m})"));
    let f = std::fs::File::open(file).map_err(|e| bad(&e.to_string()))?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| bad(&e.to_string()))?;
    let mut manifest = false;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| bad(&e.to_string()))?;
        let name = entry.name().map_err(|e| bad(&e.to_string()))?.into_owned();
        if entry.enclosed_name().is_none() || name.starts_with('/') || name.split('/').any(|p| p == "..") {
            return Err(bad(&format!("a file in it points outside it: {name}")));
        }
        manifest |= name == "manifest.yaml";
    }
    if !manifest {
        return Err(bad("no manifest.yaml"));
    }
    Ok(())
}
