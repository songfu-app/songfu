//! A watched folder (new in this fork): song files that appear in a folder the person names, such as their
//! Downloads folder, are copied into a songs folder once their download has finished.
//!
//! The folder is looked at every few seconds, which needs no file-watching library and works on any disk. Only
//! song files newer than the moment the watch was switched on are taken, each once. A file in the watched folder
//! is never moved, changed or deleted: what is brought in is a copy.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// The endings of a song file.
pub const SONG_EXTS: [&str; 3] = ["psarc", "feedpak", "sloppak"];
/// What browsers call a download that isn't finished.
const UNFINISHED: [&str; 5] = ["crdownload", "part", "download", "tmp", "partial"];
/// The largest file taken (a song package is tens of megabytes; this stops a mistaken giant).
pub const MAX_BYTES: u64 = 1024 * 1024 * 1024;
/// The folder inside a songs folder that copies go to.
pub const INTO: &str = "Watched";
/// How often the folder is looked at.
pub const EVERY: Duration = Duration::from_secs(3);

/// A file as one look saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub size: u64,
    pub modified: SystemTime,
}

/// Whether a file's name is a song file's (by its ending, any case), and not an unfinished download's.
pub fn is_song_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    if lower.starts_with('.') {
        return false;
    }
    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    !UNFINISHED.contains(&ext) && SONG_EXTS.contains(&ext)
}

/// The song files in `dir` now (not in its subfolders): regular files only, with a song file's name, not empty,
/// not over the size limit, and changed since `since`.
pub fn look(dir: &Path, since: SystemTime) -> Vec<(PathBuf, Seen)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !is_song_name(&name) {
            continue;
        }
        // (the entry itself, not what a link points at: a link is left alone)
        let Ok(md) = std::fs::symlink_metadata(e.path()) else {
            continue;
        };
        if !md.file_type().is_file() || md.len() == 0 || md.len() > MAX_BYTES {
            continue;
        }
        let Ok(modified) = md.modified() else { continue };
        if modified < since {
            continue;
        }
        out.push((
            e.path(),
            Seen {
                size: md.len(),
                modified,
            },
        ));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// What the watcher remembers between looks.
#[derive(Default)]
pub struct Memory {
    /// Each file as the last look saw it.
    last: HashMap<PathBuf, Seen>,
    /// What was brought in or found there already, so it is not looked at again.
    done: HashMap<PathBuf, Seen>,
}

/// What one look did.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Outcome {
    /// The copies made, as they are named in the songs folder.
    pub brought_in: Vec<PathBuf>,
    /// Files that could not be copied, with why.
    pub failed: Vec<(PathBuf, String)>,
}

/// Where a watched file goes: `<songs>/Watched/<its name>`.
pub fn destination(songs_dir: &Path, file: &Path) -> PathBuf {
    songs_dir.join(INTO).join(file.file_name().unwrap_or_default())
}

/// Copy a file to `dest` under a hidden name beside it, then rename: a reader never sees half a file.
fn copy_whole(src: &Path, dest: &Path) -> std::io::Result<()> {
    let dir = dest.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let part = dir.join(format!(
        ".{}.part",
        dest.file_name().unwrap_or_default().to_string_lossy()
    ));
    let done = std::fs::copy(src, &part).and_then(|_| std::fs::rename(&part, dest));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// One look at the watched folder: a song file that has stopped changing since the look before is copied into
/// the songs folder, once. A file of the same name and size already there counts as brought in.
pub fn step(mem: &mut Memory, watched: &Path, songs_dir: &Path, since: SystemTime) -> Outcome {
    let mut out = Outcome::default();
    let now = look(watched, since);
    let mut last = HashMap::new();
    for (path, seen) in now {
        last.insert(path.clone(), seen);
        if mem.done.get(&path) == Some(&seen) {
            continue;
        }
        // (still arriving: taken on a later look, once two in a row agree)
        if mem.last.get(&path) != Some(&seen) {
            continue;
        }
        let dest = destination(songs_dir, &path);
        let there = std::fs::metadata(&dest).is_ok_and(|m| m.is_file() && m.len() == seen.size);
        if dest.exists() && !there {
            // another file of this name is there: never written over
            out.failed.push((
                path.clone(),
                format!(
                    "a different file called {} is in the songs folder already",
                    dest.file_name().unwrap_or_default().to_string_lossy()
                ),
            ));
            mem.done.insert(path, seen);
            continue;
        }
        if !there {
            match copy_whole(&path, &dest) {
                Ok(()) => out.brought_in.push(dest),
                Err(e) => {
                    out.failed.push((path.clone(), e.to_string()));
                    // (tried again on the next look only if the file changes: a full disk isn't hammered)
                }
            }
        }
        mem.done.insert(path, seen);
    }
    mem.last = last;
    out
}

/// What the watcher has done, for the app to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// How many files were brought in since the watch started.
    pub brought_in: usize,
    /// The last one's name.
    pub last: Option<String>,
    /// The last thing that went wrong.
    pub problem: Option<String>,
    /// The watched folder can't be read (it was removed, or a disk is away).
    pub missing: bool,
}

/// A watch that runs on a thread of its own until it is dropped.
pub struct Watcher {
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<Status>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Watcher {
    /// Watch `watched`, bringing new song files into `songs_dir`. `arrived` is called after each look that
    /// brought something in (the app reads the library again). `every`: how often to look.
    pub fn start(
        watched: PathBuf,
        songs_dir: PathBuf,
        since: SystemTime,
        every: Duration,
        arrived: impl Fn() + Send + 'static,
    ) -> Watcher {
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(Status::default()));
        let (flag, shared) = (stop.clone(), status.clone());
        let thread = std::thread::Builder::new()
            .name("watch-folder".into())
            .spawn(move || {
                let mut mem = Memory::default();
                while !flag.load(Ordering::Relaxed) {
                    let out = step(&mut mem, &watched, &songs_dir, since);
                    {
                        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                        s.missing = !watched.is_dir();
                        s.brought_in += out.brought_in.len();
                        if let Some(p) = out.brought_in.last() {
                            s.last = p.file_name().map(|n| n.to_string_lossy().into_owned());
                        }
                        if let Some((p, why)) = out.failed.last() {
                            s.problem = Some(format!(
                                "{}: {why}",
                                p.file_name().unwrap_or_default().to_string_lossy()
                            ));
                        }
                    }
                    if !out.brought_in.is_empty() {
                        arrived();
                    }
                    // (in short naps, so stopping doesn't wait out the interval)
                    let until = std::time::Instant::now() + every;
                    while std::time::Instant::now() < until && !flag.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(20).min(every));
                    }
                }
            })
            .ok();
        Watcher { stop, status, thread }
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn scratch(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("qrs-watch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (down, songs) = (dir.join("Downloads"), dir.join("songs"));
        std::fs::create_dir_all(&down).unwrap();
        std::fs::create_dir_all(&songs).unwrap();
        (dir, down, songs)
    }

    const LONG_AGO: SystemTime = SystemTime::UNIX_EPOCH;

    #[test]
    fn only_song_files_count_and_not_a_download_in_progress() {
        for name in ["Song_p.psarc", "song_m.PSARC", "A - B.feedpak", "old.sloppak"] {
            assert!(is_song_name(name), "{name}");
        }
        for name in [
            "Song_p.psarc.crdownload",
            "Song_p.psarc.part",
            "Song_p.psarc.download",
            "song.mp3",
            "notes.txt",
            "psarc",
            "archive.psarc.zip",
            ".hidden.psarc",
            "",
        ] {
            assert!(!is_song_name(name), "{name}");
        }
    }

    #[test]
    fn a_look_lists_new_song_files_and_nothing_else() {
        let (dir, down, _) = scratch("look");
        std::fs::write(down.join("a_p.psarc"), b"song a").unwrap();
        std::fs::write(down.join("b.feedpak"), b"song b").unwrap();
        std::fs::write(down.join("empty_p.psarc"), b"").unwrap();
        std::fs::write(down.join("c_p.psarc.crdownload"), b"half").unwrap();
        std::fs::write(down.join("notes.txt"), b"x").unwrap();
        // a folder with a song file's name, and a song file in a subfolder: both left alone
        std::fs::create_dir_all(down.join("folder.feedpak")).unwrap();
        std::fs::create_dir_all(down.join("sub")).unwrap();
        std::fs::write(down.join("sub/d_p.psarc"), b"song d").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(down.join("a_p.psarc"), down.join("link_p.psarc")).unwrap();
        let names = |since| -> Vec<String> {
            look(&down, since)
                .iter()
                .map(|(p, _)| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(names(LONG_AGO), ["a_p.psarc", "b.feedpak"]);
        // files from before the watch was switched on are not taken
        assert_eq!(
            names(SystemTime::now() + Duration::from_secs(60)),
            Vec::<String>::new()
        );
        // a folder that isn't there lists nothing
        assert!(look(&dir.join("gone"), LONG_AGO).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_is_taken_once_it_has_stopped_changing_and_only_once() {
        let (dir, down, songs) = scratch("step");
        let src = down.join("a_p.psarc");
        let mut mem = Memory::default();
        // the download starts: seen for the first time, not taken
        let mut f = std::fs::File::create(&src).unwrap();
        f.write_all(b"first half ").unwrap();
        f.flush().unwrap();
        assert_eq!(step(&mut mem, &down, &songs, LONG_AGO), Outcome::default());
        // still growing: not taken
        f.write_all(b"second half").unwrap();
        f.flush().unwrap();
        drop(f);
        assert_eq!(step(&mut mem, &down, &songs, LONG_AGO), Outcome::default());
        assert!(!songs.join(INTO).exists());
        // the same on two looks in a row: copied, whole
        let out = step(&mut mem, &down, &songs, LONG_AGO);
        let dest = songs.join(INTO).join("a_p.psarc");
        assert_eq!(out.brought_in, [dest.clone()]);
        assert_eq!(std::fs::read(&dest).unwrap(), b"first half second half");
        // the download is as it was, and nothing half-made is left beside the copy
        assert_eq!(std::fs::read(&src).unwrap(), b"first half second half");
        let beside: Vec<String> = std::fs::read_dir(songs.join(INTO))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(beside, ["a_p.psarc"]);
        // looked at again and again: not copied again
        for _ in 0..3 {
            assert_eq!(step(&mut mem, &down, &songs, LONG_AGO), Outcome::default());
        }
        // a new watcher (the app started again) finds the copy there and leaves it
        let mut fresh = Memory::default();
        step(&mut fresh, &down, &songs, LONG_AGO);
        assert_eq!(step(&mut fresh, &down, &songs, LONG_AGO), Outcome::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_different_file_of_the_same_name_is_never_written_over() {
        let (dir, down, songs) = scratch("clash");
        std::fs::create_dir_all(songs.join(INTO)).unwrap();
        std::fs::write(songs.join(INTO).join("a_p.psarc"), b"the one that was there").unwrap();
        std::fs::write(down.join("a_p.psarc"), b"another").unwrap();
        let mut mem = Memory::default();
        step(&mut mem, &down, &songs, LONG_AGO);
        let out = step(&mut mem, &down, &songs, LONG_AGO);
        assert!(out.brought_in.is_empty());
        assert_eq!(out.failed.len(), 1);
        assert!(out.failed[0].1.contains("already"), "{:?}", out.failed);
        assert_eq!(
            std::fs::read(songs.join(INTO).join("a_p.psarc")).unwrap(),
            b"the one that was there"
        );
        // said once, not on every look
        assert_eq!(step(&mut mem, &down, &songs, LONG_AGO), Outcome::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_watcher_brings_a_song_in_tells_the_app_and_stops() {
        let (dir, down, songs) = scratch("watcher");
        // a file from before the watch: left where it is
        std::fs::write(down.join("old_p.psarc"), b"old").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let since = SystemTime::now();
        let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let t = told.clone();
        let w = Watcher::start(
            down.clone(),
            songs.clone(),
            since,
            Duration::from_millis(40),
            move || {
                t.fetch_add(1, Ordering::Relaxed);
            },
        );
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(down.join("new_p.psarc"), b"a new song").unwrap();
        let dest = songs.join(INTO).join("new_p.psarc");
        let t0 = std::time::Instant::now();
        while w.status().brought_in == 0 {
            assert!(t0.elapsed() < Duration::from_secs(10), "never brought in");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(std::fs::read(&dest).unwrap(), b"a new song");
        let s = w.status();
        assert_eq!(
            (s.brought_in, s.last.as_deref(), s.missing),
            (1, Some("new_p.psarc"), false)
        );
        assert_eq!(told.load(Ordering::Relaxed), 1);
        assert!(!songs.join(INTO).join("old_p.psarc").exists());
        // stopped: a file that arrives afterwards is not taken
        drop(w);
        std::fs::write(down.join("later_p.psarc"), b"later").unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(!songs.join(INTO).join("later_p.psarc").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
