//! Horns and anything else played into a mic: the mic and its level, one held note, the instrument's key, and a
//! test tune written in that key.

use crate::{Family, InstrumentSetup, Kind, Notation, NoteSource, Step, Words, cap, common_title};

pub struct Mic;
pub static MIC: Mic = Mic;

impl InstrumentSetup for Mic {
    fn family(&self) -> Family {
        Family::Mic
    }

    fn steps(&self, kind: Kind) -> Vec<Step> {
        let mut v = vec![Step::Instrument, Step::Output, Step::Level, Step::HeldNote];
        if kind.written_above_concert() != 0 {
            v.push(Step::Transposition);
        }
        v.extend([Step::PlayAlong, Step::Done]);
        v
    }

    fn words(&self, kind: Kind) -> Words {
        let noun = match kind {
            Kind::AltoSax => "alto sax",
            Kind::TenorSax => "tenor sax",
            Kind::Trumpet => "trumpet",
            Kind::Trombone => "trombone",
            _ => "instrument",
        };
        Words {
            noun,
            strike: "play",
            input: "Microphone",
            input_help: "the mic you play into",
            hear: "Hear yourself through the app",
            volume: "Monitor volume",
        }
    }

    fn title(&self, kind: Kind, step: Step) -> String {
        if let Some(t) = common_title(step) {
            return t.into();
        }
        match step {
            Step::HeldNote => "Play one long note".into(),
            Step::Transposition => format!("Your {} is in {}", self.words(kind).noun, kind.key_name()),
            _ => format!("Set up your {}", self.words(kind).noun),
        }
    }

    fn help(&self, kind: Kind, step: Step) -> String {
        let w = self.words(kind);
        match step {
            Step::Instrument => "Pick your instrument, then the mic you play into.".into(),
            Step::Output => {
                "Pick the speakers or headphones you hear the app on. Hearing yourself is off at first."
                    .into()
            }
            Step::Level => format!("{} a few loud notes and watch the meter.", cap(w.strike)),
            Step::HeldNote => format!(
                "Hold one note on your {}. The app shows the note it hears.",
                w.noun
            ),
            Step::Transposition => format!(
                "Music is shown in {} for your {}. Change it if you read concert pitch.",
                kind.key_name(),
                w.noun
            ),
            Step::PlayAlong => "Play the tune with the app, then see your notes on a staff.".into(),
            _ => "You're ready to play.".into(),
        }
    }

    fn notes_from(&self) -> NoteSource {
        NoteSource::Audio
    }

    fn notation(&self, kind: Kind) -> Notation {
        if kind.written_above_concert() != 0 {
            Notation::TransposedStaff
        } else {
            Notation::Staff
        }
    }
}
