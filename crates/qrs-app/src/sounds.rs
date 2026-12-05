//! Instrument sounds for the synth (new in this fork, plan item 14): the sound set (an .sf2 file) the synth plays
//! a part with, getting GeneralUser GS, and the sound picked for each part. The playing itself is `qrs_audio::gm`.
//!
//! The sound set is GeneralUser GS (S. Christian Collins; free to use, in software and commercially), fetched on
//! request into quickRS's data folder from a fixed revision and checked against its SHA-256, or any .sf2 the person
//! picks in Settings > Sound. Until there is one, the synth plays every part with its plucked string, as before.
//!
//! The grand piano (OpenSpec change `evaluate-piano-sounds`) is a second sound set, for the "Grand piano" sound and
//! for the keys played on a MIDI keyboard: the Salamander Grand Piano (a Yamaha C5 recorded by Alexander Holm, CC BY
//! 3.0), in the SF2 the FreePats project made of it. It is fetched on request from FreePats as a .tar.xz, checked
//! against its SHA-256, and unpacked into the data folder. Nate picked it by ear on 2026-12-02 over the University
//! of Iowa's Steinway and the General MIDI piano.
//!
//! config.json: `sound_set` (an .sf2 picked by the person; absent: GeneralUser GS in the data folder) and
//! `synth_sounds` ({"<song id>/<part>": "gm:65"}: a sound picked for a part; absent: one from the part's name).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use qrs_audio::gm::{Sound, SoundSet, default_for};
use qrs_library::config::Config;

pub const KEY_SET: &str = "sound_set";
pub const KEY_SOUNDS: &str = "synth_sounds";

/// GeneralUser GS v2.0.3, at a fixed revision of its author's repository.
pub const GS_NAME: &str = "GeneralUser GS v2.0.3";
pub const GS_URL: &str = "https://raw.githubusercontent.com/mrbumpy409/GeneralUser-GS/\
                          97049183643d5fc5a9322a69c5b09efb667c6c3a/GeneralUser-GS.sf2";
pub const GS_SHA256: &str = "9575028c7a1f589f5770fccc8cff2734566af40cd26ed836944e9a5152688cfe";
pub const GS_BYTES: u64 = 32_319_396;
const GS_FILE: &str = "GeneralUser-GS-v2.0.3.sf2";

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where GeneralUser GS is kept once fetched.
pub fn gs_path(data_root: &Path) -> PathBuf {
    data_root.join("sounds").join(GS_FILE)
}

/// The .sf2 the person picked, if any.
pub fn picked(cfg: &Config) -> Option<PathBuf> {
    let s = cfg.str(KEY_SET, "");
    (!s.trim().is_empty()).then(|| PathBuf::from(s.trim()))
}

/// The sound set the synth uses: the one picked, else GeneralUser GS (which may not be there yet).
pub fn set_path(cfg: &Config, data_root: &Path) -> PathBuf {
    picked(cfg).unwrap_or_else(|| gs_path(data_root))
}

/// The sound set to play with now, when its file is there (it is read when a part is played, not here).
pub fn ready(cfg: &Config, data_root: &Path) -> Option<PathBuf> {
    let p = set_path(cfg, data_root);
    p.is_file().then_some(p)
}

/// Sound sets read so far, by file: (path, its modified time, the set or why it can't be read).
type Loaded = (PathBuf, Option<std::time::SystemTime>, Result<SoundSet, String>);
static LOADED: Mutex<Vec<Loaded>> = Mutex::new(Vec::new());

/// The sound set in `path`, read once (a second or so for 30 MB: call it off the UI thread) and kept.
pub fn load(path: &Path) -> Result<SoundSet, String> {
    let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    if let Some((_, _, got)) = lock(&LOADED).iter().find(|(p, m, _)| p == path && *m == mtime) {
        return got.clone();
    }
    let got = SoundSet::load(path);
    let mut l = lock(&LOADED);
    l.retain(|(p, _, _)| p != path);
    // (the one in use and one more: a set is tens of megabytes)
    if l.len() >= 2 {
        drop(l.remove(0));
    }
    l.push((path.to_path_buf(), mtime, got.clone()));
    got
}

/// What is known of a sound set without reading it now: read before (with its name and size), or why not.
pub fn known(path: &Path) -> Option<Result<(String, usize), String>> {
    let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    lock(&LOADED)
        .iter()
        .find(|(p, m, _)| p == path && *m == mtime)
        .map(|(_, _, got)| {
            got.as_ref()
                .map(|s| (s.name.clone(), s.len()))
                .map_err(|e| e.clone())
        })
}

/// Read `path` on a thread of its own, so the Settings card can say what it is.
pub fn load_soon(path: PathBuf, ctx: eframe::egui::Context) {
    static BUSY: Mutex<Option<PathBuf>> = Mutex::new(None);
    {
        let mut b = lock(&BUSY);
        if b.as_ref() == Some(&path) {
            return;
        }
        *b = Some(path.clone());
    }
    let _ = std::thread::Builder::new()
        .name("qrs-sound-set".into())
        .spawn(move || {
            let _ = load(&path);
            *lock(&BUSY) = None;
            ctx.request_repaint();
        });
}

// -- the sound picked for a part --------------------------------------------------------------------------------------

/// Where a part's sound is kept in `synth_sounds`.
pub fn part_slot(song_id: &str, part: &str) -> String {
    format!("{song_id}/{part}")
}

/// The sound for a part: the one picked for it, else one from its name (and whether it's a bass part). A piano
/// part nobody picked a sound for gets the grand piano once that is on the computer (`grand`).
pub fn sound_for(cfg: &Config, song_id: &str, part: &str, part_name: &str, bass: bool, grand: bool) -> Sound {
    cfg.get(KEY_SOUNDS)
        .and_then(|v| v.get(part_slot(song_id, part)))
        .and_then(|v| v.as_str())
        .and_then(Sound::from_key)
        .unwrap_or_else(|| match default_for(part_name, if bass { "bass" } else { "" }) {
            s if grand && s.is_plain_piano() => Sound::Grand,
            s => s,
        })
}

/// Keep the sound picked for a part.
pub fn pick_sound(cfg: &mut Config, song_id: &str, part: &str, sound: Sound) {
    let mut all = cfg
        .get(KEY_SOUNDS)
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    all.insert(part_slot(song_id, part), serde_json::Value::String(sound.key()));
    cfg.set(KEY_SOUNDS, serde_json::Value::Object(all));
}

// -- fetching GeneralUser GS ------------------------------------------------------------------------------------------

/// Where a fetch of GeneralUser GS is.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Fetch {
    #[default]
    Idle,
    /// Bytes so far.
    Running(u64),
    Failed(String),
}

static FETCH: Mutex<Fetch> = Mutex::new(Fetch::Idle);
static GOT: AtomicU64 = AtomicU64::new(0);

/// Where the fetch is now.
pub fn fetch_state() -> Fetch {
    match lock(&FETCH).clone() {
        Fetch::Running(_) => Fetch::Running(GOT.load(Ordering::Relaxed)),
        f => f,
    }
}

/// Fetch GeneralUser GS into the data folder (once at a time). The file appears only when it is whole and its
/// SHA-256 is the one expected.
pub fn fetch_gs(data_root: &Path, ctx: eframe::egui::Context) {
    {
        let mut f = lock(&FETCH);
        if matches!(*f, Fetch::Running(_)) {
            return;
        }
        *f = Fetch::Running(0);
    }
    GOT.store(0, Ordering::Relaxed);
    let dest = gs_path(data_root);
    let _ = std::thread::Builder::new()
        .name("qrs-gs-fetch".into())
        .spawn(move || {
            let end = match fetch_to(GS_URL, &dest, GS_SHA256, GS_BYTES, &GOT) {
                Ok(()) => {
                    let _ = load(&dest);
                    Fetch::Idle
                }
                Err(why) => Fetch::Failed(why),
            };
            *lock(&FETCH) = end;
            ctx.request_repaint();
        });
}

/// The file a download or an unpacking is written to until it is whole: `dest` with ".part" after its name.
pub fn part_of(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part");
    dest.with_file_name(name)
}

/// Fetch `url` to `dest` through a file beside it, checking its length and SHA-256 before it takes `dest`'s name.
pub fn fetch_to(url: &str, dest: &Path, sha256: &str, bytes: u64, got: &AtomicU64) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let dir = dest.parent().ok_or("no folder to put it in")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(20 * 60)))
        .user_agent(format!("SongFu/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let r = agent
        .get(url)
        .call()
        .map_err(|e| format!("the download didn't start ({e})"))?;
    let mut rd = r.into_body().into_with_config().limit(bytes + 1).reader();
    let part = part_of(dest);
    let mut out =
        std::fs::File::create(&part).map_err(|e| format!("couldn't write {}: {e}", part.display()))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut n_all = 0u64;
    let result = loop {
        match rd.read(&mut buf) {
            Ok(0) => break Ok(()),
            Ok(n) => {
                hash.update(&buf[..n]);
                if let Err(e) = out.write_all(&buf[..n]) {
                    break Err(format!("couldn't write {}: {e}", part.display()));
                }
                n_all += n as u64;
                got.store(n_all, Ordering::Relaxed);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => break Err(format!("the download broke off ({e})")),
        }
    };
    drop(out);
    let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let result = result.and_then(|()| {
        if n_all != bytes {
            Err(format!("the download was {n_all} bytes, not {bytes}"))
        } else if digest != sha256 {
            Err("the download isn't the file expected (its checksum differs)".into())
        } else {
            std::fs::rename(&part, dest).map_err(|e| format!("couldn't put it in place: {e}"))
        }
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

// -- the grand piano -----------------------------------------------------------------------------------------------------

/// The Salamander Grand Piano as FreePats packed it for SF2 synthesizers (V3+20200602), from FreePats' own site.
pub const GRAND_NAME: &str = "Salamander Grand Piano";
pub const GRAND_URL: &str =
    "https://freepats.zenvoid.org/Piano/SalamanderGrandPiano/SalamanderGrandPiano-SF2-V3+20200602.tar.xz";
/// The archive's SHA-256 and size, and the sound set inside it (its name there, and its size unpacked).
pub const GRAND_SHA256: &str = "15edb061d7ba60d58332f72dba8f8ce40988048cc703f935e6320f37d650e213";
pub const GRAND_BYTES: u64 = 310_397_984;
pub const GRAND_SF2: &str = "SalamanderGrandPiano-V3+20200602.sf2";
pub const GRAND_SF2_BYTES: u64 = 1_266_462_334;
/// Who made it and how it may be used, for Settings > Sound (CC BY 3.0 asks for the credit).
pub const GRAND_CREDIT: &str = "Salamander Grand Piano V3, a Yamaha C5 recorded by Alexander Holm. \
                                SF2 edition by the FreePats project (freepats.zenvoid.org). \
                                Licence: Creative Commons Attribution 3.0.";
pub const GRAND_LICENCE_URL: &str = "https://creativecommons.org/licenses/by/3.0/";
pub const GRAND_SOURCE_URL: &str = "https://freepats.zenvoid.org/Piano/acoustic-grand-piano.html";

/// Where the grand piano's sound set is kept once fetched and unpacked.
pub fn grand_path(data_root: &Path) -> PathBuf {
    data_root.join("sounds").join(GRAND_SF2)
}

/// The grand piano's sound set, when it is on this computer.
pub fn grand_ready(data_root: &Path) -> Option<PathBuf> {
    let p = grand_path(data_root);
    p.is_file().then_some(p)
}

/// Where getting the grand piano is.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum GrandFetch {
    #[default]
    Idle,
    /// Bytes of the archive so far.
    Running(u64),
    /// The archive is whole and checked; bytes of the sound set written so far.
    Unpacking(u64),
    Failed(String),
}

static GRAND_FETCH: Mutex<GrandFetch> = Mutex::new(GrandFetch::Idle);
static GRAND_GOT: AtomicU64 = AtomicU64::new(0);
static GRAND_UNPACKED: AtomicU64 = AtomicU64::new(0);

pub fn grand_fetch_state() -> GrandFetch {
    match lock(&GRAND_FETCH).clone() {
        GrandFetch::Running(_) => GrandFetch::Running(GRAND_GOT.load(Ordering::Relaxed)),
        GrandFetch::Unpacking(_) => GrandFetch::Unpacking(GRAND_UNPACKED.load(Ordering::Relaxed)),
        f => f,
    }
}

/// Fetch the grand piano into the data folder (once at a time): the archive, checked, then the sound set unpacked
/// from it. The sound set appears only when it is whole; the archive is removed either way.
pub fn fetch_grand(data_root: &Path, ctx: eframe::egui::Context) {
    {
        let mut f = lock(&GRAND_FETCH);
        if matches!(*f, GrandFetch::Running(_) | GrandFetch::Unpacking(_)) {
            return;
        }
        *f = GrandFetch::Running(0);
    }
    GRAND_GOT.store(0, Ordering::Relaxed);
    GRAND_UNPACKED.store(0, Ordering::Relaxed);
    let dest = grand_path(data_root);
    let _ = std::thread::Builder::new()
        .name("qrs-grand-fetch".into())
        .spawn(move || {
            let source = GrandSource {
                url: GRAND_URL,
                sha256: GRAND_SHA256,
                bytes: GRAND_BYTES,
                entry: GRAND_SF2,
                sf2_bytes: GRAND_SF2_BYTES,
            };
            let ctx2 = ctx.clone();
            let end = match fetch_grand_to(&source, &dest, &GRAND_GOT, &GRAND_UNPACKED, &|| {
                *lock(&GRAND_FETCH) = GrandFetch::Unpacking(0);
                ctx2.request_repaint();
            }) {
                Ok(()) => GrandFetch::Idle,
                Err(why) => GrandFetch::Failed(why),
            };
            *lock(&GRAND_FETCH) = end;
            ctx.request_repaint();
        });
}

/// Where a grand piano comes from: its archive (address, SHA-256, size) and the sound set in it (the file's name
/// inside the archive, and its size).
pub struct GrandSource<'a> {
    pub url: &'a str,
    pub sha256: &'a str,
    pub bytes: u64,
    pub entry: &'a str,
    pub sf2_bytes: u64,
}

/// Fetch a grand piano's archive beside `dest`, check it, and unpack its sound set to `dest`. `unpacking` is
/// called between the two. Nothing is left at `dest` unless all of it worked, and the archive is always removed.
pub fn fetch_grand_to(
    source: &GrandSource,
    dest: &Path,
    got: &AtomicU64,
    unpacked: &AtomicU64,
    unpacking: &dyn Fn(),
) -> Result<(), String> {
    let archive = dest.with_extension("tar.xz");
    let result = fetch_to(source.url, &archive, source.sha256, source.bytes, got).and_then(|()| {
        unpacking();
        unpack_sf2(&archive, source.entry, dest, source.sf2_bytes, unpacked)
    });
    let _ = std::fs::remove_file(&archive);
    result
}

/// Unpack the file named `entry` (in any folder) from the .tar.xz at `archive` to `dest`, through a file beside it:
/// `dest` appears only when the file is whole and `bytes` long.
pub fn unpack_sf2(archive: &Path, entry: &str, dest: &Path, bytes: u64, done: &AtomicU64) -> Result<(), String> {
    let broken = |e: std::io::Error| format!("the download couldn't be unpacked ({e})");
    let file = std::fs::File::open(archive).map_err(|e| format!("couldn't open {}: {e}", archive.display()))?;
    let xz = lzma_rust2::XzReader::new(std::io::BufReader::with_capacity(1 << 20, file), false);
    let mut tar = tar::Archive::new(xz);
    let part = part_of(dest);
    let result = (|| {
        for item in tar.entries().map_err(broken)? {
            let mut item = item.map_err(broken)?;
            let is_it = item
                .path()
                .ok()
                .is_some_and(|p| p.file_name().is_some_and(|n| n == entry));
            if !is_it || !item.header().entry_type().is_file() {
                continue;
            }
            let mut out = std::io::BufWriter::with_capacity(
                1 << 20,
                std::fs::File::create(&part).map_err(|e| format!("couldn't write {}: {e}", part.display()))?,
            );
            let mut buf = vec![0u8; 256 * 1024];
            let mut n_all = 0u64;
            loop {
                match item.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        // (never more than it should be: a wrong archive can't fill the disk)
                        n_all += n as u64;
                        if n_all > bytes {
                            return Err(format!("the sound set in the download is larger than {bytes} bytes"));
                        }
                        out.write_all(&buf[..n])
                            .map_err(|e| format!("couldn't write {}: {e}", part.display()))?;
                        done.store(n_all, Ordering::Relaxed);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(broken(e)),
                }
            }
            out.flush()
                .map_err(|e| format!("couldn't write {}: {e}", part.display()))?;
            drop(out);
            if n_all != bytes {
                return Err(format!("the sound set in the download is {n_all} bytes, not {bytes}"));
            }
            return std::fs::rename(&part, dest).map_err(|e| format!("couldn't put it in place: {e}"));
        }
        Err(format!("the download has no {entry} in it"))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// Take the grand piano off this computer (piano parts go back to the sound set's piano). It can be fetched again.
pub fn remove_grand(data_root: &Path) -> Result<(), String> {
    let p = grand_path(data_root);
    lock(&LOADED).retain(|(q, _, _)| *q != p);
    match std::fs::remove_file(&p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("couldn't remove {}: {e}", p.display())),
    }
}

/// What the GRAND PIANO card shows.
#[derive(Clone, Debug, PartialEq)]
pub struct GrandView {
    pub present: bool,
    pub fetch: GrandFetch,
}

static GRAND_STAGED: Mutex<Option<GrandView>> = Mutex::new(None);

pub fn grand_view(data_root: &Path) -> GrandView {
    if let Some(v) = lock(&GRAND_STAGED).clone() {
        return v;
    }
    GrandView {
        present: grand_ready(data_root).is_some(),
        fetch: grand_fetch_state(),
    }
}

/// The card's line about the grand piano: (the words, a problem).
pub fn grand_words(v: &GrandView) -> (String, bool) {
    let mb = |b: u64| b / 1_000_000;
    match (&v.fetch, v.present) {
        (GrandFetch::Running(got), _) => (
            format!(
                "Getting {GRAND_NAME}\u{2026} {} of {} MB",
                mb(*got),
                mb(GRAND_BYTES)
            ),
            false,
        ),
        (GrandFetch::Unpacking(done), _) => (
            format!(
                "Unpacking it\u{2026} {}%",
                (*done * 100 / GRAND_SF2_BYTES.max(1)).min(100)
            ),
            false,
        ),
        (_, true) => (
            format!("{GRAND_NAME}  \u{b7}  on this computer ({} MB)", mb(GRAND_SF2_BYTES)),
            false,
        ),
        (GrandFetch::Failed(why), false) => (
            format!("Couldn't get it: {why}. Piano parts keep the sound set's piano. Try again."),
            true,
        ),
        (GrandFetch::Idle, false) => (
            format!(
                "Not on this computer yet: a {} MB download from FreePats, {} MB once unpacked",
                mb(GRAND_BYTES),
                mb(GRAND_SF2_BYTES)
            ),
            false,
        ),
    }
}

// -- what the Settings card says ---------------------------------------------------------------------------------------

/// What the INSTRUMENT SOUNDS card shows.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// The sound set in use (picked, or GeneralUser GS's place in the data folder).
    pub path: PathBuf,
    /// The person picked it (else it is GeneralUser GS).
    pub picked: bool,
    /// Its file is there.
    pub present: bool,
    /// What reading it gave: its name and how many sounds, or why it can't be read (None: not read yet).
    pub known: Option<Result<(String, usize), String>>,
    pub fetch: Fetch,
}

static STAGED: Mutex<Option<View>> = Mutex::new(None);

pub fn view(cfg: &Config, data_root: &Path) -> View {
    if let Some(v) = lock(&STAGED).clone() {
        return v;
    }
    let path = set_path(cfg, data_root);
    View {
        present: path.is_file(),
        known: known(&path),
        picked: picked(cfg).is_some(),
        fetch: fetch_state(),
        path,
    }
}

/// The card's line about the sound set: (the words, a problem).
pub fn words(v: &View) -> (String, bool) {
    match (&v.fetch, v.present, &v.known) {
        (Fetch::Running(got), _, _) if !v.picked => (
            format!(
                "Getting {GS_NAME}\u{2026} {}%",
                (*got * 100 / GS_BYTES.max(1)).min(100)
            ),
            false,
        ),
        (_, true, Some(Ok((name, n)))) => (format!("{name}  \u{b7}  {n} sounds"), false),
        (_, true, Some(Err(why))) => (format!("Can't use it: {why}"), true),
        (_, true, None) => ("Reading it\u{2026}".into(), false),
        (Fetch::Failed(why), false, _) if !v.picked => (format!("Couldn't get it: {why}. Try again."), true),
        (_, false, _) if v.picked => (
            format!(
                "{} isn't there now (moved, or its disk is away)",
                v.path.display()
            ),
            true,
        ),
        _ => (
            format!(
                "Not on this computer yet: {GS_NAME}, {} MB, from its author's GitHub",
                GS_BYTES / 1_000_000
            ),
            false,
        ),
    }
}

/// Screenshots: the card as a shot shows it ("74s_sounds_<what>"), with a made-up folder.
pub fn stage_shot(name: &str) {
    let Some(what) = name.strip_prefix("74s_sounds_") else {
        *lock(&STAGED) = None;
        *lock(&GRAND_STAGED) = None;
        return;
    };
    // the grand piano's card: "grand" (not fetched), "grandgetting", "grandready" (the main sound set is there)
    let what = match what.split('-').next().unwrap_or("") {
        g @ ("grand" | "grandgetting" | "grandunpacking" | "grandready") => {
            *lock(&GRAND_STAGED) = Some(GrandView {
                present: g == "grandready",
                fetch: match g {
                    "grandgetting" => GrandFetch::Running(GRAND_BYTES * 45 / 100),
                    "grandunpacking" => GrandFetch::Unpacking(GRAND_SF2_BYTES * 70 / 100),
                    _ => GrandFetch::Idle,
                },
            });
            "ready"
        }
        _ => {
            *lock(&GRAND_STAGED) = Some(GrandView {
                present: false,
                fetch: GrandFetch::Idle,
            });
            what
        }
    };
    let gs = PathBuf::from("/Users/you/Library/Application Support/quickRS/sounds").join(GS_FILE);
    let base = View {
        path: gs,
        picked: false,
        present: false,
        known: None,
        fetch: Fetch::Idle,
    };
    *lock(&STAGED) = Some(match what.split('-').next().unwrap_or("") {
        "getting" => View {
            fetch: Fetch::Running(GS_BYTES * 45 / 100),
            ..base
        },
        "ready" => View {
            present: true,
            known: Some(Ok(("GeneralUser GS 2.0.3 BETA".into(), 287))),
            ..base
        },
        _ => base,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("qrs-sounds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_sound_set_is_the_one_picked_else_generaluser_gs() {
        let root = temp("which");
        let mut cfg = Config::default();
        assert_eq!(set_path(&cfg, &root), root.join("sounds").join(GS_FILE));
        // GeneralUser GS isn't fetched yet: nothing to play with, the plucked string plays
        assert_eq!(ready(&cfg, &root), None);
        let other = root.join("Other.sf2");
        std::fs::write(&other, qrs_audio::gm::tiny_sf2("Other", 0)).unwrap();
        cfg.set(KEY_SET, other.to_string_lossy().as_ref());
        assert_eq!(ready(&cfg, &root), Some(other.clone()));
        // a second small set is read, kept, and said by its own name
        let set = load(&other).unwrap();
        assert_eq!((set.name.as_str(), set.len()), ("Other", 1));
        assert_eq!(known(&other), Some(Ok(("Other".into(), 1))));
        // one that can't be read says why
        let bad = root.join("bad.sf2");
        std::fs::write(&bad, b"no").unwrap();
        assert!(load(&bad).is_err());
        assert!(matches!(known(&bad), Some(Err(_))));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_part_keeps_its_sound_else_gets_one_from_its_name() {
        let mut cfg = Config::default();
        assert_eq!(
            sound_for(&cfg, "song1", "piano_rh", "Piano RH (concert)", false, false),
            Sound::Gm(0)
        );
        assert_eq!(sound_for(&cfg, "song1", "bass", "Bass", true, false), Sound::Gm(33));
        assert_eq!(sound_for(&cfg, "song1", "lead", "Lead", false, false), Sound::Pluck);
        pick_sound(&mut cfg, "song1", "lead", Sound::Gm(65));
        pick_sound(&mut cfg, "song1", "bass", Sound::Pluck);
        assert_eq!(sound_for(&cfg, "song1", "lead", "Lead", false, false), Sound::Gm(65));
        assert_eq!(sound_for(&cfg, "song1", "bass", "Bass", true, false), Sound::Pluck);
        // only for that song's part
        assert_eq!(sound_for(&cfg, "song2", "lead", "Lead", false, false), Sound::Pluck);
    }

    #[test]
    fn a_piano_part_gets_the_grand_piano_once_it_is_there_and_a_picked_sound_stays() {
        let mut cfg = Config::default();
        // before the download: the General MIDI piano; after it: the grand piano, for either hand
        assert_eq!(sound_for(&cfg, "s", "piano_rh", "Piano RH", false, false), Sound::Gm(0));
        assert_eq!(sound_for(&cfg, "s", "piano_rh", "Piano RH", false, true), Sound::Grand);
        assert_eq!(sound_for(&cfg, "s", "piano_lh", "Piano LH", false, true), Sound::Grand);
        // the other parts keep the sounds of the main set
        assert_eq!(sound_for(&cfg, "s", "bass", "Bass", true, true), Sound::Gm(33));
        assert_eq!(sound_for(&cfg, "s", "sax", "Alto Sax", false, true), Sound::Gm(65));
        assert_eq!(sound_for(&cfg, "s", "rhodes", "Rhodes", false, true), Sound::Gm(4));
        assert_eq!(sound_for(&cfg, "s", "lead", "Lead", false, true), Sound::Pluck);
        // a sound the person picked stays as picked: an electric piano, and the plain piano too
        pick_sound(&mut cfg, "s", "piano_rh", Sound::Gm(4));
        pick_sound(&mut cfg, "s", "piano_lh", Sound::Gm(0));
        assert_eq!(sound_for(&cfg, "s", "piano_rh", "Piano RH", false, true), Sound::Gm(4));
        assert_eq!(sound_for(&cfg, "s", "piano_lh", "Piano LH", false, true), Sound::Gm(0));
        // and the grand piano can be picked for any part, kept by its own key
        pick_sound(&mut cfg, "s", "lead", Sound::Grand);
        assert_eq!(sound_for(&cfg, "s", "lead", "Lead", false, false), Sound::Grand);
    }

    #[test]
    fn the_card_says_where_the_sound_set_is() {
        let gs = View {
            path: PathBuf::from("/data/sounds").join(GS_FILE),
            picked: false,
            present: false,
            known: None,
            fetch: Fetch::Idle,
        };
        let (w, bad) = words(&gs);
        assert!(
            !bad && w.starts_with("Not on this computer yet") && w.contains("32 MB"),
            "{w}"
        );
        let getting = View {
            fetch: Fetch::Running(GS_BYTES / 2),
            ..gs.clone()
        };
        assert_eq!(words(&getting), (format!("Getting {GS_NAME}\u{2026} 50%"), false));
        let failed = View {
            fetch: Fetch::Failed("the download broke off".into()),
            ..gs.clone()
        };
        assert_eq!(
            words(&failed),
            ("Couldn't get it: the download broke off. Try again.".into(), true)
        );
        let ready = View {
            present: true,
            known: Some(Ok(("GeneralUser GS v2.0.3".into(), 274))),
            ..gs.clone()
        };
        assert_eq!(
            words(&ready),
            ("GeneralUser GS v2.0.3  \u{b7}  274 sounds".into(), false)
        );
        // one picked by the person that is gone, or can't be read
        let gone = View {
            path: PathBuf::from("/x/Mine.sf2"),
            picked: true,
            ..gs.clone()
        };
        assert!(words(&gone).1 && words(&gone).0.contains("isn't there now"));
        let unreadable = View {
            present: true,
            known: Some(Err("bad".into())),
            ..gone
        };
        assert_eq!(words(&unreadable), ("Can't use it: bad".into(), true));
    }

    #[test]
    fn a_fetch_that_is_not_the_file_expected_leaves_nothing() {
        let root = temp("fetch");
        let dest = root.join("sounds").join("x.sf2");
        let got = AtomicU64::new(0);
        // nothing answers here: refused at once, and no file is left
        let e = fetch_to("http://127.0.0.1:9/x.sf2", &dest, GS_SHA256, 10, &got).unwrap_err();
        assert!(e.contains("didn't start"), "{e}");
        assert!(!dest.exists() && !part_of(&dest).exists());
        assert_eq!(part_of(&dest), root.join("sounds").join("x.sf2.part"));
        let _ = std::fs::remove_dir_all(&root);
    }

    // -- the grand piano ---------------------------------------------------------------------------------------------

    /// A grand piano's archive as FreePats packs it, in small: a folder with a readme and one sound set.
    fn packed(sf2: &[u8]) -> Vec<u8> {
        let xz = lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
        let mut tar = tar::Builder::new(xz);
        for (name, data) in [("Grand-SF2/readme.txt", &b"a piano"[..]), ("Grand-SF2/Grand.sf2", sf2)] {
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            tar.append_data(&mut h, name, data).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    /// A web server for one test: every request gets `body`, or only its first `cut` bytes before the line drops.
    fn serve(body: Vec<u8>, cut: Option<usize>) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/Grand-SF2.tar.xz", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut req = [0u8; 2048];
                let _ = s.read(&mut req);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body[..cut.unwrap_or(body.len()).min(body.len())]);
            }
        });
        url
    }

    fn sha(bytes: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    #[test]
    fn the_grand_piano_is_fetched_checked_and_unpacked() {
        let root = temp("grand-good");
        let sf2 = qrs_audio::gm::tiny_sf2("Tiny Grand", 0);
        let archive = packed(&sf2);
        let digest = sha(&archive);
        let source = GrandSource {
            url: &serve(archive.clone(), None),
            sha256: &digest,
            bytes: archive.len() as u64,
            entry: "Grand.sf2",
            sf2_bytes: sf2.len() as u64,
        };
        let dest = root.join("sounds").join("Grand.sf2");
        let (got, unpacked) = (AtomicU64::new(0), AtomicU64::new(0));
        let told = std::sync::atomic::AtomicBool::new(false);
        fetch_grand_to(&source, &dest, &got, &unpacked, &|| told.store(true, Ordering::Relaxed)).unwrap();
        assert!(told.load(Ordering::Relaxed));
        assert_eq!(got.load(Ordering::Relaxed), archive.len() as u64);
        assert_eq!(unpacked.load(Ordering::Relaxed), sf2.len() as u64);
        // the sound set is there, whole, and nothing else: the archive and the part files are gone
        assert_eq!(std::fs::read(&dest).unwrap(), sf2);
        assert_eq!(leftovers(&root.join("sounds")), ["Grand.sf2"]);
        let set = load(&dest).unwrap();
        assert!(set.has(qrs_audio::gm::GRAND_PROGRAM));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_grand_piano_that_is_not_the_file_expected_is_thrown_away() {
        let root = temp("grand-bad");
        let sf2 = qrs_audio::gm::tiny_sf2("Tiny Grand", 0);
        let archive = packed(&sf2);
        let dest = root.join("sounds").join("Grand.sf2");
        let (got, unpacked) = (AtomicU64::new(0), AtomicU64::new(0));
        let try_it = |url: &str, sha256: &str, entry: &str, sf2_bytes: u64| {
            let source = GrandSource {
                url,
                sha256,
                bytes: archive.len() as u64,
                entry,
                sf2_bytes,
            };
            let e = fetch_grand_to(&source, &dest, &got, &unpacked, &|| {}).unwrap_err();
            // nothing is left: no sound set, no archive, no part file
            assert_eq!(leftovers(&root.join("sounds")), Vec::<String>::new(), "after: {e}");
            e
        };
        let good = sha(&archive);
        let n = sf2.len() as u64;
        // a wrong checksum (the file was changed, or it is another file)
        let e = try_it(&serve(archive.clone(), None), &"0".repeat(64), "Grand.sf2", n);
        assert!(e.contains("checksum differs"), "{e}");
        // the line dropped half way
        let e = try_it(&serve(archive.clone(), Some(archive.len() / 2)), &good, "Grand.sf2", n);
        assert!(e.contains("broke off") || e.contains("bytes, not"), "{e}");
        // the right archive with no such sound set in it, or one of another size
        let e = try_it(&serve(archive.clone(), None), &good, "Other.sf2", n);
        assert!(e.contains("has no Other.sf2"), "{e}");
        let e = try_it(&serve(archive.clone(), None), &good, "Grand.sf2", n + 1);
        assert!(e.contains("bytes, not"), "{e}");
        let e = try_it(&serve(archive.clone(), None), &good, "Grand.sf2", n - 1);
        assert!(e.contains("larger than"), "{e}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_grand_piano_card_says_where_it_is() {
        let none = GrandView {
            present: false,
            fetch: GrandFetch::Idle,
        };
        assert_eq!(
            grand_words(&none),
            (
                "Not on this computer yet: a 310 MB download from FreePats, 1266 MB once unpacked".into(),
                false
            )
        );
        let getting = GrandView {
            fetch: GrandFetch::Running(GRAND_BYTES / 2),
            ..none.clone()
        };
        assert_eq!(
            grand_words(&getting),
            ("Getting Salamander Grand Piano\u{2026} 155 of 310 MB".into(), false)
        );
        let unpacking = GrandView {
            fetch: GrandFetch::Unpacking(GRAND_SF2_BYTES / 2),
            ..none.clone()
        };
        assert_eq!(grand_words(&unpacking), ("Unpacking it\u{2026} 50%".into(), false));
        let failed = GrandView {
            fetch: GrandFetch::Failed("the download isn't the file expected (its checksum differs)".into()),
            ..none.clone()
        };
        let (w, bad) = grand_words(&failed);
        assert!(bad && w.contains("checksum differs") && w.contains("keep the sound set's piano"), "{w}");
        let ready = GrandView {
            present: true,
            ..none
        };
        assert_eq!(
            grand_words(&ready),
            ("Salamander Grand Piano  \u{b7}  on this computer (1266 MB)".into(), false)
        );
        // the credit names who recorded it, where it came from and its licence
        for part in ["Alexander Holm", "FreePats", "Creative Commons Attribution 3.0"] {
            assert!(GRAND_CREDIT.contains(part), "{part}");
        }
    }

    #[test]
    fn removing_the_grand_piano_gives_piano_parts_their_piano_back() {
        let root = temp("grand-remove");
        assert_eq!(grand_ready(&root), None);
        std::fs::create_dir_all(root.join("sounds")).unwrap();
        std::fs::write(grand_path(&root), qrs_audio::gm::tiny_sf2("Tiny Grand", 0)).unwrap();
        assert_eq!(grand_ready(&root), Some(grand_path(&root)));
        load(&grand_path(&root)).unwrap();
        remove_grand(&root).unwrap();
        assert_eq!(grand_ready(&root), None);
        assert_eq!(known(&grand_path(&root)), None);
        // (already gone: nothing to do)
        remove_grand(&root).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The real archive, unpacked (296 MiB in, 1.2 GB out; about a minute): give its path, e.g. the one the spike
    /// fetched. QRS_GRAND_XZ=/path/SalamanderGrandPiano-SF2-V3+20200602.tar.xz
    /// cargo test --release -p qrs-app the_real_grand_piano -- --ignored --nocapture
    #[test]
    #[ignore]
    fn the_real_grand_piano_unpacks_and_a_hard_key_is_louder_and_brighter() {
        let archive = PathBuf::from(std::env::var("QRS_GRAND_XZ").unwrap());
        assert_eq!(std::fs::metadata(&archive).unwrap().len(), GRAND_BYTES);
        let root = temp("grand-real");
        let dest = grand_path(&root);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        let done = AtomicU64::new(0);
        let t = std::time::Instant::now();
        unpack_sf2(&archive, GRAND_SF2, &dest, GRAND_SF2_BYTES, &done).unwrap();
        println!("unpacked in {:.1} s", t.elapsed().as_secs_f64());
        let t = std::time::Instant::now();
        let set = load(&dest).unwrap();
        println!("{} ({} sounds) read in {:.1} s", set.name, set.len(), t.elapsed().as_secs_f64());
        assert!(set.has(qrs_audio::gm::GRAND_PROGRAM));
        // middle C soft and hard: louder, and brighter (more of its energy above 2 kHz)
        let rate = 48000u32;
        // (through the played keys' own synthesizer, as a key on a MIDI keyboard would be)
        let play = |vel: u8| {
            let n = rate as usize / 2;
            let mut keys = qrs_audio::rt::keys::LiveKeys::new(n, 1.0);
            keys.set_synth(qrs_audio::rt::keys::make_synth(set.font(), rate));
            keys.message(0x90, 60, vel);
            let mut mix = vec![0.0f32; 2 * n];
            keys.mix(&mut mix, n);
            mix.chunks(2).map(|f| f[0]).collect::<Vec<f32>>()
        };
        let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
        // (a one-pole high-pass at 2 kHz: what is left is the bright part)
        let bright = |v: &[f32]| {
            let a = (-std::f32::consts::TAU * 2000.0 / rate as f32).exp();
            let (mut low, mut out) = (0.0f32, Vec::with_capacity(v.len()));
            for x in v {
                low = a * low + (1.0 - a) * x;
                out.push(x - low);
            }
            rms(&out) / rms(v).max(1e-9)
        };
        let (soft, hard) = (play(30), play(120));
        println!(
            "velocity 30: level {:.4}, bright {:.3}; velocity 120: level {:.4}, bright {:.3}",
            rms(&soft),
            bright(&soft),
            rms(&hard),
            bright(&hard)
        );
        assert!(rms(&hard) > 3.0 * rms(&soft));
        assert!(bright(&hard) > 1.2 * bright(&soft));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The real fetch, from GitHub (32 MB):
    /// cargo test -p qrs-app generaluser_gs_is_fetched -- --ignored --nocapture
    #[test]
    #[ignore]
    fn generaluser_gs_is_fetched_and_checked() {
        let root = temp("gs");
        let got = AtomicU64::new(0);
        let t = std::time::Instant::now();
        fetch_to(GS_URL, &gs_path(&root), GS_SHA256, GS_BYTES, &got).unwrap();
        let set = load(&gs_path(&root)).unwrap();
        println!(
            "{} ({} sounds) in {:.1} s",
            set.name,
            set.len(),
            t.elapsed().as_secs_f64()
        );
        assert!(set.has(0) && set.has(65) && set.has(33));
        let _ = std::fs::remove_dir_all(&root);
    }
}
