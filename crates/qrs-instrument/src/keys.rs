//! Piano and keyboards over MIDI: no level, strum or open strings. The keyboard is found, a key pressed, its range
//! learned, its sound picked, and the test tune scored from the notes it sends.

use crate::{Family, InstrumentSetup, Kind, Notation, NoteSource, Step, Words, common_title};

pub struct Keys;
pub static KEYS: Keys = Keys;

impl InstrumentSetup for Keys {
    fn family(&self) -> Family {
        Family::Keys
    }

    fn steps(&self, _kind: Kind) -> Vec<Step> {
        vec![
            Step::Instrument,
            Step::PressKey,
            Step::Range,
            Step::KeysSound,
            Step::Output,
            Step::Shortcuts,
            Step::PlayAlong,
            Step::Done,
        ]
    }

    fn words(&self, _kind: Kind) -> Words {
        Words {
            noun: "piano",
            strike: "press",
            input: "Keyboard",
            input_help: "the MIDI keyboard or digital piano you play",
            hear: "Hear the keys you play",
            volume: "Keys volume",
        }
    }

    fn title(&self, _kind: Kind, step: Step) -> String {
        if let Some(t) = common_title(step) {
            return t.into();
        }
        match step {
            Step::PressKey => "Press any key",
            Step::Range => "Your lowest and highest keys",
            Step::KeysSound => "Which sound do you hear?",
            Step::Shortcuts => "Spare keys as shortcuts",
            _ => "Set up your keyboard",
        }
        .into()
    }

    fn help(&self, _kind: Kind, step: Step) -> String {
        match step {
            Step::Instrument => {
                "Pick your instrument, then your keyboard. No keyboard? Plug it in and it appears here."
            }
            Step::PressKey => "Press any key. It lights on the screen when the app hears it.",
            Step::Range => "Press the lowest key, then the highest. The keyboard on screen fits to them.",
            Step::KeysSound => "Use your keyboard's own sound, or the app's piano.",
            Step::Output => "Pick the speakers or headphones you hear the app on.",
            Step::Shortcuts => "Optional: use a few keys you don't play for play, loop, slower and faster.",
            Step::PlayAlong => "Play the tune with the app, then see your notes on a staff.",
            _ => "You're ready to play.",
        }
        .into()
    }

    fn notes_from(&self) -> NoteSource {
        NoteSource::Midi
    }

    fn notation(&self, _kind: Kind) -> Notation {
        Notation::Staff
    }
}
