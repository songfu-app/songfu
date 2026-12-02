//! The piano roll (new in this fork, plan item 13): a song's notes as bars of time against pitch, the whole song
//! across the well. While the song engine writes a song's notes, they appear on it as they arrive, a colour for
//! each stem, with a line showing how far each stem has been written. Otherwise it shows the part on screen.
//!
//! Shift+N shows it in the tab's place, and hides it again; it comes up by itself while the open song's notes are
//! being written. A click on it goes to that moment of the song.

use eframe::egui;
use egui::{Align2, Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::interact;

use crate::enginejobs::Live;

/// The stems a transcription writes, in the order they are shown, and what each is called.
pub const STEMS: [(&str, &str); 3] = [("bass", "Bass"), ("guitar", "Guitar"), ("piano", "Piano")];

/// A note on the roll: its stem (an index into `STEMS`; 3 for the part on screen), start, end, pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RollNote {
    pub stem: usize,
    pub start: f64,
    pub end: f64,
    pub pitch: i32,
}

/// The notes a transcription has written so far, every stem together.
pub fn from_live(live: &Live) -> Vec<RollNote> {
    let mut out = Vec::new();
    for (k, (stem, _)) in STEMS.iter().enumerate() {
        for n in live.notes.get(*stem).into_iter().flatten() {
            out.push(RollNote {
                stem: k,
                start: n[0],
                end: n[1].max(n[0] + 0.05),
                pitch: n[2] as i32,
            });
        }
    }
    out
}

/// The pitches shown: the notes' lowest and highest with a little room, at least two octaves, within the piano.
pub fn pitch_range(notes: &[RollNote]) -> (i32, i32) {
    let lo = notes.iter().map(|n| n.pitch).min().unwrap_or(40);
    let hi = notes.iter().map(|n| n.pitch).max().unwrap_or(76);
    let (mut lo, mut hi) = ((lo - 2).max(21), (hi + 2).min(108));
    while hi - lo < 24 {
        lo = (lo - 1).max(21);
        hi = (hi + 1).min(108);
    }
    (lo, hi)
}

fn stem_color(k: usize) -> Color32 {
    match k {
        0 => Color32::from_rgb(86, 156, 255),
        1 => Color32::from_rgb(247, 178, 60),
        2 => Color32::from_rgb(110, 210, 140),
        _ => t().accent,
    }
}

impl super::PlayerView {
    /// The notes on the roll now: a transcription of this song (running, or run in this session), else the part.
    fn roll_source(&self) -> (Vec<RollNote>, Option<Live>) {
        if let Some(live) = crate::enginejobs::live_notes(std::path::Path::new(&self.entry.path)) {
            return (from_live(&live), Some(live));
        }
        let opens = &self.chart.opens;
        let notes = self
            .chart
            .glyphs
            .iter()
            .map(|g| RollNote {
                stem: 3,
                start: g.t,
                end: g.t + g.sus.max(0.12),
                pitch: opens.get(g.string.max(0) as usize).copied().unwrap_or(40) + g.fret,
            })
            .collect();
        (notes, None)
    }

    /// A transcription of the open song is running: the roll comes up by itself.
    pub(super) fn roll_live(&self) -> bool {
        crate::enginejobs::live_notes(std::path::Path::new(&self.entry.path)).is_some_and(|l| !l.finished)
    }

    /// The roll in `well`, at song time `now`.
    pub(super) fn draw_roll(&mut self, ui: &Ui, well: Rect, now: f64) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        paint::well(&p, well, 24.0);
        let (notes, live) = self.roll_source();
        let duration = self
            .chart
            .arr
            .song_length
            .max(notes.iter().map(|n| n.end).fold(1.0, f64::max));
        let pad = px(18.0);
        let head = px(34.0);
        let area = Rect::from_min_max(
            pos2(well.min.x + pad + px(30.0), well.min.y + pad + head),
            pos2(well.max.x - pad, well.max.y - pad),
        );
        let (lo, hi) = pitch_range(&notes);
        let row = area.height() / (hi - lo + 1) as f32;
        let x_of = |tt: f64| area.min.x + (tt / duration).clamp(0.0, 1.0) as f32 * area.width();
        let y_of = |pitch: i32| area.max.y - (pitch - lo + 1) as f32 * row;
        // each C, named
        for pitch in lo..=hi {
            if pitch % 12 == 0 {
                let y = y_of(pitch) + row;
                p.line_segment(
                    [pos2(area.min.x, y), pos2(area.max.x, y)],
                    Stroke::new(px(1.0), th.caption.gamma_multiply(0.35)),
                );
                text::draw(
                    &p,
                    &format!("C{}", pitch / 12 - 1),
                    pos2(area.min.x - px(6.0), y - row / 2.0),
                    Align2::RIGHT_CENTER,
                    Style::new(10.0, 600, th.caption),
                    None,
                );
            }
        }
        // the bars: every one when they're far enough apart, else every fourth
        let bars: Vec<f64> = self
            .chart
            .arr
            .beats
            .iter()
            .filter(|b| b.measure >= 0)
            .map(|b| b.time)
            .collect();
        let step = if bars.len() as f32 * px(6.0) > area.width() {
            4
        } else {
            1
        };
        for (k, &bt) in bars.iter().enumerate().step_by(step) {
            let x = x_of(bt);
            let strong = k % (4 * step) == 0;
            p.line_segment(
                [pos2(x, area.min.y), pos2(x, area.max.y)],
                Stroke::new(
                    px(1.0),
                    th.caption.gamma_multiply(if strong { 0.3 } else { 0.15 }),
                ),
            );
        }
        // the notes
        for n in &notes {
            let (x0, x1) = (x_of(n.start), x_of(n.end));
            let y = y_of(n.pitch);
            let r = Rect::from_min_max(pos2(x0, y + row * 0.1), pos2(x1.max(x0 + px(2.0)), y + row * 0.9));
            p.rect_filled(
                r,
                px(1.5),
                stem_color(n.stem).gamma_multiply(if n.end < now { 0.75 } else { 1.0 }),
            );
        }
        // how far each stem has been written, and the strip at the top that says so
        let mut x = well.min.x + pad;
        let top = well.min.y + pad + px(6.0);
        if let Some(live) = &live {
            for (k, (stem, name)) in STEMS.iter().enumerate() {
                let Some(done) = live.done.get(*stem).copied() else {
                    continue;
                };
                let c = stem_color(k);
                if done < 1.0 {
                    let lx = x_of(done * duration);
                    p.line_segment(
                        [pos2(lx, area.min.y), pos2(lx, area.max.y)],
                        Stroke::new(px(2.0), c),
                    );
                }
                p.circle_filled(pos2(x + px(5.0), top + px(7.0)), px(5.0), c);
                let words = if done >= 1.0 {
                    format!("{name}: written")
                } else {
                    format!("{name}: {:.0}%", done * 100.0)
                };
                let r = text::draw(
                    &p,
                    &words,
                    pos2(x + px(16.0), top),
                    Align2::LEFT_TOP,
                    Style::new(13.0, 700, th.text_2),
                    None,
                );
                x = r.max.x + px(18.0);
            }
            let note = if live.finished {
                "the notes are written: pick a (transcribed) part to play it"
            } else {
                "writing the notes\u{2026}"
            };
            text::draw(
                &p,
                note,
                pos2(well.max.x - pad, top),
                Align2::RIGHT_TOP,
                Style::new(13.0, 600, th.caption),
                Some(well.width() * 0.45),
            );
            if !live.finished {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        } else {
            text::draw(
                &p,
                &format!(
                    "{}: {} notes  \u{b7}  Shift+N: back to the tab",
                    self.part_name,
                    notes.len()
                ),
                pos2(x, top),
                Align2::LEFT_TOP,
                Style::new(13.0, 700, th.text_2),
                None,
            );
        }
        if notes.is_empty() {
            text::draw(
                &p,
                "No notes yet",
                area.center(),
                Align2::CENTER_CENTER,
                Style::new(15.0, 600, th.caption),
                None,
            );
        }
        // where the song is, and a click to go somewhere
        let px_now = x_of(now);
        p.line_segment(
            [pos2(px_now, area.min.y), pos2(px_now, area.max.y)],
            Stroke::new(px(2.0), th.accent),
        );
        let resp = interact(ui, area, "piano-roll", Sense::click());
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let tt = ((pos.x - area.min.x) / area.width()).clamp(0.0, 1.0) as f64 * duration;
            self.seek(tt);
        }
        if self.transport.playing() {
            ctx.request_repaint();
        }
        let _ = vec2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transcriptions_notes_reach_the_roll_as_they_arrive() {
        let mut live = Live::default();
        assert!(from_live(&live).is_empty());
        // the first window of the bass, then the guitar's too
        let mut notes = std::collections::HashMap::new();
        notes.insert(
            "bass".to_string(),
            vec![[0.5, 0.9, 40.0, 0.8], [1.0, 1.4, 43.0, 0.7]],
        );
        live.notes = std::sync::Arc::new(notes.clone());
        assert_eq!(from_live(&live).len(), 2);
        notes.insert("guitar".to_string(), vec![[0.5, 0.55, 64.0, 0.6]]);
        live.notes = std::sync::Arc::new(notes);
        let roll = from_live(&live);
        assert_eq!(roll.len(), 3);
        // the guitar's very short note is drawn long enough to see; each stem its own colour
        let g = roll.iter().find(|n| n.stem == 1).unwrap();
        assert!(g.end - g.start >= 0.05);
        assert_eq!(roll.iter().filter(|n| n.stem == 0).count(), 2);
    }

    #[test]
    fn the_pitches_shown_fit_the_notes() {
        let n = |pitch| RollNote {
            stem: 0,
            start: 0.0,
            end: 1.0,
            pitch,
        };
        assert_eq!(pitch_range(&[n(40), n(43)]), (29, 54)); // two octaves at least, widened both ways
        assert_eq!(pitch_range(&[n(30), n(90)]), (28, 92));
        assert_eq!(pitch_range(&[]), (38, 78));
    }
}
