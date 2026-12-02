//! Instrument sounds for the synth (new in this fork, plan item 14): the sound set (an .sf2 file) the synth plays
//! a part with, getting GeneralUser GS, and the sound picked for each part. The playing itself is `qrs_audio::gm`.
//!
//! The sound set is GeneralUser GS (S. Christian Collins; free to use, in software and commercially), fetched on
//! request into quickRS's data folder from a fixed revision and checked against its SHA-256, or any .sf2 the person
//! picks in Settings > Sound. Until there is one, the synth plays every part with its plucked string, as before.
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

/// The sound for a part: the one picked for it, else one from its name (and whether it's a bass part).
pub fn sound_for(cfg: &Config, song_id: &str, part: &str, part_name: &str, bass: bool) -> Sound {
    cfg.get(KEY_SOUNDS)
        .and_then(|v| v.get(part_slot(song_id, part)))
        .and_then(|v| v.as_str())
        .and_then(Sound::from_key)
        .unwrap_or_else(|| default_for(part_name, if bass { "bass" } else { "" }))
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

/// Fetch `url` to `dest` through a file beside it, checking its length and SHA-256 before it takes `dest`'s name.
pub fn fetch_to(url: &str, dest: &Path, sha256: &str, bytes: u64, got: &AtomicU64) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let dir = dest.parent().ok_or("no folder to put it in")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(20 * 60)))
        .user_agent(format!("quickRS/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let r = agent
        .get(url)
        .call()
        .map_err(|e| format!("the download didn't start ({e})"))?;
    let mut rd = r.into_body().into_with_config().limit(bytes + 1).reader();
    let part = dest.with_extension("sf2.part");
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
        return;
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
            sound_for(&cfg, "song1", "piano_rh", "Piano RH (concert)", false),
            Sound::Gm(0)
        );
        assert_eq!(sound_for(&cfg, "song1", "bass", "Bass", true), Sound::Gm(33));
        assert_eq!(sound_for(&cfg, "song1", "lead", "Lead", false), Sound::Pluck);
        pick_sound(&mut cfg, "song1", "lead", Sound::Gm(65));
        pick_sound(&mut cfg, "song1", "bass", Sound::Pluck);
        assert_eq!(sound_for(&cfg, "song1", "lead", "Lead", false), Sound::Gm(65));
        assert_eq!(sound_for(&cfg, "song1", "bass", "Bass", true), Sound::Pluck);
        // only for that song's part
        assert_eq!(sound_for(&cfg, "song2", "lead", "Lead", false), Sound::Pluck);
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
        assert!(!dest.exists() && !dest.with_extension("sf2.part").exists());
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
