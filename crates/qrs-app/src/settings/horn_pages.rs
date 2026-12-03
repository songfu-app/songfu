//! A horn's own setup pages (OpenSpec `add-instrument-setups` 5.2; new in this fork): the held note, shown as
//! written in the horn's key with a tuner's gauge and whether it is steady (`crate::held`), and the key page
//! (concert, B♭ or E♭, kept in config.json `horn_keys`).

use eframe::egui::{Align2, Rect, Ui, pos2, vec2};
use qrs_instrument::{HornKey, Kind};
use qrs_ui::knobs;
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;

use super::{SettingsView, caption_lines};
use crate::held::{self, Held};
use crate::played;
use crate::setup_words as words;
use crate::state::AppState;

impl SettingsView {
    /// The held note: the note on a small screen as written in the key picked, its gauge, and what to do.
    pub(super) fn guide_held(&mut self, ui: &mut Ui, st: &AppState, area: Rect, kind: Kind) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(20.0);
        let Some(g) = &self.setup else { return };
        let shift = played::written_shift(&st.config, kind);
        let h = g.held_now;
        let ch = 2.0 * pad + Self::h_heading(&ctx) + px(200.0);
        let card = Rect::from_min_size(area.min, vec2(area.width(), area.height().min(ch)));
        paint::card(&p, card, 24.0, false);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let key = played::horn_key(&st.config, kind);
        let note = if key == HornKey::Concert {
            "concert pitch".to_string()
        } else {
            format!("written in {}", key.name())
        };
        let yy = self.heading(
            &p,
            "THE NOTE YOU HOLD",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            &note,
            "",
        );
        let screen = Rect::from_min_size(pos2(x, yy), vec2(px(240.0), px(200.0)));
        paint::display(&p, screen, Some(18.0), 3.0);
        let midi = match h {
            Held::Wobbly(m) | Held::Steady(m) => Some(m),
            Held::Waiting => None,
        };
        match midi {
            Some(m) => {
                let r = m.round();
                let cents = ((m - r) * 100.0) as f32;
                let steady = matches!(h, Held::Steady(_));
                let col = if steady { th.hit } else { th.late };
                text::draw(
                    &p,
                    &held::name(r as i32 + shift),
                    pos2(screen.center().x, screen.min.y + px(64.0)),
                    Align2::CENTER_CENTER,
                    Style::new(52.0, 800, th.accent_ink),
                    None,
                );
                let gauge = Rect::from_min_size(
                    pos2(screen.min.x + px(30.0), screen.min.y + px(112.0)),
                    vec2(screen.width() - px(60.0), px(54.0)),
                );
                knobs::arc_gauge(&p, gauge, Some(cents), col);
                text::draw(
                    &p,
                    &format!("{:+.0} cents", cents),
                    pos2(screen.center().x, screen.max.y - px(18.0)),
                    Align2::CENTER_CENTER,
                    Style::new(12.0, 700, th.caption),
                    None,
                );
            }
            None => {
                text::draw(
                    &p,
                    "hold a note",
                    screen.center(),
                    Align2::CENTER_CENTER,
                    Style::new(16.0, 700, th.caption),
                    None,
                );
            }
        }
        // what it says: steady or not, and the note as it sounds
        let sx = screen.max.x + px(28.0);
        let sw = x + wd - sx;
        let (head, line) = held::words(kind, shift, h);
        let steady = matches!(h, Held::Steady(_));
        if steady {
            paint::led(&p, pos2(sx + px(9.0), yy + px(14.0)), 10.0, th.hit);
        } else {
            paint::dot(&p, pos2(sx + px(9.0), yy + px(14.0)), px(5.0), th.track);
        }
        let hr = text::draw(
            &p,
            &head,
            pos2(sx + px(28.0), yy + px(14.0)),
            Align2::LEFT_CENTER,
            Style::new(20.0, 800, if steady { th.hit } else { th.text }),
            Some(sw - px(28.0)),
        );
        let ly = caption_lines(&p, &line, sx, hr.max.y + px(14.0), sw, 14.0, 3);
        caption_lines(
            &p,
            &format!(
                "Steady means the note stays within {:.0} cents for a second. A wobbly note is fine to play; it \
                 just tells you the mic hears noise or the note is moving.",
                held::WOBBLE * 100.0
            ),
            sx,
            ly + px(18.0),
            sw,
            13.0,
            3,
        );
    }

    /// The key page: concert, B♭ or E♭, the horn's own marked; picked by a click or 1 to 3.
    pub(super) fn guide_horn_key(&mut self, ui: &mut Ui, st: &AppState, area: Rect, kind: Kind) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(20.0);
        let picked = played::horn_key(&st.config, kind);
        let rows = words::horn_key_rows(kind);
        let row_h = px(64.0);
        let list_h = 2.0 * px(8.0) + 3.0 * row_h + 2.0 * px(4.0);
        let card_h =
            (pad + Self::h_heading(&ctx) + list_h + px(16.0) + 2.0 * super::line_h(&ctx, 14.0) + pad)
                .min(area.height());
        let card = Rect::from_min_size(area.min, vec2(area.width(), card_h));
        paint::card(&p, card, 24.0, false);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let yy = self.heading(
            &p,
            "YOUR MUSIC IS WRITTEN IN",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "or press 1, 2 or 3",
            "",
        );
        let cur = HornKey::ALL.iter().position(|k| *k == picked);
        let (h, clicked) = super::guide::choice_rows(
            ui,
            Rect::from_min_size(pos2(x, yy), vec2(wd, 0.0)),
            &rows,
            cur,
            row_h,
        );
        if let Some(i) = clicked {
            self.acts.push(format!("setup:hornkey:{}", HornKey::ALL[i].key()));
        }
        let st_ = Style::new(14.0, 600, th.text_2);
        let mut ly = yy + h + px(16.0);
        for l in text::wrap(&ctx, &words::horn_key_note(kind, picked), st_, wd)
            .iter()
            .take(2)
        {
            ly = text::draw(&p, l, pos2(x, ly), Align2::LEFT_TOP, st_, None).max.y;
        }
    }
}
