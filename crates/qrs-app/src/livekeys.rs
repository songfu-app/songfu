//! The keys you play, sounded by the app (new in this fork): with "The app's piano" picked for a MIDI keyboard, each
//! key pressed goes from the MIDI reader's thread straight to a synthesizer in the audio output (`qrs_audio`'s
//! `KeysPort`), not by way of a drawn frame, so it is heard within a block or two of output.
//!
//! What is played: the keys of the keyboard picked in the setup (any keyboard when none was), and the sustain pedal
//! (controller 64). A key or a control mapped to a shortcut runs its action and is not played. While a shortcut is
//! being learned nothing is played.
//!
//! The sound: the grand piano once it is downloaded (`sounds::grand_ready`), else the sound set's piano, and it
//! changes from one to the other without a restart. With no sound set at all the keys are silent, and the Settings
//! card says so.
//!
//! config.json: `keys_sound` ("app" turns this on: `crate::played`) and `keys_volume` (0 to 1, 0.8 when not set).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use qrs_audio::gm::SoundSet;
use qrs_audio::{Engine, KeysPort};
use qrs_library::Config;
use qrs_midi::{Event, Hub, Kind};

use crate::midikeys::{Learning, Map, Trigger};

pub const VOLUME_KEY: &str = "keys_volume";
const VOLUME: f64 = 0.8;
/// The sustain pedal.
const PEDAL: u8 = 64;
/// "All notes off".
const ALL_OFF: u8 = 123;

/// How loud the played keys are, 0 to 1.
pub fn volume(cfg: &Config) -> f32 {
    (cfg.f64(VOLUME_KEY, VOLUME) as f32).clamp(0.0, 1.0)
}

pub fn set_volume(cfg: &mut Config, v: f32) {
    cfg.set(VOLUME_KEY, ((v.clamp(0.0, 1.0) * 100.0).round() / 100.0) as f64);
}

/// Whether the app plays the keys pressed.
pub fn on(cfg: &Config) -> bool {
    crate::played::sound(cfg) == crate::played::Sound::App
}

/// The sound set the played keys sound through now: the grand piano when it is here, else the synth's sound set.
pub fn set_for(cfg: &Config, data_root: &Path) -> Option<PathBuf> {
    crate::sounds::grand_ready(data_root).or_else(|| crate::sounds::ready(cfg, data_root))
}

/// Which piano the played keys have, for the Settings card: (the words, a problem).
pub fn piano_words(cfg: &Config, data_root: &Path) -> (String, bool) {
    if crate::sounds::grand_ready(data_root).is_some() {
        ("Played on the grand piano.".into(), false)
    } else if crate::sounds::ready(cfg, data_root).is_some() {
        (
            "Played on the sound set's piano. Get the grand piano below for a fuller one.".into(),
            false,
        )
    } else {
        (
            "No piano to play them on yet: get the grand piano or a sound set below.".into(),
            true,
        )
    }
}

/// Which messages are played: decided on the UI thread, read on the MIDI reader's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gate {
    pub on: bool,
    /// The keyboard picked in the setup: only it is played. None: any keyboard.
    pub device: Option<String>,
    /// Keys and controls that run a shortcut, by device: never played.
    pub shortcuts: Vec<(String, Trigger)>,
}

impl Gate {
    pub fn of(cfg: &Config, map: &Map, learning: &Learning) -> Gate {
        Gate {
            on: on(cfg) && *learning == Learning::Idle,
            device: crate::played::saved_device(cfg),
            shortcuts: map.0.iter().map(|b| (b.device.clone(), b.trigger)).collect(),
        }
    }

    fn shortcut(&self, device: &str, t: Trigger) -> bool {
        self.shortcuts.iter().any(|(d, s)| d == device && *s == t)
    }

    /// The MIDI message to play for an event, if it is played: a key down or up, or the sustain pedal.
    pub fn message(&self, ev: &Event) -> Option<(u8, u8, u8)> {
        if !self.on || self.device.as_ref().is_some_and(|d| *d != ev.device) {
            return None;
        }
        match ev.kind {
            Kind::NoteOn { note, velocity } if !self.shortcut(&ev.device, Trigger::Note(note)) => {
                Some((0x90, note, velocity))
            }
            Kind::NoteOff { note } if !self.shortcut(&ev.device, Trigger::Note(note)) => {
                Some((0x80, note, 0))
            }
            Kind::Control { number: PEDAL, value } if !self.shortcut(&ev.device, Trigger::Control(PEDAL)) => {
                Some((0xB0, PEDAL, value))
            }
            _ => None,
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A sound set read on its own thread, waiting for the UI thread to hand it to the engine.
type Read = Arc<Mutex<Option<(PathBuf, Result<SoundSet, String>)>>>;

/// The played keys' side of the app: the gate the reader's thread asks, and the sound set the engine was given.
pub struct LiveKeys {
    gate: Arc<Mutex<Gate>>,
    port: KeysPort,
    /// The sound set asked for (being read, or in the engine). None: none.
    want: Option<PathBuf>,
    /// Whether `want` reached the engine.
    applied: bool,
    read: Read,
    gain: Option<f32>,
    /// Why the sound set can't be played, to say on the card.
    pub problem: Option<String>,
}

impl LiveKeys {
    /// Start listening: every event the hub gets is offered to the gate, on the thread that read it.
    pub fn start(hub: &Hub, port: KeysPort) -> LiveKeys {
        let gate: Arc<Mutex<Gate>> = Arc::default();
        let (g, p) = (gate.clone(), port.clone());
        hub.set_tap(Some(Arc::new(move |ev: &Event| {
            // (the lock is held for a compare and a short list: never while anything waits)
            let msg = lock(&g).message(ev);
            if let Some((cmd, d1, d2)) = msg {
                p.send(cmd, d1, d2);
            }
        })));
        LiveKeys {
            gate,
            port,
            want: None,
            applied: false,
            read: Arc::default(),
            gain: None,
            problem: None,
        }
    }

    /// Each frame: bring the gate, the volume and the sound set in line with the settings. Cheap when nothing changed.
    pub fn sync(
        &mut self,
        cfg: &Config,
        gate: Gate,
        data_root: &Path,
        engine: &Engine,
        ctx: &eframe::egui::Context,
    ) {
        let changed = {
            let mut g = lock(&self.gate);
            let changed = *g != gate;
            if changed {
                *g = gate.clone();
            }
            changed
        };
        if changed {
            // (a key held as the switch went off, or as its keyboard stopped being the one played, must not ring on)
            self.port.send(0xB0, PEDAL, 0);
            self.port.send(0xB0, ALL_OFF, 0);
        }
        let gain = volume(cfg);
        if self.gain != Some(gain) {
            engine.set_keys_gain(gain);
            self.gain = Some(gain);
        }
        // the sound set: read only while the keys are played (the grand piano is over a gigabyte in memory)
        let want = if on(cfg) { set_for(cfg, data_root) } else { None };
        if want != self.want {
            self.want = want.clone();
            self.applied = false;
            self.problem = None;
            match want {
                None => {
                    engine.set_keys_sound(None);
                    self.applied = true;
                }
                Some(path) => {
                    let (read, ctx) = (self.read.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        let got = crate::sounds::load(&path);
                        *lock(&read) = Some((path, got));
                        ctx.request_repaint();
                    });
                }
            }
        }
        if !self.applied
            && let Some((path, got)) = lock(&self.read).take()
            && Some(&path) == self.want.as_ref()
        {
            match got {
                Ok(set) => engine.set_keys_sound(Some(&set)),
                Err(why) => {
                    engine.set_keys_sound(None);
                    self.problem = Some(why);
                }
            }
            self.applied = true;
        }
    }

    /// The sound set is still being read (the grand piano takes a few seconds).
    pub fn loading(&self) -> bool {
        self.want.is_some() && !self.applied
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

    fn down(note: u8) -> Kind {
        Kind::NoteOn { note, velocity: 90 }
    }

    #[test]
    fn the_switch_and_the_volume_are_kept_in_the_config() {
        let mut cfg = Config::default();
        // an older config: the keyboard's own sound, and the volume every new one starts at
        assert!(!on(&cfg));
        assert_eq!(volume(&cfg), 0.8);
        crate::played::set_sound(&mut cfg, crate::played::Sound::App);
        set_volume(&mut cfg, 0.456);
        assert!(on(&cfg));
        assert_eq!(volume(&cfg), 0.46);
        assert_eq!(cfg.str(crate::played::SOUND_KEY, ""), "app");
        // out of range, by hand or by a slider's edge: held to what the engine takes
        set_volume(&mut cfg, 7.0);
        assert_eq!(volume(&cfg), 1.0);
        cfg.set(VOLUME_KEY, -3.0);
        assert_eq!(volume(&cfg), 0.0);
        crate::played::set_sound(&mut cfg, crate::played::Sound::Keyboard);
        assert!(!on(&cfg));
    }

    #[test]
    fn keys_and_the_pedal_are_played_and_shortcuts_are_not() {
        let mut cfg = Config::default();
        crate::played::set_sound(&mut cfg, crate::played::Sound::App);
        let mut map = Map::default();
        map.bind("play", "Keys", Trigger::Note(21)).unwrap();
        let gate = Gate::of(&cfg, &map, &Learning::Idle);
        assert_eq!(gate.message(&ev("Keys", down(60))), Some((0x90, 60, 90)));
        assert_eq!(
            gate.message(&ev("Keys", Kind::NoteOff { note: 60 })),
            Some((0x80, 60, 0))
        );
        assert_eq!(
            gate.message(&ev(
                "Keys",
                Kind::Control {
                    number: 64,
                    value: 127
                }
            )),
            Some((0xB0, 64, 127))
        );
        // the key that starts the song isn't a note of it, down or up
        assert_eq!(gate.message(&ev("Keys", down(21))), None);
        assert_eq!(gate.message(&ev("Keys", Kind::NoteOff { note: 21 })), None);
        // the same key on another keyboard is no shortcut
        assert_eq!(gate.message(&ev("Pads", down(21))), Some((0x90, 21, 90)));
        // a knob isn't sent on (a volume knob would fight the app's own volume)
        assert_eq!(
            gate.message(&ev("Keys", Kind::Control { number: 7, value: 30 })),
            None
        );
        // the pedal mapped to a shortcut runs it and holds nothing
        map.bind("loop_section", "Keys", Trigger::Control(64)).unwrap();
        let gate = Gate::of(&cfg, &map, &Learning::Idle);
        assert_eq!(
            gate.message(&ev(
                "Keys",
                Kind::Control {
                    number: 64,
                    value: 127
                }
            )),
            None
        );
    }

    #[test]
    fn only_the_keyboard_picked_in_the_setup_is_played() {
        let mut cfg = Config::default();
        crate::played::set_sound(&mut cfg, crate::played::Sound::App);
        cfg.set(crate::played::DEVICE_KEY, "Keys");
        let gate = Gate::of(&cfg, &Map::default(), &Learning::Idle);
        assert!(gate.message(&ev("Keys", down(60))).is_some());
        assert_eq!(gate.message(&ev("Pads", down(60))), None);
    }

    #[test]
    fn with_the_switch_off_keys_still_light_and_none_is_played() {
        let cfg = Config::default();
        let hub = Hub::new();
        let gate = Arc::new(Mutex::new(Gate::of(&cfg, &Map::default(), &Learning::Idle)));
        let played: Arc<Mutex<Vec<(u8, u8, u8)>>> = Arc::default();
        let (g, p) = (gate.clone(), played.clone());
        hub.set_tap(Some(Arc::new(move |e: &Event| {
            if let Some(m) = lock(&g).message(e) {
                lock(&p).push(m);
            }
        })));
        hub.feed("Keys", &[0x90, 60, 100], Instant::now());
        hub.feed("Keys", &[0x90, 64, 100], Instant::now());
        // nothing was sent to the synthesizer, and the keys are held all the same: the tile lights them
        assert!(lock(&played).is_empty());
        assert_eq!(hub.held(), [60, 64]);
        let mut router = crate::midikeys::Router::default();
        let (_, playing) = router.route(&Map::default(), hub.drain());
        assert_eq!(playing.len(), 2);
        assert_eq!(router.held(), [60, 64]);
        // the switch on: the next key is played, and lights as before
        let mut on_cfg = Config::default();
        crate::played::set_sound(&mut on_cfg, crate::played::Sound::App);
        *lock(&gate) = Gate::of(&on_cfg, &Map::default(), &Learning::Idle);
        hub.feed("Keys", &[0x90, 67, 80], Instant::now());
        assert_eq!(*lock(&played), [(0x90, 67, 80)]);
        assert_eq!(hub.held(), [60, 64, 67]);
    }

    #[test]
    fn nothing_is_played_while_a_shortcut_is_learned() {
        let mut cfg = Config::default();
        crate::played::set_sound(&mut cfg, crate::played::Sound::App);
        let learning = Learning::Waiting("play".into());
        let gate = Gate::of(&cfg, &Map::default(), &learning);
        assert_eq!(gate.message(&ev("Keys", down(60))), None);
    }

    #[test]
    fn the_grand_piano_is_used_once_it_is_here_else_the_sound_sets_piano() {
        let root = std::env::temp_dir().join(format!("qrs-livekeys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sounds")).unwrap();
        let cfg = Config::default();
        assert_eq!(set_for(&cfg, &root), None);
        assert!(piano_words(&cfg, &root).1);
        let gs = crate::sounds::gs_path(&root);
        std::fs::write(&gs, qrs_audio::gm::tiny_sf2("GS", 0)).unwrap();
        assert_eq!(set_for(&cfg, &root), Some(gs));
        assert!(piano_words(&cfg, &root).0.contains("sound set's piano"));
        let grand = crate::sounds::grand_path(&root);
        std::fs::write(&grand, qrs_audio::gm::tiny_sf2("Grand", 0)).unwrap();
        assert_eq!(set_for(&cfg, &root), Some(grand));
        assert_eq!(
            piano_words(&cfg, &root),
            ("Played on the grand piano.".into(), false)
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
