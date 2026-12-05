//! Instrument sounds for the synth (new in this fork, plan item 14): a part's notes played through a General MIDI
//! sound set (an .sf2 file; GeneralUser GS unless the person picks another) with `rustysynth`, in place of the
//! plucked string. A piano part sounds like a piano, a sax part like a sax.
//!
//! Each string of a part is a MIDI channel of its own (skipping the tenth, which is drums), so a bend or a slide
//! moves only the note on its string, as on a guitar, and a new note on a string ends the one before it. A note
//! lasts its sustain, or when it has none until the next note on its string (at most a second). Bends and slides
//! are pitch bends, with the bend range set to `BEND_RANGE` half steps.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use qrs_formats::model::Techs;
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};

use crate::synth::{SynthNote, finish_part, note_pitch};
use crate::tone::ToneParams;

/// Half steps a pitch bend reaches at its end (set on every channel): a bend or a slide of up to two octaves.
pub const BEND_RANGE: i32 = 24;
/// Seconds between pitch-bend steps in a bend or a slide.
const BEND_STEP: f64 = 0.01;
/// A note with no sustain rings until the next note on its string, but no longer than this, and no shorter than
/// `SHORTEST`.
const LONGEST: f64 = 1.0;
const SHORTEST: f64 = 0.12;

/// A sound for a part: the plucked string built into the synth, a General MIDI program (0 to 127, bank 0), or the
/// grand piano (a sampled grand in a sound set of its own, `GRAND_PROGRAM` there; the General MIDI piano until
/// that set is on the computer).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sound {
    #[default]
    Pluck,
    Gm(u8),
    Grand,
}

/// The grand piano's program in its own sound set, and the General MIDI piano that stands in for it.
pub const GRAND_PROGRAM: u8 = 0;

/// The sounds offered for a part, in the order the list shows them, with their names.
pub const OFFERED: [(Sound, &str); 25] = [
    (Sound::Pluck, "Plucked string (built in)"),
    (Sound::Grand, "Grand piano"),
    (Sound::Gm(0), "Piano"),
    (Sound::Gm(4), "Electric piano"),
    (Sound::Gm(16), "Organ"),
    (Sound::Gm(11), "Vibraphone"),
    (Sound::Gm(24), "Nylon guitar"),
    (Sound::Gm(25), "Steel guitar"),
    (Sound::Gm(26), "Jazz guitar"),
    (Sound::Gm(27), "Clean electric guitar"),
    (Sound::Gm(29), "Overdriven guitar"),
    (Sound::Gm(32), "Upright bass"),
    (Sound::Gm(33), "Electric bass"),
    (Sound::Gm(35), "Fretless bass"),
    (Sound::Gm(40), "Violin"),
    (Sound::Gm(42), "Cello"),
    (Sound::Gm(48), "Strings"),
    (Sound::Gm(56), "Trumpet"),
    (Sound::Gm(57), "Trombone"),
    (Sound::Gm(64), "Soprano sax"),
    (Sound::Gm(65), "Alto sax"),
    (Sound::Gm(66), "Tenor sax"),
    (Sound::Gm(67), "Baritone sax"),
    (Sound::Gm(71), "Clarinet"),
    (Sound::Gm(73), "Flute"),
];

impl Sound {
    /// What the person sees: its name in `OFFERED`, else "Sound 42" (one set in config.json by hand).
    pub fn name(self) -> String {
        OFFERED
            .iter()
            .find(|(s, _)| *s == self)
            .map(|(_, n)| n.to_string())
            .unwrap_or_else(|| match self {
                Sound::Pluck => "Plucked string".into(),
                Sound::Gm(p) => format!("Sound {p}"),
                Sound::Grand => "Grand piano".into(),
            })
    }

    /// As config.json keeps it: "pluck", "gm:65", or "grand".
    pub fn key(self) -> String {
        match self {
            Sound::Pluck => "pluck".into(),
            Sound::Gm(p) => format!("gm:{p}"),
            Sound::Grand => "grand".into(),
        }
    }

    pub fn from_key(s: &str) -> Option<Sound> {
        match s.trim() {
            "pluck" => Some(Sound::Pluck),
            "grand" => Some(Sound::Grand),
            k => k
                .strip_prefix("gm:")
                .and_then(|p| p.parse::<u8>().ok())
                .filter(|p| *p < 128)
                .map(Sound::Gm),
        }
    }

    /// A piano as a part's name gives it (the General MIDI piano): the one the grand piano takes the place of.
    pub fn is_plain_piano(self) -> bool {
        self == Sound::Gm(0)
    }

    /// The General MIDI program that plays this sound from the main sound set (the grand piano's stand-in is the
    /// piano). None: the plucked string.
    pub fn gm_program(self) -> Option<u8> {
        match self {
            Sound::Pluck => None,
            Sound::Gm(p) => Some(p),
            Sound::Grand => Some(0),
        }
    }

    /// A guitar sound, played through the guitar tone (the plucked string, or a General MIDI guitar).
    pub fn is_guitar(self) -> bool {
        matches!(self, Sound::Pluck | Sound::Gm(24..=31))
    }
}

/// The sound a part starts with, from its name and its kind ("guitar", "bass", "piano", "keys", ...): a piano part
/// gets the piano, a sax part a sax, a bass part the electric bass. A guitar part, and anything not recognised,
/// keeps the plucked string (it goes through your guitar tone).
pub fn default_for(name: &str, kind: &str) -> Sound {
    let s = format!(" {} {} ", name, kind).to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| s.contains(w));
    let gm = |p| Sound::Gm(p);
    if has(&["electric piano", "e. piano", "e.piano", "rhodes", "wurl"]) {
        gm(4)
    } else if has(&["organ", "hammond"]) {
        gm(16)
    } else if has(&[
        "piano",
        "keys",
        "keyboard",
        " rh ",
        " lh ",
        "right hand",
        "left hand",
        "comp ",
    ]) {
        gm(0)
    } else if has(&["vibe", "vibraphone"]) {
        gm(11)
    } else if has(&["soprano sax"]) {
        gm(64)
    } else if has(&["tenor"]) {
        gm(66)
    } else if has(&["bari"]) {
        gm(67)
    } else if has(&["sax", "alto"]) {
        gm(65)
    } else if has(&["trumpet", "cornet", "flugel"]) {
        gm(56)
    } else if has(&["trombone"]) {
        gm(57)
    } else if has(&["clarinet"]) {
        gm(71)
    } else if has(&["flute"]) {
        gm(73)
    } else if has(&["violin", "fiddle"]) {
        gm(40)
    } else if has(&["cello"]) {
        gm(42)
    } else if has(&["upright", "double bass", "contrabass", "acoustic bass"]) {
        gm(32)
    } else if has(&["fretless"]) {
        gm(35)
    } else if has(&["bass"]) {
        gm(33)
    } else {
        Sound::Pluck
    }
}

/// A sound set: an .sf2 file, read once.
#[derive(Clone)]
pub struct SoundSet {
    font: Arc<SoundFont>,
    pub path: PathBuf,
    /// Its own name for itself ("GeneralUser GS v2.0.3"), else the file's name.
    pub name: String,
}

impl std::fmt::Debug for SoundSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoundSet")
            .field("path", &self.path)
            .field("name", &self.name)
            .finish()
    }
}

impl SoundSet {
    /// Read an .sf2 file. Takes a second or so for one of 30 MB: off the UI thread.
    pub fn load(path: &Path) -> Result<SoundSet, String> {
        let file = std::fs::File::open(path).map_err(|e| format!("couldn't open {}: {e}", path.display()))?;
        let mut r = std::io::BufReader::new(file);
        let font = SoundFont::new(&mut r)
            .map_err(|e| format!("{} isn't a sound set this app can read ({e})", path.display()))?;
        let own = font.get_info().get_bank_name().trim().to_string();
        let name = if own.is_empty() {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            own
        };
        Ok(SoundSet {
            font: Arc::new(font),
            path: path.to_path_buf(),
            name,
        })
    }

    /// The sound set as read, for a synthesizer of its own (`crate::backing`).
    pub fn font(&self) -> &Arc<SoundFont> {
        &self.font
    }

    /// It has this General MIDI program (bank 0).
    pub fn has(&self, program: u8) -> bool {
        self.font
            .get_presets()
            .iter()
            .any(|p| p.get_bank_number() == 0 && p.get_patch_number() == program as i32)
    }

    /// How many sounds it holds.
    pub fn len(&self) -> usize {
        self.font.get_presets().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A MIDI message at a sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ev {
    pub frame: usize,
    pub channel: u8,
    pub cmd: u8,
    pub d1: u8,
    pub d2: u8,
}

/// The MIDI channel of a string: one each, skipping the drums' (the tenth, 9 counted from 0).
pub fn channel_of(string: i32) -> u8 {
    let s = string.clamp(0, 14) as u8;
    if s >= 9 { s + 1 } else { s }
}

/// A pitch bend of `semis` half steps as its two data bytes (least significant first).
pub fn bend_bytes(semis: f64) -> (u8, u8) {
    let v = (8192.0 + semis / BEND_RANGE as f64 * 8192.0)
        .round()
        .clamp(0.0, 16383.0) as u16;
    ((v & 0x7f) as u8, (v >> 7) as u8)
}

/// The MIDI messages that play `notes` with `program`, chart time t at sample (t + offset) x rate, in time order.
pub fn events(notes: &[SynthNote], opens: &[i32], program: u8, offset: f64, rate: u32) -> Vec<Ev> {
    let rf = rate as f64;
    let at = |t: f64| ((t + offset) * rf).max(0.0).round() as usize;
    let mut sel: Vec<&SynthNote> = notes.iter().filter(|g| !g.tech.has(Techs::IGNORE)).collect();
    sel.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.string.cmp(&b.string)));
    let mut out = Vec::new();
    let mut ev = |frame, channel, cmd, d1, d2| {
        out.push(Ev {
            frame,
            channel,
            cmd,
            d1,
            d2,
        })
    };
    // each channel used: its sound, its bend range (RPN 0), then the RPN closed
    let mut channels: Vec<u8> = sel.iter().map(|g| channel_of(g.string)).collect();
    channels.sort_unstable();
    channels.dedup();
    for &c in &channels {
        ev(0, c, 0xC0, program, 0);
        for (cc, v) in [
            (0x65, 0),
            (0x64, 0),
            (0x06, BEND_RANGE as u8),
            (0x26, 0),
            (0x65, 127),
            (0x64, 127),
        ] {
            ev(0, c, 0xB0, cc, v);
        }
    }
    for (i, g) in sel.iter().enumerate() {
        if g.t + offset < 0.0 && g.t + g.sus.max(SHORTEST) + offset < 0.0 {
            continue;
        }
        let c = channel_of(g.string);
        let key = note_pitch(g, opens).round().clamp(0.0, 127.0) as u8;
        // until the next note on this string
        let next = sel[i + 1..]
            .iter()
            .find(|h| h.string == g.string && h.t > g.t)
            .map(|h| h.t);
        let mut len = if g.sus > 0.05 {
            g.sus
        } else {
            next.map_or(LONGEST, |n| n - g.t).clamp(SHORTEST, LONGEST)
        };
        let mut vel = 96u8;
        if g.tech.has(Techs::HAMMER_ON) || g.tech.has(Techs::PULL_OFF) || g.tech.has(Techs::TAP) {
            vel = 80;
        }
        if g.tech.has(Techs::ACCENT) {
            vel = 118;
        }
        if g.tech.has(Techs::PALM_MUTE) {
            vel = 72;
            len = len.min(SHORTEST);
        }
        if g.tech.has(Techs::FRET_HAND_MUTE) {
            vel = 48;
            len = len.min(0.06);
        }
        if let Some(n) = next {
            len = len.min((n - g.t - 0.005).max(0.01));
        }
        let (t0, t1) = (g.t, g.t + len);
        // the bend back to the middle before the note, then the note
        let (l, m) = bend_bytes(0.0);
        ev(at(t0), c, 0xE0, l, m);
        ev(
            at(t0),
            c,
            0xB0,
            0x01,
            if g.tech.has(Techs::VIBRATO) { 60 } else { 0 },
        );
        ev(at(t0), c, 0x90, key, vel);
        // a bend: up to its height in its first tenth of a second (or third of the note), held
        let rise = (len / 3.0).min(0.1);
        let slide = (g.slide_to >= 0 && g.slide_to != g.fret).then(|| (g.slide_to - g.fret) as f64);
        let mut t = t0 + BEND_STEP;
        while t < t1 && (g.bend > 0.0 || slide.is_some()) {
            let mut semis = 0.0;
            if g.bend > 0.0 {
                semis += g.bend * ((t - t0) / rise.max(BEND_STEP)).min(1.0);
            }
            if let Some(d) = slide {
                // a slide goes fret by fret over the note's last two thirds
                let from = t0 + len / 3.0;
                if t > from {
                    semis += (d * ((t - from) / (t1 - from)).min(1.0)).round_ties_even();
                }
            }
            let (l, m) = bend_bytes(semis);
            ev(at(t), c, 0xE0, l, m);
            t += BEND_STEP;
        }
        ev(at(t1), c, 0x80, key, 0);
    }
    out.sort_by_key(|e| e.frame);
    out
}

/// A whole part played with `program` from `set`, like `synth::render_part`: mono at `rate`, `frames` long, chart
/// time t at sample (t + offset) x rate, its peak at 0.35, through `tone` (a guitar sound only; others dry).
/// `progress` counts to 1000. None if cancelled, or when `set` can't be played.
#[allow(clippy::too_many_arguments)]
pub fn render_part(
    notes: &[SynthNote],
    opens: &[i32],
    set: &SoundSet,
    program: u8,
    tone: Option<ToneParams>,
    rate: u32,
    frames: usize,
    offset: f64,
    cancel: &AtomicBool,
    progress: &AtomicU32,
) -> Option<Vec<f32>> {
    let settings = SynthesizerSettings::new(rate as i32);
    let mut synth = Synthesizer::new(&set.font, &settings).ok()?;
    let evs = events(notes, opens, program, offset, rate);
    let block = synth.get_block_size().max(1);
    let (mut left, mut right) = (vec![0.0f32; block], vec![0.0f32; block]);
    let mut buf = vec![0.0f32; frames];
    let mut next = 0;
    let mut pos = 0;
    while pos < frames {
        if (pos / block) % 4096 == 0 {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            progress.store(
                (pos as u64 * 990 / frames.max(1) as u64) as u32,
                Ordering::Relaxed,
            );
        }
        while let Some(e) = evs.get(next).filter(|e| e.frame <= pos) {
            synth.process_midi_message(e.channel as i32, e.cmd as i32, e.d1 as i32, e.d2 as i32);
            next += 1;
        }
        let n = block.min(frames - pos);
        synth.render(&mut left[..n], &mut right[..n]);
        for k in 0..n {
            buf[pos + k] = 0.5 * (left[k] + right[k]);
        }
        pos += n;
    }
    let tone = if Sound::Gm(program).is_guitar() {
        tone
    } else {
        None
    };
    finish_part(buf, rate, tone, cancel, progress)
}

/// A sound set made in a few lines for tests: one sound, a sine at A440 (General MIDI program `program`), named
/// `name`. Real sets are tens of megabytes; this is a couple of kilobytes and has nobody's samples in it.
pub fn tiny_sf2(name: &str, program: u16) -> Vec<u8> {
    fn chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        v.extend((data.len() as u32).to_le_bytes());
        v.extend(data);
        if data.len() % 2 == 1 {
            v.push(0);
        }
        v
    }
    fn list(kind: &[u8; 4], parts: &[Vec<u8>]) -> Vec<u8> {
        let mut data = kind.to_vec();
        for p in parts {
            data.extend(p);
        }
        chunk(b"LIST", &data)
    }
    fn name20(s: &str) -> Vec<u8> {
        let mut v = s.as_bytes().to_vec();
        v.resize(20, 0);
        v
    }
    let u16s = |xs: &[u16]| xs.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let u32s = |xs: &[u32]| xs.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    // a sine at 440 Hz sampled at 44 kHz: exactly 100 samples a cycle, so a loop of whole cycles doesn't click
    let n = 1000u32;
    let mut smpl: Vec<u8> = (0..n)
        .flat_map(|i| ((((i as f64) * std::f64::consts::TAU / 100.0).sin() * 12000.0) as i16).to_le_bytes())
        .collect();
    smpl.extend(vec![0u8; 46 * 2]);
    let mut text = name.as_bytes().to_vec();
    text.push(0);
    // (an even length: a reader may not skip the pad byte after an odd-sized chunk)
    if text.len() % 2 == 1 {
        text.push(0);
    }
    let info = list(
        b"INFO",
        &[
            chunk(b"ifil", &u16s(&[2, 1])),
            chunk(b"isng", b"EMU8000\0"),
            chunk(b"INAM", &text),
        ],
    );
    let sdta = list(b"sdta", &[chunk(b"smpl", &smpl)]);
    let mut phdr = name20("Sine");
    phdr.extend(u16s(&[program, 0, 0]));
    phdr.extend(u32s(&[0, 0, 0]));
    phdr.extend(name20("EOP"));
    phdr.extend(u16s(&[0, 0, 1]));
    phdr.extend(u32s(&[0, 0, 0]));
    let mut inst = name20("Sine");
    inst.extend(u16s(&[0]));
    inst.extend(name20("EOI"));
    inst.extend(u16s(&[1]));
    let mut shdr = name20("Sine");
    shdr.extend(u32s(&[0, n, 100, n, 44000]));
    shdr.extend([69u8, 0]);
    shdr.extend(u16s(&[0, 1]));
    shdr.extend(name20("EOS"));
    shdr.extend(vec![0u8; 26]);
    let pdta = list(
        b"pdta",
        &[
            chunk(b"phdr", &phdr),
            chunk(b"pbag", &u16s(&[0, 0, 1, 0])),
            chunk(b"pmod", &[0u8; 10]),
            // the preset's one generator: its instrument (41), then the closing record
            chunk(b"pgen", &u16s(&[41, 0, 0, 0])),
            chunk(b"inst", &inst),
            chunk(b"ibag", &u16s(&[0, 0, 2, 0])),
            chunk(b"imod", &[0u8; 10]),
            // looped (54 = 1), its sample (53, last), then the closing record
            chunk(b"igen", &u16s(&[54, 1, 53, 0, 0, 0])),
            chunk(b"shdr", &shdr),
        ],
    );
    let mut body = b"sfbk".to_vec();
    body.extend(info);
    body.extend(sdta);
    body.extend(pdta);
    chunk(b"RIFF", &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(t: f64, string: i32, fret: i32, sus: f64) -> SynthNote {
        SynthNote {
            t,
            string,
            fret,
            sus,
            tech: Techs::NONE,
            slide_to: -1,
            bend: 0.0,
            in_chord: false,
        }
    }

    const OPENS: [i32; 6] = [40, 45, 50, 55, 59, 64];

    #[test]
    fn a_part_gets_a_sound_from_its_name_and_kind() {
        assert_eq!(default_for("Piano RH (concert)", "piano"), Sound::Gm(0));
        assert_eq!(default_for("Piano LH", ""), Sound::Gm(0));
        assert_eq!(default_for("Keys", "keys"), Sound::Gm(0));
        assert_eq!(default_for("Rhodes", "keys"), Sound::Gm(4));
        assert_eq!(default_for("Tenor Sax", "notation"), Sound::Gm(66));
        assert_eq!(default_for("Alto", "notation"), Sound::Gm(65));
        assert_eq!(default_for("Saxophone", ""), Sound::Gm(65));
        assert_eq!(default_for("Trumpet (Bb)", "notation"), Sound::Gm(56));
        assert_eq!(default_for("Bass", "bass"), Sound::Gm(33));
        assert_eq!(default_for("Upright Bass", "bass"), Sound::Gm(32));
        // a guitar part, and anything else, keeps the plucked string through the guitar tone
        assert_eq!(default_for("Lead", "guitar"), Sound::Pluck);
        assert_eq!(default_for("Rhythm 2", "guitar"), Sound::Pluck);
        assert_eq!(default_for("Combo", ""), Sound::Pluck);
    }

    #[test]
    fn a_sound_is_kept_by_its_key() {
        for (s, _) in OFFERED {
            assert_eq!(Sound::from_key(&s.key()), Some(s));
        }
        assert_eq!(Sound::from_key("gm:128"), None);
        assert_eq!(Sound::from_key("piano"), None);
        assert_eq!(Sound::Gm(65).name(), "Alto sax");
        assert_eq!(Sound::Gm(100).name(), "Sound 100");
        assert!(Sound::Pluck.is_guitar() && Sound::Gm(27).is_guitar() && !Sound::Gm(0).is_guitar());
    }

    #[test]
    fn each_string_has_a_channel_and_the_drums_one_is_skipped() {
        let chans: Vec<u8> = (0..12).map(channel_of).collect();
        assert_eq!(chans, [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12]);
        assert_eq!(bend_bytes(0.0), (0, 64));
        assert_eq!(bend_bytes(BEND_RANGE as f64), (127, 127));
        assert_eq!(bend_bytes(-(BEND_RANGE as f64)), (0, 0));
    }

    fn ons(evs: &[Ev]) -> Vec<(usize, u8, u8)> {
        evs.iter()
            .filter(|e| e.cmd == 0x90)
            .map(|e| (e.frame, e.channel, e.d1))
            .collect()
    }
    fn offs(evs: &[Ev]) -> Vec<(usize, u8, u8)> {
        evs.iter()
            .filter(|e| e.cmd == 0x80)
            .map(|e| (e.frame, e.channel, e.d1))
            .collect()
    }

    #[test]
    fn notes_become_midi_on_their_strings_channels_in_time() {
        let rate = 1000;
        // an A on the low E string, a chord of two, a note with a sustain
        let notes = [
            note(0.0, 0, 5, 0.0),
            note(0.5, 1, 2, 0.0),
            note(0.5, 2, 2, 0.0),
            note(1.0, 0, 7, 0.4),
        ];
        let evs = events(&notes, &OPENS, 65, 0.25, rate);
        // the sound and the bend range on each channel used, first
        let progs: Vec<u8> = evs.iter().filter(|e| e.cmd == 0xC0).map(|e| e.channel).collect();
        assert_eq!(progs, [0, 1, 2]);
        assert!(
            evs.iter()
                .filter(|e| e.cmd == 0xC0)
                .all(|e| e.d1 == 65 && e.frame == 0)
        );
        // each note at (t + offset) x rate, its pitch the open string plus the fret
        assert_eq!(
            ons(&evs),
            [(250, 0, 45), (750, 1, 47), (750, 2, 52), (1250, 0, 47)]
        );
        // with no sustain it rings until the next note on its string (just before it), or a second at most;
        // with one, its sustain
        assert_eq!(
            offs(&evs),
            [(1245, 0, 45), (1650, 0, 47), (1750, 1, 47), (1750, 2, 52)]
        );
        assert!(evs.windows(2).all(|w| w[0].frame <= w[1].frame));
    }

    #[test]
    fn a_bend_and_a_slide_are_pitch_bends_on_their_string_only() {
        let rate = 1000;
        let mut bent = note(0.0, 3, 7, 0.5);
        bent.bend = 1.0;
        let mut slid = note(0.0, 4, 5, 0.6);
        slid.slide_to = 7;
        let evs = events(&[bent, slid], &OPENS, 0, 0.0, rate);
        let bends = |c: u8| -> Vec<f64> {
            evs.iter()
                .filter(|e| e.cmd == 0xE0 && e.channel == c)
                .map(|e| ((e.d1 as i32 | (e.d2 as i32) << 7) - 8192) as f64 / 8192.0 * BEND_RANGE as f64)
                .collect()
        };
        // the bend rises to a half step within a tenth of a second and stays there
        let b = bends(3);
        assert!((b.last().unwrap() - 1.0).abs() < 0.01);
        assert!(b.iter().all(|v| *v <= 1.0 + 1e-9));
        // the slide goes fret by fret to two frets up, only on its own string
        let s = bends(4);
        assert_eq!(s.first().copied(), Some(0.0));
        assert!((s.last().unwrap() - 2.0).abs() < 0.01);
        assert!(s.iter().all(|v| (v - v.round()).abs() < 0.01));
    }

    #[test]
    fn muted_and_ignored_notes() {
        let mut muted = note(0.0, 0, 0, 0.0);
        muted.tech.insert(Techs::FRET_HAND_MUTE);
        let mut skipped = note(0.5, 1, 0, 0.0);
        skipped.tech.insert(Techs::IGNORE);
        let evs = events(&[muted, skipped], &OPENS, 0, 0.0, 1000);
        assert_eq!(ons(&evs).len(), 1);
        let on = evs.iter().find(|e| e.cmd == 0x90).unwrap();
        assert!(on.d2 < 64);
        assert_eq!(offs(&evs), [(60, 0, 40)]);
    }

    fn tiny(dir: &std::path::Path, name: &str, program: u16) -> std::path::PathBuf {
        let p = dir.join(format!("{name}.sf2"));
        std::fs::write(&p, tiny_sf2(name, program)).unwrap();
        p
    }

    #[test]
    fn a_sound_set_is_read_and_plays_a_part() {
        let dir = std::env::temp_dir().join(format!("qrs-gm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let set = SoundSet::load(&tiny(&dir, "Tiny Sine", 0)).unwrap();
        assert_eq!(
            (set.name.as_str(), set.len(), set.has(0), set.has(65)),
            ("Tiny Sine", 1, true, false)
        );
        // an A at 440 Hz (the A string, open at A2, at its 24th fret) for half a second, from 0.1 s
        let rate = 44100;
        let notes = [note(0.0, 1, 24, 0.5)];
        let (cancel, progress) = (AtomicBool::new(false), AtomicU32::new(0));
        let out = render_part(
            &notes,
            &OPENS,
            &set,
            0,
            None,
            rate,
            rate as usize,
            0.1,
            &cancel,
            &progress,
        )
        .unwrap();
        assert_eq!(out.len(), rate as usize);
        assert_eq!(progress.load(Ordering::Relaxed), 1000);
        let rms = |a: usize, b: usize| (out[a..b].iter().map(|v| v * v).sum::<f32>() / (b - a) as f32).sqrt();
        // silent before the note, sounding during it
        assert!(rms(0, 4000) < 1e-4, "before: {}", rms(0, 4000));
        assert!(rms(8000, 20000) > 0.05, "during: {}", rms(8000, 20000));
        // its pitch: about 440 zero crossings upward a second
        let seg = &out[8000..30000];
        let ups = seg.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64;
        let hz = ups / (seg.len() as f64 / rate as f64);
        assert!((hz - 440.0).abs() < 10.0, "{hz} Hz");
        // a cancelled render gives nothing
        cancel.store(true, Ordering::Relaxed);
        assert!(
            render_part(
                &notes,
                &OPENS,
                &set,
                0,
                None,
                rate,
                rate as usize,
                0.1,
                &cancel,
                &progress
            )
            .is_none()
        );
        // a file that isn't a sound set is refused, with its name
        let bad = dir.join("notes.sf2");
        std::fs::write(&bad, b"not a sound set").unwrap();
        assert!(SoundSet::load(&bad).unwrap_err().contains("notes.sf2"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The by-ear check (task 5.2): a piano part, a sax part and a bass part rendered with GeneralUser GS beside the
    /// plucked string, as WAV files to listen to.
    /// QRS_SF2=/path/GeneralUser-GS.sf2 QRS_OUT=/some/dir cargo test -p qrs-audio by_ear -- --ignored
    #[test]
    #[ignore]
    fn by_ear() {
        let set = SoundSet::load(std::path::Path::new(&std::env::var("QRS_SF2").unwrap())).unwrap();
        let out = std::path::PathBuf::from(std::env::var("QRS_OUT").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        let rate = 44100u32;
        // Ode to Joy's first phrase (E E F G G F E D C C D E E D D) on a made-up neck: the B string at 59, 0.4 s a beat
        let line = [64, 64, 65, 67, 67, 65, 64, 62, 60, 60, 62, 64, 64, 62, 62];
        let melody: Vec<SynthNote> = line
            .iter()
            .enumerate()
            .map(|(i, p)| note(i as f64 * 0.4, 4, p - 59, 0.38))
            .collect();
        // the same two octaves down on a bass's E string (E1 at 28)
        let bass_opens = [28, 33, 38, 43];
        let low: Vec<SynthNote> = line
            .iter()
            .enumerate()
            .map(|(i, p)| note(i as f64 * 0.4, 0, p - 24 - 28, 0.38))
            .collect();
        let frames = (rate as f64 * 7.0) as usize;
        let (c, p) = (AtomicBool::new(false), AtomicU32::new(0));
        let write = |name: &str, mono: &[f32]| {
            let path = out.join(format!("{name}.wav"));
            let mut w = Vec::new();
            let data: Vec<u8> = mono
                .iter()
                .flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
                .collect();
            w.extend(b"RIFF");
            w.extend((36 + data.len() as u32).to_le_bytes());
            w.extend(b"WAVEfmt ");
            w.extend(16u32.to_le_bytes());
            w.extend(1u16.to_le_bytes());
            w.extend(1u16.to_le_bytes());
            w.extend(rate.to_le_bytes());
            w.extend((rate * 2).to_le_bytes());
            w.extend(2u16.to_le_bytes());
            w.extend(16u16.to_le_bytes());
            w.extend(b"data");
            w.extend((data.len() as u32).to_le_bytes());
            w.extend(data);
            std::fs::write(&path, w).unwrap();
            println!("{}", path.display());
        };
        for (name, notes, prog) in [
            ("piano", &melody, 0u8),
            ("alto-sax", &melody, 65),
            ("bass", &low, 33),
        ] {
            let opens: &[i32] = if prog == 33 { &bass_opens } else { &OPENS };
            let v = render_part(notes, opens, &set, prog, None, rate, frames, 0.2, &c, &p).unwrap();
            write(name, &v);
            let pl =
                crate::synth::render_part(notes, opens, prog == 33, None, rate, frames, 0.2, &c, &p).unwrap();
            write(&format!("{name}-plucked"), &pl);
        }
    }
}
