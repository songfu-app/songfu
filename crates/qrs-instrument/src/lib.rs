//! What the player plays (new in this fork, OpenSpec change `add-instrument-setups`): the kind of instrument, its
//! family (strings, keys or mic), and what each family's guided setup needs: its steps, its words, where its notes
//! come from, and how a tune is written for it.
//!
//! A family is described by an [`InstrumentSetup`]. The app asks the setup for the picked kind instead of assuming a
//! guitar. Each family lives in its own module behind a cargo feature, and can also be hidden at run time
//! ([`Families`]), so a family can later be switched on by a licence without a second build.
//!
//! The strings family keeps every word and step the guitar and bass setup had.

#[cfg(feature = "keys")]
pub mod keys;
#[cfg(feature = "mic")]
pub mod mic;
#[cfg(feature = "strings")]
pub mod strings;

/// How an instrument is played into the computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// Guitar and bass: an audio input, open strings, tab.
    Strings,
    /// Piano and keyboards: MIDI in, a staff.
    Keys,
    /// Horns and anything else played into a mic: audio in, a staff in the instrument's own key.
    Mic,
}

impl Family {
    pub const ALL: [Family; 3] = [Family::Strings, Family::Keys, Family::Mic];

    pub fn key(self) -> &'static str {
        match self {
            Family::Strings => "strings",
            Family::Keys => "keys",
            Family::Mic => "mic",
        }
    }

    pub fn parse(s: &str) -> Option<Family> {
        Family::ALL.into_iter().find(|f| f.key() == s)
    }

    /// Built into this program (its cargo feature is on).
    pub fn built(self) -> bool {
        match self {
            Family::Strings => cfg!(feature = "strings"),
            Family::Keys => cfg!(feature = "keys"),
            Family::Mic => cfg!(feature = "mic"),
        }
    }
}

/// The kind of instrument picked on the setup's first page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    #[default]
    Guitar,
    /// A 4-string bass.
    Bass,
    /// A 5-string bass.
    Bass5,
    /// A piano, digital piano or keyboard over MIDI.
    Piano,
    AltoSax,
    TenorSax,
    Trumpet,
    /// A tenor trombone: concert pitch, read in bass clef.
    Trombone,
    /// Something else played into a mic (a flute, a voice, a violin): heard at concert pitch.
    OtherMic,
}

impl Kind {
    pub const ALL: [Kind; 9] = [
        Kind::Guitar,
        Kind::Bass,
        Kind::Bass5,
        Kind::Piano,
        Kind::AltoSax,
        Kind::TenorSax,
        Kind::Trumpet,
        Kind::Trombone,
        Kind::OtherMic,
    ];

    pub fn family(self) -> Family {
        match self {
            Kind::Guitar | Kind::Bass | Kind::Bass5 => Family::Strings,
            Kind::Piano => Family::Keys,
            Kind::AltoSax | Kind::TenorSax | Kind::Trumpet | Kind::Trombone | Kind::OtherMic => Family::Mic,
        }
    }

    /// Its key in config.json. Guitar, bass and bass5 are the keys quickRS always wrote.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Guitar => "guitar",
            Kind::Bass => "bass",
            Kind::Bass5 => "bass5",
            Kind::Piano => "piano",
            Kind::AltoSax => "alto_sax",
            Kind::TenorSax => "tenor_sax",
            Kind::Trumpet => "trumpet",
            Kind::Trombone => "trombone",
            Kind::OtherMic => "other_mic",
        }
    }

    /// From config.json. Anything unknown, or nothing, is a guitar, as before.
    pub fn parse(s: &str) -> Kind {
        Kind::ALL.into_iter().find(|k| k.key() == s).unwrap_or_default()
    }

    /// Its name on the instrument page.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Guitar => "Guitar",
            Kind::Bass => "Bass",
            Kind::Bass5 => "5-string bass",
            Kind::Piano => "Piano or keyboard",
            Kind::AltoSax => "Alto sax",
            Kind::TenorSax => "Tenor sax",
            Kind::Trumpet => "Trumpet",
            Kind::Trombone => "Trombone",
            Kind::OtherMic => "Something else, into a mic",
        }
    }

    /// How far its written notes sit above the sound (semitones): a B-flat trumpet reads a whole step above
    /// concert, an E-flat alto sax a major sixth, a B-flat tenor sax a major ninth.
    pub fn written_above_concert(self) -> i32 {
        match self {
            Kind::AltoSax => 9,
            Kind::TenorSax => 14,
            Kind::Trumpet => 2,
            _ => 0,
        }
    }

    /// The clef its music is read in: bass clef for a trombone, treble for the rest (a piano reads both, on a
    /// grand staff, drawn by the app).
    pub fn clef(self) -> Clef {
        match self {
            Kind::Trombone => Clef::Bass,
            _ => Clef::Treble,
        }
    }

    /// The key it is in, as players say it: "Bâ­", "Eâ­", or "C" (concert).
    pub fn key_name(self) -> &'static str {
        match self.written_above_concert() {
            2 | 14 => "B\u{266d}",
            9 => "E\u{266d}",
            _ => "C",
        }
    }

    /// Its setup.
    pub fn setup(self) -> Option<&'static dyn InstrumentSetup> {
        setup_for(self.family())
    }
}

/// The key a horn's music is written in, as picked on its key page: concert pitch, B♭ or E♭. A player who
/// reads concert parts picks concert; each horn starts on its own key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HornKey {
    Concert,
    BFlat,
    EFlat,
}

impl HornKey {
    pub const ALL: [HornKey; 3] = [HornKey::Concert, HornKey::BFlat, HornKey::EFlat];

    /// Its config key.
    pub fn key(self) -> &'static str {
        match self {
            HornKey::Concert => "concert",
            HornKey::BFlat => "bflat",
            HornKey::EFlat => "eflat",
        }
    }

    pub fn parse(s: &str) -> Option<HornKey> {
        HornKey::ALL.into_iter().find(|k| k.key() == s)
    }

    /// As players say it: "C" for concert, "B♭", "E♭".
    pub fn name(self) -> &'static str {
        match self {
            HornKey::Concert => "C",
            HornKey::BFlat => "B\u{266d}",
            HornKey::EFlat => "E\u{266d}",
        }
    }

    /// The kind's own key.
    pub fn of(kind: Kind) -> HornKey {
        match kind.written_above_concert() {
            2 | 14 => HornKey::BFlat,
            9 => HornKey::EFlat,
            _ => HornKey::Concert,
        }
    }

    /// How far the written notes sit above the sound (semitones) for this kind in this key: a B♭ tenor sax reads
    /// a major ninth up, any other B♭ part a whole step, an E♭ part a major sixth.
    pub fn above_concert(self, kind: Kind) -> i32 {
        match self {
            HornKey::Concert => 0,
            HornKey::BFlat if kind == Kind::TenorSax => 14,
            HornKey::BFlat => 2,
            HornKey::EFlat => 9,
        }
    }
}

/// The steps a guided setup can show. Each family shows some of them, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    /// What do you play, and which device.
    Instrument,
    /// Where you hear it.
    Output,
    /// What's plugged in (an interface, a pedal, a mic).
    Kind,
    /// Is the signal coming in, at a good level.
    Level,
    /// The delay of an audio input, learned from a few strummed or played notes.
    Calibrate,
    /// What calibration recommends, as sliders.
    Settings,
    /// The open strings, one at a time.
    OpenStrings,
    /// A keyboard's lowest and highest keys.
    Range,
    /// Play any key.
    PressKey,
    /// The keyboard's own sound, or the app's.
    KeysSound,
    /// One long note, to check the pitch is heard.
    HeldNote,
    /// The instrument's key: concert, Bâ­ or Eâ­.
    Transposition,
    /// Spare keys as shortcuts (play, loop, slower, faster).
    Shortcuts,
    /// The test tune.
    PlayAlong,
    Done,
}

impl Step {
    pub fn key(self) -> &'static str {
        match self {
            Step::Instrument => "instrument",
            Step::Output => "output",
            Step::Kind => "kind",
            Step::Level => "level",
            Step::Calibrate => "calibrate",
            Step::Settings => "settings",
            Step::OpenStrings => "notes",
            Step::Range => "range",
            Step::PressKey => "press_key",
            Step::KeysSound => "keys_sound",
            Step::HeldNote => "held_note",
            Step::Transposition => "transposition",
            Step::Shortcuts => "shortcuts",
            Step::PlayAlong => "timing",
            Step::Done => "done",
        }
    }
}

/// The clef a staff is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clef {
    Treble,
    Bass,
}

/// Where the notes played are read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteSource {
    /// Onsets and pitch in an audio input.
    Audio,
    /// Note-ons from a MIDI input.
    Midi,
}

/// How a tune and its review are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notation {
    /// Tab on the instrument's strings.
    Tab,
    /// A treble staff, at concert pitch.
    Staff,
    /// A staff written in the instrument's key (`Kind::written_above_concert`).
    TransposedStaff,
}

/// The words a family's pages use for its kind, so no page has to assume a guitar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    /// The instrument in a sentence: "guitar", "bass", "piano", "alto sax".
    pub noun: &'static str,
    /// How a note is made, in a sentence: "strum", "pluck", "press", "play".
    pub strike: &'static str,
    /// The device it comes in on, as a label: "Guitar input", "Keyboard", "Microphone".
    pub input: &'static str,
    /// Under that label: what the device is.
    pub input_help: &'static str,
    /// The switch to hear the instrument through the app: "Hear your guitar", "Hear the keys you play".
    pub hear: &'static str,
    /// The volume for that.
    pub volume: &'static str,
}

/// What a family's guided setup needs. One per family; the app asks the one for the picked kind.
pub trait InstrumentSetup: Sync {
    fn family(&self) -> Family;
    /// The steps, in order, for this kind.
    fn steps(&self, kind: Kind) -> Vec<Step>;
    /// The words for this kind.
    fn words(&self, kind: Kind) -> Words;
    /// A step's heading for this kind.
    fn title(&self, kind: Kind, step: Step) -> String;
    /// A step's one-line help for this kind.
    fn help(&self, kind: Kind, step: Step) -> String;
    fn notes_from(&self) -> NoteSource;
    fn notation(&self, kind: Kind) -> Notation;
}

/// The setup for a family, when it is built in.
pub fn setup_for(f: Family) -> Option<&'static dyn InstrumentSetup> {
    match f {
        #[cfg(feature = "strings")]
        Family::Strings => Some(&strings::STRINGS),
        #[cfg(feature = "keys")]
        Family::Keys => Some(&keys::KEYS),
        #[cfg(feature = "mic")]
        Family::Mic => Some(&mic::MIC),
        #[allow(unreachable_patterns)]
        _ => None,
    }
}

/// The families offered in this run: built in and not hidden. config.json `instrument_families` (a list of
/// family keys) hides the others; with no list, every family built in is offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Families(Vec<Family>);

impl Families {
    pub fn from_config(list: Option<&[String]>) -> Families {
        let on = |f: Family| f.built() && list.is_none_or(|l| l.iter().any(|k| k == f.key()));
        Families(Family::ALL.into_iter().filter(|f| on(*f)).collect())
    }

    pub fn offers(&self, f: Family) -> bool {
        self.0.contains(&f)
    }

    /// The kinds to show on the instrument page.
    pub fn kinds(&self) -> Vec<Kind> {
        Kind::ALL
            .into_iter()
            .filter(|k| self.offers(k.family()))
            .collect()
    }
}

/// Headings every family shares.
pub(crate) fn common_title(step: Step) -> Option<&'static str> {
    Some(match step {
        Step::Instrument => "What do you play?",
        Step::Output => "Pick where you hear it",
        Step::Kind => "What's plugged in?",
        Step::Level => "Is it working?",
        Step::PlayAlong => "Can you play this?",
        Step::Done => "All set",
        _ => return None,
    })
}

/// A word with its first letter in capitals.
pub(crate) fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// A build with a family left out: it is not offered, and the others are.
#[cfg(all(test, not(feature = "mic")))]
mod without_mic {
    use super::*;

    #[test]
    fn a_family_left_out_of_the_build_is_not_offered() {
        assert!(setup_for(Family::Mic).is_none() && !Family::Mic.built());
        let f = Families::from_config(None);
        assert!(!f.offers(Family::Mic) && !f.kinds().contains(&Kind::Trumpet));
    }
}

#[cfg(all(test, feature = "strings", feature = "keys", feature = "mic"))]
mod tests {
    use super::*;

    const GUITAR_WORDS: [&str; 5] = ["guitar", "strum", "string", "tune your", "fret"];

    fn all_text(kind: Kind) -> Vec<String> {
        let s = kind.setup().expect("built in");
        let w = s.words(kind);
        let mut v: Vec<String> = [w.noun, w.strike, w.input, w.input_help, w.hear, w.volume]
            .iter()
            .map(|x| x.to_string())
            .collect();
        for step in s.steps(kind) {
            v.push(s.title(kind, step));
            v.push(s.help(kind, step));
        }
        v
    }

    #[test]
    fn old_config_keys_still_load_and_new_ones_round_trip() {
        assert_eq!(Kind::parse("guitar"), Kind::Guitar);
        assert_eq!(Kind::parse("bass"), Kind::Bass);
        assert_eq!(Kind::parse("bass5"), Kind::Bass5);
        assert_eq!(Kind::parse(""), Kind::Guitar);
        assert_eq!(Kind::parse("ukulele"), Kind::Guitar);
        for k in Kind::ALL {
            assert_eq!(Kind::parse(k.key()), k);
        }
    }

    #[test]
    fn every_kind_has_a_setup_with_words_for_every_step_it_shows() {
        for k in Kind::ALL {
            let s = k.setup().expect("every family is built in by default");
            assert_eq!(s.family(), k.family());
            let steps = s.steps(k);
            assert_eq!(steps.first(), Some(&Step::Instrument), "{k:?}");
            assert_eq!(steps.last(), Some(&Step::Done), "{k:?}");
            for t in all_text(k) {
                assert!(!t.trim().is_empty(), "{k:?}: an empty line");
            }
        }
    }

    #[test]
    fn keys_and_horns_never_say_guitar_words() {
        for k in [
            Kind::Piano,
            Kind::AltoSax,
            Kind::TenorSax,
            Kind::Trumpet,
            Kind::Trombone,
            Kind::OtherMic,
        ] {
            for t in all_text(k) {
                // whole words only ("instrument" holds "strum"): a word that starts with one of them
                let low = format!(
                    " {}",
                    t.to_lowercase().replace(|c: char| !c.is_alphanumeric(), " ")
                );
                for bad in GUITAR_WORDS {
                    assert!(!low.contains(&format!(" {bad}")), "{k:?} says {bad:?}: {t}");
                }
            }
        }
    }

    #[test]
    fn each_family_shows_its_own_steps() {
        let piano = Kind::Piano.setup().unwrap().steps(Kind::Piano);
        for no in [Step::Level, Step::Calibrate, Step::OpenStrings, Step::HeldNote] {
            assert!(!piano.contains(&no), "piano shows {no:?}");
        }
        assert!(piano.contains(&Step::Range) && piano.contains(&Step::PressKey));
        let trumpet = Kind::Trumpet.setup().unwrap().steps(Kind::Trumpet);
        assert!(trumpet.contains(&Step::Level) && trumpet.contains(&Step::HeldNote));
        assert!(trumpet.contains(&Step::Transposition) && !trumpet.contains(&Step::OpenStrings));
        // concert-pitch instruments have no key to set
        let other = Kind::OtherMic.setup().unwrap().steps(Kind::OtherMic);
        assert!(!other.contains(&Step::Transposition));
        let guitar = Kind::Guitar.setup().unwrap().steps(Kind::Guitar);
        assert!(guitar.contains(&Step::OpenStrings) && !guitar.contains(&Step::Range));
    }

    #[test]
    fn horns_are_written_in_their_own_key() {
        assert_eq!(Kind::AltoSax.written_above_concert(), 9);
        assert_eq!(Kind::AltoSax.key_name(), "E\u{266d}");
        assert_eq!(Kind::TenorSax.written_above_concert(), 14);
        assert_eq!(Kind::Trumpet.key_name(), "B\u{266d}");
        assert_eq!(Kind::Piano.written_above_concert(), 0);
        // a trombone reads concert pitch, in bass clef, with no key to set
        assert_eq!(Kind::Trombone.written_above_concert(), 0);
        assert_eq!(Kind::Trombone.clef(), Clef::Bass);
        assert_eq!(Kind::Trumpet.clef(), Clef::Treble);
        assert_eq!(Kind::Trombone.family(), Family::Mic);
        assert!(
            !Kind::Trombone
                .setup()
                .unwrap()
                .steps(Kind::Trombone)
                .contains(&Step::Transposition)
        );
        assert_eq!(
            Kind::AltoSax.setup().unwrap().notation(Kind::AltoSax),
            Notation::TransposedStaff
        );
        assert_eq!(
            Kind::OtherMic.setup().unwrap().notation(Kind::OtherMic),
            Notation::Staff
        );
        assert_eq!(Kind::Piano.setup().unwrap().notes_from(), NoteSource::Midi);
        assert_eq!(
            Kind::Guitar.setup().unwrap().notation(Kind::Guitar),
            Notation::Tab
        );
    }

    #[test]
    fn a_horn_s_steps_come_in_order() {
        use Step::{Done, HeldNote, Instrument, Level, Output, PlayAlong, Transposition};
        assert_eq!(
            Kind::AltoSax.setup().unwrap().steps(Kind::AltoSax),
            vec![
                Instrument,
                Level,
                HeldNote,
                Transposition,
                Output,
                PlayAlong,
                Done
            ]
        );
        assert_eq!(
            Kind::Trombone.setup().unwrap().steps(Kind::Trombone),
            vec![Instrument, Level, HeldNote, Output, PlayAlong, Done]
        );
    }

    #[test]
    fn b_flat_and_e_flat_parts_sit_above_concert() {
        // each horn starts on its own key
        assert_eq!(HornKey::of(Kind::Trumpet), HornKey::BFlat);
        assert_eq!(HornKey::of(Kind::TenorSax), HornKey::BFlat);
        assert_eq!(HornKey::of(Kind::AltoSax), HornKey::EFlat);
        assert_eq!(HornKey::of(Kind::Trombone), HornKey::Concert);
        assert_eq!(HornKey::of(Kind::OtherMic), HornKey::Concert);
        // its own key matches how far its music is written above the sound
        for k in [
            Kind::AltoSax,
            Kind::TenorSax,
            Kind::Trumpet,
            Kind::Trombone,
            Kind::OtherMic,
        ] {
            assert_eq!(
                HornKey::of(k).above_concert(k),
                k.written_above_concert(),
                "{k:?}"
            );
        }
        // a trumpet's concert B-flat 3 (58) is its written C4 (60); an alto's concert C4 (60) its written A4 (69); a
        // tenor's concert B-flat 2 (46) its written C4 (60)
        assert_eq!(58 + HornKey::BFlat.above_concert(Kind::Trumpet), 60);
        assert_eq!(60 + HornKey::EFlat.above_concert(Kind::AltoSax), 69);
        assert_eq!(46 + HornKey::BFlat.above_concert(Kind::TenorSax), 60);
        // a player who reads concert parts sees the sound
        assert_eq!(HornKey::Concert.above_concert(Kind::AltoSax), 0);
        for k in HornKey::ALL {
            assert_eq!(HornKey::parse(k.key()), Some(k));
        }
        assert_eq!(HornKey::parse("f"), None);
        assert_eq!(HornKey::EFlat.name(), "E\u{266d}");
    }

    #[test]
    fn a_family_can_be_hidden() {
        let all = Families::from_config(None);
        assert_eq!(all.kinds().len(), Kind::ALL.len());
        let no_mic = Families::from_config(Some(&["strings".to_string(), "keys".to_string()]));
        assert!(!no_mic.offers(Family::Mic));
        assert!(no_mic.kinds().contains(&Kind::Piano) && no_mic.kinds().contains(&Kind::Guitar));
        assert!(!no_mic.kinds().contains(&Kind::Trumpet));
    }
}
