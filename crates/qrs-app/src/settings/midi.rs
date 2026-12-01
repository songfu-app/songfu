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
