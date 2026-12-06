//! Installing the song engine on this computer (SongFu's own: Settings > Library > Song engine).
//!
//! Everything goes in one folder, `<data folder>/engine`:
//!
//! ```text
//! uv                      the uv the manifest pins (never the person's own)
//! python/  cache/         what uv installs and keeps
//! bin/ffmpeg              the FFmpeg that comes with the engine
//! engine-<version>-<commit>/   the engine's code, with its .venv
//! models/  state/         model files, and what the engine keeps
//! installed.json          what is installed (the engine's `setup` writes it last)
//! ```
//!
//! The app does the small first part: read the manifest, fetch uv and the engine's code, check both against the
//! manifest's checksums, unpack them. The engine's own `setup.py` does the rest (FFmpeg, the Python packages, the
//! model files) and says how far it is, one JSON object per line. The same `setup.py` installs a worker on a
//! machine without SongFu, so there is one copy of that logic.
//!
//! Nothing outside the folder is changed, so removing the engine is deleting the folder.

use std::collections::HashMap;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use qrs_library::Config;
use serde_json::Value;

use crate::update;

/// The folder inside the data folder.
pub const FOLDER: &str = "engine";
pub const INSTALLED: &str = "installed.json";
/// The manifest of the engine that goes with a release: `<this>/v0.1.5`.
pub const MANIFEST_BASE: &str = "https://songfu.app/api/engine";
/// The page that says how to install the engine on another computer.
pub const WORKER_GUIDE: &str = "https://songfu.app/docs/worker";
/// The page of the paid service that makes the same song without an install.
#[cfg_attr(not(feature = "transcribed"), allow(dead_code))]
pub const TRANSCRIBED_PAGE: &str = "https://songfu.app/transcribed";
/// The Python the engine runs on (uv installs it).
const PYTHON: &str = "3.12";

/// Where the engine is installed for the data folder `cfg` is in.
pub fn home(cfg: &Config) -> PathBuf {
    cfg.path.parent().unwrap_or(Path::new(".")).join(FOLDER)
}

/// The manifest to install from: the one of this SongFu's release (`QUICKRS_ENGINE_MANIFEST` names another, a
/// file or an address: tests, and trying a release before it is out).
pub fn manifest_url() -> String {
    std::env::var("QUICKRS_ENGINE_MANIFEST")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("{MANIFEST_BASE}/v{}", env!("CARGO_PKG_VERSION")))
}

/// This computer as the manifest names it. None for one the engine has no build for.
pub fn platform_key() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Some("macos-arm64"),
        ("macos", "x86_64") => Some("macos-x64"),
        ("windows", "x86_64") => Some("windows-x64"),
        ("linux", "x86_64") => Some("linux-x64"),
        ("linux", "aarch64") => Some("linux-arm64"),
        _ => None,
    }
}

/// A program's file name on this system.
fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

// -- what is installed ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Installed {
    pub version: String,
    pub build: String,
    /// The folder inside the home that holds this engine.
    pub engine: String,
    pub parts: Vec<String>,
    /// What songs are made on: "mps", "cuda", "cpu".
    pub gpu: Option<String>,
    /// Where the source of the FFmpeg that came with it is (an https address), for the notice on the card.
    pub ffmpeg_source: Option<String>,
}

impl Installed {
    pub fn has(&self, part: &str) -> bool {
        self.parts.iter().any(|p| p == part)
    }
}

pub fn parse_installed(json: &str) -> Option<Installed> {
    let v: Value = serde_json::from_str(json).ok()?;
    let engine = v["engine"].as_str()?.to_string();
    // (a name, never a path: it is joined to the home)
    if engine.is_empty() || engine.contains(['/', '\\']) || engine.starts_with('.') {
        return None;
    }
    Some(Installed {
        version: v["version"].as_str().unwrap_or("").to_string(),
        build: v["build"].as_str().unwrap_or("").to_string(),
        engine,
        parts: v["parts"]
            .as_array()
            .map(|a| a.iter().filter_map(|p| p.as_str().map(str::to_string)).collect())
            .unwrap_or_default(),
        gpu: v["torch"]["gpu"].as_str().map(str::to_string),
        // (shown on the card as written, so only something that reads as an address)
        ffmpeg_source: v["ffmpeg"]["source_url"]
            .as_str()
            .filter(|u| u.starts_with("https://") && u.len() < 200 && !u.contains(char::is_whitespace))
            .map(str::to_string),
    })
}

/// The engine installed in `home`: what installed.json says, when the program it names is there.
pub fn installed(home: &Path) -> Option<Installed> {
    let inst = parse_installed(&std::fs::read_to_string(home.join(INSTALLED)).ok()?)?;
    program(home, &inst).is_file().then_some(inst)
}

/// The installed engine's folder (the one with its pyproject.toml).
pub fn engine_folder(home: &Path) -> Option<PathBuf> {
    installed(home).map(|i| home.join(i.engine))
}

/// The program that is the installed engine.
pub fn program(home: &Path, inst: &Installed) -> PathBuf {
    program_in(&home.join(&inst.engine))
}

/// The engine's program inside an engine folder's own environment.
pub fn program_in(engine: &Path) -> PathBuf {
    engine
        .join(".venv")
        .join(if cfg!(windows) { "Scripts" } else { "bin" })
        .join(exe("songengine"))
}

/// `dir` is the engine installed in the folder above it (not one run from a source tree).
pub fn is_installed_engine(dir: &Path) -> bool {
    dir.parent()
        .is_some_and(|home| installed(home).is_some_and(|i| home.join(i.engine) == dir))
}

// -- the manifest -----------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    pub download_mb: u64,
    pub disk_mb: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub version: String,
    pub build: String,
    pub pack: Item,
    /// The uv for this computer. None when the release has no engine for it.
    pub uv: Option<Item>,
    pub sizes: HashMap<String, Sizes>,
    /// The manifest as it came (handed to setup as a file, so it reads the same one).
    pub text: String,
}

fn item(v: &Value, what: &str) -> Result<Item, String> {
    let url = v["url"].as_str().unwrap_or("").to_string();
    let sha256 = v["sha256"].as_str().unwrap_or("").to_ascii_lowercase();
    if url.is_empty() || sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "the engine's list of files gives no address or checksum for {what}"
        ));
    }
    let name = v["name"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| url.rsplit('/').next().unwrap_or(what).to_string());
    // (a file name, never a path: it is joined to the downloads folder)
    let name = name.rsplit(['/', '\\']).next().unwrap_or(what).to_string();
    Ok(Item {
        name,
        url,
        size: v["size"].as_u64().unwrap_or(0),
        sha256,
    })
}

/// Read a manifest for the computer `key` names.
pub fn parse_manifest(json: &str, key: &str) -> Result<Manifest, String> {
    let v: Value =
        serde_json::from_str(json).map_err(|_| "the engine's list of files can't be read".to_string())?;
    if v["manifest"].as_u64() != Some(1) {
        return Err(
            "the engine's list of files is of a kind this SongFu doesn't know: update SongFu".to_string(),
        );
    }
    let platform = &v["platforms"][key];
    let sizes = v["sizes"]
        .as_object()
        .map(|o| {
            o.iter()
                .filter_map(|(k, s)| {
                    Some((
                        k.clone(),
                        Sizes {
                            download_mb: s["download_mb"].as_u64()?,
                            disk_mb: s["disk_mb"].as_u64()?,
                        },
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Manifest {
        version: v["version"].as_str().unwrap_or("").to_string(),
        build: v["build"].as_str().unwrap_or("").to_string(),
        pack: item(&v["pack"], "the engine")?,
        uv: if platform.is_object() {
            Some(item(&platform["uv"], "uv")?)
        } else {
            None
        },
        sizes,
        text: json.to_string(),
    })
}

/// The engine folder's name for a release: `engine-0.1.5-7ba2015` (the same name the engine's own setup gives).
pub fn engine_name(version: &str, build: &str) -> String {
    let mut name = String::from("engine");
    for word in [version, build]
        .iter()
        .filter_map(|s| s.split_whitespace().next())
    {
        name.push('-');
        name.extend(
            word.chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+')),
        );
    }
    name
}

/// An NVIDIA card is here (its driver's own tool answers). Asked once.
pub fn has_nvidia() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(ask_nvidia)
}

fn ask_nvidia() -> bool {
    Command::new("nvidia-smi")
        .arg("-L")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Which PyTorch this computer gets, as the manifest's `sizes` names it (the engine's setup makes the choice; this
/// is the same rule, to say the sizes before starting).
pub fn torch_build(key: &str, nvidia: bool) -> &'static str {
    if key.starts_with("macos") {
        "apple"
    } else if nvidia || key == "linux-arm64" {
        "cuda"
    } else {
        "cpu"
    }
}

/// Megabytes free on the disk `path` is on (or will be on). None when it can't be asked.
pub fn free_mb(path: &Path) -> Option<u64> {
    let mut probe = path;
    while !probe.exists() {
        probe = probe.parent()?;
    }
    free_bytes(probe).map(|b| b >> 20)
}

#[cfg(unix)]
fn free_bytes(dir: &Path) -> Option<u64> {
    let out = Command::new("df")
        .arg("-Pk")
        .arg(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    parse_df(&String::from_utf8_lossy(&out.stdout))
}

/// The bytes available in `df -Pk`'s answer (its last line: file system, blocks, used, available, ...).
#[cfg_attr(not(unix), allow(dead_code))]
fn parse_df(text: &str) -> Option<u64> {
    let line = text.lines().rfind(|l| !l.trim().is_empty())?;
    // (a file system's name may hold spaces: count from the end, where "Capacity" and "Mounted on" follow)
    let words: Vec<&str> = line.split_whitespace().collect();
    let at = words.iter().rposition(|w| w.ends_with('%'))?;
    words
        .get(at.checked_sub(1)?)?
        .parse::<u64>()
        .ok()
        .map(|kb| kb * 1024)
}

#[cfg(windows)]
fn free_bytes(dir: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::core::HSTRING;
    let mut free = 0u64;
    // SAFETY: `free` outlives the call, and the path is a string Windows only reads.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir.as_os_str()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

#[cfg(not(any(unix, windows)))]
fn free_bytes(_dir: &Path) -> Option<u64> {
    None
}

/// Why a first install can't start on this disk, when it can't.
pub fn too_small(need_mb: u64, free_mb: Option<u64>) -> Option<String> {
    let free = free_mb?;
    (need_mb > 0 && free < need_mb).then(|| {
        format!(
            "The song engine needs about {:.1} GB of disk and this one has {:.1} GB free. Free some space and try \
             again.",
            need_mb as f64 / 1000.0,
            free as f64 / 1000.0
        )
    })
}

// -- doing it ---------------------------------------------------------------------------------------------------------

/// How far a job is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// The step's short name: manifest, uv, engine, ffmpeg, packages, models.
    pub step: String,
    /// The step in plain words, with megabytes when a download knows them.
    pub message: String,
    /// 0 to 1 within the step, when the step knows.
    pub fraction: Option<f32>,
}

/// Why a job ended without finishing.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    Cancelled,
    Failed(String),
}

impl From<String> for Stop {
    fn from(why: String) -> Stop {
        Stop::Failed(why)
    }
}

type Say<'a> = &'a dyn Fn(Progress);

fn say(to: Say, step: &str, message: impl Into<String>, fraction: Option<f32>) {
    to(Progress {
        step: step.to_string(),
        message: message.into(),
        fraction,
    });
}

fn megabytes(done: u64, total: Option<u64>) -> String {
    let mb = |n: u64| format!("{:.0} MB", n as f64 / 1e6);
    match total {
        Some(t) if t > 0 => format!("{} of {}", mb(done), mb(t)),
        _ => mb(done),
    }
}

/// Fetch one file the manifest names into `dir`, and check it. A file already there with the right checksum is
/// kept (so an install that was stopped carries on). One that doesn't match is thrown away and never used.
fn fetch_item(
    it: &Item,
    dir: &Path,
    what: &str,
    step: &str,
    to: Say,
    cancel: &AtomicBool,
) -> Result<PathBuf, Stop> {
    let dest = dir.join(&it.name);
    if std::fs::read(&dest).is_ok_and(|b| update::sha256_hex(&b) == it.sha256) {
        return Ok(dest);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    say(to, step, format!("Fetching {what}"), None);
    let known = (it.size > 0).then_some(it.size);
    let bytes = update::fetch_while(&it.url, &|done, total| {
        let total = total.or(known);
        say(
            to,
            step,
            format!("Fetching {what}: {}", megabytes(done, total)),
            total.map(|t| done as f32 / t.max(1) as f32),
        );
        !cancel.load(Ordering::Relaxed)
    })
    .map_err(|e| {
        if cancel.load(Ordering::Relaxed) {
            Stop::Cancelled
        } else {
            Stop::Failed(format!(
                "The download of {what} stopped ({e}). Check the connection and try again: what was already \
                 fetched is kept."
            ))
        }
    })?;
    if update::sha256_hex(&bytes) != it.sha256 {
        return Err(Stop::Failed(format!(
            "The download of {what} was damaged on the way (its checksum doesn't match the published one), so it \
             was thrown away. Try again."
        )));
    }
    let part = dir.join(format!("{}.part", it.name));
    std::fs::write(&part, &bytes)
        .and_then(|()| std::fs::rename(&part, &dest))
        .map_err(|e| format!("couldn't write {}: {e}", dest.display()))?;
    Ok(dest)
}

/// Unpack a .tar.gz into `into`, without its first `strip` folders. Entries that would land outside are refused.
pub fn unpack_tgz(bytes: &[u8], into: &Path, strip: usize) -> Result<(), String> {
    let broken = |e: std::io::Error| format!("the download couldn't be unpacked ({e})");
    std::fs::create_dir_all(into).map_err(broken)?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    for entry in tar.entries().map_err(broken)? {
        let mut entry = entry.map_err(broken)?;
        let path = entry.path().map_err(broken)?.into_owned();
        let rest: PathBuf = path.components().skip(strip).collect();
        if rest.as_os_str().is_empty() {
            continue;
        }
        if !rest
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            return Err(format!("the download has an unsafe path: {}", path.display()));
        }
        let kind = entry.header().entry_type();
        let out = into.join(&rest);
        if kind.is_dir() {
            std::fs::create_dir_all(&out).map_err(broken)?;
        } else if kind.is_file() {
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(broken)?;
            }
            // (unpack keeps the file's mode: the programs stay programs)
            entry.unpack(&out).map_err(broken)?;
        }
        // (links and devices have no place in what we fetch: left out)
    }
    Ok(())
}

/// Put the uv from its archive (a .tar.gz, or a .zip on Windows) at `home/uv`.
fn place_uv(archive: &Path, home: &Path) -> Result<(), String> {
    let bytes = std::fs::read(archive).map_err(|e| format!("couldn't read {}: {e}", archive.display()))?;
    let out = home.join("downloads").join("uv-new");
    if archive.extension().is_some_and(|e| e == "zip") {
        update::extract_zip(&bytes, &out)?;
    } else {
        let _ = std::fs::remove_dir_all(&out);
        unpack_tgz(&bytes, &out, 0)?;
    }
    let found = find_file(&out, &exe("uv"), 3).ok_or("the uv that was fetched has no uv program in it")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&found, std::fs::Permissions::from_mode(0o755));
    }
    let dest = home.join(exe("uv"));
    std::fs::rename(&found, &dest).map_err(|e| format!("couldn't write {}: {e}", dest.display()))?;
    let _ = std::fs::remove_dir_all(&out);
    Ok(())
}

fn find_file(dir: &Path, name: &str, depth: usize) -> Option<PathBuf> {
    let entries: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
    if let Some(p) = entries
        .iter()
        .find(|p| p.is_file() && p.file_name().is_some_and(|n| n == name))
    {
        return Some(p.clone());
    }
    if depth == 0 {
        return None;
    }
    entries
        .iter()
        .filter(|p| p.is_dir())
        .find_map(|p| find_file(p, name, depth - 1))
}

/// The environment for uv and the setup it runs: everything uv writes goes inside the home. (Not UV_NO_CONFIG: it
/// also turns off the `[tool.uv]` tables in the engine's own pyproject.toml.)
fn uv_env(cmd: &mut Command, home: &Path) {
    for name in [
        "VIRTUAL_ENV",
        "UV_PROJECT_ENVIRONMENT",
        "PYTHONPATH",
        "PYTHONHOME",
    ] {
        cmd.env_remove(name);
    }
    cmd.env("SONGENGINE_ROOT", home)
        .env("UV_CACHE_DIR", home.join("cache"))
        .env("UV_PYTHON_INSTALL_DIR", home.join("python"))
        .env("UV_PYTHON_PREFERENCE", "only-managed")
        .env("UV_NO_PROGRESS", "1");
}

/// Run the setup of the engine in `engine` (a folder inside `home`) with `args`, following what it says. Ok is
/// what it installed.
pub fn run_setup(
    home: &Path,
    engine: &Path,
    args: &[String],
    to: Say,
    cancel: &AtomicBool,
) -> Result<Installed, Stop> {
    let script = engine.join("src").join("songengine").join("setup.py");
    let mut cmd = Command::new(home.join(exe("uv")));
    cmd.args(["run", "--no-project", "--python", PYTHON])
        .arg(&script)
        .arg("--root")
        .arg(home)
        .arg("--json")
        .args(args)
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    uv_env(&mut cmd, home);
    // (what uv and Python say beside the JSON lines: kept for the reason, when it fails without giving one)
    let log = home.join("downloads").join("setup.log");
    let _ = std::fs::create_dir_all(home.join("downloads"));
    match std::fs::File::create(&log) {
        Ok(f) => cmd.stderr(Stdio::from(f)),
        Err(_) => cmd.stderr(Stdio::null()),
    };
    let mut child = crate::enginejobs::spawn_grouped(&mut cmd)
        .map_err(|e| format!("The engine's setup couldn't be started ({e})."))?;
    let out = child.stdout.take();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        if let Some(out) = out {
            for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        }
    });
    let mut result: Option<Result<Installed, String>> = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            crate::enginejobs::end_group(&mut child);
            return Err(Stop::Cancelled);
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                match v["step"].as_str().unwrap_or("") {
                    "done" => {
                        result = Some(parse_installed(&v["result"].to_string()).ok_or_else(|| {
                            "The engine's setup finished without saying what it installed.".into()
                        }))
                    }
                    "failed" => {
                        let why = v["error"]
                            .as_str()
                            .or(v["message"].as_str())
                            .unwrap_or("no reason given");
                        result = Some(Err(why.to_string()));
                    }
                    step => say(
                        to,
                        step,
                        v["message"].as_str().unwrap_or(""),
                        v["fraction"].as_f64().map(|f| f as f32),
                    ),
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let ended = child.wait().ok();
    if cancel.load(Ordering::Relaxed) {
        return Err(Stop::Cancelled);
    }
    match (result, ended) {
        (Some(Ok(inst)), Some(s)) if s.success() => Ok(inst),
        (Some(Err(why)), _) => Err(Stop::Failed(why)),
        _ => {
            let said = std::fs::read_to_string(&log).unwrap_or_default();
            let tail: Vec<&str> = said
                .lines()
                .rev()
                .filter(|l| !l.trim().is_empty())
                .take(3)
                .collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            Err(Stop::Failed(if tail.is_empty() {
                "The engine's setup stopped without saying why. Try again.".to_string()
            } else {
                format!("The engine's setup stopped: {}", tail.join(" | "))
            }))
        }
    }
}

/// Fetch and read the manifest at `source` (an address or a file) for this computer.
pub fn fetch_manifest(source: &str) -> Result<Manifest, String> {
    let key = platform_key().ok_or("The song engine has no build for this kind of computer.")?;
    let bytes = update::fetch_while(source, &|_, _| true).map_err(|e| {
        format!(
            "The list of the engine's files couldn't be fetched ({e}). Check the connection and try again."
        )
    })?;
    parse_manifest(&String::from_utf8_lossy(&bytes), key)
}

/// Install the engine `manifest` names into `home`, or bring the one there to it: fetch uv and the engine's code,
/// check and unpack them, and run the engine's setup. An engine already installed keeps working until the new one
/// is ready (its folder is left alone, and installed.json changes last), and one that fails is taken away again.
pub fn install(home: &Path, manifest: &Manifest, to: Say, cancel: &AtomicBool) -> Result<Installed, Stop> {
    let stopped = || cancel.load(Ordering::Relaxed);
    let uv = manifest
        .uv
        .as_ref()
        .ok_or_else(|| "The song engine has no build for this kind of computer.".to_string())?;
    let had = installed(home);
    if had.is_none() {
        let build = torch_build(platform_key().unwrap_or(""), has_nvidia());
        let need = manifest.sizes.get(build).map_or(0, |s| s.disk_mb);
        if let Some(why) = too_small(need, free_mb(home)) {
            return Err(Stop::Failed(why));
        }
    }
    let downloads = home.join("downloads");
    std::fs::create_dir_all(&downloads).map_err(|e| format!("couldn't make {}: {e}", downloads.display()))?;

    // uv: fetched once per version (its checksum is noted beside it)
    let noted = home.join("uv.sha256");
    let have_uv = home.join(exe("uv")).is_file()
        && std::fs::read_to_string(&noted).is_ok_and(|s| s.trim() == uv.sha256);
    if !have_uv {
        let archive = fetch_item(uv, &downloads, "uv", "uv", to, cancel)?;
        place_uv(&archive, home)?;
        let _ = std::fs::write(&noted, &uv.sha256);
        let _ = std::fs::remove_file(&archive);
    }
    if stopped() {
        return Err(Stop::Cancelled);
    }

    // the engine's code, beside any engine already there
    let name = engine_name(&manifest.version, &manifest.build);
    let engine = home.join(&name);
    let is_current = had.as_ref().is_some_and(|i| i.engine == name);
    let archive = fetch_item(&manifest.pack, &downloads, "the engine", "engine", to, cancel)?;
    let bytes = std::fs::read(&archive).map_err(|e| format!("couldn't read {}: {e}", archive.display()))?;
    say(to, "engine", "Unpacking the engine", None);
    unpack_tgz(&bytes, &engine, 1)?;
    let _ = std::fs::remove_file(&archive);
    let kept = downloads.join("manifest.json");
    std::fs::write(&kept, &manifest.text).map_err(|e| format!("couldn't write {}: {e}", kept.display()))?;
    if stopped() {
        return Err(Stop::Cancelled);
    }

    let args = ["--manifest".to_string(), kept.to_string_lossy().into_owned()];
    let done = run_setup(home, &engine, &args, to, cancel);
    if let Err(Stop::Failed(_)) = &done
        && had.is_some()
        && !is_current
    {
        // (an update that failed: the engine that was there is still the installed one)
        let _ = std::fs::remove_dir_all(&engine);
    }
    done
}

/// Change the installed engine with its own setup: `args` such as `--add online`, `--remove online`,
/// `--update-online`.
pub fn change(home: &Path, args: &[String], to: Say, cancel: &AtomicBool) -> Result<Installed, Stop> {
    let engine = engine_folder(home).ok_or_else(|| "No song engine is installed.".to_string())?;
    run_setup(home, &engine, args, to, cancel)
}

/// Delete the installed engine's folder. Ok is how many megabytes the disk gained. The caller stops the engine
/// first. Only a folder that is an engine's home is deleted: named `engine`, and holding what an install puts
/// there.
pub fn remove(home: &Path) -> Result<u64, String> {
    let ours = home.file_name().is_some_and(|n| n == FOLDER)
        && ["installed.json", "downloads", "uv", "uv.exe"]
            .iter()
            .any(|f| home.join(f).exists());
    if !ours {
        return Err(format!(
            "{} doesn't look like the song engine's folder: nothing was deleted",
            home.display()
        ));
    }
    let before = free_mb(home);
    std::fs::remove_dir_all(home).map_err(|e| format!("couldn't delete {}: {e}", home.display()))?;
    let after = home.parent().and_then(free_mb);
    Ok(match (before, after) {
        (Some(b), Some(a)) => a.saturating_sub(b),
        _ => 0,
    })
}

// -- the job the card follows -----------------------------------------------------------------------------------------

/// What a job is for (the card's words depend on it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job {
    Install,
    Update,
    /// Adding a part: "online", "yourmt3".
    Add(&'static str),
    RemovePart(&'static str),
    /// A newer yt-dlp than the release came with.
    UpdateOnline,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Working(Job, Progress),
    /// Finished: the card says so once, and starts the engine again.
    Done(Job),
    /// The engine's folder is gone: megabytes the disk gained.
    Removed(u64),
    Failed(Job, String),
}

static PHASE: Mutex<Phase> = Mutex::new(Phase::Idle);
static CANCEL: AtomicBool = AtomicBool::new(false);

fn set(phase: Phase) {
    *PHASE.lock().unwrap_or_else(|e| e.into_inner()) = phase;
}

pub fn phase() -> Phase {
    PHASE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The words for a job under way, as a heading.
pub fn doing(job: Job) -> &'static str {
    match job {
        Job::Install => "Installing the song engine",
        Job::Update => "Updating the song engine",
        Job::Add("online") => "Installing the online part",
        Job::Add("yourmt3") => "Installing YourMT3+",
        Job::Add(_) => "Installing a part of the song engine",
        Job::RemovePart(_) => "Removing the online part",
        Job::UpdateOnline => "Updating the online part",
        Job::Remove => "Removing the song engine",
    }
}

/// The words for a job that failed, as a heading. An engine that was installed before still is.
pub fn failed(job: Job) -> &'static str {
    match job {
        Job::Install => "The install didn't finish",
        Job::Update => "The update didn't finish: the engine you had still works",
        Job::Add("online") => "The online part wasn't installed",
        Job::Add(_) => "The part wasn't installed",
        Job::RemovePart(_) => "The online part wasn't removed",
        Job::UpdateOnline => "The online part wasn't updated",
        Job::Remove => "The song engine wasn't removed",
    }
}

pub fn working() -> bool {
    matches!(phase(), Phase::Working(..))
}

/// Take a finished job's news (the card shows it once): the phase goes back to Idle.
pub fn take_finished() -> Option<Phase> {
    let mut p = PHASE.lock().unwrap_or_else(|e| e.into_inner());
    match &*p {
        Phase::Done(_) | Phase::Removed(_) => Some(std::mem::take(&mut *p)),
        _ => None,
    }
}

/// Put a failure away (the person read it, or starts again).
pub fn dismiss() {
    let mut p = PHASE.lock().unwrap_or_else(|e| e.into_inner());
    if matches!(&*p, Phase::Failed(..)) {
        *p = Phase::Idle;
    }
}

/// Stop the job under way (it notices within a moment). What it had fetched is kept.
pub fn cancel() {
    CANCEL.store(true, Ordering::Relaxed);
}

/// Start `job` in the background, unless one is under way. `before` runs first on the job's thread (stopping the
/// engine, which can take seconds), and `after` once it has worked (starting the engine again), before the card
/// is told.
pub fn begin(
    job: Job,
    home: PathBuf,
    manifest: Option<Manifest>,
    before: impl FnOnce() + Send + 'static,
    after: impl FnOnce() + Send + 'static,
    ctx: eframe::egui::Context,
) {
    {
        let mut p = PHASE.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(&*p, Phase::Working(..)) {
            return;
        }
        *p = Phase::Working(job, Progress::default());
    }
    CANCEL.store(false, Ordering::Relaxed);
    std::thread::spawn(move || {
        before();
        let to = |pr: Progress| {
            set(Phase::Working(job, pr));
            ctx.request_repaint();
        };
        let part = |p: &str| vec![p.to_string()];
        let done: Result<Phase, Stop> = match job {
            Job::Install | Job::Update => manifest
                .map(Ok)
                .unwrap_or_else(|| {
                    say(&to, "manifest", "Asking what the engine needs", None);
                    fetch_manifest(&manifest_url())
                })
                .map_err(Stop::Failed)
                .and_then(|m| install(&home, &m, &to, &CANCEL))
                .map(|_| Phase::Done(job)),
            Job::Add(p) => {
                change(&home, &[part("--add"), part(p)].concat(), &to, &CANCEL).map(|_| Phase::Done(job))
            }
            Job::RemovePart(p) => {
                change(&home, &[part("--remove"), part(p)].concat(), &to, &CANCEL).map(|_| Phase::Done(job))
            }
            Job::UpdateOnline => {
                change(&home, &part("--update-online"), &to, &CANCEL).map(|_| Phase::Done(job))
            }
            Job::Remove => remove(&home).map(Phase::Removed).map_err(Stop::Failed),
        };
        let phase = match done {
            Ok(p) => {
                after();
                p
            }
            Err(Stop::Cancelled) => Phase::Idle,
            Err(Stop::Failed(why)) => {
                crate::applog::write(&format!("engine install: {job:?} failed: {why}"));
                Phase::Failed(job, why)
            }
        };
        set(phase);
        ctx.request_repaint();
    });
}

// -- what the release has, for the card -------------------------------------------------------------------------------

/// The manifest of this SongFu's release, asked for once in the background (and again after a failure, when the
/// card asks a minute later).
static RELEASE: Mutex<Option<(std::time::Instant, Result<Manifest, String>)>> = Mutex::new(None);
static ASKING: AtomicBool = AtomicBool::new(false);

/// The release's manifest when it has answered. With `ask`, asked for in the background when there is none yet.
pub fn release(ask: bool, ctx: &eframe::egui::Context) -> Option<Result<Manifest, String>> {
    let seen = RELEASE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let stale = match &seen {
        None => true,
        Some((at, Err(_))) => at.elapsed() > Duration::from_secs(60),
        Some((_, Ok(_))) => false,
    };
    if ask && stale && !ASKING.swap(true, Ordering::AcqRel) {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let found = fetch_manifest(&manifest_url());
            *RELEASE.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::time::Instant::now(), found));
            ASKING.store(false, Ordering::Release);
            ctx.request_repaint();
        });
    }
    seen.map(|(_, found)| found)
}

/// The installed engine isn't the one this SongFu's release has.
pub fn update_offered(inst: &Installed, release: &Manifest) -> bool {
    release.uv.is_some()
        && (inst.version.as_str(), inst.build.as_str()) != (release.version.as_str(), release.build.as_str())
}

/// The sizes to say before installing: (megabytes to download, megabytes on disk).
pub fn sizes_for(release: &Manifest, key: &str, nvidia: bool) -> Option<Sizes> {
    release.sizes.get(torch_build(key, nvidia)).copied()
}

/// A stand-in for `read`, which tests of other modules use to make an archive.
#[cfg(test)]
pub fn tgz(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::fast(),
    ));
    for (path, bytes, mode) in files {
        let mut h = tar::Header::new_gnu();
        h.set_size(bytes.len() as u64);
        h.set_mode(*mode);
        h.set_cksum();
        tar.append_data(&mut h, path, *bytes).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("qrs-engineinstall-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn nothing(_: Progress) {}

    const INSTALLED_JSON: &str = r#"{"version": "0.1.0", "build": "7ba2015 2026-12-05", "engine": "engine-0.1.0-7ba2015",
        "parts": ["models", "chords", "notes"], "torch": {"choice": "", "version": "2.8.0", "gpu": "mps"}}"#;

    #[test]
    fn what_is_installed_is_read_and_only_counts_with_its_program() {
        let inst = parse_installed(INSTALLED_JSON).unwrap();
        assert_eq!(inst.engine, "engine-0.1.0-7ba2015");
        assert!(inst.has("notes") && !inst.has("online"));
        assert_eq!(inst.gpu.as_deref(), Some("mps"));
        // a folder name that is a path is refused: it is joined to the home
        assert_eq!(parse_installed(r#"{"engine": "../elsewhere"}"#), None);
        assert_eq!(parse_installed(r#"{"version": "1"}"#), None);

        let home = scratch("installed");
        assert_eq!(installed(&home), None);
        std::fs::write(home.join(INSTALLED), INSTALLED_JSON).unwrap();
        // installed.json alone isn't an engine: its program must be there
        assert_eq!(installed(&home), None);
        let prog = program(&home, &inst);
        std::fs::create_dir_all(prog.parent().unwrap()).unwrap();
        std::fs::write(&prog, "").unwrap();
        assert_eq!(installed(&home), Some(inst.clone()));
        assert_eq!(engine_folder(&home), Some(home.join("engine-0.1.0-7ba2015")));
        assert!(is_installed_engine(&home.join("engine-0.1.0-7ba2015")));
        assert!(!is_installed_engine(&home.join("engine-0.0.9-old")));
        let _ = std::fs::remove_dir_all(&home);
    }

    fn manifest_json(pack: &str, pack_sum: &str, uv: &str, uv_sum: &str) -> String {
        serde_json::json!({
            "manifest": 1, "version": "0.2.0", "build": "abc1234 2026-12-05", "python": "3.12",
            "pack": {"name": "songengine-0.2.0.tar.gz", "url": pack, "size": 0, "sha256": pack_sum},
            "platforms": {"here": {"uv": {"version": "9", "url": uv, "size": 0, "sha256": uv_sum}}},
            "sizes": {"apple": {"download_mb": 400, "disk_mb": 1100}, "cuda": {"download_mb": 2850, "disk_mb": 6400}}
        })
        .to_string()
    }

    #[test]
    fn a_manifest_is_read_for_this_computer() {
        let sum = "a".repeat(64);
        let m = parse_manifest(
            &manifest_json("https://x/p.tar.gz", &sum, "https://x/uv.tar.gz", &sum),
            "here",
        )
        .unwrap();
        assert_eq!(
            (m.version.as_str(), m.build.as_str()),
            ("0.2.0", "abc1234 2026-12-05")
        );
        assert_eq!(m.uv.as_ref().unwrap().name, "uv.tar.gz");
        assert_eq!(
            m.sizes["apple"],
            Sizes {
                download_mb: 400,
                disk_mb: 1100
            }
        );
        assert_eq!(engine_name(&m.version, &m.build), "engine-0.2.0-abc1234");
        // a computer the release has nothing for: no uv, so no install is offered
        let other = parse_manifest(&m.text, "plan9-mips").unwrap();
        assert_eq!(other.uv, None);
        // no checksum, no install
        assert!(
            parse_manifest(
                &manifest_json("https://x/p.tar.gz", "", "https://x/uv", &sum),
                "here"
            )
            .is_err()
        );
        assert!(parse_manifest("{\"manifest\": 2}", "here").is_err());
        assert!(parse_manifest("not json", "here").is_err());
        // a name in the manifest is never a path
        let sly = m.text.replace("songengine-0.2.0.tar.gz", "../../outside.tar.gz");
        assert_eq!(parse_manifest(&sly, "here").unwrap().pack.name, "outside.tar.gz");
    }

    #[test]
    fn the_sizes_said_are_those_of_this_computers_pytorch() {
        assert_eq!(torch_build("macos-arm64", false), "apple");
        assert_eq!(torch_build("windows-x64", true), "cuda");
        assert_eq!(torch_build("windows-x64", false), "cpu");
        assert_eq!(torch_build("linux-x64", false), "cpu");
        assert_eq!(torch_build("linux-arm64", false), "cuda");
        let sum = "a".repeat(64);
        let m = parse_manifest(&manifest_json("https://x/p", &sum, "https://x/uv", &sum), "here").unwrap();
        assert_eq!(sizes_for(&m, "macos-arm64", false).unwrap().download_mb, 400);
        assert_eq!(sizes_for(&m, "windows-x64", true).unwrap().disk_mb, 6400);
        // (the manifest names no size for the processor-only build here)
        assert_eq!(sizes_for(&m, "linux-x64", false), None);
    }

    #[test]
    fn a_disk_too_small_is_refused_with_both_numbers() {
        assert_eq!(too_small(1100, Some(50_000)), None);
        let why = too_small(1100, Some(700)).unwrap();
        assert!(why.contains("1.1 GB") && why.contains("0.7 GB"), "{why}");
        // a disk that can't be asked, or a release that names no size, stops nothing
        assert_eq!(too_small(1100, None), None);
        assert_eq!(too_small(0, Some(1)), None);
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/disk3s5 971350180 512 2048 53% /System/Volumes/Data\n";
        assert_eq!(parse_df(df), Some(2048 * 1024));
        assert_eq!(parse_df(""), None);
        assert!(free_mb(&std::env::temp_dir().join("not/made/yet")).is_some_and(|mb| mb > 0));
    }

    #[test]
    fn an_update_is_offered_when_the_release_has_another_engine() {
        let inst = parse_installed(INSTALLED_JSON).unwrap();
        let sum = "a".repeat(64);
        let mut m =
            parse_manifest(&manifest_json("https://x/p", &sum, "https://x/uv", &sum), "here").unwrap();
        assert!(update_offered(&inst, &m));
        m.version = inst.version.clone();
        m.build = inst.build.clone();
        assert!(!update_offered(&inst, &m));
        // a release with nothing for this computer offers nothing
        m.build = "other".into();
        m.uv = None;
        assert!(!update_offered(&inst, &m));
    }

    #[test]
    fn an_archive_is_unpacked_inside_its_folder_only() {
        let dir = scratch("unpack");
        let good = tgz(&[("top/a.txt", b"a", 0o644), ("top/bin/run", b"#!/bin/sh\n", 0o755)]);
        unpack_tgz(&good, &dir.join("out"), 1).unwrap();
        assert_eq!(std::fs::read(dir.join("out/a.txt")).unwrap(), b"a");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("out/bin/run"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0o111);
        }
        // (the tar writer itself refuses `..` in a path, so the header is written by hand)
        let mut h = tar::Header::new_gnu();
        let name = b"top/../../escaped.txt";
        h.as_old_mut().name[..name.len()].copy_from_slice(name);
        h.set_size(1);
        h.set_mode(0o644);
        h.set_cksum();
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        tar.append(&h, &b"x"[..]).unwrap();
        let bad = tar.into_inner().unwrap().finish().unwrap();
        assert!(unpack_tgz(&bad, &dir.join("out2"), 1).is_err());
        assert!(!dir.join("escaped.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_an_engines_folder_is_deleted() {
        let dir = scratch("remove");
        // a folder with another name, or an empty one named `engine`, is left alone
        let other = dir.join("songs");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("installed.json"), "{}").unwrap();
        assert!(remove(&other).is_err());
        let home = dir.join(FOLDER);
        std::fs::create_dir_all(&home).unwrap();
        assert!(remove(&home).is_err());
        assert!(home.is_dir() && other.join("installed.json").is_file());
        // the real thing goes, and what is beside it stays
        std::fs::create_dir_all(home.join("models")).unwrap();
        std::fs::write(home.join("installed.json"), "{}").unwrap();
        std::fs::write(dir.join("config.json"), "{}").unwrap();
        assert!(remove(&home).is_ok());
        assert!(!home.exists() && dir.join("config.json").is_file() && other.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // -- the whole install, against a manifest of local files and a stand-in for uv (a shell script: Unix) ----------

    /// A release in `dir`: a pack, and a "uv" that is a script. Run as setup, the script does what `acts` says:
    /// `ok` (says two steps, writes installed.json with its program, says done), `fail` (says why not), `hang`
    /// (says a step and waits to be stopped). It leaves `ran` beside the home each time it runs.
    #[cfg(unix)]
    fn release_in(dir: &Path, version: &str, acts: &str) -> Manifest {
        let name = engine_name(version, "abc1234 2026-12-05");
        let script = format!(
            r#"#!/bin/sh
# stand-in for uv: uv run --no-project --python 3.12 <setup.py> --root <home> --json ...
home="$7"
echo ran >> "$home/../ran"
case "{acts}" in
ok)
  echo '{{"step": "packages", "fraction": null, "message": "Installing the engine'"'"'s packages"}}'
  echo '{{"step": "models", "fraction": 0.5, "message": "Fetching the model files"}}'
  mkdir -p "$home/{name}/.venv/bin"
  : > "$home/{name}/.venv/bin/songengine"
  what='{{"version": "{version}", "build": "abc1234 2026-12-05", "engine": "{name}", "parts": ["models", "chords", "notes"], "torch": {{"gpu": "mps"}}}}'
  echo "$what" > "$home/installed.json"
  echo '{{"step": "done", "fraction": 1.0, "message": "installed", "result": '"$what"'}}'
  ;;
fail)
  echo '{{"step": "failed", "fraction": null, "message": "The model files could not be fetched.", "error": "The model files could not be fetched."}}'
  exit 1
  ;;
hang)
  echo '{{"step": "packages", "fraction": null, "message": "Installing the engine'"'"'s packages"}}'
  sleep 30
  ;;
esac
"#
        );
        let uv = tgz(&[("uv-stand-in/uv", script.as_bytes(), 0o755)]);
        let pack = tgz(&[
            (
                "songengine/pyproject.toml",
                b"[project]\nname = \"songengine\"\n",
                0o644,
            ),
            (
                "songengine/src/songengine/setup.py",
                b"# the stand-in uv never reads it\n",
                0o644,
            ),
        ]);
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("uv.tar.gz"), &uv).unwrap();
        std::fs::write(dir.join("pack.tar.gz"), &pack).unwrap();
        let url = |f: &str| format!("file://{}", dir.join(f).display());
        let json = serde_json::json!({
            "manifest": 1, "version": version, "build": "abc1234 2026-12-05", "python": "3.12",
            "pack": {"name": format!("songengine-{version}.tar.gz"), "url": url("pack.tar.gz"), "size": pack.len(),
                     "sha256": update::sha256_hex(&pack)},
            "platforms": {"here": {"uv": {"version": "9", "url": url("uv.tar.gz"), "size": uv.len(),
                                           "sha256": update::sha256_hex(&uv)}}},
            "sizes": {}
        })
        .to_string();
        parse_manifest(&json, "here").unwrap()
    }

    #[cfg(unix)]
    fn runs(dir: &Path) -> usize {
        std::fs::read_to_string(dir.join("ran")).map_or(0, |s| s.lines().count())
    }

    #[cfg(unix)]
    #[test]
    fn an_install_fetches_checks_unpacks_and_follows_setup() {
        let dir = scratch("install");
        let m = release_in(&dir.join("rel"), "0.2.0", "ok");
        let home = dir.join(FOLDER);
        let said = Mutex::new(Vec::<Progress>::new());
        let inst = install(
            &home,
            &m,
            &|p| said.lock().unwrap().push(p),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(inst.engine, "engine-0.2.0-abc1234");
        assert_eq!(installed(&home), Some(inst));
        // the pack is unpacked without its top folder, uv is in the home, and the manifest setup read is kept
        assert!(home.join("engine-0.2.0-abc1234/pyproject.toml").is_file());
        assert!(home.join("uv").is_file() && home.join("downloads/manifest.json").is_file());
        let steps: Vec<String> = said.lock().unwrap().iter().map(|p| p.step.clone()).collect();
        for step in ["uv", "engine", "packages", "models"] {
            assert!(steps.iter().any(|s| s == step), "{step} in {steps:?}");
        }
        let models = said
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.step == "models")
            .cloned()
            .unwrap();
        assert_eq!(
            (models.fraction, models.message.as_str()),
            (Some(0.5), "Fetching the model files")
        );
        // again: uv isn't fetched a second time (its file is gone from the release, and nothing fails)
        std::fs::remove_file(dir.join("rel/uv.tar.gz")).unwrap();
        install(&home, &m, &nothing, &AtomicBool::new(false)).unwrap();
        assert_eq!(runs(&dir), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_damaged_download_is_thrown_away_and_nothing_from_it_runs() {
        let dir = scratch("damaged");
        let mut m = release_in(&dir.join("rel"), "0.2.0", "ok");
        let home = dir.join(FOLDER);
        // the pack isn't the file the manifest lists
        m.pack.sha256 = "0".repeat(64);
        let Err(Stop::Failed(why)) = install(&home, &m, &nothing, &AtomicBool::new(false)) else {
            panic!("a damaged pack was installed");
        };
        assert!(why.contains("damaged") && why.contains("the engine"), "{why}");
        assert_eq!(runs(&dir), 0);
        assert!(!home.join("engine-0.2.0-abc1234").exists());
        assert!(!home.join("downloads").join(&m.pack.name).exists());
        // and a damaged uv is never put in place
        let mut m = release_in(&dir.join("rel"), "0.2.0", "ok");
        m.uv.as_mut().unwrap().sha256 = "0".repeat(64);
        let home2 = dir.join("two").join(FOLDER);
        assert!(matches!(
            install(&home2, &m, &nothing, &AtomicBool::new(false)),
            Err(Stop::Failed(_))
        ));
        assert!(!home2.join("uv").exists());
        assert_eq!(runs(&dir), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn no_connection_says_the_download_stopped() {
        let dir = scratch("offline");
        let mut m = release_in(&dir.join("rel"), "0.2.0", "ok");
        // (nothing listens on port 9 of this computer)
        m.uv.as_mut().unwrap().url = "http://127.0.0.1:9/uv.tar.gz".into();
        let home = dir.join(FOLDER);
        let Err(Stop::Failed(why)) = install(&home, &m, &nothing, &AtomicBool::new(false)) else {
            panic!("installed without a connection");
        };
        assert!(
            why.contains("The download of uv stopped") && why.contains("try again"),
            "{why}"
        );
        assert_eq!(runs(&dir), 0);
        // the manifest itself out of reach says so too
        let why = update::fetch_while("http://127.0.0.1:9/manifest", &|_, _| true).unwrap_err();
        assert!(!why.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn cancel_stops_setup_and_the_next_install_carries_on() {
        let dir = scratch("cancel");
        let m = release_in(&dir.join("rel"), "0.2.0", "hang");
        let home = dir.join(FOLDER);
        let cancel = AtomicBool::new(false);
        let started = std::time::Instant::now();
        // (Cancel is pressed once setup has said its first step)
        let r = install(
            &home,
            &m,
            &|p| {
                if p.step == "packages" {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
            &cancel,
        );
        assert_eq!(r, Err(Stop::Cancelled));
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "setup wasn't stopped"
        );
        assert_eq!(installed(&home), None);
        // what was fetched is kept: uv is there, and the next install doesn't fetch it again
        assert!(home.join("uv").is_file());
        std::fs::remove_file(dir.join("rel/uv.tar.gz")).unwrap();
        let uv_was = std::fs::read(home.join("uv")).unwrap();
        // (the same uv, now finishing: only what it does changes)
        let ok = String::from_utf8(uv_was)
            .unwrap()
            .replace("case \"hang\" in", "case \"ok\" in");
        std::fs::write(home.join("uv"), ok).unwrap();
        assert!(install(&home, &m, &nothing, &AtomicBool::new(false)).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_update_leaves_the_old_engine_installed() {
        let dir = scratch("update");
        let home = dir.join(FOLDER);
        let old = release_in(&dir.join("rel1"), "0.1.0", "ok");
        let was = install(&home, &old, &nothing, &AtomicBool::new(false)).unwrap();
        // the next release's setup fails part way
        let new = release_in(&dir.join("rel2"), "0.2.0", "fail");
        assert!(update_offered(&was, &new));
        let Err(Stop::Failed(why)) = install(&home, &new, &nothing, &AtomicBool::new(false)) else {
            panic!("the update didn't fail");
        };
        assert_eq!(why, "The model files could not be fetched.");
        assert_eq!(installed(&home), Some(was.clone()));
        assert!(program(&home, &was).is_file());
        assert!(!home.join("engine-0.2.0-abc1234").exists());
        // and one that works becomes the installed engine
        let new = release_in(&dir.join("rel3"), "0.2.0", "ok");
        let now = install(&home, &new, &nothing, &AtomicBool::new(false)).unwrap();
        assert_eq!(now.engine, "engine-0.2.0-abc1234");
        assert_eq!(installed(&home), Some(now));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The real thing, by hand: `QUICKRS_ENGINE_MANIFEST=<a manifest> QUICKRS_ENGINE_HOME=<an empty folder named
    /// engine> cargo test -p qrs-app the_real_engine -- --ignored --nocapture`. Fetches the real uv, runs the
    /// engine's real setup (minutes, hundreds of megabytes), starts the engine and asks it how it is, adds and
    /// updates the online part, and removes everything.
    #[test]
    #[ignore]
    fn the_real_engine_installs_starts_changes_and_is_removed() {
        let home = PathBuf::from(std::env::var("QUICKRS_ENGINE_HOME").expect("QUICKRS_ENGINE_HOME"));
        let said = |p: Progress| println!("  [{}] {} {:?}", p.step, p.message, p.fraction);
        let never = AtomicBool::new(false);
        let m = fetch_manifest(&manifest_url()).unwrap();
        let t = std::time::Instant::now();
        let inst = install(&home, &m, &said, &never).unwrap();
        println!("installed {inst:?} in {:.0} s", t.elapsed().as_secs_f64());
        assert_eq!(installed(&home), Some(inst.clone()));
        assert!(!inst.has("online") && inst.has("models"));
        let dir = engine_folder(&home).unwrap();
        // started the way the app starts it, and asked how it is
        let mut cmd = crate::enginejobs::engine_command(&dir, Some(47991), false);
        let mut child = crate::enginejobs::spawn_grouped(cmd.stdin(Stdio::null())).unwrap();
        let health = || update::fetch_while("http://127.0.0.1:47991/v1/health", &|_, _| true);
        let until = std::time::Instant::now() + Duration::from_secs(90);
        let answer = loop {
            match health() {
                Ok(b) => break String::from_utf8_lossy(&b).into_owned(),
                Err(e) if std::time::Instant::now() > until => panic!("the engine didn't answer: {e}"),
                Err(_) => std::thread::sleep(Duration::from_millis(500)),
            }
        };
        println!("health: {answer}");
        crate::enginejobs::end_group(&mut child);
        let v: Value = serde_json::from_str(&answer).unwrap();
        assert_eq!(v["online"], false);
        assert_eq!(
            v["installed"]["root"].as_str().map(PathBuf::from),
            std::fs::canonicalize(&home).ok()
        );
        assert_eq!(v["installed"]["ffmpeg"], true);
        // the online part, asked for, then updated on its own
        let with = change(&home, &["--add".into(), "online".into()], &said, &never).unwrap();
        assert!(with.has("online"));
        change(&home, &["--update-online".into()], &said, &never).unwrap();
        let without = change(&home, &["--remove".into(), "online".into()], &said, &never).unwrap();
        assert!(!without.has("online"));
        // again changes nothing and fetches nothing
        let t = std::time::Instant::now();
        install(&home, &m, &said, &never).unwrap();
        println!("again in {:.0} s", t.elapsed().as_secs_f64());
        // the next release's engine (QUICKRS_ENGINE_MANIFEST_NEXT): it takes the old one's place, model files kept
        if let Ok(next) = std::env::var("QUICKRS_ENGINE_MANIFEST_NEXT") {
            let next = fetch_manifest(&next).unwrap();
            let was = installed(&home).unwrap();
            assert!(update_offered(&was, &next));
            let t = std::time::Instant::now();
            let now = install(&home, &next, &said, &never).unwrap();
            println!("updated to {now:?} in {:.0} s", t.elapsed().as_secs_f64());
            assert_ne!(now.engine, was.engine);
            assert!(!home.join(&was.engine).exists() && program(&home, &now).is_file());
            assert_eq!(installed(&home), Some(now));
        }
        // removed: the folder is gone, and the disk has the room back
        let freed = remove(&home).unwrap();
        println!("removed: {freed} MB free again");
        assert!(!home.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_part_is_changed_with_the_installed_engines_own_setup() {
        let dir = scratch("change");
        let home = dir.join(FOLDER);
        assert!(matches!(
            change(
                &home,
                &["--add".into(), "online".into()],
                &nothing,
                &AtomicBool::new(false)
            ),
            Err(Stop::Failed(_))
        ));
        let m = release_in(&dir.join("rel"), "0.2.0", "ok");
        install(&home, &m, &nothing, &AtomicBool::new(false)).unwrap();
        assert!(
            change(
                &home,
                &["--add".into(), "online".into()],
                &nothing,
                &AtomicBool::new(false)
            )
            .is_ok()
        );
        assert_eq!(runs(&dir), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
