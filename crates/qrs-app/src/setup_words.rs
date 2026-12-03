//! The guided setup's words for each kind of instrument (OpenSpec `add-instrument-setups` 3.2; new in this fork).
//! Every line a setup page draws that names the instrument comes from here, so a piano or a horn is never told to
//! strum, tune or check its strings. A guitar's and a bass's lines are the ones they always had (`Instrument::say`
//! turns a guitar's into a bass's); the keyboard's and the mic's are their own, from `qrs_instrument`'s words where
//! it has them.

use qrs_analysis::instrument::Instrument;
use qrs_instrument::{Family, HornKey, Kind, Words};

use crate::guitar_setup::{Level, Step};

/// The strings instrument a kind is (a guitar for the others: only used to word a guitar's lines).
fn strings(kind: Kind) -> Instrument {
    Instrument::from_kind(kind).unwrap_or_default()
}

/// The kind's words (a guitar's when its family is not built in).
pub fn words(kind: Kind) -> Words {
    match kind.setup() {
        Some(s) => s.words(kind),
        None => Words {
            noun: "guitar",
            strike: "strum",
            input: "Guitar input",
            input_help: "what your guitar plugs into",
            hear: "Hear your guitar",
            volume: "Guitar volume",
        },
    }
}

/// The instrument in a caps heading: "GUITAR", "PIANO", "ALTO SAX".
pub fn noun_upper(kind: Kind) -> String {
    match kind.family() {
        Family::Strings => strings(kind).noun_upper().to_string(),
        _ => words(kind).noun.to_uppercase(),
    }
}

/// The line over a step: "SET UP YOUR PIANO  ·  STEP 2 OF 8" (inside the first-time setup: "YOUR PIANO  ·  PART 2
/// OF 8").
pub fn header(kind: Kind, embedded: bool, i: usize, n: usize) -> String {
    if embedded {
        format!("YOUR {}  \u{b7}  PART {i} OF {n}", noun_upper(kind))
    } else {
        format!("SET UP YOUR {}  \u{b7}  STEP {i} OF {n}", noun_upper(kind))
    }
}

/// A step's heading.
pub fn title(kind: Kind, step: Step) -> String {
    if step == Step::Input {
        return "What do you play?".into();
    }
    match kind.family() {
        Family::Strings => strings(kind).say(step.title()),
        _ => match kind.setup() {
            Some(s) => s.title(kind, step.inst()),
            None => step.title().into(),
        },
    }
}

/// A step's line under its heading.
pub fn intro(kind: Kind, step: Step, only_cal: bool) -> String {
    let w = words(kind);
    match kind.family() {
        Family::Strings => strings(kind).say(strings_intro(step, only_cal)),
        Family::Keys => match step {
            Step::Input => {
                "Pick what you play. A digital piano or keyboard plugs in by USB (or a MIDI cable) and \
                            shows below by itself."
                    .into()
            }
            Step::PressKey => {
                "Press any key on your keyboard. It lights up on the keyboard below when the app \
                               hears it."
                    .into()
            }
            Step::Range => {
                "Press your lowest key, then your highest. The keyboard on screen fits to them, and \
                            songs that need more keys say so."
                    .into()
            }
            Step::KeysSound => {
                "Most digital pianos have their own speakers. Pick what you want to hear when you \
                                press a key."
                    .into()
            }
            Step::Output => "Where the song plays: speakers or headphones. Automatic follows the computer's \
                             default output."
                .into(),
            Step::Shortcuts => {
                "Optional: a few keys you don't play can run play, loop, slower and faster, so your \
                                hands stay on the keys."
                    .into()
            }
            Step::Timing => {
                "Play this along with the click. The app checks each note your keyboard sends and \
                             shows them on a staff. About 20 seconds."
                    .into()
            }
            Step::Done => "Saved for this keyboard. Plug in another and set it up the same way.".into(),
            _ => kind
                .setup()
                .map(|s| s.help(kind, step.inst()))
                .unwrap_or_default(),
        },
        Family::Mic => match step {
            Step::Input => format!(
                "Pick what you play, then the mic you play your {} into. Automatic picks the best input it \
                 finds; pick yours if it chose wrong.",
                w.noun
            ),
            Step::Output => {
                "Where the song plays: speakers or headphones. Hearing yourself through the app is off \
                             at first: a mic near the speakers can howl."
                    .into()
            }
            Step::Level => format!(
                "Play your {} into the mic and watch the meter: it says what to change, if anything.",
                w.noun
            ),
            Step::Timing => {
                "Play this along with the click. The app checks it hears every note and measures how \
                             late your notes reach it, then sets your timing. About 20 seconds."
                    .into()
            }
            Step::Done => "Saved for this mic. Plug in another and set it up the same way.".into(),
            _ => kind
                .setup()
                .map(|s| s.help(kind, step.inst()))
                .unwrap_or_default(),
        },
    }
}

/// A guitar's line under a step's heading (`Instrument::say` words it for a bass).
fn strings_intro(step: Step, only_cal: bool) -> &'static str {
    match step {
        Step::Input => {
            "Pick what you play, then plug it in: a cable into an audio interface (such as a Focusrite Scarlett), a \
             Real Tone Cable, or a microphone. Automatic picks the best input it finds; pick yours if it chose wrong."
        }
        Step::Output => {
            "Where the song and your guitar play: speakers or headphones. Automatic follows the computer's default \
             output."
        }
        Step::Level => "Play your guitar and watch the meter: it says what to change, if anything.",
        Step::Kind => {
            "This decides whether quickRS gives your guitar its tone (the rig: amps and pedals) or plays it as it comes in."
        }
        Step::Calibrate => {
            "quickRS listens to your loudest playing and sets the level from it, so nothing clips and soft notes \
             still count. About 10 seconds."
        }
        Step::Settings if only_cal => {
            "What calibration recommends for this input. Play and watch the meters; move a slider if you like."
        }
        Step::Settings => {
            "What calibration recommends. Play and watch the meters; move a slider if you like, or keep going."
        }
        Step::Notes => {
            "Play the open strings, one at a time: each lights up when quickRS hears it. Next you'll play a short \
             tune, which checks the rest."
        }
        Step::Timing => {
            "Play this along with the click. quickRS checks it hears every note and measures how late your notes \
             reach it, then sets your timing. About 20 seconds."
        }
        Step::Done => "Saved for this input: plug in another and set it up the same way.",
        // (a keyboard's steps: never on a guitar's path)
        Step::PressKey | Step::Range | Step::KeysSound | Step::Shortcuts | Step::HeldNote | Step::HornKey => {
            ""
        }
    }
}

/// The device card on the first page: its heading and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputCard {
    pub heading: String,
    pub help: String,
}

/// The device card's words: "GUITAR INPUT" / "what your guitar plugs into", "KEYBOARD" / "the MIDI keyboard or
/// digital piano you play", "MICROPHONE" / "the mic you play into". A device's own name is never the heading.
pub fn input_card(kind: Kind) -> InputCard {
    let w = words(kind);
    InputCard {
        heading: w.input.to_uppercase(),
        help: w.input_help.to_string(),
    }
}

/// The channel card's caption on the first page (an audio input).
pub fn channel_caption(kind: Kind) -> String {
    match kind.family() {
        Family::Mic => format!(
            "Automatic listens to every channel and picks the one your {} is on from the first clear notes. On a \
             two-input interface, pick the input your mic is in.",
            words(kind).noun
        ),
        _ => strings(kind).say(
            "Automatic listens to every channel and picks the one your guitar is on from the first clear notes. On \
             a two-input interface, pick the input your cable is in.",
        ),
    }
}

/// The output page's right card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputWords {
    pub heading: String,
    /// The switch to hear the instrument (None: no switch, a keyboard plays its own sound).
    pub hear: Option<(String, String)>,
    /// The volume slider's label (with the switch).
    pub volume: String,
    /// The lines under them.
    pub caption: String,
}

/// The output page's words (`mic_input`: the input is a microphone, for a guitar's switch hint).
pub fn output(kind: Kind, mic_input: bool) -> OutputWords {
    let w = words(kind);
    match kind.family() {
        Family::Strings => {
            let i = strings(kind);
            OutputWords {
                heading: i.say("HEARING YOUR GUITAR"),
                hear: Some((
                    i.say("Hear guitar"),
                    if mic_input {
                        "a microphone: off at first, it can feed back".to_string()
                    } else {
                        i.say("play your guitar through the app")
                    },
                )),
                volume: i.say("Guitar volume"),
                caption: i.say(
                    "Through an amp modeller with its own speaker or headphones, you may want Hear guitar off: \
                     you'd hear it twice.",
                ),
            }
        }
        Family::Mic => OutputWords {
            heading: "HEARING YOURSELF".into(),
            hear: Some((
                "Hear yourself".into(),
                "the mic through the app: off at first, it can feed back".into(),
            )),
            volume: w.volume.into(),
            caption:
                "With headphones you can turn Hear yourself on. Through speakers, leave it off: the mic \
                      hears them and it howls."
                    .into(),
        },
        Family::Keys => OutputWords {
            heading: "WHAT YOU HEAR".into(),
            hear: None,
            volume: String::new(),
            caption: keys_hear_caption(),
        },
    }
}

/// What a keyboard player hears, as the output page says it.
pub fn keys_hear_caption() -> String {
    if crate::played::APP_PLAYS_KEYS {
        "The song plays here, and so do the keys you press when you picked the app's piano.".into()
    } else {
        "The song plays here. Your keyboard plays on its own sound: turn its volume to balance it with the song."
            .into()
    }
}

/// The level check's words for a kind and the kind of input (a guitar's as they were).
pub fn level(kind: Kind, l: Level, input: crate::calibrate::Kind) -> (String, String) {
    if kind.family() != Family::Mic {
        let i = strings(kind);
        let (h, d) = l.words_for(input);
        return (i.say(h), i.say(d));
    }
    let noun = words(kind).noun;
    let (h, d): (String, String) = match l {
        Level::NoInput => (
            "No mic is listening".into(),
            "Go back to the first step and pick the mic you play into.".into(),
        ),
        Level::Waiting => (
            format!("Play your {noun}"),
            "Play a few notes into the mic, as loud as you normally play.".into(),
        ),
        Level::Silent => (
            "Nothing is coming in".into(),
            "Check the mic is plugged in and switched on, that it is the input picked in step 1, and that its \
             gain knob is turned up."
                .into(),
        ),
        Level::Quiet => (
            "Very quiet".into(),
            "Move the mic a little closer, or turn its gain up.".into(),
        ),
        Level::Good => ("Good level".into(), "A healthy signal.".into()),
        Level::Hot => (
            "A little hot".into(),
            "Close to the top: move the mic a little further away, or turn its gain down.".into(),
        ),
        Level::Clipping => (
            "Too loud: it's clipping".into(),
            "Move the mic further away, or turn its gain down until its light stays off on your loudest notes."
                .into(),
        ),
    };
    (h, d)
}

// -- the keys pages --------------------------------------------------------------------------------------------------

/// The press-any-key page's verdict: (headline, the line under it).
pub fn press_key(devices: usize, heard: Option<u8>) -> (String, String) {
    match (devices, heard) {
        (0, _) => (
            "No MIDI keyboard is connected".into(),
            "Plug your keyboard in by USB and switch it on. It shows here by itself within two seconds: there is \
             nothing to set."
                .into(),
        ),
        (_, None) => (
            "Press any key".into(),
            "Any key at all. If nothing lights, check the keyboard's USB cable and that it is switched on.".into(),
        ),
        (_, Some(n)) => (
            format!("Heard {}: your keyboard works", qrs_midi::note_name(n)),
            "Every key you press lights up below. Press Next when you're ready.".into(),
        ),
    }
}

/// The range page's prompt for where it is.
pub fn range_prompt(l: &crate::played::RangeLearn) -> (String, String) {
    match l.done() {
        Some(r) => (
            crate::played::range_words(r),
            "The keyboard on screen fits to them. Start over if you pressed the wrong key.".into(),
        ),
        None if l.low.is_some() => (
            "Now press your highest key".into(),
            "The one furthest to the right.".into(),
        ),
        None => (
            "Press your lowest key".into(),
            "The one furthest to the left.".into(),
        ),
    }
}

/// What Skip on the range page means.
pub const RANGE_SKIP: &str =
    "Skip, and the app assumes a full 88 keys. You can do this later from Settings > Sound > Set up.";

/// The sound page's two choices: (label, what it means).
pub fn sound_rows() -> [(String, String); 2] {
    [
        (
            "My keyboard's own sound".into(),
            "Its speakers or headphones. Turn its volume up to hear it with the song.".into(),
        ),
        (
            "The app's piano".into(),
            "The app plays each key you press, through the output you pick next.".into(),
        ),
    ]
}

/// What the sound page says under the choices.
pub fn sound_note(picked: crate::played::Sound) -> String {
    match (crate::played::APP_PLAYS_KEYS, picked) {
        (false, crate::played::Sound::App) => {
            "The app can't play the keys you press yet, so for now you hear your \
                                               keyboard's own sound. Your choice is kept for when it can."
                .into()
        }
        (false, _) => {
            "You hear your keyboard's own sound. The song plays through the output you pick next.".into()
        }
        (true, _) => "Saved. You can change it any time in Settings > Sound.".into(),
    }
}

/// The shortcuts page's line under its card.
pub const SHORTCUTS_NOTE: &str = "Use keys you don't play, like the lowest or highest few. Learn, then press the \
                                  key. Don't want any? Skip: no key is mapped, and Settings > Sound > MIDI shortcuts \
                                  has them any time.";

/// The play-along's line under its heading before a run, for how the tune is written.
pub fn play_idle_line(kind: Kind) -> String {
    match kind.family() {
        Family::Strings => format!(
            "The numbers are frets: 0 is the open string. Don't worry about mistakes. {}",
            if strings(kind).is_bass() {
                "On the D, G and A strings."
            } else {
                "All on the G and B strings."
            }
        ),
        Family::Keys => "Right hand only: five keys from middle C. Don't worry about mistakes.".into(),
        Family::Mic => format!(
            "The notes are written for your {}. Don't worry about mistakes.",
            words(kind).noun
        ),
    }
}

// -- a horn's pages ---------------------------------------------------------------------------------------------

/// The key page's choices: (label, the line under it), concert, B♭, E♭; the horn's own marked.
pub fn horn_key_rows(kind: Kind) -> [(String, String); 3] {
    let own = HornKey::of(kind);
    let label = |k: HornKey, l: &str| {
        if k == own {
            format!("{l} (a {}'s own)", words(kind).noun)
        } else {
            l.to_string()
        }
    };
    [
        (
            label(HornKey::Concert, "Concert pitch"),
            "the notes as they sound, as a piano part is written".into(),
        ),
        (
            label(HornKey::BFlat, "B\u{266d}"),
            "trumpet, clarinet, tenor sax and soprano sax parts".into(),
        ),
        (
            label(HornKey::EFlat, "E\u{266d}"),
            "alto sax and baritone sax parts".into(),
        ),
    ]
}

/// The line under the key page's choices: what a note is shown as in the key picked.
pub fn horn_key_note(kind: Kind, key: HornKey) -> String {
    let shift = key.above_concert(kind);
    if shift == 0 {
        return "Notes are shown as they sound. Pick this if you read concert parts.".into();
    }
    let n = crate::held::name;
    format!(
        "Concert {} is shown as {}, as your music is written. The test tune and its review use this key.",
        n(58),
        n(58 + shift)
    )
}

/// The summary's row for the key page.
pub fn horn_key_summary(kind: Kind, key: HornKey) -> String {
    match key {
        HornKey::Concert => "concert pitch".into(),
        k if k == HornKey::of(kind) => format!("{} (its own)", k.name()),
        k => k.name().to_string(),
    }
}

/// The summary's line on timing (not inside the first-time setup).
pub fn done_timing(kind: Kind) -> String {
    match kind.family() {
        Family::Strings => format!(
            "Changed devices, or notes still late or early in a song? Settings > Timing > Calibrate timing measures \
             it again, and {} delay there moves them by hand. Crackles: raise the Buffer there.",
            strings(kind).noun_cap()
        ),
        _ => "Changed devices, or notes still late or early in a song? Settings > Timing > Calibrate timing \
              measures it again. Crackles: raise the Buffer there."
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::played::{RangeLearn, Sound};

    /// Words a piano or a horn must never be told, as whole words (a word starting with one: "strings", "strummed";
    /// "instrument" holds "strum" and is fine).
    const GUITAR_WORDS: [&str; 5] = ["guitar", "strum", "string", "tune your", "fret"];

    fn says_guitar_words(t: &str) -> Option<&'static str> {
        let low = format!(
            " {}",
            t.to_lowercase().replace(|c: char| !c.is_alphanumeric(), " ")
        );
        GUITAR_WORDS
            .into_iter()
            .find(|bad| low.contains(&format!(" {bad}")))
    }

    /// Every line the setup's pages draw for a kind, page by page.
    fn every_line(kind: Kind) -> Vec<String> {
        let mut v = Vec::new();
        let path = Step::path(kind);
        let n = path.len();
        let w = words(kind);
        v.extend([w.noun, w.strike, w.input, w.input_help, w.hear, w.volume].map(str::to_string));
        for (i, step) in path.iter().enumerate() {
            v.push(header(kind, false, i + 1, n));
            v.push(header(kind, true, i + 1, n));
            v.push(title(kind, *step));
            v.push(intro(kind, *step, false));
            v.push(step.short_for(kind).to_string());
            match step {
                Step::Input => {
                    let c = input_card(kind);
                    v.extend([c.heading, c.help]);
                    if kind.family() != Family::Keys {
                        v.push(channel_caption(kind));
                    }
                    v.extend(Kind::ALL.map(|k| k.label().to_string()));
                }
                Step::Output => {
                    for mic in [false, true] {
                        let o = output(kind, mic);
                        v.extend([o.heading, o.volume, o.caption]);
                        if let Some((a, b)) = o.hear {
                            v.extend([a, b]);
                        }
                    }
                }
                Step::Level => {
                    for l in [
                        Level::NoInput,
                        Level::Waiting,
                        Level::Silent,
                        Level::Quiet,
                        Level::Good,
                        Level::Hot,
                        Level::Clipping,
                    ] {
                        for input in [
                            crate::calibrate::Kind::Auto,
                            crate::calibrate::Kind::Dry,
                            crate::calibrate::Kind::Modeller,
                            crate::calibrate::Kind::Mic,
                        ] {
                            let (h, d) = level(kind, l, input);
                            v.extend([h, d]);
                        }
                    }
                }
                Step::PressKey => {
                    for (d, h) in [(0, None), (1, None), (1, Some(60))] {
                        let (a, b) = press_key(d, h);
                        v.extend([a, b]);
                    }
                }
                Step::Range => {
                    let mut l = RangeLearn::default();
                    for k in [36, 84] {
                        let (a, b) = range_prompt(&l);
                        v.extend([a, b]);
                        l.press(k);
                    }
                    let (a, b) = range_prompt(&l);
                    v.extend([a, b, RANGE_SKIP.into()]);
                }
                Step::KeysSound => {
                    for (a, b) in sound_rows() {
                        v.extend([a, b]);
                    }
                    v.extend([sound_note(Sound::Keyboard), sound_note(Sound::App)]);
                }
                Step::Shortcuts => {
                    v.push(SHORTCUTS_NOTE.into());
                    v.extend(crate::played::SETUP_SHORTCUTS.map(|a| crate::midikeys::label(a).to_string()));
                }
                Step::Timing => {
                    v.push(play_idle_line(kind));
                    v.extend(crate::playcheck::play_lines(kind));
                }
                Step::Done => v.push(done_timing(kind)),
                Step::HeldNote => {
                    use crate::held::Held;
                    for h in [Held::Waiting, Held::Wobbly(60.2), Held::Steady(60.0)] {
                        let (a, b) = crate::held::words(kind, kind.written_above_concert(), h);
                        v.extend([a, b]);
                    }
                }
                Step::HornKey => {
                    for (a, b) in horn_key_rows(kind) {
                        v.extend([a, b]);
                    }
                    for k in HornKey::ALL {
                        v.extend([horn_key_note(kind, k), horn_key_summary(kind, k)]);
                    }
                }
                _ => {}
            }
        }
        v
    }

    #[test]
    fn a_piano_and_the_horns_are_never_told_to_strum_or_tune_their_strings() {
        for kind in [
            Kind::Piano,
            Kind::AltoSax,
            Kind::TenorSax,
            Kind::Trumpet,
            Kind::Trombone,
            Kind::OtherMic,
        ] {
            let lines = every_line(kind);
            assert!(lines.len() > 30, "{kind:?}: {} lines", lines.len());
            for t in &lines {
                // (the instrument page lists every kind's name: Guitar among them is a choice, not a word to it)
                if Kind::ALL.iter().any(|k| k.label() == t) {
                    continue;
                }
                if let Some(bad) = says_guitar_words(t) {
                    panic!("{kind:?} is told {bad:?}: {t}");
                }
            }
        }
    }

    #[test]
    fn a_guitar_and_a_bass_keep_their_words() {
        // the guitar's pages say what they said; the first asks what you play
        assert_eq!(title(Kind::Guitar, Step::Input), "What do you play?");
        assert_eq!(title(Kind::Guitar, Step::Notes), "Check the open strings");
        assert_eq!(title(Kind::Bass, Step::Timing), "Can you play this?");
        assert_eq!(input_card(Kind::Guitar).heading, "GUITAR INPUT");
        assert_eq!(input_card(Kind::Bass5).heading, "BASS INPUT");
        let o = output(Kind::Guitar, false);
        assert_eq!(o.hear.unwrap().0, "Hear guitar");
        assert_eq!(output(Kind::Bass, false).volume, "Bass volume");
        assert!(intro(Kind::Guitar, Step::Calibrate, false).starts_with("quickRS listens"));
        assert!(intro(Kind::Bass, Step::Level, false).contains("Play your bass"));
        assert_eq!(
            header(Kind::Guitar, false, 1, 9),
            "SET UP YOUR GUITAR  \u{b7}  STEP 1 OF 9"
        );
        assert_eq!(
            level(Kind::Guitar, Level::Waiting, crate::calibrate::Kind::Dry).0,
            "Play your guitar"
        );
        // and the piano's and the horns' say theirs
        assert_eq!(input_card(Kind::Piano).heading, "KEYBOARD");
        assert_eq!(input_card(Kind::Trumpet).heading, "MICROPHONE");
        assert_eq!(
            header(Kind::AltoSax, false, 2, 5),
            "SET UP YOUR ALTO SAX  \u{b7}  STEP 2 OF 5"
        );
        assert!(output(Kind::Piano, false).hear.is_none());
        assert!(says_guitar_words("an instrument, strummed").is_some());
        assert!(says_guitar_words("your instrument").is_none());
    }
}
