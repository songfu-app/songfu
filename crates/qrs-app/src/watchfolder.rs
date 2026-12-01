//! The watch folder (new in this fork): a folder the person names, usually the browser's downloads, is looked at
//! every few seconds, and a song file that arrives there is copied into `Watched` in their own songs folder and
//! listed. The rules (what is taken, when a download is finished, never twice, never touching the download) are
//! `qrs_library::watch`'s; here are the setting, the one running watch, and the words Settings shows.
//!
//! Nothing is watched until a folder is chosen in Settings > Library. Only files that appear after that are taken.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use qrs_library::config::{Config, same_dir};
use qrs_library::watch::{EVERY, INTO, Status, Watcher};

use crate::state::AppState;

/// config.json: the folder watched (missing or empty: none).
pub const KEY: &str = "watch_folder";
/// config.json: when the watch was switched on, in seconds since 1970. Older files are never taken.
pub const KEY_SINCE: &str = "watch_since";

struct Running {
    folder: PathBuf,
    into: PathBuf,
    watcher: Watcher,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
/// Set by the watch's thread when something was brought in: the library is read again on the next frame.
static ARRIVED: AtomicBool = AtomicBool::new(false);
/// Screenshots: what the card shows, made up.
static STAGED: Mutex<Option<View>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the card in Settings shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// The folder watched, when one is chosen.
    pub folder: Option<PathBuf>,
    /// The songs folder copies go into (its `Watched` folder), when the person has one of their own.
    pub songs: Option<PathBuf>,
    /// A watch is running (a folder is chosen and there is somewhere to copy to).
    pub running: bool,
    pub status: Status,
}

/// The folder chosen, if any.
pub fn folder(cfg: &Config) -> Option<PathBuf> {
    cfg.folder(KEY)
}

/// When the watch was switched on (now, when config.json doesn't say).
fn since(cfg: &Config) -> SystemTime {
    let secs = cfg.f64(KEY_SINCE, 0.0);
    if secs > 0.0 {
        UNIX_EPOCH + Duration::from_secs_f64(secs)
    } else {
        SystemTime::now()
    }
}

/// The songs folder copies go into: the first folder the person added themselves that is read now. Never
/// Rocksmith's own `dlc` folder, which quickRS finds by itself: the game would load what is put there.
pub fn songs_dir(added: &[PathBuf], read: &[PathBuf]) -> Option<PathBuf> {
    added
        .iter()
        .find(|a| read.iter().any(|d| same_dir(d, a)))
        .cloned()
}

/// Why a folder can't be the watched one, in words, or None when it can: it must not be a songs folder or inside
/// one. Its songs are in the library already, and a copy into `Watched` could land on the file itself. (A folder
/// that holds a songs folder is fine: subfolders are not looked into.)
pub fn refuse(folder: &Path, read: &[PathBuf]) -> Option<String> {
    read.iter()
        .find(|d| same_dir(d, folder) || folder.starts_with(d))
        .map(|d| {
            format!(
                "{} is in your song folder {}: its songs are in the library already",
                folder.display(),
                d.display()
            )
        })
}

/// Start the watch config.json asks for, or stop the one running when it asks for none (at the app's start, and
/// when the setting or the song folders change).
pub fn sync(st: &AppState) {
    let want = folder(&st.config).zip(songs_dir(&st.config.added_dirs(), &st.dirs));
    let mut running = lock(&RUNNING);
    if let (Some(r), Some((f, s))) = (running.as_ref(), want.as_ref())
        && r.folder == *f
        && r.into == *s
    {
        return;
    }
    *running = None; // (the one running stops here, before another starts)
    if let Some((f, s)) = want {
        let ctx = st.ctx.clone();
        let watcher = Watcher::start(f.clone(), s.clone(), since(&st.config), EVERY, move || {
            ARRIVED.store(true, Ordering::Release);
            ctx.request_repaint();
        });
        *running = Some(Running {
            folder: f,
            into: s,
            watcher,
        });
    }
}

/// Each frame: the library is read again when the watch brought something in.
pub fn frame(st: &AppState) {
    if ARRIVED.swap(false, Ordering::AcqRel) {
        st.rescan();
    }
}

/// Watch `dir` from now on.
pub fn choose(st: &mut AppState, dir: &Path) -> Result<String, String> {
    if let Some(why) = refuse(dir, &st.dirs) {
        return Err(why);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    st.config.set_folder(KEY, Some(dir));
    st.config.set(KEY_SINCE, now);
    st.save_config();
    sync(st);
    Ok(format!(
        "Watching {}: a song file that arrives there is added",
        dir.display()
    ))
}

/// Stop watching. What was brought in stays.
pub fn stop(st: &mut AppState) {
    st.config.set_folder(KEY, None);
    st.config.remove(KEY_SINCE);
    st.save_config();
    sync(st);
}

/// What the card shows now.
pub fn view(st: &AppState) -> View {
    if let Some(v) = lock(&STAGED).clone() {
        return v;
    }
    let running = lock(&RUNNING);
    View {
        folder: folder(&st.config),
        songs: songs_dir(&st.config.added_dirs(), &st.dirs),
        running: running.is_some(),
        status: running.as_ref().map(|r| r.watcher.status()).unwrap_or_default(),
    }
}

/// The card's line under the folder: what the watch has done, or what stops it. The bool: it is a problem.
pub fn words(v: &View) -> (String, bool) {
    if v.folder.is_none() {
        return (String::new(), false);
    }
    let Some(songs) = &v.songs else {
        return (
            "Not watching yet: add a songs folder of your own above. The copies go into it.".into(),
            true,
        );
    };
    if v.status.missing {
        return (
            "That folder can't be read now (it was moved, or its disk is away). The watch goes on when it is back."
                .into(),
            true,
        );
    }
    if let Some(p) = &v.status.problem {
        return (format!("Couldn't copy {p}"), true);
    }
    let into = songs.join(INTO);
    match (v.status.brought_in, &v.status.last) {
        (0, _) | (_, None) => (
            format!(
                "Watching. A song file that arrives is copied into {}.",
                into.display()
            ),
            false,
        ),
        (1, Some(last)) => (format!("1 song brought in: {last}"), false),
        (n, Some(last)) => (format!("{n} songs brought in. The last: {last}"), false),
    }
}

/// Screenshots: the card as a shot shows it ("74w_watch_<what>"), with made-up folders.
pub fn stage_shot(name: &str) {
    let Some(what) = name.strip_prefix("74w_watch_") else {
        *lock(&STAGED) = None;
        return;
    };
    let what = what.split('-').next().unwrap_or("");
    let downloads = PathBuf::from("/Users/you/Downloads");
    let songs = PathBuf::from("/Users/you/Music/quickRS Songs");
    let on = |status: Status| View {
        folder: Some(downloads.clone()),
        songs: Some(songs.clone()),
        running: true,
        status,
    };
    *lock(&STAGED) = Some(match what {
        "on" => on(Status::default()),
        "arrived" => on(Status {
            brought_in: 2,
            last: Some("Example-Artist_Example-Song_v1_p.psarc".into()),
            ..Default::default()
        }),
        "away" => on(Status {
            missing: true,
            ..Default::default()
        }),
        _ => View {
            songs: Some(songs.clone()),
            ..Default::default()
        },
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn copies_go_to_a_folder_the_person_added_never_one_found_by_itself() {
        let read = [p("/steam/Rocksmith2014/dlc"), p("/music/songs"), p("/more")];
        // the dlc folder is read, but was not added by the person: it is never where copies go
        assert_eq!(
            songs_dir(&[p("/music/songs"), p("/more")], &read),
            Some(p("/music/songs"))
        );
        // an added folder that isn't read now (removed, or away) is passed over
        assert_eq!(songs_dir(&[p("/gone"), p("/more")], &read), Some(p("/more")));
        assert_eq!(songs_dir(&[], &read), None);
    }

    #[test]
    fn a_songs_folder_cannot_be_the_watched_one() {
        let read = [p("/music/songs")];
        assert!(refuse(&p("/music/songs"), &read).is_some());
        // inside one: its copies would land in the library's own folder and be seen again
        assert!(refuse(&p("/music/songs/Watched"), &read).is_some());
        // one that holds a songs folder is fine (subfolders are not looked into), and so is any other
        assert_eq!(refuse(&p("/music"), &read), None);
        assert_eq!(refuse(&p("/downloads"), &read), None);
    }

    #[test]
    fn the_card_says_what_the_watch_did_or_what_stops_it() {
        let on = |status: Status| View {
            folder: Some(p("/downloads")),
            songs: Some(p("/music/songs")),
            running: true,
            status,
        };
        // nothing chosen: nothing to say
        assert_eq!(words(&View::default()), (String::new(), false));
        let (w, bad) = words(&on(Status::default()));
        assert!(!bad && w.starts_with("Watching. ") && w.contains("Watched"));
        assert_eq!(
            words(&on(Status {
                brought_in: 1,
                last: Some("a.psarc".into()),
                ..Default::default()
            })),
            ("1 song brought in: a.psarc".into(), false)
        );
        assert_eq!(
            words(&on(Status {
                brought_in: 3,
                last: Some("c.psarc".into()),
                ..Default::default()
            })),
            ("3 songs brought in. The last: c.psarc".into(), false)
        );
        // what stops it comes first
        let (w, bad) = words(&on(Status {
            brought_in: 3,
            last: Some("c.psarc".into()),
            missing: true,
            ..Default::default()
        }));
        assert!(bad && w.starts_with("That folder can't be read now"));
        let (w, bad) = words(&on(Status {
            problem: Some("d.psarc: the disk is full".into()),
            ..Default::default()
        }));
        assert_eq!(
            (w.as_str(), bad),
            ("Couldn't copy d.psarc: the disk is full", true)
        );
        // a folder chosen, but nowhere of the person's own to copy to
        let (w, bad) = words(&View {
            folder: Some(p("/downloads")),
            ..Default::default()
        });
        assert!(bad && w.starts_with("Not watching yet"));
    }
}
