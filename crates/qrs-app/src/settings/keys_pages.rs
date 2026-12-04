//! The guided setup's pages for a piano or keyboard over MIDI (OpenSpec `add-instrument-setups` 4.2-4.4, which take
//! over `add-keyboard-practice` 1b; new in this fork), and the instrument page's choice of what you play (3.1).
//!
//!     What do you play?   big choices, one per kind offered (`played::families`), then the devices for it: the
//!                         MIDI keyboards connected for a piano (the audio inputs for the others, `guide.rs`)
//!     Press any key       a keyboard on screen lights the keys held; "No MIDI keyboard is connected" until one is
//!     Lowest and highest  press the lowest key, then the highest: kept as config.json `keys_range`, and the song
//!                         screen's keyboard tile fits to it
//!     Which sound         the keyboard's own or the app's (`keys_sound`): the app can't play live keys yet, and says so
//!     Output              where the song plays (`guide.rs`, with a keyboard's words)
//!     Shortcuts           four of the MIDI shortcuts, learned as Settings > Sound's are (`midikeys`); Skip maps none
//!
//! Every line they draw is `setup_words`'s.

use eframe::egui;
use egui::{Align2, Color32, CursorIcon, Rect, Sense, Ui, pos2, vec2};
use qrs_instrument::Kind;
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle, interact};

use super::{SettingsView, caption_lines, centre_y, line_h};
use crate::keyboard::{self, Layout};
use crate::midikeys::{self, Learning};
use crate::played::{self, Pick, RangeLearn, Sound};
use crate::setup_words as words;
use crate::state::AppState;

/// The screenshots' keyboard.
pub(super) const STAGED_DEVICE: &str = "Digital Piano";

/// The MIDI keyboards connected (the screenshots': one digital piano).
pub(super) fn devices(st: &AppState, staged: bool) -> Vec<String> {
    if staged {
        vec![STAGED_DEVICE.to_string()]
    } else {
        st.midi.devices()
    }
}

/// The on-screen keyboard's height in every piano setup step, so it stays the same size from step to step.
const KEYS_H: f32 = 120.0;

/// A piano keyboard from `lo` to `hi` in `bed`, each key in `lit` lit in its colour, a small word under the keys in
/// `marks` ("lowest", "highest").
pub(super) fn draw_keys(
    p: &egui::Painter,
    bed: Rect,
    (lo, hi): (u8, u8),
    lit: &[(u8, Color32)],
    marks: &[(u8, &str)],
) {
    let th = t();
    let lay = Layout::new(lo, hi, bed.width());
    let kh = bed.height();
    p.rect_filled(bed.expand(px(2.0)), px(4.0), th.key_black);
    let colour = |n: u8| lit.iter().find(|(m, _)| *m == n).map(|(_, c)| *c);
    let labels = lay.white_w >= px(13.0);
    for k in &lay.keys {
        let plain = if k.black { th.key_black } else { th.key_white };
        let gap = if k.black { 0.0 } else { px(1.0) };
        let r = Rect::from_min_size(
            pos2(bed.min.x + k.x + gap / 2.0, bed.min.y),
            vec2((k.w - gap).max(1.0), kh * k.h),
        );
        let round = egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: 2,
            se: 2,
        };
        let fill = colour(k.note).unwrap_or(plain);
        p.rect_filled(r, round, fill);
        if k.black && fill == plain {
            p.rect_stroke(
                r,
                round,
                egui::Stroke::new(px(1.0), th.key_black),
                egui::StrokeKind::Inside,
            );
        }
        if labels && !k.black && k.note % 12 == 0 {
            text::draw(
                p,
                &format!("C{}", k.note as i32 / 12 - 1),
                pos2(r.center().x, bed.max.y + px(4.0)),
                Align2::CENTER_TOP,
                Style::new(10.0, 600, th.caption),
                None,
            );
        }
    }
    for (n, word) in marks {
        if let Some(k) = lay.key(*n) {
            let x = bed.min.x + k.x + k.w / 2.0;
            text::draw(
                p,
                word,
                pos2(x, bed.max.y + px(20.0)),
                Align2::CENTER_TOP,
                Style::new(12.0, 800, th.accent_ink),
                None,
            );
        }
    }
}

impl SettingsView {
    /// "What do you play?": a big choice per kind offered, the one played raised; a click pushes `act` and the kind's
    /// key. Returns the bottom.
    pub(super) fn kind_chooser(&mut self, ui: &Ui, st: &AppState, area: Rect, kind: Kind, act: &str) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let kinds = played::families(&st.config).kinds();
        let cols = if area.width() > px(900.0) { 5 } else { 3 };
        let rows = kinds.len().div_ceil(cols);
        let (gap, th_h) = (px(10.0), px(46.0));
        let tw = (area.width() - (cols as f32 - 1.0) * gap) / cols as f32;
        for (i, k) in kinds.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(
                    area.min.x + (i % cols) as f32 * (tw + gap),
                    area.min.y + (i / cols) as f32 * (th_h + gap),
                ),
                vec2(tw, th_h),
            );
            let on = *k == kind;
            let resp = interact(ui, r, (act.to_string(), i), Sense::click());
            if on {
                paint::raised(&p, r, Some(14.0), 4.0, Fill::Base, 0.0);
            } else {
                paint::inset(&p, r, Some(14.0), 3.0, Fill::Base);
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() && !on {
                self.acts.push(format!("{act}{}", k.key()));
            }
            let c = pos2(r.min.x + px(18.0), centre_y(r));
            if on {
                paint::led(&p, c, 9.0, th.accent);
            } else {
                paint::dot(&p, c, px(4.0), th.track);
            }
            text::draw(
                &p,
                k.label(),
                pos2(c.x + px(16.0), c.y),
                Align2::LEFT_CENTER,
                Style::new(
                    15.0,
                    if on { 800 } else { 700 },
                    if on || resp.hovered() { th.text } else { th.text_2 },
                ),
                Some(r.max.x - c.x - px(24.0)),
            );
        }
        area.min.y + rows as f32 * th_h + (rows as f32 - 1.0) * gap
    }

    /// A piano's first page under the choice: the MIDI keyboards connected, the one read lit; none: what to check.
    pub(super) fn guide_input_keys(&mut self, ui: &Ui, st: &AppState, area: Rect, staged: bool) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(20.0);
        let devs = devices(st, staged);
        let saved = played::saved_device(&st.config);
        let pick = played::pick(&devs, saved.as_deref());
        let row_h = px(56.0);
        let n = devs.len().max(1) as f32;
        let list_h = 2.0 * px(8.0) + n * row_h + (n - 1.0) * px(4.0);
        let card_h = (pad + Self::h_heading(&ctx) + list_h + px(14.0) + 2.0 * line_h(&ctx, 13.0) + pad)
            .min(area.height());
        let card = Rect::from_min_size(area.min, vec2(area.width(), card_h));
        paint::card(&p, card, 24.0, false);
        let c = words::input_card(Kind::Piano);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let yy = self.heading(
            &p,
            &c.heading,
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            &c.help,
            "",
        );
        if devs.is_empty() {
            let (head, line) = words::press_key(0, None);
            p.circle_filled(pos2(x + px(6.0), yy + px(12.0)), px(5.0), th.late);
            text::draw(
                &p,
                &head,
                pos2(x + px(22.0), yy + px(12.0)),
                Align2::LEFT_CENTER,
                Style::new(18.0, 800, th.text),
                Some(wd - px(22.0)),
            );
            caption_lines(&p, &line, x + px(22.0), yy + px(30.0), wd - px(22.0), 14.0, 2);
            // (a keyboard plugged in is listed within two seconds)
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return;
        }
        let rows: Vec<(String, String)> = devs
            .iter()
            .map(|d| (d.clone(), "a MIDI keyboard, connected now".to_string()))
            .collect();
        let current = match &pick {
            Pick::One(name) => devs.iter().position(|d| d == name),
            _ => None,
        };
        let (h, clicked) = super::guide::choice_rows(
            ui,
            Rect::from_min_size(pos2(x, yy), vec2(wd, 0.0)),
            &rows,
            current,
            row_h,
        );
        if let Some(i) = clicked {
            self.acts.push(format!("setup:keysdev:{i}"));
        }
        let note = match pick {
            Pick::Ask(_) => "Several are connected: pick the one you play, or press a key on it.",
            _ => "Found by itself. Plug in another and it shows here too.",
        };
        caption_lines(&p, note, x + px(4.0), yy + h + px(14.0), wd - px(4.0), 13.0, 2);
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }

    /// Press any key: the keyboard on screen with the keys held lit, and whether one has been heard.
    pub(super) fn guide_press_key(
        &mut self,
        ui: &Ui,
        st: &AppState,
        area: Rect,
        staged: bool,
        heard: Option<u8>,
    ) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(20.0);
        let devs = devices(st, staged);
        let held: Vec<u8> = if staged { vec![60, 64, 67] } else { st.midi.held() };
        let heard = if staged { Some(60) } else { heard };
        let range = played::range(&st.config);
        let kb_h = px(KEYS_H);
        let card_h = (pad + Self::h_heading(&ctx) + px(64.0) + kb_h + px(40.0) + pad).min(area.height());
        let card = Rect::from_min_size(area.min, vec2(area.width(), card_h));
        paint::card(&p, card, 24.0, false);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let pick = played::pick(&devs, played::saved_device(&st.config).as_deref());
        let note = match &pick {
            Pick::One(n) => n.clone(),
            Pick::Ask(v) => format!("{} keyboards connected", v.len()),
            Pick::None => "no keyboard".into(),
        };
        let yy = self.heading(
            &p,
            "YOUR KEYBOARD",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            &note,
            "",
        );
        let (head, line) = words::press_key(devs.len(), heard);
        let col = match (devs.is_empty(), heard) {
            (true, _) => th.late,
            (_, Some(_)) => th.hit,
            _ => th.text,
        };
        let lc = pos2(x + px(9.0), yy + px(14.0));
        if devs.is_empty() || heard.is_some() {
            paint::led(&p, lc, 12.0, col);
        } else {
            paint::dot(&p, lc, px(5.0), th.unlit);
        }
        text::draw(
            &p,
            &head,
            pos2(x + px(30.0), lc.y),
            Align2::LEFT_CENTER,
            Style::new(22.0, 800, col),
            Some(wd - px(30.0)),
        );
        caption_lines(&p, &line, x + px(30.0), yy + px(32.0), wd - px(30.0), 14.0, 2);
        let bed = Rect::from_min_size(pos2(x, yy + px(64.0)), vec2(wd, kb_h));
        let lit: Vec<(u8, Color32)> = held.iter().map(|n| (*n, th.hit)).collect();
        draw_keys(&p, bed, range, &lit, &[]);
        // (keys as they're pressed, and a keyboard plugged in)
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    /// The lowest and highest keys: where it is, the keyboard with the two marked, Start over.
    pub(super) fn guide_range(&mut self, ui: &Ui, st: &AppState, area: Rect, learn: RangeLearn) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(20.0);
        let kb_h = px(KEYS_H);
        let card_h = (pad + Self::h_heading(&ctx) + px(70.0) + kb_h + px(44.0) + pad).min(area.height());
        let card = Rect::from_min_size(area.min, vec2(area.width(), card_h));
        paint::card(&p, card, 24.0, false);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let kept = played::saved_range(&st.config)
            .map(|r| format!("kept: {}", played::range_words(r)))
            .unwrap_or_else(|| "not set yet: a full piano assumed".into());
        let yy = self.heading(
            &p,
            "YOUR KEYBOARD'S RANGE",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            &kept,
            "",
        );
        let (head, line) = words::range_prompt(&learn);
        let done = learn.done().is_some();
        let bw = widgets::button_width(&ctx, "Start over", "R", 14.0, false).max(px(150.0));
        if learn.low.is_some() {
            self.button(
                ui,
                Rect::from_min_size(pos2(x + wd - bw, yy), vec2(bw, px(44.0))),
                "Start over",
                "R",
                "setup:rangeagain",
                ButtonStyle {
                    size: 14.0,
                    r: Some(14.0),
                    ..Default::default()
                },
            );
        }
        text::draw(
            &p,
            &head,
            pos2(x, yy + px(12.0)),
            Align2::LEFT_CENTER,
            Style::new(22.0, 800, if done { th.hit } else { th.text }),
            Some(wd - bw - px(16.0)),
        );
        caption_lines(&p, &line, x, yy + px(30.0), wd - bw - px(16.0), 14.0, 2);
        // the keyboard: as far as it goes once known, a whole piano before
        let shown = learn
            .done()
            .map(|(lo, hi)| keyboard::fit(Some((lo, hi)), Some((lo, hi)), wd / px(1.0)))
            .unwrap_or(played::PIANO);
        let bed = Rect::from_min_size(pos2(x, yy + px(70.0)), vec2(wd, kb_h));
        let mut lit = Vec::new();
        let mut marks = Vec::new();
        if let Some(lo) = learn.low {
            lit.push((lo, th.accent));
            marks.push((lo, if done { "lowest" } else { "this one?" }));
        }
        if let Some(hi) = learn.high {
            lit.push((hi, th.accent));
            marks.push((hi, "highest"));
        }
        draw_keys(&p, bed, shown, &lit, &marks);
        caption_lines(
            &p,
            words::RANGE_SKIP,
            x,
            card.max.y - pad - line_h(&ctx, 13.0),
            wd,
            13.0,
            1,
        );
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    /// The keyboard's own sound or the app's, and what that means today.
    pub(super) fn guide_keys_sound(&mut self, ui: &Ui, st: &AppState, area: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(20.0);
        let picked = played::sound(&st.config);
        let rows = words::sound_rows();
        let row_h = px(64.0);
        let list_h = 2.0 * px(8.0) + 2.0 * row_h + px(4.0);
        let card_h = (pad + Self::h_heading(&ctx) + list_h + px(16.0) + 2.0 * line_h(&ctx, 14.0) + pad)
            .min(area.height());
        let card = Rect::from_min_size(area.min, vec2(area.width(), card_h));
        paint::card(&p, card, 24.0, false);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let yy = self.heading(
            &p,
            "WHEN YOU PRESS A KEY",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "or press 1 or 2",
            "",
        );
        let cur = Some(if picked == Sound::App { 1 } else { 0 });
        let (h, clicked) = super::guide::choice_rows(
            ui,
            Rect::from_min_size(pos2(x, yy), vec2(wd, 0.0)),
            &rows,
            cur,
            row_h,
        );
        if let Some(i) = clicked {
            self.acts.push(format!(
                "setup:keysound:{}",
                if i == 1 { "app" } else { "keyboard" }
            ));
        }
        let st_ = Style::new(14.0, 600, if picked == Sound::App { th.late } else { th.text_2 });
        let mut ly = yy + h + px(16.0);
        for l in text::wrap(&ctx, &words::sound_note(picked), st_, wd)
            .iter()
            .take(2)
        {
            ly = text::draw(&p, l, pos2(x, ly), Align2::LEFT_TOP, st_, None).max.y;
        }
    }

    /// Spare keys as shortcuts: four actions, the key each has, Learn and Clear (as Settings > Sound's card).
    pub(super) fn guide_shortcuts(&mut self, ui: &Ui, st: &AppState, area: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(20.0);
        let row_h = px(50.0);
        let n = played::SETUP_SHORTCUTS.len() as f32;
        let card_h = (pad + Self::h_heading(&ctx) + line_h(&ctx, 13.0) * 2.0 + px(10.0) + n * row_h + pad)
            .min(area.height());
        let card = Rect::from_min_size(area.min, vec2(area.width(), card_h));
        paint::card(&p, card, 24.0, false);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let mut yy = self.heading(
            &p,
            "SHORTCUTS",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "optional: in a song, the key runs the action and is not played",
            "",
        );
        let hint = match &st.midi_learning {
            Learning::Waiting(a) => format!(
                "Press the key for \u{201c}{}\u{201d} on your keyboard now.",
                midikeys::label(a)
            ),
            _ => words::SHORTCUTS_NOTE.to_string(),
        };
        yy = caption_lines(&p, &hint, x, yy, wd, 13.0, 2) + px(10.0);
        let style = ButtonStyle {
            size: 13.0,
            r: Some(12.0),
            ..Default::default()
        };
        let (lw, cw) = (
            widgets::button_width(&ctx, "Cancel", "", 13.0, false).max(px(96.0)),
            widgets::button_width(&ctx, "Clear", "", 13.0, false).max(px(80.0)),
        );
        for (i, action) in played::SETUP_SHORTCUTS.iter().enumerate() {
            let ry = yy + i as f32 * row_h;
            let mid = ry + row_h / 2.0;
            if i > 0 {
                p.hline(x..=x + wd, ry, (1.0, th.divider));
            }
            let waiting = matches!(&st.midi_learning, Learning::Waiting(a) if a == action);
            let bound = st.midi_map.of(action).map(|b| b.words());
            text::draw(
                &p,
                midikeys::label(action),
                pos2(x, mid),
                Align2::LEFT_CENTER,
                Style::new(15.0, 700, th.text),
                Some(wd * 0.3),
            );
            let (what, colour) = match (&bound, waiting) {
                (_, true) => ("waiting for a key\u{2026}".to_string(), th.accent_ink),
                (Some(b), _) => (b.clone(), th.text_2),
                (None, _) => ("no key".to_string(), th.caption),
            };
            let keys_x = x + wd - lw - cw - px(8.0);
            text::draw(
                &p,
                &what,
                pos2(x + wd * 0.32, mid),
                Align2::LEFT_CENTER,
                Style::new(14.0, 600, colour),
                Some(keys_x - x - wd * 0.32 - px(10.0)),
            );
            let bh = px(36.0);
            let (l_label, l_act) = if waiting {
                ("Cancel", "midikey:cancel".to_string())
            } else {
                ("Learn", format!("midikey:learn:{action}"))
            };
            self.button(
                ui,
                Rect::from_min_size(pos2(keys_x, mid - bh / 2.0), vec2(lw, bh)),
                l_label,
                "",
                &l_act,
                ButtonStyle {
                    primary: waiting,
                    ..style
                },
            );
            self.button(
                ui,
                Rect::from_min_size(pos2(keys_x + lw + px(8.0), mid - bh / 2.0), vec2(cw, bh)),
                "Clear",
                "",
                &format!("midikey:clear:{action}"),
                ButtonStyle {
                    enabled: bound.is_some(),
                    ..style
                },
            );
        }
        if st.midi_learning != Learning::Idle {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// The output page's right card for a keyboard: what you hear (no switch: the app doesn't play the keys yet).
    pub(super) fn keys_hear_card(&self, p: &egui::Painter, ctx: &egui::Context, b: Rect, st: &AppState) {
        let th = t();
        let pad = px(20.0);
        let o = words::output(Kind::Piano, false);
        let (bx, bw) = (b.min.x + pad, b.width() - 2.0 * pad);
        let yy = self.heading(p, &o.heading, bx, b.min.y + pad, None, "", "");
        let sound = played::sound(&st.config);
        let mut ly = yy;
        let head = if sound == Sound::App && played::APP_PLAYS_KEYS {
            "The app's piano"
        } else {
            "Your keyboard's own sound"
        };
        ly = text::draw(
            p,
            head,
            pos2(bx, ly),
            Align2::LEFT_TOP,
            Style::new(17.0, 800, th.text),
            Some(bw),
        )
        .max
        .y + px(8.0);
        let cst = Style::new(14.0, 500, th.text_2);
        for l in text::wrap(ctx, &o.caption, cst, bw).iter().take(3) {
            ly = text::draw(p, l, pos2(bx, ly), Align2::LEFT_TOP, cst, None).max.y;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn declining_the_shortcuts_maps_nothing() {
        // the shortcuts page maps a key only through Learn: Skip and Next leave the mappings as they were
        let mut cfg = qrs_library::Config::default();
        let map = crate::midikeys::Map::load(&cfg);
        assert!(map.0.is_empty());
        let mut flow = crate::guitar_setup::Flow::default();
        flow.for_kind(qrs_instrument::Kind::Piano);
        flow.step = crate::guitar_setup::Step::Shortcuts;
        flow.skip();
        assert_eq!(flow.step, crate::guitar_setup::Step::Timing);
        assert_eq!(
            flow.mark(crate::guitar_setup::Step::Shortcuts),
            crate::guitar_setup::Mark::Skipped
        );
        map.save(&mut cfg);
        assert!(crate::midikeys::Map::load(&cfg).0.is_empty());
        assert!(cfg.get(crate::midikeys::KEY).is_none(), "nothing written");
        // and the page says where to do it later
        assert!(crate::setup_words::SHORTCUTS_NOTE.contains("Settings > Sound > MIDI shortcuts"));
    }
}
