//! A song's harmony track (feedpak spec section 7.8, `harmony.json`, new in this fork): the chords the song is,
//! as time-ordered events, each applying until the next. `root: null` is "no chord" (N.C.).
//!
//! The track is reference data only: it is drawn over the tab and the staff, and never used to score what is played
//! (the spec's honesty rule).
//!
//! A chord chart laid on a recording can write one (`ireal::ChordPart::harmony`). It marks the file with
//! `"source": "chord_chart"` (the schema allows extra fields), so the app rewrites or removes only a track it wrote
//! itself: a song's own `harmony.json` is never touched.

use serde_json::{Value, json};

/// The `source` a harmony track written from a chord chart carries.
pub const FROM_CHART: &str = "chord_chart";
/// The `source` of a track the song engine found from the recording: a draft, which a chord chart laid on the song
/// replaces (the chart is somebody's own reading of the song; the draft can be found again).
pub const FROM_AUDIO: &str = "audio";
/// The file a chart's harmony track is written to.
pub const FILE: &str = "harmony.json";

/// One event: from `t` (seconds) until the next, this chord. `root: None` is N.C.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub t: f64,
    /// "G", "F#", "Bb"; None: no chord.
    pub root: Option<String>,
    /// A token of the spec's shared chord-quality vocabulary ("maj", "m", "maj7", "m7", "7", "m7b5", "dim7",
    /// "sus4", ...); empty when there is none (N.C.).
    pub quality: String,
    /// A slash chord's bass note, when it isn't the root.
    pub bass: Option<String>,
}

impl Event {
    pub fn no_chord(t: f64) -> Event {
        Event {
            t,
            root: None,
            quality: String::new(),
            bass: None,
        }
    }

    pub fn is_no_chord(&self) -> bool {
        self.root.is_none()
    }

    /// The same chord (the time aside).
    pub fn same_chord(&self, o: &Event) -> bool {
        self.root == o.root && self.quality == o.quality && self.bass == o.bass
    }
}

/// A song's harmony track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Harmony {
    pub events: Vec<Event>,
    /// The key the chords are spelled in ("F", "D-"), when the writer knew it (an extra field, this fork's).
    pub key: Option<String>,
    /// Who wrote it: `FROM_CHART` for a chord chart laid on the recording (an extra field, this fork's).
    pub source: Option<String>,
}

impl Harmony {
    /// Written by a chord chart (and so the app's to rewrite or remove).
    pub fn from_chart(&self) -> bool {
        self.source.as_deref() == Some(FROM_CHART)
    }

    pub fn to_json(&self) -> Value {
        let events: Vec<Value> = self
            .events
            .iter()
            .map(|e| {
                let mut o = serde_json::Map::new();
                o.insert("t".into(), json!((e.t * 1000.0).round() / 1000.0));
                match &e.root {
                    None => {
                        o.insert("root".into(), Value::Null);
                    }
                    Some(r) => {
                        o.insert("root".into(), json!(r));
                        if !e.quality.is_empty() {
                            o.insert("quality".into(), json!(e.quality));
                        }
                        if let Some(b) = e.bass.as_ref().filter(|b| *b != r) {
                            o.insert("bass".into(), json!(b));
                        }
                    }
                }
                Value::Object(o)
            })
            .collect();
        let mut v = serde_json::Map::new();
        v.insert("version".into(), json!(1));
        if let Some(s) = &self.source {
            v.insert("source".into(), json!(s));
        }
        if let Some(k) = &self.key {
            v.insert("key".into(), json!(k));
        }
        v.insert("events".into(), Value::Array(events));
        Value::Object(v)
    }

    /// Read a `harmony.json`. Refused when it doesn't follow the spec's schema (`check_schema`); events come out in
    /// time order, a missing `root` read as N.C. (as the spec says).
    pub fn from_json(v: &Value) -> Result<Harmony, String> {
        check_schema(v)?;
        let s = |x: Option<&Value>| x.and_then(|x| x.as_str()).map(str::to_string);
        let mut events: Vec<Event> = v["events"]
            .as_array()
            .map(|a| a.as_slice())
            .unwrap_or_default()
            .iter()
            .map(|e| Event {
                t: e["t"].as_f64().unwrap_or(0.0),
                root: s(e.get("root")).filter(|r| !r.trim().is_empty()),
                quality: s(e.get("quality")).unwrap_or_default(),
                bass: s(e.get("bass")).filter(|b| !b.trim().is_empty()),
            })
            .collect();
        events.sort_by(|a, b| a.t.total_cmp(&b.t));
        Ok(Harmony {
            events,
            key: s(v.get("key")),
            source: s(v.get("source")),
        })
    }

    /// The chord sounding at `t` (None before the first event, or in an N.C.).
    pub fn at(&self, t: f64) -> Option<&Event> {
        let i = self.events.partition_point(|e| e.t <= t);
        self.events[..i].last().filter(|e| !e.is_no_chord())
    }
}

/// The spec's JSON schema for `harmony.json` (`schemas/harmony.schema.json`), checked by hand: an object with an
/// integer `version` of 1 or more and an `events` list; each event an object with a number `t`, a `root` that is a
/// string or null, and `quality`, `rn` and `bass` strings when present. Extra fields are allowed.
pub fn check_schema(v: &Value) -> Result<(), String> {
    let o = v.as_object().ok_or("a harmony track is an object")?;
    match o.get("version") {
        Some(Value::Number(n)) if n.as_u64().is_some_and(|n| n >= 1) => {}
        Some(_) => return Err("its version isn't a whole number from 1".into()),
        None => return Err("it has no version".into()),
    }
    let events = o
        .get("events")
        .ok_or("it has no events")?
        .as_array()
        .ok_or("its events aren't a list")?;
    for (i, e) in events.iter().enumerate() {
        let e = e
            .as_object()
            .ok_or_else(|| format!("event {i} isn't an object"))?;
        if !e.get("t").is_some_and(Value::is_number) {
            return Err(format!("event {i} has no time (t)"));
        }
        if !e.get("root").is_none_or(|r| r.is_string() || r.is_null()) {
            return Err(format!("event {i}'s root isn't a note name or null"));
        }
        for k in ["quality", "rn", "bass"] {
            if !e.get(k).is_none_or(Value::is_string) {
                return Err(format!("event {i}'s {k} isn't text"));
            }
        }
    }
    Ok(())
}

// -- in a song folder ------------------------------------------------------------------------------------------------

fn read_manifest(pack: &std::path::Path) -> Result<Value, String> {
    let path = pack.join("manifest.yaml");
    let text =
        std::fs::read_to_string(&path).map_err(|e| format!("couldn't read {}: {e}", path.display()))?;
    let v: Value = serde_norway::from_str(&text).map_err(|e| e.to_string())?;
    if !v.is_object() {
        return Err("the song's manifest isn't a map".into());
    }
    Ok(v)
}

fn write_manifest(pack: &std::path::Path, manifest: &Value) -> Result<(), String> {
    let yaml = serde_norway::to_string(manifest).map_err(|e| e.to_string())?;
    std::fs::write(pack.join("manifest.yaml"), yaml.as_bytes())
        .map_err(|e| format!("couldn't write {}: {e}", pack.display()))
}

/// Who a song folder's harmony track is: none, the chart's (at this path), the song engine's draft from the
/// recording (at this path), or the song's own.
#[derive(Debug, PartialEq)]
enum Whose {
    Free,
    Chart(String),
    Draft(String),
    Song,
}

fn whose(pack: &std::path::Path, manifest: &Value) -> Whose {
    let named = manifest
        .get("harmony")
        .and_then(Value::as_str)
        .map(str::to_string);
    let rel = named.clone().unwrap_or_else(|| FILE.to_string());
    let Ok(rel_ok) = crate::feedpak::safe_relpath(&rel) else {
        return Whose::Song; // (a path we wouldn't write to: left alone)
    };
    let path = pack.join(rel_ok);
    if !path.exists() {
        return Whose::Free;
    }
    let source = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.get("source").and_then(Value::as_str).map(str::to_string));
    match source.as_deref() {
        Some(FROM_CHART) => Whose::Chart(rel),
        Some(FROM_AUDIO) => Whose::Draft(rel),
        _ => Whose::Song,
    }
}

/// What writing a chart's harmony track did.
#[derive(Debug, PartialEq, Eq)]
pub enum Wrote {
    /// `harmony.json` written and named in the manifest.
    Written,
    /// The song has a harmony track of its own: left as it is, nothing written.
    KeptTheSongs,
}

/// Write a chart's harmony track `h` into the song folder `pack` and name it in the manifest (`harmony`). A track
/// the song had of its own (not written by a chart) is kept, and nothing is written. A draft the song engine found
/// from the recording is replaced, and the manifest's note of what found it goes with it.
pub fn write_chart_harmony(pack: &std::path::Path, h: &Harmony) -> Result<Wrote, String> {
    let mut manifest = read_manifest(pack)?;
    let rel = match whose(pack, &manifest) {
        Whose::Song => return Ok(Wrote::KeptTheSongs),
        Whose::Chart(rel) | Whose::Draft(rel) => rel,
        Whose::Free => FILE.to_string(),
    };
    let had_draft = manifest
        .as_object_mut()
        .is_some_and(|m| m.remove("harmony_detection").is_some());
    let mut h = h.clone();
    h.source = Some(FROM_CHART.into());
    let bytes = serde_json::to_vec_pretty(&h.to_json()).map_err(|e| e.to_string())?;
    std::fs::write(pack.join(&rel), bytes).map_err(|e| format!("couldn't write {}: {e}", pack.display()))?;
    if had_draft || manifest.get("harmony").and_then(Value::as_str) != Some(rel.as_str()) {
        manifest["harmony"] = json!(rel);
        write_manifest(pack, &manifest)?;
    }
    Ok(Wrote::Written)
}

/// Remove a chart's harmony track from the song folder `pack`, and its manifest key. A song's own track is kept.
/// True when one was removed.
pub fn remove_chart_harmony(pack: &std::path::Path) -> Result<bool, String> {
    let mut manifest = read_manifest(pack)?;
    let Whose::Chart(rel) = whose(pack, &manifest) else {
        return Ok(false);
    };
    std::fs::remove_file(pack.join(&rel)).map_err(|e| format!("couldn't remove {rel}: {e}"))?;
    if let Some(m) = manifest.as_object_mut()
        && m.get("harmony").and_then(Value::as_str) == Some(rel.as_str())
    {
        m.remove("harmony");
        write_manifest(pack, &manifest)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made_up() -> Harmony {
        Harmony {
            events: vec![
                Event {
                    t: 0.5,
                    root: Some("F".into()),
                    quality: "maj7".into(),
                    bass: None,
                },
                Event {
                    t: 2.5,
                    root: Some("C".into()),
                    quality: "7".into(),
                    bass: Some("E".into()),
                },
                Event::no_chord(4.5),
            ],
            key: Some("F".into()),
            source: Some(FROM_CHART.into()),
        }
    }

    #[test]
    fn a_harmony_track_goes_round_through_json_and_follows_the_schema() {
        let h = made_up();
        let v = h.to_json();
        check_schema(&v).unwrap();
        assert_eq!(
            v["events"][1],
            json!({"t": 2.5, "root": "C", "quality": "7", "bass": "E"})
        );
        // N.C.: a null root, nothing else
        assert_eq!(v["events"][2], json!({"t": 4.5, "root": null}));
        assert_eq!(v["source"], FROM_CHART);
        assert_eq!(Harmony::from_json(&v).unwrap(), h);
        // the spec's own example reads (a roman numeral, no source: the song's own)
        let spec = json!({"version": 1, "events": [
            {"t": 0.0, "root": "G", "quality": "maj7", "rn": "I"},
            {"t": 2.0, "root": "E", "quality": "m7", "rn": "vi", "bass": "G"},
            {"t": 6.0}
        ]});
        let back = Harmony::from_json(&spec).unwrap();
        assert!(!back.from_chart());
        assert_eq!(back.events[1].bass.as_deref(), Some("G"));
        assert!(back.events[2].is_no_chord()); // (no root at all: N.C., as the spec says)
        assert_eq!(back.at(3.0).and_then(|e| e.root.as_deref()), Some("E"));
        assert!(back.at(7.0).is_none());
        // what the schema refuses
        for bad in [
            json!({"events": []}),
            json!({"version": 0, "events": []}),
            json!({"version": 1}),
            json!({"version": 1, "events": [{"root": "C"}]}),
            json!({"version": 1, "events": [{"t": "1", "root": "C"}]}),
            json!({"version": 1, "events": [{"t": 1, "root": 3}]}),
            json!({"version": 1, "events": [{"t": 1, "root": "C", "quality": 7}]}),
        ] {
            assert!(check_schema(&bad).is_err(), "{bad}");
        }
    }

    fn pack(dir: &std::path::Path, extra: &str) -> std::path::PathBuf {
        let p = dir.join("Song.feedpak");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(
            p.join("manifest.yaml"),
            format!("title: Song\nartist: Band\nduration: 60\n{extra}arrangements:\n- id: lead\n  file: lead.json\nstems:\n- id: full\n  file: full.ogg\n"),
        )
        .unwrap();
        p
    }

    fn manifest(p: &std::path::Path) -> Value {
        serde_norway::from_str(&std::fs::read_to_string(p.join("manifest.yaml")).unwrap()).unwrap()
    }

    #[test]
    fn a_chart_replaces_chords_found_from_the_recording_and_removing_it_leaves_none() {
        let dir = tempfile::tempdir().unwrap();
        let p = pack(
            dir.path(),
            "harmony: harmony.json\nharmony_detection:\n  engine: lv-chordia\n",
        );
        let found =
            json!({"version": 1, "source": FROM_AUDIO, "events": [{"t": 0.0, "root": "A", "quality": "m7"}]});
        std::fs::write(p.join(FILE), serde_json::to_vec(&found).unwrap()).unwrap();
        // the draft is not the chart's to remove
        assert!(!remove_chart_harmony(&p).unwrap());
        assert!(p.join(FILE).exists());
        // a chart laid on the song takes the draft's place, and the note of what found it goes
        assert_eq!(write_chart_harmony(&p, &made_up()).unwrap(), Wrote::Written);
        let now: Value = serde_json::from_slice(&std::fs::read(p.join(FILE)).unwrap()).unwrap();
        assert_eq!(now["source"], FROM_CHART);
        assert_eq!(now["events"][0]["root"], "F");
        let m = manifest(&p);
        assert_eq!(m["harmony"], "harmony.json");
        assert!(m.get("harmony_detection").is_none());
        // the chart removed: no chord track (the draft is not brought back; it can be found again)
        assert!(remove_chart_harmony(&p).unwrap());
        assert!(!p.join(FILE).exists());
        assert!(manifest(&p).get("harmony").is_none());
    }

    #[test]
    fn a_charts_harmony_is_written_rewritten_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let p = pack(dir.path(), "");
        let mut h = made_up();
        h.source = None; // (the writer marks it)
        assert_eq!(write_chart_harmony(&p, &h).unwrap(), Wrote::Written);
        assert_eq!(manifest(&p)["harmony"], FILE);
        let mut pk = crate::feedpak::FeedpakPackage::open(&p).unwrap();
        let read = pk.harmony().unwrap();
        assert!(read.from_chart());
        assert_eq!(read.events.len(), 3);
        // written again (the chart moved): the same file, the new chords
        h.events[0].root = Some("G".into());
        assert_eq!(write_chart_harmony(&p, &h).unwrap(), Wrote::Written);
        let mut pk = crate::feedpak::FeedpakPackage::open(&p).unwrap();
        assert_eq!(pk.harmony().unwrap().events[0].root.as_deref(), Some("G"));
        // removed with its key; the rest of the manifest kept
        assert!(remove_chart_harmony(&p).unwrap());
        assert!(!p.join(FILE).exists());
        let m = manifest(&p);
        assert!(m.get("harmony").is_none());
        assert_eq!(
            (m["title"].as_str(), m["stems"][0]["id"].as_str()),
            (Some("Song"), Some("full"))
        );
        assert!(!remove_chart_harmony(&p).unwrap());
    }

    #[test]
    fn a_songs_own_harmony_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let own = r#"{"version": 1, "events": [{"t": 0.0, "root": "E", "quality": "m"}]}"#;
        // named in the manifest
        let p = pack(dir.path(), "harmony: harmony.json\n");
        std::fs::write(p.join(FILE), own).unwrap();
        assert_eq!(write_chart_harmony(&p, &made_up()).unwrap(), Wrote::KeptTheSongs);
        assert!(!remove_chart_harmony(&p).unwrap());
        assert_eq!(std::fs::read_to_string(p.join(FILE)).unwrap(), own);
        assert_eq!(manifest(&p)["harmony"], FILE);
        // under another name
        let d2 = tempfile::tempdir().unwrap();
        let p = pack(d2.path(), "harmony: chords/progression.json\n");
        std::fs::create_dir_all(p.join("chords")).unwrap();
        std::fs::write(p.join("chords/progression.json"), own).unwrap();
        assert_eq!(write_chart_harmony(&p, &made_up()).unwrap(), Wrote::KeptTheSongs);
        assert!(!p.join(FILE).exists());
        assert_eq!(manifest(&p)["harmony"], "chords/progression.json");
        // a harmony.json the manifest doesn't name, not the chart's: left alone too
        let d3 = tempfile::tempdir().unwrap();
        let p = pack(d3.path(), "");
        std::fs::write(p.join(FILE), own).unwrap();
        assert_eq!(write_chart_harmony(&p, &made_up()).unwrap(), Wrote::KeptTheSongs);
        assert_eq!(std::fs::read_to_string(p.join(FILE)).unwrap(), own);
        assert!(manifest(&p).get("harmony").is_none());
    }
}
