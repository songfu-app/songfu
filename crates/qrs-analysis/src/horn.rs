//! A horn's notes, heard through a mic (OpenSpec `add-instrument-setups` 5.1; new in this fork). A horn is
//! scored by the pitch it plays, not by matching a guitar's strings. The `Tracker` follows the pitch a reading
//! every 10 ms over the horn's own range and says where each note starts: when the pitch settles on a new note
//! (a slur, or a soft start), or on the same note after a gap or a fresh attack (a repeated note). The level
//! detector's starts (`qrs_audio::rt::onset`) only sharpen the timing.
//!
//! The settings come from the spike on the University of Iowa EMS samples (alto sax, B-flat trumpet, tenor
//! trombone; `crates/qrs-audio/examples/horn_check.rs`, numbers in the change's notes.md). A horn's tone is steady
//! and rich in harmonics; its attack is soft and can scoop, so a note is read once its attack is over.

use qrs_instrument::Kind;

use crate::pitch::{hz_to_midi, mpm_pitch};
use crate::spectrum::Spectra;

/// How a kind's pitch is read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The range looked in (Hz): the instrument's sounding range with some room either side.
    pub fmin: f64,
    pub fmax: f64,
    /// MPM's k: how close to the tallest a peak must be to be taken (lower takes the first period sooner).
    pub k: f64,
    /// The analysis window (s).
    pub window: f64,
    /// Readings below this clarity are left out.
    pub clarity: f64,
    /// How long after the note start the first reading starts (s): the attack has settled.
    pub skip: f64,
    /// How long readings are taken over (s), one every `every` s.
    pub span: f64,
    pub every: f64,
}

impl Settings {
    /// The settings for a kind (a kind outside the mic family gets the widest).
    pub fn for_kind(kind: Kind) -> Settings {
        // sounding ranges: alto sax D-flat 3 to A-flat 5, tenor sax A-flat 2 to E5, trumpet E3 to D6 (and up),
        // trombone E2 to F5; something else: a flute's or a voice's
        let (fmin, fmax) = match kind {
            Kind::AltoSax => (120.0, 1000.0),
            Kind::TenorSax => (90.0, 800.0),
            Kind::Trumpet => (140.0, 1400.0),
            Kind::Trombone => (65.0, 800.0),
            _ => (60.0, 1500.0),
        };
        Settings {
            fmin,
            fmax,
            k: 0.95,
            window: 0.04,
            clarity: 0.8,
            skip: 0.06,
            span: 0.2,
            every: 0.02,
        }
    }

    /// The window in samples at `rate`: at least two and a half periods of the lowest note.
    pub fn window_len(&self, rate: u32) -> usize {
        let w = self.window.max(2.5 / self.fmin);
        (w * rate as f64) as usize
    }
}

/// One reading of a window: the note (MIDI, fractional) and its clarity, if any.
pub fn read(sp: &mut Spectra, x: &[f32], rate: u32, s: &Settings) -> Option<(f64, f64)> {
    let (hz, c) = mpm_pitch(sp, x, rate, s.fmin, s.fmax, s.k);
    (hz > 0.0).then(|| (hz_to_midi(hz), c))
}

/// The note played from sample `start` (a note start) in `x`, read until `end` at most: the median of the clear
/// readings from `skip` after it over `span`. None when nothing clear was heard.
pub fn note_after(
    sp: &mut Spectra,
    x: &[f32],
    rate: u32,
    start: usize,
    end: usize,
    s: &Settings,
) -> Option<f64> {
    let n = s.window_len(rate);
    let r = rate as f64;
    let mut t = start + (s.skip * r) as usize;
    let last = (start + ((s.skip + s.span) * r) as usize).min(end.min(x.len()).saturating_sub(n));
    let step = ((s.every * r) as usize).max(1);
    let mut v = Vec::new();
    while t <= last {
        if let Some((m, c)) = read(sp, &x[t..t + n], rate, s)
            && c >= s.clarity
        {
            v.push(m);
        }
        t += step;
    }
    median(v)
}

// -- following the pitch ---------------------------------------------------------------------------------------

/// The tracker's step (s): one reading every 10 ms.
pub const HOP: f64 = 0.01;
/// Readings in a row that agree on a new note before it is looked at (30 ms).
const AGREE: usize = 3;
/// How long a new note is listened to before it is taken (s): a horn's attack can scoop up to the note, and a
/// key click or a crack can make a few readings of their own.
const CONFIRM: f64 = 0.12;
/// Of the readings in that time, this share must be clear and on one note.
const STEADY: f64 = 0.6;
/// The first part of that time is the attack: the note is read after it (s).
const SETTLE: f64 = 0.04;
/// A reading this far (semitones, an octave either way) from the note sounding is another note.
const OTHER: f64 = 0.6;
/// Readings in a row with no clear pitch (or a dip in level) that end a note (40 ms: a tongued gap).
const GAP: usize = 4;
/// A dip under this share of the note's level (-16 dB) is a breath or a tongue between notes.
const DIP: f32 = 0.16;
/// Quieter than this share of the loudest playing lately (-36 dB) is not playing.
const QUIET: f32 = 0.016;
/// A start from the level detector (`onsets`) this close around where a new note's sound began is its start.
const ONSET_BEFORE: f64 = 0.06;
const ONSET_AFTER: f64 = 0.06;
/// How far back (s) a note's start is looked for: where its sound rose out of a gap, or where the note before
/// last read.
const BACK: f64 = 0.25;
/// The sound has begun where it is within this share (-15 dB) of the note's level.
const RISE: f32 = 0.18;

/// A note start the tracker decided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteStart {
    /// The sample it started at.
    pub at: u64,
    /// The note (MIDI, fractional): the median of its readings once its attack is over.
    pub midi: f64,
    /// Whether a start from the level detector gave its time (else the rise of its sound, or the change of pitch).
    pub attack: bool,
}

/// One reading: the window's end (sample), the level of its last hop (RMS), the note read (if clear and loud
/// enough, MIDI).
#[derive(Clone, Copy, Debug)]
struct Reading {
    end: u64,
    rms: f32,
    midi: Option<f64>,
}

/// A new note being listened to.
#[derive(Clone, Debug)]
struct Pending {
    /// Its first agreeing reading (an index into `hist` counted from the start).
    first: u64,
    /// Readings since (with nothing clear as None).
    readings: Vec<Option<f64>>,
}

/// Follows a horn's pitch through a recording, a reading every `HOP`, and says where each note starts: when a clear
/// pitch settles on a new note (a slur, or a soft start the level detector misses), or on the same note after a gap
/// or a new attack (a repeated note, tongued). A note is taken once it has held for `CONFIRM` (so an attack's scoop
/// or a crack is not a note of its own), and read after its attack. Its time is the level detector's start when one
/// is close to where its sound began, else where its sound rose out of the gap before it, else where the note
/// before it was last heard.
///
/// Fed the windows in order (`push`), from a buffer or from the capture ring as the input comes.
pub struct Tracker {
    pub s: Settings,
    rate: u32,
    n: usize,
    hop: usize,
    /// The note sounding (MIDI) and its level (RMS), if one is.
    note: Option<(f64, f32)>,
    /// The readings agreeing on a note not yet looked at.
    run: Vec<(u64, f64)>,
    pending: Option<Pending>,
    /// Readings in a row with nothing clear.
    gap: usize,
    /// The loudest lately (RMS), decaying.
    loud: f32,
    /// Level-detector starts not yet used (sample index).
    attacks: Vec<u64>,
    /// The last `BACK` and more of readings, oldest first, and how many readings there have been.
    hist: std::collections::VecDeque<Reading>,
    count: u64,
}

impl Tracker {
    pub fn new(kind: Kind, rate: u32) -> Tracker {
        let s = Settings::for_kind(kind);
        Tracker {
            n: s.window_len(rate),
            hop: ((HOP * rate as f64) as usize).max(1),
            s,
            rate,
            note: None,
            run: Vec::new(),
            pending: None,
            gap: GAP,
            loud: 0.0,
            attacks: Vec::new(),
            hist: std::collections::VecDeque::new(),
            count: 0,
        }
    }

    /// The window's length (samples).
    pub fn window(&self) -> usize {
        self.n
    }

    /// Samples between readings.
    pub fn hop(&self) -> usize {
        self.hop
    }

    /// A start the level detector found (sample index).
    pub fn onset(&mut self, at: u64) {
        self.attacks.push(at);
        if self.attacks.len() > 32 {
            self.attacks.remove(0);
        }
    }

    fn same(a: f64, b: f64) -> bool {
        let d = a - b;
        (d - 12.0 * (d / 12.0).round()).abs() < OTHER
    }

    /// The reading `i` (counted from the start), if still kept.
    fn reading(&self, i: u64) -> Option<&Reading> {
        let oldest = self.count - self.hist.len() as u64;
        i.checked_sub(oldest).and_then(|k| self.hist.get(k as usize))
    }

    /// Where the note whose first agreeing reading is `first` began, and whether the level detector said so.
    fn start_of(&self, first: u64, level: f32, midi: f64) -> (u64, bool) {
        let r0 = *self.reading(first).expect("kept");
        let win_start = r0.end.saturating_sub(self.n as u64);
        // walk back over the readings before it: to where the level was under the note's by 20 dB (a gap), or to
        // the last one that read another note (a slur)
        let back = ((BACK / HOP) as u64).min(first);
        let mut began = win_start;
        let mut j = first;
        while j > first - back {
            let Some(r) = self.reading(j - 1) else { break };
            if r.rms < RISE * level {
                break;
            }
            if r.midi.is_some_and(|m| !Self::same(m, midi)) {
                break;
            }
            j -= 1;
            // (that hop's samples are part of the note)
            began = r.end.saturating_sub(self.hop as u64);
        }
        if j == first {
            // (the first agreeing reading is the first with any sound: the tone fills most of its window)
            began = r0.end.saturating_sub(self.n as u64 / 2);
        }
        let (before, after) = (
            (ONSET_BEFORE * self.rate as f64) as u64,
            (ONSET_AFTER * self.rate as f64) as u64,
        );
        let attack = self
            .attacks
            .iter()
            .copied()
            .filter(|&a| a + before >= began && a <= began.max(win_start) + after)
            .min();
        (attack.unwrap_or(began), attack.is_some())
    }

    /// The window ending at sample `end` (`self.window()` samples). A note start, when this reading decides one.
    pub fn push(&mut self, sp: &mut Spectra, x: &[f32], end: u64) -> Option<NoteStart> {
        let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
        let tail = &x[x.len().saturating_sub(self.hop)..];
        let hop_rms = (tail.iter().map(|v| v * v).sum::<f32>() / tail.len().max(1) as f32).sqrt();
        // (the loudest lately: down 60 dB over 10 s)
        self.loud = (self.loud * 10f32.powf(-3.0 * HOP as f32 / 10.0)).max(rms);
        let dipped = self.note.is_some_and(|(_, l)| rms < DIP * l);
        let midi = (rms > (QUIET * self.loud).max(1e-4) && !dipped)
            .then(|| read(sp, x, self.rate, &self.s))
            .flatten()
            .filter(|&(_, c)| c >= self.s.clarity)
            .map(|r| r.0);
        self.hist.push_back(Reading {
            end,
            rms: hop_rms,
            midi,
        });
        let idx = self.count;
        self.count += 1;
        while self.hist.len() as f64 > (BACK + CONFIRM) / HOP + 8.0 {
            self.hist.pop_front();
        }
        let mut out = None;
        // a note being listened to: taken once it has held long enough
        if let Some(p) = &mut self.pending {
            p.readings.push(midi);
            if p.readings.len() as f64 * HOP >= CONFIRM {
                let p = self.pending.take().expect("pending");
                out = self.decide(p);
            }
        }
        let Some(m) = midi else {
            self.run.clear();
            self.gap += 1;
            if self.gap >= GAP {
                self.note = None;
            }
            return out;
        };
        self.gap = 0;
        if self.pending.is_some() {
            return out;
        }
        // a level-detector start near this reading's window: the same note may be played again (tongued)
        let struck = |t: &Tracker| {
            let lo = end.saturating_sub(t.n as u64 + (ONSET_BEFORE * t.rate as f64) as u64);
            t.attacks.iter().any(|&a| a >= lo && a <= end)
        };
        if let Some((cur, _)) = self.note
            && Self::same(m, cur)
            && !struck(self)
        {
            self.run.clear();
            if let Some(n) = &mut self.note {
                n.1 = n.1.max(rms);
            }
            return out;
        }
        if self.run.first().is_some_and(|r| !Self::same(m, r.1)) {
            self.run.clear();
        }
        self.run.push((idx, m));
        if self.run.len() >= AGREE {
            self.pending = Some(Pending {
                first: self.run[0].0,
                readings: self.run.iter().map(|r| Some(r.1)).collect(),
            });
        }
        out
    }

    /// A note listened to for `CONFIRM`: taken when most of its readings were clear and on one note.
    fn decide(&mut self, p: Pending) -> Option<NoteStart> {
        let settle = ((SETTLE / HOP) as usize).min(p.readings.len().saturating_sub(1));
        let mut late: Vec<f64> = p.readings[settle..].iter().flatten().copied().collect();
        late.sort_by(f64::total_cmp);
        let midi = *late.get(late.len() / 2)?;
        let on = late.iter().filter(|m| Self::same(**m, midi)).count();
        if (on as f64) < STEADY * (p.readings.len() - settle) as f64 {
            self.run.clear();
            return None;
        }
        // (no new note when it settled back on the one sounding, with no gap or attack: a scoop or a crack)
        if let Some((cur, _)) = self.note
            && Self::same(midi, cur)
            && !self.attacks.iter().any(|&a| {
                self.reading(p.first)
                    .is_some_and(|r| a + self.n as u64 >= r.end.saturating_sub(self.n as u64) && a <= r.end)
            })
            && self
                .reading(p.first.saturating_sub(1))
                .is_some_and(|r| r.midi.is_some())
        {
            self.run.clear();
            return None;
        }
        let level = (p.first..p.first + p.readings.len() as u64)
            .filter_map(|i| self.reading(i).map(|r| r.rms))
            .fold(0.0f32, f32::max);
        let (at, attack) = self.start_of(p.first, level, midi);
        let used = at + (ONSET_AFTER * self.rate as f64) as u64;
        self.attacks.retain(|&a| a > used);
        self.note = Some((midi, level));
        self.run.clear();
        Some(NoteStart { at, midi, attack })
    }
}

/// The tracker over a whole recording, given the level detector's starts: every note start.
pub fn track(kind: Kind, sp: &mut Spectra, x: &[f32], rate: u32, onsets: &[u64]) -> Vec<NoteStart> {
    let mut t = Tracker::new(kind, rate);
    let (n, hop) = (t.window(), t.hop());
    let mut ons = onsets.to_vec();
    ons.sort_unstable();
    let mut oi = 0;
    let mut out = Vec::new();
    let mut end = n;
    while end <= x.len() {
        // (the level detector's starts as the input would have them: found within a hop or two of the sample)
        while oi < ons.len() && ons[oi] as usize <= end {
            t.onset(ons[oi]);
            oi += 1;
        }
        if let Some(s) = t.push(sp, &x[end - n..end], end as u64) {
            out.push(s);
        }
        end += hop;
    }
    out
}

/// A note start heard, and the note read after it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    /// When (s, on the tune's clock).
    pub t: f64,
    /// The note read after it (MIDI, fractional), if a clear one was.
    pub midi: Option<f64>,
}

/// What was heard for one note of a tune.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NoteMatch {
    /// The note starts heard inside its window.
    pub starts: usize,
    /// When the one taken was, against the note (s): the first that was the note, else the first.
    pub dt: Option<f64>,
    /// What that one was heard as.
    pub heard: Option<f64>,
    /// One of them was the note (an octave either way counts: the reading can slip an octave on a soft note).
    pub right: bool,
}

/// Whether a reading is the note `expected` (within a quarter tone, an octave either way).
pub fn is_note(expected: i32, heard: f64) -> bool {
    let d = heard - expected as f64;
    (d - 12.0 * (d / 12.0).round()).abs() <= 0.4
}

/// Note starts against a tune's notes (`times`, sorted, and `expected`): each start goes to the nearest note within
/// that note's `window(k)` (s either side), as a keyboard's keys do (`playcheck::score_keys`). A note is played
/// right when one of its starts was heard as it: a horn held over from the note before, or a breath, can make a
/// start of its own, which is not counted against it.
pub fn match_notes(
    times: &[f64],
    expected: &[i32],
    heard: &[Heard],
    window: impl Fn(usize) -> f64,
) -> Vec<NoteMatch> {
    let mut by_note: Vec<Vec<Heard>> = vec![Vec::new(); times.len()];
    let mut hs: Vec<Heard> = heard.iter().copied().filter(|h| h.t.is_finite()).collect();
    hs.sort_by(|a, b| a.t.total_cmp(&b.t));
    for h in hs {
        let i = times.partition_point(|t| *t < h.t);
        let k = [i.checked_sub(1), (i < times.len()).then_some(i)]
            .into_iter()
            .flatten()
            .min_by(|a, b| (times[*a] - h.t).abs().total_cmp(&(times[*b] - h.t).abs()));
        if let Some(k) = k
            && (h.t - times[k]).abs() < window(k)
        {
            by_note[k].push(h);
        }
    }
    by_note
        .iter()
        .zip(times.iter().zip(expected))
        .map(|(got, (&t, &m))| {
            let right = got.iter().find(|h| h.midi.is_some_and(|x| is_note(m, x)));
            let first = right.or(got.first());
            NoteMatch {
                starts: got.len(),
                dt: first.map(|h| h.t - t),
                heard: first.and_then(|h| h.midi),
                right: right.is_some(),
            }
        })
        .collect()
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// A made-up horn tone: a few harmonics, falling in strength.
    fn tone(midi: f64, t: f64) -> f32 {
        let f = 440.0 * 2f64.powf((midi - 69.0) / 12.0);
        let w = std::f64::consts::TAU * f * t;
        (0.5 * w.sin() + 0.3 * (2.0 * w).sin() + 0.15 * (3.0 * w).sin() + 0.08 * (4.0 * w).sin()) as f32
    }

    /// Notes `(start s, length s, midi)` in a recording of `len` s; each note fades in over 15 ms and out over
    /// 10 ms. Notes that touch are slurred: the pitch moves with no gap (the phase is kept).
    fn play(notes: &[(f64, f64, f64)], len: f64) -> Vec<f32> {
        let n = (len * RATE as f64) as usize;
        let mut x = vec![0.0f32; n];
        for &(s, l, m) in notes {
            let (a, b) = ((s * RATE as f64) as usize, ((s + l) * RATE as f64) as usize);
            for (i, v) in x.iter_mut().enumerate().take(b.min(n)).skip(a) {
                let t = i as f64 / RATE as f64;
                let env = ((t - s) / 0.015).min(1.0).min((s + l - t) / 0.01).max(0.0);
                *v += 0.5 * env as f32 * tone(m, t);
            }
        }
        x
    }

    fn starts(kind: Kind, x: &[f32], onsets: &[f64]) -> Vec<(f64, f64)> {
        let ons: Vec<u64> = onsets.iter().map(|t| (t * RATE as f64) as u64).collect();
        track(kind, &mut Spectra::new(), x, RATE, &ons)
            .iter()
            .map(|s| (s.at as f64 / RATE as f64, s.midi))
            .collect()
    }

    #[test]
    fn settings_cover_each_horn_s_range() {
        // (the lowest note each plays, concert: alto D-flat 3, tenor A-flat 2, trumpet E3, trombone E2)
        for (kind, low) in [
            (Kind::AltoSax, 49),
            (Kind::TenorSax, 44),
            (Kind::Trumpet, 52),
            (Kind::Trombone, 40),
        ] {
            let s = Settings::for_kind(kind);
            let hz = 440.0 * 2f64.powf((low as f64 - 69.0) / 12.0);
            assert!(s.fmin < hz * 0.95, "{kind:?}");
            assert!(s.window_len(RATE) as f64 >= 2.5 * RATE as f64 / s.fmin - 1.0);
        }
    }

    #[test]
    fn a_held_note_reads_as_itself() {
        let x = play(&[(0.1, 0.6, 62.0)], 0.8);
        let s = Settings::for_kind(Kind::Trumpet);
        let m = note_after(
            &mut Spectra::new(),
            &x,
            RATE,
            (0.1 * RATE as f64) as usize,
            x.len(),
            &s,
        )
        .unwrap();
        assert!((m - 62.0).abs() < 0.1, "{m}");
        assert!(note_after(&mut Spectra::new(), &vec![0.0; 9600], RATE, 0, 9600, &s).is_none());
    }

    #[test]
    fn tongued_notes_each_start_once() {
        let notes = [
            (0.2, 0.35, 58.0),
            (0.6, 0.35, 60.0),
            (1.0, 0.35, 62.0),
            (1.4, 0.35, 63.0),
        ];
        let x = play(&notes, 2.0);
        let got = starts(Kind::AltoSax, &x, &[]);
        assert_eq!(got.len(), 4, "{got:?}");
        for ((t, m), &(s, _, want)) in got.iter().zip(&notes) {
            assert!((m - want).abs() < 0.2, "{m} for {want}");
            assert!((t - s).abs() < 0.04, "{t} for {s}");
        }
    }

    #[test]
    fn slurred_notes_are_found_by_pitch_alone() {
        // (no gap and no rise in level: a level detector hears nothing)
        let notes = [(0.2, 0.4, 48.0), (0.6, 0.4, 50.0), (1.0, 0.4, 52.0)];
        let x = play(&notes, 1.6);
        let got = starts(Kind::Trombone, &x, &[]);
        assert_eq!(got.len(), 3, "{got:?}");
        for ((t, m), &(s, _, want)) in got.iter().zip(&notes) {
            assert!((m - want).abs() < 0.2, "{m} for {want}");
            assert!((t - s).abs() < 0.06, "{t} for {s}");
        }
    }

    #[test]
    fn a_repeated_note_needs_a_gap_or_an_attack() {
        // the same note three times, tongued with short gaps
        let notes = [(0.2, 0.3, 60.0), (0.55, 0.3, 60.0), (0.9, 0.3, 60.0)];
        let got = starts(Kind::Trumpet, &play(&notes, 1.4), &[]);
        assert_eq!(got.len(), 3, "{got:?}");
        // one long note is one start, and a level-detector start in its middle with no change makes a new one
        let x = play(&[(0.2, 1.0, 60.0)], 1.4);
        assert_eq!(starts(Kind::Trumpet, &x, &[]).len(), 1);
        let got = starts(Kind::Trumpet, &x, &[0.2, 0.7]);
        assert_eq!(got.len(), 2, "{got:?}");
        assert!((got[1].0 - 0.7).abs() < 0.03, "{got:?}");
    }

    #[test]
    fn a_scoop_into_a_note_is_not_a_note() {
        // 30 ms a semitone flat, then the note
        let x = play(&[(0.2, 0.03, 59.0), (0.23, 0.5, 60.0)], 1.0);
        let got = starts(Kind::Trumpet, &x, &[]);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!((got[0].1 - 60.0).abs() < 0.2);
        assert!((got[0].0 - 0.2).abs() < 0.05, "{got:?}");
    }

    #[test]
    fn silence_and_hiss_are_not_notes() {
        let mut seed = 1u32;
        let x: Vec<f32> = (0..RATE as usize)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed as f32 / u32::MAX as f32 - 0.5) * 0.001
            })
            .collect();
        assert!(starts(Kind::AltoSax, &x, &[]).is_empty());
        assert!(starts(Kind::AltoSax, &vec![0.0; RATE as usize], &[]).is_empty());
    }

    #[test]
    fn a_note_is_right_within_a_quarter_tone_or_an_octave_off() {
        assert!(is_note(60, 60.3));
        assert!(is_note(60, 72.1));
        assert!(is_note(60, 47.8));
        assert!(!is_note(60, 60.5));
        assert!(!is_note(60, 61.0));
        assert!(!is_note(60, 67.0));
    }

    #[test]
    fn starts_go_to_the_nearest_note_in_its_window() {
        let times = [1.0, 1.5, 2.0, 3.0];
        let expected = [60, 62, 64, 65];
        let h = |t, m| Heard { t, midi: m };
        let heard = [
            h(1.02, Some(60.1)),
            // a breath before the second note, then the note
            h(1.45, None),
            h(1.53, Some(62.0)),
            // the third note played wrong
            h(2.01, Some(66.0)),
            // too far from any note
            h(2.5, Some(64.0)),
        ];
        let m = match_notes(&times, &expected, &heard, |_| 0.2);
        assert!(m[0].right && m[0].starts == 1);
        assert!((m[0].dt.unwrap() - 0.02).abs() < 1e-9);
        assert!(m[1].right && m[1].starts == 2);
        assert!((m[1].dt.unwrap() - 0.03).abs() < 1e-9);
        assert!(!m[2].right && m[2].heard == Some(66.0));
        assert_eq!(m[3], NoteMatch::default());
    }
}
