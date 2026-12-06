//! Settings › Library's MODELS card (new in this fork): which model does each step of making a song, with each
//! model's licence. A step's default always allows commercial use. A model that doesn't is never used until the
//! person has read what its licence means and agreed, and the engine checks that again for every job
//! (`engine/src/songengine/models.py`). The list comes from the engine that makes the songs.

use std::sync::{Arc, Mutex};

use eframe::egui;
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use qrs_engine::Model;
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle, interact};

use super::{SettingsView, caption_lines, snap};
use crate::enginejobs as engine;
use crate::state::{AppState, AudioMode};

#[derive(Default)]
pub struct ModelsCard {
    card_h: f32,
    /// A non-commercial model the person picked and hasn't agreed to yet: (step, id).
    asking: Option<(String, String)>,
    /// What is typed in MuScriptor's address box (None until it is first shown: then config.json's).
    address_in: Option<String>,
    /// Test connection pressed: the address asked, and its answer once it came (None while asking).
    testing: Option<(String, Arc<Mutex<Option<Result<String, String>>>>)>,
}

/// The words beside a model's name: its licence, and what it allows.
pub fn licence_words(m: &Model) -> String {
    if m.commercial {
        format!("{}  \u{b7}  commercial use allowed", m.licence)
    } else {
        format!("{}  \u{b7}  non-commercial only", m.licence)
    }
}

/// What picking a model does: nothing (it is the one in use), choose it, or ask first (its licence forbids
/// commercial use and the person hasn't agreed to it).
#[derive(Debug, PartialEq)]
pub enum Pick {
    Already,
    Choose,
    Ask,
}

/// Whether a model runs on a server the person names by its address (MuScriptor): its row gets a box for it.
pub fn asks_for_address(m: &Model) -> bool {
    m.step == "notes" && m.id == engine::MUSCRIPTOR
}

pub fn pick(m: &Model, in_use: bool, agreed: &[String]) -> Pick {
    if in_use {
        Pick::Already
    } else if !m.commercial && !agreed.iter().any(|a| *a == m.id) {
        Pick::Ask
    } else {
        Pick::Choose
    }
}

impl SettingsView {
    pub(super) fn draw_models(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(22.0);
        let wd_all = snap(body.width().min(760.0));
        let h = if self.models.card_h > 0.0 {
            self.models.card_h
        } else {
            px(300.0)
        };
        let card = Rect::from_min_size(body.min, vec2(wd_all, h));
        paint::card(&p, card, 24.0, false);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let mut y = self.heading(
            &p,
            "MODELS",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "which one does each step; a default always allows commercial use",
            "",
        );
        let shots = st.audio_mode == AudioMode::Shots;
        let found = engine::models_view(&st.config, !shots, &ctx);
        let agreed = engine::agreed(&st.config);
        // (the shot of the question: the made-up model picked and not yet agreed to)
        if shots
            && self.models.asking.is_none()
            && let Some(Ok(list)) = &found
            && let Some(m) = list.iter().find(|m| !m.commercial)
        {
            self.models.asking = Some((m.step.clone(), m.id.clone()));
        }
        match &found {
            None => {
                y = caption_lines(&p, "Asking the song engine\u{2026}", x, y, wd, 13.0, 1);
                ctx.request_repaint_after(std::time::Duration::from_millis(500));
            }
            Some(Err(_)) => {
                y = caption_lines(
                    &p,
                    "No song engine is answering, so its models can't be listed. Start the engine above, or pair a \
                     worker. Until then songs are added as plain play-alongs, with no model.",
                    x,
                    y,
                    wd,
                    13.0,
                    3,
                );
                ctx.request_repaint_after(std::time::Duration::from_secs(2));
            }
            Some(Ok(list)) => {
                for (n, (step, title, _)) in engine::STEPS.iter().enumerate() {
                    let of_step: Vec<&Model> = list.iter().filter(|m| m.step == *step).collect();
                    if of_step.is_empty() {
                        continue;
                    }
                    if n > 0 {
                        y += px(10.0);
                        p.hline(x..=x + wd, y, (1.0, th.divider));
                        y += px(14.0);
                    }
                    y = text::caps(
                        &p,
                        title,
                        pos2(x, y),
                        11.0,
                        th.caption,
                        Align2::LEFT_TOP,
                        Some(wd),
                    )
                    .max
                    .y + px(6.0);
                    let chosen = engine::chosen_model(&st.config, step);
                    let in_use = engine::picked(list, step, chosen.as_deref()).map(|m| m.id.clone());
                    // a choice this engine doesn't have (it was made with another one): said, and its default used
                    if let Some(id) = chosen
                        .as_deref()
                        .filter(|id| !of_step.iter().any(|m| m.id == *id))
                    {
                        y = caption_lines(
                            &p,
                            &format!("Your choice, {id}, isn't in this engine: its default is used."),
                            x,
                            y,
                            wd,
                            13.0,
                            2,
                        ) + px(4.0);
                    }
                    for m in of_step {
                        y = self.model_row(
                            ui,
                            st,
                            x,
                            y,
                            wd,
                            m,
                            in_use.as_deref() == Some(m.id.as_str()),
                            &agreed,
                        );
                        if asks_for_address(m) {
                            let using = in_use.as_deref() == Some(m.id.as_str());
                            y = self.address_box(ui, st, x, y, wd, m, using, &agreed);
                        }
                    }
                }
            }
        }
        let h = y + pad - card.min.y;
        if (h - self.models.card_h).abs() > 0.5 {
            self.models.card_h = h;
            ctx.request_repaint();
        }
        card.min.y + h
    }

    /// One model: a mark when it is the one in use, its name and licence, what it is, and (when it was picked and
    /// its licence needs agreeing to) the question. Returns the y under it.
    #[allow(clippy::too_many_arguments)]
    fn model_row(
        &mut self,
        ui: &mut Ui,
        st: &mut AppState,
        x: f32,
        y: f32,
        wd: f32,
        m: &Model,
        in_use: bool,
        agreed: &[String],
    ) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let asking = self
            .models
            .asking
            .as_ref()
            .is_some_and(|(s, id)| *s == m.step && *id == m.id);
        let tx = x + px(34.0);
        let tw = wd - px(34.0) - px(10.0);
        // (measured before it is drawn, for the row's own background and click)
        let about_lines = text::wrap(&ctx, &m.about, Style::new(13.0, 500, th.caption), tw)
            .len()
            .clamp(1, 2);
        let row_h = px(12.0) + px(22.0) + about_lines as f32 * px(18.0) + px(10.0);
        let row = Rect::from_min_size(pos2(x - px(8.0), y), vec2(wd + px(16.0), row_h));
        let resp = interact(ui, row, ("model-row", &m.step, &m.id), Sense::click());
        if in_use {
            paint::raised(&p, row, Some(14.0), 3.0, paint::Fill::Base, 0.0);
        } else if resp.hovered() {
            paint::raised(&p, row, Some(14.0), 2.0, paint::Fill::Base, 0.0);
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        // the mark: filled for the model in use
        let c = pos2(x + px(12.0), y + px(12.0) + px(11.0));
        p.circle_stroke(
            c,
            px(7.0),
            (px(1.5), if in_use { th.accent_ink } else { th.caption }),
        );
        if in_use {
            p.circle_filled(c, px(3.5), th.accent_ink);
        }
        let name = text::draw(
            &p,
            &m.name,
            pos2(tx, y + px(12.0)),
            Align2::LEFT_TOP,
            Style::new(15.0, 800, if in_use { th.accent_ink } else { th.text }),
            Some(tw * 0.55),
        );
        let mut words = licence_words(m);
        if !m.installed {
            words += "  \u{b7}  not installed";
        }
        text::draw(
            &p,
            &words,
            pos2(x + wd - px(10.0), name.center().y),
            Align2::RIGHT_CENTER,
            Style::new(12.0, 600, if m.commercial { th.caption } else { th.miss }),
            Some(tw * 0.43),
        );
        let mut y2 = caption_lines(&p, &m.about, tx, name.max.y + px(2.0), tw, 13.0, 2);
        y2 = y2.max(row.max.y - px(10.0)) + px(10.0);
        if resp.clicked() {
            match pick(m, in_use, agreed) {
                Pick::Already => {}
                Pick::Choose => self.acts.push(format!("models:pick:{}:{}", m.step, m.id)),
                Pick::Ask => self.models.asking = Some((m.step.clone(), m.id.clone())),
            }
        }
        if !asking {
            return y2 + px(4.0);
        }
        // -- the question: what the licence means, and the two answers
        let terms = if m.terms.trim().is_empty() {
            "Its licence does not allow commercial use."
        } else {
            m.terms.trim()
        };
        let q = format!(
            "{} is licensed {}. {} A song made with it records that. Models that allow commercial use stay the \
             default for everything else.",
            m.name, m.licence, terms
        );
        let qs = Style::new(13.0, 600, th.text);
        let mut qy = y2 + px(6.0);
        for line in text::wrap(&ctx, &q, qs, tw) {
            qy = text::draw(&p, &line, pos2(tx, qy), Align2::LEFT_TOP, qs, None)
                .max
                .y;
        }
        qy += px(10.0);
        let bh = px(40.0);
        let style = ButtonStyle {
            size: 13.0,
            r: Some(12.0),
            ..Default::default()
        };
        let yes = "Use it for my own practice";
        let bw = widgets::button_width(&ctx, yes, "", 13.0, false);
        self.button(
            ui,
            Rect::from_min_size(pos2(tx, qy), vec2(bw, bh)),
            yes,
            "",
            &format!("models:agree:{}:{}", m.step, m.id),
            ButtonStyle {
                primary: true,
                ..style
            },
        );
        let no = "Keep the one I have";
        let nw = widgets::button_width(&ctx, no, "", 13.0, false);
        self.button(
            ui,
            Rect::from_min_size(pos2(tx + bw + px(10.0), qy), vec2(nw, bh)),
            no,
            "",
            "models:keep",
            style,
        );
        let _ = st;
        qy + bh + px(12.0)
    }

    /// Under MuScriptor's row: its server's address, typed and saved (config.json `muscriptor_url`), with its
    /// licence said first when the person hasn't agreed to it yet. Returns the y under it.
    #[allow(clippy::too_many_arguments)]
    fn address_box(
        &mut self,
        ui: &mut Ui,
        st: &mut AppState,
        x: f32,
        y: f32,
        wd: f32,
        m: &Model,
        in_use: bool,
        agreed: &[String],
    ) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let tx = x + px(34.0);
        let tw = wd - px(34.0) - px(10.0);
        // (screenshot mode: an address typed and its test answered)
        if let Some(a) = engine::lock(&engine::SHOT_TESTED).clone()
            && self.models.testing.is_none()
        {
            self.models.address_in = Some(a.clone());
            let ok = Ok("MuScriptor answers: ready for notes".to_string());
            self.models.testing = Some((a, Arc::new(Mutex::new(Some(ok)))));
        }
        let saved = engine::muscriptor_url(&st.config);
        let typed = self
            .models
            .address_in
            .get_or_insert_with(|| saved.clone().unwrap_or_default());
        let mut words = String::new();
        if !agreed.iter().any(|a| *a == m.id) {
            let terms = if m.terms.trim().is_empty() {
                "Its licence does not allow commercial use."
            } else {
                m.terms.trim()
            };
            words += &format!("{terms} Choosing it asks you to agree to that first. ");
        }
        words += "It runs on a MuScriptor server of yours: its address, on this computer or another.";
        let mut y = caption_lines(&p, &words, tx, y, tw, 13.0, 3) + px(8.0);
        let bh = px(40.0);
        let label = "Save";
        let bw = widgets::button_width(&ctx, label, "", 13.0, false);
        let tw_btn0 = widgets::button_width(&ctx, "Test connection", "", 13.0, false);
        let aw = (tw - bw - tw_btn0 - px(20.0)).clamp(px(160.0), px(420.0));
        let resp = super::library::text_box(
            ui,
            Rect::from_min_size(pos2(tx, y), vec2(aw, bh)),
            "muscriptor",
            typed,
            "http://192.168.1.20:8222",
        );
        let now_typed = engine::server_address(typed);
        let changed = now_typed != saved;
        let entered = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        // (a test's answer holds only for the address it asked)
        if self
            .models
            .testing
            .as_ref()
            .is_some_and(|(a, _)| Some(a) != now_typed.as_ref())
        {
            self.models.testing = None;
        }
        let answer = self
            .models
            .testing
            .as_ref()
            .map(|(_, r)| r.lock().map(|g| g.clone()).unwrap_or(None));
        let tlabel = match &answer {
            Some(None) => "Asking\u{2026}",
            Some(Some(Ok(_))) => "Connected",
            _ => "Test connection",
        };
        let tw_btn = tw_btn0;
        self.button(
            ui,
            Rect::from_min_size(pos2(tx + aw + px(10.0) + bw + px(10.0), y), vec2(tw_btn, bh)),
            tlabel,
            "",
            "models:test",
            ButtonStyle {
                size: 13.0,
                r: Some(12.0),
                enabled: now_typed.is_some() && answer != Some(None),
                // (green once it answered: a value sunk in its screen, in the colour of a hit)
                value: matches!(answer, Some(Some(Ok(_)))),
                color: matches!(answer, Some(Some(Ok(_)))).then_some(th.hit),
                ..Default::default()
            },
        );
        self.button(
            ui,
            Rect::from_min_size(pos2(tx + aw + px(10.0), y), vec2(bw, bh)),
            label,
            "",
            "models:address",
            ButtonStyle {
                size: 13.0,
                r: Some(12.0),
                enabled: changed,
                primary: changed,
                ..Default::default()
            },
        );
        if entered && changed {
            self.acts.push("models:address".into());
        }
        y += bh + px(8.0);
        // what the test found
        if let Some(a) = &answer {
            let (light, msg) = match a {
                None => (None, "Asking MuScriptor\u{2026}".to_string()),
                Some(Ok(m)) => (Some(true), m.clone()),
                Some(Err(e)) => (Some(false), e.clone()),
            };
            super::audio::status_line(&p, tx, y, tw, light, &msg);
            y += px(26.0);
            if a.is_none() {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        // chosen with no address: it can't write notes yet
        if in_use && saved.is_none() {
            y = text::draw(
                &p,
                "Its address is needed before it can write notes.",
                pos2(tx, y),
                Align2::LEFT_TOP,
                Style::new(13.0, 600, th.miss),
                Some(tw),
            )
            .max
            .y + px(8.0);
        }
        y + px(4.0)
    }

    pub(super) fn models_act(&mut self, st: &mut AppState, arg: &str) {
        let mut parts = arg.splitn(3, ':');
        match (parts.next(), parts.next(), parts.next()) {
            (Some("pick"), Some(step), Some(id)) => {
                engine::choose_model(&mut st.config, step, Some(id));
                self.models.asking = None;
                self.say("Songs you add from now on use that model");
                self.install_chosen(st);
            }
            (Some("agree"), Some(step), Some(id)) => {
                engine::agree(&mut st.config, id);
                engine::choose_model(&mut st.config, step, Some(id));
                self.models.asking = None;
                self.say("Songs you add from now on use that model, for your own practice");
            }
            (Some("address"), _, _) => {
                let typed = self.models.address_in.clone().unwrap_or_default();
                engine::set_muscriptor_url(&mut st.config, &typed);
                self.models.address_in = Some(engine::muscriptor_url(&st.config).unwrap_or_default());
                self.say(match engine::muscriptor_url(&st.config) {
                    Some(a) => format!("MuScriptor's address is {a}"),
                    None => "MuScriptor's address is forgotten".into(),
                });
            }
            (Some("test"), _, _) => {
                let typed = self.models.address_in.clone().unwrap_or_default();
                if let Some(addr) = engine::server_address(&typed) {
                    let slot = Arc::new(Mutex::new(None));
                    self.models.testing = Some((addr.clone(), slot.clone()));
                    std::thread::spawn(move || {
                        let r = engine::muscriptor_answers(&addr);
                        if let Ok(mut g) = slot.lock() {
                            *g = Some(r);
                        }
                    });
                }
            }
            (Some("keep"), _, _) => self.models.asking = None,
            _ => {}
        }
    }

    /// YourMT3+ chosen and the engine on this computer was started without its packages: start it again with them
    /// (uv installs them the first time, a few minutes; the model itself is fetched by its first job).
    fn install_chosen(&mut self, st: &mut AppState) {
        if !engine::wants_yourmt3(&st.config) || engine::engine_dir(&st.config).is_none() {
            return;
        }
        let have = engine::health(&st.config).is_ok_and(|h| h.installed.iter().any(|m| m == "yourmt3"));
        if have {
            return;
        }
        // (the engine installed from Settings gets the part from its own setup; one in a source tree from uv,
        // when it starts again)
        match engine::managed(&st.config) {
            Some(inst) if inst.has("yourmt3") => self.engine_act(st, "restart"),
            Some(_) => engine::install_job(
                &st.config,
                crate::engineinstall::Job::Add("yourmt3"),
                None,
                st.ctx.clone(),
            ),
            None => self.engine_act(st, "restart"),
        }
        self.say("Installing YourMT3+: the song engine starts again with it, a few minutes the first time");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(commercial: bool) -> Model {
        Model {
            step: "stems".into(),
            id: "m".into(),
            name: "A model".into(),
            licence: if commercial { "MIT" } else { "CC BY-NC 4.0" }.into(),
            commercial,
            default: false,
            installed: true,
            about: String::new(),
            terms: String::new(),
        }
    }

    #[test]
    fn only_muscriptor_under_writing_the_notes_asks_for_an_address() {
        let mut m = model(false);
        assert!(!asks_for_address(&m));
        m.id = engine::MUSCRIPTOR.into();
        assert!(!asks_for_address(&m), "a stems model of that name is not it");
        m.step = "notes".into();
        assert!(asks_for_address(&m));
        m.id = "basic_pitch".into();
        assert!(!asks_for_address(&m));
    }

    #[test]
    fn a_model_says_its_licence_and_what_it_allows() {
        assert_eq!(licence_words(&model(true)), "MIT  \u{b7}  commercial use allowed");
        assert_eq!(
            licence_words(&model(false)),
            "CC BY-NC 4.0  \u{b7}  non-commercial only"
        );
    }

    #[test]
    fn a_non_commercial_model_is_asked_about_before_it_is_chosen() {
        // one that allows commercial use is chosen at a click
        assert_eq!(pick(&model(true), false, &[]), Pick::Choose);
        // one that doesn't: the question first, unless the person agreed to this very model before
        assert_eq!(pick(&model(false), false, &[]), Pick::Ask);
        assert_eq!(pick(&model(false), false, &["another".into()]), Pick::Ask);
        assert_eq!(pick(&model(false), false, &["m".into()]), Pick::Choose);
        // the one in use: nothing to do
        assert_eq!(pick(&model(false), true, &[]), Pick::Already);
    }
}
