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

/// The half steps above concert pitch the chords are written at, for the instrument config.json names.
pub fn for_semis(cfg: &qrs_library::config::Config) -> i32 {
    let f = cfg.str(KEY_FOR, "C");
    FOR.iter().find(|(k, _, _)| *k == f).map_or(0, |x| x.2)
}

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

    /// Half steps the chords are moved: the song's pitch shift, the instrument they're written for, and a chart on
    /// a recording's own move.
    pub fn semis(&self, pitch: i32) -> i32 {
        pitch + FOR[self.for_i].2 + self.part.on.map_or(0, |o| o.transpose)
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
/// The bars inside a loop from `a` to `b` seconds: those whose middle is in it.
pub fn looped_bars(bars: &[PartBar], bpm: f64, ab: Option<(f64, f64)>) -> Vec<usize> {
    let Some((a, b)) = ab.filter(|(a, b)| b > a) else {
        return Vec::new();
    };
    (0..bars.len())
        .filter(|&i| {
            let end = bars
                .get(i + 1)
                .map(|n| n.time)
                .unwrap_or(bars[i].time + bars[i].beats.max(1) as f64 * 60.0 / bpm.max(1.0));
            let mid = (bars[i].time + end) / 2.0;
            mid >= a && mid <= b
        })
        .collect()
}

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

/// The instruments that can be played real or synth: those with a recording's stem and the backing's both, by
/// their stems' (id, name) each. (the instrument, its real stems, its synth stem)
pub fn switchable(stems: &[(&str, &str)]) -> Vec<(&'static str, Vec<usize>, usize)> {
    let mut out = Vec::new();
    for (inst, synth_id) in [
        ("Piano", "synth_piano"),
        ("Bass", "synth_bass"),
        ("Drums", "synth_drums"),
    ] {
        let Some(s) = stems.iter().position(|(id, _)| *id == synth_id) else {
            continue;
        };
        let word = inst.to_lowercase();
        let real: Vec<usize> = stems
            .iter()
            .enumerate()
            .filter(|(_, (id, name))| {
                !id.starts_with("synth_") && format!("{id} {name}").to_lowercase().contains(&word)
            })
            .map(|(i, _)| i)
            .collect();
        if !real.is_empty() {
            out.push((inst, real, s));
        }
    }
    out
}

impl super::PlayerView {
    /// Each instrument that can be played real or synth, and whether it's the synth now.
    fn instrument_switches(&self) -> Vec<(String, bool)> {
        let Some(set) = &self.mixer.stems else {
            return Vec::new();
        };
        let ids: Vec<(&str, &str)> = set
            .stems
            .iter()
            .map(|s| (s.info.id.as_str(), s.info.name.as_str()))
            .collect();
        switchable(&ids)
            .into_iter()
            .map(|(inst, _, synth)| (inst.to_string(), self.mixer.mix.get(synth).is_some_and(|m| m.on)))
            .collect()
    }

    /// Play an instrument real (the recording's stem) or synth (the backing's), the other off.
    pub(super) fn switch_real(&mut self, inst: &str) {
        let Some(set) = self.mixer.stems.clone() else {
            return;
        };
        let ids: Vec<(&str, &str)> = set
            .stems
            .iter()
            .map(|s| (s.info.id.as_str(), s.info.name.as_str()))
            .collect();
        let Some((name, real, synth)) = switchable(&ids)
            .into_iter()
            .find(|(i, _, _)| i.eq_ignore_ascii_case(inst))
        else {
            return;
        };
        let to_synth = !self.mixer.mix.get(synth).is_some_and(|m| m.on);
        for i in real {
            if let Some(m) = self.mixer.mix.get_mut(i) {
                m.on = !to_synth;
            }
        }
        if let Some(m) = self.mixer.mix.get_mut(synth) {
            m.on = to_synth;
        }
        self.remix_now();
        self.say(
            format!("{name}: "),
            if to_synth {
                "synth (the chart's backing)"
            } else {
                "real (the recording)"
            },
        );
    }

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
        // a value with − and + after it; the step clicked, if one was
        let mut tx = x + px(18.0);
        let mut stepper = |label: &str, id: &str, step: i32| -> Option<i32> {
            let lr = text::draw(
                &p,
                label,
                pos2(tx, top),
                Align2::LEFT_TOP,
                Style::new(13.0, 700, th.text_2),
                None,
            );
            tx = lr.max.x + px(8.0);
            let mut got = None;
            for (d, sym) in [(-step, "\u{2212}"), (step, "+")] {
                let r = Rect::from_min_size(pos2(tx, top - px(4.0)), vec2(px(26.0), px(26.0)));
                let resp = interact(ui, r, ("lead-step", id, d), Sense::click());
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
                    got = Some(d);
                }
                tx = r.max.x + px(4.0);
            }
            tx += px(14.0);
            got
        };
        let mut acts: Vec<String> = Vec::new();
        match part.on {
            // on its own: the tempo, slower and faster (the chart is made again at it, and its backing)
            None => {
                if let Some(d) = stepper(&format!("\u{2669} = {:.0}", part.bpm), "tempo", 5) {
                    acts.push(format!("lead_tempo:{d}"));
                }
            }
            // on a recording: the bar it starts on, and the half steps it's moved
            Some(on) => {
                if let Some(d) = stepper(&format!("Starts on bar {}", on.start_bar + 1), "start", 1) {
                    acts.push(format!("lead_start:{d}"));
                }
                let tr = if on.transpose == 0 {
                    "as written".to_string()
                } else {
                    format!("{:+}", on.transpose)
                };
                if let Some(d) = stepper(&format!("Key {tr}"), "key", 1) {
                    acts.push(format!("lead_key:{d}"));
                }
                // the chart taken off the recording (and the chords it wrote over the tab)
                let label = "Remove chart";
                let st_ = Style::new(13.0, 700, th.text_2);
                let w = text::width(&ctx, label, st_) + px(18.0);
                let r = Rect::from_min_size(pos2(tx, top - px(4.0)), vec2(w, px(26.0)));
                let resp = interact(ui, r, "lead-remove", Sense::click());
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
                text::draw(&p, label, r.center(), Align2::CENTER_CENTER, st_, None);
                if resp.clicked() {
                    acts.push("lead_remove".into());
                }
            }
        }
        // at the right: the style and the chorus; on a recording, each instrument's real or synth
        let switches = self.instrument_switches();
        if switches.is_empty() {
            let choruses = if part.on.is_some() {
                String::new()
            } else {
                format!(" of {}", part.choruses)
            };
            text::draw(
                &p,
                &format!("{}  \u{b7}  Chorus {chorus}{choruses}", part.chart.style),
                pos2(well.max.x - pad, top),
                Align2::RIGHT_TOP,
                Style::new(13.0, 600, th.caption),
                Some(well.width() * 0.4),
            );
        } else {
            let mut rx = well.max.x - pad;
            for (name, synth) in switches.iter().rev() {
                let label = format!("{name}: {}", if *synth { "synth" } else { "real" });
                let st_ = Style::new(13.0, 700, if *synth { th.accent } else { th.text_2 });
                let w = text::width(&ctx, &label, st_) + px(18.0);
                let r = Rect::from_min_size(pos2(rx - w, top - px(4.0)), vec2(w, px(26.0)));
                let resp = interact(ui, r, ("lead-real", name.as_str()), Sense::click());
                paint::raised(
                    &p,
                    r,
                    Some(9.0),
                    if resp.hovered() { 3.0 } else { 2.0 },
                    Fill::Base,
                    0.0,
                );
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                text::draw(&p, &label, r.center(), Align2::CENTER_CENTER, st_, None);
                if resp.clicked() {
                    acts.push(format!("lead_real:{}", name.to_lowercase()));
                }
                rx = r.min.x - px(6.0);
            }
        }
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
        // the looped bars, as the song overview marks them
        let looped = looped_bars(&part.bars, part.bpm, self.loop_a.zip(self.loop_b));
        for (k, row) in rows.iter().enumerate().skip(first).take(fit) {
            let y = grid.min.y + (k - first) as f32 * row_h;
            for (j, &bi) in row.iter().enumerate() {
                let b = &part.bars[bi];
                let r = Rect::from_min_size(
                    pos2(grid.min.x + j as f32 * bar_w, y + px(18.0)),
                    vec2(bar_w, row_h - px(26.0)),
                );
                let playing = cur == Some(bi);
                // a click on a bar goes there
                let resp = interact(ui, r, ("lead-bar", bi), Sense::click());
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    if !playing {
                        p.rect_filled(r.shrink(px(2.0)), px(10.0), th.text.gamma_multiply(0.05));
                    }
                }
                if resp.clicked() {
                    acts.push(format!("lead_seek:{}", b.time));
                }
                if looped.contains(&bi) {
                    let lr = r.shrink2(vec2(px(1.0), px(2.0)));
                    p.rect_filled(lr, px(8.0), th.accent.gamma_multiply(0.14));
                    // its edges at the loop's first and last bar
                    let edge = egui::Stroke::new(px(2.0), th.accent);
                    if looped.first() == Some(&bi) {
                        p.line_segment([lr.left_top(), lr.left_bottom()], edge);
                    }
                    if looped.last() == Some(&bi) {
                        p.line_segment([lr.right_top(), lr.right_bottom()], edge);
                    }
                }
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
        self.acts.extend(acts);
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
    fn the_looped_bars_are_those_whose_middle_is_in_the_loop() {
        let p = part();
        let t = |i: usize| p.bars[i].time;
        assert!(looped_bars(&p.bars, p.bpm, None).is_empty());
        // from just after bar 1 starts to just before bar 3 ends: bars 1 to 3
        let a = t(1) + 0.1;
        let b = t(4) - 0.1;
        assert_eq!(looped_bars(&p.bars, p.bpm, Some((a, b))), vec![1, 2, 3]);
        // a loop inside half a bar holds none of it
        assert!(looped_bars(&p.bars, p.bpm, Some((t(2), t(2) + 0.2))).is_empty());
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
    fn each_instrument_switches_its_own_stems_only() {
        let stems = [
            ("vocals", "Vocals"),
            ("piano", "Piano"),
            ("bass", "Bass"),
            ("drums", "Drums"),
            ("synth_piano", "Piano (synth)"),
            ("synth_bass", "Bass (synth)"),
            ("synth_drums", "Drums (synth)"),
        ];
        let sw = switchable(&stems);
        assert_eq!(
            sw,
            vec![("Piano", vec![1], 4), ("Bass", vec![2], 5), ("Drums", vec![3], 6)]
        );
        // a recording with no piano stem: the piano can't be switched
        let no_piano = [
            ("bass", "Bass"),
            ("synth_piano", "Piano (synth)"),
            ("synth_bass", "Bass (synth)"),
        ];
        assert_eq!(switchable(&no_piano), vec![("Bass", vec![0], 2)]);
        // a chart on its own (no recording): nothing to switch
        assert!(switchable(&[("piano", "Piano"), ("bass", "Bass")]).is_empty());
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
