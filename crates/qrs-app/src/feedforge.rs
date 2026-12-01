//! A FeedForge account in the app (new in this fork): the catalog of feedforge.org listed in the library next to
//! your own songs, and a song downloaded into your songs folder with one click. The requests, the catalog copy, the
//! key store and the download checks are `qrs_feedforge`'s; this is the app's side of them: what is connected, the
//! sync running behind the pages, and the downloads waiting their turn.
//!
//! Off unless you turn it on (config.json `feedforge`, Settings › Library): FeedForge has not yet said whether apps
//! other than feedBack may use its service. With it off nothing here starts: no request to FeedForge, and the
//! system's credential store isn't touched.
//!
//! The access key lives in the system's credential store and in this process's memory, never in a file of ours. It
//! goes to FeedForge's own host only; a song's file comes from the outside host its link names, asked without it.
//!
//! Everything here is read by the pages each frame (as the song library and the TONE3000 downloads are): the threads
//! write what they found, the pages draw it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use qrs_feedforge::client::BASE;
use qrs_feedforge::download::{self, DownloadError, Limits, PER_MINUTE, Queue};
use qrs_feedforge::{Account, Catalog, Client, Error, KeyStore, Pace, Progress, Song, SystemClock};
use qrs_library::Config;

/// config.json: true once you turned FeedForge on.
pub const KEY_ON: &str = "feedforge";
/// The catalog copy, in the data folder.
pub const CATALOG_FILE: &str = "feedforge-catalog.json";
/// The folder inside a songs folder that downloads go to.
pub const FOLDER: &str = "FeedForge";
/// Where a key is made.
pub const SITE: &str = "https://feedforge.org";
/// A key this close to its end is warned about.
pub const WARN_DAYS: i64 = 30;

/// The account, as far as this start knows.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Link {
    /// No key is stored.
    #[default]
    Off,
    /// A key is being checked with FeedForge.
    Checking,
    /// FeedForge accepted the key: whose it is, and the key's last characters.
    On { account: Account, hint: String },
    /// A stored key FeedForge accepts no more (it ended or was taken back): the catalog copy stays, downloads don't.
    Rejected,
    /// A stored key that couldn't be checked this start (no connection, say): the catalog copy stays.
    Unchecked(String),
}

impl Link {
    /// A key is stored: FeedForge is listed in the library.
    pub fn has_key(&self) -> bool {
        !matches!(self, Link::Off)
    }

    pub fn connected(&self) -> bool {
        matches!(self, Link::On { .. })
    }
}

/// Where the catalog copy's sync is.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum SyncNote {
    #[default]
    Idle,
    /// Songs in the copy so far.
    Running(usize),
    /// FeedForge asked to slow down: this long.
    Paused(Duration),
    /// Done: how many came or changed and how many went; `whole` false when the day's requests ran out first.
    Done {
        changed: usize,
        removed: usize,
        whole: bool,
    },
    Failed(String),
}

/// A song's download, as far as it is.
#[derive(Clone, Debug, PartialEq)]
pub enum SongPhase {
    /// Waiting its turn (one at a time, and FeedForge's limit a minute).
    Queued,
    /// Asking FeedForge where the file is.
    Asking,
    Downloading,
    /// In the songs folder.
    Done(PathBuf),
    /// Why not; `link`: a host quickRS can't fetch from, to open in the browser; `again`: Retry makes sense.
    Failed {
        why: String,
        link: Option<String>,
        again: bool,
    },
    Cancelled,
}

impl SongPhase {
    pub fn finished(&self) -> bool {
        matches!(
            self,
            SongPhase::Done(_) | SongPhase::Failed { .. } | SongPhase::Cancelled
        )
    }
}

/// One song's download: the worker writes it, the downloads card and the library's rows read it.
pub struct SongJob {
    pub song: Song,
    /// The folder it goes to.
    dir: PathBuf,
    phase: Mutex<SongPhase>,
    got: AtomicU64,
    /// The file's size (0: not known).
    total: AtomicU64,
    cancel: AtomicBool,
}

impl SongJob {
    fn new(song: Song, dir: PathBuf, phase: SongPhase) -> Arc<SongJob> {
        let total = song.file_size_bytes.unwrap_or(0);
        Arc::new(SongJob {
            song,
            dir,
            phase: Mutex::new(phase),
            got: AtomicU64::new(0),
            total: AtomicU64::new(total),
            cancel: AtomicBool::new(false),
        })
    }

    /// Screenshots and tests: a download as given (nothing is fetched).
    pub fn staged(song: Song, phase: SongPhase, got: u64) -> Arc<SongJob> {
        let j = SongJob::new(song, PathBuf::from(FOLDER), phase);
        j.got.store(got, Ordering::Relaxed);
        j
    }

    pub fn phase(&self) -> SongPhase {
        self.phase.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, p: SongPhase) {
        *self.phase.lock().unwrap_or_else(|e| e.into_inner()) = p;
    }

    /// Bytes so far, and the size when it's known.
    pub fn bytes(&self) -> (u64, Option<u64>) {
        let total = self.total.load(Ordering::Relaxed);
        (self.got.load(Ordering::Relaxed), (total > 0).then_some(total))
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        if !self.phase().finished() {
            self.set(SongPhase::Cancelled);
        }
    }

    /// "Artist - Title", or the title alone.
    pub fn name(&self) -> String {
        if self.song.artist.is_empty() {
            self.song.title.clone()
        } else {
            format!("{} \u{b7} {}", self.song.title, self.song.artist)
        }
    }
}

#[derive(Default)]
struct Shared {
    link: Mutex<Link>,
    /// The key, in memory only (the sync and the downloads ask FeedForge with it).
    key: Mutex<Option<String>>,
    catalog: Mutex<Arc<Catalog>>,
    /// Bumped whenever `catalog` or `link` change (the library's FeedForge list is cached against it).
    version: AtomicU64,
    sync: Mutex<SyncNote>,
    syncing: AtomicBool,
    /// What the last Connect said when it didn't connect.
    said: Mutex<Option<String>>,
    /// Screenshots and tests: made-up state, and nothing here asks FeedForge or the credential store.
    staged: AtomicBool,
    /// Screenshots: the switch shown off.
    staged_off: AtomicBool,
    /// A song arrived: the library reads its folders again.
    rescan: AtomicBool,
    queue: Mutex<Option<Queue<Arc<SongJob>>>>,
    working: AtomicBool,
    /// Where the catalog copy is kept (set at start).
    path: Mutex<Option<PathBuf>>,
}

fn shared() -> &'static Shared {
    static S: OnceLock<Shared> = OnceLock::new();
    S.get_or_init(Shared::default)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn bump() {
    shared().version.fetch_add(1, Ordering::Release);
}

fn set_link(l: Link) {
    *lock(&shared().link) = l;
    bump();
}

fn publish(c: Catalog) {
    *lock(&shared().catalog) = Arc::new(c);
    bump();
}

/// The sync is told to stop (the account was disconnected, FeedForge was turned off).
static STOP: AtomicBool = AtomicBool::new(false);

/// Screenshots: the state is made up, and nothing asks FeedForge or the credential store.
pub fn staged() -> bool {
    shared().staged.load(Ordering::Relaxed)
}

/// The system's credential store.
fn store() -> impl KeyStore {
    qrs_feedforge::keystore::Keychain::new()
}

// -- what the pages read -------------------------------------------------------------------------------------------

/// FeedForge is turned on (Settings › Library).
pub fn on(cfg: &Config) -> bool {
    if staged() {
        return !shared().staged_off.load(Ordering::Relaxed);
    }
    cfg.bool(KEY_ON, false)
}

pub fn link() -> Link {
    lock(&shared().link).clone()
}

/// FeedForge is a source in the library: it's on, and a key is stored.
pub fn listed(cfg: &Config) -> bool {
    on(cfg) && link().has_key()
}

pub fn catalog() -> Arc<Catalog> {
    lock(&shared().catalog).clone()
}

pub fn version() -> u64 {
    shared().version.load(Ordering::Acquire)
}

pub fn sync_state() -> SyncNote {
    lock(&shared().sync).clone()
}

/// What the last Connect said when it didn't connect.
pub fn said() -> Option<String> {
    lock(&shared().said).clone()
}

/// True once after a song arrived (the app reads the song folders again).
pub fn take_rescan() -> bool {
    shared().rescan.swap(false, Ordering::AcqRel)
}

/// A key shown without all of it: "ffp_…a1b2".
pub fn key_hint(key: &str) -> String {
    let tail: Vec<char> = key.trim().chars().rev().take(4).collect();
    format!("ffp_\u{2026}{}", tail.into_iter().rev().collect::<String>())
}

/// The day a key ends ("2027-01-15") and how many days are left from `today`; None when FeedForge gave no date.
pub fn key_ends(expires_at: &str, today: chrono::NaiveDate) -> Option<(String, i64)> {
    let day = expires_at.get(..10)?;
    let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    Some((day.to_string(), (d - today).num_days()))
}

/// The warning about the key's end, when it's within `WARN_DAYS` (or past).
pub fn key_warning(account: &Account, today: chrono::NaiveDate) -> Option<String> {
    let (day, left) = key_ends(&account.expires_at, today)?;
    match left {
        l if l < 0 => Some(format!("The access key ended on {day}: create a new one")),
        0 => Some("The access key ends today: create a new one".into()),
        1 => Some(format!("The access key ends tomorrow, on {day}")),
        l if l <= WARN_DAYS => Some(format!("The access key ends in {l} days, on {day}")),
        _ => None,
    }
}

pub fn today() -> chrono::NaiveDate {
    chrono::Utc::now().date_naive()
}

/// A catalog song's file name in the songs folder, without its ending (what tells it is in the library).
pub fn stem_of(s: &Song) -> String {
    download::file_stem(&s.artist, &s.title, &s.id)
}

// -- connecting ------------------------------------------------------------------------------------------------------

/// At the start: with FeedForge on and a key stored, the catalog copy is shown, the key is checked and the copy is
/// brought up to date. With it off (or not `live`: screenshots, silent runs), nothing: no request, and the
/// credential store isn't read.
pub fn start(cfg: &Config, root: &Path, live: bool) {
    *lock(&shared().path) = Some(root.join(CATALOG_FILE));
    if !live || staged() || !cfg.bool(KEY_ON, false) {
        return;
    }
    let path = root.join(CATALOG_FILE);
    STOP.store(false, Ordering::Relaxed);
    std::thread::spawn(move || resume(&store(), BASE, &path));
}

/// FeedForge turned off in Settings: the sync stops at its next request and the downloads waiting are dropped.
/// The key and the catalog copy stay (Disconnect forgets them).
pub fn turn_off() {
    if staged() {
        return;
    }
    STOP.store(true, Ordering::Relaxed);
    for j in jobs() {
        if !j.phase().finished() {
            j.cancel();
        }
    }
    *lock(&shared().queue) = None;
}

/// The start's work, on its own thread: see `start`. Returns whether a key was stored.
fn resume(store: &dyn KeyStore, base: &str, path: &Path) -> bool {
    let Some(key) = store.get() else {
        return false;
    };
    publish(Catalog::load(path));
    *lock(&shared().key) = Some(key.clone());
    check(base, &key, path);
    true
}

/// Ask FeedForge whose key this is, and bring the catalog copy up to date when it's accepted.
fn check(base: &str, key: &str, path: &Path) {
    set_link(Link::Checking);
    match Client::with_base(base, key).and_then(|c| c.me()) {
        Ok(account) => {
            set_link(Link::On {
                account,
                hint: key_hint(key),
            });
            run_sync(base, key, path);
        }
        Err(Error::KeyRejected(_)) => set_link(Link::Rejected),
        Err(e) => set_link(Link::Unchecked(sentence(e))),
    }
}

/// Connect with a key typed in Settings: checked with FeedForge first, kept only when it's accepted.
pub fn connect(key: &str) {
    if staged() {
        return;
    }
    let Some(path) = lock(&shared().path).clone() else {
        return;
    };
    let key = key.trim().to_string();
    let before = link();
    STOP.store(false, Ordering::Relaxed);
    set_link(Link::Checking);
    *lock(&shared().said) = None;
    std::thread::spawn(move || {
        if let Err(msg) = try_connect(&store(), BASE, &key, &path) {
            *lock(&shared().said) = Some(msg);
            set_link(before);
        }
    });
}

/// Check the key, keep it, list the catalog copy and sync it. An error is what to tell the player; nothing is kept
/// then.
fn try_connect(store: &dyn KeyStore, base: &str, key: &str, path: &Path) -> Result<(), String> {
    let account = Client::with_base(base, key)
        .and_then(|c| c.me())
        .map_err(|e| match e {
            Error::KeyRejected(_) => "FeedForge didn't accept that key. Nothing was saved. A key is made on \
                                      feedforge.org, under Profile \u{203a} Connected apps."
                .to_string(),
            e => format!("Not connected: {e}. Nothing was saved."),
        })?;
    store.set(key).map_err(|e| {
        format!("The key works, but your system's keychain didn't take it ({e}). Nothing was saved.")
    })?;
    *lock(&shared().key) = Some(key.to_string());
    publish(Catalog::load(path));
    set_link(Link::On {
        account,
        hint: key_hint(key),
    });
    run_sync(base, key, path);
    Ok(())
}

/// Forget the account: the key from the credential store, the catalog copy, the downloads waiting. Songs already
/// downloaded stay where they are.
pub fn disconnect() -> Result<(), String> {
    if staged() {
        return Ok(());
    }
    forget(&store(), lock(&shared().path).clone().as_deref())
}

fn forget(store: &dyn KeyStore, path: Option<&Path>) -> Result<(), String> {
    store.clear()?;
    STOP.store(true, Ordering::Relaxed);
    *lock(&shared().key) = None;
    for j in jobs() {
        j.cancel();
    }
    *lock(&shared().queue) = None;
    if let Some(p) = path {
        let _ = std::fs::remove_file(p);
    }
    *lock(&shared().sync) = SyncNote::Idle;
    *lock(&shared().said) = None;
    publish(Catalog::default());
    set_link(Link::Off);
    Ok(())
}

// -- the catalog copy ----------------------------------------------------------------------------------------------

/// Bring the catalog copy up to date now (Settings' and the library's Sync now).
pub fn sync_now() {
    if staged() {
        return;
    }
    let (Some(key), Some(path)) = (lock(&shared().key).clone(), lock(&shared().path).clone()) else {
        return;
    };
    STOP.store(false, Ordering::Relaxed);
    std::thread::spawn(move || {
        if link().connected() {
            run_sync(BASE, &key, &path);
        } else {
            // (a key that couldn't be checked at the start: checked now)
            check(BASE, &key, &path);
        }
    });
}

pub fn syncing() -> bool {
    shared().syncing.load(Ordering::Acquire)
}

/// One sync, on the calling thread (never two at once): the copy is listed as it grows.
fn run_sync(base: &str, key: &str, path: &Path) {
    let s = shared();
    if s.syncing.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut cat = Catalog::load(path);
    *lock(&s.sync) = SyncNote::Running(cat.songs.len());
    let result = Client::with_base(base, key).and_then(|client| {
        qrs_feedforge::sync(
            &client,
            &mut cat,
            path,
            &SystemClock,
            Pace {
                stop: Some(&STOP),
                ..Pace::default()
            },
            &mut |p| match p {
                Progress::Songs(n) if !link().has_key() => *lock(&s.sync) = SyncNote::Running(n),
                Progress::Songs(n) => {
                    // (the page just saved, read back here: off the pages' thread)
                    publish(Catalog::load(path));
                    *lock(&s.sync) = SyncNote::Running(n);
                }
                Progress::Paused(d) => *lock(&s.sync) = SyncNote::Paused(d),
            },
        )
    });
    if !link().has_key() {
        // disconnected meanwhile: the copy this sync saved goes too
        let _ = std::fs::remove_file(path);
        *lock(&s.sync) = SyncNote::Idle;
        s.syncing.store(false, Ordering::Release);
        return;
    }
    publish(cat);
    *lock(&s.sync) = match result {
        Ok(o) => SyncNote::Done {
            changed: o.added_or_changed,
            removed: o.removed,
            whole: o.finished,
        },
        Err(Error::KeyRejected(_)) => {
            // the key ended: the copy stays, a new key is asked for
            set_link(Link::Rejected);
            SyncNote::Failed("FeedForge no longer accepts this key".into())
        }
        Err(e) => SyncNote::Failed(e.to_string()),
    };
    s.syncing.store(false, Ordering::Release);
}

// -- downloads -----------------------------------------------------------------------------------------------------

/// Every song download this start knows of (the downloads card keeps its own list of the ones it shows).
fn jobs() -> Vec<Arc<SongJob>> {
    lock(&JOBS).clone()
}

static JOBS: Mutex<Vec<Arc<SongJob>>> = Mutex::new(Vec::new());

/// The latest download of a catalog song, if one was started.
pub fn job_of(id: &str) -> Option<Arc<SongJob>> {
    lock(&JOBS).iter().rev().find(|j| j.song.id == id).cloned()
}

/// Download a catalog song into `dir` (a songs folder's FeedForge folder). It waits its turn; None when FeedForge
/// isn't connected. A song already on its way isn't started twice.
pub fn download(song: &Song, dir: &Path) -> Option<Arc<SongJob>> {
    if staged() || !link().connected() {
        return None;
    }
    if let Some(j) = job_of(&song.id)
        && !j.phase().finished()
    {
        return Some(j);
    }
    let job = SongJob::new(song.clone(), dir.to_path_buf(), SongPhase::Queued);
    lock(&JOBS).push(job.clone());
    lock(&shared().queue)
        .get_or_insert_with(|| Queue::new(PER_MINUTE))
        .push(job.clone());
    if !shared().working.swap(true, Ordering::AcqRel) {
        std::thread::spawn(|| work(BASE, Limits::default()));
    }
    Some(job)
}

/// The same song again (Retry).
pub fn again(job: &SongJob) -> Option<Arc<SongJob>> {
    download(&job.song, &job.dir)
}

fn now_secs() -> u64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs()
}

/// The downloads' one worker: each waiting song in turn, inside the limit a minute; it ends when none wait.
fn work(base: &str, limits: Limits) {
    let s = shared();
    loop {
        let (ready, waiting) = {
            let mut q = lock(&s.queue);
            match q.as_mut() {
                Some(q) => (q.ready(now_secs()), q.waiting()),
                None => (Vec::new(), 0),
            }
        };
        if ready.is_empty() {
            if waiting == 0 {
                s.working.store(false, Ordering::Release);
                // (one pushed just as this ended: carry on if nobody else took over)
                let more = lock(&s.queue).as_ref().is_some_and(|q| q.waiting() > 0);
                if !more || s.working.swap(true, Ordering::AcqRel) {
                    return;
                }
                continue;
            }
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        for job in ready {
            if job.cancel.load(Ordering::Relaxed) {
                continue;
            }
            let key = lock(&s.key).clone();
            let done = match key {
                Some(key) => fetch_one(base, &key, &job, limits),
                None => Err(Failure::plain("FeedForge isn't connected", false)),
            };
            match done {
                Ok(path) => {
                    job.set(SongPhase::Done(path));
                    s.rescan.store(true, Ordering::Release);
                }
                Err(_) if job.cancel.load(Ordering::Relaxed) => job.set(SongPhase::Cancelled),
                Err(f) => {
                    if let Some(wait) = f.wait {
                        // FeedForge's limit: nothing more is asked until then
                        if let Some(q) = lock(&s.queue).as_mut() {
                            q.limiter.block_until(now_secs() + wait);
                        }
                    }
                    if f.gone {
                        drop_listing(&job.song.id);
                    }
                    job.set(SongPhase::Failed {
                        why: f.why,
                        link: f.link,
                        again: f.again,
                    });
                }
            }
        }
    }
}

/// An error's words as a sentence: "The file's host answered 404."
fn sentence(e: impl std::fmt::Display) -> String {
    let s = e.to_string();
    let mut c = s.chars();
    match c.next() {
        Some(f) => format!("{}{}.", f.to_uppercase(), c.as_str().trim_end_matches('.')),
        None => s,
    }
}

struct Failure {
    why: String,
    link: Option<String>,
    again: bool,
    /// FeedForge said to wait this many seconds.
    wait: Option<u64>,
    /// The listing is gone from FeedForge.
    gone: bool,
}

impl Failure {
    fn plain(why: impl Into<String>, again: bool) -> Failure {
        Failure {
            why: why.into(),
            link: None,
            again,
            wait: None,
            gone: false,
        }
    }
}

/// One song: its link asked of FeedForge (with the key), then its file fetched from the host the link names
/// (without it), checked, and put in the folder.
fn fetch_one(base: &str, key: &str, job: &SongJob, limits: Limits) -> Result<PathBuf, Failure> {
    job.set(SongPhase::Asking);
    let link = Client::with_base(base, key)
        .and_then(|c| c.download_link(&job.song.id))
        .map_err(|e| match e {
            Error::Gone => Failure {
                gone: true,
                ..Failure::plain("This song is no longer on FeedForge.", false)
            },
            Error::RateLimited { wait } => Failure {
                wait: Some(wait.map(|w| w.as_secs()).unwrap_or(60).max(1)),
                ..Failure::plain("FeedForge's download limit is reached. Try later.", true)
            },
            Error::KeyRejected(_) => {
                set_link(Link::Rejected);
                Failure::plain("The access key ended: add a new one in Settings.", false)
            }
            e => Failure::plain(sentence(e), true),
        })?;
    let plan = download::plan(&link, limits).map_err(|e| match e {
        DownloadError::Unsupported(host) => Failure {
            link: Some(link.clone()),
            ..Failure::plain(format!("quickRS can't fetch from {host}."), false)
        },
        e => Failure::plain(sentence(e), false),
    })?;
    if job.cancel.load(Ordering::Relaxed) {
        return Err(Failure::plain("Cancelled", false));
    }
    job.set(SongPhase::Downloading);
    let progress = |got: u64, total: Option<u64>| {
        job.got.store(got, Ordering::Relaxed);
        if let Some(t) = total {
            job.total.store(t, Ordering::Relaxed);
        }
    };
    download::fetch(
        &plan,
        &job.dir,
        &stem_of(&job.song),
        limits,
        &progress,
        &job.cancel,
    )
    .map_err(|e| {
        let again = matches!(e, DownloadError::Broken(_) | DownloadError::HostSaid(_));
        let why = match &e {
            DownloadError::WebPage => "The host sent a web page, not the song. Try later.".to_string(),
            e => sentence(e),
        };
        Failure::plain(why, again || matches!(e, DownloadError::WebPage))
    })
}

/// A listing FeedForge says is gone leaves the list (the copy on disk loses it at the next sync).
fn drop_listing(id: &str) {
    let mut c = (*catalog()).clone();
    if c.remove(id) {
        publish(c);
    }
}

// -- screenshots -----------------------------------------------------------------------------------------------------

/// A made-up catalog (no real listing: the names are invented).
fn made_up() -> Catalog {
    let rows: [(&str, &str, &str, i64, f64, &str, &str, &[&str], u64); 12] = [
        (
            "Harbour Lights",
            "The Paper Kites Club",
            "Tidewater",
            2019,
            214.0,
            "E Standard",
            "mossback",
            &["lead", "rhythm", "bass"],
            27_700_000,
        ),
        (
            "Glass Orchard",
            "Nine Lanterns",
            "Glass Orchard",
            2021,
            187.0,
            "Drop D",
            "fretwise",
            &["lead", "bass"],
            19_400_000,
        ),
        (
            "Slow Meridian",
            "Calder & Wren",
            "Northing",
            2016,
            251.0,
            "Eb Standard",
            "mossback",
            &["lead", "rhythm"],
            31_200_000,
        ),
        (
            "Copper Summer",
            "The Paper Kites Club",
            "Tidewater",
            2019,
            198.0,
            "E Standard",
            "sixstring_sam",
            &["lead", "rhythm", "bass"],
            24_900_000,
        ),
        (
            "Copper Summer",
            "The Paper Kites Club",
            "Tidewater",
            2019,
            198.0,
            "E Standard",
            "lowendlou",
            &["bass"],
            11_800_000,
        ),
        (
            "Paper Tigers",
            "Hollow Atlas",
            "Small Hours",
            2023,
            172.0,
            "E Standard",
            "fretwise",
            &["lead", "rhythm", "bass"],
            22_300_000,
        ),
        (
            "Kestrel",
            "Nine Lanterns",
            "Glass Orchard",
            2021,
            233.0,
            "Drop D",
            "fretwise",
            &["lead", "rhythm", "bass"],
            29_100_000,
        ),
        (
            "Lowlands",
            "Marrow Street",
            "Lowlands",
            2012,
            305.0,
            "D Standard",
            "oldvalve",
            &["lead", "bass"],
            36_500_000,
        ),
        (
            "Ninth Wave",
            "Calder & Wren",
            "Northing",
            2016,
            226.0,
            "Eb Standard",
            "mossback",
            &["lead", "rhythm", "bass"],
            28_000_000,
        ),
        (
            "Static Bloom",
            "Hollow Atlas",
            "Small Hours",
            2023,
            164.0,
            "E Standard",
            "sixstring_sam",
            &["lead", "rhythm"],
            18_700_000,
        ),
        (
            "Quarter Past Blue",
            "Marrow Street",
            "Lowlands",
            2012,
            279.0,
            "D Standard",
            "oldvalve",
            &["lead", "rhythm", "bass"],
            33_900_000,
        ),
        (
            "Winter Radio",
            "Elm & Iron",
            "Winter Radio",
            2008,
            242.0,
            "E Standard",
            "lowendlou",
            &["lead", "bass"],
            26_200_000,
        ),
    ];
    let mut c = Catalog::default();
    c.put(
        rows.iter()
            .enumerate()
            .map(|(i, r)| Song {
                id: format!("made{:04}up", i + 1),
                title: r.0.into(),
                artist: r.1.into(),
                album: r.2.into(),
                year: Some(r.3),
                duration_sec: Some(r.4),
                tuning: r.5.into(),
                chart_author: r.6.into(),
                uploader: r.6.into(),
                parts: r.7.iter().map(|p| p.to_string()).collect(),
                stems: vec!["guitar".into(), "bass".into(), "drums".into(), "vocals".into()],
                file_size_bytes: Some(r.8),
                created_at: format!("2026-11-{:02}T12:00:00.000Z", 28 - i),
                updated_at: format!("2026-11-{:02}T12:00:00.000Z", 28 - i),
                ..Default::default()
            })
            .collect(),
    );
    c.sync.walk_done = true;
    c
}

/// The made-up listing a screenshot shows as downloaded already.
pub const STAGED_HAVE: &str = "made0003up";

/// Screenshots: FeedForge as a shot shows it, by the shot's name ("70f_feedforge_<what>": off, notice, wrong,
/// connected, expiring, expired, syncing, library, search, downloads, downloads_failed, downloads_done); every other
/// shot has it as the config says, with nothing connected. Nothing here asks FeedForge or the credential store.
pub fn stage_shot(name: &str) {
    let s = shared();
    lock(&JOBS).clear();
    *lock(&s.queue) = None;
    *lock(&s.said) = None;
    *lock(&s.sync) = SyncNote::Idle;
    let Some(what) = name.strip_prefix("70f_feedforge_") else {
        if s.staged.swap(false, Ordering::Relaxed) {
            publish(Catalog::default());
            set_link(Link::Off);
        }
        return;
    };
    s.staged.store(true, Ordering::Relaxed);
    let what = what.split('-').next().unwrap_or("");
    s.staged_off.store(what == "off", Ordering::Relaxed);
    let account = |ends: &str| Account {
        username: "ada_plays".into(),
        display_name: "Ada".into(),
        expires_at: ends.into(),
        scopes: vec!["catalog:read".into(), "feedpaks:download".into()],
    };
    let far = (today() + chrono::Duration::days(300)).format("%Y-%m-%dT00:00:00.000Z");
    let near = (today() + chrono::Duration::days(20)).format("%Y-%m-%dT00:00:00.000Z");
    let on = |ends: String| Link::On {
        account: account(&ends),
        hint: "ffp_\u{2026}a1b2".into(),
    };
    publish(made_up());
    match what {
        "off" | "notice" => {
            publish(Catalog::default());
            set_link(Link::Off);
        }
        "wrong" => {
            publish(Catalog::default());
            set_link(Link::Off);
            *lock(&s.said) = Some(
                "FeedForge didn't accept that key. Nothing was saved. A key is made on feedforge.org, under \
                 Profile \u{203a} Connected apps."
                    .into(),
            );
        }
        "expiring" => set_link(on(near.to_string())),
        "expired" => {
            set_link(Link::Rejected);
            *lock(&s.sync) = SyncNote::Failed("FeedForge no longer accepts this key".into());
        }
        "syncing" => {
            set_link(on(far.to_string()));
            *lock(&s.sync) = SyncNote::Running(1_250);
        }
        _ => {
            set_link(on(far.to_string()));
            *lock(&s.sync) = SyncNote::Done {
                changed: 12,
                removed: 0,
                whole: true,
            };
        }
    }
    if what.starts_with("downloads") || what == "library" || what == "search" {
        let cat = catalog();
        let song = |i: usize| cat.songs.values().nth(i).cloned().unwrap_or_default();
        let dir = PathBuf::from(FOLDER);
        let add = |i: usize, phase: SongPhase, got: u64| {
            let j = SongJob::staged(song(i), phase, got);
            lock(&JOBS).push(j.clone());
            crate::downloads::start_song(j);
        };
        match what {
            "downloads_failed" => {
                add(
                    7,
                    SongPhase::Failed {
                        why: "quickRS can't fetch from www.mediafire.com.".into(),
                        link: Some("https://www.mediafire.com/".into()),
                        again: false,
                    },
                    0,
                );
                add(
                    2,
                    SongPhase::Failed {
                        why: "The host sent a web page, not the song. Try later.".into(),
                        link: None,
                        again: true,
                    },
                    0,
                );
            }
            "downloads_done" => add(0, SongPhase::Done(dir.join("x.feedpak")), 27_700_000),
            _ => {
                add(0, SongPhase::Downloading, 11_900_000);
                add(1, SongPhase::Asking, 0);
                add(5, SongPhase::Queued, 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use qrs_feedforge::MemoryStore;

    use super::*;

    /// A stand-in for FeedForge on this computer: answers `/api/v1/me`, an empty catalog and no removals, and
    /// counts what it was asked.
    fn server(accept: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let line = req.lines().next().unwrap_or("").to_string();
                let ok = req
                    .to_lowercase()
                    .contains(&format!("authorization: bearer {accept}"));
                log.lock().unwrap().push(line.clone());
                let (status, body) = if !ok {
                    (
                        "401 Unauthorized",
                        r#"{"ok":false,"error":"A valid FeedForge app token is required."}"#.to_string(),
                    )
                } else if line.contains("/api/v1/me") {
                    (
                        "200 OK",
                        r#"{"ok":true,"data":{"user":{"id":"u1","username":"ada_plays","displayName":"Ada","role":"user"},"token":{"scopes":["catalog:read"],"expiresAt":"2027-01-15T00:00:00.000Z","lastUsedAt":null}}}"#
                            .to_string(),
                    )
                } else {
                    (
                        "200 OK",
                        r#"{"ok":true,"data":[],"pagination":{"limit":50,"nextCursor":null,"hasMore":false}}"#
                            .to_string(),
                    )
                };
                let _ = write!(
                    s,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (base, seen)
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("qrs-app-ff-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    // (the account is one for the whole process: one test walks it all, so tests running at once don't meet)
    #[test]
    fn an_account_comes_and_goes() {
        let (base, seen) = server("ffp_good_key_0123");
        let dir = temp("account");
        let path = dir.join(CATALOG_FILE);
        let cfg = Config::load(dir.join("config.json"));

        // off (the default): the start asks nothing and reads no key
        assert!(!on(&cfg));
        start(&cfg, &dir, true);
        std::thread::sleep(Duration::from_millis(150));
        assert!(seen.lock().unwrap().is_empty(), "off must ask FeedForge nothing");
        assert_eq!(link(), Link::Off);
        assert!(!listed(&cfg));

        // on, but no key stored: still nothing asked
        let store = MemoryStore::default();
        assert!(!resume(&store, &base, &path));
        assert!(seen.lock().unwrap().is_empty());

        STOP.store(false, Ordering::Relaxed);
        // a wrong key: said so, and nothing kept
        let said = try_connect(&store, &base, "ffp_wrong", &path).unwrap_err();
        assert!(
            said.contains("didn't accept") && said.contains("Nothing was saved"),
            "{said}"
        );
        assert_eq!(store.get(), None);
        assert!(!path.exists());

        // the right key: kept in the store only, the account named, the catalog synced
        try_connect(&store, &base, " ffp_good_key_0123\n", &path).unwrap();
        assert_eq!(store.get().as_deref(), Some("ffp_good_key_0123"));
        match link() {
            Link::On { account, hint } => {
                assert_eq!(account.display_name, "Ada");
                assert_eq!(hint, "ffp_\u{2026}0123");
            }
            l => panic!("{l:?}"),
        }
        assert!(
            matches!(sync_state(), SyncNote::Done { whole: true, .. }),
            "{:?}",
            sync_state()
        );
        assert!(path.exists());
        for f in std::fs::read_dir(&dir).unwrap().flatten() {
            let text = std::fs::read_to_string(f.path()).unwrap_or_default();
            assert!(
                !text.contains("ffp_good_key_0123"),
                "the key is in {:?}",
                f.path()
            );
        }

        // the next start: the stored key is checked and the copy brought up to date
        let before = seen.lock().unwrap().len();
        assert!(resume(&store, &base, &path));
        assert!(link().connected());
        assert!(seen.lock().unwrap().len() > before);

        // a key FeedForge accepts no more: the copy stays listed, a new key is asked for
        let (other, _) = server("ffp_another");
        assert!(resume(&store, &other, &path));
        assert_eq!(link(), Link::Rejected);
        assert!(link().has_key() && !link().connected());

        // disconnect: the key and the copy go
        forget(&store, Some(&path)).unwrap();
        assert_eq!(store.get(), None);
        assert!(!path.exists());
        assert_eq!(link(), Link::Off);
        assert!(catalog().songs.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_key_is_warned_about_before_it_ends() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let acc = |ends: &str| Account {
            expires_at: ends.into(),
            ..Default::default()
        };
        assert_eq!(
            key_ends("2026-12-21T09:30:00.000Z", today),
            Some(("2026-12-21".into(), 20))
        );
        assert_eq!(
            key_warning(&acc("2026-12-21T09:30:00.000Z"), today).as_deref(),
            Some("The access key ends in 20 days, on 2026-12-21")
        );
        assert_eq!(key_warning(&acc("2027-06-01T00:00:00.000Z"), today), None);
        assert_eq!(
            key_warning(&acc("2026-12-31T00:00:00.000Z"), today).map(|w| w.contains("30 days")),
            Some(true)
        );
        assert!(
            key_warning(&acc("2026-11-30T00:00:00.000Z"), today)
                .unwrap()
                .contains("ended on 2026-11-30")
        );
        assert_eq!(key_warning(&acc(""), today), None);
        assert_eq!(key_hint(" ffp_abcdefa1b2 "), "ffp_\u{2026}a1b2");
        assert_eq!(
            sentence(DownloadError::HostSaid(404)),
            "The file's host answered 404."
        );
    }
}
