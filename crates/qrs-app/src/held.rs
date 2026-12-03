//! A horn's held-note page (OpenSpec `add-instrument-setups` 5.2; new in this fork): the player holds one note, the
//! page shows it as written in the horn's key and says when it is steady. Steady means the note read has stayed on
//! one note, within a third of a semitone, for a second: the pitch is heard cleanly, so the play-along can score it.

use std::collections::VecDeque;

use qrs_instrument::Kind;

/// How long a note must hold (s).
pub const STEADY_FOR: f64 = 1.0;
/// How far the readings may wander over that time (semitones, lowest to highest).
pub const WOBBLE: f64 = 0.3;
/// No reading for this long (s): the note has stopped.
const LOST: f64 = 0.5;

/// What the page shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    /// No note yet.
    Waiting,
    /// A note, not steady yet (MIDI as it sounds, fractional).
    Wobbly(f64),
    /// A note held steady.
    Steady(f64),
}

/// The readings of the note being held.
#[derive(Clone, Debug, Default)]
pub struct Steady {
    /// (time s, MIDI) over the last `STEADY_FOR`.
    run: VecDeque<(f64, f64)>,
    /// When the note began.
    since: Option<f64>,
    last: f64,
    /// The last note held steady (MIDI as it sounds), for the summary.
    pub held: Option<i32>,
}

impl Steady {
    /// A reading at time `t` (s): the note heard, if any. Returns what the page shows.
    pub fn feed(&mut self, t: f64, midi: Option<f64>) -> Held {
        match midi {
            None => {
                if t - self.last > LOST {
                    self.run.clear();
                    self.since = None;
                }
            }
            Some(m) => {
                // (another note: start again)
                if self.run.back().is_some_and(|&(_, b)| (m - b).abs() > 0.5) || t - self.last > LOST {
                    self.run.clear();
                    self.since = None;
                }
                self.since.get_or_insert(t);
                self.run.push_back((t, m));
                self.last = t;
                while self.run.front().is_some_and(|&(rt, _)| rt < t - STEADY_FOR) {
                    self.run.pop_front();
                }
            }
        }
        self.state(t)
    }

    fn state(&mut self, t: f64) -> Held {
        if self.run.is_empty() {
            return Held::Waiting;
        }
        let mut v: Vec<f64> = self.run.iter().map(|r| r.1).collect();
        v.sort_by(f64::total_cmp);
        let med = v[v.len() / 2];
        let spread = v[v.len() - 1] - v[0];
        if self.since.is_some_and(|s| t - s >= STEADY_FOR) && spread <= WOBBLE {
            self.held = Some(med.round() as i32);
            Held::Steady(med)
        } else {
            Held::Wobbly(med)
        }
    }
}

/// A note's name with its octave, as a horn player says it: flats ("B\u{266d}3"), F sharp, "C5".
pub fn name(midi: i32) -> String {
    const NAMES: [&str; 12] = [
        "C",
        "D\u{266d}",
        "D",
        "E\u{266d}",
        "E",
        "F",
        "F\u{266f}",
        "G",
        "A\u{266d}",
        "A",
        "B\u{266d}",
        "B",
    ];
    format!(
        "{}{}",
        NAMES[midi.rem_euclid(12) as usize],
        midi.div_euclid(12) - 1
    )
}

/// The page's words: (headline, the line under it). `shift`: how far the horn's notes are written above the sound.
pub fn words(kind: Kind, shift: i32, h: Held) -> (String, String) {
    let noun = crate::setup_words::words(kind).noun;
    let sounds = |m: i32| {
        if shift == 0 {
            String::new()
        } else {
            format!(" It sounds as concert {}.", name(m))
        }
    };
    match h {
        Held::Waiting => (
            "Play one long note".into(),
            format!("Any comfortable note on your {noun}. Hold it for a few seconds at one volume."),
        ),
        Held::Wobbly(m) => {
            let r = m.round() as i32;
            (
                format!("Hearing {}: hold it steady", name(r + shift)),
                format!("Keep the note going at one volume.{}", sounds(r)),
            )
        }
        Held::Steady(m) => {
            let r = m.round() as i32;
            (
                format!("Steady: {}", name(r + shift)),
                format!(
                    "The app hears your {noun} clearly.{} Next when you're ready.",
                    sounds(r)
                ),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_held_for_a_second_is_steady() {
        let mut s = Steady::default();
        assert_eq!(s.feed(0.0, None), Held::Waiting);
        let mut t = 0.0;
        let mut h = Held::Waiting;
        while t < 0.9 {
            h = s.feed(t, Some(60.05 + 0.1 * (t * 7.0).sin()));
            t += 0.05;
        }
        assert!(matches!(h, Held::Wobbly(_)), "{h:?}");
        while t < 1.2 {
            h = s.feed(t, Some(60.05));
            t += 0.05;
        }
        assert!(matches!(h, Held::Steady(m) if (m - 60.05).abs() < 0.1), "{h:?}");
        assert_eq!(s.held, Some(60));
    }

    #[test]
    fn a_wandering_note_or_a_new_one_is_not_steady() {
        let mut s = Steady::default();
        let mut t = 0.0;
        let mut h = Held::Waiting;
        // half a semitone of wander
        while t < 2.0 {
            h = s.feed(t, Some(60.0 + 0.25 * (t * 8.0).sin()));
            t += 0.05;
        }
        assert!(matches!(h, Held::Wobbly(_)), "{h:?}");
        // a new note starts the second again
        let mut s = Steady::default();
        let mut t = 0.0;
        while t < 0.8 {
            s.feed(t, Some(60.0));
            t += 0.05;
        }
        while t < 1.5 {
            h = s.feed(t, Some(62.0));
            t += 0.05;
        }
        assert!(matches!(h, Held::Wobbly(_)), "{h:?}");
        // and stopping for a breath ends it
        assert_eq!(s.feed(t + 0.6, None), Held::Waiting);
    }

    #[test]
    fn the_note_is_named_in_the_horn_s_key() {
        // a trumpet's concert B-flat 3 is its C4; an alto's concert D-flat 4 is its B-flat 4
        let (h, d) = words(Kind::Trumpet, 2, Held::Steady(58.0));
        assert_eq!(h, "Steady: C4");
        assert!(d.contains("concert B\u{266d}3"), "{d}");
        let (h, _) = words(Kind::AltoSax, 9, Held::Wobbly(61.1));
        assert!(h.starts_with("Hearing B\u{266d}4"), "{h}");
        // a trombone reads concert pitch: no second name
        let (h, d) = words(Kind::Trombone, 0, Held::Steady(46.0));
        assert_eq!(h, "Steady: B\u{266d}2");
        assert!(!d.contains("concert"), "{d}");
    }
}
