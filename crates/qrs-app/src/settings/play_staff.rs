//! The play-along's tune on a staff (OpenSpec `add-instrument-setups` 4.6; new in this fork): for a piano and the
//! horns, whose `notation()` is a staff, not tab. The same parts as the tab (`play_along::draw_tab`): the bar being
//! played lighter, the cursor, the next note ringed, each note coloured and marked as it was judged; and, for a wrong
//! key, the key played as a faint head beside it. A treble clef unless the instrument reads bass clef; a horn's notes
//! written in the key picked for it (`played::written_shift`). Sharps, no key signature (the tune is in C).

use eframe::egui;
use egui::{Align2, Color32, FontId, Painter, Rect, pos2, vec2};
use qrs_instrument::{Clef, Kind};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::{judge_color, t};
use qrs_ui::units::px;

use super::snap;
use crate::playcheck::{self as pc, Mark, TuneNote};

const G_CLEF: char = '\u{E050}';
const F_CLEF: char = '\u{E062}';
const HEAD_HALF: char = '\u{E0A3}';
const HEAD_BLACK: char = '\u{E0A4}';
const SHARP: char = '\u{E262}';

/// A pitch's (diatonic number = octave * 7 + step, sharp), spelled with sharps.
pub fn spell(midi: i32) -> (i32, bool) {
    const STEP: [(i32, bool); 12] = [
        (0, false),
        (0, true),
        (1, false),
        (1, true),
        (2, false),
        (3, false),
        (3, true),
        (4, false),
        (4, true),
        (5, false),
        (5, true),
        (6, false),
    ];
    let (step, sharp) = STEP[midi.rem_euclid(12) as usize];
    ((midi.div_euclid(12) - 1) * 7 + step, sharp)
}

/// The staff's bottom line as a diatonic number: E4 on a treble staff, G2 on a bass staff.
pub fn bottom_line(clef: Clef) -> i32 {
    match clef {
        Clef::Treble => 30,
        Clef::Bass => 18,
    }
}

#[cfg(test)]
/// The pitch a note is written at for `kind` (a horn's above the pitch it sounds).
pub fn written(kind: Kind, midi: i32) -> i32 {
    midi + kind.written_above_concert()
}

/// Draws a SMuFL glyph with its left edge at `x` and its baseline at `y`.
fn sym(p: &Painter, ch: char, x: f32, y: f32, font: &FontId, col: Color32) {
    let g = p.layout_no_wrap(ch.to_string(), font.clone(), col);
    let base = g
        .rows
        .first()
        .and_then(|r| r.row.glyphs.first().map(|gl| r.pos.y + gl.pos.y))
        .unwrap_or(0.0);
    p.galley(pos2(x, y - base), g, col);
}

/// The height the staff takes in a well (the tab's for six strings, so the card doesn't jump).
pub fn well_h() -> f32 {
    px(44.0) + 5.0 * px(22.0) + px(40.0)
}

/// The tune on a staff in `well`, written `shift` semitones above the sound (a horn's key: `played::written_shift`).
/// `heard`: per note, the note played when it was the wrong one.
#[allow(clippy::too_many_arguments)]
pub fn draw_staff(
    p: &Painter,
    well: Rect,
    kind: Kind,
    shift: i32,
    tune: &[TuneNote],
    beat: Option<f64>,
    listening: bool,
    marks: &[Option<Mark>],
    heard: &[Option<i32>],
) {
    let th = t();
    paint::display(p, well, Some(16.0), 3.0);
    let sp = px(11.0);
    let clef = kind.clef();
    let bottom = bottom_line(clef);
    // the staff in the middle of the well, room above and below for the ledger lines and the marks
    let staff_bottom = snap(well.min.y + px(46.0) + 4.0 * sp + px(18.0));
    let y_of = |d: i32| staff_bottom - (d - bottom) as f32 * sp / 2.0;
    let left = well.min.x + px(16.0);
    let right = well.max.x - px(16.0);
    let font = text::music(4.0 * sp);
    for i in 0..5 {
        p.hline(left..=right, snap(staff_bottom - i as f32 * sp), (1.0, th.line));
    }
    let (clef_ch, clef_line) = match clef {
        Clef::Treble => (G_CLEF, bottom + 2),
        Clef::Bass => (F_CLEF, bottom + 6),
    };
    sym(p, clef_ch, left + px(6.0), y_of(clef_line), &font, th.text_2);
    let staff_top = staff_bottom - 4.0 * sp;
    let x_start = left + px(54.0);
    let beats = pc::length_beats(tune) as f32;
    let lead = px(22.0);
    let bw = (right - x_start - lead - px(12.0)) / beats;
    let x0 = x_start + lead;
    let bx = |b: f64| x0 + b as f32 * bw;
    let bar_beats = pc::BEATS_PER_BAR as f64;
    let bars = pc::bars(tune);
    let cur_bar = beat.map(|b| (b.max(0.0) / bar_beats).floor() as usize);
    if let Some(cb) = cur_bar
        && cb < bars
    {
        let a = bx(cb as f64 * bar_beats) - lead * 0.6;
        let b = (bx((cb + 1) as f64 * bar_beats) - lead * 0.6).min(right);
        let band = Rect::from_min_max(pos2(a, staff_top - px(30.0)), pos2(b, staff_bottom + px(14.0)));
        p.rect_filled(band, px(10.0), th.screen_hi);
        // (the staff over the band)
        for i in 0..5 {
            p.hline(a..=b, snap(staff_bottom - i as f32 * sp), (1.0, th.line));
        }
    }
    for b in 0..=bars {
        let x = snap(if b == bars {
            right
        } else {
            bx(b as f64 * bar_beats) - lead * 0.6
        });
        p.vline(x, staff_top..=staff_bottom, (1.0, th.bar_line));
        if b < bars {
            text::draw(
                p,
                &(b + 1).to_string(),
                pos2(x + px(6.0), staff_top - px(12.0)),
                Align2::LEFT_BOTTOM,
                Style::new(12.0, 700, th.caption),
                None,
            );
        }
    }
    if let Some(b) = beat {
        let cx = snap(bx(b.max(-0.6)).min(right));
        let bar = Rect::from_min_max(
            pos2(cx - px(1.5), staff_top - px(14.0)),
            pos2(cx + px(1.5), staff_bottom + px(10.0)),
        );
        let col = if listening { th.text } else { th.accent };
        if !listening {
            paint::glow(p, bar, th.accent, 6.0, None, None);
        }
        p.rect_filled(bar, px(1.0), col);
        let mk = px(6.0);
        p.add(egui::Shape::convex_polygon(
            vec![
                pos2(cx - mk, bar.min.y - px(8.0)),
                pos2(cx + mk, bar.min.y - px(8.0)),
                pos2(cx, bar.min.y - px(1.0)),
            ],
            col,
            egui::Stroke::NONE,
        ));
    }
    let next = match beat {
        Some(b) => tune.iter().position(|nt| nt.beat > b - 0.12),
        None if marks.iter().all(Option::is_none) => Some(0),
        None => None,
    };
    let head_w = 1.18 * sp;
    let middle = bottom + 4;
    // a head at diatonic `d` centred on `cx`: its ledger lines, its sharp, the head, its stem
    let note = |cx: f32, midi: i32, half: bool, col: Color32, stem: bool| {
        let (d, sharp) = spell(midi);
        let y = y_of(d);
        let hx = cx - head_w / 2.0;
        let mut l = bottom - 2;
        while l >= d {
            p.hline(
                hx - px(4.0)..=hx + head_w + px(4.0),
                snap(y_of(l)),
                (1.0, th.line),
            );
            l -= 2;
        }
        let mut l = bottom + 10;
        while l <= d {
            p.hline(
                hx - px(4.0)..=hx + head_w + px(4.0),
                snap(y_of(l)),
                (1.0, th.line),
            );
            l += 2;
        }
        if sharp {
            sym(p, SHARP, hx - 1.0 * sp, y, &font, col);
        }
        sym(p, if half { HEAD_HALF } else { HEAD_BLACK }, hx, y, &font, col);
        if stem {
            let w = px(1.3);
            if d < middle {
                let x = hx + head_w - w / 2.0;
                p.vline(x, y - 3.5 * sp..=y - sp * 0.15, (w, col));
            } else {
                let x = hx + w / 2.0;
                p.vline(x, y + sp * 0.15..=y + 3.5 * sp, (w, col));
            }
        }
        y
    };
    for (k, nt) in tune.iter().enumerate() {
        let cx = snap(bx(nt.beat));
        let midi = nt.midi() + shift;
        let now_note = beat.is_some_and(|b| (nt.beat - b).abs() * pc::period() <= 0.06);
        let mark = marks.get(k).copied().flatten();
        let col = if now_note {
            th.accent
        } else if let Some(m) = mark {
            judge_color(m.judge())
        } else if beat.is_some_and(|b| nt.beat < b - 0.1) {
            th.caption
        } else {
            th.text
        };
        // a wrong key: the key played, faint, just after the note
        if mark == Some(Mark::Wrong)
            && let Some(h) = heard.get(k).copied().flatten()
        {
            let ghost = judge_color(Mark::Wrong.judge()).gamma_multiply(0.45);
            note(cx + head_w * 1.3, h + shift, false, ghost, false);
        }
        let y = note(cx, midi, nt.beats >= 2.0, col, true);
        if now_note {
            paint::glow(
                p,
                Rect::from_center_size(pos2(cx, y), vec2(head_w, sp)),
                th.accent,
                6.0,
                None,
                Some(sp / 2.0),
            );
        }
        if next == Some(k) && !now_note {
            p.circle_stroke(pos2(cx, y), sp * 1.05, egui::Stroke::new(px(2.0), th.accent));
        }
        if let Some(m) = mark {
            text::draw(
                p,
                m.word(),
                pos2(cx, well.max.y - px(14.0)),
                Align2::CENTER_CENTER,
                Style::new(11.0, 800, judge_color(m.judge())),
                None,
            );
        }
    }
    if let Some(b) = beat
        && b < 0.0
    {
        text::draw(
            p,
            &format!("{}", (-b).ceil() as i64),
            pos2(well.max.x - px(40.0), well.min.y + px(24.0)),
            Align2::CENTER_CENTER,
            Style::new(28.0, 800, th.accent_ink),
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tune_is_spelled_and_written_for_each_instrument() {
        // middle C on the first ledger line under a treble staff; E4 on its bottom line
        assert_eq!(spell(60), (28, false));
        assert_eq!(spell(64).0, bottom_line(Clef::Treble));
        assert_eq!(spell(61), (28, true));
        // a piano reads concert pitch; an alto sax's C is written as A, a trumpet's as D
        assert_eq!(written(Kind::Piano, 60), 60);
        assert_eq!(spell(written(Kind::AltoSax, 60)), spell(69));
        assert_eq!(spell(written(Kind::Trumpet, 60)), spell(62));
        // a trombone reads bass clef
        assert_eq!(bottom_line(Kind::Trombone.clef()), 18);
        assert_eq!(bottom_line(Kind::Piano.clef()), 30);
        // each horn's tune sits on its staff, in the key picked, with at most a ledger line or two
        for (kind, shift) in [
            (Kind::Trumpet, 2),
            (Kind::Trumpet, 0),
            (Kind::AltoSax, 9),
            (Kind::TenorSax, 14),
            (Kind::Trombone, 0),
            (Kind::OtherMic, 0),
        ] {
            let b = bottom_line(kind.clef());
            for n in pc::tune_in(kind, shift) {
                let (d, sharp) = spell(n.midi() + shift);
                assert!(!sharp, "{kind:?}");
                assert!(
                    d >= b - 3 && d <= b + 10,
                    "{kind:?} in {shift}: {d} on a staff from {b}"
                );
            }
        }
        // a trombone's C3 is the second space up on a bass staff
        assert_eq!(spell(48).0 - bottom_line(Clef::Bass), 3);
    }
}
