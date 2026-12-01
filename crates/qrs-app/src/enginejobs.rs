//! The song engine in the app (new in this fork): jobs that make a song from an audio file with stems and a beat
//! grid, or find the beats of a song that has none (`qrs_engine`, the Python service in `engine/`). Each job is
//! followed on a thread of its own and shown on a card at the bottom right of every page: what it is doing, how far
//! along, Cancel; then what it made, or why not.
//!
//! The engine is on this computer. A job names files by path, nothing is uploaded, and with no engine running the
//! app works as before: Add a song makes a plain play-along (`crate::addsong`).
//!
//! config.json: `engine_url` (where the engine answers; its usual local address unless set), `engine_dir` (the
//! folder holding the engine, for Start).

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use qrs_engine::{Client, Health, ImportOptions, Job, State};
use qrs_library::Config;
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle, interact};

pub const KEY_URL: &str = "engine_url";
pub const KEY_DIR: &str = "engine_dir";

/// How long a finished job stays on the card (a failure stays until it's dismissed).
const DONE_FOR: Duration = Duration::from_secs(20);
const CANCELLED_FOR: Duration = Duration::from_secs(4);
/// The most rows on the card.
const ROWS: usize = 3;

/// What a job is for.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A song from an audio file (its name).
    Import,
    /// The beats of a song that exists (the pack's path, for putting them back).
    Beats(PathBuf),
    /// A song's own beats put back.
    BeatsUndo,
}

/// Where a job is, as the card draws it.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Asked for, not yet answered by the engine.
    Starting,
    Going {
        step: String,
        progress: f32,
        queued: bool,
    },
    Done {
        message: String,
        pack: Option<String>,
    },
    Failed(String),
    Cancelled,
}

impl Phase {
    pub fn finished(&self) -> bool {
        matches!(self, Phase::Done { .. } | Phase::Failed(_) | Phase::Cancelled)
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
            (Phase::Done { .. }, Kind::Import) => "ADDED TO YOUR LIBRARY".into(),
            (Phase::Done { .. }, Kind::Beats(_)) => "BEATS FOUND".into(),
            (Phase::Done { .. }, Kind::BeatsUndo) => "ITS OWN BEATS ARE BACK".into(),
            (Phase::Failed(_), _) => "DIDN'T WORK".into(),
            (Phase::Cancelled, _) => "CANCELLED".into(),
        }
    }

    /// The line under the name.
    pub fn line(&self) -> String {
        match &self.phase {
            Phase::Starting => "Asking the song engine\u{2026}".into(),
            Phase::Going { queued: true, .. } => "One job at a time: this one is next.".into(),
            Phase::Going { progress, .. } => format!("{}%", (progress * 100.0).round() as u32),
            Phase::Done { message, .. } => message.clone(),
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

/// Where the engine answers.
pub fn base(cfg: &Config) -> String {
    let url = cfg.str(KEY_URL, qrs_engine::LOCAL);
    if url.trim().is_empty() {
        qrs_engine::LOCAL.into()
    } else {
        url
    }
}

fn client(cfg: &Config) -> Result<Client, String> {
    Client::at(&base(cfg)).map_err(|e| e.to_string())
}

/// Is an engine answering, and what does it have? (Asked there and then: a local address answers or refuses at
/// once.)
pub fn health(cfg: &Config) -> Result<Health, String> {
    client(cfg)?.health().map_err(|e| e.to_string())
}

/// An engine is answering with the models an import needs.
pub fn ready(cfg: &Config) -> bool {
    health(cfg).is_ok_and(|h| h.missing.is_empty())
}

/// True once after a job made or changed a song.
pub fn take_rescan() -> bool {
    RESCAN.swap(false, Ordering::AcqRel)
}

fn phase_of(job: &Job) -> Phase {
    match job.state {
        State::Queued | State::Running => Phase::Going {
            step: job.step.clone(),
            progress: job.progress.clamp(0.0, 1.0),
            queued: job.state == State::Queued,
        },
        State::Done => Phase::Done {
            message: job.message.clone(),
            pack: job.pack().map(str::to_string),
        },
        State::Failed => Phase::Failed(job.message.clone()),
        State::Cancelled => Phase::Cancelled,
    }
}

/// Start a job and follow it to its end on a thread of its own.
fn track(
    cfg: &Config,
    kind: Kind,
    name: String,
    ctx: egui::Context,
    start: impl FnOnce(&Client) -> Result<Job, qrs_engine::Error> + Send + 'static,
) -> u64 {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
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
    let base = base(cfg);
    std::thread::spawn(move || {
        let set = |p: Phase| {
            *phase.lock().unwrap_or_else(|e| e.into_inner()) = p;
            ctx.request_repaint();
        };
        let client = match Client::at(&base) {
            Ok(c) => c,
            Err(e) => return set(Phase::Failed(e.to_string())),
        };
        let mut job = match start(&client) {
            Ok(j) => j,
            Err(e) => return set(Phase::Failed(sentence(&e.to_string()))),
        };
        let mut asked_cancel = false;
        let mut misses = 0;
        loop {
            set(phase_of(&job));
            if job.state.finished() {
                if job.state == State::Done {
                    RESCAN.store(true, Ordering::Release);
                }
                let _ = client.forget(&job.id);
                return;
            }
            if cancel.load(Ordering::Relaxed) && !asked_cancel {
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
                        return set(Phase::Failed(format!(
                            "The song engine stopped answering ({e}). What it was making was not kept."
                        )));
                    }
                }
            }
        }
    });
    id
}

/// An error's words as a sentence.
fn sentence(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => format!("{}{}.", f.to_uppercase(), c.as_str().trim_end_matches('.')),
        None => String::new(),
    }
}

/// Make a song from an audio file with the engine: stems, a beat grid, a preview clip.
pub fn import(cfg: &Config, file: &Path, songs_dir: &Path, ctx: egui::Context) -> u64 {
    let name = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (source, out) = (
        file.to_string_lossy().into_owned(),
        songs_dir.to_string_lossy().into_owned(),
    );
    track(cfg, Kind::Import, name, ctx, move |c| {
        c.import(&source, &out, &ImportOptions::default())
    })
}

/// Find the beats of a song that exists.
pub fn find_beats(cfg: &Config, pack: &Path, title: &str, ctx: egui::Context) -> u64 {
    let p = pack.to_string_lossy().into_owned();
    track(
        cfg,
        Kind::Beats(pack.to_path_buf()),
        title.to_string(),
        ctx,
        move |c| c.find_beats(&p),
    )
}

/// Put a song's own beats back.
pub fn restore_beats(cfg: &Config, pack: &Path, title: &str, ctx: egui::Context) -> u64 {
    let p = pack.to_string_lossy().into_owned();
    track(cfg, Kind::BeatsUndo, title.to_string(), ctx, move |c| {
        c.restore_beats(&p)
    })
}

pub fn cancel(id: u64) {
    if let Some(j) = jobs().iter().find(|j| j.id == id) {
        j.cancel.store(true, Ordering::Relaxed);
    }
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

// -- the engine process ----------------------------------------------------------------------------------------------

/// The folder that holds the engine: config's `engine_dir`, else an `engine` folder beside the app or above it
/// (a build run from its source tree).
pub fn engine_dir(cfg: &Config) -> Option<PathBuf> {
    let set = cfg.str(KEY_DIR, "");
    if !set.trim().is_empty() {
        let p = PathBuf::from(set.trim());
        return p.join("pyproject.toml").is_file().then_some(p);
    }
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .skip(1)
        .take(6)
        .map(|d| d.join("engine"))
        .find(|d| d.join("pyproject.toml").is_file() && d.join("src/songengine").is_dir())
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

/// Start the engine in `dir` with uv, its models included. It answers a few seconds later.
pub fn start_engine(dir: &Path) -> Result<(), String> {
    if started_here() {
        return Ok(());
    }
    let child = Command::new("uv")
        .args(["run", "--extra", "models", "songengine", "serve"])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            format!("couldn't start it with uv ({e}). uv must be installed: see https://docs.astral.sh/uv/")
        })?;
    *CHILD.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
    Ok(())
}

/// Stop the engine this app started (one started elsewhere is left alone).
pub fn stop_engine() {
    if let Some(mut ch) = CHILD.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = ch.kill();
        let _ = ch.wait();
    }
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
    let row_h = px(82.0);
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
    let h = pad + head_h + shown.len() as f32 * row_h + if more > 0 { px(20.0) } else { 0.0 } + pad - px(8.0);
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
        (p, _) if p.finished() => keys.push(("\u{d7}", "dismiss", false)),
        _ => keys.push(("Cancel", "cancel", false)),
    }
    let kh = px(34.0);
    let ky = r.min.y + px(12.0) + (r.height() - px(12.0) - kh) / 2.0 - px(4.0);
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
        &v.stage(),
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
        None => {
            let failed = matches!(v.phase, Phase::Failed(_));
            let lr = text::draw(
                &p,
                &v.line(),
                pos2(r.min.x, ly),
                Align2::LEFT_TOP,
                Style::new(12.0, 500, if failed { th.text } else { th.caption }),
                Some(tw),
            );
            if failed {
                // (why, in full when the line was cut short)
                interact(ui, lr, ("engine-why", v.id), Sense::hover()).on_hover_text(v.line());
            }
        }
    }
    match clicked {
        Some("cancel") => cancel(v.id),
        Some("dismiss") => dismiss(v.id),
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
pub fn stage_shot(name: &str) {
    jobs().clear();
    let Some(what) = name.strip_prefix("71e_engine_") else {
        return;
    };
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
    let going = |step: &str, progress: f32, queued: bool| Phase::Going {
        step: step.into(),
        progress,
        queued,
    };
    match what.split('-').next().unwrap_or("") {
        "running" => {
            add(
                Kind::Import,
                "Kevin MacLeod - Funkorama",
                going("Separating the instruments", 0.42, false),
            );
            add(
                Kind::Beats(PathBuf::from("x.feedpak")),
                "Another Song",
                going("Waiting its turn", 0.0, true),
            );
        }
        "done" => {
            add(
                Kind::Import,
                "Kevin MacLeod - Funkorama",
                Phase::Done {
                    message: "Added Kevin MacLeod - Funkorama".into(),
                    pack: None,
                },
            );
            add(
                Kind::Beats(PathBuf::from("x.feedpak")),
                "Another Song",
                Phase::Done {
                    message: "Found 830 beats in 207 bars".into(),
                    pack: None,
                },
            );
        }
        "failed" => add(
            Kind::Import,
            "notes",
            Phase::Failed("notes.txt couldn't be read as audio (no audio in it)".into()),
        ),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(kind: Kind, phase: Phase) -> View {
        View {
            id: 1,
            kind,
            name: "A Song".into(),
            phase,
        }
    }

    #[test]
    fn a_job_says_where_it_is() {
        let going = |progress, queued| Phase::Going {
            step: "Separating the instruments".into(),
            progress,
            queued,
        };
        let v = view(Kind::Import, going(0.42, false));
        assert_eq!(
            (v.stage(), v.line()),
            ("SEPARATING THE INSTRUMENTS".into(), "42%".into())
        );
        assert_eq!(v.bar(), Some(Some(0.42)));
        let v = view(Kind::Import, going(0.0, true));
        assert_eq!(v.stage(), "WAITING ITS TURN");
        assert_eq!(v.bar(), None);
        assert_eq!(view(Kind::Import, Phase::Starting).bar(), Some(None));
        let done = Phase::Done {
            message: "Found 830 beats in 207 bars".into(),
            pack: None,
        };
        assert_eq!(
            view(Kind::Beats(PathBuf::new()), done.clone()).stage(),
            "BEATS FOUND"
        );
        assert_eq!(view(Kind::Import, done.clone()).stage(), "ADDED TO YOUR LIBRARY");
        assert_eq!(
            view(Kind::BeatsUndo, done.clone()).line(),
            "Found 830 beats in 207 bars"
        );
        let failed = view(Kind::Import, Phase::Failed("x couldn't be read as audio".into()));
        assert_eq!(
            (failed.stage(), failed.line()),
            ("DIDN'T WORK".into(), "x couldn't be read as audio".into())
        );
        assert!(failed.phase.finished() && !going(0.5, false).finished());
    }

    #[test]
    fn the_engines_job_becomes_what_the_card_shows() {
        let job = |state, progress, message: &str, result: serde_json::Value| Job {
            id: "a".into(),
            kind: "import".into(),
            state,
            step: "Finding the beats".into(),
            progress,
            message: message.into(),
            result,
        };
        assert_eq!(
            phase_of(&job(State::Running, 0.85, "", serde_json::Value::Null)),
            Phase::Going {
                step: "Finding the beats".into(),
                progress: 0.85,
                queued: false
            }
        );
        assert!(matches!(
            phase_of(&job(State::Queued, 0.0, "", serde_json::Value::Null)),
            Phase::Going { queued: true, .. }
        ));
        assert_eq!(
            phase_of(&job(
                State::Done,
                1.0,
                "Added A - B",
                serde_json::json!({"pack": "/s/A - B.feedpak"})
            )),
            Phase::Done {
                message: "Added A - B".into(),
                pack: Some("/s/A - B.feedpak".into())
            }
        );
        assert_eq!(
            phase_of(&job(
                State::Failed,
                0.2,
                "no audio in it",
                serde_json::Value::Null
            )),
            Phase::Failed("no audio in it".into())
        );
        assert_eq!(
            phase_of(&job(State::Cancelled, 0.2, "", serde_json::Value::Null)),
            Phase::Cancelled
        );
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
}
