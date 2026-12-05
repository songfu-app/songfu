//! Settings > Sound > INSTRUMENT SOUNDS (new in this fork, plan item 14): the sound set the synth plays parts
//! with. Get GeneralUser GS, or use another .sf2 file, and what the set in use is. The rest is `crate::sounds`.

use eframe::egui;
use egui::{Align2, Rect, Ui, pos2, vec2};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle};

use super::{SettingsView, caption_lines, centre_y, line_h, snap};
use crate::sounds;
use crate::state::AppState;

impl SettingsView {
    /// The INSTRUMENT SOUNDS card. Returns its bottom.
    pub(super) fn draw_sounds(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect, y: f32) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(22.0);
        let hh = Self::h_heading(&ctx);
        let wd_all = snap(body.width().min(760.0));
        let wd = wd_all - 2.0 * pad;
        let v = sounds::view(&st.config, &st.data.root);
        if v.present && v.known.is_none() {
            sounds::load_soon(v.path.clone(), ctx.clone());
        }
        let (words, bad) = sounds::words(&v);
        let about = "The synth (the synth / real key in a song) plays a part with a sound from a General MIDI sound \
                     set: a piano part on a piano, a sax part on a sax. Click \u{201c}synth\u{201d} by the key to \
                     pick a part's sound. Without a sound set every part plays as the plucked string.";
        let l13 = line_h(&ctx, 13.0);
        let about_h = text::wrap(&ctx, about, Style::new(13.0, 500, th.caption), wd)
            .len()
            .min(4) as f32
            * l13;
        // the grand piano under it: its own line, then who made it and how it may be used
        let gv = sounds::grand_view(&st.data.root);
        let (gwords, gbad) = sounds::grand_words(&gv);
        let l12 = line_h(&ctx, 12.0);
        let credit_h = text::wrap(&ctx, sounds::GRAND_CREDIT, Style::new(12.0, 500, th.caption), wd)
            .len()
            .min(3) as f32
            * l12;
        let grand_h = px(10.0) + px(56.0) + px(10.0) + credit_h + px(8.0) + px(28.0);
        let h = pad + hh + about_h + px(14.0) + px(56.0) + grand_h + pad;
        let card = Rect::from_min_size(pos2(body.min.x, y), vec2(wd_all, h));
        if std::mem::take(&mut self.scroll_to_sounds) {
            // (where the card is on the page, scrolled to the top less a little room)
            self.scroll = (card.min.y - self.content.min.y + snap(self.scroll) - px(12.0)).max(0.0);
            ctx.request_repaint();
        }
        paint::card(&p, card, 24.0, false);
        let x = card.min.x + pad;
        let mut yy = self.heading(
            &p,
            "INSTRUMENT SOUNDS",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "what the synth plays each part with",
            "",
        );
        yy = caption_lines(&p, about, x, yy, wd, 13.0, 4) + px(14.0);
        let bx = Rect::from_min_size(pos2(x, yy), vec2(wd, px(56.0)));
        paint::display(&p, bx, Some(14.0), 4.0);
        let bs = ButtonStyle {
            size: 12.0,
            r: Some(10.0),
            ..Default::default()
        };
        let mut bxr = bx.max.x - px(10.0);
        let mut place = |label: &str| {
            let w = widgets::button_width(&ctx, label, "", 12.0, false);
            let r = Rect::from_min_size(pos2(bxr - w, centre_y(bx) - px(15.0)), vec2(w, px(30.0)));
            bxr = r.min.x - px(8.0);
            r
        };
        let other = place("Use an .sf2 file\u{2026}");
        self.button(ui, other, "Use an .sf2 file\u{2026}", "", "sounds:pick", bs);
        let getting = matches!(v.fetch, sounds::Fetch::Running(_));
        if v.picked {
            let r = place("Back to GeneralUser GS");
            self.button(ui, r, "Back to GeneralUser GS", "", "sounds:default", bs);
        } else if !v.present && !getting {
            let label = format!("Get it ({} MB)", sounds::GS_BYTES / 1_000_000);
            let r = place(&label);
            self.button(ui, r, &label, "", "sounds:get", bs);
        }
        let tw = bxr - (bx.min.x + px(14.0));
        let title = if v.picked {
            v.path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            "GeneralUser GS".into()
        };
        text::draw(
            &p,
            &title,
            pos2(bx.min.x + px(14.0), centre_y(bx) - px(9.0)),
            Align2::LEFT_CENTER,
            Style::new(13.0, 700, th.text),
            Some(tw),
        );
        text::draw(
            &p,
            &words,
            pos2(bx.min.x + px(14.0), centre_y(bx) + px(10.0)),
            Align2::LEFT_CENTER,
            Style::new(11.0, 500, if bad { th.miss } else { th.caption }),
            Some(tw),
        );
        if getting || (v.present && v.known.is_none()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        // the grand piano
        let gx = Rect::from_min_size(pos2(x, bx.max.y + px(10.0)), vec2(wd, px(56.0)));
        paint::display(&p, gx, Some(14.0), 4.0);
        let busy = matches!(
            gv.fetch,
            sounds::GrandFetch::Running(_) | sounds::GrandFetch::Unpacking(_)
        );
        let mut gxr = gx.max.x - px(10.0);
        if !busy {
            let (label, action) = if gv.present {
                ("Remove".to_string(), "sounds:grandremove")
            } else {
                (
                    format!("Get it ({} MB)", sounds::GRAND_BYTES / 1_000_000),
                    "sounds:grandget",
                )
            };
            let w = widgets::button_width(&ctx, &label, "", 12.0, false);
            let r = Rect::from_min_size(pos2(gxr - w, centre_y(gx) - px(15.0)), vec2(w, px(30.0)));
            gxr = r.min.x - px(8.0);
            self.button(ui, r, &label, "", action, bs);
        }
        let gw = gxr - (gx.min.x + px(14.0));
        text::draw(
            &p,
            "Grand piano",
            pos2(gx.min.x + px(14.0), centre_y(gx) - px(9.0)),
            Align2::LEFT_CENTER,
            Style::new(13.0, 700, th.text),
            Some(gw),
        );
        text::draw(
            &p,
            &gwords,
            pos2(gx.min.x + px(14.0), centre_y(gx) + px(10.0)),
            Align2::LEFT_CENTER,
            Style::new(11.0, 500, if gbad { th.miss } else { th.caption }),
            Some(gw),
        );
        let cy = caption_lines(&p, sounds::GRAND_CREDIT, x, gx.max.y + px(10.0), wd, 12.0, 3) + px(8.0);
        let mut lx = x;
        for (label, action) in [
            ("Where it comes from", "sounds:grandsource"),
            ("The licence", "sounds:grandlicence"),
        ] {
            let w = widgets::button_width(&ctx, label, "", 12.0, false);
            let r = Rect::from_min_size(pos2(lx, cy), vec2(w, px(28.0)));
            self.button(ui, r, label, "", action, bs);
            lx = r.max.x + px(8.0);
        }
        if busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        card.max.y
    }

    /// The KEYS YOU PLAY card: whether the app plays the keys of a MIDI keyboard, and how loud. Returns its bottom.
    pub(super) fn draw_keys_sound(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect, y: f32) -> f32 {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (gap, pad) = (px(48.0), px(22.0));
        let hh = Self::h_heading(&ctx);
        let on = crate::livekeys::on(&st.config);
        let (words, bad) = match st.live_keys.as_ref() {
            Some(l) if on && l.problem.is_some() => (
                format!(
                    "The piano's sound set can't be read: {}",
                    l.problem.clone().unwrap_or_default()
                ),
                true,
            ),
            Some(l) if on && l.loading() => ("Reading the piano\u{2026}".to_string(), false),
            _ => crate::livekeys::piano_words(&st.config, &st.data.root),
        };
        let l12 = line_h(&ctx, 12.0);
        let slider_h = line_h(&ctx, 15.0) + px(16.0) + px(12.0) + px(14.0);
        let sw_h = Self::h_switch("lg", true);
        let h = 2.0 * pad + hh + sw_h.max(slider_h) + px(12.0) + 2.0 * l12;
        let card = Rect::from_min_size(pos2(body.min.x, y), vec2(body.width(), h));
        if std::mem::take(&mut self.scroll_to_keys_sound) {
            self.scroll = (card.min.y - self.content.min.y + snap(self.scroll) - px(12.0)).max(0.0);
            ctx.request_repaint();
        }
        paint::card(&p, card, 24.0, false);
        let x = card.min.x + pad;
        let colw = snap((card.width() - 2.0 * pad - gap) / 2.0);
        let yy = self.heading(
            &p,
            "KEYS YOU PLAY",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "a MIDI keyboard, heard through SongFu",
            "",
        );
        self.switch_row(
            ui,
            x,
            yy,
            colw,
            "Play my keys on the app's piano",
            "off: you hear your keyboard's own sound",
            on,
            "keysound",
            "lg",
            "",
            700,
        );
        let vol = crate::livekeys::volume(&st.config);
        self.slider_row(
            ui,
            x + colw + gap,
            yy,
            colw,
            "Keys volume",
            &format!("{}%", (vol * 100.0).round() as i64),
            vol,
            "kvol",
            "",
        );
        let cy = yy + sw_h.max(slider_h) + px(12.0);
        let th = t();
        let words = if on {
            words
        } else {
            "Turn it on to play along on the app's piano with a keyboard that has no sound of its own."
                .to_string()
        };
        let style = Style::new(12.0, 500, if bad && on { th.miss } else { th.caption });
        let mut ly = cy;
        for line in text::wrap(&ctx, &words, style, card.width() - 2.0 * pad)
            .iter()
            .take(2)
        {
            ly = text::draw(&p, line, pos2(x, ly), Align2::LEFT_TOP, style, None)
                .max
                .y;
        }
        if st.live_keys.as_ref().is_some_and(|l| l.loading()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        card.max.y
    }

    /// Get GeneralUser GS, use another .sf2, or go back to GeneralUser GS.
    pub(super) fn sounds_act(&mut self, st: &mut AppState, arg: &str) {
        match arg {
            "get" => {
                sounds::fetch_gs(&st.data.root, st.ctx.clone());
                self.say(format!(
                    "Getting {}: the synth uses it once it's here",
                    sounds::GS_NAME
                ));
            }
            "pick" => {
                if let Some(path) = crate::dialogs::pick_sf2_file() {
                    st.config.set(sounds::KEY_SET, path.to_string_lossy().as_ref());
                    st.save_config();
                    sounds::load_soon(path.clone(), st.ctx.clone());
                    self.say(format!(
                        "The synth plays with {} now",
                        path.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    ));
                } else if crate::dialogs::unavailable() {
                    self.say(format!(
                        "No file picker on this desktop: set it by hand in config.json ({})",
                        sounds::KEY_SET
                    ));
                }
            }
            "grandget" => {
                sounds::fetch_grand(&st.data.root, st.ctx.clone());
                self.say(format!(
                    "Getting {}: piano parts and the keys you play use it once it's here",
                    sounds::GRAND_NAME
                ));
            }
            "grandremove" => match sounds::remove_grand(&st.data.root) {
                Ok(()) => {
                    self.say("The grand piano is off this computer: pianos play on the sound set again")
                }
                Err(why) => self.say(why),
            },
            "grandsource" => crate::update::open_url(sounds::GRAND_SOURCE_URL),
            "grandlicence" => crate::update::open_url(sounds::GRAND_LICENCE_URL),
            "default" => {
                st.config.remove(sounds::KEY_SET);
                st.save_config();
                self.say("The synth plays with GeneralUser GS again");
            }
            _ => {}
        }
    }
}
