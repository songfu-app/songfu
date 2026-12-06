//! The song engine in the app (new in this fork): jobs that make a song from an audio file with stems and a beat
//! grid, or find the beats of a song that has none (`qrs_engine`, the Python service in `engine/`). Each job is
//! followed on a thread of its own and shown on a card at the bottom right of every page: what it is doing, how far
//! along, Cancel; then what it made, or why not.
//!
//! An import goes to a worker (the engine on another machine you own, `qrs_engine::worker`) when one is paired and
//! answering: the audio is sent there, the song is made and brought back, and the worker keeps neither. When it
//! doesn't answer, the job runs on this computer's engine and the card says so; with no engine at all, the song is
//! added as a plain play-along (`crate::addsong`). Finding beats always runs on this computer's engine.
//!
//! A local job names files by path and nothing is uploaded. Nothing ever goes to a machine you didn't pair.
//!
//! config.json: `engine_url` (where this computer's engine answers; its usual address unless set), `engine_dir`
//! (the folder holding the engine, for Start), `engine_worker` (the paired worker's address; its token is in the
//! system's credential store, never in a file).

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use qrs_engine::tokens::TokenStore;
use qrs_engine::worker::Worker;
use qrs_engine::{Client, Health, ImportOptions, Job, State};
use qrs_library::Config;
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle, interact};

pub const KEY_URL: &str = "engine_url";
pub const KEY_DIR: &str = "engine_dir";
pub const KEY_WORKER: &str = "engine_worker";
/// The model chosen for a step (absent: the engine's default, which always allows commercial use).
pub const KEY_STEM_MODEL: &str = "engine_stem_model";
pub const KEY_BEAT_MODEL: &str = "engine_beat_model";
pub const KEY_CHORD_MODEL: &str = "engine_chord_model";
/// config.json: the model that writes the notes, and a MuScriptor server's address (new in this fork).
pub const KEY_NOTES_MODEL: &str = "engine_notes_model";
pub const KEY_MUSCRIPTOR: &str = "muscriptor_url";
/// The ids of models licensed for non-commercial use only that the person agreed to use.
pub const KEY_NONCOMMERCIAL_OK: &str = "engine_noncommercial_ok";

/// How long a finished job stays on the card (a failure stays until it's dismissed).
const DONE_FOR: Duration = Duration::from_secs(20);
const CANCELLED_FOR: Duration = Duration::from_secs(4);
/// The most rows on the card.
const ROWS: usize = 3;

/// What a job is for.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A song from an audio file, into a songs folder (both kept, for Add as a copy).
    Import { file: PathBuf, dir: PathBuf },
    /// The beats of a song that exists (the pack's path, for putting them back).
    Beats(PathBuf),
    /// A song's own beats put back.
    BeatsUndo,
    /// The chords of a song that exists, found from its recording.
    Chords,
    /// The notes of a song's stems written as parts (the pack's path).
    Transcribe(PathBuf),
    /// A song found online: its audio is downloaded, then it is made like any other (kept for Add as a copy).
    Online {
        hit: qrs_engine::Hit,
        dir: PathBuf,
        keep: PathBuf,
    },
}

/// Where a job is, as the card draws it.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Asked for, not yet answered by an engine.
    Starting,
    Going {
        step: String,
        progress: f32,
        queued: bool,
        /// Where it is running, when that needs saying ("on the worker").
        place: String,
    },
    Done {
        message: String,
    },
    /// A song of this name is in the songs folder: nothing was made (Add as a copy makes a second one).
    AlreadyThere,
    Failed(String),
    Cancelled,
}

impl Phase {
    pub fn finished(&self) -> bool {
        matches!(
            self,
            Phase::Done { .. } | Phase::AlreadyThere | Phase::Failed(_) | Phase::Cancelled
        )
    }
}

struct Tracked {
    id: u64,
    kind: Kind,
    /// The song's name, as the card shows it.
    name: String,
    phase: Arc<Mutex<Phase>>,
    cancel: Arc<AtomicBool>,
    ended: Option<Instant>,
}

/// A job as it is now (a copy, for drawing).
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    pub phase: Phase,
}

impl View {
    /// The small caps over the name.
    pub fn stage(&self) -> String {
        match (&self.phase, &self.kind) {
            (Phase::Starting, _) => "STARTING".into(),
            (Phase::Going { queued: true, .. }, _) => "WAITING ITS TURN".into(),
            (Phase::Going { step, .. }, _) => step.to_uppercase(),
            (Phase::Done { .. }, Kind::Import { .. } | Kind::Online { .. }) => "ADDED TO YOUR LIBRARY".into(),
            (Phase::Done { .. }, Kind::Beats(_)) => "BEATS FOUND".into(),
            (Phase::Done { .. }, Kind::BeatsUndo) => "ITS OWN BEATS ARE BACK".into(),
            (Phase::Done { .. }, Kind::Chords) => "CHORDS FOUND".into(),
            (Phase::Done { .. }, Kind::Transcribe(_)) => "NOTES WRITTEN".into(),
            (Phase::AlreadyThere, _) => "ALREADY IN YOUR LIBRARY".into(),
            (Phase::Failed(_), _) => "DIDN'T WORK".into(),
            (Phase::Cancelled, _) => "CANCELLED".into(),
        }
    }

    /// The line under the name.
    pub fn line(&self) -> String {
        match &self.phase {
            Phase::Starting => "Asking the song engine\u{2026}".into(),
            Phase::Going { queued: true, .. } => "One job at a time: this one is next.".into(),
            Phase::Going { progress, place, .. } => {
                let pc = format!("{}%", (progress * 100.0).round() as u32);
                if place.is_empty() {
                    pc
                } else {
                    format!("{pc}  \u{b7}  {place}")
                }
            }
            Phase::Done { message } => message.clone(),
            Phase::AlreadyThere => "Nothing was changed.".into(),
            Phase::Failed(why) => why.clone(),
            Phase::Cancelled => "Cancelled: nothing was kept.".into(),
        }
    }

    /// The bar: None for none, Some(None) for one with no amount yet, Some(Some(f)) for f of the way.
    pub fn bar(&self) -> Option<Option<f32>> {
        match &self.phase {
            Phase::Starting => Some(None),
            Phase::Going { queued: true, .. } => None,
            Phase::Going { progress, .. } => Some(Some(*progress)),
            _ => None,
        }
    }
}

static JOBS: Mutex<Vec<Tracked>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);
/// A job made or changed a song: the library reads its folders again.
static RESCAN: AtomicBool = AtomicBool::new(false);
/// The engine process this app started, if it did.
static CHILD: Mutex<Option<Child>> = Mutex::new(None);

fn jobs() -> std::sync::MutexGuard<'static, Vec<Tracked>> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where this computer's engine answers.
pub fn base(cfg: &Config) -> String {
    let url = cfg.str(KEY_URL, qrs_engine::LOCAL);
    if url.trim().is_empty() {
        qrs_engine::LOCAL.into()
    } else {
        url
    }
}

/// Is this computer's engine answering, and what does it have? (Asked there and then: a local address answers
/// or refuses at once.)
pub fn health(cfg: &Config) -> Result<Health, String> {
    Client::at(&base(cfg))
        .map_err(|e| e.to_string())?
        .health()
        .map_err(|e| e.to_string())
}

/// This computer's engine is answering with the models an import needs.
pub fn ready(cfg: &Config) -> bool {
    health(cfg).is_ok_and(|h| h.missing.is_empty())
}

/// The system's credential store, where a worker's token is kept.
pub fn tokens() -> impl TokenStore {
    qrs_engine::tokens::Keychain
}

/// True once after a job made or changed a song.
pub fn take_rescan() -> bool {
    RESCAN.swap(false, Ordering::AcqRel)
}

fn phase_of(job: &Job, place: &str) -> Phase {
    match job.state {
        State::Queued | State::Running => Phase::Going {
            step: job.step.clone(),
            progress: job.progress.clamp(0.0, 1.0),
            queued: job.state == State::Queued,
            place: place.to_string(),
        },
        State::Done => Phase::Done {
            message: job.message.clone(),
        },
        // (an import never overwrites: the engine says "already", and the card offers a copy)
        State::Failed if job.kind == "import" && job.message.contains("already") => Phase::AlreadyThere,
        State::Failed => Phase::Failed(job.message.clone()),
        State::Cancelled => Phase::Cancelled,
    }
}

/// A job's own thread: where it writes what the card shows, and reads whether it was cancelled.
struct Handle {
    phase: Arc<Mutex<Phase>>,
    cancel: Arc<AtomicBool>,
    ctx: egui::Context,
    /// For the usage counts: the job's kind (None: not counted), when it was asked for, whether a step ran on the
    /// worker, and whether its end has been counted.
    job: Option<&'static str>,
    asked: Instant,
    on_worker: std::cell::Cell<bool>,
    counted: std::cell::Cell<bool>,
    /// The part of the job's whole that the step now running fills: (where it starts, how much of it). A job of
    /// two stages (a download, then the song made from it) gives each its share of the bar.
    window: std::cell::Cell<(f32, f32)>,
}

impl Handle {
    fn set(&self, p: Phase) {
        let p = match p {
            Phase::Going {
                step,
                progress,
                queued,
                place,
            } => {
                let (lo, span) = self.window.get();
                Phase::Going {
                    step,
                    progress: (lo + span * progress).clamp(0.0, 1.0),
                    queued,
                    place,
                }
            }
            p => p,
        };
        // (the last step's place wins: a job the worker didn't answer runs here, and counts as here)
        if let Phase::Going { place, .. } = &p {
            self.on_worker.set(place.contains("worker"));
        }
        if p.finished()
            && !self.counted.replace(true)
            && let Some(job) = self.job
        {
            push_outcome(outcome(job, &p, self.asked.elapsed(), self.on_worker.get()));
        }
        *self.phase.lock().unwrap_or_else(|e| e.into_inner()) = p;
        self.ctx.request_repaint();
    }

    fn now(&self) -> Phase {
        self.phase.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn going(&self, step: &str, progress: f32, place: &str) {
        self.set(Phase::Going {
            step: step.into(),
            progress: progress.clamp(0.0, 1.0),
            queued: false,
            place: place.into(),
        });
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

// -- usage counts: how jobs end ---------------------------------------------------------------------------------------

/// How a job ended, for the anonymous usage counts (`engine job finished`): its kind, how it ended, a kind of error
/// from a fixed list, rounded seconds, and whether it ran on the worker. Never the song's name, a path or the
/// error's own words.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub job: &'static str,
    pub result: &'static str,
    pub error: Option<&'static str>,
    pub seconds: u64,
    pub on_worker: bool,
}

/// Ended jobs not yet sent (the app takes them each frame); capped, so nothing grows when nobody takes them.
static OUTCOMES: Mutex<Vec<Outcome>> = Mutex::new(Vec::new());

fn push_outcome(o: Outcome) {
    let mut v = lock(&OUTCOMES);
    if v.len() < 50 {
        v.push(o);
    }
}

/// The jobs that have ended since the last call.
pub fn take_outcomes() -> Vec<Outcome> {
    std::mem::take(&mut *lock(&OUTCOMES))
}

/// A job's kind as counted (putting a song's own beats back is not counted).
fn job_name(kind: &Kind) -> Option<&'static str> {
    match kind {
        Kind::Import { .. } => Some("import"),
        Kind::Online { .. } => Some("online"),
        Kind::Beats(_) => Some("beats"),
        Kind::Chords => Some("chords"),
        Kind::Transcribe(_) => Some("notes"),
        Kind::BeatsUndo => None,
    }
}

fn outcome(job: &'static str, phase: &Phase, took: Duration, on_worker: bool) -> Outcome {
    let (result, error) = match phase {
        Phase::Done { .. } => ("ok", None),
        Phase::AlreadyThere => ("already_there", None),
        Phase::Cancelled => ("cancelled", None),
        Phase::Failed(why) => ("failed", Some(error_kind(why))),
        Phase::Starting | Phase::Going { .. } => ("unknown", None),
    };
    Outcome {
        job,
        result,
        error,
        // (rounded to 5 seconds: the exact time adds nothing and makes an install's events more distinctive)
        seconds: (took.as_secs() + 2) / 5 * 5,
        on_worker,
    }
}

/// A failure's kind, from a fixed list, read from the words the card shows. Unmatched is `other`; the words
/// themselves never leave this computer.
pub fn error_kind(why: &str) -> &'static str {
    let w = why.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|x| w.contains(x));
    if has(&["out of memory", "outofmemory", "not enough memory"]) {
        "out_of_memory"
    } else if has(&["ffmpeg"]) {
        "no_ffmpeg"
    } else if has(&["needs the song engine"]) {
        "no_engine"
    } else if has(&["isn't this computer's own address"]) {
        "not_local"
    } else if has(&[
        "isn't answering",
        "stopped answering",
        "didn't reach the worker",
        "didn't come back",
    ]) {
        "unreachable"
    } else if has(&["timed out", "timeout"]) {
        "timeout"
    } else if has(&["couldn't be read as audio", "no audio in it"]) {
        "bad_audio"
    } else if has(&["download"]) {
        "download"
    } else if has(&["made no sense"]) {
        "malformed"
    } else {
        "other"
    }
}

/// Put a job on the card and run `work` for it on a thread of its own.
fn spawn(kind: Kind, name: String, ctx: egui::Context, work: impl FnOnce(&Handle) + Send + 'static) -> u64 {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let job = job_name(&kind);
    let phase = Arc::new(Mutex::new(Phase::Starting));
    let cancel = Arc::new(AtomicBool::new(false));
    jobs().push(Tracked {
        id,
        kind,
        name,
        phase: phase.clone(),
        cancel: cancel.clone(),
        ended: None,
    });
    std::thread::spawn(move || {
        work(&Handle {
            phase,
            cancel,
            ctx,
            window: std::cell::Cell::new((0.0, 1.0)),
            job,
            asked: Instant::now(),
            on_worker: std::cell::Cell::new(false),
            counted: std::cell::Cell::new(false),
        })
    });
    id
}

/// Follow a job on this computer's engine to its end. `place`: where it runs, when that needs saying.
fn follow_local(h: &Handle, client: &Client, mut job: Job, place: &str) {
    let mut asked_cancel = false;
    let mut misses = 0;
    loop {
        h.set(phase_of(&job, place));
        take_notes(&job);
        if job.state.finished() {
            if job.state == State::Done {
                RESCAN.store(true, Ordering::Release);
            }
            let _ = client.forget(&job.id);
            return;
        }
        if h.cancelled() && !asked_cancel {
            asked_cancel = true;
            let _ = client.cancel(&job.id);
        }
        std::thread::sleep(Duration::from_millis(250));
        match client.job(&job.id) {
            Ok(j) => {
                job = j;
                misses = 0;
            }
            Err(e) => {
                // (the engine was stopped under the job: said after a few tries, not at the first hiccup)
                misses += 1;
                if misses >= 8 {
                    return h.set(Phase::Failed(format!(
                        "The song engine stopped answering ({e}). What it was making was not kept."
                    )));
                }
            }
        }
    }
}

/// An error's words as a sentence.
fn sentence(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => format!("{}{}.", f.to_uppercase(), c.as_str().trim_end_matches('.')),
        None => String::new(),
    }
}

/// A name for a second copy of a song that is there: "Artist - Title (2).feedpak".
fn copy_name(dir: &Path, name: &str) -> String {
    let stem = name.trim_end_matches(".feedpak");
    (2..)
        .map(|n| format!("{stem} ({n}).feedpak"))
        .find(|n| !dir.join(n).exists())
        .unwrap_or_else(|| name.to_string())
}

/// An import on the worker: the audio sent, the job followed, the song brought back, the worker told to forget.
/// `Err` only when the worker couldn't be reached at the start (the caller then runs it here).
fn import_on_worker(
    h: &Handle,
    w: &Worker,
    file: &Path,
    dir: &Path,
    options: &ImportOptions,
) -> Result<(), &'static str> {
    let copy = options.copy;
    let place = "on the worker";
    // (asked before a byte is sent: a worker that is off answers nothing, and the job runs here)
    let health = w.health().map_err(|e| match e {
        qrs_engine::Error::Refused { status: 401, .. } => "the worker doesn't know this computer any more",
        _ => "the worker isn't answering",
    })?;
    if !health.missing.is_empty() {
        h.set(Phase::Failed(format!(
            "The worker was installed without its models ({} missing). Settings \u{203a} Library has the command \
             that installs them.",
            qrs_engine::model_names(&health.missing)
        )));
        return Ok(());
    }
    // a song of this name here already: said before the audio travels (the worker can't know)
    if !copy && qrs_library::audio_pack::pack_path(file, dir).exists() {
        h.set(Phase::AlreadyThere);
        return Ok(());
    }
    h.going("Sending the audio", 0.0, place);
    let upload = match w.upload(file, &|sent, size| {
        h.going(
            "Sending the audio",
            0.08 * sent as f32 / size.max(1) as f32,
            place,
        )
    }) {
        Ok(u) => u,
        Err(e) => {
            h.set(Phase::Failed(sentence(&format!(
                "the audio didn't reach the worker: {e}"
            ))));
            return Ok(());
        }
    };
    // (a copy is named on this computer when the song comes back: the worker has no songs folder to look in)
    let sent = ImportOptions {
        copy: false,
        ..options.clone()
    };
    let mut job = match w.import(&upload, &sent) {
        Ok(j) => j,
        Err(e) => {
            h.set(Phase::Failed(sentence(&e.to_string())));
            return Ok(());
        }
    };
    let mut asked_cancel = false;
    let mut misses = 0;
    while !job.state.finished() {
        h.set(match phase_of(&job, place) {
            Phase::Going {
                step,
                progress,
                queued,
                place,
            } => Phase::Going {
                step,
                progress: 0.08 + 0.82 * progress,
                queued,
                place,
            },
            p => p,
        });
        if h.cancelled() && !asked_cancel {
            asked_cancel = true;
            let _ = w.cancel(&job.id);
        }
        std::thread::sleep(Duration::from_millis(250));
        match w.job(&job.id) {
            Ok(j) => {
                job = j;
                misses = 0;
            }
            Err(e) => {
                misses += 1;
                if misses >= 8 {
                    h.set(Phase::Failed(format!(
                        "The worker stopped answering ({e}). Nothing was brought back."
                    )));
                    return Ok(());
                }
            }
        }
    }
    if job.state != State::Done {
        h.set(phase_of(&job, place));
        let _ = w.forget(&job.id);
        return Ok(());
    }
    h.going("Bringing the song back", 0.9, place);
    let named = job.result["pack_name"]
        .as_str()
        .unwrap_or("Song.feedpak")
        .to_string();
    let name = if copy && dir.join(&named).exists() {
        copy_name(dir, &named)
    } else {
        named
    };
    let got = w.collect(&job.id, &name, dir, &|n, total| {
        let f = total.map(|t| n as f32 / t.max(1) as f32).unwrap_or(0.5);
        h.going("Bringing the song back", 0.9 + 0.1 * f, place);
    });
    // (collected or not, the worker keeps nothing of it)
    let _ = w.forget(&job.id);
    match got {
        Ok(pack) => {
            RESCAN.store(true, Ordering::Release);
            h.set(Phase::Done {
                message: format!(
                    "Added {}, made on the worker",
                    pack.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default()
                ),
            });
        }
        Err(qrs_engine::Error::Refused { status: 409, .. }) => h.set(Phase::AlreadyThere),
        Err(e) => h.set(Phase::Failed(sentence(&format!(
            "the song didn't come back: {e}"
        )))),
    }
    Ok(())
}

/// An import on its way: on the paired worker when it answers, else on this computer's engine, else (no engine
/// at all) as a plain play-along.
fn run_import(
    h: &Handle,
    worker: Option<(String, String)>,
    base: &str,
    file: &Path,
    dir: &Path,
    options: &ImportOptions,
) {
    let copy = options.copy;
    let mut place = String::new();
    if let Some((address, token)) = worker {
        match Worker::at(&address, &token) {
            Ok(w) => match import_on_worker(h, &w, file, dir, options) {
                Ok(()) => return,
                Err(why) => place = format!("on this computer: {why}"),
            },
            Err(e) => return h.set(Phase::Failed(sentence(&e.to_string()))),
        }
    }
    let local = Client::at(base)
        .ok()
        .filter(|c| c.health().is_ok_and(|x| x.missing.is_empty()));
    match local {
        Some(client) => match client.import(&file.to_string_lossy(), &dir.to_string_lossy(), options) {
            Ok(job) => follow_local(h, &client, job, &place),
            Err(e) => h.set(Phase::Failed(sentence(&e.to_string()))),
        },
        None if copy => h.set(Phase::Failed(
            "A second copy needs the song engine: start it in Settings \u{203a} Library.".into(),
        )),
        // no engine anywhere: the song as a plain play-along, and said so
        None => match crate::addsong::add(file, dir) {
            Ok(_) => {
                RESCAN.store(true, Ordering::Release);
                h.set(Phase::Done {
                    message: "Added as a plain play-along: no song engine was answering".into(),
                });
            }
            Err(e) if e.contains("already") => h.set(Phase::AlreadyThere),
            Err(e) => h.set(Phase::Failed(e)),
        },
    }
}

/// Make a song from an audio file: on the paired worker when it answers, else on this computer's engine, else
/// (no engine at all) as a plain play-along. `copy`: a song of this name is there, and a second one is wanted.
pub fn import(cfg: &Config, file: &Path, songs_dir: &Path, copy: bool, ctx: egui::Context) -> u64 {
    import_with(cfg, worker_of(cfg, &tokens()), file, songs_dir, copy, ctx)
}

/// `import`, with the worker (its address and token) given.
fn import_with(
    cfg: &Config,
    worker: Option<(String, String)>,
    file: &Path,
    songs_dir: &Path,
    copy: bool,
    ctx: egui::Context,
) -> u64 {
    let name = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let base = base(cfg);
    let options = import_options(cfg, copy);
    let (file, dir) = (file.to_path_buf(), songs_dir.to_path_buf());
    let kind = Kind::Import {
        file: file.clone(),
        dir: dir.clone(),
    };
    spawn(kind, name, ctx, move |h| {
        run_import(h, worker, &base, &file, &dir, &options)
    })
}

/// Where songs found online are downloaded to, before they are made into songs (inside quickRS's data folder).
pub fn online_dir(data_root: &Path) -> PathBuf {
    data_root.join("online")
}

/// The engine installed from Settings, when that is the one this app starts.
pub fn managed(cfg: &Config) -> Option<crate::engineinstall::Installed> {
    use crate::engineinstall as install;
    engine_dir(cfg)
        .filter(|d| install::is_installed_engine(d))
        .and_then(|_| install::installed(&install::home(cfg)))
}

/// The engine installed from Settings has no online part (it is installed when asked for, not before).
pub fn lacks_online_part(cfg: &Config) -> bool {
    managed(cfg).is_some_and(|i| !i.has("online"))
}

/// The engine's reason is the one a site that changed gives: the search or the audio was refused, which a newer
/// yt-dlp usually mends. (The engine's own words: `engine/src/songengine/online.py`.)
pub fn site_changed(why: &str) -> bool {
    why.contains("didn't give the audio") || why.contains("didn't answer the search")
}

/// Update the online part, then download `hit` again: the engine starts again with the newer yt-dlp, with no
/// restart of SongFu.
fn update_online_then_add(cfg: &Config, hit: &qrs_engine::Hit, dir: &Path, keep: &Path, ctx: egui::Context) {
    use crate::engineinstall::{self as install, Job};
    install_job(cfg, Job::UpdateOnline, None, ctx.clone());
    let (cfg, hit, dir, keep) = (cfg.clone(), hit.clone(), dir.to_path_buf(), keep.to_path_buf());
    std::thread::spawn(move || {
        while install::working() {
            std::thread::sleep(Duration::from_millis(200));
        }
        if install::phase() == install::Phase::Done(Job::UpdateOnline) {
            install::take_finished();
            if wait_online(&cfg, Duration::from_secs(120)).is_none() {
                add_online(&cfg, &hit, &dir, &keep, false, ctx);
            }
        }
    });
}

/// Can this computer's engine search and download? `Err` says what to do when it can't.
pub fn online_ready(cfg: &Config) -> Result<(), String> {
    match health(cfg) {
        Ok(h) if h.online => Ok(()),
        Ok(_) => Err(
            "The song engine on this computer is running without its online part. Started by hand, it needs \
             uv sync --extra online in its folder; installed from Settings, open Find a song online again to \
             install the part."
                .into(),
        ),
        Err(_) => Err(
            "Finding songs online needs the song engine on this computer. Start it in Settings \u{203a} Library."
                .into(),
        ),
    }
}

/// Find online with no engine answering here: start this computer's engine when the app can (it knows the engine's
/// folder, and the engine's address is on this computer). False when it can't, or the start failed: say why instead.
/// A paired worker makes the song, but the search and the download are always this computer's.
pub fn start_for_online(cfg: &Config) -> bool {
    if health(cfg).is_ok() || !is_here(&base(cfg)) {
        return false;
    }
    engine_dir(cfg).is_some_and(|dir| start_engine(&dir, &base(cfg), wants_yourmt3(cfg)).is_ok())
}

/// An engine address on this computer.
pub fn is_here(base: &str) -> bool {
    let rest = base.split_once("://").map_or(base, |(_, r)| r);
    ["127.0.0.1", "localhost", "[::1]"].iter().any(|h| {
        rest.strip_prefix(h)
            .is_some_and(|after| after.is_empty() || after.starts_with([':', '/']))
    })
}

/// Wait for this computer's engine to answer with its online part, up to `limit`: None when it does, else why not
/// (what `online_ready` says when the time is up).
pub fn wait_online(cfg: &Config, limit: Duration) -> Option<String> {
    let until = Instant::now() + limit;
    loop {
        match online_ready(cfg) {
            Ok(()) => return None,
            Err(why) if Instant::now() >= until => return Some(why),
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

/// Search a site for words, on this computer's engine. Blocks for a second or two: call it off the UI thread.
pub fn search(base: &str, query: &str, site: &str) -> Result<Vec<qrs_engine::Hit>, String> {
    Client::at(base)
        .and_then(|c| c.search(query, site, 12))
        .map_err(|e| sentence(&e.to_string()))
}

/// Add a song found online: its audio is downloaded by this computer's engine into `keep`, then made into a
/// song like any audio file (on the worker when one is paired), and the download is deleted.
pub fn add_online(
    cfg: &Config,
    hit: &qrs_engine::Hit,
    songs_dir: &Path,
    keep: &Path,
    copy: bool,
    ctx: egui::Context,
) -> u64 {
    let worker = worker_of(cfg, &tokens());
    let base = base(cfg);
    let mut options = import_options(cfg, copy);
    let (hit, dir, keep) = (hit.clone(), songs_dir.to_path_buf(), keep.to_path_buf());
    let kind = Kind::Online {
        hit: hit.clone(),
        dir: dir.clone(),
        keep: keep.clone(),
    };
    spawn(kind, hit.title.clone(), ctx, move |h| {
        let client = match Client::at(&base) {
            Ok(c) => c,
            Err(e) => return h.set(Phase::Failed(sentence(&e.to_string()))),
        };
        // (asked before anything is fetched: a download is in a form only the engine's models path can read)
        let makes_songs = worker.is_some() || client.health().is_ok_and(|x| x.missing.is_empty());
        if !makes_songs {
            return h.set(Phase::Failed(
                "A song found online is made by the song engine, and this computer's was installed without its \
                 models. Stop it, then start it from Settings \u{203a} Library."
                    .into(),
            ));
        }
        // the download: the first fifth of the bar
        h.window.set((0.0, 0.2));
        let job = match client.download(&hit.url, &keep.to_string_lossy()) {
            Ok(j) => j,
            Err(e) => return h.set(Phase::Failed(sentence(&e.to_string()))),
        };
        let done = match wait_job(h, &client, job) {
            Ok(j) => j,
            Err(end) => return h.set(end),
        };
        let Some(file) = done.result["file"].as_str().map(PathBuf::from) else {
            return h.set(Phase::Failed("The download gave no file.".into()));
        };
        let name = |k: &str| done.result["names"][k].as_str().unwrap_or_default().to_string();
        options.lookup = Some((name("title"), name("artist")));
        options.source_url = Some(hit.url.clone());
        // then the song made from it: the rest
        h.window.set((0.2, 0.8));
        run_import(h, worker, &base, &file, &dir, &options);
        // (the song holds its own audio now; a failed or refused import has no use for the download either)
        let _ = std::fs::remove_file(&file);
        if matches!(h.now(), Phase::Done { .. }) {
            h.ctx.request_repaint();
        }
    })
}

/// Follow a job on this computer's engine until it ends, showing how far along it is. `Ok` is the finished job
/// (it is forgotten there); `Err` is how it ended otherwise, for the card.
fn wait_job(h: &Handle, client: &Client, mut job: Job) -> Result<Job, Phase> {
    let mut asked_cancel = false;
    let mut misses = 0;
    loop {
        if job.state.finished() {
            let _ = client.forget(&job.id);
            return match job.state {
                State::Done => Ok(job),
                _ => Err(phase_of(&job, "")),
            };
        }
        h.set(phase_of(&job, ""));
        if h.cancelled() && !asked_cancel {
            asked_cancel = true;
            let _ = client.cancel(&job.id);
        }
        std::thread::sleep(Duration::from_millis(200));
        match client.job(&job.id) {
            Ok(j) => {
                job = j;
                misses = 0;
            }
            Err(e) => {
                misses += 1;
                if misses >= 8 {
                    return Err(Phase::Failed(format!("The song engine stopped answering ({e}).")));
                }
            }
        }
    }
}

/// A job on this computer's engine, followed to its end.
fn local_job(
    cfg: &Config,
    kind: Kind,
    name: String,
    ctx: egui::Context,
    start: impl FnOnce(&Client) -> Result<Job, qrs_engine::Error> + Send + 'static,
) -> u64 {
    let base = base(cfg);
    spawn(kind, name, ctx, move |h| {
        let client = match Client::at(&base) {
            Ok(c) => c,
            Err(e) => return h.set(Phase::Failed(sentence(&e.to_string()))),
        };
        match start(&client) {
            Ok(job) => follow_local(h, &client, job, ""),
            Err(e) => h.set(Phase::Failed(sentence(&e.to_string()))),
        }
    })
}

/// Find the beats of a song that exists.
pub fn find_beats(cfg: &Config, pack: &Path, title: &str, ctx: egui::Context) -> u64 {
    let p = pack.to_string_lossy().into_owned();
    local_job(
        cfg,
        Kind::Beats(pack.to_path_buf()),
        title.to_string(),
        ctx,
        move |c| c.find_beats(&p),
    )
}

/// Find the chords of a song that exists, from its recording (a draft: a chord chart laid on the song replaces it).
pub fn find_chords(cfg: &Config, pack: &Path, title: &str, ctx: egui::Context) -> u64 {
    let p = pack.to_string_lossy().into_owned();
    local_job(cfg, Kind::Chords, title.to_string(), ctx, move |c| {
        c.find_chords(&p)
    })
}

/// Write the notes of a song's stems as parts, on this computer's engine. The notes are kept as they arrive, for
/// the piano roll (`live_notes`).
pub fn transcribe(cfg: &Config, pack: &Path, title: &str, ctx: egui::Context) -> u64 {
    let p = pack.to_string_lossy().into_owned();
    let mut options = serde_json::json!({"noncommercial_ok": agreed(cfg)});
    if let Some(m) = chosen_model(cfg, "notes") {
        options["notes_model"] = m.into();
    }
    if let Some(url) = muscriptor_url(cfg) {
        options["muscriptor_url"] = url.into();
    }
    let pack = pack.to_path_buf();
    local_job(
        cfg,
        Kind::Transcribe(pack.clone()),
        title.to_string(),
        ctx,
        move |c| {
            let job = c.transcribe(&p, options)?;
            let mut live = lock(&LIVE);
            live.retain(|l| l.pack != pack);
            live.push(Live {
                job: job.id.clone(),
                pack,
                notes: Default::default(),
                done: Default::default(),
                finished: false,
            });
            Ok(job)
        },
    )
}

/// A transcription's notes as they arrive (plan item 13): kept until the next one of the same song.
#[derive(Clone, Debug, Default)]
pub struct Live {
    pub job: String,
    pub pack: PathBuf,
    /// By stem: [start, end, MIDI pitch, loudness] each (shared: the roll reads it every frame).
    pub notes: std::sync::Arc<std::collections::HashMap<String, Vec<[f64; 4]>>>,
    /// How far each stem has been written, 0 to 1.
    pub done: std::collections::HashMap<String, f64>,
    pub finished: bool,
}

static LIVE: Mutex<Vec<Live>> = Mutex::new(Vec::new());

/// The notes written so far for the song in `pack`, when a transcription of it ran in this session.
pub fn live_notes(pack: &Path) -> Option<Live> {
    lock(&LIVE).iter().find(|l| l.pack == pack).cloned()
}

/// A polled job's notes into the store.
fn take_notes(job: &Job) {
    if job.notes_done.is_empty() && !job.state.finished() {
        return;
    }
    if let Some(l) = lock(&LIVE).iter_mut().find(|l| l.job == job.id) {
        if !job.notes_done.is_empty() {
            l.notes = std::sync::Arc::new(job.notes.clone());
            l.done = job.notes_done.clone();
        }
        l.finished = job.state.finished();
    }
}

/// Screenshots and tests: notes as a transcription half done would have them.
pub fn stage_live(live: Option<Live>) {
    let mut l = lock(&LIVE);
    l.clear();
    l.extend(live);
}

/// Put a song's own beats back.
pub fn restore_beats(cfg: &Config, pack: &Path, title: &str, ctx: egui::Context) -> u64 {
    let p = pack.to_string_lossy().into_owned();
    local_job(cfg, Kind::BeatsUndo, title.to_string(), ctx, move |c| {
        c.restore_beats(&p)
    })
}

pub fn cancel(id: u64) {
    if let Some(j) = jobs().iter().find(|j| j.id == id) {
        j.cancel.store(true, Ordering::Relaxed);
    }
}

/// Cancel was pressed and the job hasn't ended yet (the engine stops it at its next step).
pub fn cancelling(id: u64) -> bool {
    jobs()
        .iter()
        .any(|j| j.id == id && j.cancel.load(Ordering::Relaxed))
}

pub fn dismiss(id: u64) {
    jobs().retain(|j| j.id != id);
}

/// Every job (finished ones until they've been seen long enough), oldest first.
pub fn views() -> Vec<View> {
    let now = Instant::now();
    let mut js = jobs();
    js.retain_mut(|j| {
        let ph = j.phase.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if !ph.finished() {
            j.ended = None;
            return true;
        }
        let ended = *j.ended.get_or_insert(now);
        match ph {
            Phase::Done { .. } => now.duration_since(ended) < DONE_FOR,
            Phase::Cancelled => now.duration_since(ended) < CANCELLED_FOR,
            _ => true,
        }
    });
    js.iter()
        .map(|j| View {
            id: j.id,
            kind: j.kind.clone(),
            name: j.name.clone(),
            phase: j.phase.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        })
        .collect()
}

// -- the worker: pairing, and how it is ------------------------------------------------------------------------------

/// Pairing with a worker, as the Settings card shows it.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Pairing {
    #[default]
    Idle,
    Asking,
    /// Paired: the worker's address, for the card to write into config.json (taken once).
    Paired(String),
    Failed(String),
}

static PAIRING: Mutex<Pairing> = Mutex::new(Pairing::Idle);
/// A worker's token as last read or made (the credential store is asked once, not at every look).
static TOKEN: Mutex<Option<(String, String)>> = Mutex::new(None);
/// What the paired worker last answered: its address, when, and the answer.
static SEEN: Mutex<Option<(String, Instant, Result<Health, String>)>> = Mutex::new(None);
static ASKING: AtomicBool = AtomicBool::new(false);
/// Screenshots: the models a shot shows on the Models card (no engine is asked).
static STAGED_MODELS: Mutex<Option<Vec<qrs_engine::Model>>> = Mutex::new(None);
/// Screenshots: the worker a shot shows on the Settings card (none is asked).
static STAGED: Mutex<Option<(String, Option<Result<Health, String>>)>> = Mutex::new(None);
/// How long a worker's answer stands before it is asked again (while the Settings card is up).
const SEEN_FOR: Duration = Duration::from_secs(5);

pub fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The paired worker's address, when one is set.
pub fn worker_address(cfg: &Config) -> Option<String> {
    let a = cfg.str(KEY_WORKER, "");
    (!a.trim().is_empty()).then(|| a.trim().to_string())
}

/// A worker's token: as last read, else from the system's credential store.
fn token_for(address: &str, store: &dyn TokenStore) -> Option<String> {
    let mut held = lock(&TOKEN);
    if let Some((a, t)) = held.as_ref()
        && a == address
    {
        return Some(t.clone());
    }
    let t = store.get(address)?;
    *held = Some((address.to_string(), t.clone()));
    Some(t)
}

/// The paired worker and its token, when both are there.
pub fn worker_of(cfg: &Config, store: &dyn TokenStore) -> Option<(String, String)> {
    let address = worker_address(cfg)?;
    let token = token_for(&address, store)?;
    Some((address, token))
}

/// An import has somewhere to run: this computer's engine is ready, or a worker is paired.
pub fn can_import(cfg: &Config) -> bool {
    worker_address(cfg).is_some() || ready(cfg)
}

pub fn pairing() -> Pairing {
    lock(&PAIRING).clone()
}

/// What this computer is called on the worker's list of paired machines.
fn this_computer() -> String {
    Command::new("hostname")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().trim_end_matches(".local").to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "SongFu".into())
}

/// Pair with the worker at `typed` ("spark", "192.168.1.20") using the code it shows. The token it gives goes
/// into `store`; the address is handed to the Settings card (`take_paired`), which writes it into config.json.
pub fn pair(typed: &str, code: &str, store: impl TokenStore + Send + 'static, ctx: egui::Context) {
    let address = match qrs_engine::worker::address(typed) {
        Ok(a) => a,
        Err(e) => return *lock(&PAIRING) = Pairing::Failed(sentence(&e.to_string())),
    };
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if code.is_empty() {
        return *lock(&PAIRING) = Pairing::Failed("Type the code the worker shows.".into());
    }
    *lock(&PAIRING) = Pairing::Asking;
    std::thread::spawn(move || {
        let got = qrs_engine::worker::pair(&address, &code, &this_computer())
            .map_err(|e| match e {
                qrs_engine::Error::Offline(_) => format!(
                    "Nothing answered at {address}. On that computer, start it with: songengine serve --lan"
                ),
                e => sentence(&e.to_string()),
            })
            .and_then(|token| {
                store.set(&address, &token).map_err(|e| {
                    format!("Paired, but the token couldn't be kept in the credential store ({e}).")
                })?;
                *lock(&TOKEN) = Some((address.clone(), token));
                Ok(())
            });
        *lock(&SEEN) = None;
        *lock(&PAIRING) = match got {
            Ok(()) => Pairing::Paired(address),
            Err(why) => Pairing::Failed(why),
        };
        ctx.request_repaint();
    });
}

/// The address of a worker just paired, once.
pub fn take_paired() -> Option<String> {
    let mut p = lock(&PAIRING);
    match &*p {
        Pairing::Paired(a) => {
            let a = a.clone();
            *p = Pairing::Idle;
            Some(a)
        }
        _ => None,
    }
}

/// Forget the paired worker here: its token leaves the credential store and its address leaves config.json.
/// (The worker's own list is cleared there: `songengine serve --unpair`.)
pub fn forget_worker(cfg: &mut Config, store: &dyn TokenStore) {
    if let Some(address) = worker_address(cfg) {
        let _ = store.clear(&address);
    }
    cfg.remove(KEY_WORKER);
    let _ = cfg.save();
    *lock(&TOKEN) = None;
    *lock(&SEEN) = None;
    *lock(&PAIRING) = Pairing::Idle;
}

/// The paired worker as the Settings card shows it: its address, and what it last answered (None: not yet).
/// With `ask`, it is asked again in the background once the last answer is old.
pub fn worker_view(
    cfg: &Config,
    ask: bool,
    ctx: &egui::Context,
) -> Option<(String, Option<Result<Health, String>>)> {
    if let Some(staged) = lock(&STAGED).clone() {
        return Some(staged);
    }
    let address = worker_address(cfg)?;
    let seen = lock(&SEEN).clone().filter(|(a, _, _)| *a == address);
    let stale = seen.as_ref().is_none_or(|(_, at, _)| at.elapsed() > SEEN_FOR);
    if ask && stale && !ASKING.swap(true, Ordering::AcqRel) {
        let (address, ctx) = (address.clone(), ctx.clone());
        std::thread::spawn(move || {
            let found = match token_for(&address, &tokens()) {
                Some(token) => Worker::at(&address, &token)
                    .and_then(|w| w.health())
                    .map_err(|e| e.to_string()),
                None => Err("its token isn't in the credential store: pair again".to_string()),
            };
            *lock(&SEEN) = Some((address, Instant::now(), found));
            ASKING.store(false, Ordering::Release);
            ctx.request_repaint();
        });
    }
    Some((address, seen.map(|(_, _, found)| found)))
}

/// The worker's line on the card: its words, and how it stands (0 not answering, 1 answering without models,
/// 2 ready, 3 not asked yet).
pub fn worker_words(found: &Option<Result<Health, String>>) -> (String, u8) {
    match found {
        None => ("Asking it\u{2026}".into(), 3),
        Some(Ok(h)) if h.missing.is_empty() => (format!("Ready, version {}", h.version), 2),
        Some(Ok(h)) => (
            format!(
                "Answering without its models ({} missing)",
                qrs_engine::model_names(&h.missing)
            ),
            1,
        ),
        Some(Err(why)) if why.contains("pair again") || why.contains("isn't paired") => {
            ("It no longer knows this computer: pair again".into(), 0)
        }
        Some(Err(_)) => (
            "Not answering: songs are made on this computer meanwhile".into(),
            0,
        ),
    }
}

// -- the models: which does each step ---------------------------------------------------------------------------------

/// The steps a model can be chosen for: (the engine's name for it, its heading, its config key).
pub const STEPS: [(&str, &str, &str); 4] = [
    ("stems", "SEPARATING THE INSTRUMENTS", KEY_STEM_MODEL),
    ("beats", "FINDING THE BEATS", KEY_BEAT_MODEL),
    ("chords", "FINDING THE CHORDS", KEY_CHORD_MODEL),
    ("notes", "WRITING THE NOTES", KEY_NOTES_MODEL),
];

/// What the engine last said it has, and when.
static MODELS: Mutex<Option<(Instant, Result<Vec<qrs_engine::Model>, String>)>> = Mutex::new(None);
static ASKING_MODELS: AtomicBool = AtomicBool::new(false);
const MODELS_FOR: Duration = Duration::from_secs(10);

/// The model chosen for a step, when one is (None: the engine's default).
pub fn chosen_model(cfg: &Config, step: &str) -> Option<String> {
    let key = STEPS.iter().find(|s| s.0 == step)?.2;
    let id = cfg.str(key, "");
    (!id.trim().is_empty()).then(|| id.trim().to_string())
}

/// The non-commercial models the person agreed to use.
pub fn agreed(cfg: &Config) -> Vec<String> {
    cfg.get(KEY_NONCOMMERCIAL_OK)
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// The engine on this computer is started with YourMT3+'s packages: it is the model chosen to write the notes.
pub fn wants_yourmt3(cfg: &Config) -> bool {
    chosen_model(cfg, "notes").as_deref() == Some("yourmt3")
}

/// Choose a step's model (None: back to the engine's default), and keep it.
pub fn choose_model(cfg: &mut Config, step: &str, id: Option<&str>) {
    let Some(key) = STEPS.iter().find(|s| s.0 == step).map(|s| s.2) else {
        return;
    };
    match id {
        Some(id) => cfg.set(key, id),
        None => {
            cfg.remove(key);
        }
    }
    let _ = cfg.save();
}

/// Note that the person agreed to a non-commercial model's licence.
pub fn agree(cfg: &mut Config, id: &str) {
    let mut ids = agreed(cfg);
    if !ids.iter().any(|i| i == id) {
        ids.push(id.to_string());
        cfg.set(KEY_NONCOMMERCIAL_OK, ids);
        let _ = cfg.save();
    }
}

/// The notes model that runs on a server the person names by its address (new in this fork).
pub const MUSCRIPTOR: &str = "muscriptor";

/// A server's address as the engine is given it: trimmed, "http://" put in front when no scheme was typed, no
/// slash at the end. None when nothing was typed.
pub fn server_address(typed: &str) -> Option<String> {
    let a = typed.trim().trim_end_matches('/');
    if a.is_empty() {
        return None;
    }
    let lower = a.to_ascii_lowercase();
    Some(if lower.starts_with("http://") || lower.starts_with("https://") {
        a.to_string()
    } else {
        format!("http://{a}")
    })
}

/// The MuScriptor server's address kept in config.json, when one is.
pub fn muscriptor_url(cfg: &Config) -> Option<String> {
    server_address(&cfg.str(KEY_MUSCRIPTOR, ""))
}

/// Does a MuScriptor server answer at `addr`? Asks its `/health` (a few seconds at most) and wants `"status": "ok"`.
/// Ok holds what it said; Err why not, in words for the card.
pub fn muscriptor_answers(addr: &str) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into();
    let url = format!("{}/health", addr.trim_end_matches('/'));
    let mut r = agent.get(&url).call().map_err(|e| format!("no answer ({e})"))?;
    let code = r.status().as_u16();
    let body = r.body_mut().read_to_string().unwrap_or_default();
    health_words(code, &body)
}

/// What a MuScriptor server's `/health` answer means (`code`, its body).
fn health_words(code: u16, body: &str) -> Result<String, String> {
    if code != 200 {
        return Err(format!(
            "it answered {code}, not OK: is that MuScriptor's address?"
        ));
    }
    let status = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("status").and_then(|s| s.as_str()).map(str::to_string));
    match status.as_deref() {
        Some("ok") => Ok("MuScriptor answers: ready for notes".into()),
        Some(other) => Err(format!("MuScriptor answers, but says \"{other}\"")),
        None => Err("something answers there, but not as MuScriptor does".into()),
    }
}

/// Keep the MuScriptor server's address (nothing typed: forget it).
pub fn set_muscriptor_url(cfg: &mut Config, typed: &str) {
    match server_address(typed) {
        Some(a) => cfg.set(KEY_MUSCRIPTOR, a),
        None => {
            cfg.remove(KEY_MUSCRIPTOR);
        }
    }
    let _ = cfg.save();
}

/// What a job is told about models: the choices, and which non-commercial ones were agreed to. (The engine
/// checks them itself: a model it doesn't have, or one not agreed to, fails the job with the reason.)
pub fn import_options(cfg: &Config, copy: bool) -> ImportOptions {
    ImportOptions {
        stem_model: chosen_model(cfg, "stems"),
        beat_model: chosen_model(cfg, "beats"),
        noncommercial_ok: agreed(cfg),
        copy,
        ..Default::default()
    }
}

/// The model a step uses: the chosen one when the engine has it, else the engine's default.
pub fn picked<'a>(
    models: &'a [qrs_engine::Model],
    step: &str,
    chosen: Option<&str>,
) -> Option<&'a qrs_engine::Model> {
    let of_step = || models.iter().filter(|m| m.step == step);
    chosen
        .and_then(|id| of_step().find(|m| m.id == id))
        .or_else(|| of_step().find(|m| m.default))
}

/// What the engine that makes the songs has for each step: the paired worker's list when it answers, else this
/// computer's engine's. None until one has answered; with `ask`, asked again in the background when old.
pub fn models_view(
    cfg: &Config,
    ask: bool,
    ctx: &egui::Context,
) -> Option<Result<Vec<qrs_engine::Model>, String>> {
    if let Some(staged) = lock(&STAGED_MODELS).clone() {
        return Some(Ok(staged));
    }
    let seen = lock(&MODELS).clone();
    let stale = seen.as_ref().is_none_or(|(at, _)| at.elapsed() > MODELS_FOR);
    if ask && stale && !ASKING_MODELS.swap(true, Ordering::AcqRel) {
        let (worker, base, ctx) = (worker_address(cfg), base(cfg), ctx.clone());
        std::thread::spawn(move || {
            let from_worker = worker.and_then(|address| {
                let token = token_for(&address, &tokens())?;
                Worker::at(&address, &token).and_then(|w| w.models()).ok()
            });
            let found = match from_worker {
                Some(m) => Ok(m),
                None => Client::at(&base)
                    .and_then(|c| c.models())
                    .map_err(|e| e.to_string()),
            };
            *lock(&MODELS) = Some((Instant::now(), found));
            ASKING_MODELS.store(false, Ordering::Release);
            ctx.request_repaint();
        });
    }
    seen.map(|(_, found)| found)
}

// -- the engine process ----------------------------------------------------------------------------------------------

/// The folder that holds the engine (the one with its pyproject.toml): config's `engine_dir`, else an `engine`
/// folder beside the app or above it (a build run from its source tree), else the engine installed from Settings
/// (in the data folder). A developer, and anyone who set `engine_dir`, gets what they had before there was an
/// install.
pub fn engine_dir(cfg: &Config) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    engine_dir_from(cfg, exe.as_deref())
}

/// `engine_dir`, for a program at `exe`.
pub fn engine_dir_from(cfg: &Config, exe: Option<&Path>) -> Option<PathBuf> {
    let set = cfg.str(KEY_DIR, "");
    if !set.trim().is_empty() {
        let p = PathBuf::from(set.trim());
        return p.join("pyproject.toml").is_file().then_some(p);
    }
    exe.and_then(|exe| {
        exe.ancestors()
            .skip(1)
            .take(6)
            .map(|d| d.join("engine"))
            .find(|d| d.join("pyproject.toml").is_file() && d.join("src/songengine").is_dir())
    })
    .or_else(|| crate::engineinstall::engine_folder(&crate::engineinstall::home(cfg)))
}

/// This app started an engine that is still running.
pub fn started_here() -> bool {
    let mut c = CHILD.lock().unwrap_or_else(|e| e.into_inner());
    match c.as_mut().map(|ch| ch.try_wait()) {
        Some(Ok(None)) => true,
        Some(_) => {
            *c = None;
            false
        }
        None => false,
    }
}

/// The port in an engine address, when it names one.
pub fn port_of(base: &str) -> Option<u16> {
    let rest = base.split_once("://").map_or(base, |(_, r)| r);
    let host = rest.split('/').next().unwrap_or("");
    host.rsplit_once(':')
        .filter(|(h, _)| !h.is_empty() && (!h.contains(':') || h.ends_with(']')))
        .and_then(|(_, p)| p.parse().ok())
}

/// The command that starts the engine in `dir` on `port`. An installed engine is its own environment's program
/// (uv installed it and has no part in starting it; the engine finds its FFmpeg, models and state from where it
/// is). One in a source tree is run with uv from the PATH, with the extras it needs; `yourmt3`: YourMT3+'s
/// packages too (chosen on the Models card; uv installs them the first time, a few minutes).
pub fn engine_command(dir: &Path, port: Option<u16>, yourmt3: bool) -> Command {
    let mut cmd = if crate::engineinstall::is_installed_engine(dir) {
        Command::new(crate::engineinstall::program_in(dir))
    } else {
        let mut cmd = Command::new("uv");
        cmd.args([
            "run", "--extra", "models", "--extra", "online", "--extra", "notes", "--extra", "chords",
        ]);
        if yourmt3 {
            cmd.args(["--extra", "yourmt3"]);
        }
        cmd.arg("songengine");
        cmd
    };
    cmd.arg("serve");
    if let Some(port) = port {
        cmd.args(["--port", &port.to_string()]);
    }
    cmd
}

/// Start the engine in `dir` on the port of `base` (config's address for it). It answers a few seconds later.
pub fn start_engine(dir: &Path, base: &str, yourmt3: bool) -> Result<(), String> {
    if started_here() {
        return Ok(());
    }
    let installed = crate::engineinstall::is_installed_engine(dir);
    let mut cmd = engine_command(dir, port_of(base), yourmt3);
    cmd.current_dir(dir).stdin(Stdio::null());
    // (what it says goes to songengine.log beside songfu.log: a slow transcription can be followed there)
    match crate::applog::engine_log() {
        Some(f) => {
            let err = f.try_clone().map_or_else(|_| Stdio::null(), Stdio::from);
            cmd.stdout(Stdio::from(f)).stderr(err);
        }
        None => {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    }
    let child = spawn_grouped(&mut cmd).map_err(|e| {
        if installed {
            format!("couldn't start it ({e}). Repair it in Settings, under Song engine")
        } else {
            format!("couldn't start it with uv ({e}). uv must be installed: see https://docs.astral.sh/uv/")
        }
    })?;
    *CHILD.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
    Ok(())
}

/// Stop the song engine answering at `base` on this computer, whoever started it, and wait for its port.
fn stop_any(base: &str) {
    stop_engine();
    if let Some(pid) = started_outside(base) {
        stop_outside(pid);
    }
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until && started_outside(base).is_some() {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Install, update, change or remove the engine in the data folder, in the background: `engineinstall::phase`
/// says how it goes. The engine is stopped first when the job changes what it is running from, and started again
/// (the installed one) when the job has worked. An engine the app would start from somewhere else (config's
/// `engine_dir`, a source tree) is neither stopped nor started.
pub fn install_job(
    cfg: &Config,
    job: crate::engineinstall::Job,
    manifest: Option<crate::engineinstall::Manifest>,
    ctx: egui::Context,
) {
    use crate::engineinstall::{self as install, Job};
    let home = install::home(cfg);
    let (base, yourmt3) = (base(cfg), wants_yourmt3(cfg));
    let ours = is_here(&base) && engine_dir(cfg).is_none_or(|d| install::is_installed_engine(&d));
    let stop_first = ours && !matches!(job, Job::Install | Job::Update);
    let (base_, home_) = (base.clone(), home.clone());
    install::begin(
        job,
        home,
        manifest,
        move || {
            if stop_first {
                stop_any(&base_);
            }
        },
        move || {
            if !ours || job == Job::Remove {
                return;
            }
            // (after an update the old engine may still be answering: the new one takes its place)
            stop_any(&base);
            if let Some(dir) = install::engine_folder(&home_)
                && let Err(e) = start_engine(&dir, &base, yourmt3)
            {
                crate::applog::write(&format!("engine install: the engine didn't start: {e}"));
            }
        },
        ctx,
    );
}

/// Stop the engine this app started (one started elsewhere is left alone).
pub fn stop_engine() {
    if let Some(mut ch) = CHILD.lock().unwrap_or_else(|e| e.into_inner()).take() {
        end_group(&mut ch);
    }
}

/// A command line that is the song engine serving (`songengine serve`, however it was started).
fn is_engine_serve(cmd: &str) -> bool {
    let mut words = cmd.split_whitespace();
    words.any(|w| w.rsplit('/').next() == Some("songengine")) && words.any(|w| w == "serve")
}

/// The song engine answering at `base` on this computer when this app didn't start it: its process id. None when
/// the address isn't on this computer, nothing listens there, or what listens isn't the song engine.
pub fn started_outside(base: &str) -> Option<u32> {
    if !is_here(base) || started_here() {
        return None;
    }
    let port = port_of(base).unwrap_or(80);
    let out = Command::new("lsof")
        .args(["-nP", "-t", &format!("-iTCP:{port}"), "-sTCP:LISTEN"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().parse::<u32>().ok())
        .find(|pid| {
            Command::new("ps")
                .args(["-o", "command=", "-p", &pid.to_string()])
                .stderr(Stdio::null())
                .output()
                .is_ok_and(|o| is_engine_serve(&String::from_utf8_lossy(&o.stdout)))
        })
}

/// Stop the song engine `pid` (one `started_outside` found): asked first, made to after 5 seconds. The `uv run`
/// that started it ends with it. True once it's gone.
pub fn stop_outside(pid: u32) -> bool {
    let id = pid.to_string();
    let send = |signal: &str| {
        Command::new("kill")
            .args(["-s", signal, &id])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    if !send("TERM") {
        return false;
    }
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if !send("0") {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    send("KILL");
    std::thread::sleep(Duration::from_millis(200));
    !send("0")
}

/// Stop the engine started outside this app and start it again from here, with every extra it needs (an engine
/// started by hand may lack some), in the background. Says how it went through `done`.
pub fn restart_here(
    dir: PathBuf,
    base: String,
    yourmt3: bool,
    done: impl FnOnce(Result<(), String>) + Send + 'static,
) {
    std::thread::spawn(move || {
        stop_engine(); // (one this app started: started again below, with what it needs now)
        let r = match started_outside(&base) {
            Some(pid) if !stop_outside(pid) => Err("it didn't stop".to_string()),
            _ => {
                // (the port is free a moment after the engine ends)
                let until = Instant::now() + Duration::from_secs(5);
                while Instant::now() < until && started_outside(&base).is_some() {
                    std::thread::sleep(Duration::from_millis(100));
                }
                start_engine(&dir, &base, yourmt3)
            }
        };
        done(r);
    });
}

/// Start a program as the head of its own group of processes, so that `end_group` can end it together with what
/// it starts. uv runs the engine as a child of its own: ending uv alone left the engine running, and an app
/// updated since then kept talking to the old engine.
pub(crate) fn spawn_grouped(cmd: &mut Command) -> std::io::Result<Child> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.spawn()
}

/// End a program started by `spawn_grouped`, and everything it started. Asked first (the engine closes what it has
/// open), then made to after 3 seconds.
pub(crate) fn end_group(ch: &mut Child) {
    let id = ch.id().to_string();
    #[cfg(unix)]
    {
        let group = format!("-{id}");
        let signal = |name: &str| {
            let _ = Command::new("kill")
                .args(["-s", name, "--", &group])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        };
        signal("TERM");
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until && matches!(ch.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(50));
        }
        signal("KILL");
    }
    #[cfg(windows)]
    {
        // (/T: the program and what it started)
        let _ = Command::new("taskkill")
            .args(["/PID", &id, "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = ch.kill();
    let _ = ch.wait();
}

// -- drawing ---------------------------------------------------------------------------------------------------------

/// The jobs over the page, at its bottom right. `gap`: room left under the card (the page's own bottom strip).
pub fn ui(ui: &Ui, cfg: &Config, area: Rect, gap: f32) {
    let list = views();
    if list.is_empty() {
        return;
    }
    let th = t();
    let p = ui.painter().clone();
    let ctx = ui.ctx().clone();
    let busy = list.iter().filter(|v| !v.phase.finished()).count();
    ctx.request_repaint_after(Duration::from_millis(if busy > 0 { 100 } else { 500 }));
    let time = ctx.input(|i| i.time);
    let pad = px(20.0);
    let w = px(460.0).min(area.width() - px(56.0));
    let shown: Vec<&View> = list
        .iter()
        .rev()
        .take(ROWS)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let more = list.len() - shown.len();
    let head_h = px(24.0);
    // (a job that didn't work says why in full, on up to four lines: its row is that much taller)
    let heights: Vec<f32> = shown
        .iter()
        .map(|v| px(82.0) + (why_lines(&ctx, v, w - 2.0 * pad).len().max(1) - 1) as f32 * px(WHY_LINE))
        .collect();
    let h =
        pad + head_h + heights.iter().sum::<f32>() + if more > 0 { px(20.0) } else { 0.0 } + pad - px(8.0);
    let card = Rect::from_min_size(
        pos2(area.max.x - px(28.0) - w, area.max.y - px(gap) - h),
        vec2(w, h),
    );
    // (clicks on the card don't reach the page under it)
    let _ = interact(ui, card, "engine-card", Sense::click());
    paint::floating_opaque(&p, card, Some(22.0));
    let x = card.min.x + pad;
    text::caps(
        &p,
        &if busy > 0 {
            format!("SONG ENGINE \u{b7} {busy} UNDER WAY")
        } else {
            "SONG ENGINE".into()
        },
        pos2(x, card.min.y + pad),
        11.0,
        th.caption,
        Align2::LEFT_TOP,
        None,
    );
    let mut y = card.min.y + pad + head_h;
    for (n, v) in shown.iter().enumerate() {
        let row_h = heights[n];
        let r = Rect::from_min_size(pos2(x, y), vec2(w - 2.0 * pad, row_h));
        if n > 0 {
            p.hline(r.min.x..=r.max.x, r.min.y, (1.0, th.divider));
        }
        row(ui, cfg, r, v, time);
        y += row_h;
    }
    if more > 0 {
        text::draw(
            &p,
            &format!("+{more} more"),
            pos2(x, y + px(2.0)),
            Align2::LEFT_TOP,
            Style::new(12.0, 600, th.caption),
            None,
        );
    }
}

/// The height of one line of a failed job's reason, in design pixels.
const WHY_LINE: f32 = 17.0;
/// How many lines a failed job's reason may take.
const WHY_LINES: usize = 4;

/// Why a job didn't work, as the lines of its row (`row_w` wide; its one key, the cross, is at the right): at
/// most `WHY_LINES`, the last one carrying what is left (it is cut with an ellipsis when drawn). Empty for a job
/// that didn't fail.
fn why_lines(ctx: &egui::Context, v: &View, row_w: f32) -> Vec<String> {
    let Phase::Failed(why) = &v.phase else {
        return Vec::new();
    };
    let tw = row_w - px(34.0) - px(8.0) - px(10.0);
    fold_lines(text::wrap(ctx, why, why_style(), tw), WHY_LINES)
}

fn why_style() -> Style {
    Style::new(12.0, 500, t().text)
}

/// At most `most` lines: the lines past that are joined onto the last one kept.
fn fold_lines(mut lines: Vec<String>, most: usize) -> Vec<String> {
    if most > 0 && lines.len() > most {
        let rest = lines.split_off(most - 1).join(" ");
        lines.push(rest);
    }
    lines
}

/// One job: its stage, the song's name, its line or bar, and its keys at the right.
fn row(ui: &Ui, cfg: &Config, r: Rect, v: &View, time: f64) {
    let th = t();
    let p = ui.painter().clone();
    let ctx = ui.ctx().clone();
    let mut keys: Vec<(&str, &str, bool)> = Vec::new();
    match (&v.phase, &v.kind) {
        (Phase::Done { .. }, Kind::Beats(_)) => {
            keys.push(("Undo", "undo", false));
            keys.push(("\u{d7}", "dismiss", false));
        }
        (Phase::AlreadyThere, Kind::Import { .. } | Kind::Online { .. }) => {
            keys.push(("Add as a copy", "copy", true));
            keys.push(("\u{d7}", "dismiss", false));
        }
        // (a site changed and yt-dlp is behind: a newer one usually mends it; then the download is tried again)
        (Phase::Failed(why), Kind::Online { .. })
            if site_changed(why)
                && managed(cfg).is_some_and(|i| i.has("online"))
                && !crate::engineinstall::working() =>
        {
            keys.push(("Update the online part", "update-online", true));
            keys.push(("\u{d7}", "dismiss", false));
        }
        (p, _) if p.finished() => keys.push(("\u{d7}", "dismiss", false)),
        _ if cancelling(v.id) => {}
        _ => keys.push(("Cancel", "cancel", false)),
    }
    let stage = if !v.phase.finished() && cancelling(v.id) {
        "CANCELLING".to_string()
    } else {
        v.stage()
    };
    let kh = px(34.0);
    // (the keys stay beside the name, however many lines the reason under it takes)
    let ky = r.min.y + px(12.0) + (px(82.0) - px(12.0) - kh) / 2.0 - px(4.0);
    let mut right = r.max.x;
    let mut clicked = None;
    for (label, what, primary) in keys.iter().rev() {
        let kw = if *label == "\u{d7}" {
            kh
        } else {
            widgets::button_width(&ctx, label, "", 13.0, false)
        };
        let kr = Rect::from_min_size(pos2(right - kw, ky), vec2(kw, kh));
        let style = ButtonStyle {
            size: 13.0,
            r: Some(12.0),
            primary: *primary,
            plain: !*primary,
            ..Default::default()
        };
        if widgets::button(ui, kr, ("engine-key", v.id, *what), label, "", style).clicked() {
            clicked = Some(*what);
        }
        right = kr.min.x - px(8.0);
    }
    let tw = right - r.min.x - px(10.0);
    let colour = match v.phase {
        Phase::Done { .. } => th.hit,
        Phase::Failed(_) => th.miss,
        Phase::Cancelled => th.caption,
        _ => th.accent_ink,
    };
    let cr = text::caps(
        &p,
        &stage,
        pos2(r.min.x, r.min.y + px(12.0)),
        10.5,
        colour,
        Align2::LEFT_TOP,
        Some(tw),
    );
    let nr = text::draw(
        &p,
        &v.name,
        pos2(r.min.x, cr.max.y + px(4.0)),
        Align2::LEFT_TOP,
        Style::new(15.0, 800, th.text),
        Some(tw),
    );
    let ly = nr.max.y + px(6.0);
    match v.bar() {
        Some(f) => {
            let words = match f {
                Some(_) => v.line(),
                None => "starting".into(),
            };
            let ws = Style::new(12.0, 600, th.text_2);
            let ww = text::width(&ctx, &words, ws);
            let br = Rect::from_min_size(
                pos2(r.min.x, ly + px(4.0)),
                vec2((tw - ww - px(12.0)).max(px(60.0)), px(6.0)),
            );
            crate::downloads::bar(&p, br, f, time);
            text::draw(
                &p,
                &words,
                pos2(br.max.x + px(12.0), br.center().y),
                Align2::LEFT_CENTER,
                ws,
                None,
            );
        }
        None if matches!(v.phase, Phase::Failed(_)) => {
            let mut lr = Rect::from_min_size(pos2(r.min.x, ly), vec2(0.0, 0.0));
            for (n, line) in why_lines(&ctx, v, r.width()).iter().enumerate() {
                let one = text::draw(
                    &p,
                    line,
                    pos2(r.min.x, ly + n as f32 * px(WHY_LINE)),
                    Align2::LEFT_TOP,
                    why_style(),
                    Some(tw),
                );
                lr = lr.union(one);
            }
            // (why, in full when even four lines cut it short)
            interact(ui, lr, ("engine-why", v.id), Sense::hover()).on_hover_text(v.line());
        }
        None => {
            text::draw(
                &p,
                &v.line(),
                pos2(r.min.x, ly),
                Align2::LEFT_TOP,
                Style::new(12.0, 500, th.caption),
                Some(tw),
            );
        }
    }
    match clicked {
        Some("cancel") => cancel(v.id),
        Some("dismiss") => dismiss(v.id),
        Some("update-online") => {
            if let Kind::Online { hit, dir, keep } = &v.kind {
                dismiss(v.id);
                update_online_then_add(cfg, hit, dir, keep, ctx);
            }
        }
        Some("copy") => match &v.kind {
            Kind::Import { file, dir } => {
                dismiss(v.id);
                import(cfg, file, dir, true, ctx);
            }
            Kind::Online { hit, dir, keep } => {
                dismiss(v.id);
                add_online(cfg, hit, dir, keep, true, ctx);
            }
            _ => {}
        },
        Some("undo") => {
            if let Kind::Beats(pack) = &v.kind {
                dismiss(v.id);
                restore_beats(cfg, pack, &v.name, ctx);
            }
        }
        _ => {}
    }
}

/// Screenshots: the jobs a shot shows, by its name ("71e_engine_<what>"); other shots have none.
/// Screenshot mode's "71e_engine_models-test": MuScriptor's test has answered, at this address.
pub static SHOT_TESTED: Mutex<Option<String>> = Mutex::new(None);

pub fn stage_shot(name: &str) {
    jobs().clear();
    *lock(&SHOT_TESTED) = name
        .ends_with("models-test")
        .then(|| "http://192.168.1.20:8222".to_string());
    *lock(&STAGED) = None;
    *lock(&STAGED_MODELS) = None;
    if name.starts_with("71e_engine_models") {
        let model = |step: &str,
                     id: &str,
                     name: &str,
                     licence: &str,
                     commercial: bool,
                     default: bool,
                     about: &str| {
            qrs_engine::Model {
                step: step.into(),
                id: id.into(),
                name: name.into(),
                licence: licence.into(),
                commercial,
                default,
                installed: true,
                about: about.into(),
                terms: if commercial {
                    String::new()
                } else {
                    "For your own practice only: not for anything you sell or are paid for.".into()
                },
            }
        };
        // the engine's own list, as it answers
        let mut list = vec![
            model(
                "stems",
                "htdemucs_6s",
                "Demucs, six stems",
                "MIT",
                true,
                true,
                "Vocals, drums, bass, guitar, piano and the rest. About 7 seconds a song on a GB10, 90 on an Apple \
                 GPU.",
            ),
            model(
                "stems",
                "htdemucs",
                "Demucs, four stems",
                "MIT",
                true,
                false,
                "Vocals, drums, bass and the rest. For songs where six stems split a guitar or piano badly.",
            ),
            model(
                "beats",
                "final0",
                "Beat This",
                "MIT",
                true,
                true,
                "Beats and bar lines from the whole mix, then the bar lines steadied.",
            ),
            model(
                "chords",
                "lv_chordia",
                "lv-chordia",
                "MIT",
                true,
                true,
                "Chords from the whole mix, drawn over the tab and the staff. A draft to check by ear: a chord chart \
                 you lay on the song takes their place.",
            ),
        ];
        // (a check of the opt-in's look, with a model that is made up: no such model ships)
        if name.ends_with("-ask") {
            list.insert(
                2,
                model(
                    "stems",
                    "example_nc",
                    "An example research model",
                    "CC BY-NC 4.0",
                    false,
                    false,
                    "Stands in for a model whose licence forbids commercial use.",
                ),
            );
        }
        // the third group, with MuScriptor's address box under its row
        if name.ends_with("-notes") || name.ends_with("-test") {
            list.extend([
                model(
                    "notes",
                    "basic_pitch",
                    "Basic Pitch",
                    "Apache-2.0",
                    true,
                    true,
                    "Notes from the bass, guitar and piano stems. About 13 seconds a song on a processor.",
                ),
                model(
                    "notes",
                    "yourmt3",
                    "YourMT3+",
                    "Apache-2.0",
                    true,
                    false,
                    "Notes from the bass, guitar and piano stems by a model trained on many instruments. Fetched \
                     the first time (about 560 MB).",
                ),
                model(
                    "notes",
                    MUSCRIPTOR,
                    "MuScriptor",
                    "non-commercial",
                    false,
                    false,
                    "Notes from a MuScriptor server you run (its address is asked for).",
                ),
            ]);
        }
        *lock(&STAGED_MODELS) = Some(list);
    }
    let Some(what) = name.strip_prefix("71e_engine_") else {
        return;
    };
    // the Settings card with a worker paired: ready, or not answering
    let address = "http://192.168.1.20:47616".to_string();
    match what {
        "settings-paired" => {
            let ready = Health {
                version: "0.1.0".into(),
                installed: vec![],
                missing: vec![],
                busy: false,
                online: false,
            };
            *lock(&STAGED) = Some((address, Some(Ok(ready))));
        }
        "settings-away" => *lock(&STAGED) = Some((address, Some(Err("not answering".into())))),
        _ => {}
    }
    let add = |kind: Kind, name: &str, phase: Phase| {
        jobs().push(Tracked {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            kind,
            name: name.into(),
            phase: Arc::new(Mutex::new(phase)),
            cancel: Arc::default(),
            ended: None,
        });
    };
    let going = |step: &str, progress: f32, queued: bool, place: &str| Phase::Going {
        step: step.into(),
        progress,
        queued,
        place: place.into(),
    };
    let import = || Kind::Import {
        file: PathBuf::from("Kevin MacLeod - Funkorama.mp3"),
        dir: PathBuf::from("songs"),
    };
    match what.split('-').next().unwrap_or("") {
        "running" => {
            add(
                import(),
                "Kevin MacLeod - Funkorama",
                going("Separating the instruments", 0.42, false, ""),
            );
            add(
                Kind::Beats(PathBuf::from("x.feedpak")),
                "Another Song",
                going("Waiting its turn", 0.0, true, ""),
            );
        }
        "worker" => add(
            import(),
            "Kevin MacLeod - Funkorama",
            going("Separating the instruments", 0.42, false, "on the worker"),
        ),
        "fallback" => add(
            import(),
            "Kevin MacLeod - Funkorama",
            going(
                "Separating the instruments",
                0.42,
                false,
                "on this computer: the worker isn't answering",
            ),
        ),
        "already" => add(import(), "Kevin MacLeod - Funkorama", Phase::AlreadyThere),
        "done" => {
            add(
                import(),
                "Kevin MacLeod - Funkorama",
                Phase::Done {
                    message: "Added Kevin MacLeod - Funkorama".into(),
                },
            );
            add(
                Kind::Beats(PathBuf::from("x.feedpak")),
                "Another Song",
                Phase::Done {
                    message: "Found 830 beats in 207 bars".into(),
                },
            );
        }
        "failed" => {
            add(
                import(),
                "notes",
                Phase::Failed("notes.txt couldn't be read as audio (no audio in it)".into()),
            );
            // (a long reason, as the engine words it: it takes the lines it needs)
            add(
                import(),
                "Kevin MacLeod: Funkorama",
                Phase::Failed(
                    "YouTube didn't give the audio (YouTube now needs more than this engine has (Deno): install it \
                     with uv sync --extra online)"
                        .into(),
                ),
            );
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn only_the_song_engine_serving_counts_as_the_engine() {
        assert!(is_engine_serve("uv run --extra models songengine serve"));
        assert!(is_engine_serve(
            "/x/engine/.venv/bin/python3 /x/engine/.venv/bin/songengine serve --port 47617"
        ));
        assert!(!is_engine_serve("/usr/bin/python3 -m http.server 47616"));
        assert!(!is_engine_serve("songengine import song.mp3"));
        assert!(!is_engine_serve("/x/notsongengine serve"));
    }

    use super::*;
    use qrs_engine::tokens::MemoryTokens;

    /// uv runs the engine as its own child: stopping must end that child too, not only the program started.
    #[cfg(unix)]
    #[test]
    fn stopping_ends_what_the_started_program_started() {
        use std::io::{BufRead, BufReader};
        let mut cmd = Command::new("sh");
        // (a stand-in for uv: it starts another program, says its number, and waits for it)
        cmd.args(["-c", "sleep 300 & echo $!; wait"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut ch = spawn_grouped(&mut cmd).unwrap();
        let mut line = String::new();
        BufReader::new(ch.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let inner = line.trim().to_string();
        assert!(
            inner.parse::<u32>().is_ok(),
            "the inner program's number: {line:?}"
        );
        let alive = |pid: &str| {
            Command::new("kill")
                .args(["-0", pid])
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        assert!(alive(&inner));
        end_group(&mut ch);
        // (ended, and collected by the system a moment later)
        let until = Instant::now() + Duration::from_secs(5);
        while alive(&inner) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!alive(&inner), "the inner program is still running");
    }

    #[test]
    fn a_long_reason_keeps_to_its_lines_with_the_rest_on_the_last() {
        let lines = |n: usize| (1..=n).map(|i| format!("line {i}")).collect::<Vec<_>>();
        assert_eq!(fold_lines(lines(3), 4), lines(3));
        assert_eq!(fold_lines(lines(4), 4), lines(4));
        assert_eq!(
            fold_lines(lines(6), 4),
            vec!["line 1", "line 2", "line 3", "line 4 line 5 line 6"]
        );
        assert!(fold_lines(Vec::new(), 4).is_empty());
    }

    fn import() -> Kind {
        Kind::Import {
            file: PathBuf::from("/m/A Song.mp3"),
            dir: PathBuf::from("/songs"),
        }
    }

    fn view(kind: Kind, phase: Phase) -> View {
        View {
            id: 1,
            kind,
            name: "A Song".into(),
            phase,
        }
    }

    fn going(progress: f32, queued: bool, place: &str) -> Phase {
        Phase::Going {
            step: "Separating the instruments".into(),
            progress,
            queued,
            place: place.into(),
        }
    }

    #[test]
    fn a_job_says_where_it_is() {
        let v = view(import(), going(0.42, false, ""));
        assert_eq!(
            (v.stage(), v.line()),
            ("SEPARATING THE INSTRUMENTS".into(), "42%".into())
        );
        assert_eq!(v.bar(), Some(Some(0.42)));
        let v = view(import(), going(0.0, true, ""));
        assert_eq!(v.stage(), "WAITING ITS TURN");
        assert_eq!(v.bar(), None);
        assert_eq!(view(import(), Phase::Starting).bar(), Some(None));
        let done = Phase::Done {
            message: "Found 830 beats in 207 bars".into(),
        };
        assert_eq!(
            view(Kind::Beats(PathBuf::new()), done.clone()).stage(),
            "BEATS FOUND"
        );
        assert_eq!(view(import(), done.clone()).stage(), "ADDED TO YOUR LIBRARY");
        assert_eq!(
            view(Kind::BeatsUndo, done.clone()).line(),
            "Found 830 beats in 207 bars"
        );
        let failed = view(import(), Phase::Failed("x couldn't be read as audio".into()));
        assert_eq!(
            (failed.stage(), failed.line()),
            ("DIDN'T WORK".into(), "x couldn't be read as audio".into())
        );
        assert!(failed.phase.finished() && !going(0.5, false, "").finished());
    }

    #[test]
    fn a_job_says_which_machine_is_making_the_song() {
        // on the worker, and on this computer when the worker is off: both said beside how far along it is
        assert_eq!(
            view(import(), going(0.42, false, "on the worker")).line(),
            "42%  \u{b7}  on the worker"
        );
        assert_eq!(
            view(
                import(),
                going(0.1, false, "on this computer: the worker isn't answering")
            )
            .line(),
            "10%  \u{b7}  on this computer: the worker isn't answering"
        );
    }

    #[test]
    fn a_song_that_is_there_already_is_said_plainly_and_not_as_a_failure() {
        let v = view(import(), Phase::AlreadyThere);
        assert_eq!(v.stage(), "ALREADY IN YOUR LIBRARY");
        assert_eq!(v.line(), "Nothing was changed.");
        assert!(v.phase.finished() && v.bar().is_none());
        // the engine's own refusal of an import becomes that state; a beats job's failure stays a failure
        let job = |kind: &str| Job {
            id: "a".into(),
            kind: kind.into(),
            state: State::Failed,
            step: String::new(),
            progress: 0.0,
            message: "A - B is in your songs folder already".into(),
            result: serde_json::Value::Null,
            notes: Default::default(),
            notes_done: Default::default(),
        };
        assert_eq!(phase_of(&job("import"), ""), Phase::AlreadyThere);
        assert!(matches!(phase_of(&job("beats"), ""), Phase::Failed(_)));
    }

    #[test]
    fn a_second_copy_gets_the_next_free_number() {
        let dir = std::env::temp_dir().join(format!("qrs-copyname-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(copy_name(&dir, "A - B.feedpak"), "A - B (2).feedpak");
        std::fs::write(dir.join("A - B (2).feedpak"), b"x").unwrap();
        assert_eq!(copy_name(&dir, "A - B.feedpak"), "A - B (3).feedpak");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_engines_job_becomes_what_the_card_shows() {
        let job = |state, progress, message: &str| Job {
            id: "a".into(),
            kind: "import".into(),
            state,
            step: "Finding the beats".into(),
            progress,
            message: message.into(),
            result: serde_json::Value::Null,
            notes: Default::default(),
            notes_done: Default::default(),
        };
        assert_eq!(
            phase_of(&job(State::Running, 0.85, ""), "on the worker"),
            Phase::Going {
                step: "Finding the beats".into(),
                progress: 0.85,
                queued: false,
                place: "on the worker".into(),
            }
        );
        assert!(matches!(
            phase_of(&job(State::Queued, 0.0, ""), ""),
            Phase::Going { queued: true, .. }
        ));
        assert_eq!(
            phase_of(&job(State::Done, 1.0, "Added A - B"), ""),
            Phase::Done {
                message: "Added A - B".into(),
            }
        );
        assert_eq!(
            phase_of(&job(State::Failed, 0.2, "no audio in it"), ""),
            Phase::Failed("no audio in it".into())
        );
        assert_eq!(phase_of(&job(State::Cancelled, 0.2, ""), ""), Phase::Cancelled);
        assert_eq!(
            sentence("the song engine isn't answering (refused)"),
            "The song engine isn't answering (refused)."
        );
    }

    #[test]
    fn the_engine_is_looked_for_where_config_says() {
        let dir = std::env::temp_dir().join(format!("qrs-enginedir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::load(dir.join("config.json"));
        assert_eq!(base(&cfg), qrs_engine::LOCAL);
        cfg.set(KEY_URL, "http://127.0.0.1:9000");
        assert_eq!(base(&cfg), "http://127.0.0.1:9000");
        // a folder with no engine in it isn't one
        cfg.set(KEY_DIR, dir.to_string_lossy().into_owned());
        assert_eq!(engine_dir(&cfg), None);
        std::fs::write(dir.join("pyproject.toml"), "[project]\nname = \"songengine\"\n").unwrap();
        assert_eq!(engine_dir(&cfg), Some(dir.clone()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_changed_site_is_told_from_other_failures() {
        // the engine's own words for a site that refused (online.py)
        assert!(site_changed(
            "YouTube didn't give the audio (HTTP Error 403: Forbidden)."
        ));
        assert!(site_changed(
            "SoundCloud didn't answer the search (Unable to extract client id)"
        ));
        // other failures are not a reason to update anything
        assert!(!site_changed("The download gave no file."));
        assert!(!site_changed("The song engine stopped answering (refused)."));
        assert!(!site_changed("That address isn't a YouTube or SoundCloud page"));
    }

    #[test]
    fn the_engine_started_is_configs_then_the_source_trees_then_the_installed_one() {
        use crate::engineinstall as install;
        let dir = std::env::temp_dir().join(format!("qrs-engineorder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let engine_in = |at: &Path| {
            std::fs::create_dir_all(at.join("src/songengine")).unwrap();
            std::fs::write(at.join("pyproject.toml"), "[project]\nname = \"songengine\"\n").unwrap();
        };
        // a data folder with nothing installed, and a program with no engine near it: none
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let mut cfg = Config::load(data.join("config.json"));
        let lone = dir.join("apps/SongFu.app/Contents/MacOS/songfu");
        assert_eq!(engine_dir_from(&cfg, Some(&lone)), None);
        // an installed engine is found, for a downloaded SongFu
        let home = install::home(&cfg);
        assert_eq!(home, data.join("engine"));
        let inst = home.join("engine-0.1.0-7ba2015");
        engine_in(&inst);
        std::fs::write(
            home.join(install::INSTALLED),
            r#"{"engine": "engine-0.1.0-7ba2015", "parts": ["models"]}"#,
        )
        .unwrap();
        // (not until its program is there: an install that was stopped isn't an engine)
        assert_eq!(engine_dir_from(&cfg, Some(&lone)), None);
        std::fs::create_dir_all(install::program_in(&inst).parent().unwrap()).unwrap();
        std::fs::write(install::program_in(&inst), "").unwrap();
        assert_eq!(engine_dir_from(&cfg, Some(&lone)), Some(inst.clone()));
        assert_eq!(engine_dir_from(&cfg, None), Some(inst.clone()));
        // a build run from its source tree starts the source tree's engine, installed engine or not
        let tree = dir.join("src-tree");
        engine_in(&tree.join("engine"));
        let built = tree.join("target/release/songfu");
        assert_eq!(engine_dir_from(&cfg, Some(&built)), Some(tree.join("engine")));
        // and config's `engine_dir` comes before both
        let named = dir.join("named");
        engine_in(&named);
        cfg.set(KEY_DIR, named.to_string_lossy().into_owned());
        assert_eq!(engine_dir_from(&cfg, Some(&built)), Some(named.clone()));
        // (a folder named there that holds no engine isn't made up for with another)
        cfg.set(KEY_DIR, dir.join("nothing-here").to_string_lossy().into_owned());
        assert_eq!(engine_dir_from(&cfg, Some(&built)), None);

        // how each is started: the installed one is its own program, with no uv and no extras
        let words = |c: &Command| -> Vec<String> {
            std::iter::once(c.get_program())
                .chain(c.get_args())
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        let cmd = engine_command(&inst, Some(47616), true);
        assert_eq!(
            words(&cmd),
            [
                install::program_in(&inst).to_string_lossy().as_ref(),
                "serve",
                "--port",
                "47616"
            ]
        );
        let cmd = words(&engine_command(&tree.join("engine"), None, true));
        assert_eq!(cmd[..2], ["uv", "run"]);
        assert!(cmd.ends_with(&[
            "--extra".into(),
            "yourmt3".into(),
            "songengine".into(),
            "serve".into()
        ]));
        assert!(!words(&engine_command(&named, None, false)).contains(&"yourmt3".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_worker_is_used_only_with_its_address_and_its_token() {
        let dir = std::env::temp_dir().join(format!("qrs-workercfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::load(dir.join("config.json"));
        let store = MemoryTokens::default();
        // none paired
        assert_eq!(worker_address(&cfg), None);
        assert_eq!(worker_of(&cfg, &store), None);
        // an address with no token in the store is not a worker to send a song to
        cfg.set(KEY_WORKER, "http://192.168.1.20:47616");
        assert_eq!(worker_address(&cfg).as_deref(), Some("http://192.168.1.20:47616"));
        assert_eq!(worker_of(&cfg, &store), None);
        store.set("http://192.168.1.20:47616", "tok").unwrap();
        assert_eq!(
            worker_of(&cfg, &store),
            Some(("http://192.168.1.20:47616".into(), "tok".into()))
        );
        // forgotten: the token leaves the store and the address leaves config.json
        forget_worker(&mut cfg, &store);
        assert_eq!(worker_address(&cfg), None);
        assert_eq!(store.get("http://192.168.1.20:47616"), None);
        assert!(
            !std::fs::read_to_string(dir.join("config.json"))
                .unwrap_or_default()
                .contains("tok")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Wait for job `id` to end, and give what the card shows for it.
    fn ended(id: u64, within: Duration) -> View {
        let t0 = Instant::now();
        loop {
            let v = views()
                .into_iter()
                .find(|v| v.id == id)
                .expect("the job is on the card");
            if v.phase.finished() {
                return v;
            }
            assert!(t0.elapsed() < within, "still going after {within:?}: {v:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn with_the_worker_and_the_engine_both_away_the_song_is_still_added() {
        let dir = std::env::temp_dir().join(format!("qrs-enginefallback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (inbox, songs) = (dir.join("inbox"), dir.join("songs"));
        std::fs::create_dir_all(&inbox).unwrap();
        std::fs::create_dir_all(&songs).unwrap();
        let file = inbox.join("Example Artist - Test Tone.wav");
        std::fs::write(&file, crate::addsong::tests::wav(1.0)).unwrap();
        // nothing listens at either address: a paired worker that is switched off, and no engine here
        let mut cfg = Config::load(dir.join("config.json"));
        cfg.set(KEY_URL, "http://127.0.0.1:9");
        let worker = || Some(("http://127.0.0.1:9".to_string(), "tok".to_string()));
        let ctx = egui::Context::default();

        let v = ended(
            import_with(&cfg, worker(), &file, &songs, false, ctx.clone()),
            Duration::from_secs(30),
        );
        assert!(
            matches!(&v.phase, Phase::Done { message } if message.contains("plain play-along")),
            "{v:?}"
        );
        assert!(songs.join("Example Artist - Test Tone.feedpak").is_dir());
        assert!(take_rescan());

        // the same file again: said as it is, with nothing changed and nothing sent
        let v = ended(
            import_with(&cfg, worker(), &file, &songs, false, ctx.clone()),
            Duration::from_secs(30),
        );
        assert_eq!(v.phase, Phase::AlreadyThere);
        assert_eq!(v.stage(), "ALREADY IN YOUR LIBRARY");
        // a second copy is the engine's to make: with none answering, that is said
        let v = ended(
            import_with(&cfg, worker(), &file, &songs, true, ctx),
            Duration::from_secs(30),
        );
        assert!(
            matches!(&v.phase, Phase::Failed(why) if why.contains("needs the song engine")),
            "{v:?}"
        );
        assert_eq!(std::fs::read_dir(&songs).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// By hand, against a real engine on this computer with its models and its online part
    /// (`uv run --extra models --extra online songengine serve --port 47631` in `engine/`), and the network:
    #[test]
    fn only_an_engine_on_this_computer_is_started_for_a_search() {
        assert!(is_here("http://127.0.0.1:47616"));
        assert!(is_here("http://localhost:47616/"));
        assert!(!is_here("http://192.168.1.152:47616"));
        assert!(!is_here("http://spark-ca4b.local:47616"));
        assert!(is_here("http://[::1]:47616"));
        assert!(!is_here("http://127.0.0.10:47616"));
        // an address somewhere else is never started from here
        let mut cfg = Config::default();
        cfg.set(KEY_URL, "http://192.168.1.152:9");
        assert!(!start_for_online(&cfg));
    }

    #[test]
    fn the_engine_starts_on_the_port_its_address_names() {
        assert_eq!(port_of("http://127.0.0.1:47616"), Some(47616));
        assert_eq!(port_of("http://localhost:9000/"), Some(9000));
        assert_eq!(port_of("http://[::1]:9001"), Some(9001));
        assert_eq!(port_of("http://localhost"), None);
        assert_eq!(port_of(qrs_engine::LOCAL), Some(47616));
    }

    /// A real start for a search, on a port of its own (an engine already running here is left alone):
    /// cargo test -p qrs-app an_engine_is_started_for_a_search -- --ignored --nocapture
    #[test]
    #[ignore]
    fn an_engine_is_started_for_a_search() {
        let mut cfg = Config::default();
        cfg.set(KEY_URL, "http://127.0.0.1:47698");
        cfg.set(KEY_DIR, concat!(env!("CARGO_MANIFEST_DIR"), "/../../engine"));
        let t = Instant::now();
        assert!(start_for_online(&cfg), "it should start");
        let end = wait_online(&cfg, Duration::from_secs(180));
        println!("answered after {:.1} s: {end:?}", t.elapsed().as_secs_f64());
        let hits = search(&base(&cfg), "Kevin MacLeod Funkorama", "youtube");
        stop_engine();
        assert_eq!(end, None);
        let hits = hits.expect("a search");
        println!("{} results, the first: {}", hits.len(), hits[0].title);
        assert!(!hits.is_empty());
        // stopped: it doesn't answer, and a second start would begin again
        assert!(health(&cfg).is_err());
    }

    /// QRS_ENGINE_URL=http://127.0.0.1:47631 cargo test -p qrs-app a_song_found_online -- --ignored --nocapture
    /// It searches for a Creative Commons track (Kevin MacLeod's "Funkorama", CC BY 4.0) and adds it.
    #[test]
    #[ignore]
    fn a_song_found_online_is_downloaded_and_made_into_a_song() {
        let url = std::env::var("QRS_ENGINE_URL").expect("QRS_ENGINE_URL");
        let dir = std::env::temp_dir().join(format!("qrs-realonline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (songs, keep) = (dir.join("songs"), dir.join("online"));
        std::fs::create_dir_all(&songs).unwrap();
        let mut cfg = Config::load(dir.join("config.json"));
        cfg.set(KEY_URL, url.clone());
        assert_eq!(online_ready(&cfg), Ok(()));
        let t0 = Instant::now();
        let hits = search(&url, "Kevin MacLeod Funkorama", "youtube").unwrap();
        println!("{} results after {:.1} s", hits.len(), t0.elapsed().as_secs_f32());
        let hit = hits
            .iter()
            .find(|h| h.title.contains("Funkorama") && h.channel.contains("Kevin MacLeod"))
            .expect("the track is among the results")
            .clone();
        println!("{} | {} | {:?}", hit.title, hit.channel, hit.duration);
        let ctx = egui::Context::default();
        let t1 = Instant::now();
        let v = ended(
            add_online(&cfg, &hit, &songs, &keep, false, ctx.clone()),
            Duration::from_secs(900),
        );
        println!("{:?} after {:.1} s", v.phase, t1.elapsed().as_secs_f32());
        assert!(matches!(&v.phase, Phase::Done { .. }), "{v:?}");
        assert_eq!(v.stage(), "ADDED TO YOUR LIBRARY");
        let packs: Vec<PathBuf> = std::fs::read_dir(&songs)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        assert_eq!(packs.len(), 1, "{packs:?}");
        println!("{}", packs[0].file_name().unwrap().to_string_lossy());
        let manifest = std::fs::read_to_string(packs[0].join("manifest.yaml")).unwrap();
        assert!(
            manifest.contains(&format!("downloaded_from: {}", hit.url)),
            "{manifest}"
        );
        assert!(manifest.contains("stems/drums.ogg") && manifest.contains("song_timeline"));
        let entries = qrs_library::scan::read_entries(&packs[0], &qrs_formats::Keys::default());
        assert!(
            entries.len() == 1 && entries[0].playable() && entries[0].stems == 6,
            "{entries:?}"
        );
        // the download is not kept once the song holds its audio
        assert_eq!(std::fs::read_dir(&keep).map(|d| d.count()).unwrap_or(0), 0);
        // again: it is there already, and the second download is not kept either
        let v = ended(
            add_online(&cfg, &hit, &songs, &keep, false, ctx),
            Duration::from_secs(300),
        );
        assert_eq!(v.phase, Phase::AlreadyThere, "{v:?}");
        assert_eq!(std::fs::read_dir(&keep).map(|d| d.count()).unwrap_or(0), 0);
        assert_eq!(std::fs::read_dir(&songs).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// By hand, against a real worker (`songengine serve --lan` on another machine):
    /// QRS_WORKER_URL=http://192.168.1.20:47616 QRS_WORKER_CODE=123456 QRS_ENGINE_AUDIO=/path/song.mp3 \
    ///   cargo test -p qrs-app a_song_is_made_on_a_real_worker -- --ignored --nocapture
    /// (QRS_WORKER_TOKEN in place of the code, for a machine paired before.)
    #[test]
    #[ignore]
    fn a_song_is_made_on_a_real_worker_and_comes_back() {
        let url = std::env::var("QRS_WORKER_URL").expect("QRS_WORKER_URL");
        let audio = PathBuf::from(std::env::var("QRS_ENGINE_AUDIO").expect("QRS_ENGINE_AUDIO"));
        let address = qrs_engine::worker::address(&url).unwrap();
        let token = match std::env::var("QRS_WORKER_TOKEN") {
            Ok(t) => t,
            Err(_) => qrs_engine::worker::pair(
                &address,
                &std::env::var("QRS_WORKER_CODE").expect("QRS_WORKER_CODE"),
                "SongFu test",
            )
            .unwrap(),
        };
        let dir = std::env::temp_dir().join(format!("qrs-realworker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = Config::load(dir.join("config.json"));
        let worker = || Some((address.clone(), token.clone()));
        let ctx = egui::Context::default();
        let t0 = Instant::now();
        let v = ended(
            import_with(&cfg, worker(), &audio, &dir, false, ctx.clone()),
            Duration::from_secs(900),
        );
        println!("{:?} after {:.1} s", v.phase, t0.elapsed().as_secs_f32());
        assert!(
            matches!(&v.phase, Phase::Done { message } if message.contains("on the worker")),
            "{v:?}"
        );
        let packs = |dir: &Path| -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".feedpak"))
                .collect();
            names.sort();
            names
        };
        assert_eq!(packs(&dir).len(), 1, "{:?}", packs(&dir));
        let pack = dir.join(&packs(&dir)[0]);
        let entries = qrs_library::scan::read_entries(&pack, &qrs_formats::Keys::default());
        assert!(entries.len() == 1 && entries[0].playable(), "{entries:?}");
        // again: it is there, said before a byte is sent
        let t1 = Instant::now();
        let v = ended(
            import_with(&cfg, worker(), &audio, &dir, false, ctx.clone()),
            Duration::from_secs(60),
        );
        assert_eq!(v.phase, Phase::AlreadyThere, "{v:?}");
        assert!(t1.elapsed() < Duration::from_secs(8));
        // and as a copy: a second song beside the first
        let v = ended(
            import_with(&cfg, worker(), &audio, &dir, true, ctx),
            Duration::from_secs(900),
        );
        assert!(matches!(&v.phase, Phase::Done { .. }), "{v:?}");
        println!("{:?}", packs(&dir));
        assert_eq!(packs(&dir).len(), 2);
        assert!(packs(&dir)[0].ends_with(" (2).feedpak") || packs(&dir)[1].ends_with(" (2).feedpak"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn muscriptors_address_is_kept_as_the_engine_needs_it() {
        assert_eq!(server_address("  "), None);
        assert_eq!(
            server_address(" 192.168.1.20:8222/ ").as_deref(),
            Some("http://192.168.1.20:8222")
        );
        assert_eq!(
            server_address("HTTPS://spark.local:8222").as_deref(),
            Some("HTTPS://spark.local:8222")
        );
        let dir = std::env::temp_dir().join(format!("qrs-muscriptor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::load(dir.join("config.json"));
        assert_eq!(muscriptor_url(&cfg), None);
        set_muscriptor_url(&mut cfg, "192.168.1.20:8222");
        // kept across a restart, under the key the transcribe job reads
        let again = Config::load(dir.join("config.json"));
        assert_eq!(again.str(KEY_MUSCRIPTOR, ""), "http://192.168.1.20:8222");
        assert_eq!(
            muscriptor_url(&again).as_deref(),
            Some("http://192.168.1.20:8222")
        );
        set_muscriptor_url(&mut cfg, "");
        assert_eq!(muscriptor_url(&Config::load(dir.join("config.json"))), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_job_carries_the_chosen_models_and_what_was_agreed_to() {
        let dir = std::env::temp_dir().join(format!("qrs-modelcfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::load(dir.join("config.json"));
        // nothing chosen: nothing is named, so the engine uses its defaults (which allow commercial use)
        let o = import_options(&cfg, false);
        assert_eq!(
            (o.stem_model, o.beat_model, o.noncommercial_ok.len()),
            (None, None, 0)
        );
        assert_eq!(
            import_options(&cfg, false).to_json(),
            serde_json::json!({"stems": true, "beats": true})
        );
        choose_model(&mut cfg, "stems", Some("htdemucs"));
        agree(&mut cfg, "research_only");
        agree(&mut cfg, "research_only");
        assert_eq!(chosen_model(&cfg, "stems").as_deref(), Some("htdemucs"));
        assert_eq!(chosen_model(&cfg, "beats"), None);
        assert_eq!(agreed(&cfg), ["research_only"]);
        assert_eq!(
            import_options(&cfg, true).to_json(),
            serde_json::json!({"stems": true, "beats": true, "stem_model": "htdemucs",
                "noncommercial_ok": ["research_only"], "if_exists": "copy"})
        );
        // kept across a restart, and a choice can be taken back
        let mut again = Config::load(dir.join("config.json"));
        assert_eq!(chosen_model(&again, "stems").as_deref(), Some("htdemucs"));
        choose_model(&mut again, "stems", None);
        assert_eq!(
            chosen_model(&Config::load(dir.join("config.json")), "stems"),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_model_in_use_is_the_chosen_one_or_the_engines_default() {
        let m = |step: &str, id: &str, default: bool| qrs_engine::Model {
            step: step.into(),
            id: id.into(),
            name: id.into(),
            licence: "MIT".into(),
            commercial: true,
            default,
            installed: true,
            about: String::new(),
            terms: String::new(),
        };
        let list = [
            m("stems", "six", true),
            m("stems", "four", false),
            m("beats", "final0", true),
        ];
        assert_eq!(picked(&list, "stems", None).map(|m| m.id.as_str()), Some("six"));
        assert_eq!(
            picked(&list, "stems", Some("four")).map(|m| m.id.as_str()),
            Some("four")
        );
        // a choice this engine doesn't have (another version's): its default, and a beats model is no stems model
        assert_eq!(
            picked(&list, "stems", Some("gone")).map(|m| m.id.as_str()),
            Some("six")
        );
        assert_eq!(
            picked(&list, "stems", Some("final0")).map(|m| m.id.as_str()),
            Some("six")
        );
        assert_eq!(picked(&list, "tabs", None), None);
    }

    #[test]
    fn the_workers_line_says_how_it_stands() {
        let h = |missing: &[&str]| Health {
            version: "0.1.0".into(),
            installed: vec![],
            missing: missing.iter().map(|m| m.to_string()).collect(),
            busy: false,
            online: false,
        };
        assert_eq!(worker_words(&None), ("Asking it\u{2026}".into(), 3));
        assert_eq!(
            worker_words(&Some(Ok(h(&[])))),
            ("Ready, version 0.1.0".into(), 2)
        );
        assert_eq!(worker_words(&Some(Ok(h(&["demucs"])))).1, 1);
        assert_eq!(
            worker_words(&Some(Err("the song engine isn't answering (timeout)".into()))),
            (
                "Not answering: songs are made on this computer meanwhile".into(),
                0
            )
        );
        assert_eq!(
            worker_words(&Some(Err("this machine isn't paired with the worker".into()))),
            ("It no longer knows this computer: pair again".into(), 0)
        );
    }
}

#[cfg(test)]
#[test]
fn a_muscriptor_health_answer_is_read() {
    assert!(health_words(200, r#"{"status":"ok"}"#).is_ok());
    assert!(
        health_words(200, r#"{"status":"loading"}"#)
            .unwrap_err()
            .contains("loading")
    );
    assert!(health_words(200, "<html>").is_err(), "not MuScriptor");
    assert!(health_words(404, "").unwrap_err().contains("404"));
}

/// A real transcription through the app's own code: the notes reach the roll's store as they arrive.
/// QRS_ENGINE_URL=http://127.0.0.1:47697 QRS_PACK=/path/Song.feedpak cargo test -p qrs-app notes_arrive -- --ignored --nocapture
#[cfg(test)]
#[test]
#[ignore]
fn notes_arrive_while_they_are_written() {
    let mut cfg = Config::default();
    cfg.set(KEY_URL, std::env::var("QRS_ENGINE_URL").unwrap());
    let pack = PathBuf::from(std::env::var("QRS_PACK").unwrap());
    let ctx = egui::Context::default();
    let t = Instant::now();
    let id = transcribe(&cfg, &pack, "test", ctx);
    let mut seen: Vec<(f64, usize, bool)> = Vec::new();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        if let Some(l) = live_notes(&pack) {
            let n: usize = l.notes.values().map(Vec::len).sum();
            if seen.last().is_none_or(|s| s.1 != n || s.2 != l.finished) {
                seen.push((t.elapsed().as_secs_f64(), n, l.finished));
            }
            if l.finished {
                break;
            }
        }
        assert!(t.elapsed().as_secs() < 300, "too long");
    }
    for s in &seen {
        println!(
            "{:>5.1} s  {:>5} notes  {}",
            s.0,
            s.1,
            if s.2 { "finished" } else { "" }
        );
    }
    let partial = seen.iter().filter(|s| !s.2 && s.1 > 0).count();
    assert!(partial >= 2, "the notes came in steps while it ran");
    let _ = id;
}

#[cfg(test)]
mod job_counts {
    use super::*;

    #[test]
    fn a_failed_job_counts_a_kind_of_error_and_never_its_words() {
        let o = outcome(
            "import",
            &Phase::Failed(
                "The song engine stopped answering (Superstition.mp3). What it was making was not kept."
                    .into(),
            ),
            Duration::from_secs(63),
            true,
        );
        assert_eq!(o.result, "failed");
        assert_eq!(o.error, Some("unreachable"));
        assert_eq!(o.seconds, 65);
        assert!(o.on_worker);
        let words = format!("{o:?}");
        assert!(!words.contains("Superstition") && !words.contains("answering"));
    }

    #[test]
    fn job_ends_are_counted_by_kind() {
        let took = Duration::from_secs(1);
        let ok = outcome("chords", &Phase::Done { message: "x".into() }, took, false);
        assert_eq!((ok.result, ok.error, ok.seconds), ("ok", None, 0));
        assert_eq!(
            outcome("import", &Phase::AlreadyThere, took, false).result,
            "already_there"
        );
        assert_eq!(
            outcome("notes", &Phase::Cancelled, took, false).result,
            "cancelled"
        );
        assert_eq!(job_name(&Kind::BeatsUndo), None);
        assert_eq!(job_name(&Kind::Transcribe(PathBuf::new())), Some("notes"));
    }

    #[test]
    fn failures_map_to_a_fixed_list() {
        for (why, kind) in [
            ("CUDA out of memory. Tried to allocate 2 GiB", "out_of_memory"),
            ("ffmpeg was not found", "no_ffmpeg"),
            (
                "A second copy needs the song engine: start it in Settings",
                "no_engine",
            ),
            (
                "the song engine isn't answering (connection refused)",
                "unreachable",
            ),
            (
                "The worker stopped answering (reset). Nothing was brought back.",
                "unreachable",
            ),
            ("the audio didn't reach the worker: broken pipe", "unreachable"),
            (
                "notes.txt couldn't be read as audio (no audio in it)",
                "bad_audio",
            ),
            ("The download gave no file.", "download"),
            ("the song engine's answer made no sense: eof", "malformed"),
            ("Something new and strange", "other"),
        ] {
            assert_eq!(error_kind(why), kind, "{why}");
        }
    }
}
