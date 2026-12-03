//! Guitar and bass: today's setup, its steps and words unchanged.

use crate::{Family, InstrumentSetup, Kind, Notation, NoteSource, Step, Words, cap, common_title};

pub struct Strings;
pub static STRINGS: Strings = Strings;

impl InstrumentSetup for Strings {
    fn family(&self) -> Family {
        Family::Strings
    }

    fn steps(&self, _kind: Kind) -> Vec<Step> {
        vec![
            Step::Instrument,
            Step::Output,
            Step::Kind,
            Step::Level,
            Step::Calibrate,
            Step::Settings,
            Step::OpenStrings,
            Step::PlayAlong,
            Step::Done,
        ]
    }

    fn words(&self, kind: Kind) -> Words {
        let bass = kind != Kind::Guitar;
        Words {
            noun: if bass { "bass" } else { "guitar" },
            strike: if bass { "pluck" } else { "strum" },
            input: if bass { "Bass input" } else { "Guitar input" },
            input_help: if bass {
                "what your bass plugs into"
            } else {
                "what your guitar plugs into"
            },
            hear: if bass {
                "Hear your bass"
            } else {
                "Hear your guitar"
            },
            volume: if bass { "Bass volume" } else { "Guitar volume" },
        }
    }

    fn title(&self, kind: Kind, step: Step) -> String {
        if let Some(t) = common_title(step) {
            return t.into();
        }
        let w = self.words(kind);
        match step {
            Step::Calibrate => "Calibrate".into(),
            Step::Settings => "Your input settings".into(),
            Step::OpenStrings => "Check the open strings".into(),
            _ => format!("Set up your {}", w.noun),
        }
    }

    fn help(&self, kind: Kind, step: Step) -> String {
        let w = self.words(kind);
        match step {
            Step::Instrument => format!("Pick your instrument, then the input your {} plugs into.", w.noun),
            Step::Output => "Pick the speakers or headphones you hear the app on.".into(),
            Step::Kind => format!("Tell the app what's between your {} and the computer.", w.noun),
            Step::Level => format!("{} a few times and watch the meter.", cap(w.strike)),
            Step::Calibrate => format!("Get ready to {}: the app learns your input's delay.", w.strike),
            Step::Settings => "What calibration recommends. Adjust while you play.".into(),
            Step::OpenStrings => "Play each open string, low to high.".into(),
            Step::PlayAlong => "Play the tune with the app, then see how it went.".into(),
            _ => "You're ready to play.".into(),
        }
    }

    fn notes_from(&self) -> NoteSource {
        NoteSource::Audio
    }

    fn notation(&self, _kind: Kind) -> Notation {
        Notation::Tab
    }
}
