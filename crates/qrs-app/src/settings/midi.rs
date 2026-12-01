//! Settings › Sound's MIDI KEYBOARDS card (new in this fork): the MIDI devices connected now, and the last key any
//! of them sent, so a keyboard can be seen to work the moment it is plugged in. Every device is read at once
//! (`qrs_midi`); nothing is ever sent to one.

use eframe::egui;
use egui::{Align2, Rect, Ui, pos2, vec2};
use qrs_midi::{Event, Kind, note_name};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;

use super::{SettingsView, caption_lines};
use crate::state::AppState;

/// The last thing a device did, in words: "C4 on Example Keys", "control 64 at 127 on Example Keys".
pub fn last_words(ev: &Event) -> String {
    match ev.kind {
        Kind::NoteOn { note, .. } => format!("{} on {}", note_name(note), ev.device),
        Kind::NoteOff { note } => format!("{} let go on {}", note_name(note), ev.device),
        Kind::Control { number, value } => format!("control {number} at {value} on {}", ev.device),
    }
}

/// The keys held now, in words: "C4  E4  G4", or nothing.
pub fn held_words(held: &[u8]) -> String {
    held.iter().map(|n| note_name(*n)).collect::<Vec<_>>().join("  ")
}

impl SettingsView {
    /// The card: its devices, the last key and the keys held. Returns its bottom.
    pub(super) fn draw_midi(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect, y: f32) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(20.0);
        let h = if self.midi_h > 0.0 { self.midi_h } else { px(150.0) };
        let card = Rect::from_min_size(pos2(body.min.x, y), vec2(body.width(), h));
        paint::card(&p, card, 24.0, false);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let devices = st.midi.devices();
        let mut yy = self.heading(
            &p,
            "MIDI KEYBOARDS",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "every one you plug in is read; nothing is sent to it",
            "",
        );
        if devices.is_empty() {
            yy = caption_lines(
                &p,
                "None is connected. Plug in a MIDI keyboard or a pad controller and it shows here within two \
                 seconds, with no setting to change.",
                x,
                yy,
                wd,
                13.0,
                3,
            );
        } else {
            for name in &devices {
                p.circle_filled(pos2(x + px(5.0), yy + px(10.0)), px(4.0), th.hit);
                yy = text::draw(
                    &p,
                    name,
                    pos2(x + px(18.0), yy),
                    Align2::LEFT_TOP,
                    Style::new(15.0, 800, th.text),
                    Some(wd - px(18.0)),
                )
                .max
                .y + px(6.0);
            }
            yy += px(4.0);
            let last = match st.midi.last() {
                Some(ev) => format!("Last: {}", last_words(&ev)),
                None => "Press a key: it shows here.".into(),
            };
            yy = caption_lines(&p, &last, x, yy, wd, 13.0, 1);
            let held = st.midi.held();
            if !held.is_empty() {
                yy = text::draw(
                    &p,
                    &format!("Held: {}", held_words(&held)),
                    pos2(x, yy + px(4.0)),
                    Align2::LEFT_TOP,
                    Style::new(13.0, 700, th.accent_ink),
                    Some(wd),
                )
                .max
                .y;
            }
        }
        // (a keyboard plugged in while the page is up, and keys as they are played)
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        let h = yy + pad - card.min.y;
        if (h - self.midi_h).abs() > 0.5 {
            self.midi_h = h;
            ctx.request_repaint();
        }
        card.min.y + h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn what_a_device_did_is_said_in_words() {
        let ev = |kind| Event {
            device: "Example Keys".into(),
            channel: 0,
            kind,
            at: Instant::now(),
        };
        assert_eq!(
            last_words(&ev(Kind::NoteOn {
                note: 60,
                velocity: 90
            })),
            "C4 on Example Keys"
        );
        assert_eq!(
            last_words(&ev(Kind::NoteOff { note: 61 })),
            "C#4 let go on Example Keys"
        );
        assert_eq!(
            last_words(&ev(Kind::Control {
                number: 64,
                value: 127
            })),
            "control 64 at 127 on Example Keys"
        );
        assert_eq!(held_words(&[60, 64, 67]), "C4  E4  G4");
        assert_eq!(held_words(&[]), "");
    }
}

// -- shortcuts from MIDI keys ----------------------------------------------------------------------------------------

use crate::midikeys::{self, ACTIONS, Learning};
use qrs_ui::widgets::{self, ButtonStyle};

/// What a clash asks: "C2 on Example Keys already runs Play, pause. Move it to Rewind 5 seconds?"
pub fn clash_words(l: &Learning) -> Option<String> {
    match l {
        Learning::Clash {
            action,
            device,
            trigger,
            had,
        } => Some(format!(
            "{} on {device} already runs {}. Move it to {}?",
            trigger.words(),
            midikeys::label(had),
            midikeys::label(action)
        )),
        _ => None,
    }
}

impl SettingsView {
    /// The MIDI SHORTCUTS card: every action a key can run, the key it has, Learn and Clear. Returns its bottom.
    pub(super) fn draw_midi_shortcuts(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect, y: f32) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(20.0);
        let cols = if body.width() > px(760.0) { 2 } else { 1 };
        let rows = ACTIONS.len().div_ceil(cols);
        let row_h = px(44.0);
        let asking = clash_words(&st.midi_learning);
        let head = Self::h_heading(&ctx) + px(44.0);
        let h = 2.0 * pad + head + rows as f32 * row_h + if asking.is_some() { px(96.0) } else { 0.0 };
        let card = Rect::from_min_size(pos2(body.min.x, y), vec2(body.width(), h));
        self.midi_keys_top = y - body.min.y;
        paint::card(&p, card, 24.0, false);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let mut yy = self.heading(
            &p,
            "MIDI SHORTCUTS",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "in a song: a key or a pad runs an action, and is not played",
            "",
        );
        let hint = match &st.midi_learning {
            Learning::Waiting(a) => format!(
                "Press the key, pad or button for \u{201c}{}\u{201d} on your keyboard now.",
                midikeys::label(a)
            ),
            _ if st.midi.devices().is_empty() => {
                "Connect a MIDI keyboard to teach it a shortcut. Mappings you made are kept.".into()
            }
            _ => "Learn, then press a key or a pad on the keyboard: it runs that action from then on.".into(),
        };
        yy = caption_lines(&p, &hint, x, yy, wd, 13.0, 2) + px(10.0);
        let style = ButtonStyle {
            size: 12.0,
            r: Some(10.0),
            ..Default::default()
        };
        // a key that already runs another action: asked before it moves
        if let Some(q) = &asking {
            let qs = Style::new(13.0, 700, th.text);
            let mut qy = yy;
            for line in text::wrap(&ctx, q, qs, wd) {
                qy = text::draw(&p, &line, pos2(x, qy), Align2::LEFT_TOP, qs, None)
                    .max
                    .y;
            }
            qy += px(8.0);
            let bh = px(36.0);
            let mw = widgets::button_width(&ctx, "Move it", "", 12.0, false);
            self.button(
                ui,
                Rect::from_min_size(pos2(x, qy), vec2(mw, bh)),
                "Move it",
                "",
                "midikey:move",
                ButtonStyle {
                    primary: true,
                    ..style
                },
            );
            let kw = widgets::button_width(&ctx, "Keep it where it is", "", 12.0, false);
            self.button(
                ui,
                Rect::from_min_size(pos2(x + mw + px(8.0), qy), vec2(kw, bh)),
                "Keep it where it is",
                "",
                "midikey:keep",
                style,
            );
            yy += px(96.0);
        }
        let col_w = (wd - (cols as f32 - 1.0) * px(24.0)) / cols as f32;
        let (lw, cw) = (
            widgets::button_width(&ctx, "Cancel", "", 12.0, false),
            widgets::button_width(&ctx, "Clear", "", 12.0, false),
        );
        for (i, (action, words)) in ACTIONS.iter().enumerate() {
            let (c, r) = (i / rows, i % rows);
            let rx = x + c as f32 * (col_w + px(24.0));
            let ry = yy + r as f32 * row_h;
            let mid = ry + row_h / 2.0;
            if r > 0 {
                p.hline(rx..=rx + col_w, ry, (1.0, th.divider));
            }
            let waiting = matches!(&st.midi_learning, Learning::Waiting(a) if a == action);
            let bound = st.midi_map.of(action).map(|b| b.words());
            let keys_x = rx + col_w - lw - cw - px(8.0);
            let label_w = (keys_x - rx - px(10.0)) * 0.46;
            text::draw(
                &p,
                words,
                pos2(rx, mid),
                Align2::LEFT_CENTER,
                Style::new(14.0, 700, th.text),
                Some(label_w),
            );
            let (what, colour) = match (&bound, waiting) {
                (_, true) => ("waiting for a key\u{2026}".to_string(), th.accent_ink),
                (Some(b), _) => (b.clone(), th.text_2),
                (None, _) => ("none".to_string(), th.caption),
            };
            text::draw(
                &p,
                &what,
                pos2(rx + label_w + px(10.0), mid),
                Align2::LEFT_CENTER,
                Style::new(13.0, 600, colour),
                Some(keys_x - rx - label_w - px(20.0)),
            );
            let bh = px(32.0);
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
        card.max.y
    }

    pub(super) fn midikey_act(&mut self, st: &mut AppState, arg: &str) {
        let (what, action) = arg.split_once(':').unwrap_or((arg, ""));
        match what {
            "learn" => st.midi_learning = Learning::Waiting(action.to_string()),
            "cancel" => st.midi_learning = Learning::Idle,
            "clear" => {
                st.midi_map.clear(action);
                st.midi_map.save(&mut st.config);
            }
            "move" | "keep" => {
                let mut l = std::mem::take(&mut st.midi_learning);
                if l.answer(&mut st.midi_map, what == "move") {
                    st.midi_map.save(&mut st.config);
                    self.say("Moved");
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;
    use crate::midikeys::Trigger;

    #[test]
    fn a_clash_names_the_key_and_both_actions() {
        let l = Learning::Clash {
            action: "rewind".into(),
            device: "Example Keys".into(),
            trigger: Trigger::Note(36),
            had: "play".into(),
        };
        assert_eq!(
            clash_words(&l).as_deref(),
            Some("C2 on Example Keys already runs Play, pause. Move it to Rewind 5 seconds?")
        );
        assert_eq!(clash_words(&Learning::Idle), None);
        assert_eq!(clash_words(&Learning::Waiting("play".into())), None);
    }
}
