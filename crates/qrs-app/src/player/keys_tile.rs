//! The Keyboard tile (new in this fork): a piano keyboard that lights the keys the part asks for now. For a piano
//! written as two parts (a right hand and a left hand, `qrs_library::hands`), both hands show at once, each in its
//! own colour, whichever of the two is the part being played. Keys held on a MIDI keyboard light green when they
//! are asked for, and are marked when they are not. The rules (the keys' places, the range shown, right and wrong)
//! are `crate::keyboard`'s; here are a part's notes as keys, the other hand's loading, and the drawing.

use eframe::egui;
use egui::{Align2, Color32, Rect, Stroke, Ui, pos2, vec2};
use qrs_formats::Arrangement;
use qrs_library::hands::{self, Hand};
use qrs_ui::raster::mix;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;

use super::PlayerView;
use crate::keyboard::{self, ChartNote, Layout, Light};
use crate::state::AppState;

/// The right hand's colour, and the left hand's.
pub const RIGHT: Color32 = Color32::from_rgb(232, 88, 88);
pub const LEFT: Color32 = Color32::from_rgb(78, 146, 246);

/// The notes the tile lights, for the part they were made for.
#[derive(Default)]
pub struct HandNotes {
    /// The part (and how much of it is shown) these were made for.
    made_for: Option<(String, u64)>,
    pub right: Vec<ChartNote>,
    pub left: Vec<ChartNote>,
    /// The part is one hand of a piano, and the other hand was found: both show, each in its colour.
    pub paired: bool,
}

/// A part's notes as keys, in time order: every note and every chord's notes, at the pitch its string and fret
/// sound. A chord's note lasts as long as the chord when it says nothing itself.
pub fn notes_of(arr: &Arrangement) -> Vec<ChartNote> {
    let opens = arr.open_string_midi();
    let key = |string: i32, fret: i32| -> Option<u8> {
        let open = *opens.get(usize::try_from(string).ok()?)?;
        u8::try_from(open + fret).ok().filter(|n| *n <= 127)
    };
    let mut out: Vec<ChartNote> = Vec::with_capacity(arr.notes.len());
    for n in &arr.notes {
        if let Some(note) = key(n.string, n.fret) {
            out.push(ChartNote {
                t: n.time,
                len: n.sustain,
                note,
            });
        }
    }
    for c in &arr.chords {
        for n in &c.notes {
            if let Some(note) = key(n.string, n.fret) {
                out.push(ChartNote {
                    t: n.time,
                    len: n.sustain.max(c.sustain),
                    note,
                });
            }
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.note.cmp(&b.note)));
    out
}

/// The lowest and highest key of both hands, when there is any.
pub fn range_of(right: &[ChartNote], left: &[ChartNote]) -> Option<(u8, u8)> {
    let all = || right.iter().chain(left).map(|n| n.note);
    Some((all().min()?, all().max()?))
}

/// For the part `key` among a song's parts (key, name): which hand it is, and where the other hand's part is in
/// the list. None when it is not one hand of a piano written as two parts.
pub fn other_hand(parts: &[(String, String)], key: &str) -> Option<(Hand, usize)> {
    let at = parts.iter().position(|(k, _)| k == key)?;
    hands::pairs(parts).into_iter().find_map(|p| {
        if p.right == at {
            Some((Hand::Right, p.left))
        } else if p.left == at {
            Some((Hand::Left, p.right))
        } else {
            None
        }
    })
}

/// One key of the player's part switch.
#[derive(Clone, Debug, PartialEq)]
pub struct PartKey {
    pub label: String,
    /// The part a click goes to.
    pub to: String,
    /// It is (or holds) the part being played.
    pub on: bool,
}

/// The part switch's keys for a song's parts (`parts`: key and label, in the song's order; `current`: the part
/// played). A piano's two hands are one key, where the first of them stood: it says which hand is the one played
/// and scored, and a click on it goes to the other hand (to the right hand, from another part).
pub fn part_keys(parts: &[(String, String)], current: &str) -> Vec<PartKey> {
    let pairs = hands::pairs(parts);
    let mut done = vec![false; pairs.len()];
    let mut out = Vec::new();
    for (i, (key, label)) in parts.iter().enumerate() {
        match pairs.iter().position(|p| p.right == i || p.left == i) {
            None => out.push(PartKey {
                label: label.clone(),
                to: key.clone(),
                on: key == current,
            }),
            Some(n) if !done[n] => {
                done[n] = true;
                let (right, left) = (&parts[pairs[n].right].0, &parts[pairs[n].left].0);
                let (label, to, on) = if current == right {
                    (format!("{} \u{b7} right hand", pairs[n].name), left, true)
                } else if current == left {
                    (format!("{} \u{b7} left hand", pairs[n].name), right, true)
                } else {
                    (pairs[n].name.clone(), right, false)
                };
                out.push(PartKey {
                    label,
                    to: to.clone(),
                    on,
                });
            }
            Some(_) => {}
        }
    }
    out
}

/// A key's fill and whether it carries the wrong-key mark, from what it shows. `plain`: an unlit key's colour.
/// `paired`: the two hands have their colours (else the part's notes are in the accent).
pub fn key_look(light: Option<Light>, plain: Color32, paired: bool) -> (Color32, bool) {
    let th = t();
    match light {
        None => (plain, false),
        Some(Light::ToPlay(Hand::Right)) if paired => (RIGHT, false),
        Some(Light::ToPlay(Hand::Left)) if paired => (LEFT, false),
        Some(Light::ToPlay(_)) => (th.accent, false),
        Some(Light::Right(_)) => (th.hit, false),
        Some(Light::Wrong) => (mix(plain, th.caption, 0.55), true),
    }
}

impl PlayerView {
    /// A piano's two hands, made again when the part (or how much of it is shown) changes: the notes for the
    /// Keyboard tile, and the other hand's chart for the grand staff. The other hand is read from the song's
    /// package here: a small file, read once per part.
    pub(super) fn hands_sync(&mut self, st: &AppState) {
        let want = (self.part_key.clone(), self.mastery.to_bits());
        if self.keys.made_for.as_ref() == Some(&want) {
            return;
        }
        self.other_hand = None;
        let own = notes_of(&self.chart.arr);
        let parts: Vec<(String, String)> = self
            .entry
            .arrangements
            .iter()
            .map(|a| (a.key.clone(), a.name.clone()))
            .collect();
        let other = other_hand(&parts, &self.part_key).and_then(|(hand, at)| {
            let sk = (!self.entry.song_key.is_empty()).then_some(self.entry.song_key.as_str());
            qrs_formats::Package::open(&self.entry.path, &st.keys, sk)
                .and_then(|mut p| p.load(Some(&parts[at].0), self.mastery))
                .ok()
                .map(|arr| (hand, notes_of(&arr), arr))
        });
        // the other hand as a chart of its own, for the grand staff: both written where they sound
        let other = other.map(|(hand, notes, arr)| {
            let mut chart = super::Chart::new(arr, self.transport.duration(), &self.nota);
            if self.song_key.is_some() {
                chart.key = self.song_key;
            }
            chart.at_pitch = true;
            self.chart.at_pitch = true;
            // (this part is the right hand: the other is the lower staff)
            self.other_hand = Some((chart, hand == Hand::Left));
            (hand, notes)
        });
        self.keys = match other {
            Some((Hand::Right, left)) => HandNotes {
                made_for: Some(want),
                right: own,
                left,
                paired: true,
            },
            Some((Hand::Left, right)) => HandNotes {
                made_for: Some(want),
                right,
                left: own,
                paired: true,
            },
            // (not a piano's hand, or the other hand won't load: this part's own notes, in one colour)
            None => HandNotes {
                made_for: Some(want),
                right: own,
                left: Vec::new(),
                paired: false,
            },
        };
    }

    /// The Keyboard tile. Returns its bottom.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_keys_tile(
        &mut self,
        ui: &Ui,
        st: &mut AppState,
        x: f32,
        y: f32,
        w: f32,
        now: f64,
        lifting: bool,
    ) -> f32 {
        self.hands_sync(st);
        let p = ui.painter().clone();
        let th = t();
        let (pad_x, pad_y) = (px(16.0), px(12.0));
        let tw = w - 2.0 * pad_x;
        // (the keyboard's own range when the setup learned it: OpenSpec `add-instrument-setups` 4.3)
        let (lo, hi) = keyboard::fit(
            range_of(&self.keys.right, &self.keys.left),
            crate::played::saved_range(&st.config),
            tw / px(1.0),
        );
        let lay = Layout::new(lo, hi, tw);
        // (keys about four and a half times as long as wide, within what a tile can spare)
        let kh = (lay.white_w * 4.5).clamp(px(46.0), px(92.0));
        let head = px(12.0 + 8.0);
        let labels = lay.white_w >= px(13.0);
        let card = Rect::from_min_size(
            pos2(x, y),
            vec2(w, pad_y + head + kh + if labels { px(16.0) } else { 0.0 } + pad_y),
        );
        self.tile_card(&p, card, lifting);
        let title = text::caps(
            &p,
            "KEYBOARD",
            pos2(card.min.x + pad_x, card.min.y + pad_y),
            12.0,
            th.caption,
            Align2::LEFT_TOP,
            None,
        );
        if self.keys.paired {
            // which colour is which hand
            let mut rx = card.max.x - pad_x;
            for (label, col) in [("right hand", RIGHT), ("left hand", LEFT)] {
                let r = text::draw(
                    &p,
                    label,
                    pos2(rx, title.center().y),
                    Align2::RIGHT_CENTER,
                    Style::new(11.0, 600, th.caption),
                    None,
                );
                p.circle_filled(pos2(r.min.x - px(8.0), r.center().y), px(4.0), col);
                rx = r.min.x - px(8.0) - px(4.0) - px(14.0);
            }
        }
        let right = keyboard::sounding(&self.keys.right, now);
        let left = keyboard::sounding(&self.keys.left, now);
        let held = if self.keys_shot {
            // (screenshots: the right hand's keys held, and one key beside them that isn't asked for)
            let mut held = right.clone();
            held.extend(right.last().map(|n| n + 1));
            held
        } else {
            st.midi_router.held()
        };
        let lights = keyboard::lights(&right, &left, &held);
        let light_of = |note: u8| lights.iter().find(|(n, _)| *n == note).map(|(_, l)| *l);
        let (kx, ky) = (card.min.x + pad_x, card.min.y + pad_y + head);
        let bed = Rect::from_min_size(pos2(kx, ky), vec2(tw, kh));
        p.rect_filled(bed.expand(px(2.0)), px(4.0), th.key_black);
        for k in &lay.keys {
            let plain = if k.black { th.key_black } else { th.key_white };
            let (fill, wrong) = key_look(light_of(k.note), plain, self.keys.paired);
            let gap = if k.black { 0.0 } else { px(1.0) };
            let r = Rect::from_min_size(
                pos2(kx + k.x + gap / 2.0, ky),
                vec2((k.w - gap).max(1.0), kh * k.h),
            );
            let round = egui::CornerRadius {
                nw: 0,
                ne: 0,
                sw: 2,
                se: 2,
            };
            p.rect_filled(r, round, fill);
            if k.black && fill == plain {
                // (a black key's edge, so it reads over a lit white key)
                p.rect_stroke(
                    r,
                    round,
                    Stroke::new(px(1.0), th.key_black),
                    egui::StrokeKind::Inside,
                );
            }
            if wrong {
                // pressed and not asked for: a cross near the key's end
                let c = pos2(r.center().x, r.max.y - px(9.0));
                let d = (r.width() * 0.28).min(px(4.0));
                let s = Stroke::new(px(1.6), th.miss);
                p.line_segment([pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)], s);
                p.line_segment([pos2(c.x - d, c.y + d), pos2(c.x + d, c.y - d)], s);
            }
            if labels && !k.black && k.note % 12 == 0 {
                text::draw(
                    &p,
                    &format!("C{}", k.note as i32 / 12 - 1),
                    pos2(r.center().x, ky + kh + px(4.0)),
                    Align2::CENTER_TOP,
                    Style::new(10.0, 600, th.caption),
                    None,
                );
            }
        }
        // (the keys move with the song and with the hands)
        ui.ctx().request_repaint();
        card.max.y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::model::{Chord, Note};

    fn note(time: f64, string: i32, fret: i32, sustain: f64) -> Note {
        Note {
            time,
            string,
            fret,
            sustain,
            techniques: Default::default(),
            slide_to: -1,
            slide_unpitch_to: -1,
            bend: 0.0,
            bend_curve: Vec::new(),
        }
    }

    fn chord(time: f64, sustain: f64, notes: Vec<Note>) -> Chord {
        Chord {
            time,
            chord_id: 0,
            name: String::new(),
            notes,
            techniques: Default::default(),
            sustain,
            frets: Vec::new(),
            fingers: Vec::new(),
            high_density: false,
        }
    }

    #[test]
    fn a_parts_notes_are_keys_at_the_pitch_they_sound() {
        // a guitar in standard tuning: the low E string open is E2 (40), its 5th string's 3rd fret is C3 (48)
        let arr = Arrangement {
            notes: vec![note(2.0, 1, 3, 0.5), note(1.0, 0, 0, 0.0)],
            chords: vec![chord(3.0, 1.5, vec![note(3.0, 0, 3, 0.0), note(3.0, 1, 2, 2.0)])],
            ..Default::default()
        };
        let keys = notes_of(&arr);
        let got: Vec<(f64, u8, f64)> = keys.iter().map(|k| (k.t, k.note, k.len)).collect();
        // in time order; a chord's note lasts as long as the chord unless it says more itself
        assert_eq!(
            got,
            vec![(1.0, 40, 0.0), (2.0, 48, 0.5), (3.0, 43, 1.5), (3.0, 47, 2.0)]
        );
        // a note with no string (a broken chart) is left out, not guessed
        let odd = Arrangement {
            notes: vec![note(1.0, -1, 0, 0.0)],
            ..Default::default()
        };
        assert!(notes_of(&odd).is_empty());
    }

    #[test]
    fn the_range_covers_both_hands() {
        let k = |note| ChartNote {
            t: 0.0,
            len: 1.0,
            note,
        };
        assert_eq!(range_of(&[k(60), k(72)], &[k(36), k(48)]), Some((36, 72)));
        assert_eq!(range_of(&[k(60)], &[]), Some((60, 60)));
        assert_eq!(range_of(&[], &[]), None);
    }

    #[test]
    fn a_piano_hand_finds_the_other_hand() {
        let parts = |names: &[(&str, &str)]| -> Vec<(String, String)> {
            names
                .iter()
                .map(|(k, n)| (k.to_string(), n.to_string()))
                .collect()
        };
        let song = parts(&[
            ("lead", "Lead"),
            ("piano_rh", "Piano RH"),
            ("piano_lh", "Piano LH"),
        ]);
        assert_eq!(other_hand(&song, "piano_rh"), Some((Hand::Right, 2)));
        assert_eq!(other_hand(&song, "piano_lh"), Some((Hand::Left, 1)));
        // a part that is no hand, a part that isn't there, a hand with no partner
        assert_eq!(other_hand(&song, "lead"), None);
        assert_eq!(other_hand(&song, "bass"), None);
        assert_eq!(other_hand(&parts(&[("piano_rh", "Piano RH")]), "piano_rh"), None);
    }

    #[test]
    fn a_pianos_two_hands_are_one_key_of_the_part_switch() {
        let parts = |names: &[(&str, &str)]| -> Vec<(String, String)> {
            names
                .iter()
                .map(|(k, n)| (k.to_string(), n.to_string()))
                .collect()
        };
        let song = parts(&[
            ("lead", "Lead"),
            ("pianorh", "Piano RH"),
            ("pianolh", "Piano LH"),
            ("bass", "Bass"),
        ]);
        let show = |current: &str| -> Vec<(String, String, bool)> {
            part_keys(&song, current)
                .into_iter()
                .map(|k| (k.label, k.to, k.on))
                .collect()
        };
        let k = |l: &str, to: &str, on: bool| (l.to_string(), to.to_string(), on);
        // on another part: one "Piano" key, where the first hand stood, that goes to the right hand
        assert_eq!(
            show("lead"),
            vec![
                k("Lead", "lead", true),
                k("Piano", "pianorh", false),
                k("Bass", "bass", false)
            ]
        );
        // on a hand: the key says which, and a click goes to the other hand
        assert_eq!(show("pianorh")[1], k("Piano \u{b7} right hand", "pianolh", true));
        assert_eq!(show("pianolh")[1], k("Piano \u{b7} left hand", "pianorh", true));
        // a song with no pair: every part its own key, as before
        let plain = parts(&[("lead", "Lead"), ("pianorh", "Piano RH")]);
        let keys = part_keys(&plain, "lead");
        assert_eq!(keys.len(), 2);
        assert_eq!(
            (keys[1].label.as_str(), keys[1].to.as_str()),
            ("Piano RH", "pianorh")
        );
    }

    #[test]
    fn each_hand_has_its_colour_and_a_right_key_is_green() {
        let th = t();
        let white = th.key_white;
        assert_eq!(key_look(None, white, true), (white, false));
        assert_eq!(
            key_look(Some(Light::ToPlay(Hand::Right)), white, true),
            (RIGHT, false)
        );
        assert_eq!(
            key_look(Some(Light::ToPlay(Hand::Left)), white, true),
            (LEFT, false)
        );
        // pressed and asked for: green, whichever hand
        assert_eq!(key_look(Some(Light::Right(Hand::Left)), white, true).0, th.hit);
        // pressed and not asked for: marked, and not in a hand's colour
        let (fill, marked) = key_look(Some(Light::Wrong), white, true);
        assert!(marked && fill != RIGHT && fill != LEFT && fill != th.hit);
        // a part that is not a piano's hand: its notes in the accent, not a hand's colour
        assert_eq!(
            key_look(Some(Light::ToPlay(Hand::Right)), white, false),
            (th.accent, false)
        );
    }
}
