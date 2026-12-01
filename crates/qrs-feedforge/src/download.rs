//! A listing's file, from the outside host its link names into the library, treated as untrusted all the way.
//!
//! FeedForge hosts nothing: a download link points at Dropbox, Google Drive or another host. The steps:
//!
//! 1. `plan`: which host is it, and what address gives the file itself, not the page that offers it. A host with
//!    no handler is refused by name (the caller offers to open the link in the browser).
//! 2. `fetch`: stream to a hidden `.part` file in the destination folder. https only; every redirect must stay
//!    within the host's own family of addresses; a hard size cap; cancellable.
//! 3. `check`: the bytes must be a song package (a zip with `manifest.yaml`, or a PSARC), never a web page, and
//!    no zip entry may point outside the package.
//! 4. Only then is the file given its final name. Anything that fails leaves nothing behind.
//!
//! Nothing here knows the FeedForge access key: these functions take a link, so they have no key to send.
//!
//! `Limiter` keeps the link requests (which FeedForge counts) under its per-minute limit, and stops asking until
//! the time FeedForge names when the day's limit is reached.

use std::collections::VecDeque;
use std::fmt;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// FeedForge's download limit, from its response headers on 2026-12-01, is 60 a minute. This stays well under.
pub const PER_MINUTE: u32 = 15;

#[derive(Debug, Clone, PartialEq)]
pub enum DownloadError {
    /// No way to fetch from this host (named for the player).
    Unsupported(String),
    /// Not an https address.
    Insecure(String),
    /// A redirect to somewhere that isn't the file host's own.
    WentElsewhere(String),
    /// Bigger than the limit (bytes).
    TooLarge(u64),
    /// The host sent a web page, not the file (often: too many people fetched it; try later).
    WebPage,
    /// Not a song package.
    NotASong(String),
    /// A package with an entry pointing outside itself.
    UnsafePath(String),
    Cancelled,
    /// The host answered with an error.
    HostSaid(u16),
    /// The connection or the disk failed.
    Broken(String),
}

impl fmt::Display for DownloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DownloadError::Unsupported(h) => write!(
                f,
                "quickRS can't fetch from {h} yet: open the link in your browser"
            ),
            DownloadError::Insecure(u) => write!(f, "{u} isn't an https address"),
            DownloadError::WentElsewhere(h) => {
                write!(f, "the download was sent on to {h}, which isn't the file's host")
            }
            DownloadError::TooLarge(n) => write!(f, "the file is over the {} MB limit", n / 1_000_000),
            DownloadError::WebPage => write!(f, "the host sent a web page, not the song: try again later"),
            DownloadError::NotASong(why) => write!(f, "that file isn't a song package ({why})"),
            DownloadError::UnsafePath(p) => {
                write!(f, "the package holds a file that points outside itself ({p})")
            }
            DownloadError::Cancelled => write!(f, "cancelled"),
            DownloadError::HostSaid(s) => write!(f, "the file's host answered {s}"),
            DownloadError::Broken(m) => write!(f, "the download broke off: {m}"),
        }
    }
}

impl std::error::Error for DownloadError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Dropbox,
    GoogleDrive,
    /// A plain link to a package file: redirects must stay on the same host.
    Direct,
}

/// What to ask for, and whose addresses a redirect may go to.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub family: Family,
    pub url: String,
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_bytes: u64,
    /// Plain http on this computer's own loopback address (the tests' server). Never set in the app.
    pub allow_loopback_http: bool,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_bytes: 300 * 1024 * 1024,
            allow_loopback_http: false,
        }
    }
}

const PACKAGE_SUFFIXES: [&str; 4] = [".feedpak", ".sloppak", ".psarc", ".zip"];

/// (scheme, host with port, path, query) of an absolute URL.
fn parts(url: &str) -> Option<(&str, &str, &str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let rest = rest.split('#').next()?;
    let (authority, tail) = match rest.find(['/', '?']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let host = authority.rsplit('@').next()?;
    let (path, query) = tail.split_once('?').unwrap_or((tail, ""));
    (!host.is_empty()).then_some((scheme, host, if path.is_empty() { "/" } else { path }, query))
}

fn is_loopback(host: &str) -> bool {
    let name = host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host);
    matches!(name, "127.0.0.1" | "localhost" | "[::1]")
}

fn secure(url: &str, limits: Limits) -> Result<(), DownloadError> {
    match parts(url) {
        Some(("https", ..)) => Ok(()),
        Some(("http", host, ..)) if limits.allow_loopback_http && is_loopback(host) => Ok(()),
        _ => Err(DownloadError::Insecure(
            url.split('?').next().unwrap_or(url).to_string(),
        )),
    }
}

fn within(host: &str, domain: &str) -> bool {
    let host = host
        .rsplit_once(':')
        .map(|(h, _)| h)
        .unwrap_or(host)
        .to_lowercase();
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// Is `host` one of this family's own addresses (`first` is the host the download started on)?
fn in_family(family: Family, host: &str, first: &str) -> bool {
    match family {
        Family::Dropbox => within(host, "dropbox.com") || within(host, "dropboxusercontent.com"),
        Family::GoogleDrive => within(host, "google.com") || within(host, "googleusercontent.com"),
        Family::Direct => host.eq_ignore_ascii_case(first),
    }
}

/// Which host a link is on, and the address that gives the file itself.
pub fn plan(link: &str, limits: Limits) -> Result<Plan, DownloadError> {
    secure(link, limits)?;
    let (_, host, path, query) = parts(link).ok_or_else(|| DownloadError::Insecure(link.to_string()))?;
    let base = link.split(['?', '#']).next().unwrap_or(link);
    if within(host, "dropbox.com") {
        // the same link with dl=1 is the file, where dl=0 is the page around it
        let mut q: Vec<&str> = query
            .split('&')
            .filter(|kv| !kv.is_empty() && !kv.starts_with("dl="))
            .collect();
        q.push("dl=1");
        return Ok(Plan {
            family: Family::Dropbox,
            url: format!("{base}?{}", q.join("&")),
        });
    }
    if within(host, "drive.google.com") || within(host, "drive.usercontent.google.com") {
        let from_path = path.split("/d/").nth(1).and_then(|s| s.split('/').next());
        let from_query = query.split('&').find_map(|kv| kv.strip_prefix("id="));
        let id = from_path.or(from_query).filter(|id| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
        return match id {
            Some(id) => Ok(Plan {
                family: Family::GoogleDrive,
                url: format!(
                    "https://drive.usercontent.google.com/download?id={id}&export=download&confirm=t"
                ),
            }),
            None => Err(DownloadError::NotASong(
                "a Google Drive link with no file in it".into(),
            )),
        };
    }
    for (domain, name) in [
        ("mediafire.com", "MediaFire"),
        ("proton.me", "Proton Drive"),
        ("mega.nz", "MEGA"),
    ] {
        if within(host, domain) {
            return Err(DownloadError::Unsupported(name.into()));
        }
    }
    let lower = path.to_lowercase();
    if PACKAGE_SUFFIXES.iter().any(|s| lower.ends_with(s)) {
        return Ok(Plan {
            family: Family::Direct,
            url: link.split('#').next().unwrap_or(link).to_string(),
        });
    }
    Err(DownloadError::Unsupported(host.to_string()))
}

/// A file name that tells listings apart and is safe on every system: "Artist - Title (ff-1a2b3c4d)".
pub fn file_stem(artist: &str, title: &str, id: &str) -> String {
    let clean = |s: &str| {
        let s: String = s
            .chars()
            .map(|c| {
                if c.is_control() || r#"/\:*?"<>|"#.contains(c) {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .trim_matches('.')
            .chars()
            .take(80)
            .collect::<String>()
    };
    let tag: String = id.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
    let (artist, title) = (clean(artist), clean(title));
    let name = match (artist.is_empty(), title.is_empty()) {
        (false, false) => format!("{artist} - {title}"),
        (true, false) => title,
        (false, true) => artist,
        (true, true) => "song".to_string(),
    };
    format!("{name} (ff-{tag})")
}

/// What a checked file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Feedpak,
    Psarc,
}

/// Is this file a song package, and a safe one?
pub fn check(path: &Path) -> Result<Kind, DownloadError> {
    let broken = |e: std::io::Error| DownloadError::Broken(e.to_string());
    let mut head = [0u8; 512];
    let n = File::open(path)
        .and_then(|mut f| f.read(&mut head))
        .map_err(broken)?;
    let head = &head[..n];
    if head.starts_with(b"PSAR") {
        return Ok(Kind::Psarc);
    }
    if !head.starts_with(b"PK\x03\x04") {
        let text = String::from_utf8_lossy(head).trim_start().to_lowercase();
        return Err(if text.starts_with('<') {
            DownloadError::WebPage
        } else {
            DownloadError::NotASong("not a zip or a PSARC".into())
        });
    }
    let zip = zip::ZipArchive::new(File::open(path).map_err(broken)?)
        .map_err(|e| DownloadError::NotASong(format!("a damaged zip: {e}")))?;
    let mut has_manifest = false;
    for name in zip.file_names() {
        let name = name.map_err(|e| DownloadError::NotASong(format!("a damaged zip: {e}")))?;
        let unsafe_path = name.starts_with('/')
            || name.starts_with('\\')
            || name.contains(':')
            || name.split(['/', '\\']).any(|part| part == "..");
        if unsafe_path {
            return Err(DownloadError::UnsafePath(name.chars().take(80).collect()));
        }
        has_manifest |= name == "manifest.yaml";
    }
    if has_manifest {
        Ok(Kind::Feedpak)
    } else {
        Err(DownloadError::NotASong("no manifest.yaml in it".into()))
    }
}

/// Fetch a planned download into `dir` as `stem` plus the right extension. `progress` gets (bytes so far, the
/// size when the host says it). Returns the finished file's path; on any failure nothing is left in `dir`.
pub fn fetch(
    plan: &Plan,
    dir: &Path,
    stem: &str,
    limits: Limits,
    progress: &dyn Fn(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<PathBuf, DownloadError> {
    std::fs::create_dir_all(dir).map_err(|e| DownloadError::Broken(e.to_string()))?;
    let part = dir.join(format!(".{stem}.part"));
    let result = stream(plan, &part, limits, progress, cancel)
        .and_then(|()| check(&part))
        .and_then(|kind| {
            let done = dir.join(format!(
                "{stem}.{}",
                if kind == Kind::Psarc { "psarc" } else { "feedpak" }
            ));
            std::fs::rename(&part, &done).map_err(|e| DownloadError::Broken(e.to_string()))?;
            Ok(done)
        });
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn stream(
    plan: &Plan,
    part: &Path,
    limits: Limits,
    progress: &dyn Fn(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<(), DownloadError> {
    // no key, no cookies, and redirects followed by hand so each hop can be checked
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(30 * 60)))
        .user_agent(crate::Client::user_agent())
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let first = parts(&plan.url).map(|p| p.1.to_string()).unwrap_or_default();
    let mut url = plan.url.clone();
    let mut resp = None;
    for _ in 0..6 {
        secure(&url, limits)?;
        let (scheme, host, ..) = parts(&url).ok_or_else(|| DownloadError::Insecure(url.clone()))?;
        if !in_family(plan.family, host, &first) {
            return Err(DownloadError::WentElsewhere(host.to_string()));
        }
        let origin = format!("{scheme}://{host}");
        let r = agent
            .get(&url)
            .call()
            .map_err(|e| DownloadError::Broken(e.to_string()))?;
        let status = r.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let to = r
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string();
            url = if to.starts_with('/') {
                format!("{origin}{to}")
            } else {
                to
            };
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(DownloadError::HostSaid(status));
        }
        resp = Some(r);
        break;
    }
    let resp = resp.ok_or_else(|| DownloadError::Broken("too many redirects".into()))?;
    let total = resp.body().content_length();
    if total.is_some_and(|t| t > limits.max_bytes) {
        return Err(DownloadError::TooLarge(limits.max_bytes));
    }
    let broken = |e: std::io::Error| DownloadError::Broken(e.to_string());
    let mut reader = resp
        .into_body()
        .into_with_config()
        .limit(limits.max_bytes + 1)
        .reader();
    let mut out = File::create(part).map_err(broken)?;
    let (mut buf, mut got) = (vec![0u8; 64 * 1024], 0u64);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(DownloadError::Cancelled);
        }
        let n = reader.read(&mut buf).map_err(|e| {
            // reading past the limit is reported by the reader as an error of its own
            if got >= limits.max_bytes {
                DownloadError::TooLarge(limits.max_bytes)
            } else {
                broken(e)
            }
        })?;
        if n == 0 {
            break;
        }
        got += n as u64;
        if got > limits.max_bytes {
            return Err(DownloadError::TooLarge(limits.max_bytes));
        }
        out.write_all(&buf[..n]).map_err(broken)?;
        progress(got, total);
    }
    if total.is_some_and(|t| got < t) {
        return Err(DownloadError::Broken(format!(
            "{got} of {} bytes arrived",
            total.unwrap_or(0)
        )));
    }
    out.flush().map_err(broken)
}

/// Keeps link requests under a per-minute limit, and silent until a time FeedForge names.
#[derive(Debug, Clone)]
pub struct Limiter {
    per_minute: u32,
    /// When (seconds, any steady clock) the last requests started.
    recent: VecDeque<u64>,
    blocked_until: Option<u64>,
}

impl Limiter {
    pub fn new(per_minute: u32) -> Limiter {
        Limiter {
            per_minute: per_minute.max(1),
            recent: VecDeque::new(),
            blocked_until: None,
        }
    }

    /// May a request start now? `Err` is how many seconds to wait.
    pub fn try_start(&mut self, now: u64) -> Result<(), u64> {
        if let Some(until) = self.blocked_until {
            if now < until {
                return Err(until - now);
            }
            self.blocked_until = None;
        }
        while self.recent.front().is_some_and(|t| now.saturating_sub(*t) >= 60) {
            self.recent.pop_front();
        }
        if self.recent.len() as u32 >= self.per_minute {
            return Err(60 - now.saturating_sub(self.recent[0]));
        }
        self.recent.push_back(now);
        Ok(())
    }

    /// FeedForge said the limit is reached: ask nothing until then.
    pub fn block_until(&mut self, when: u64) {
        self.blocked_until = Some(when);
    }
}

/// Downloads waiting their turn. None is ever dropped: one that can't start yet stays at the front.
#[derive(Debug, Clone)]
pub struct Queue<T> {
    waiting: VecDeque<T>,
    pub limiter: Limiter,
}

impl<T> Queue<T> {
    pub fn new(per_minute: u32) -> Queue<T> {
        Queue {
            waiting: VecDeque::new(),
            limiter: Limiter::new(per_minute),
        }
    }
    pub fn push(&mut self, item: T) {
        self.waiting.push_back(item);
    }
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }
    /// The downloads that may start now, in the order they were asked for.
    pub fn ready(&mut self, now: u64) -> Vec<T> {
        let mut out = vec![];
        while !self.waiting.is_empty() && self.limiter.try_start(now).is_ok() {
            out.extend(self.waiting.pop_front());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HTTPS_ONLY: Limits = Limits {
        max_bytes: 1_000_000,
        allow_loopback_http: false,
    };

    #[test]
    fn a_dropbox_link_is_asked_for_the_file_not_the_page() {
        let p = plan(
            "https://www.dropbox.com/scl/fi/abc/Song.feedpak?rlkey=k1&dl=0",
            HTTPS_ONLY,
        )
        .unwrap();
        assert_eq!(p.family, Family::Dropbox);
        assert_eq!(
            p.url,
            "https://www.dropbox.com/scl/fi/abc/Song.feedpak?rlkey=k1&dl=1"
        );
    }

    #[test]
    fn a_google_drive_link_of_either_shape_gives_its_file() {
        let want = "https://drive.usercontent.google.com/download?id=1AbC-d_9&export=download&confirm=t";
        for link in [
            "https://drive.google.com/file/d/1AbC-d_9/view?usp=sharing",
            "https://drive.google.com/open?id=1AbC-d_9",
            "https://drive.google.com/uc?export=download&id=1AbC-d_9",
        ] {
            assert_eq!(
                plan(link, HTTPS_ONLY).unwrap(),
                Plan {
                    family: Family::GoogleDrive,
                    url: want.into()
                }
            );
        }
        assert!(matches!(
            plan("https://drive.google.com/drive/folders/", HTTPS_ONLY),
            Err(DownloadError::NotASong(_))
        ));
    }

    #[test]
    fn hosts_with_no_handler_are_named_and_plain_http_is_refused() {
        assert_eq!(
            plan("https://www.mediafire.com/file/x/a.feedpak/file", HTTPS_ONLY),
            Err(DownloadError::Unsupported("MediaFire".into()))
        );
        assert_eq!(
            plan("https://drive.proton.me/urls/ABC#pw", HTTPS_ONLY),
            Err(DownloadError::Unsupported("Proton Drive".into()))
        );
        assert_eq!(
            plan("https://example.org/page", HTTPS_ONLY),
            Err(DownloadError::Unsupported("example.org".into()))
        );
        assert!(matches!(
            plan("http://example.org/a.feedpak", HTTPS_ONLY),
            Err(DownloadError::Insecure(_))
        ));
        assert!(matches!(
            plan("http://127.0.0.1:9/a.feedpak", HTTPS_ONLY),
            Err(DownloadError::Insecure(_))
        ));
        let direct = plan("https://files.example.org/packs/A%20B.FEEDPAK?x=1", HTTPS_ONLY).unwrap();
        assert_eq!(direct.family, Family::Direct);
    }

    #[test]
    fn a_redirect_stays_in_the_family() {
        assert!(in_family(
            Family::Dropbox,
            "uc123.dl.dropboxusercontent.com",
            "www.dropbox.com"
        ));
        assert!(!in_family(
            Family::Dropbox,
            "dropbox.com.evil.example",
            "www.dropbox.com"
        ));
        assert!(!in_family(Family::Dropbox, "evildropbox.com", "www.dropbox.com"));
        assert!(in_family(
            Family::GoogleDrive,
            "doc-0c-docs.googleusercontent.com",
            "drive.usercontent.google.com"
        ));
        assert!(in_family(
            Family::Direct,
            "Files.Example.org",
            "files.example.org"
        ));
        assert!(!in_family(Family::Direct, "cdn.example.org", "files.example.org"));
    }

    #[test]
    fn file_names_are_safe_and_tell_listings_apart() {
        assert_eq!(
            file_stem("AC/DC", "Back: In \"Black\"?", "clx9-ab12cd34ef"),
            "AC DC - Back In Black (ff-clx9ab12)"
        );
        assert_ne!(file_stem("A", "B", "id-one-11"), file_stem("A", "B", "id-two-22"));
        assert_eq!(file_stem("", "..", "x"), "song (ff-x)");
    }

    #[test]
    fn the_limiter_never_lets_a_minute_go_over_and_loses_nothing() {
        let mut q: Queue<u32> = Queue::new(PER_MINUTE);
        (0..30).for_each(|i| q.push(i));
        let mut started: Vec<(u64, u32)> = vec![];
        for now in 0..200u64 {
            started.extend(q.ready(now).into_iter().map(|i| (now, i)));
        }
        assert_eq!(
            started.iter().map(|s| s.1).collect::<Vec<_>>(),
            (0..30).collect::<Vec<_>>()
        );
        for t in 0..200u64 {
            let in_minute = started.iter().filter(|(at, _)| *at >= t && *at < t + 60).count();
            assert!(
                in_minute <= PER_MINUTE as usize,
                "{in_minute} started in the minute from {t}"
            );
        }
        assert_eq!(q.waiting(), 0);
    }

    #[test]
    fn told_the_day_is_used_up_nothing_is_asked_until_the_time_given() {
        let mut q: Queue<&str> = Queue::new(PER_MINUTE);
        q.push("a");
        q.limiter.block_until(5_000);
        assert!(q.ready(100).is_empty());
        assert_eq!(q.limiter.try_start(100), Err(4_900));
        assert_eq!(q.waiting(), 1);
        assert_eq!(q.ready(5_000), vec!["a"]);
    }
}
