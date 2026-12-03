//! The song's harmony track over the tab and the staff (new in this fork, plan item 16): each chord of the song's
//! `harmony.json` (feedpak spec section 7.8) written above the bar where it starts, on a line of its own over the
//! section names. A chord chart laid on a recording writes one. The chords follow the song's pitch and the
//! instrument the lead sheet writes for (Concert, B♭, E♭, F), as the lead sheet's do. Shown only: never scored.
//!
//! config.json: `tab_harmony` (the line shown; on unless switched off), `chart_harmony` (a chart laid on a
//! recording writes its chords as the song's harmony track; on unless switched off), `lead_sheet_for` (the lead
//! sheet's).

use qrs_formats::harmony::{Event, Harmony};
use qrs_formats::ireal::{Chord, key_uses_flats, transpose_key};

/// The line over the bars is shown.
pub const KEY_SHOW: &str = "tab_harmony";
/// A chart laid on a recording writes its chords as the song's harmony track.
pub const KEY_LAY: &str = "chart_harmony";

/// A song's harmony track, and its chords as written now.
pub struct Marks {
    pub track: Harmony,
    /// The key the track is in, as the lead sheet writes keys ("F", "D-").
    key: String,
    /// The half steps the chords are moved, and the chords so: (time, as written).
    shown: Option<(i32, Vec<(f64, String)>)>,
}

impl Marks {
    pub fn new(track: Harmony) -> Marks {
        Marks {
            key: key_of(&track),
            track,
            shown: None,
        }
    }

    /// The chords moved `semis` half steps (the song's pitch and the instrument's), each where it starts.
    pub fn update(&mut self, semis: i32) {
        if self.shown.as_ref().is_some_and(|(s, _)| *s == semis) {
            return;
        }
        let flats = key_uses_flats(&transpose_key(&self.key, semis));
        let list = self
            .track
            .events
            .iter()
            .map(|e| (e.t, chord_text(e, semis, flats)))
            .collect();
        self.shown = Some((semis, list));
    }

    /// As last `update`d.
    pub fn marks(&self) -> &[(f64, String)] {
        self.shown.as_ref().map_or(&[], |(_, v)| v.as_slice())
    }
}

/// The key a track is in, written as the lead sheet writes keys ("F", "D-"): its own when it names one ("Dm" or
/// "D-"), else a guess from its last chord (songs mostly end at home).
pub fn key_of(h: &Harmony) -> String {
    if let Some(k) = h.key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        return match k.strip_suffix('m').or_else(|| k.strip_suffix('-')) {
            Some(root) => format!("{root}-"),
            None => k.to_string(),
        };
    }
    match h.events.iter().rev().find(|e| !e.is_no_chord()) {
        Some(e) => {
            let minor = e.quality.starts_with('m') && !e.quality.starts_with("maj");
            format!(
                "{}{}",
                e.root.as_deref().unwrap_or("C"),
                if minor { "-" } else { "" }
            )
        }
        None => "C".into(),
    }
}

/// A chord as a person reads it, moved `semis` half steps and spelled with flats or sharps: "Cmaj7", "Bb7/D",
/// "Em7b5"; a major triad is the root alone; "N.C." for no chord.
pub fn chord_text(e: &Event, semis: i32, flats: bool) -> String {
    let Some(root) = &e.root else {
        return "N.C.".into();
    };
    let c = Chord {
        root: root.clone(),
        quality: String::new(),
        bass: e.bass.clone(),
    }
    .transposed(semis, flats);
    let q = if e.quality == "maj" {
        ""
    } else {
        e.quality.as_str()
    };
    match &c.bass {
        Some(b) if *b != c.root => format!("{}{q}/{b}", c.root),
        _ => format!("{}{q}", c.root),
    }
}

/// Screenshots: a made-up chart's chords laid on a song's found beats (time, a bar starts there), as a chart laid
/// on a recording writes them: a slash chord, a suspended chord, and a bar of N.C. among them.
pub fn staged(beats: &[(f64, bool)]) -> Option<Harmony> {
    let chart = qrs_formats::ireal::Chart {
        title: "Made Up Changes".into(),
        composer: "Tester Ann".into(),
        style: "Medium Swing".into(),
        key: "D".into(),
        comp_style: String::new(),
        bpm: 0,
        repeats: 0,
        progression: "*A[T44D^7 |A7/C# |B-7 E7 |A7sus A7 |G^7 |F#-7 B7 |E-7 A7 |n Z".into(),
    };
    let part = qrs_formats::ireal::ChordPart::on_beats(&chart, beats, Default::default(), 0).ok()?;
    Some(part.harmony(beats))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(t: f64, root: Option<&str>, q: &str, bass: Option<&str>) -> Event {
        Event {
            t,
            root: root.map(Into::into),
            quality: q.into(),
            bass: bass.map(Into::into),
        }
    }

    #[test]
    fn the_chords_follow_the_pitch_and_the_instrument() {
        let h = Harmony {
            events: vec![
                ev(1.0, Some("F"), "maj7", None),
                ev(2.0, Some("C"), "7", Some("E")),
                ev(3.0, Some("Bb"), "maj", None),
                ev(4.0, None, "", None),
            ],
            key: Some("F".into()),
            source: None,
        };
        let mut m = Marks::new(h);
        m.update(0);
        let names: Vec<&str> = m.marks().iter().map(|x| x.1.as_str()).collect();
        assert_eq!(names, ["Fmaj7", "C7/E", "Bb", "N.C."]);
        // the song up a half step: in Gb, flats
        m.update(1);
        assert_eq!(m.marks()[1].1, "Db7/F");
        // written for a Bb instrument (two half steps up, the lead sheet's): in G, sharps
        m.update(super::super::leadsheet::FOR[1].2);
        assert_eq!(m.marks()[0].1, "Gmaj7");
        assert_eq!(m.marks()[1].1, "D7/F#");
        assert_eq!(m.marks()[0].0, 1.0);
    }

    #[test]
    fn a_track_with_no_key_is_spelled_from_its_last_chord() {
        let h = Harmony {
            events: vec![ev(0.0, Some("E"), "m", None), ev(1.0, Some("B"), "7", None)],
            key: None,
            source: None,
        };
        assert_eq!(key_of(&h), "B");
        let h = Harmony {
            events: vec![ev(0.0, Some("B"), "7", None), ev(1.0, Some("E"), "m7", None)],
            ..h
        };
        assert_eq!(key_of(&h), "E-");
        assert_eq!(
            key_of(&Harmony {
                key: Some("Dm".into()),
                ..h
            }),
            "D-"
        );
    }
}
