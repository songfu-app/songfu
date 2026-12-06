//! Where settings, user data and caches live (D6): `QUICKRS_DATA` if set (tests, screenshots); else next to the
//! program (or in a `quickRS Data` folder beside it or beside quickRS.app) when a `config.json` or `userdata.json`
//! is there (a portable install); else the OS data folder
//! (`%APPDATA%\quickRS` on Windows).

use std::path::{Path, PathBuf};

/// The folder a portable install keeps its data in, next to the program (or next to quickRS.app on a Mac).
pub const PORTABLE_DIR: &str = "quickRS Data";

/// Where a portable install's data may be: next to the program, its "quickRS Data" folder, and for a macOS app
/// bundle (`X/quickRS.app/Contents/MacOS/quickrs`) the "quickRS Data" folder beside the bundle.
fn portable_candidates(exe_dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![exe_dir.to_path_buf(), exe_dir.join(PORTABLE_DIR)];
    if exe_dir.ends_with("Contents/MacOS")
        && let Some(beside_app) = exe_dir.parent().and_then(Path::parent).and_then(Path::parent)
    {
        out.push(beside_app.join(PORTABLE_DIR));
    }
    out
}

/// The cache folder's name inside the data folder (it was `.quickrs-cache` before 0.1.5).
pub const CACHE_DIR: &str = ".songfu-cache";
/// The cache folder's old name, carried over to `CACHE_DIR` on start.
pub const OLD_CACHE_DIR: &str = ".quickrs-cache";

#[derive(Clone, Debug)]
pub struct DataDir {
    pub root: PathBuf,
    /// The cache folder this run uses (see `pick_cache`).
    cache: PathBuf,
    /// Why the old cache folder couldn't be carried over, for the log.
    cache_note: Option<String>,
}

/// The cache folder for `root`: `.songfu-cache` when it is there; else `.quickrs-cache` renamed to it (every file in
/// it kept); else a new `.songfu-cache`. A rename that fails leaves the old folder in use for this run, with a note
/// saying why, and is tried again next start. Both there: the new one is used and the old one left alone.
fn pick_cache(root: &Path) -> (PathBuf, Option<String>) {
    let new = root.join(CACHE_DIR);
    let old = root.join(OLD_CACHE_DIR);
    if new.exists() || !old.is_dir() {
        return (new, None);
    }
    match std::fs::rename(&old, &new) {
        Ok(()) => (new, None),
        Err(e) => (
            old,
            Some(format!(
                "cache: {OLD_CACHE_DIR} couldn't be renamed to {CACHE_DIR} ({e}); using {OLD_CACHE_DIR} this time"
            )),
        ),
    }
}

impl DataDir {
    pub fn locate() -> DataDir {
        if let Some(d) = std::env::var_os("QUICKRS_DATA") {
            return DataDir::at(PathBuf::from(d));
        }
        if let Some(exe_dir) = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
        {
            for dir in portable_candidates(&exe_dir) {
                if dir.join("config.json").is_file() || dir.join("userdata.json").is_file() {
                    return DataDir::at(dir);
                }
            }
        }
        let root = directories::ProjectDirs::from("", "", "quickRS")
            .map(|p| p.data_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        DataDir::at(root)
    }

    pub fn at(root: PathBuf) -> DataDir {
        let _ = std::fs::create_dir_all(&root);
        let (cache, cache_note) = pick_cache(&root);
        DataDir {
            root,
            cache,
            cache_note,
        }
    }

    /// Why the old cache folder couldn't be carried over this run (None: it was, or there was none).
    pub fn cache_note(&self) -> Option<&str> {
        self.cache_note.as_deref()
    }

    pub fn config(&self) -> PathBuf {
        self.root.join("config.json")
    }

    pub fn userdata(&self) -> PathBuf {
        self.root.join("userdata.json")
    }

    pub fn cache(&self) -> PathBuf {
        self.cache.clone()
    }

    pub fn index(&self) -> PathBuf {
        self.cache().join("library.json")
    }

    pub fn art(&self) -> PathBuf {
        self.cache().join("art")
    }

    /// keys.json next to the data (the Python app kept it in its folder).
    pub fn keys(&self) -> PathBuf {
        self.root.join("keys.json")
    }

    /// Lessons beyond the built-in ones (`*.json`, P13.3).
    pub fn lessons(&self) -> PathBuf {
        self.root.join("lessons")
    }
}

/// Write `text` to `path` through a temporary file, so a crash never leaves half a file.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod cache_folder {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("songfu-cache-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_new_install_gets_songfu_cache_only() {
        let root = temp("new");
        let d = DataDir::at(root.clone());
        assert_eq!(d.cache(), root.join(".songfu-cache"));
        assert!(d.cache_note().is_none());
        assert!(!root.join(".quickrs-cache").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_old_cache_is_carried_over_with_everything_in_it() {
        let root = temp("old");
        let old = root.join(".quickrs-cache");
        std::fs::create_dir_all(old.join("art")).unwrap();
        std::fs::create_dir_all(old.join("recording")).unwrap();
        std::fs::write(old.join("library.json"), "index").unwrap();
        std::fs::write(old.join("art/a.png"), "png").unwrap();
        std::fs::write(old.join("recording/take.wav"), "wav").unwrap();
        let d = DataDir::at(root.clone());
        let new = root.join(".songfu-cache");
        assert_eq!(d.cache(), new);
        assert!(!old.exists());
        assert_eq!(
            std::fs::read_to_string(new.join("library.json")).unwrap(),
            "index"
        );
        assert_eq!(std::fs::read_to_string(new.join("art/a.png")).unwrap(), "png");
        assert_eq!(
            std::fs::read_to_string(new.join("recording/take.wav")).unwrap(),
            "wav"
        );
        assert_eq!(d.index(), new.join("library.json"));
        // (a second look, as main and the app state both make, changes nothing)
        assert_eq!(DataDir::at(root.clone()).cache(), new);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn with_both_the_new_one_is_used_and_the_old_left_alone() {
        let root = temp("both");
        std::fs::create_dir_all(root.join(".songfu-cache")).unwrap();
        std::fs::create_dir_all(root.join(".quickrs-cache")).unwrap();
        std::fs::write(root.join(".quickrs-cache/library.json"), "old").unwrap();
        let d = DataDir::at(root.clone());
        assert_eq!(d.cache(), root.join(".songfu-cache"));
        assert_eq!(
            std::fs::read_to_string(root.join(".quickrs-cache/library.json")).unwrap(),
            "old"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_rename_keeps_the_old_folder_for_this_run() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp("locked");
        std::fs::create_dir_all(root.join(".quickrs-cache")).unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o555)).unwrap();
        let (cache, note) = pick_cache(&root);
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
        // (root ignores permissions: then the rename works, which is fine too)
        if root.join(".songfu-cache").exists() {
            assert_eq!(cache, root.join(".songfu-cache"));
        } else {
            assert_eq!(cache, root.join(".quickrs-cache"));
            assert!(note.unwrap().contains("couldn't be renamed"));
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
