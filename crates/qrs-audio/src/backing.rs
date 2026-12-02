//! A played backing for a chord chart (new in this fork, plan item 16): piano, bass and drums made from a chart's
//! bars, as notes, then played with a General MIDI sound set (`crate::gm`) into three stems.
//!
//! The patterns are simple and plain on purpose: a practice backing, not a performance. Per style family:
//!
//! - **swing**: a walking bass (the root on 1, chord tones, a half step into the next chord on 4), rootless piano
//!   chords on 2 and the "and" of 3 or 4, the ride's swing pattern with the hi-hat on 2 and 4;
//! - **ballad**: the bass on 1 and 3, the piano held, brushes;
//! - **bossa nova** and Latin: the bossa bass (root, fifth before 3), the piano's syncopated chords, a cross-stick
//!   rhythm over eighth notes on the hi-hat;
//! - **waltz**: the bass on 1, the piano on 2 and 3, the ride in three;
//! - **even eighths** (rock, pop, funk, country): the bass on 1 and 3 with an eighth before, the piano on 1 and 3, kick
//!   and snare with eighths on the hi-hat.
//!
//! Every note is placed on the bars' own times, so the backing follows a chart's clock, or a recording's beats.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use qrs_formats::ireal::{Chord, ChordPart, PartBar, note_number};
use rustysynth::{Synthesizer, SynthesizerSettings};

use crate::gm::SoundSet;

/// A note to play: when it starts and stops (seconds on the song's clock), its key and how hard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub start: f64,
    pub end: f64,
    pub key: u8,
    pub vel: u8,
}

/// The backing's style families.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Swing,
    Ballad,
    Bossa,
    Waltz,
    Even,
}

impl Family {
    /// The family of an iReal Pro style ("Medium Swing", "Bossa Nova", "Ballad", "Waltz", "Rock Pop"...), and the
    /// chart's meter (a chart in 3/4 swings as a waltz).
    pub fn of(style: &str, beats: u8) -> Family {
        let s = style.to_lowercase();
        let has = |w: &[&str]| w.iter().any(|x| s.contains(x));
        if has(&[
            "bossa", "latin", "samba", "afro", "cuban", "mambo", "cha", "rhumba", "rumba", "salsa", "bolero",
            "baiao", "choro", "partido",
        ]) {
            Family::Bossa
        } else if has(&["ballad"]) {
            Family::Ballad
        } else if has(&["waltz"]) || beats == 3 {
            Family::Waltz
        } else if has(&[
            "even", "rock", "pop", "funk", "country", "folk", "soul", "r&b", "gospel", "reggae", "disco",
            "blues",
        ]) && !has(&["swing", "shuffle"])
        {
            Family::Even
        } else {
            Family::Swing
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Family::Swing => "swing",
            Family::Ballad => "ballad",
            Family::Bossa => "bossa nova",
            Family::Waltz => "waltz",
            Family::Even => "even eighths",
        }
    }
}

/// A chord's notes as half steps over its root (the root included), read from iReal's way of writing its quality.
pub fn chord_tones(c: &Chord) -> Vec<i32> {
    let q = c.quality.as_str();
    let has = |s: &str| q.contains(s);
    let minor = q.starts_with('-') || q.starts_with("min") || q.starts_with('h') || q.starts_with('o');
    let sus = has("sus");
    let third = if sus {
        5
    } else if q.starts_with('2') {
        2
    } else if minor {
        3
    } else {
        4
    };
    let fifth = if q.starts_with('h') || q.starts_with('o') || has("b5") {
        6
    } else if q.starts_with('+') || has("#5") {
        8
    } else {
        7
    };
    let major7 = has("^") || has("maj");
    let dim7 = q.starts_with("o7") || q == "o";
    let ext_digits = has("7") || has("9") || has("11") || has("13");
    let seventh = if dim7 {
        Some(9)
    } else if major7 {
        Some(11)
    } else if ext_digits || q.starts_with('h') {
        Some(10)
    } else if has("6") {
        Some(9)
    } else {
        None
    };
    let mut t = vec![0, third, fifth];
    if let Some(s) = seventh {
        t.push(s);
    }
    // the colours: 9ths, 11ths, 13ths and their alterations
    if has("b9") {
        t.push(13);
    } else if has("#9") {
        t.push(15);
    } else if has("9") || has("13") && !minor {
        t.push(14);
    }
    if has("#11") {
        t.push(18);
    } else if has("11") && (minor || sus) {
        t.push(17);
    }
    if has("b13") || has("b6") && !has("-b6") {
        t.push(20);
    } else if has("13") {
        t.push(21);
    }
    if has("alt") {
        t.retain(|x| *x != 7);
        t.extend([13, 15, 20]);
    }
    t.sort_unstable();
    t.dedup();
    t
}

/// The pitch class of a chord's bass note: its own (C/E: E), else its root.
fn bass_pc(c: &Chord) -> i32 {
    c.bass
        .as_deref()
        .or(Some(c.root.as_str()))
        .and_then(note_number)
        .unwrap_or(0)
}

fn root_pc(c: &Chord) -> i32 {
    note_number(&c.root).unwrap_or(0)
}

/// The note of pitch class `pc` nearest `near`, within [lo, hi].
fn nearest(pc: i32, near: i32, lo: i32, hi: i32) -> i32 {
    let mut best = lo + (pc - lo).rem_euclid(12);
    let mut k = best;
    while k <= hi {
        if (k - near).abs() < (best - near).abs() {
            best = k;
        }
        k += 12;
    }
    best.clamp(lo, hi)
}

/// A few rootless voicings of a chord in the piano's middle register, and the one nearest `prev` (so the chords
/// move smoothly). Three or four notes from E3 to D5.
fn voicing(c: &Chord, prev: &[i32]) -> Vec<i32> {
    let root = root_pc(c);
    let tones = chord_tones(c);
    // the guide tones first (3rd and 7th or 6th), then a colour, then the 5th
    let third = *tones.iter().find(|t| matches!(t, 2..=5)).unwrap_or(&4);
    let seventh = tones.iter().find(|t| matches!(t, 9..=11)).copied();
    let colour = tones.iter().find(|t| **t >= 13).copied();
    let fifth = *tones.iter().find(|t| matches!(t, 6..=8)).unwrap_or(&7);
    let mut pcs: Vec<i32> = vec![third, seventh.unwrap_or(fifth)];
    pcs.push(colour.unwrap_or(if seventh.is_some() { fifth } else { 0 }));
    let pcs: Vec<i32> = pcs.iter().map(|x| (root + x).rem_euclid(12)).collect();
    let centre = if prev.is_empty() {
        60.0
    } else {
        prev.iter().sum::<i32>() as f64 / prev.len() as f64
    };
    let mut best: Option<(f64, Vec<i32>)> = None;
    // each of the notes at the bottom, the others stacked above it, the whole from E3 (52)
    for start in 0..pcs.len() {
        for base in [52, 64] {
            let mut v = Vec::new();
            let mut last = base - 1;
            for k in 0..pcs.len() {
                let pc = pcs[(start + k) % pcs.len()];
                let mut n = last + 1 + (pc - (last + 1)).rem_euclid(12);
                if v.is_empty() {
                    n = base + (pc - base).rem_euclid(12);
                }
                v.push(n);
                last = n;
            }
            if v.iter().any(|n| *n > 76 || *n < 50) {
                continue;
            }
            let mean = v.iter().sum::<i32>() as f64 / v.len() as f64;
            let cost = (mean - centre).abs() + if v[0] < 52 { 3.0 } else { 0.0 };
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, v));
            }
        }
    }
    best.map(|b| b.1)
        .unwrap_or_else(|| pcs.iter().map(|pc| 60 + pc).collect())
}

/// The chord playing at each beat of a bar (the bar's own, else the last one before it), and where each beat is.
fn beats_of(bars: &[PartBar], i: usize, end_of_song: f64) -> Vec<(f64, f64, Option<Chord>)> {
    let b = &bars[i];
    let next = bars.get(i + 1).map(|n| n.time).unwrap_or(end_of_song);
    let n = b.beats.max(1) as usize;
    let len = (next - b.time) / n as f64;
    let before = bars[..i]
        .iter()
        .rev()
        .flat_map(|x| x.chords.last())
        .map(|(_, c)| c.clone())
        .next();
    (0..n)
        .map(|k| {
            let t = b.time + k as f64 * len;
            let c = b
                .chords
                .iter()
                .take_while(|(ct, _)| *ct <= t + 1e-6)
                .last()
                .map(|(_, c)| c.clone())
                .or_else(|| before.clone())
                .filter(|c| !c.is_no_chord());
            (t, len, c)
        })
        .collect()
}

/// A tiny repeatable random number from a bar and a beat, for variation that is the same each time.
fn dice(bar: usize, k: usize) -> u32 {
    let mut x = (bar as u32).wrapping_mul(2654435761) ^ (k as u32).wrapping_mul(40503) ^ 0x9e37;
    x ^= x >> 13;
    x = x.wrapping_mul(0x5bd1e995);
    x ^ (x >> 15)
}

/// The three parts' notes: (piano, bass, drums). `end` is when the last bar ends.
pub fn parts(part: &ChordPart, family: Family) -> (Vec<Hit>, Vec<Hit>, Vec<Hit>) {
    let bars = &part.bars;
    let mut piano = Vec::new();
    let mut bass = Vec::new();
    let mut drums = Vec::new();
    if bars.is_empty() {
        return (piano, bass, drums);
    }
    let end = part.duration() - 2.0;
    let mut voice: Vec<i32> = Vec::new();
    let mut last_bass = 40;
    // (over a recording: no count-in and no ending of its own; the recording has them)
    let on_recording = part.on.is_some();
    // the count-in: the hi-hat (pedal) on each beat of the bar before the first
    let b0 = &bars[0];
    let bl = (bars.get(1).map(|b| b.time).unwrap_or(end) - b0.time) / b0.beats.max(1) as f64;
    for k in 0..b0.beats {
        let t = b0.time - (b0.beats - k) as f64 * bl;
        if t >= 0.0 && !on_recording {
            drums.push(Hit {
                start: t,
                end: t + 0.1,
                key: 37,
                vel: 70,
            });
        }
    }
    let swing8 = |t: f64, len: f64| t + len * 2.0 / 3.0;
    let straight8 = |t: f64, len: f64| t + len / 2.0;
    for i in 0..bars.len() {
        let beats = beats_of(bars, i, end);
        let n = beats.len();
        // the chord after each beat (for the walking bass's approach note)
        let next_chord = |k: usize| -> Option<Chord> {
            if k + 1 < n {
                beats[k + 1].2.clone()
            } else if i + 1 < bars.len() {
                beats_of(bars, i + 1, end).first().and_then(|x| x.2.clone())
            } else {
                None
            }
        };
        for (k, (t, len, chord)) in beats.iter().enumerate() {
            let (t, len) = (*t, *len);
            // -- drums
            match family {
                Family::Swing | Family::Waltz => {
                    drums.push(Hit {
                        start: t,
                        end: t + len,
                        key: 51,
                        vel: if k == 0 { 82 } else { 74 },
                    });
                    // the skip note: the "and" of 2 and 4 (of 2 in a waltz)
                    if (family == Family::Swing && k % 2 == 1) || (family == Family::Waltz && k == 1) {
                        drums.push(Hit {
                            start: swing8(t, len),
                            end: swing8(t, len) + len / 3.0,
                            key: 51,
                            vel: 62,
                        });
                    }
                    if (family == Family::Swing && k % 2 == 1) || (family == Family::Waltz && k > 0) {
                        drums.push(Hit {
                            start: t,
                            end: t + 0.1,
                            key: 44,
                            vel: 70,
                        });
                    }
                    if k == 0 && dice(i, 9) % 4 == 0 {
                        drums.push(Hit {
                            start: t,
                            end: t + 0.1,
                            key: 36,
                            vel: 50,
                        });
                    }
                }
                Family::Ballad => {
                    // brushes: a soft snare on each beat, the hat on 2 and 4
                    drums.push(Hit {
                        start: t,
                        end: t + len,
                        key: 38,
                        vel: if k % 2 == 1 { 52 } else { 38 },
                    });
                    if k % 2 == 1 {
                        drums.push(Hit {
                            start: t,
                            end: t + 0.1,
                            key: 44,
                            vel: 55,
                        });
                    }
                }
                Family::Bossa => {
                    for e in 0..2 {
                        let tt = t + e as f64 * len / 2.0;
                        drums.push(Hit {
                            start: tt,
                            end: tt + len / 2.0,
                            key: 42,
                            vel: if e == 0 { 64 } else { 50 },
                        });
                    }
                    // kick on 1 and 3 with the eighth before them
                    if k % 2 == 0 {
                        drums.push(Hit {
                            start: t,
                            end: t + 0.1,
                            key: 36,
                            vel: 70,
                        });
                    } else {
                        drums.push(Hit {
                            start: straight8(t, len),
                            end: straight8(t, len) + 0.1,
                            key: 36,
                            vel: 55,
                        });
                    }
                    // cross-stick: 1, 2.5, 4 in a bar of two; 2, 3.5 in the next
                    let stick: &[f64] = if i % 2 == 0 { &[0.0, 1.5, 3.0] } else { &[1.0, 2.5] };
                    for s in stick
                        .iter()
                        .filter(|s| (**s - k as f64) >= 0.0 && (**s - k as f64) < 1.0)
                    {
                        let tt = t + (s - k as f64) * len;
                        drums.push(Hit {
                            start: tt,
                            end: tt + 0.1,
                            key: 37,
                            vel: 72,
                        });
                    }
                }
                Family::Even => {
                    for e in 0..2 {
                        let tt = t + e as f64 * len / 2.0;
                        drums.push(Hit {
                            start: tt,
                            end: tt + len / 2.0,
                            key: 42,
                            vel: if e == 0 { 70 } else { 52 },
                        });
                    }
                    let key = if k % 2 == 0 { 36 } else { 38 };
                    drums.push(Hit {
                        start: t,
                        end: t + 0.1,
                        key,
                        vel: 80,
                    });
                }
            }
            let Some(c) = chord else { continue };
            let changed = k == 0 || beats[k - 1].2.as_ref() != Some(c);
            // -- bass
            let root = bass_pc(c);
            let tones = chord_tones(c);
            let pc_of = |x: i32| (root_pc(c) + x).rem_euclid(12);
            let bass_note = |pc: i32, near: i32| nearest(pc, near, 28, 52);
            match family {
                Family::Swing => {
                    let pc = if changed || k == 0 {
                        root
                    } else if k + 1 < n || next_chord(k).as_ref() == Some(c) {
                        // a chord tone or a step of it
                        let pick = [
                            tones.get(1).copied().unwrap_or(4),
                            7,
                            tones.get(3).copied().unwrap_or(10),
                            2,
                        ];
                        pc_of(pick[dice(i, k) as usize % pick.len()])
                    } else {
                        root
                    };
                    let mut note = bass_note(pc, last_bass);
                    // the last beat before a new chord: a half step into its root
                    if let Some(nc) = next_chord(k).filter(|nc| nc != c) {
                        let target = nearest(bass_pc(&nc), note, 28, 52);
                        if !changed || n == 1 {
                            note = if dice(i, k + 3) % 2 == 0 {
                                target - 1
                            } else {
                                target + 1
                            };
                        }
                    }
                    bass.push(Hit {
                        start: t,
                        end: t + len * 0.92,
                        key: note.clamp(28, 55) as u8,
                        vel: 92,
                    });
                    last_bass = note;
                }
                Family::Ballad | Family::Waltz => {
                    if k == 0 || changed || (family == Family::Ballad && k == 2) {
                        let pc = if changed || k == 0 { root } else { pc_of(7) };
                        let note = bass_note(pc, last_bass);
                        let hold = if family == Family::Ballad { 2.0 } else { 1.0 };
                        bass.push(Hit {
                            start: t,
                            end: t + len * hold * 0.95,
                            key: note as u8,
                            vel: 84,
                        });
                        last_bass = note;
                    } else if family == Family::Waltz {
                        let note = bass_note(pc_of(7), last_bass);
                        bass.push(Hit {
                            start: t,
                            end: t + len * 0.9,
                            key: note as u8,
                            vel: 70,
                        });
                    }
                }
                Family::Bossa => {
                    // root on 1 (dotted quarter), fifth on the "and" of 2 tied over 3, the root again on the "and" of 4
                    if k % 2 == 0 {
                        let pc = if k == 0 || changed { root } else { pc_of(7) };
                        let note = bass_note(pc, last_bass);
                        bass.push(Hit {
                            start: t,
                            end: t + len * 1.45,
                            key: note as u8,
                            vel: 88,
                        });
                        last_bass = note;
                    } else {
                        let tt = straight8(t, len);
                        let note = bass_note(pc_of(7), last_bass);
                        bass.push(Hit {
                            start: tt,
                            end: tt + len * 1.45,
                            key: note as u8,
                            vel: 80,
                        });
                    }
                }
                Family::Even => {
                    if k % 2 == 0 || changed {
                        let note = bass_note(root, last_bass);
                        bass.push(Hit {
                            start: t,
                            end: t + len * 0.9,
                            key: note as u8,
                            vel: 90,
                        });
                        let tt = straight8(t, len) + len;
                        if k + 1 < n {
                            bass.push(Hit {
                                start: tt,
                                end: tt + len * 0.45,
                                key: note as u8,
                                vel: 70,
                            });
                        }
                        last_bass = note;
                    }
                }
            }
            // -- piano
            let v = voicing(c, &voice);
            let mut hit = |start: f64, dur: f64, vel: u8| {
                for &key in &v {
                    piano.push(Hit {
                        start,
                        end: start + dur,
                        key: key as u8,
                        vel,
                    });
                }
            };
            match family {
                Family::Swing => {
                    // on 2, and on the "and" of 3 or of 4 (each bar its own), and when the chord changes on 3
                    if k == 1 || (changed && k == 2) {
                        hit(t, len * 0.6, 70);
                    }
                    let push = if dice(i, 7) % 2 == 0 { 2 } else { 3 };
                    if k == push {
                        hit(swing8(t, len), len * 0.5, 64);
                    }
                }
                Family::Ballad => {
                    if k == 0 || changed {
                        let held = beats[k..]
                            .iter()
                            .take_while(|x| x.2.as_ref() == Some(c))
                            .count()
                            .max(1);
                        hit(t, len * held as f64 * 0.98, 58);
                    }
                }
                Family::Waltz => {
                    if k >= 1 {
                        hit(t, len * 0.7, 62);
                    }
                }
                Family::Bossa => {
                    let at: &[f64] = if i % 2 == 0 { &[0.0, 1.5, 3.0] } else { &[1.0, 2.5] };
                    for s in at
                        .iter()
                        .filter(|s| (**s - k as f64) >= 0.0 && (**s - k as f64) < 1.0)
                    {
                        hit(t + (s - k as f64) * len, len * 0.9, 62);
                    }
                }
                Family::Even => {
                    if k % 2 == 0 || changed {
                        hit(t, len * 1.8, 66);
                    }
                }
            }
            if changed || k == 0 {
                voice = v.clone();
            }
        }
    }
    // the end: the last chord held a bar, and the cymbal
    if !on_recording
        && let Some(last) = bars.last()
        && let Some((_, c)) = bars
            .iter()
            .rev()
            .flat_map(|b| b.chords.last())
            .next()
            .map(|x| (0, x.1.clone()))
    {
        let _ = last;
        let ring = 2.0;
        for &key in &voicing(&c, &voice) {
            piano.push(Hit {
                start: end,
                end: end + ring,
                key: key as u8,
                vel: 60,
            });
        }
        let note = nearest(bass_pc(&c), last_bass, 28, 52);
        bass.push(Hit {
            start: end,
            end: end + ring,
            key: note as u8,
            vel: 80,
        });
        drums.push(Hit {
            start: end,
            end: end + ring,
            key: 49,
            vel: 60,
        });
        drums.push(Hit {
            start: end,
            end: end + 0.1,
            key: 36,
            vel: 80,
        });
    }
    let order = |v: &mut Vec<Hit>| v.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.key.cmp(&b.key)));
    order(&mut piano);
    order(&mut bass);
    order(&mut drums);
    (piano, bass, drums)
}

/// The General MIDI sounds the backing plays with: (piano, bass, drum kit). The drum kit is a GS kit number (a
/// ballad gets the brushes, 40).
pub fn sounds(family: Family) -> (u8, u8, u8) {
    match family {
        Family::Ballad => (0, 32, 40),
        Family::Even => (0, 33, 0),
        _ => (0, 32, 0),
    }
}

/// Play `hits` with `program` (on the drum channel when `drums`: `program` is then the kit) into interleaved stereo
/// at `rate`, `frames` long. None if cancelled.
#[allow(clippy::too_many_arguments)]
pub fn render(
    hits: &[Hit],
    program: u8,
    drums: bool,
    set: &SoundSet,
    rate: u32,
    frames: usize,
    cancel: &AtomicBool,
    progress: Option<&AtomicU32>,
) -> Option<Vec<f32>> {
    let settings = SynthesizerSettings::new(rate as i32);
    let mut synth = Synthesizer::new(set.font(), &settings).ok()?;
    let ch = if drums { 9 } else { 0 };
    synth.process_midi_message(ch, 0xC0, program as i32, 0);
    // the messages in time order: note-ons and note-offs
    let mut evs: Vec<(usize, bool, u8, u8)> = Vec::with_capacity(hits.len() * 2);
    let at = |t: f64| (t.max(0.0) * rate as f64).round() as usize;
    for h in hits {
        evs.push((at(h.start), true, h.key, h.vel));
        evs.push((at(h.end).max(at(h.start) + 1), false, h.key, 0));
    }
    // (at the same sample, a note's end before a new start of the same key)
    evs.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let block = synth.get_block_size().max(1);
    let (mut l, mut r) = (vec![0.0f32; block], vec![0.0f32; block]);
    let mut out = vec![0.0f32; frames * 2];
    let (mut pos, mut next) = (0usize, 0usize);
    while pos < frames {
        if (pos / block) % 2048 == 0 {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            if let Some(p) = progress {
                p.store(
                    (pos as u64 * 1000 / frames.max(1) as u64) as u32,
                    Ordering::Relaxed,
                );
            }
        }
        while let Some(&(f, on, key, vel)) = evs.get(next).filter(|e| e.0 <= pos) {
            let _ = f;
            if on {
                synth.note_on(ch, key as i32, vel as i32);
            } else {
                synth.note_off(ch, key as i32);
            }
            next += 1;
        }
        let n = block.min(frames - pos);
        synth.render(&mut l[..n], &mut r[..n]);
        for k in 0..n {
            out[2 * (pos + k)] = l[k];
            out[2 * (pos + k) + 1] = r[k];
        }
        pos += n;
    }
    Some(out)
}

/// The three stems, as 16-bit stereo at `rate`, each at a level that sits with the others: (piano, bass, drums).
///
/// `frames`: the stems' length (a recording's, for a chart laid on one); None: the chart's own.
pub fn stems(
    part: &ChordPart,
    set: &SoundSet,
    rate: u32,
    frames: Option<usize>,
    cancel: &AtomicBool,
) -> Option<[Vec<i16>; 3]> {
    let part = &part.sounding();
    let first_beats = part.bars.first().map_or(4, |b| b.beats);
    let family = Family::of(&part.chart.style, first_beats);
    let (piano, bass, drums) = parts(part, family);
    let (pp, bp, kit) = sounds(family);
    let frames = frames.unwrap_or_else(|| (part.duration() * rate as f64).ceil() as usize);
    // each played on a thread of its own
    let (a, b, c) = std::thread::scope(|s| {
        let a = s.spawn(|| render(&piano, pp, false, set, rate, frames, cancel, None));
        let b = s.spawn(|| render(&bass, bp, false, set, rate, frames, cancel, None));
        let c = s.spawn(|| render(&drums, kit, true, set, rate, frames, cancel, None));
        (
            a.join().ok().flatten(),
            b.join().ok().flatten(),
            c.join().ok().flatten(),
        )
    });
    let (a, b, c) = (a?, b?, c?);
    // levels: each to its RMS target over where it plays, its peak kept under full scale
    let level = |v: Vec<f32>, target_db: f32| -> Vec<i16> {
        let loud: Vec<f32> = v.iter().copied().filter(|x| x.abs() > 1e-4).collect();
        let rms = if loud.is_empty() {
            0.0
        } else {
            (loud.iter().map(|x| x * x).sum::<f32>() / loud.len() as f32).sqrt()
        };
        let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let want = 10f32.powf(target_db / 20.0);
        let gain = if rms > 0.0 {
            (want / rms).min(0.6 / peak.max(1e-6))
        } else {
            1.0
        };
        v.iter()
            .map(|x| ((x * gain).clamp(-1.0, 1.0) * 32767.0) as i16)
            .collect()
    };
    Some([level(a, -24.0), level(b, -22.0), level(c, -25.0)])
}

/// The three parts as a Standard MIDI File (format 1, 480 ticks a quarter note): a tempo track, then piano (channel
/// 1), bass (channel 2) and drums (channel 10). For opening the backing in another program.
pub fn to_midi(part: &ChordPart) -> Vec<u8> {
    let part = &part.sounding();
    let first_beats = part.bars.first().map_or(4, |b| b.beats);
    let family = Family::of(&part.chart.style, first_beats);
    let (piano, bass, drums) = parts(part, family);
    let (pp, bp, kit) = sounds(family);
    const TPQ: u32 = 480;
    let tick = |t: f64| (t * part.bpm / 60.0 * TPQ as f64).round().max(0.0) as u32;
    fn vlq(mut v: u32, out: &mut Vec<u8>) {
        let mut buf = vec![(v & 0x7f) as u8];
        v >>= 7;
        while v > 0 {
            buf.push(((v & 0x7f) as u8) | 0x80);
            v >>= 7;
        }
        out.extend(buf.iter().rev());
    }
    fn track(events: Vec<(u32, Vec<u8>)>) -> Vec<u8> {
        let mut body = Vec::new();
        let mut last = 0;
        for (t, msg) in events {
            vlq(t - last, &mut body);
            body.extend(msg);
            last = t;
        }
        vlq(0, &mut body);
        body.extend([0xff, 0x2f, 0x00]);
        let mut out = b"MTrk".to_vec();
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
        out
    }
    let us = (60_000_000.0 / part.bpm).round() as u32;
    let mut tempo = vec![(
        0,
        vec![0xff, 0x51, 0x03, (us >> 16) as u8, (us >> 8) as u8, us as u8],
    )];
    let name = part.chart.title_display();
    let mut meta = vec![0xff, 0x03];
    meta.push(name.len().min(127) as u8);
    meta.extend(name.as_bytes().iter().take(127));
    tempo.insert(0, (0, meta));
    let notes = |hits: &[Hit], ch: u8, program: u8| {
        let mut ev: Vec<(u32, Vec<u8>)> = vec![(0, vec![0xC0 | ch, program])];
        for h in hits {
            ev.push((tick(h.start), vec![0x90 | ch, h.key, h.vel]));
            ev.push((tick(h.end).max(tick(h.start) + 1), vec![0x80 | ch, h.key, 0]));
        }
        ev.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then((a.1[0] & 0xf0 == 0x90).cmp(&(b.1[0] & 0xf0 == 0x90)))
        });
        track(ev)
    };
    let mut out = b"MThd".to_vec();
    out.extend(6u32.to_be_bytes());
    out.extend(1u16.to_be_bytes());
    out.extend(4u16.to_be_bytes());
    out.extend((TPQ as u16).to_be_bytes());
    out.extend(track(tempo));
    out.extend(notes(&piano, 0, pp));
    out.extend(notes(&bass, 1, bp));
    out.extend(notes(&drums, 9, kit));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::ireal::Chart;

    fn chart(style: &str, prog: &str) -> ChordPart {
        let c = Chart {
            title: "Made Up".into(),
            composer: "Tester Ann".into(),
            style: style.into(),
            key: "C".into(),
            comp_style: String::new(),
            bpm: 0,
            repeats: 0,
            progression: prog.into(),
        };
        ChordPart::new(&c, 120.0, 1).unwrap()
    }

    /// A ii-V-I: Dm7 G7 Cmaj7 Cmaj7.
    const TWO_FIVE_ONE: &str = "[T44D-7 |G7 |C^7 |C^7 Z";
    const WALTZ: &str = "[T34D-7 |G7 |C^7 |C^7 Z";

    fn pcs(hits: &[Hit], from: f64, to: f64) -> Vec<i32> {
        let mut v: Vec<i32> = hits
            .iter()
            .filter(|h| h.start >= from - 1e-6 && h.start < to - 1e-6)
            .map(|h| h.key as i32 % 12)
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    #[test]
    fn chord_tones_come_from_the_quality() {
        let c = |q: &str| Chord {
            root: "C".into(),
            quality: q.into(),
            bass: None,
        };
        assert_eq!(chord_tones(&c("-7")), [0, 3, 7, 10]);
        assert_eq!(chord_tones(&c("^7")), [0, 4, 7, 11]);
        assert_eq!(chord_tones(&c("7")), [0, 4, 7, 10]);
        assert_eq!(chord_tones(&c("h7")), [0, 3, 6, 10]);
        assert_eq!(chord_tones(&c("o7")), [0, 3, 6, 9]);
        assert_eq!(chord_tones(&c("7b9")), [0, 4, 7, 10, 13]);
        assert_eq!(chord_tones(&c("7sus")), [0, 5, 7, 10]);
        assert_eq!(chord_tones(&c("6")), [0, 4, 7, 9]);
        assert_eq!(chord_tones(&c("-^7")), [0, 3, 7, 11]);
        assert_eq!(chord_tones(&c("")), [0, 4, 7]);
        assert_eq!(chord_tones(&c("7alt")), [0, 4, 10, 13, 15, 20]);
        assert_eq!(Family::of("Medium Swing", 4), Family::Swing);
        assert_eq!(Family::of("Bossa Nova", 4), Family::Bossa);
        assert_eq!(Family::of("Ballad", 4), Family::Ballad);
        assert_eq!(Family::of("Jazz Waltz", 3), Family::Waltz);
        assert_eq!(Family::of("Medium Swing", 3), Family::Waltz);
        assert_eq!(Family::of("Rock Pop", 4), Family::Even);
    }

    /// Each family over a ii-V-I: the bass starts each bar on the chord's root, the piano plays only the chord's
    /// notes in its middle register, and the bass stays in a bass's range.
    #[test]
    fn a_two_five_one_in_each_family() {
        for (style, prog) in [
            ("Medium Swing", TWO_FIVE_ONE),
            ("Ballad", TWO_FIVE_ONE),
            ("Bossa Nova", TWO_FIVE_ONE),
            ("Waltz", WALTZ),
            ("Even 8ths", TWO_FIVE_ONE),
        ] {
            let p = chart(style, prog);
            let fam = Family::of(style, p.bars[0].beats);
            let (piano, bass, drums) = parts(&p, fam);
            assert!(
                !piano.is_empty() && !bass.is_empty() && !drums.is_empty(),
                "{style}"
            );
            let roots = [2, 7, 0, 0];
            for (i, b) in p.bars.iter().enumerate() {
                let first = bass
                    .iter()
                    .find(|h| (h.start - b.time).abs() < 1e-6)
                    .unwrap_or_else(|| panic!("{style}: no bass on bar {i}'s first beat"));
                assert_eq!(first.key as i32 % 12, roots[i], "{style}: bar {i}");
                let end = p.bars.get(i + 1).map_or(p.duration() - 2.0, |n| n.time);
                let tones: Vec<i32> = chord_tones(&b.chords[0].1)
                    .iter()
                    .map(|t| (roots[i] + t) % 12)
                    .collect();
                for pc in pcs(&piano, b.time, end) {
                    assert!(
                        tones.contains(&pc),
                        "{style}: bar {i}: piano plays {pc}, not in {tones:?}"
                    );
                }
            }
            assert!(
                bass.iter().all(|h| (28..=55).contains(&h.key)),
                "{style}: bass range"
            );
            assert!(
                piano.iter().all(|h| (48..=80).contains(&h.key)),
                "{style}: piano range"
            );
            assert!(bass.iter().chain(&piano).chain(&drums).all(|h| h.end > h.start));
        }
    }

    #[test]
    fn a_walking_bass_walks_into_the_next_chord() {
        let p = chart("Medium Swing", TWO_FIVE_ONE);
        let (_, bass, drums) = parts(&p, Family::Swing);
        // four notes a bar; the fourth of bar 1 a half step from G (the next chord's root)
        let bar1: Vec<&Hit> = bass
            .iter()
            .filter(|h| h.start >= p.bars[0].time - 1e-6 && h.start < p.bars[1].time - 1e-6)
            .collect();
        assert_eq!(bar1.len(), 4);
        let g = bass
            .iter()
            .find(|h| (h.start - p.bars[1].time).abs() < 1e-6)
            .unwrap()
            .key as i32;
        assert_eq!((bar1[3].key as i32 - g).abs(), 1);
        // the ride on every beat, the hi-hat on 2 and 4
        let beat = 0.5;
        let rides = drums
            .iter()
            .filter(|h| {
                h.key == 51
                    && ((h.start - p.bars[0].time) / beat).fract().abs() < 1e-6
                    && h.start < p.bars[1].time
            })
            .count();
        assert_eq!(rides, 4);
        let hats: Vec<f64> = drums
            .iter()
            .filter(|h| h.key == 44 && h.start >= p.bars[0].time && h.start < p.bars[1].time)
            .map(|h| ((h.start - p.bars[0].time) / beat).round())
            .collect();
        assert_eq!(hats, [1.0, 3.0]);
    }

    #[test]
    fn a_midi_file_is_written() {
        let p = chart("Medium Swing", TWO_FIVE_ONE);
        let m = to_midi(&p);
        assert_eq!(&m[..4], b"MThd");
        assert_eq!(u16::from_be_bytes([m[10], m[11]]), 4);
        assert_eq!(m.windows(4).filter(|w| w == b"MTrk").count(), 4);
    }

    /// The by-ear check (task 3.3): a swing, a ballad and a bossa nova, each the mix of its three stems, as WAV.
    /// QRS_SF2=/path/GeneralUser-GS.sf2 QRS_OUT=/dir cargo test -p qrs-audio backing_by_ear -- --ignored --nocapture
    #[test]
    #[ignore]
    fn backing_by_ear() {
        let set = SoundSet::load(std::path::Path::new(&std::env::var("QRS_SF2").unwrap())).unwrap();
        let out = std::path::PathBuf::from(std::env::var("QRS_OUT").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        let blues = "*A[T44F7 |Bb7 |F7 |C-7 F7 |Bb7 |Bo7 |F7 |A-7 D7 |G-7 |C7 |F7 D7 |G-7 C7 Z";
        let bossa = "*A[T44D-7 |D-7 |E-7 |A7b9 |D-7 |D-7 |Eh7 |A7b9 Z";
        for (name, style, prog) in [
            ("swing", "Medium Swing", blues),
            ("ballad", "Ballad", blues),
            ("bossa", "Bossa Nova", bossa),
        ] {
            let p = {
                let c = Chart {
                    title: name.into(),
                    composer: String::new(),
                    style: style.into(),
                    key: "F".into(),
                    comp_style: String::new(),
                    bpm: 0,
                    repeats: 0,
                    progression: prog.into(),
                };
                ChordPart::new(&c, 0.0, 2).unwrap()
            };
            let t = std::time::Instant::now();
            let [a, b, c] = stems(&p, &set, 44100, None, &AtomicBool::new(false)).unwrap();
            let secs = t.elapsed().as_secs_f64();
            let mix: Vec<i16> = a
                .iter()
                .zip(&b)
                .zip(&c)
                .map(|((x, y), z)| (*x as i32 + *y as i32 + *z as i32).clamp(-32768, 32767) as i16)
                .collect();
            let path = out.join(format!("{name}.wav"));
            let data: Vec<u8> = mix.iter().flat_map(|v| v.to_le_bytes()).collect();
            let mut w = b"RIFF".to_vec();
            w.extend((36 + data.len() as u32).to_le_bytes());
            w.extend(b"WAVEfmt ");
            w.extend(16u32.to_le_bytes());
            w.extend(1u16.to_le_bytes());
            w.extend(2u16.to_le_bytes());
            w.extend(44100u32.to_le_bytes());
            w.extend((44100u32 * 4).to_le_bytes());
            w.extend(4u16.to_le_bytes());
            w.extend(16u16.to_le_bytes());
            w.extend(b"data");
            w.extend((data.len() as u32).to_le_bytes());
            w.extend(data);
            std::fs::write(&path, w).unwrap();
            std::fs::write(out.join(format!("{name}.mid")), to_midi(&p)).unwrap();
            println!(
                "{} ({:.1} s of music in {secs:.2} s, {} bpm)",
                path.display(),
                p.duration(),
                p.bpm
            );
        }
    }
}
