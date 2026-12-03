//! Does the app hear horn notes? (OpenSpec `add-instrument-setups` 5.1.) Reads WAV files of chromatic scales, one
//! note at a time with silence between (the University of Iowa EMS instrument samples, converted from AIFF), and
//! runs the app's own code on them:
//!
//! - the live note-start detector the play-along uses (`rt::onset::OnsetDetector`, fed 256 samples at a time as an
//!   audio callback would) and the offline one (`qrs_analysis::onsets::detect`);
//! - the pitch the tuner and the play-along read (`instrument::pitch_for(Guitar)`, a median of readings as `Listen`
//!   keeps), and the horn reading (`qrs_analysis::horn`);
//! - the guitar scorer's verdict (`Scorer`, set for a guitar, as the play-along scored a horn before group 5);
//! - a legato change made by crossfading two notes (as a trombone slides with a soft tongue).
//!
//! The true start of each note is where its sound first rises out of the silence before it (64-sample blocks over
//! three times the noise floor), and its pitch is the file's scale (its name gives the lowest and highest note).
//!
//!   cargo run --release -p qrs-audio --example horn_check -- WAV_DIR
use std::path::Path;

use qrs_analysis::horn;
use qrs_analysis::instrument::{Instrument, pitch_for};
use qrs_analysis::pitch::hz_to_midi;
use qrs_analysis::{Pluck, Scorer, Spectra};
use qrs_audio::decode::{decode_symphonia, resample};
use qrs_audio::rt::onset::OnsetDetector;
use qrs_formats::model::{Arrangement, Beat, Note};
use qrs_instrument::Kind;

const RATE: u32 = 48000;
/// The calibration's default note threshold for a mic (`calibrate::ONSET_MIC`: a horn's setup has no calibration).
const ONSET_MIC: f32 = 0.012;

/// A recording held whole, as the capture ring is to the scorer.
struct Buf(Vec<f32>);

impl qrs_analysis::SampleSource for Buf {
    fn rate(&self) -> u32 {
        RATE
    }
    fn written(&self) -> u64 {
        self.0.len() as u64
    }
    fn read(&self, start: u64, out: &mut [f32]) -> bool {
        let s = start as usize;
        if s + out.len() > self.0.len() {
            return false;
        }
        out.copy_from_slice(&self.0[s..s + out.len()]);
        true
    }
    fn latest(&self, out: &mut [f32]) -> bool {
        let n = out.len();
        if n > self.0.len() {
            return false;
        }
        out.copy_from_slice(&self.0[self.0.len() - n..]);
        true
    }
}

/// "Db3" -> 49.
fn parse_note(s: &str) -> Option<i32> {
    let b = s.as_bytes();
    let base = match b.first()? {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        _ => return None,
    };
    let (acc, rest) = match b.get(1) {
        Some(b'b') => (-1, &s[2..]),
        Some(b'#') => (1, &s[2..]),
        _ => (0, &s[1..]),
    };
    let oct: i32 = rest.parse().ok()?;
    Some(12 * (oct + 1) + base + acc)
}

/// The scale in a file name: "AltoSax.NoVib.mf.Db3B3" -> (49, 59).
fn scale_of(name: &str) -> Option<(i32, i32)> {
    let last = name.rsplit('.').next()?;
    let split = last[1..].find(|c: char| c.is_ascii_uppercase())? + 1;
    let (a, b) = last.split_at(split);
    Some((parse_note(a)?, parse_note(b)?))
}

fn kind_of(name: &str) -> Kind {
    if name.starts_with("AltoSax") {
        Kind::AltoSax
    } else if name.starts_with("Trumpet") {
        Kind::Trumpet
    } else {
        Kind::Trombone
    }
}

fn load(path: &Path) -> Vec<f32> {
    let pcm = decode_symphonia(&std::fs::read(path).unwrap(), "wav").unwrap();
    let ch = pcm.channels as usize;
    let mono: Vec<f32> = pcm
        .samples
        .chunks(ch)
        .map(|f| f.iter().sum::<f32>() / ch as f32)
        .collect();
    resample(mono, 1, pcm.rate, RATE).unwrap()
}

const BLK: usize = 64;

/// RMS per 64-sample block.
fn blocks(x: &[f32]) -> Vec<f32> {
    x.chunks(BLK)
        .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt())
        .collect()
}

/// The notes' true starts and ends (samples): regions 20 dB over the noise floor (and within 40 dB of the loudest)
/// at least 200 ms long, each start walked back to where the sound leaves the floor (3x it).
fn truth(x: &[f32]) -> Vec<(usize, usize)> {
    let b = blocks(x);
    // (the files start and end in digital silence: the floor is the room's, from the blocks that aren't zero)
    let mut s: Vec<f32> = b.iter().copied().filter(|v| *v > 1e-7).collect();
    s.sort_by(f32::total_cmp);
    let floor = s[s.len() / 10].max(1e-6);
    let top = s[s.len() * 999 / 1000];
    let on = (floor * 10.0).max(top * 0.01);
    // smoothed over 20 ms so a note's ripple doesn't split it
    let w = (0.02 * RATE as f64) as usize / BLK;
    let sm: Vec<f32> = (0..b.len())
        .map(|i| {
            let a = i.saturating_sub(w);
            b[a..=i].iter().copied().fold(0.0, f32::max)
        })
        .collect();
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < sm.len() {
        if sm[i] < on {
            i += 1;
            continue;
        }
        let a = i;
        // the end: 150 ms under the threshold
        let gap = (0.15 * RATE as f64) as usize / BLK;
        let mut j = i;
        let mut quiet = 0;
        while j < sm.len() && quiet < gap {
            quiet = if sm[j] < on { quiet + 1 } else { 0 };
            j += 1;
        }
        let e = j - quiet;
        // (a dip within a note is the same note; a breath or a key click just before one is not a note)
        let mut back = a.saturating_sub((0.3 * RATE as f64) as usize / BLK);
        if let Some(last) = out.last_mut()
            && a * BLK < last.1 + (0.4 * RATE as f64) as usize
        {
            if last.1 - last.0 >= (0.4 * RATE as f64) as usize {
                last.1 = e * BLK;
                i = j;
                continue;
            }
            back = back.max(last.1 / BLK);
            out.pop();
        }
        // the tone starts where it comes within 15 dB of the note's steady level and stays there 50 ms (a sax's
        // breath before it, 15-40 dB under and up to a second long at pp, is not the note)
        // (on the envelope held over 20 ms: a 64-sample block is shorter than a low note's period)
        let mut lv: Vec<f32> = sm[a..e].to_vec();
        lv.sort_by(f32::total_cmp);
        let on_tone = lv[lv.len() * 9 / 10] * 0.178;
        let hold = (0.05 * RATE as f64) as usize / BLK;
        let mut k = back;
        while k < e && !(k..(k + hold).min(e)).all(|i| sm[i] > on_tone) {
            k += 1;
        }
        out.push((k * BLK, e * BLK));
        i = j;
    }
    for n in &mut out {
        n.1 = n.1.min(x.len());
    }
    out.retain(|n| n.1 - n.0 >= (0.4 * RATE as f64) as usize);
    out
}

/// The live detector over the whole recording in 256-sample callbacks: (the onset's sample, the sample fed when it
/// was reported).
fn live_onsets(x: &[f32], min_energy: f32) -> Vec<(usize, usize)> {
    let mut d = OnsetDetector::new(RATE);
    d.min_energy = min_energy;
    let mut out = Vec::new();
    for (k, c) in x.chunks(256).enumerate() {
        let end = k * 256 + c.len();
        d.feed(c, (k * 256) as u64, |i, _| out.push((i as usize, end)));
    }
    out
}

/// Onsets matched to notes: per note, the first onset from 50 ms before its start to 300 ms after; and how many
/// onsets matched no note.
fn match_onsets(notes: &[(usize, usize)], onsets: &[usize]) -> (Vec<Option<usize>>, usize) {
    let (before, after) = ((0.05 * RATE as f64) as usize, (0.3 * RATE as f64) as usize);
    let mut used = vec![false; onsets.len()];
    let per = notes
        .iter()
        .map(|&(s, _)| {
            let k = onsets.iter().position(|&o| o + before >= s && o <= s + after)?;
            used[k] = true;
            // (more onsets in the same window are doubles, counted as extras)
            Some(k)
        })
        .collect();
    (per, used.iter().filter(|u| !**u).count())
}

/// The pitch the app reads today: the tuner's (`pitch_for(Guitar)`, 4096 samples), read every 50 ms from 160 ms
/// after the start to 630 ms (the play-along's window at 76 bpm), readings with clarity over 0.85, their median.
fn pitch_today(sp: &mut Spectra, x: &[f32], start: usize, end: usize) -> Option<f64> {
    let mut v = Vec::new();
    let mut t = start + (0.16 * RATE as f64) as usize;
    while t + 4096 <= end.min(start + (0.63 * RATE as f64) as usize + 4096) && t + 4096 <= x.len() {
        let (hz, c) = pitch_for(Instrument::Guitar, sp, &x[t..t + 4096], RATE);
        if hz > 0.0 && c > 0.85 {
            v.push(hz_to_midi(hz));
        }
        t += (0.05 * RATE as f64) as usize;
    }
    median(v)
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

/// A pitch against the note: (cents off the nearest octave of it, octaves off).
fn judge(heard: f64, expected: i32) -> (f64, i32) {
    let d = heard - expected as f64;
    let oct = (d / 12.0).round() as i32;
    ((d - 12.0 * oct as f64) * 100.0, oct)
}

/// The guitar scorer's verdict on each note, each given its onset from the live detector: an arrangement with the
/// notes at their true starts, on a guitar's strings.
fn guitar_scorer(x: &[f32], notes: &[(usize, usize)], midis: &[i32], onsets: &[Option<usize>]) -> usize {
    let opens = [40, 45, 50, 55, 59, 64];
    let t = |s: usize| s as f64 / RATE as f64;
    let arr = Arrangement {
        tuning: vec![0; 6],
        song_length: t(x.len()),
        beats: vec![Beat {
            time: 0.0,
            measure: 0,
        }],
        notes: notes
            .iter()
            .zip(midis)
            .map(|(&(s, _), &m)| {
                let st = opens.iter().rposition(|&o| o <= m).unwrap_or(0);
                Note::new(t(s), st as i32, m - opens[st])
            })
            .collect(),
        ..Default::default()
    };
    let mut sc = Scorer::new(&arr);
    sc.set_instrument(Instrument::Guitar);
    sc.feed(onsets.iter().flatten().map(|&i| Pluck {
        index: i as u64,
        song_time: t(i),
    }));
    let src = Buf(x.to_vec());
    let live = qrs_analysis::detect::Live {
        source: &src,
        level: 0.1,
        latency: 0.0,
    };
    sc.update(t(x.len()), Some(&live), 0.0);
    sc.groups
        .iter()
        .filter(|g| {
            matches!(
                g.state,
                Some(
                    qrs_analysis::Judgement::Hit
                        | qrs_analysis::Judgement::Early
                        | qrs_analysis::Judgement::Late
                )
            )
        })
        .count()
}

#[derive(Default)]
struct Tally {
    notes: usize,
    live_hits: usize,
    live_extra: usize,
    offline_hits: usize,
    offline_extra: usize,
    /// (onset - true start, reported - true start) in ms, per note found live.
    lags: Vec<(f64, f64)>,
    today: PitchTally,
    horn: PitchTally,
    scorer: usize,
    legato: usize,
    legato_found: usize,
    legato_pitch: usize,
    /// The horn tracker (`horn::track`): notes it started near the true start, extra starts, timing, pitch.
    trk_hits: usize,
    trk_extra: usize,
    trk_lags: Vec<f64>,
    trk: PitchTally,
    trk_legato_found: usize,
    trk_legato_pitch: usize,
}

#[derive(Default)]
struct PitchTally {
    right: usize,
    octave: usize,
    other: usize,
    none: usize,
    cents: Vec<f64>,
}

impl PitchTally {
    fn add(&mut self, heard: Option<f64>, m: i32) {
        match heard.map(|h| judge(h, m)) {
            None => self.none += 1,
            Some((c, _)) if c.abs() > 50.0 => self.other += 1,
            Some((c, 0)) => {
                self.right += 1;
                self.cents.push(c.abs());
            }
            Some(_) => self.octave += 1,
        }
    }
    fn line(&self, n: usize) -> String {
        let mut c = self.cents.clone();
        c.sort_by(f64::total_cmp);
        let med = c.get(c.len() / 2).copied().unwrap_or(f64::NAN);
        let p90 = c.get(c.len() * 9 / 10).copied().unwrap_or(f64::NAN);
        format!(
            "right {}/{n}, octave {}, other {}, none {}; |cents| median {med:.1}, p90 {p90:.1}",
            self.right, self.octave, self.other, self.none
        )
    }
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}

/// Two notes' steady parts joined by a 30 ms equal-power crossfade, the second brought to the first's level (no
/// rise in level: only the pitch changes). Returns the signal and where the change is.
fn crossfade(a: &[f32], b: &[f32]) -> (Vec<f32>, usize) {
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    let g = rms(a) / rms(b).max(1e-9);
    let fade = (0.03 * RATE as f64) as usize;
    let lead = vec![0.0f32; (0.3 * RATE as f64) as usize];
    let mut out = lead.clone();
    // a's start with a 20 ms fade-in after the silence (a soft tongued start)
    let fin = (0.02 * RATE as f64) as usize;
    for (i, v) in a.iter().enumerate() {
        out.push(v * (i as f32 / fin as f32).min(1.0));
    }
    let join = out.len() - fade / 2;
    let start = out.len() - fade;
    for (i, v) in b.iter().enumerate() {
        let v = v * g;
        if i < fade {
            let p = i as f32 / fade as f32 * std::f32::consts::FRAC_PI_2;
            out[start + i] = out[start + i] * p.cos() + v * p.sin();
        } else {
            out.push(v);
        }
    }
    out.extend(lead);
    (out, join)
}

/// One recorded note, its tone from its true start.
struct Banked {
    kind: Kind,
    /// "mf" or "pp", with vibrato or not ("mf.vib").
    take: String,
    midi: i32,
    tone: Vec<f32>,
}

/// "AltoSax.NoVib.mf.Db3B3" -> "mf"; "Trumpet.vib.mf.C5B5" -> "mf.vib"; "TenorTrombone.pp.C3B3" -> "pp".
fn take_of(name: &str) -> String {
    let parts: Vec<&str> = name.split('.').collect();
    let dynamic = parts
        .iter()
        .find(|p| ["pp", "mf", "ff"].contains(p))
        .copied()
        .unwrap_or("?");
    if parts.iter().any(|p| p.eq_ignore_ascii_case("vib")) {
        format!("{dynamic}.vib")
    } else {
        dynamic.to_string()
    }
}

/// Ode to Joy as the setup plays it (`playcheck.rs`): scale degrees and beats, at 76 bpm after a bar of count-in.
const MELODY: [(usize, f64); 15] = [
    (3, 1.0),
    (3, 1.0),
    (4, 1.0),
    (5, 1.0),
    (5, 1.0),
    (4, 1.0),
    (3, 1.0),
    (2, 1.0),
    (1, 1.0),
    (1, 1.0),
    (2, 1.0),
    (3, 1.0),
    (3, 1.0),
    (2, 1.0),
    (2, 2.0),
];
const PERIOD: f64 = 60.0 / 76.0;

/// The tune's sounding pitches for a horn in its own key (as the app writes it: alto sax written G4 A4 B4 C5 D5,
/// trumpet written C4 D4 E4 F4 G4, trombone C3 D3 E3 F3 G3 in bass clef).
fn tune_pitches(kind: Kind) -> [i32; 5] {
    match kind {
        Kind::Trombone => [48, 50, 52, 53, 55],
        _ => [58, 60, 62, 63, 65],
    }
}

/// A made-up performance from the recorded notes: each note on its beat (a steady 25 ms late, and up to 20 ms either
/// way), `legato`: held into the next with a 25 ms crossfade (a repeated note dips 20 dB for 30 ms, a soft tongue);
/// else tongued, stopping 80 ms before the next. Room hiss at -66 dBFS. Returns it and the notes' times (s).
fn perform(bank: &[&Banked], kind: Kind, legato: bool, seed: u64) -> Option<(Vec<f32>, Vec<f64>, Vec<i32>)> {
    let pitches = tune_pitches(kind);
    let mut rng = seed;
    let mut next = || {
        rng = rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (rng >> 11) as f64 / (1u64 << 53) as f64
    };
    let r = RATE as f64;
    let mut beat = 0.0;
    let mut times = Vec::new();
    let mut midis = Vec::new();
    let mut at = Vec::new();
    for &(d, len) in &MELODY {
        let t = (beat + 4.0) * PERIOD;
        times.push(t);
        midis.push(pitches[d - 1]);
        at.push((t + 0.025 + (next() - 0.5) * 0.04, len));
        beat += len;
    }
    let total = ((beat + 6.0) * PERIOD * r) as usize;
    let mut y = vec![0.0f32; total];
    let fade = (0.025 * r) as usize;
    for (k, (&m, &(t, len))) in midis.iter().zip(&at).enumerate() {
        let tone = &bank.iter().find(|b| b.midi == m)?.tone;
        let start = (t * r) as usize;
        let end_t = if legato {
            at.get(k + 1).map(|n| n.0).unwrap_or(t + len * PERIOD) + 0.0125
        } else {
            t + len * PERIOD - 0.08
        };
        let n = ((end_t - t) * r) as usize;
        if tone.len() < n {
            return None;
        }
        let repeat_next = midis.get(k + 1) == Some(&m);
        for i in 0..n {
            let mut g = 1.0f32;
            let from_end = n - i;
            if from_end < fade {
                g = from_end as f32 / fade as f32;
                if legato && repeat_next {
                    // (a soft tongue on a repeated note: down 20 dB, not out)
                    g = 0.1 + 0.9 * g;
                }
            }
            if legato && k > 0 && i < fade && midis[k - 1] != m {
                g *= i as f32 / fade as f32;
            }
            if let Some(v) = y.get_mut(start + i) {
                *v += tone[i] * g;
            }
        }
    }
    let mut s = (seed as u32).wrapping_mul(2654435761) | 1;
    for v in &mut y {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        *v += ((s >> 8) as f32 / 16777216.0 - 0.5) * 0.0017;
    }
    Some((y, times, midis))
}

/// A tune's notes as scored: right, wrong (a start, not the note), missed (no start), extra starts, timing.
#[derive(Default)]
struct Score {
    right: usize,
    wrong: usize,
    missed: usize,
    extra: usize,
    dts: Vec<f64>,
}

impl Score {
    fn add(&mut self, m: &[horn::NoteMatch]) {
        for n in m {
            if n.right {
                self.right += 1;
                self.dts.push(n.dt.unwrap_or(0.0) * 1000.0);
            } else if n.starts == 0 {
                self.missed += 1;
            } else {
                self.wrong += 1;
            }
            self.extra += n.starts.saturating_sub(1);
        }
    }

    fn line(&self, n: usize) -> String {
        format!(
            "right {}/{n}, wrong {}, missed {}, extra starts {}; timing median {:.0} ms (true 25), p90 {:.0}",
            self.right,
            self.wrong,
            self.missed,
            self.extra,
            pct(&mut self.dts.clone(), 0.5),
            pct(&mut self.dts.clone(), 0.9)
        )
    }
}

/// The tune played on each horn, mf and pp, tongued and legato, scored as the horn play-along scores it: the live
/// detector's note starts, the horn reading after each, each note right when one of its starts is it. And, for
/// comparison, the guitar scorer on the same.
fn tunes(bank: &[Banked], sp: &mut Spectra) {
    println!("== Ode to Joy, made from the recorded notes (15 notes a run, 25 ms late on average)");
    for kind in [Kind::AltoSax, Kind::Trumpet, Kind::Trombone] {
        let settings = horn::Settings::for_kind(kind);
        for take in ["mf", "pp"] {
            let notes: Vec<&Banked> = bank.iter().filter(|b| b.kind == kind && b.take == take).collect();
            for legato in [false, true] {
                let mut a = Score::default();
                let mut b = Score::default();
                let (mut guitar, mut runs) = (0, 0);
                for seed in 1..=4u64 {
                    let Some((y, times, midis)) = perform(&notes, kind, legato, seed) else {
                        continue;
                    };
                    runs += 1;
                    let live = live_onsets(&y, ONSET_MIC);
                    let heard: Vec<horn::Heard> = live
                        .iter()
                        .map(|&(o, _)| horn::Heard {
                            t: o as f64 / RATE as f64,
                            midi: horn::note_after(sp, &y, RATE, o, y.len(), &settings),
                        })
                        .collect();
                    a.add(&horn::match_notes(&times, &midis, &heard, |_| 0.25));
                    let ons: Vec<u64> = live.iter().map(|o| o.0 as u64).collect();
                    let heard: Vec<horn::Heard> = horn::track(kind, sp, &y, RATE, &ons)
                        .iter()
                        .map(|s| horn::Heard {
                            t: s.at as f64 / RATE as f64,
                            midi: Some(s.midi),
                        })
                        .collect();
                    b.add(&horn::match_notes(&times, &midis, &heard, |_| 0.25));
                    if seed == 1
                        && std::env::var("HORN_TUNE")
                            .is_ok_and(|d| d == format!("{}:{take}:{legato}", kind.key()))
                    {
                        for (k, (t, m)) in times.iter().zip(&midis).enumerate() {
                            let near: Vec<String> = heard
                                .iter()
                                .filter(|h| (h.t - t).abs() < 0.4)
                                .map(|h| {
                                    format!(
                                        "{:+.0}ms:{:.2}",
                                        (h.t - t) * 1000.0,
                                        h.midi.unwrap_or(0.0) - *m as f64
                                    )
                                })
                                .collect();
                            println!("    note {k} ({m}) at {t:.2}: {}", near.join(" "));
                        }
                        if let Ok(span) = std::env::var("HORN_HOPS") {
                            let (a, b) = span.split_once(',').unwrap();
                            let (a, b): (f64, f64) = (a.parse().unwrap(), b.parse().unwrap());
                            let n = settings.window_len(RATE);
                            let mut e = (a * RATE as f64) as usize;
                            while e < (b * RATE as f64) as usize {
                                let w = &y[e - n..e];
                                let rms = (w.iter().map(|v| v * v).sum::<f32>() / n as f32).sqrt();
                                let r = horn::read(sp, w, RATE, &settings);
                                println!(
                                    "      {:.2}s rms {:.1} dB read {:?}",
                                    e as f64 / RATE as f64,
                                    20.0 * rms.max(1e-9).log10(),
                                    r
                                );
                                e += RATE as usize / 100;
                            }
                        }
                    }
                    let at: Vec<(usize, usize)> =
                        times.iter().map(|t| ((t * RATE as f64) as usize, 0)).collect();
                    let near: Vec<Option<usize>> = times
                        .iter()
                        .map(|t| {
                            live.iter()
                                .map(|o| o.0)
                                .find(|&o| (o as f64 / RATE as f64 - t).abs() < 0.25)
                        })
                        .collect();
                    guitar += guitar_scorer(&y, &at, &midis, &near);
                }
                if runs == 0 {
                    println!("  {} {take}: notes missing from the recordings", kind.label());
                    continue;
                }
                let n = runs * 15;
                println!(
                    "  {} {take} {}: guitar scorer {guitar}/{n}",
                    kind.label(),
                    if legato { "legato " } else { "tongued" },
                );
                println!("    onset + reading: {}", a.line(n));
                println!("    horn tracker:    {}", b.line(n));
            }
        }
    }
}

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("WAV_DIR"));
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "wav"))
        .collect();
    files.sort();
    let mut sp = Spectra::new();
    let mut tallies: Vec<(Kind, Tally)> = Vec::new();
    let mut bank: Vec<Banked> = Vec::new();
    for path in &files {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let Some((lo, hi)) = scale_of(&name) else {
            println!("{name}: no scale in the name, skipped");
            continue;
        };
        let kind = kind_of(&name);
        let x = load(path);
        let notes = truth(&x);
        let want = (hi - lo + 1) as usize;
        let peak = x.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        if notes.len() != want {
            println!(
                "{name}: found {} notes, the name says {want}: skipped ({:?})",
                notes.len(),
                notes.iter().map(|n| n.0 as f64 / RATE as f64).collect::<Vec<_>>()
            );
            continue;
        }
        let midis: Vec<i32> = (lo..=hi).collect();
        let live = live_onsets(&x, ONSET_MIC);
        let live_at: Vec<usize> = live.iter().map(|o| o.0).collect();
        let (lm, lextra) = match_onsets(&notes, &live_at);
        let off: Vec<usize> = qrs_analysis::onsets::detect(&x, RATE)
            .iter()
            .map(|o| o.sample)
            .collect();
        let (om, oextra) = match_onsets(&notes, &off);
        let i = tallies.iter().position(|t| t.0 == kind).unwrap_or_else(|| {
            tallies.push((kind, Tally::default()));
            tallies.len() - 1
        });
        let t = &mut tallies[i].1;
        t.notes += notes.len();
        t.live_extra += lextra;
        t.offline_extra += oextra;
        let settings = horn::Settings::for_kind(kind);
        if std::env::var("HORN_DEBUG").is_ok_and(|d| name.contains(&d)) {
            // each note: its start, the onsets in it (ms from the start), and the readings every 50 ms
            let n = settings.window_len(RATE);
            for (k, &(s, e)) in notes.iter().enumerate() {
                let ons: Vec<i64> = live_at
                    .iter()
                    .filter(|&&o| o + 4800 >= s && o < e)
                    .map(|&o| ((o as f64 - s as f64) / RATE as f64 * 1000.0) as i64)
                    .collect();
                let b = blocks(&x[s..e]);
                let lv: Vec<i32> = b
                    .chunks(75)
                    .take(12)
                    .map(|c| (20.0 * c.iter().fold(0.0f32, |a, v| a.max(*v)).max(1e-9).log10()) as i32)
                    .collect();
                println!(
                    "  {} at {:.2}s ({:.1}s): onsets {ons:?}",
                    midis[k],
                    s as f64 / RATE as f64,
                    (e - s) as f64 / RATE as f64
                );
                println!("    level per 100 ms {lv:?}");
                let mut r = Vec::new();
                let mut t0 = s;
                while t0 + n < e.min(s + RATE as usize) {
                    if let Some((m, c)) = horn::read(&mut sp, &x[t0..t0 + n], RATE, &settings) {
                        r.push(format!("{:.1}/{:.2}", m - midis[k] as f64, c));
                    } else {
                        r.push("-".into());
                    }
                    t0 += RATE as usize / 20;
                }
                println!("    readings (off by, clarity) {}", r.join(" "));
            }
        }
        let mut misses = Vec::new();
        for (k, &(s, e)) in notes.iter().enumerate() {
            if let Some(j) = lm[k] {
                t.live_hits += 1;
                let ms = |v: usize| (v as f64 - s as f64) / RATE as f64 * 1000.0;
                t.lags.push((ms(live[j].0), ms(live[j].1)));
            } else {
                misses.push(qrs_analysis::pitch::note_label(midis[k] as f64));
            }
            if om[k].is_some() {
                t.offline_hits += 1;
            }
            t.today.add(pitch_today(&mut sp, &x, s, e), midis[k]);
            // the horn reading: from the live onset when there is one, else from the true start
            let from = lm[k].map(|j| live[j].0).unwrap_or(s);
            t.horn
                .add(horn::note_after(&mut sp, &x, RATE, from, e, &settings), midis[k]);
        }
        for (k, &(s, e)) in notes.iter().enumerate() {
            bank.push(Banked {
                kind,
                take: take_of(&name),
                midi: midis[k],
                tone: x[s..e].to_vec(),
            });
        }
        // the horn tracker over the whole recording
        let ons: Vec<u64> = live_at.iter().map(|&o| o as u64).collect();
        let starts = horn::track(kind, &mut sp, &x, RATE, &ons);
        let st_at: Vec<usize> = starts.iter().map(|s| s.at as usize).collect();
        let (tm, textra) = match_onsets(&notes, &st_at);
        t.trk_extra += textra;
        for (k, &(s, _)) in notes.iter().enumerate() {
            match tm[k] {
                Some(j) => {
                    t.trk_hits += 1;
                    t.trk_lags
                        .push((starts[j].at as f64 - s as f64) / RATE as f64 * 1000.0);
                    t.trk.add(Some(starts[j].midi), midis[k]);
                }
                None => t.trk.add(None, midis[k]),
            }
        }
        let onsets: Vec<Option<usize>> = lm.iter().map(|j| j.map(|j| live[j].0)).collect();
        t.scorer += guitar_scorer(&x, &notes, &midis, &onsets);
        // legato: each note into the next, their steady parts (150 ms in, 500 ms long)
        for k in 0..notes.len() - 1 {
            let part = |n: (usize, usize)| {
                let a = n.0 + (0.15 * RATE as f64) as usize;
                x[a..(a + (0.5 * RATE as f64) as usize).min(n.1)].to_vec()
            };
            let (y, join) = crossfade(&part(notes[k]), &part(notes[k + 1]));
            t.legato += 1;
            let on: Vec<usize> = live_onsets(&y, ONSET_MIC).iter().map(|o| o.0).collect();
            let near = (0.08 * RATE as f64) as usize;
            {
                let ons: Vec<u64> = on.iter().map(|&o| o as u64).collect();
                let st = horn::track(kind, &mut sp, &y, RATE, &ons);
                if let Some(s) = st
                    .iter()
                    .find(|s| s.at as usize + near >= join && s.at as usize <= join + near)
                {
                    t.trk_legato_found += 1;
                    if horn::is_note(midis[k + 1], s.midi) {
                        t.trk_legato_pitch += 1;
                    }
                }
            }
            let found = on
                .iter()
                .find(|&&o| o + near >= join && o <= join + near)
                .copied();
            if found.is_some() {
                t.legato_found += 1;
            }
            let from = found.unwrap_or(join);
            if let Some(h) = horn::note_after(&mut sp, &y, RATE, from, y.len(), &settings)
                && judge(h, midis[k + 1]) == (judge(h, midis[k + 1]).0, 0)
                && judge(h, midis[k + 1]).0.abs() <= 50.0
            {
                t.legato_pitch += 1;
            }
        }
        println!(
            "{name}: {} notes, peak {:.1} dBFS; live found {} (+{lextra} extra), offline {} (+{oextra}){}",
            notes.len(),
            20.0 * peak.max(1e-9).log10(),
            lm.iter().flatten().count(),
            om.iter().flatten().count(),
            if misses.is_empty() {
                String::new()
            } else {
                format!("; live missed {}", misses.join(" "))
            }
        );
    }
    println!();
    tunes(&bank, &mut sp);
    println!();
    for (kind, t) in &mut tallies {
        let mut on: Vec<f64> = t.lags.iter().map(|l| l.0).collect();
        let mut rep: Vec<f64> = t.lags.iter().map(|l| l.1).collect();
        println!("== {} ({} notes)", kind.label(), t.notes);
        println!(
            "  note starts, live: {}/{} ({:.0}%), {} extra; offline: {}/{}, {} extra",
            t.live_hits,
            t.notes,
            100.0 * t.live_hits as f64 / t.notes as f64,
            t.live_extra,
            t.offline_hits,
            t.notes,
            t.offline_extra
        );
        println!(
            "  live onset vs true start (ms): median {:.0}, p90 {:.0}, max {:.0}; reported after the true start: median {:.0}, p90 {:.0}",
            pct(&mut on, 0.5),
            pct(&mut on, 0.9),
            pct(&mut on, 1.0),
            pct(&mut rep, 0.5),
            pct(&mut rep, 0.9)
        );
        println!(
            "  pitch today (tuner, guitar settings): {}",
            t.today.line(t.notes)
        );
        println!("  pitch, horn settings:                 {}", t.horn.line(t.notes));
        println!(
            "  horn tracker: starts {}/{} ({:.0}%), {} extra; start vs true (ms) median {:.0}, p90 {:.0}, min {:.0}; pitch {}",
            t.trk_hits,
            t.notes,
            100.0 * t.trk_hits as f64 / t.notes as f64,
            t.trk_extra,
            pct(&mut t.trk_lags.clone(), 0.5),
            pct(&mut t.trk_lags.clone(), 0.9),
            pct(&mut t.trk_lags, 0.0),
            t.trk.line(t.notes)
        );
        println!("  guitar scorer took {}/{} notes as played", t.scorer, t.notes);
        println!(
            "  legato (crossfade, no rise in level): start found {}/{}, new pitch read {}/{}",
            t.legato_found, t.legato, t.legato_pitch, t.legato
        );
        println!(
            "  legato, horn tracker: start found {}/{}, as the new note {}/{}",
            t.trk_legato_found, t.legato, t.trk_legato_pitch, t.legato
        );
    }
}
