//! Settings › Library's SONG ENGINE card (new in this fork): whether the song engine is running, Start and Stop
//! for one in the folder config.json names (or found beside the app), and what it adds.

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
}

/// The commands the card hands over with Copy. (They aren't printed on it: the app's font draws two hyphens as one
/// dash, and a command typed from that would be wrong.)
pub const WORKER_COMMAND: &str = "uv run --extra models songengine serve --lan";
pub const MODELS_COMMAND: &str = "uv sync --extra models";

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
                Ok(()) => self.say("Restarted the song engine from quickRS: it answers in a few seconds"),
                Err(e) => self.say(format!("The song engine didn't restart: {e}")),
            }
        }
        let found = self
            .engine
            .found
            .as_ref()
            .map(|f| f.1.clone())
            .unwrap_or(Err(String::new()));
        let (words, level) = status_words(&found);
        let dot = [th.caption, th.accent_ink, th.hit][level as usize];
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
        .y + px(8.0);
        let about = match level {
            2 => {
                "Add a song also separates the instruments and finds the beats, and Find the beats (in the library) \
                  works on any feedpak song."
            }
            1 => {
                "It answers, but it was installed without its models. Copy the install command, and run it in the \
                  engine's folder."
            }
            _ if worker.is_some() => {
                "Add a song is made on the worker you paired. Find the beats (in the library) needs the engine on \
                  this computer."
            }
            _ => {
                "Without it, Add a song makes a plain play-along from the file. With it, the song also gets its \
                  instruments on separate faders and its beats and bars found."
            }
        };
        y = caption_lines(&p, about, x, y, wd, 13.0, 3) + px(12.0);
        let bh = px(42.0);
        let style = ButtonStyle {
            size: 13.0,
            r: Some(12.0),
            ..Default::default()
        };
        let dir = engine::engine_dir(&st.config);
        let here = engine::started_here();
        let (label, action, enabled) = if self.engine.restarting.is_some() {
            ("Restarting\u{2026}", "", false)
        } else if here {
            ("Stop the engine", "engine:stop", true)
        } else if level > 0 && self.engine.outside.is_some() && dir.is_some() {
            // (started by hand or by an older quickRS: stopped, and started again from here with what it needs)
            ("Restart it from quickRS", "engine:restart", true)
        } else if level > 0 {
            // (an engine this computer can't stop: not the song engine's own process, or no folder to start one)
            ("Started outside quickRS", "", false)
        } else {
            ("Start the engine", "engine:start", dir.is_some())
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
            let (label, bx) = ("Copy the install command", x + bw + px(10.0));
            let bw = widgets::button_width(&ctx, label, "", 13.0, false);
            self.button(
                ui,
                Rect::from_min_size(pos2(bx, y), vec2(bw, bh)),
                label,
                "",
                "engine:copy-models",
                style,
            );
        }
        y += bh + px(10.0);
        let where_ = match &dir {
            Some(d) => format!("The engine's folder: {}", d.display()),
            None => "No engine folder was found beside quickRS. Set \"engine_dir\" in config.json to the folder that \
                     holds it (the one with its pyproject.toml). Starting it needs uv installed."
                .to_string(),
        };
        y = caption_lines(&p, &where_, x, y, wd, 12.0, 3) + px(18.0);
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
                        "Paired with {address}. It was installed without its models: copy the install command, \
                         and run it on that computer, in the engine's folder."
                    ),
                    0 => format!(
                        "Paired with {address}. Copy its command, and run it on that computer, in the engine's \
                         folder."
                    ),
                    _ => format!(
                        "Paired with {address}. Add a song sends the audio there, the song comes back, and the \
                         worker keeps neither."
                    ),
                };
                y = caption_lines(&p, &about, x, y, wd, 13.0, 3) + px(12.0);
                let mut bx = x;
                let copy = match level {
                    0 => Some(("Copy its command", "engine:copy-worker")),
                    1 => Some(("Copy the install command", "engine:copy-models")),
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
                    "A faster computer of yours can make the songs. Copy its command, and run it on that computer, \
                     in the engine's folder. It shows a six-digit code: type it here once.",
                    x,
                    y,
                    wd,
                    13.0,
                    3,
                ) + px(12.0);
                let label = "Copy its command";
                let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                self.button(
                    ui,
                    Rect::from_min_size(pos2(x, y), vec2(bw, bh)),
                    label,
                    "",
                    "engine:copy-worker",
                    style,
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
                None => self.say("No engine folder: set engine_dir in config.json"),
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
                    self.say("Stopping the song engine to start it again from quickRS");
                }
                None => self.say("No engine folder: set engine_dir in config.json"),
            },
            "stop" => {
                engine::stop_engine();
                self.say("The song engine is stopped");
            }
            "copy-worker" => {
                st.ctx.copy_text(WORKER_COMMAND.to_string());
                self.say("Copied: paste it in a terminal on the other computer, in the engine's folder");
            }
            "copy-models" => {
                st.ctx.copy_text(MODELS_COMMAND.to_string());
                self.say("Copied: paste it in a terminal, in the engine's folder");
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
}
