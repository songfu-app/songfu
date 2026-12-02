//! The lead sheet (new in this fork, plan item 16): a chord-chart song's part drawn in place of the tab. Four bars
//! a row, a new row at each section mark, the bar playing lit with a line through it where the song is, the chorus
//! it's in. The chords follow the song's pitch (Shift ↑ / ↓), and can be written for a B♭, E♭ or F instrument.
//!
//! config.json: `lead_sheet_for` ("C", "Bb", "Eb" or "F": the instrument the chords are written for).

use eframe::egui;
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use qrs_formats::ireal::{ChordPart, PartBar, key_uses_flats, note_name, note_number};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::interact;

pub const KEY_FOR: &str = "lead_sheet_for";
/// The instruments the chords can be written for, and the half steps above concert pitch they're written at.
pub const FOR: [(&str, &str, i32); 4] = [
    ("C", "Concert", 0),
    ("Bb", "B\u{266d}", 2),
    ("Eb", "E\u{266d}", 9),
    ("F", "F", 7),
];
/// Bars a row.
const PER_ROW: usize = 4;

pub struct Lead {
    pub part: ChordPart,
    /// Which of `FOR` the chords are written for.
    pub for_i: usize,
}

impl Lead {
    pub fn new(part: ChordPart, cfg: &qrs_library::config::Config) -> Lead {
        let f = cfg.str(KEY_FOR, "C");
        Lead {
            part,
            for_i: FOR.iter().position(|(k, _, _)| *k == f).unwrap_or(0),
        }
    }

    /// Half steps the chords are moved: the song's pitch shift and the instrument they're written for.
    pub fn semis(&self, pitch: i32) -> i32 {
        pitch + FOR[self.for_i].2
    }

    /// The key as written now ("F", "D-").
    pub fn key(&self, pitch: i32) -> String {
        let k = &self.part.chart.key;
        let minor = k.ends_with('-');
        let root = k.trim_end_matches('-');
        match note_number(root) {
            Some(pc) => {
                let moved = pc + self.semis(pitch);
                // spelled as the key it lands on is usually written
                let flats = key_uses_flats(&format!(
                    "{}{}",
                    note_name(moved, true),
                    if minor { "-" } else { "" }
                ));
                format!("{}{}", note_name(moved, flats), if minor { "-" } else { "" })
            }
            None => k.clone(),
        }
    }

    /// A chord as shown now: moved, spelled in the key it's in, written the way a person reads it ("Cm7").
    pub fn chord_text(&self, c: &qrs_formats::ireal::Chord, pitch: i32) -> String {
        let flats = key_uses_flats(&self.key(pitch));
        c.transposed(self.semis(pitch), flats).display()
    }
}

/// The rows of a chorus: indices into `bars`, four a row, a new row at each section mark.
pub fn rows(bars: &[PartBar], chorus: u32) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    for (i, b) in bars.iter().enumerate().filter(|(_, b)| b.chorus == chorus) {
        let new_row = out
            .last()
            .is_none_or(|r| r.len() >= PER_ROW || (b.section.is_some() && !r.is_empty()));
        if new_row {
            out.push(vec![i]);
        } else if let Some(r) = out.last_mut() {
            r.push(i);
        }
    }
    out
}

impl super::PlayerView {
    /// The lead sheet in `well`, at song time `now`.
    pub(super) fn draw_lead(&mut self, ui: &Ui, well: Rect, now: f64) {
        let Some(lead) = &self.lead else { return };
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        paint::well(&p, well, 24.0);
        let pitch = self.mixer.pitch;
        let part = &lead.part;
        let cur = part.bar_at(now);
        let chorus = cur.map_or(1, |i| part.bars[i].chorus);
        let pad = px(22.0);
        // -- the strip at the top: the key, who it's written for, the chorus
        let top = well.min.y + pad;
        let key_r = text::draw(
            &p,
            &format!("Key of {}", lead.key(pitch).replace('-', " minor")),
            pos2(well.min.x + pad, top),
            Align2::LEFT_TOP,
            Style::new(15.0, 800, th.text),
            None,
        );
        let mut x = key_r.max.x + px(18.0);
        let mut pick: Option<usize> = None;
        for (i, (_, name, _)) in FOR.iter().enumerate() {
            let st_ = Style::new(
                13.0,
                if i == lead.for_i { 800 } else { 600 },
                if i == lead.for_i { th.accent } else { th.caption },
            );
            let w = text::width(&ctx, name, st_) + px(18.0);
            let r = Rect::from_min_size(pos2(x, top - px(4.0)), vec2(w, px(26.0)));
            let resp = interact(ui, r, ("lead-for", i), Sense::click());
            if i == lead.for_i {
                paint::raised(&p, r, Some(9.0), 3.0, Fill::Base, 0.0);
            } else if resp.hovered() {
                paint::raised(&p, r, Some(9.0), 1.5, Fill::Base, 0.0);
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            text::draw(&p, name, r.center(), Align2::CENTER_CENTER, st_, None);
            if resp.clicked() {
                pick = Some(i);
            }
            x = r.max.x + px(6.0);
        }
        // the tempo, slower and faster (the chart is made again at it, and its backing)
        let mut tempo: Option<i32> = None;
        let mut tx = x + px(18.0);
        let tempo_st = Style::new(13.0, 700, th.text_2);
        let label = format!("\u{2669} = {:.0}", part.bpm);
        let lr = text::draw(&p, &label, pos2(tx, top), Align2::LEFT_TOP, tempo_st, None);
        tx = lr.max.x + px(8.0);
        for (d, sym) in [(-5, "\u{2212}"), (5, "+")] {
            let r = Rect::from_min_size(pos2(tx, top - px(4.0)), vec2(px(26.0), px(26.0)));
            let resp = interact(ui, r, ("lead-tempo", d), Sense::click());
            paint::raised(
                &p,
                r,
                Some(9.0),
                if resp.hovered() { 3.0 } else { 1.5 },
                Fill::Base,
                0.0,
            );
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            text::draw(
                &p,
                sym,
                r.center(),
                Align2::CENTER_CENTER,
                Style::new(15.0, 800, th.text),
                None,
            );
            if resp.clicked() {
                tempo = Some(d);
            }
            tx = r.max.x + px(4.0);
        }
        text::draw(
            &p,
            &format!(
                "{}  \u{b7}  Chorus {chorus} of {}",
                part.chart.style, part.choruses
            ),
            pos2(well.max.x - pad, top),
            Align2::RIGHT_TOP,
            Style::new(13.0, 600, th.caption),
            Some(well.width() * 0.4),
        );
        // -- the bars
        let rows = rows(&part.bars, chorus);
        let grid = Rect::from_min_max(
            pos2(well.min.x + pad, top + px(40.0)),
            pos2(well.max.x - pad, well.max.y - pad),
        );
        let row_h = px(96.0).min(grid.height() / 3.0).max(px(60.0));
        let fit = ((grid.height() / row_h).floor() as usize).max(1);
        let cur_row = cur
            .and_then(|c| rows.iter().position(|r| r.contains(&c)))
            .unwrap_or(0);
        // the row playing second from the top, once there's more than fits
        let first = cur_row.saturating_sub(1).min(rows.len().saturating_sub(fit));
        let bar_w = grid.width() / PER_ROW as f32;
        for (k, row) in rows.iter().enumerate().skip(first).take(fit) {
            let y = grid.min.y + (k - first) as f32 * row_h;
            for (j, &bi) in row.iter().enumerate() {
                let b = &part.bars[bi];
                let r = Rect::from_min_size(
                    pos2(grid.min.x + j as f32 * bar_w, y + px(18.0)),
                    vec2(bar_w, row_h - px(26.0)),
                );
                let playing = cur == Some(bi);
                if playing {
                    paint::raised(&p, r.shrink(px(2.0)), Some(10.0), 4.0, Fill::Base, 0.0);
                    paint::ring(&p, r.shrink(px(2.0)), Some(10.0), 2.0, th.accent, true);
                }
                // the bar line before it (a double one at a section)
                let lx = r.min.x;
                let line = egui::Stroke::new(px(1.5), th.caption);
                p.line_segment([pos2(lx, r.min.y + px(6.0)), pos2(lx, r.max.y - px(6.0))], line);
                if b.section.is_some() {
                    p.line_segment(
                        [
                            pos2(lx + px(3.0), r.min.y + px(6.0)),
                            pos2(lx + px(3.0), r.max.y - px(6.0)),
                        ],
                        line,
                    );
                }
                // the section's mark over it
                if let Some(s) = &b.section {
                    let st_ = Style::new(12.0, 800, th.accent);
                    let w = text::width(&ctx, s, st_) + px(12.0);
                    let m = Rect::from_min_size(pos2(lx, y), vec2(w, px(18.0)));
                    paint::ring(&p, m, Some(5.0), 1.5, th.accent, false);
                    text::draw(&p, s, m.center(), Align2::CENTER_CENTER, st_, None);
                }
                // the chords, each where its beat is
                let beats = b.beats.max(1) as f64;
                let bar_len = (part
                    .bars
                    .get(bi + 1)
                    .map(|n| n.time)
                    .unwrap_or(b.time + beats * 60.0 / part.bpm)
                    - b.time)
                    .max(0.01);
                let n = b.chords.len();
                for (ci, (ct, c)) in b.chords.iter().enumerate() {
                    let frac = ((ct - b.time) / bar_len).clamp(0.0, 0.95) as f32;
                    let cx = r.min.x + px(12.0) + frac * (r.width() - px(16.0));
                    let size = if n > 2 { 17.0 } else { 22.0 };
                    let room = r.max.x - cx - px(6.0);
                    let room = if ci + 1 < n {
                        let next = ((b.chords[ci + 1].0 - b.time) / bar_len) as f32;
                        (r.min.x + px(12.0) + next * (r.width() - px(16.0))) - cx - px(4.0)
                    } else {
                        room
                    };
                    text::draw(
                        &p,
                        &lead.chord_text(c, pitch),
                        pos2(cx, r.center().y),
                        Align2::LEFT_CENTER,
                        Style::new(size, 800, if playing { th.text } else { th.text_2 }),
                        Some(room.max(px(20.0))),
                    );
                }
                if b.chords.is_empty() {
                    text::draw(
                        &p,
                        "\u{2215}",
                        pos2(r.min.x + px(14.0), r.center().y),
                        Align2::LEFT_CENTER,
                        Style::new(20.0, 600, th.caption),
                        None,
                    );
                }
                // where the song is in the bar
                if playing {
                    let f = ((now - b.time) / bar_len).clamp(0.0, 1.0) as f32;
                    let cx = r.min.x + px(6.0) + f * (r.width() - px(12.0));
                    p.line_segment(
                        [pos2(cx, r.min.y + px(4.0)), pos2(cx, r.max.y - px(4.0))],
                        egui::Stroke::new(px(2.5), th.accent),
                    );
                }
            }
            // the closing bar line at the row's end
            let ex = grid.min.x + row.len() as f32 * bar_w;
            p.line_segment(
                [pos2(ex, y + px(24.0)), pos2(ex, y + row_h - px(14.0))],
                egui::Stroke::new(px(1.5), th.caption),
            );
        }
        if cur.is_none() && now < part.lead_in {
            text::draw(
                &p,
                "The chart starts after a bar's count-in",
                pos2(grid.center().x, grid.max.y - px(6.0)),
                Align2::CENTER_BOTTOM,
                Style::new(13.0, 600, th.caption),
                None,
            );
        }
        if self.transport.playing() {
            ctx.request_repaint();
        }
        if let Some(i) = pick {
            self.acts.push(format!("lead_for:{}", FOR[i].0));
        }
        if let Some(d) = tempo {
            self.acts.push(format!("lead_tempo:{d}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::ireal::Chart;

    fn part() -> ChordPart {
        let chart = Chart {
            title: "Made Up".into(),
            composer: "Tester Ann".into(),
            style: "Medium Swing".into(),
            key: "F".into(),
            comp_style: String::new(),
            bpm: 0,
            repeats: 0,
            progression: "*A[T44F^7 |G-7 C7 |F^7 |C-7 F7 |Bb^7 |Bb-7 Eb7 |F^7 |G-7 C7 ]*B[A-7 |D7 |G-7 |C7 Z"
                .into(),
        };
        ChordPart::new(&chart, 120.0, 2).unwrap()
    }

    #[test]
    fn a_chorus_is_laid_out_four_bars_a_row_with_sections_on_new_rows() {
        let p = part();
        let r = rows(&p.bars, 1);
        assert_eq!(r, vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7], vec![8, 9, 10, 11]]);
        // the second chorus: the same, from its own bars
        assert_eq!(rows(&p.bars, 2)[0], vec![12, 13, 14, 15]);
    }

    #[test]
    fn chords_follow_the_pitch_and_the_instrument() {
        let cfg = qrs_library::config::Config::default();
        let mut lead = Lead::new(part(), &cfg);
        let c = &lead.part.bars[3].chords[0].1.clone(); // C-7
        assert_eq!((lead.key(0), lead.chord_text(c, 0)), ("F".into(), "Cm7".into()));
        // the song up a half step: in Gb, spelled with flats
        assert_eq!((lead.key(1), lead.chord_text(c, 1)), ("Gb".into(), "Dbm7".into()));
        // written for a Bb instrument: a whole step up, in G (sharps)
        lead.for_i = 1;
        assert_eq!((lead.key(0), lead.chord_text(c, 0)), ("G".into(), "Dm7".into()));
        // for an Eb instrument: in D
        lead.for_i = 2;
        let f7 = &lead.part.bars[3].chords[1].1.clone();
        assert_eq!((lead.key(0), lead.chord_text(f7, 0)), ("D".into(), "D7".into()));
    }
}
