//! Shortcuts from MIDI keys (new in this fork): a key, a pad or a button on a MIDI device can run one of the song
//! player's actions (play, loop, slower...), so the hands stay on the instrument.
//!
//! A mapping is made by playing: choose an action in Settings, press Learn, press the key. It is kept for that
//! device. A mapped key is taken out of what the app treats as played notes, its release too, so it never lights
//! a key or counts as a note. config.json: `midi_shortcuts`.

use std::collections::{BTreeSet, HashMap};

use qrs_library::Config;
use qrs_midi::{Event, Kind, note_name};
use serde::{Deserialize, Serialize};

pub const KEY: &str = "midi_shortcuts";

/// The actions a MIDI key can run: (the song player's name for it, what the person reads). The ones worth
/// reaching without leaving the instrument.
pub const ACTIONS: &[(&str, &str)] = &[
    ("play", "Play, pause"),
    ("rewind", "Rewind 5 seconds"),
    ("start", "Restart"),
    ("back", "Back"),
    ("fwd", "Forward"),
    ("prev_section", "Previous section"),
    ("next_section", "Next section"),
    ("loop_section", "Loop this section"),
    ("loop_start", "Loop start"),
    ("loop_end", "Loop end"),
    ("clear_loop", "Clear the loop"),
    ("slower", "Slower"),
    ("faster", "Faster"),
    ("continuous", "Continuous loop"),
    ("nbn", "Note by note"),
    ("review", "Review the run"),
    ("part", "Next part"),
    ("song_synth", "Recorded or synth"),
];

/// What the person reads for an action.
pub fn label(action: &str) -> &'static str {
    ACTIONS.iter().find(|a| a.0 == action).map_or("", |a| a.1)
}

/// What on a device runs an action: a note key or pad, or a control (a button, a pedal).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trigger {
    Note(u8),
    Control(u8),
}

impl Trigger {
    /// The trigger a press is, if the event is one: a key going down, or a control at its upper half.
    pub fn of(kind: Kind) -> Option<Trigger> {
        match kind {
            Kind::NoteOn { note, .. } => Some(Trigger::Note(note)),
            Kind::Control { number, value } if value >= 64 => Some(Trigger::Control(number)),
            _ => None,
        }
    }

    pub fn words(self) -> String {
        match self {
            Trigger::Note(n) => note_name(n),
            Trigger::Control(c) => format!("control {c}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    pub action: String,
    pub device: String,
    pub trigger: Trigger,
}

impl Binding {
    /// "C2 on Example Keys".
    pub fn words(&self) -> String {
        format!("{} on {}", self.trigger.words(), self.device)
    }
}

/// Every mapping, one for an action at most.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map(pub Vec<Binding>);

impl Map {
    /// From config.json. What isn't a mapping of a known action is left out.
    pub fn load(cfg: &Config) -> Map {
        let list: Vec<Binding> = cfg
            .get(KEY)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let mut map = Map::default();
        for b in list {
            if ACTIONS.iter().any(|a| a.0 == b.action) && map.of(&b.action).is_none() {
                map.0.push(b);
            }
        }
        map
    }

    pub fn save(&self, cfg: &mut Config) {
        if self.0.is_empty() {
            cfg.remove(KEY);
        } else if let Ok(v) = serde_json::to_value(&self.0) {
            cfg.set(KEY, v);
        }
        let _ = cfg.save();
    }

    /// The mapping an action has.
    pub fn of(&self, action: &str) -> Option<&Binding> {
        self.0.iter().find(|b| b.action == action)
    }

    /// The action a trigger on a device runs.
    pub fn action_of(&self, device: &str, trigger: Trigger) -> Option<&str> {
        self.0
            .iter()
            .find(|b| b.device == device && b.trigger == trigger)
            .map(|b| b.action.as_str())
    }

    /// Map a trigger to an action. A trigger that runs another action is not moved: `Err` names that action, for
    /// the app to ask first (`move_to` then moves it).
    pub fn bind(&mut self, action: &str, device: &str, trigger: Trigger) -> Result<(), String> {
        match self.action_of(device, trigger) {
            Some(had) if had != action => Err(had.to_string()),
            _ => {
                self.move_to(action, device, trigger);
                Ok(())
            }
        }
    }

    /// Map a trigger to an action, taking it from whichever action had it.
    pub fn move_to(&mut self, action: &str, device: &str, trigger: Trigger) {
        self.0
            .retain(|b| b.action != action && !(b.device == device && b.trigger == trigger));
        self.0.push(Binding {
            action: action.to_string(),
            device: device.to_string(),
            trigger,
        });
    }

    pub fn clear(&mut self, action: &str) {
        self.0.retain(|b| b.action != action);
    }
}

/// Sorts a frame's MIDI events into the actions to run and the events left as playing.
#[derive(Default)]
pub struct Router {
    /// Each control's last value, to run its action once as it goes up, not on every step of a knob.
    controls: HashMap<(String, u8), u8>,
    /// The notes held now that are playing (not shortcuts), lowest first.
    held: BTreeSet<u8>,
}

impl Router {
    /// The actions these events run, in order, and the events that are playing. A mapped key's press runs its
    /// action; its press and its release are both kept out of the playing.
    pub fn route(&mut self, map: &Map, events: Vec<Event>) -> (Vec<String>, Vec<Event>) {
        let (mut actions, mut playing) = (Vec::new(), Vec::new());
        for ev in events {
            let mapped = match ev.kind {
                Kind::NoteOn { note, .. } | Kind::NoteOff { note } => {
                    map.action_of(&ev.device, Trigger::Note(note))
                }
                Kind::Control { number, .. } => map.action_of(&ev.device, Trigger::Control(number)),
            };
            match (mapped, ev.kind) {
                (Some(action), Kind::NoteOn { .. }) => actions.push(action.to_string()),
                (Some(_), Kind::NoteOff { .. }) => {}
                (Some(action), Kind::Control { number, value }) => {
                    let was = self
                        .controls
                        .insert((ev.device.clone(), number), value)
                        .unwrap_or(0);
                    if value >= 64 && was < 64 {
                        actions.push(action.to_string());
                    }
                }
                (None, kind) => {
                    match kind {
                        Kind::NoteOn { note, .. } => {
                            self.held.insert(note);
                        }
                        Kind::NoteOff { note } => {
                            self.held.remove(&note);
                        }
                        Kind::Control { .. } => {}
                    }
                    playing.push(ev);
                }
            }
        }
        (actions, playing)
    }

    /// The notes held now, shortcuts left out.
    pub fn held(&self) -> Vec<u8> {
        self.held.iter().copied().collect()
    }

    /// No device is connected any more: nothing is held.
    pub fn clear(&mut self) {
        self.held.clear();
        self.controls.clear();
    }
}

/// Learning a mapping in Settings: which action waits for a key, and a key that already runs another action.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Learning {
    #[default]
    Idle,
    /// This action takes the next key pressed.
    Waiting(String),
    /// The key pressed already runs `had`: asked before it is moved to `action`.
    Clash {
        action: String,
        device: String,
        trigger: Trigger,
        had: String,
    },
}

impl Learning {
    /// Events while learning: the first press is the key. Returns true when the map changed.
    pub fn take(&mut self, map: &mut Map, events: &[Event]) -> bool {
        let Learning::Waiting(action) = self.clone() else {
            return false;
        };
        let Some((ev, trigger)) = events.iter().find_map(|e| Trigger::of(e.kind).map(|t| (e, t))) else {
            return false;
        };
        match map.bind(&action, &ev.device, trigger) {
            Ok(()) => {
                *self = Learning::Idle;
                true
            }
            Err(had) => {
                *self = Learning::Clash {
                    action,
                    device: ev.device.clone(),
                    trigger,
                    had,
                };
                false
            }
        }
    }

    /// The answer to a clash: move the key, or leave it where it was.
    pub fn answer(&mut self, map: &mut Map, move_it: bool) -> bool {
        let Learning::Clash {
            action,
            device,
            trigger,
            ..
        } = self.clone()
        else {
            return false;
        };
        *self = Learning::Idle;
        if move_it {
            map.move_to(&action, &device, trigger);
        }
        move_it
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn ev(device: &str, kind: Kind) -> Event {
        Event {
            device: device.into(),
            channel: 0,
            kind,
            at: Instant::now(),
        }
    }
    fn on(note: u8) -> Kind {
        Kind::NoteOn { note, velocity: 90 }
    }
    fn off(note: u8) -> Kind {
        Kind::NoteOff { note }
    }
    fn cc(number: u8, value: u8) -> Kind {
        Kind::Control { number, value }
    }

    #[test]
    fn mappings_are_saved_and_read_back() {
        let dir = std::env::temp_dir().join(format!("qrs-midikeys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::load(dir.join("config.json"));
        assert_eq!(Map::load(&cfg), Map::default());
        let mut map = Map::default();
        map.bind("play", "Example Keys", Trigger::Note(36)).unwrap();
        map.bind("loop_section", "Pads", Trigger::Control(20)).unwrap();
        map.save(&mut cfg);
        let again = Map::load(&Config::load(dir.join("config.json")));
        assert_eq!(again, map);
        assert_eq!(again.of("play").unwrap().words(), "C2 on Example Keys");
        assert_eq!(again.of("loop_section").unwrap().words(), "control 20 on Pads");
        // cleared: gone from the file too
        map.clear("play");
        map.clear("loop_section");
        map.save(&mut cfg);
        assert!(
            !std::fs::read_to_string(dir.join("config.json"))
                .unwrap()
                .contains(KEY)
        );
        // what isn't a mapping of a known action is left out when read
        cfg.set(
            KEY,
            serde_json::json!([
                {"action": "format_disk", "device": "x", "trigger": {"note": 1}},
                {"action": "play", "device": "Keys", "trigger": {"note": 36}},
                {"action": "play", "device": "Keys", "trigger": {"note": 37}},
            ]),
        );
        let read = Map::load(&cfg);
        assert_eq!(read.0.len(), 1);
        assert_eq!(read.of("play").unwrap().trigger, Trigger::Note(36));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_key_runs_one_action_and_a_clash_is_asked_about() {
        let mut map = Map::default();
        map.bind("play", "Keys", Trigger::Note(36)).unwrap();
        // the same key again for the same action is no clash; for another action it is, and nothing moves
        assert_eq!(map.bind("play", "Keys", Trigger::Note(36)), Ok(()));
        assert_eq!(map.bind("rewind", "Keys", Trigger::Note(36)), Err("play".into()));
        assert_eq!(map.action_of("Keys", Trigger::Note(36)), Some("play"));
        assert_eq!(map.of("rewind"), None);
        // the same key on another device is another key
        assert_eq!(map.bind("rewind", "Pads", Trigger::Note(36)), Ok(()));
        // an action takes a new key: its old one is free again
        map.bind("play", "Keys", Trigger::Note(38)).unwrap();
        assert_eq!(map.action_of("Keys", Trigger::Note(36)), None);
        assert_eq!(map.0.len(), 2);
        // moved on purpose: the action that had it has none now
        map.move_to("rewind", "Keys", Trigger::Note(38));
        assert_eq!(map.action_of("Keys", Trigger::Note(38)), Some("rewind"));
        assert_eq!(map.of("play"), None);
    }

    #[test]
    fn a_mapped_key_runs_its_action_and_is_not_played() {
        let mut map = Map::default();
        map.bind("play", "Keys", Trigger::Note(36)).unwrap();
        map.bind("loop_section", "Keys", Trigger::Control(20)).unwrap();
        let mut r = Router::default();
        let (actions, playing) = r.route(
            &map,
            vec![
                ev("Keys", on(60)),
                ev("Keys", on(36)),
                ev("Keys", off(36)),
                ev("Keys", on(64)),
                // the same note on a device it isn't mapped on is playing
                ev("Other", on(36)),
            ],
        );
        assert_eq!(actions, ["play"]);
        assert_eq!(
            playing.iter().map(|e| e.kind).collect::<Vec<_>>(),
            [on(60), on(64), on(36)]
        );
        assert_eq!(r.held(), [36, 60, 64]);
        let (actions, _) = r.route(&map, vec![ev("Keys", off(60)), ev("Other", off(36))]);
        assert!(actions.is_empty());
        assert_eq!(r.held(), [64]);
    }

    #[test]
    fn a_control_runs_its_action_once_as_it_goes_up() {
        let mut map = Map::default();
        map.bind("loop_section", "Keys", Trigger::Control(20)).unwrap();
        let mut r = Router::default();
        // a button: 127 down, 0 up, twice
        let press = |r: &mut Router, v: u8| r.route(&map, vec![ev("Keys", cc(20, v))]).0;
        assert_eq!(press(&mut r, 127), ["loop_section"]);
        assert!(press(&mut r, 0).is_empty());
        assert_eq!(press(&mut r, 127), ["loop_section"]);
        // a knob swept up and down: once on the way up, not at every step
        let mut r = Router::default();
        let ran: usize = [10, 40, 63, 64, 90, 127, 100, 70, 64, 30, 0]
            .into_iter()
            .map(|v| press(&mut r, v).len())
            .sum();
        assert_eq!(ran, 1);
        // a control that isn't mapped is passed on (a sustain pedal is playing)
        let (actions, playing) = r.route(&map, vec![ev("Keys", cc(64, 127))]);
        assert!(actions.is_empty() && playing.len() == 1);
    }

    #[test]
    fn learning_takes_the_next_press_and_asks_about_a_key_in_use() {
        let mut map = Map::default();
        let mut l = Learning::Waiting("play".into());
        // a key coming up and a control going down are not presses
        assert!(!l.take(&mut map, &[ev("Keys", off(40)), ev("Keys", cc(20, 0))]));
        assert_eq!(l, Learning::Waiting("play".into()));
        assert!(l.take(&mut map, &[ev("Keys", on(36)), ev("Keys", on(38))]));
        assert_eq!(
            (l.clone(), map.action_of("Keys", Trigger::Note(36))),
            (Learning::Idle, Some("play"))
        );
        // not learning: presses are not taken
        assert!(!l.take(&mut map, &[ev("Keys", on(50))]));
        // the key already runs Play: asked, and nothing moved meanwhile
        let mut l = Learning::Waiting("rewind".into());
        assert!(!l.take(&mut map, &[ev("Keys", on(36))]));
        assert_eq!(
            l,
            Learning::Clash {
                action: "rewind".into(),
                device: "Keys".into(),
                trigger: Trigger::Note(36),
                had: "play".into()
            }
        );
        assert_eq!(map.action_of("Keys", Trigger::Note(36)), Some("play"));
        // "keep it": as it was
        let mut keep = l.clone();
        assert!(!keep.answer(&mut map, false));
        assert_eq!(
            (keep, map.action_of("Keys", Trigger::Note(36))),
            (Learning::Idle, Some("play"))
        );
        // "move it": the key runs the new action, and the old one has none
        assert!(l.answer(&mut map, true));
        assert_eq!(map.action_of("Keys", Trigger::Note(36)), Some("rewind"));
        assert_eq!(map.of("play"), None);
    }

    #[test]
    fn every_action_has_words_and_is_one_the_player_knows() {
        let mut seen = BTreeSet::new();
        for (name, words) in ACTIONS {
            assert!(!words.is_empty() && seen.insert(*name), "{name}");
            assert_eq!(label(name), *words);
        }
        assert_eq!(label("nothing"), "");
    }
}
