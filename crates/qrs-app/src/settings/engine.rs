//! Settings › Library's SONG ENGINE card (new in this fork): installing the song engine on this computer, updating
//! and removing it, whether it is running, Start and Stop, and pairing a worker on another computer.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Align2, Rect, Ui, pos2, vec2};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle};

use super::{SettingsView, caption_lines, snap};
use crate::engineinstall::{self as install, Installed, Job, Manifest, Phase, Progress, Sizes};
use crate::enginejobs as engine;
use crate::state::{AppState, AudioMode};

/// What the card last found, and when (asked again every two seconds while the page is up), and what is typed
/// in the worker's two boxes.
#[derive(Default)]
pub struct EngineCard {
    found: Option<(Instant, Result<qrs_engine::Health, String>)>,
    card_h: f32,
    /// The worker's address as typed, before pairing.
    address_in: String,
    /// The pairing code as typed (never kept: cleared once it is sent).
    code_in: String,
    /// The engine answering here that this app didn't start (its process id), asked with `found`.
    outside: Option<u32>,
    /// A restart from here under way: how it went, once it has.
    restarting: Option<Arc<Mutex<Option<Result<(), String>>>>>,
    /// Where the engine is and what is installed, asked with `found`.
    facts: Option<Facts>,
    /// "Remove the song engine" was pressed: the card asks before it deletes.
    confirm_remove: bool,
}

/// What the card finds on the disk (asked every two seconds, not every frame).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// The engine the app would start.
    pub dir: Option<PathBuf>,
    /// The engine installed from this card, when that is the one the app would start.
    pub managed: Option<Installed>,
    /// Megabytes free where an install would go.
    pub free: Option<u64>,
}

/// What the card's part for this computer shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Local {
    /// An install, update, change or removal under way.
    Working(Job, Progress),
    Failed(Job, String),
    /// No engine here. `cannot`: why none can be installed (no build for this computer: `unsupported`, or a disk
    /// too small).
    Absent {
        sizes: Option<Sizes>,
        cannot: Option<String>,
        unsupported: bool,
    },
    /// An engine the app can start. `managed`: installed from this card (it can be updated and removed here).
    /// `update`: this SongFu's release has another engine (its version, and the most an update downloads, in MB).
    Present {
        folder: PathBuf,
        managed: bool,
        update: Option<(String, Option<u64>)>,
        online: bool,
        /// Where the source of the FFmpeg that came with a managed engine is.
        ffmpeg_source: Option<String>,
    },
}

/// What to show for this computer.
pub fn local_view(
    phase: &Phase,
    facts: &Facts,
    release: Option<&Result<Manifest, String>>,
    key: Option<&str>,
    nvidia: bool,
) -> Local {
    match phase {
        Phase::Working(job, pr) => return Local::Working(*job, pr.clone()),
        Phase::Failed(job, why) => return Local::Failed(*job, why.clone()),
        _ => {}
    }
    let release = release.and_then(|r| r.as_ref().ok());
    let sizes = release
        .zip(key)
        .and_then(|(m, k)| install::sizes_for(m, k, nvidia));
    if let Some(dir) = &facts.dir {
        let update = facts
            .managed
            .as_ref()
            .zip(release)
            .filter(|(i, m)| install::update_offered(i, m))
            .map(|(_, m)| (m.version.clone(), sizes.map(|s| s.download_mb)));
        return Local::Present {
            folder: dir.clone(),
            managed: facts.managed.is_some(),
            update,
            online: facts.managed.as_ref().is_some_and(|i| i.has("online")),
            ffmpeg_source: facts.managed.as_ref().and_then(|i| i.ffmpeg_source.clone()),
        };
    }
    let unsupported = key.is_none() || release.is_some_and(|m| m.uv.is_none());
    let cannot = if unsupported {
        Some("The song engine has no build for this kind of computer.".to_string())
    } else {
        sizes.and_then(|s| install::too_small(s.disk_mb, facts.free))
    };
    Local::Absent {
        sizes,
        cannot,
        unsupported,
    }
}

/// What an install takes, said before it starts.
pub fn sizes_words(sizes: Option<Sizes>) -> String {
    let gb = |mb: u64| {
        if mb >= 1000 {
            format!("{:.1} GB", mb as f64 / 1000.0)
        } else {
            format!("{mb} MB")
        }
    };
    let first = match sizes {
        Some(s) => format!(
            "Installing downloads about {} and uses about {} of disk, in one folder inside SongFu's data folder.",
            gb(s.download_mb),
            gb(s.disk_mb)
        ),
        None => "Installing downloads the engine into one folder inside SongFu's data folder.".to_string(),
    };
    format!("{first} Nothing else has to be installed first, and Remove takes all of it away again.")
}

/// Screenshots: the card's part for this computer as a shot shows it, and whether its engine answers.
static STAGED: Mutex<Option<(Local, bool, bool)>> = Mutex::new(None);

/// Screenshots ("71e_engine_install", "71e_engine_install-<state>"): each state of the card, made up.
pub fn stage_shot(name: &str) {
    let sizes = Some(Sizes {
        download_mb: 400,
        disk_mb: 1100,
    });
    let present = |update: Option<(String, Option<u64>)>| Local::Present {
        folder: PathBuf::from("/Users/you/Library/Application Support/quickRS/engine/engine-0.1.5-7ba2015"),
        managed: true,
        update,
        online: true,
        ffmpeg_source: Some("https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz".into()),
    };
    let working = |job: Job, step: &str, message: &str, fraction: Option<f32>| {
        Local::Working(
            job,
            Progress {
                step: step.into(),
                message: message.into(),
                fraction,
            },
        )
    };
    let staged = match name.strip_prefix("71e_engine_install") {
        Some("") => Some((
            Local::Absent {
                sizes,
                cannot: None,
                unsupported: false,
            },
            false,
        )),
        Some("-installing") => Some((
            working(Job::Install, "uv", "Fetching uv: 9 MB of 15 MB", Some(0.6)),
            false,
        )),
        Some("-packages") => Some((
            working(
                Job::Install,
                "packages",
                "Installing the engine's packages: Downloading torch (63.1MiB)",
                None,
            ),
            false,
        )),
        Some("-failed") => Some((
            Local::Failed(
                Job::Install,
                "The download of the engine stopped (the connection was lost). Check the connection and try again: \
                 what was already fetched is kept."
                    .into(),
            ),
            false,
        )),
        Some("-nospace") => Some((
            Local::Absent {
                sizes,
                cannot: install::too_small(1100, Some(700)),
                unsupported: false,
            },
            false,
        )),
        Some("-unsupported") => Some((
            Local::Absent {
                sizes: None,
                cannot: Some("The song engine has no build for this kind of computer.".into()),
                unsupported: true,
            },
            false,
        )),
        Some("-installed") => Some((present(None), true)),
        Some("-update") => Some((present(Some(("0.1.6".into(), Some(400)))), true)),
        Some("-confirm") => Some((present(None), true)),
        Some("-removing") => Some((working(Job::Remove, "", "", None), false)),
        _ => None,
    };
    let confirm = name.ends_with("-confirm");
    *STAGED.lock().unwrap_or_else(|e| e.into_inner()) =
        staged.map(|(local, answers)| (local, answers, confirm));
}

/// The commands the card hands over with Copy. (They aren't printed on it: the app's font draws two hyphens as one
/// dash, and a command typed from that would be wrong.)
pub const WORKER_COMMAND: &str = "~/songfu-engine/songengine serve --lan";
pub const MODELS_COMMAND: &str = "~/songfu-engine/songengine setup";

/// Said on the card of an engine installed from it: FFmpeg comes with it, as a program of its own.
pub const FFMPEG_NOTICE: &str = "It comes with FFmpeg, a separate program under the LGPL (version 2.1 or later). \
                                 FFmpeg's licence and the address of its source are beside it, in the folder's bin.";

/// The notice with the address of FFmpeg's source, when the install recorded it.
pub fn ffmpeg_notice(source: Option<&str>) -> String {
    match source {
        Some(s) => format!("{FFMPEG_NOTICE} Its source: {s}"),
        None => FFMPEG_NOTICE.to_string(),
    }
}

/// The status line: its words, and how it stands (0 off, 1 running without models, 2 running).
pub fn status_words(found: &Result<qrs_engine::Health, String>) -> (String, u8) {
    match found {
        Ok(h) if h.missing.is_empty() => (format!("Running, version {}", h.version), 2),
        Ok(h) => (
            format!(
                "Running without its models ({} missing)",
                qrs_engine::model_names(&h.missing)
            ),
            1,
        ),
        Err(_) => ("Not running".into(), 0),
    }
}

impl SettingsView {
    pub(super) fn draw_engine(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(22.0);
        let wd_all = snap(body.width().min(760.0));
        let h = if self.engine.card_h > 0.0 {
            self.engine.card_h
        } else {
            px(170.0)
        };
        let card = Rect::from_min_size(body.min, vec2(wd_all, h));
        paint::card(&p, card, 24.0, false);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let shots = st.audio_mode == AudioMode::Shots;
        // a worker just paired: its address is written down (the token is in the credential store already)
        if let Some(address) = engine::take_paired() {
            st.config.set(engine::KEY_WORKER, address);
            let _ = st.config.save();
            self.engine.address_in.clear();
            self.say("Paired: songs you add are made on the worker");
        }
        // (screenshots ask no worker: a shot stages one, `enginejobs::stage_shot`)
        let worker = engine::worker_view(&st.config, !shots, &ctx);
        let mut y = self.heading(
            &p,
            "SONG ENGINE",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            if worker.is_some() {
                "on this computer and the worker you paired; your songs go nowhere else"
            } else {
                "runs on this computer; your songs are sent nowhere"
            },
            "",
        );
        // (screenshots ask nothing: the card as with no engine)
        let stale = self
            .engine
            .found
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(2));
        if stale {
            let found = if shots {
                Err("not asked".to_string())
            } else {
                engine::health(&st.config)
            };
            self.engine.outside = match &found {
                Ok(_) => engine::started_outside(&engine::base(&st.config)),
                Err(_) => None,
            };
            self.engine.found = Some((Instant::now(), found));
            let dir = engine::engine_dir(&st.config);
            let home = install::home(&st.config);
            let managed = dir
                .as_deref()
                .filter(|d| install::is_installed_engine(d))
                .and_then(|_| install::installed(&home));
            self.engine.facts = Some(Facts {
                free: if dir.is_none() {
                    install::free_mb(&home)
                } else {
                    None
                },
                dir,
                managed,
            });
        }
        // an install, update or removal that has just ended: said once
        match install::take_finished() {
            Some(Phase::Done(job)) => {
                self.engine.found = None;
                self.say(match job {
                    Job::Install => "The song engine is installed: it answers in a few seconds",
                    Job::Update => "The song engine is updated: it answers in a few seconds",
                    Job::Add("online") => "The online part is installed: you can find songs online",
                    Job::Add(_) => "Installed: the song engine starts again with it",
                    Job::RemovePart(_) => "The online part is removed",
                    Job::UpdateOnline => "The online part is updated",
                    Job::Remove => "The song engine is removed",
                });
            }
            Some(Phase::Removed(mb)) => {
                self.engine.found = None;
                self.say(if mb >= 100 {
                    format!(
                        "The song engine is removed: {:.1} GB of disk is free again. Your songs and settings are \
                         untouched",
                        mb as f64 / 1000.0
                    )
                } else {
                    "The song engine is removed. Your songs and settings are untouched".to_string()
                });
            }
            _ => {}
        }
        let finished = self
            .engine
            .restarting
            .as_ref()
            .and_then(|r| r.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some(r) = finished {
            self.engine.restarting = None;
            self.engine.found = None;
            match r {
                Ok(()) => self.say("Restarted the song engine from SongFu: it answers in a few seconds"),
                Err(e) => self.say(format!("The song engine didn't restart: {e}")),
            }
        }
        let found = self
            .engine
            .found
            .as_ref()
            .map(|f| f.1.clone())
            .unwrap_or(Err(String::new()));
        let staged = if shots {
            STAGED.lock().unwrap_or_else(|e| e.into_inner()).clone()
        } else {
            None
        };
        let facts = self.engine.facts.clone().unwrap_or_default();
        let mut confirm = self.engine.confirm_remove;
        let (local, found) = match staged {
            Some((local, answers, asks)) => {
                confirm = asks;
                let found = if answers {
                    Ok(qrs_engine::Health {
                        version: "0.1.5".into(),
                        installed: vec![],
                        missing: vec![],
                        busy: false,
                        online: true,
                    })
                } else {
                    Err("not asked".to_string())
                };
                (local, found)
            }
            None => {
                // (the release is asked about only where its answer shows: no engine here, or the one from this card)
                let ask = !shots && (facts.dir.is_none() || facts.managed.is_some());
                let release = install::release(ask, &ctx);
                let local = local_view(
                    &install::phase(),
                    &facts,
                    release.as_ref(),
                    install::platform_key(),
                    install::has_nvidia(),
                );
                (local, found)
            }
        };
        let bh = px(42.0);
        let style = ButtonStyle {
            size: 13.0,
            r: Some(12.0),
            ..Default::default()
        };
        let status = |words: &str, dot: egui::Color32, y: f32| {
            p.circle_filled(pos2(x + px(5.0), y + px(10.0)), px(4.0), dot);
            text::draw(
                &p,
                words,
                pos2(x + px(18.0), y),
                Align2::LEFT_TOP,
                Style::new(15.0, 800, th.text),
                Some(wd - px(18.0)),
            )
            .max
            .y + px(8.0)
        };
        let (mut level, mut here) = (0u8, false);
        match &local {
            Local::Working(job, pr) => {
                y = status(install::doing(*job), th.accent_ink, y);
                let saying = match (*job, pr.message.trim()) {
                    (Job::Remove, _) => "Stopping it and deleting its folder.",
                    (_, "") => "Starting.",
                    (_, m) => m,
                };
                y = caption_lines(&p, saying, x, y, wd, 13.0, 2) + px(10.0);
                // the step's own progress, when the step knows it
                let track = Rect::from_min_size(pos2(x, y), vec2(wd, px(6.0)));
                p.rect_filled(track, px(3.0), th.divider);
                if let Some(f) = pr.fraction {
                    let done = Rect::from_min_size(track.min, vec2(wd * f.clamp(0.0, 1.0), px(6.0)));
                    p.rect_filled(done, px(3.0), th.accent);
                }
                y += px(6.0) + px(10.0);
                if *job != Job::Remove {
                    y = caption_lines(
                        &p,
                        "It takes a few minutes, most of it downloading. You can keep playing meanwhile.",
                        x,
                        y,
                        wd,
                        12.0,
                        2,
                    ) + px(12.0);
                    let label = "Cancel";
                    let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                    self.button(
                        ui,
                        Rect::from_min_size(pos2(x, y), vec2(bw, bh)),
                        label,
                        "",
                        "engine:cancel",
                        style,
                    );
                    y += bh;
                }
                y += px(18.0);
                ctx.request_repaint_after(Duration::from_millis(250));
            }
            Local::Failed(job, why) => {
                y = status(install::failed(*job), th.miss, y);
                y = caption_lines(&p, why, x, y, wd, 13.0, 5) + px(12.0);
                let mut bx = x;
                for (label, action, primary) in [
                    ("Try again", "engine:retry", true),
                    ("OK", "engine:dismiss", false),
                ] {
                    let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                    self.button(
                        ui,
                        Rect::from_min_size(pos2(bx, y), vec2(bw, bh)),
                        label,
                        "",
                        action,
                        ButtonStyle { primary, ..style },
                    );
                    bx += bw + px(10.0);
                }
                y += bh + px(18.0);
            }
            Local::Absent {
                sizes,
                cannot,
                unsupported,
            } => {
                y = status("Not installed", th.caption, y);
                let about = if worker.is_some() {
                    "Add a song is made on the worker you paired. Find the beats (in the library) and Find a song \
                     online need the engine on this computer."
                } else {
                    "Without it, Add a song makes a plain play-along from the file. With it, the song also gets its \
                     instruments on separate faders, its beats and bars, its chords and its notes."
                };
                y = caption_lines(&p, about, x, y, wd, 13.0, 3) + px(8.0);
                if !unsupported {
                    y = caption_lines(&p, &sizes_words(*sizes), x, y, wd, 13.0, 3) + px(12.0);
                }
                if let Some(why) = cannot {
                    let st_ = Style::new(13.0, 600, th.miss);
                    for line in text::wrap(&ctx, why, st_, wd) {
                        y = text::draw(&p, &line, pos2(x, y), Align2::LEFT_TOP, st_, None)
                            .max
                            .y;
                    }
                    y += px(12.0);
                }
                if !unsupported {
                    let label = "Install the song engine";
                    let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                    let enabled = cannot.is_none();
                    self.button(
                        ui,
                        Rect::from_min_size(pos2(x, y), vec2(bw, bh)),
                        label,
                        "",
                        "engine:install",
                        ButtonStyle {
                            enabled,
                            primary: enabled,
                            ..style
                        },
                    );
                    y += bh + px(10.0);
                }
                // (the paid service makes the same song with no install: said once, below the button, and the
                // install is neither hidden nor slowed for it)
                #[cfg(feature = "transcribed")]
                {
                    y = caption_lines(
                        &p,
                        "Or let Transcribed songs make the song for you, with nothing to install.",
                        x,
                        y,
                        wd,
                        12.0,
                        2,
                    ) + px(6.0);
                    let label = "About Transcribed songs";
                    let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                    self.button(
                        ui,
                        Rect::from_min_size(pos2(x, y), vec2(bw, bh)),
                        label,
                        "",
                        "engine:transcribed",
                        ButtonStyle { plain: true, ..style },
                    );
                    y += bh + px(10.0);
                }
                y += px(8.0);
                ctx.request_repaint_after(Duration::from_secs(2));
            }
            Local::Present {
                folder,
                managed,
                update,
                online,
                ffmpeg_source,
            } => {
                let (words, lv) = status_words(&found);
                level = lv;
                y = status(&words, [th.caption, th.accent_ink, th.hit][level as usize], y);
                let about = match level {
                    2 => {
                        "Add a song also separates the instruments and finds the beats, and Find the beats (in the \
                         library) works on any feedpak song."
                    }
                    1 if *managed => {
                        "It answers, but some of its models are missing. Repair fetches what is missing."
                    }
                    1 => {
                        "It answers, but it was installed without its models. Copy the install command, and run it \
                         on this computer."
                    }
                    _ if worker.is_some() => {
                        "Add a song is made on the worker you paired. Find the beats (in the library) needs the \
                         engine on this computer."
                    }
                    _ => {
                        "Without it, Add a song makes a plain play-along from the file. With it, the song also gets \
                         its instruments on separate faders and its beats and bars found."
                    }
                };
                y = caption_lines(&p, about, x, y, wd, 13.0, 3) + px(12.0);
                here = engine::started_here() || (shots && found.is_ok());
                let (label, action, enabled) = if self.engine.restarting.is_some() {
                    ("Restarting\u{2026}", "", false)
                } else if here {
                    ("Stop the engine", "engine:stop", true)
                } else if level > 0 && self.engine.outside.is_some() {
                    // (started by hand or by an older quickRS: stopped, and started again from here with what it needs)
                    ("Restart it from SongFu", "engine:restart", true)
                } else if level > 0 {
                    // (an engine this computer can't stop: not the song engine's own process)
                    ("Started outside SongFu", "", false)
                } else {
                    ("Start the engine", "engine:start", true)
                };
                let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                self.button(
                    ui,
                    Rect::from_min_size(pos2(x, y), vec2(bw, bh)),
                    label,
                    "",
                    action,
                    ButtonStyle {
                        enabled,
                        primary: enabled && level == 0,
                        ..style
                    },
                );
                if level == 1 {
                    let (label, action) = if *managed {
                        ("Repair the song engine", "engine:install")
                    } else {
                        ("Copy the install command", "engine:copy-models")
                    };
                    let bx = x + bw + px(10.0);
                    let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                    self.button(
                        ui,
                        Rect::from_min_size(pos2(bx, y), vec2(bw, bh)),
                        label,
                        "",
                        action,
                        style,
                    );
                }
                y += bh + px(10.0);
                let where_ = format!("The engine's folder: {}", folder.display());
                y = caption_lines(&p, &where_, x, y, wd, 12.0, 3);
                if *managed {
                    let notice = ffmpeg_notice(ffmpeg_source.as_deref());
                    y = caption_lines(&p, &notice, x, y + px(4.0), wd, 12.0, 4);
                }
                y += px(12.0);
                if *managed && confirm {
                    y = caption_lines(
                        &p,
                        "Remove the song engine? It is stopped and its folder is deleted, model files included. Your \
                         songs and settings stay as they are.",
                        x,
                        y,
                        wd,
                        13.0,
                        3,
                    ) + px(10.0);
                    let mut bx = x;
                    for (label, action) in [
                        ("Remove it", "engine:remove-yes"),
                        ("Keep it", "engine:remove-no"),
                    ] {
                        let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                        self.button(
                            ui,
                            Rect::from_min_size(pos2(bx, y), vec2(bw, bh)),
                            label,
                            "",
                            action,
                            style,
                        );
                        bx += bw + px(10.0);
                    }
                    y += bh + px(12.0);
                } else if *managed {
                    if let Some((version, most)) = update {
                        let most = most.map_or(String::new(), |mb| format!(", at most about {mb} MB"));
                        y = caption_lines(
                            &p,
                            &format!(
                                "This SongFu comes with a newer engine ({version}). Updating downloads only what \
                                 changed{most}, and the engine you have keeps working until the new one is ready."
                            ),
                            x,
                            y,
                            wd,
                            13.0,
                            3,
                        ) + px(10.0);
                    }
                    let mut row: Vec<(&str, &str, bool)> = Vec::new();
                    if update.is_some() {
                        row.push(("Update the song engine", "engine:update", true));
                    }
                    if *online {
                        row.push(("Remove the online part", "engine:online-remove", false));
                    }
                    row.push(("Remove the song engine", "engine:remove", false));
                    let mut bx = x;
                    for (label, action, primary) in row {
                        let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                        if bx > x && bx + bw > x + wd {
                            bx = x;
                            y += bh + px(8.0);
                        }
                        self.button(
                            ui,
                            Rect::from_min_size(pos2(bx, y), vec2(bw, bh)),
                            label,
                            "",
                            action,
                            ButtonStyle { primary, ..style },
                        );
                        bx += bw + px(10.0);
                    }
                    y += bh + px(12.0);
                }
                y += px(6.0);
            }
        }
        if level < 2 || here || self.engine.restarting.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        // -- a worker: the engine on another computer of yours
        p.hline(x..=x + wd, y, (1.0, th.divider));
        y += px(16.0);
        y = text::caps(
            &p,
            "A WORKER ON ANOTHER COMPUTER",
            pos2(x, y),
            11.0,
            th.caption,
            Align2::LEFT_TOP,
            Some(wd),
        )
        .max
        .y + px(8.0);
        match &worker {
            Some((address, found)) => {
                let (words, level) = engine::worker_words(found);
                let dot = [th.miss, th.accent_ink, th.hit, th.caption][level as usize];
                p.circle_filled(pos2(x + px(5.0), y + px(10.0)), px(4.0), dot);
                y = text::draw(
                    &p,
                    &words,
                    pos2(x + px(18.0), y),
                    Align2::LEFT_TOP,
                    Style::new(15.0, 800, th.text),
                    Some(wd - px(18.0)),
                )
                .max
                .y + px(6.0);
                let about = match level {
                    1 => format!(
                        "Paired with {address}. It was installed without its models: copy the repair command, \
                         and run it on that computer."
                    ),
                    0 => format!("Paired with {address}. Copy its command, and run it on that computer."),
                    _ => format!(
                        "Paired with {address}. Add a song sends the audio there, the song comes back, and the \
                         worker keeps neither."
                    ),
                };
                y = caption_lines(&p, &about, x, y, wd, 13.0, 3) + px(12.0);
                let mut bx = x;
                let copy = match level {
                    0 => Some(("Copy its command", "engine:copy-worker")),
                    1 => Some(("Copy the repair command", "engine:copy-models")),
                    _ => None,
                };
                if let Some((label, action)) = copy {
                    let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                    self.button(
                        ui,
                        Rect::from_min_size(pos2(bx, y), vec2(bw, bh)),
                        label,
                        "",
                        action,
                        style,
                    );
                    bx += bw + px(10.0);
                }
                let label = "Forget this worker";
                let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                self.button(
                    ui,
                    Rect::from_min_size(pos2(bx, y), vec2(bw, bh)),
                    label,
                    "",
                    "engine:forget",
                    style,
                );
                y += bh;
                if level != 2 {
                    ctx.request_repaint_after(Duration::from_secs(1));
                }
            }
            None => {
                y = caption_lines(
                    &p,
                    "A faster computer of yours can make the songs. The guide says how to put the engine on it. \
                     Started as a worker, it shows a six-digit code: type it here once.",
                    x,
                    y,
                    wd,
                    13.0,
                    3,
                ) + px(12.0);
                // (a link to the guide, and no install button: putting the engine on another computer is a
                // documented command, D12)
                let label = "Open the worker guide";
                let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                self.button(
                    ui,
                    Rect::from_min_size(pos2(x, y), vec2(bw, bh)),
                    label,
                    "",
                    "engine:guide",
                    ButtonStyle { plain: true, ..style },
                );
                y += bh + px(10.0);
                let pairing = engine::pairing();
                let asking = pairing == engine::Pairing::Asking;
                let label = if asking { "Pairing\u{2026}" } else { "Pair" };
                let bw = widgets::button_width(&ctx, "Pairing\u{2026}", "", 13.0, false);
                let cw = px(150.0);
                let aw = (wd - cw - bw - px(20.0)).max(px(160.0));
                super::library::text_box(
                    ui,
                    Rect::from_min_size(pos2(x, y), vec2(aw, bh)),
                    "engine-worker",
                    &mut self.engine.address_in,
                    "its name or address, like 192.168.1.20",
                );
                super::library::text_box(
                    ui,
                    Rect::from_min_size(pos2(x + aw + px(10.0), y), vec2(cw, bh)),
                    "engine-code",
                    &mut self.engine.code_in,
                    "the code",
                );
                let ready = !asking
                    && !self.engine.address_in.trim().is_empty()
                    && !self.engine.code_in.trim().is_empty();
                self.button(
                    ui,
                    Rect::from_min_size(pos2(x + aw + cw + px(20.0), y), vec2(bw, bh)),
                    label,
                    "",
                    "engine:pair",
                    ButtonStyle {
                        enabled: ready,
                        primary: ready,
                        ..style
                    },
                );
                y += bh;
                if let engine::Pairing::Failed(why) = &pairing {
                    y += px(10.0);
                    for line in text::wrap(&ctx, why, Style::new(13.0, 600, th.miss), wd) {
                        y = text::draw(
                            &p,
                            &line,
                            pos2(x, y),
                            Align2::LEFT_TOP,
                            Style::new(13.0, 600, th.miss),
                            None,
                        )
                        .max
                        .y;
                    }
                }
                if asking {
                    ctx.request_repaint_after(Duration::from_millis(200));
                }
            }
        }
        let h = y + pad - card.min.y;
        if (h - self.engine.card_h).abs() > 0.5 {
            self.engine.card_h = h;
            ctx.request_repaint();
        }
        card.min.y + h
    }

    pub(super) fn engine_act(&mut self, st: &mut AppState, arg: &str) {
        match arg {
            "start" => match engine::engine_dir(&st.config) {
                Some(dir) => match engine::start_engine(
                    &dir,
                    &engine::base(&st.config),
                    engine::wants_yourmt3(&st.config),
                ) {
                    Ok(()) => self.say("Starting the song engine: it answers in a few seconds"),
                    Err(e) => self.say(format!("The song engine didn't start: {e}")),
                },
                None => self.say("The song engine isn't installed"),
            },
            "restart" => match engine::engine_dir(&st.config) {
                Some(dir) => {
                    let slot = Arc::new(Mutex::new(None));
                    let back = slot.clone();
                    let ctx = st.ctx.clone();
                    engine::restart_here(
                        dir,
                        engine::base(&st.config),
                        engine::wants_yourmt3(&st.config),
                        move |r| {
                            *back.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                            ctx.request_repaint();
                        },
                    );
                    self.engine.restarting = Some(slot);
                    self.say("Stopping the song engine to start it again from SongFu");
                }
                None => self.say("The song engine isn't installed"),
            },
            // -- installing, updating and removing the engine on this computer (`crate::engineinstall`)
            "install" | "update" | "retry" | "online-remove" | "remove-yes" => {
                let job = match arg {
                    "install" => Some(Job::Install),
                    "update" => Some(Job::Update),
                    "online-remove" => Some(Job::RemovePart("online")),
                    "remove-yes" => Some(Job::Remove),
                    // (again, what didn't work)
                    _ => match install::phase() {
                        Phase::Failed(job, _) => Some(job),
                        _ => None,
                    },
                };
                self.engine.confirm_remove = false;
                install::dismiss();
                if let Some(job) = job {
                    // (the release's list of files, when the card has it already: asked for again otherwise)
                    let release = match job {
                        Job::Install | Job::Update => install::release(false, &st.ctx).and_then(Result::ok),
                        _ => None,
                    };
                    engine::install_job(&st.config, job, release, st.ctx.clone());
                }
            }
            "cancel" => {
                install::cancel();
                self.say("Stopped. What was fetched is kept: Install carries on from there");
            }
            "dismiss" => install::dismiss(),
            "remove" => self.engine.confirm_remove = true,
            "remove-no" => self.engine.confirm_remove = false,
            "guide" => crate::update::open_url(install::WORKER_GUIDE),
            #[cfg(feature = "transcribed")]
            "transcribed" => crate::update::open_url(install::TRANSCRIBED_PAGE),
            "stop" => {
                engine::stop_engine();
                self.say("The song engine is stopped");
            }
            "copy-worker" => {
                st.ctx.copy_text(WORKER_COMMAND.to_string());
                self.say("Copied: paste it in a terminal on the other computer");
            }
            "copy-models" => {
                st.ctx.copy_text(MODELS_COMMAND.to_string());
                self.say("Copied: paste it in a terminal on the computer the engine is on");
            }
            "pair" => {
                engine::pair(
                    &self.engine.address_in,
                    &self.engine.code_in,
                    engine::tokens(),
                    st.ctx.clone(),
                );
                // (a code is used once: it isn't left in the box)
                self.engine.code_in.clear();
            }
            "forget" => {
                engine::forget_worker(&mut st.config, &engine::tokens());
                self.say("The worker is forgotten here. On the worker: songengine serve --unpair");
            }
            _ => {}
        }
        self.engine.found = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_line_says_what_was_found() {
        let h = |missing: &[&str]| qrs_engine::Health {
            version: "0.1.0".into(),
            installed: vec![],
            missing: missing.iter().map(|m| m.to_string()).collect(),
            busy: false,
            online: false,
        };
        assert_eq!(status_words(&Ok(h(&[]))), ("Running, version 0.1.0".into(), 2));
        assert_eq!(
            status_words(&Ok(h(&["beat_this", "demucs"]))),
            ("Running without its models (Beat This, Demucs missing)".into(), 1)
        );
        assert_eq!(status_words(&Err("refused".into())), ("Not running".into(), 0));
    }

    fn release(version: &str, build: &str, here: bool) -> Manifest {
        let sum = "a".repeat(64);
        let json = serde_json::json!({
            "manifest": 1, "version": version, "build": build,
            "pack": {"url": "https://x/p.tar.gz", "sha256": sum},
            "platforms": {"macos-arm64": {"uv": {"url": "https://x/uv.tar.gz", "sha256": sum}}},
            "sizes": {"apple": {"download_mb": 400, "disk_mb": 1100}}
        })
        .to_string();
        install::parse_manifest(&json, if here { "macos-arm64" } else { "macos-x64" }).unwrap()
    }

    fn engine_here() -> Installed {
        Installed {
            version: "0.1.5".into(),
            build: "7ba2015 2026-12-05".into(),
            engine: "engine-0.1.5-7ba2015".into(),
            parts: vec!["models".into(), "online".into()],
            gpu: None,
            ffmpeg_source: Some("https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz".into()),
        }
    }

    #[test]
    fn the_ffmpeg_notice_names_the_licence_and_the_source_the_install_recorded() {
        let record = r#"{"engine": "engine-0.1.5-7ba2015", "ffmpeg": {"version": "9.1", "licence": "LGPL-2.1-or-later",
            "source_url": "https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz"}}"#;
        let inst = install::parse_installed(record).unwrap();
        let said = ffmpeg_notice(inst.ffmpeg_source.as_deref());
        assert!(said.contains("FFmpeg") && said.contains("LGPL"), "{said}");
        assert!(
            said.ends_with("Its source: https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz"),
            "{said}"
        );
        // an address that isn't one is not put on the card
        for bad in [
            "http://x.example/f.tar",
            "file:///etc/passwd",
            "https://x.example/a b",
        ] {
            let record = format!(r#"{{"engine": "e", "ffmpeg": {{"source_url": "{bad}"}}}}"#);
            assert_eq!(
                install::parse_installed(&record).unwrap().ffmpeg_source,
                None,
                "{bad}"
            );
        }
        assert_eq!(ffmpeg_notice(None), FFMPEG_NOTICE);
    }

    #[test]
    fn with_no_engine_the_card_offers_the_install_with_its_sizes() {
        let key = Some("macos-arm64");
        let facts = Facts {
            free: Some(50_000),
            ..Default::default()
        };
        // before the release has answered: the install is offered, without sizes
        let v = local_view(&Phase::Idle, &facts, None, key, false);
        assert_eq!(
            v,
            Local::Absent {
                sizes: None,
                cannot: None,
                unsupported: false
            }
        );
        assert!(sizes_words(None).starts_with("Installing downloads the engine into one folder"));
        // with it: how much is downloaded and how much disk it takes
        let rel = Ok(release("0.1.5", "7ba2015 2026-12-05", true));
        let Local::Absent {
            sizes,
            cannot: None,
            unsupported: false,
        } = local_view(&Phase::Idle, &facts, Some(&rel), key, false)
        else {
            panic!("the install isn't offered");
        };
        let words = sizes_words(sizes);
        assert!(
            words.contains("about 400 MB") && words.contains("about 1.1 GB"),
            "{words}"
        );
        // a release that can't be reached stops nothing: the install asks for it again
        let away = Err("no connection".to_string());
        assert_eq!(
            local_view(&Phase::Idle, &facts, Some(&away), key, false),
            Local::Absent {
                sizes: None,
                cannot: None,
                unsupported: false
            }
        );
    }

    #[test]
    fn a_disk_too_small_or_a_computer_with_no_build_gets_no_install() {
        let rel = Ok(release("0.1.5", "7ba2015 2026-12-05", true));
        let small = Facts {
            free: Some(700),
            ..Default::default()
        };
        let Local::Absent {
            cannot: Some(why),
            unsupported: false,
            ..
        } = local_view(&Phase::Idle, &small, Some(&rel), Some("macos-arm64"), false)
        else {
            panic!("a full disk was offered the install");
        };
        assert!(why.contains("1.1 GB") && why.contains("0.7 GB"), "{why}");
        // the release has nothing for this computer (an Intel Mac), or the app doesn't know the computer at all
        let none = Ok(release("0.1.5", "7ba2015 2026-12-05", false));
        for (rel, key) in [(Some(&none), Some("macos-x64")), (None, None)] {
            let Local::Absent {
                cannot: Some(why),
                unsupported: true,
                ..
            } = local_view(&Phase::Idle, &Facts::default(), rel, key, false)
            else {
                panic!("an install was offered where there is no build");
            };
            assert!(why.contains("no build"), "{why}");
        }
    }

    #[test]
    fn an_engine_from_the_card_can_be_updated_and_one_from_elsewhere_cannot() {
        let key = Some("macos-arm64");
        let dir = PathBuf::from("/data/engine/engine-0.1.5-7ba2015");
        let ours = Facts {
            dir: Some(dir.clone()),
            managed: Some(engine_here()),
            free: None,
        };
        let same = Ok(release("0.1.5", "7ba2015 2026-12-05", true));
        let newer = Ok(release("0.1.6", "c0ffee1 2026-12-20", true));
        assert_eq!(
            local_view(&Phase::Idle, &ours, Some(&same), key, false),
            Local::Present {
                folder: dir.clone(),
                managed: true,
                update: None,
                online: true,
                ffmpeg_source: Some("https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz".into()),
            }
        );
        assert_eq!(
            local_view(&Phase::Idle, &ours, Some(&newer), key, false),
            Local::Present {
                folder: dir.clone(),
                managed: true,
                update: Some(("0.1.6".into(), Some(400))),
                online: true,
                ffmpeg_source: Some("https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz".into()),
            }
        );
        // a developer's engine in the source tree: started and stopped here, never updated or removed
        let theirs = Facts {
            dir: Some(PathBuf::from("/src/songfu/engine")),
            ..Default::default()
        };
        assert_eq!(
            local_view(&Phase::Idle, &theirs, Some(&newer), key, false),
            Local::Present {
                folder: "/src/songfu/engine".into(),
                managed: false,
                update: None,
                online: false,
                ffmpeg_source: None,
            }
        );
    }

    #[test]
    fn a_job_under_way_or_failed_shows_before_anything_else() {
        let pr = Progress {
            step: "uv".into(),
            message: "Fetching uv: 9 MB of 15 MB".into(),
            fraction: Some(0.6),
        };
        let facts = Facts::default();
        assert_eq!(
            local_view(
                &Phase::Working(Job::Install, pr.clone()),
                &facts,
                None,
                Some("macos-arm64"),
                false
            ),
            Local::Working(Job::Install, pr)
        );
        assert_eq!(
            local_view(
                &Phase::Failed(Job::Update, "no".into()),
                &facts,
                None,
                Some("macos-arm64"),
                false
            ),
            Local::Failed(Job::Update, "no".into())
        );
        assert!(install::failed(Job::Update).contains("still works"));
        assert_eq!(install::doing(Job::Remove), "Removing the song engine");
    }
}
