//! Settings › Library's SONG ENGINE card (new in this fork): whether the song engine is running, Start and Stop
//! for one in the folder config.json names (or found beside the app), and what it adds.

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

/// What the card last found, and when (asked again every two seconds while the page is up).
#[derive(Default)]
pub struct EngineCard {
    found: Option<(Instant, Result<qrs_engine::Health, String>)>,
    card_h: f32,
}

/// The status line: its words, and how it stands (0 off, 1 running without models, 2 running).
pub fn status_words(found: &Result<qrs_engine::Health, String>) -> (String, u8) {
    match found {
        Ok(h) if h.missing.is_empty() => (format!("Running, version {}", h.version), 2),
        Ok(h) => (
            format!(
                "Running without its models ({} missing)",
                h.missing.join(", ").replace('_', " ")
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
        let mut y = self.heading(
            &p,
            "SONG ENGINE",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "runs on this computer; your songs are sent nowhere",
            "",
        );
        // (screenshots ask nothing: the card as with no engine)
        let stale = self
            .engine
            .found
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(2));
        if stale {
            let found = if st.audio_mode == AudioMode::Shots {
                Err("not asked".to_string())
            } else {
                engine::health(&st.config)
            };
            self.engine.found = Some((Instant::now(), found));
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
                "It answers, but it was installed without its models. In the engine's folder, run: \
                  uv sync --extra models"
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
        let (label, action, enabled) = if here {
            ("Stop the engine", "engine:stop", true)
        } else if level > 0 {
            // (running, but not started from here: it's someone else's to stop)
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
        y += bh + px(10.0);
        let where_ = match &dir {
            Some(d) => format!("The engine's folder: {}", d.display()),
            None => "No engine folder was found beside quickRS. Set \"engine_dir\" in config.json to the folder that \
                     holds it (the one with its pyproject.toml). Starting it needs uv installed."
                .to_string(),
        };
        y = caption_lines(&p, &where_, x, y, wd, 12.0, 3);
        if level < 2 || here {
            ctx.request_repaint_after(Duration::from_secs(1));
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
                Some(dir) => match engine::start_engine(&dir) {
                    Ok(()) => self.say("Starting the song engine: it answers in a few seconds"),
                    Err(e) => self.say(format!("The song engine didn't start: {e}")),
                },
                None => self.say("No engine folder: set engine_dir in config.json"),
            },
            "stop" => {
                engine::stop_engine();
                self.say("The song engine is stopped");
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
        };
        assert_eq!(status_words(&Ok(h(&[]))), ("Running, version 0.1.0".into(), 2));
        assert_eq!(
            status_words(&Ok(h(&["beat_this", "demucs"]))),
            ("Running without its models (beat this, demucs missing)".into(), 1)
        );
        assert_eq!(status_words(&Err("refused".into())), ("Not running".into(), 0));
    }
}
