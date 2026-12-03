//! What the player plays (OpenSpec change `add-instrument-setups`, groups 3 and 4; new in this fork): the kind picked
//! on the setup's first page, where it is kept, and what the keys path keeps about a MIDI keyboard.
//!
//! config.json:
//! - `instrument_kind`: the kind last picked on the instrument page ("guitar", "piano", "trumpet"...). Only a piano
//!   is read from it: an audio instrument is kept per input as before (`input_cal[id].instrument`, which now also
//!   takes a horn's kind), so a guitar on one input and a bass on another still work. Absent in an older config: the
//!   input's own instrument is the kind, exactly as before.
//! - `keys_device`: the MIDI keyboard picked (its name as the system gives it); absent: the only one connected.
//! - `keys_range`: [lowest, highest] key (MIDI notes) of that keyboard; absent: a full 88-key piano.
//! - `keys_sound`: "keyboard" (its own sound, the default) or "app" (the app plays the keys pressed, once it can).
//! - `instrument_families`: a list of family keys offered ("strings", "keys", "mic"); absent: every family built in.
//! - `horn_keys`: per horn kind, the key its music is shown in, e.g. `{"alto_sax": "concert"}` ("concert", "bflat",
//!   "eflat"); absent: the horn's own key (E-flat for an alto sax, B-flat for a tenor sax and a trumpet, concert for
//!   the rest).

use qrs_instrument::{Families, Family, HornKey, Kind};
use qrs_library::Config;
use serde_json::{Value, json};

use crate::state::AppState;

pub const KIND_KEY: &str = "instrument_kind";
pub const DEVICE_KEY: &str = "keys_device";
pub const RANGE_KEY: &str = "keys_range";
pub const SOUND_KEY: &str = "keys_sound";
pub const FAMILIES_KEY: &str = "instrument_families";
pub const HORN_KEYS: &str = "horn_keys";

/// A full piano: A0 to C8.
pub const PIANO: (u8, u8) = crate::keyboard::PIANO;

/// The families offered in this run (config.json `instrument_families`).
pub fn families(cfg: &Config) -> Families {
    let list: Option<Vec<String>> = cfg
        .get(FAMILIES_KEY)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect());
    Families::from_config(list.as_deref())
}

/// The kind played, from config alone: a piano when the instrument page last picked one, else the input's kind
/// (`input`: the input listening now, by its id), else the setup's default. A family switched off reads as a guitar.
pub fn kind_of(cfg: &Config, input: Option<&str>) -> Kind {
    let picked = cfg.get(KIND_KEY).and_then(Value::as_str).map(Kind::parse);
    let k = match picked {
        Some(k) if k.family() == Family::Keys => k,
        _ => match input {
            Some(id) => crate::calibrate::load(cfg, id).played,
            None => crate::calibrate::default_kind(cfg),
        },
    };
    if families(cfg).offers(k.family()) {
        k
    } else {
        Kind::Guitar
    }
}

/// The kind played now.
pub fn kind(st: &AppState) -> Kind {
    let input = crate::calibrate::current_input(st).map(|(id, _)| id);
    kind_of(&st.config, input.as_deref())
}

/// Keep a kind picked on the instrument page: a piano by itself; an audio instrument as the default for inputs never
/// set and for the input listening now (`input`), as the first-time setup's Guitar / Bass did.
pub fn set_kind_in(cfg: &mut Config, input: Option<&str>, k: Kind) {
    cfg.set(KIND_KEY, k.key());
    if k.family() == Family::Keys {
        return;
    }
    cfg.set("instrument", json!(k.key()));
    if let Some(id) = input {
        let mut c = crate::calibrate::load(cfg, id);
        c.instrument = qrs_analysis::instrument::Instrument::from_kind(k).unwrap_or_default();
        c.played = k;
        crate::calibrate::save(cfg, id, &c);
    }
}

/// `set_kind_in` on the app's config, saved, and the input's analysis set for it.
pub fn set_kind(st: &mut AppState, k: Kind) {
    let input = crate::calibrate::current_input(st).map(|(id, _)| id);
    set_kind_in(&mut st.config, input.as_deref(), k);
    st.save_config();
    crate::calibrate::apply(st);
}

// -- a horn's key ------------------------------------------------------------------------------------------------

/// The key a horn's music is shown in: the one picked on its key page, else its own.
pub fn horn_key(cfg: &Config, kind: Kind) -> HornKey {
    cfg.get(HORN_KEYS)
        .and_then(|m| m.get(kind.key()))
        .and_then(Value::as_str)
        .and_then(HornKey::parse)
        .unwrap_or(HornKey::of(kind))
}

pub fn set_horn_key(cfg: &mut Config, kind: Kind, key: HornKey) {
    let mut m = cfg
        .get(HORN_KEYS)
        .cloned()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    m[kind.key()] = json!(key.key());
    cfg.set(HORN_KEYS, m);
}

/// How far the notes are written above the sound for what is played (semitones): a horn's in the key picked, 0
/// for the rest.
pub fn written_shift(cfg: &Config, kind: Kind) -> i32 {
    if kind.family() == Family::Mic {
        horn_key(cfg, kind).above_concert(kind)
    } else {
        kind.written_above_concert()
    }
}

// -- the MIDI keyboard -------------------------------------------------------------------------------------------

/// Which keyboard the setup reads, from those connected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// None is connected.
    None,
    /// This one: the only one, or the one picked before.
    One(String),
    /// Several, none picked yet: ask which.
    Ask(Vec<String>),
}

/// The keyboard to read: the one picked before when it is connected, else the only one, else ask.
pub fn pick(devices: &[String], saved: Option<&str>) -> Pick {
    if let Some(s) = saved
        && devices.iter().any(|d| d == s)
    {
        return Pick::One(s.to_string());
    }
    match devices {
        [] => Pick::None,
        [one] => Pick::One(one.clone()),
        many => Pick::Ask(many.to_vec()),
    }
}

pub fn saved_device(cfg: &Config) -> Option<String> {
    cfg.get(DEVICE_KEY).and_then(Value::as_str).map(str::to_string)
}

/// The keyboard's range as kept (None: not set, a full piano assumed).
pub fn saved_range(cfg: &Config) -> Option<(u8, u8)> {
    let a = cfg.get(RANGE_KEY)?.as_array()?;
    let n = |i: usize| a.get(i)?.as_u64().filter(|v| *v <= 127).map(|v| v as u8);
    let (lo, hi) = (n(0)?, n(1)?);
    (lo < hi).then_some((lo, hi))
}

/// The range to show and to check songs against: the one kept, else a full piano.
pub fn range(cfg: &Config) -> (u8, u8) {
    saved_range(cfg).unwrap_or(PIANO)
}

pub fn save_range(cfg: &mut Config, (lo, hi): (u8, u8)) {
    cfg.set(RANGE_KEY, json!([lo.min(hi), lo.max(hi)]));
}

/// How many keys a range has.
pub fn key_count((lo, hi): (u8, u8)) -> u32 {
    hi.abs_diff(lo) as u32 + 1
}

/// The range in words: "49 keys, C2 to C6".
pub fn range_words(r: (u8, u8)) -> String {
    format!(
        "{} keys, {} to {}",
        key_count(r),
        qrs_midi::note_name(r.0),
        qrs_midi::note_name(r.1)
    )
}

/// Learning the range: the lowest key pressed, then the highest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RangeLearn {
    pub low: Option<u8>,
    pub high: Option<u8>,
}

impl RangeLearn {
    /// A key went down. The first is the lowest; the next one that differs is the highest (the two swapped when
    /// pressed the other way round). Returns true when the range is complete.
    pub fn press(&mut self, note: u8) -> bool {
        match (self.low, self.high) {
            (None, _) => self.low = Some(note),
            (Some(lo), None) if note != lo => {
                self.low = Some(lo.min(note));
                self.high = Some(lo.max(note));
            }
            _ => {}
        }
        self.done().is_some()
    }

    pub fn done(&self) -> Option<(u8, u8)> {
        Some((self.low?, self.high?))
    }
}

/// What you hear when you press a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sound {
    /// The keyboard's own sound (its speakers or headphones).
    #[default]
    Keyboard,
    /// The app plays the keys pressed (kept for when the app can: the live-keys sound is another change).
    App,
}

impl Sound {
    pub fn key(self) -> &'static str {
        match self {
            Sound::Keyboard => "keyboard",
            Sound::App => "app",
        }
    }

    pub fn parse(s: &str) -> Sound {
        if s == "app" { Sound::App } else { Sound::Keyboard }
    }
}

pub fn sound(cfg: &Config) -> Sound {
    Sound::parse(cfg.get(SOUND_KEY).and_then(Value::as_str).unwrap_or(""))
}

pub fn set_sound(cfg: &mut Config, s: Sound) {
    cfg.set(SOUND_KEY, s.key());
}

/// Whether the app plays the keys you press itself. Not yet: the live-keys sound is a change of its own, so a
/// keyboard is heard on its own sound whatever was picked.
pub const APP_PLAYS_KEYS: bool = false;

/// The shortcuts the keys setup offers to map (the most used of `midikeys::ACTIONS`).
pub const SETUP_SHORTCUTS: [&str; 4] = ["play", "loop_section", "slower", "faster"];

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::default()
    }

    #[test]
    fn old_configs_play_what_they_played_and_a_piano_is_kept_by_itself() {
        // an older config: nothing new in it; the input's instrument is the kind, as before
        let mut c = cfg();
        assert_eq!(kind_of(&c, None), Kind::Guitar);
        c.set("instrument", "bass");
        assert_eq!(kind_of(&c, None), Kind::Bass);
        assert_eq!(kind_of(&c, Some("CoreAudio:x")), Kind::Bass);
        c.set(
            "input_cal",
            json!({"CoreAudio:x": {"trim_db": 0.0, "instrument": "bass5"}}),
        );
        assert_eq!(kind_of(&c, Some("CoreAudio:x")), Kind::Bass5);
        // a piano picked: kept by itself, the inputs' instruments untouched
        set_kind_in(&mut c, Some("CoreAudio:x"), Kind::Piano);
        assert_eq!(kind_of(&c, Some("CoreAudio:x")), Kind::Piano);
        assert_eq!(
            crate::calibrate::load(&c, "CoreAudio:x").instrument.key(),
            "bass5"
        );
        // back to an audio instrument: the input and the default follow
        set_kind_in(&mut c, Some("CoreAudio:x"), Kind::Trumpet);
        assert_eq!(kind_of(&c, Some("CoreAudio:x")), Kind::Trumpet);
        assert_eq!(kind_of(&c, Some("CoreAudio:other")), Kind::Trumpet);
        // (an older quickRS reads a horn's input as a guitar)
        assert_eq!(
            qrs_analysis::instrument::Instrument::parse(
                c.get("input_cal").unwrap()["CoreAudio:x"]["instrument"]
                    .as_str()
                    .unwrap()
            ),
            qrs_analysis::instrument::Instrument::Guitar
        );
        set_kind_in(&mut c, Some("CoreAudio:x"), Kind::Guitar);
        assert_eq!(kind_of(&c, Some("CoreAudio:x")), Kind::Guitar);
        assert_eq!(kind_of(&c, None), Kind::Guitar);
    }

    /// The bug Nate hit (2026-12-02): an audio device named like an instrument is only a device. With guitar picked
    /// on a USB device called "Digital Piano", the instrument stays a guitar.
    #[test]
    fn a_device_named_like_an_instrument_is_only_a_device() {
        let mut c = cfg();
        let id = "CoreAudio:Digital Piano";
        set_kind_in(&mut c, Some(id), Kind::Guitar);
        assert_eq!(kind_of(&c, Some(id)), Kind::Guitar);
        let w = crate::setup_words::input_card(Kind::Guitar);
        assert_eq!(w.heading, "GUITAR INPUT");
        assert!(!w.heading.contains("Digital Piano") && !w.help.contains("Digital Piano"));
    }

    #[test]
    fn a_horn_s_key_is_its_own_until_another_is_picked() {
        let mut c = cfg();
        assert_eq!(horn_key(&c, Kind::AltoSax), HornKey::EFlat);
        assert_eq!(written_shift(&c, Kind::AltoSax), 9);
        assert_eq!(written_shift(&c, Kind::TenorSax), 14);
        assert_eq!(written_shift(&c, Kind::Trombone), 0);
        assert_eq!(written_shift(&c, Kind::Piano), 0);
        set_horn_key(&mut c, Kind::AltoSax, HornKey::Concert);
        set_horn_key(&mut c, Kind::Trumpet, HornKey::EFlat);
        assert_eq!(horn_key(&c, Kind::AltoSax), HornKey::Concert);
        assert_eq!(written_shift(&c, Kind::AltoSax), 0);
        assert_eq!(written_shift(&c, Kind::Trumpet), 9);
        // (another horn keeps its own)
        assert_eq!(horn_key(&c, Kind::TenorSax), HornKey::BFlat);
        c.set(HORN_KEYS, json!({"alto_sax": "nonsense"}));
        assert_eq!(horn_key(&c, Kind::AltoSax), HornKey::EFlat);
    }

    #[test]
    fn a_family_switched_off_is_not_played() {
        let mut c = cfg();
        c.set(KIND_KEY, "piano");
        assert_eq!(kind_of(&c, None), Kind::Piano);
        c.set(FAMILIES_KEY, json!(["strings", "mic"]));
        assert!(!families(&c).offers(Family::Keys));
        assert_eq!(kind_of(&c, None), Kind::Guitar);
    }

    #[test]
    fn the_keyboard_is_found_asked_for_or_waited_for() {
        assert_eq!(pick(&[], None), Pick::None);
        assert_eq!(pick(&[], Some("Digital Piano")), Pick::None);
        let one = vec!["Digital Piano".to_string()];
        assert_eq!(pick(&one, None), Pick::One("Digital Piano".into()));
        let two = vec!["Pads".to_string(), "Digital Piano".to_string()];
        assert_eq!(pick(&two, None), Pick::Ask(two.clone()));
        assert_eq!(
            pick(&two, Some("Digital Piano")),
            Pick::One("Digital Piano".into())
        );
        // picked before, not connected now: the one there is
        assert_eq!(pick(&one, Some("Gone")), Pick::One("Digital Piano".into()));
    }

    #[test]
    fn the_range_is_learned_for_25_49_61_and_88_keys_and_assumed_when_skipped() {
        for (lo, hi, n, words) in [
            (48, 72, 25, "25 keys, C3 to C5"),
            (36, 84, 49, "49 keys, C2 to C6"),
            (36, 96, 61, "61 keys, C2 to C7"),
            (21, 108, 88, "88 keys, A0 to C8"),
        ] {
            let mut l = RangeLearn::default();
            assert!(!l.press(lo));
            assert!(!l.press(lo), "the same key again is not the highest");
            assert!(l.press(hi));
            assert!(l.press(60));
            assert_eq!(l.done(), Some((lo, hi)), "a third key changes nothing");
            let r = l.done().unwrap();
            assert_eq!(key_count(r), n);
            assert_eq!(range_words(r), words);
            let mut c = cfg();
            save_range(&mut c, r);
            assert_eq!(saved_range(&c), Some((lo, hi)));
            assert_eq!(range(&c), (lo, hi));
            // the keyboard tile shows that range when it fits
            assert_eq!(crate::keyboard::fit(None, Some(range(&c)), 4000.0), (lo, hi));
        }
        // pressed the other way round
        let mut l = RangeLearn::default();
        l.press(84);
        l.press(36);
        assert_eq!(l.done(), Some((36, 84)));
        // skipped: a full piano
        let c = cfg();
        assert_eq!(saved_range(&c), None);
        assert_eq!(range(&c), (21, 108));
        assert_eq!(key_count(range(&c)), 88);
        // nonsense in the config is ignored
        let mut c = cfg();
        c.set(RANGE_KEY, json!([90, 20]));
        assert_eq!(saved_range(&c), None);
    }

    #[test]
    fn the_sound_choice_is_kept() {
        let mut c = cfg();
        assert_eq!(sound(&c), Sound::Keyboard);
        set_sound(&mut c, Sound::App);
        assert_eq!(sound(&c), Sound::App);
        set_sound(&mut c, Sound::Keyboard);
        assert_eq!(c.str(SOUND_KEY, ""), "keyboard");
        for a in SETUP_SHORTCUTS {
            assert!(!crate::midikeys::label(a).is_empty(), "{a}");
        }
    }
}
