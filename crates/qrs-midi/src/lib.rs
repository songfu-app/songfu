//! MIDI input (new in this fork): every connected MIDI device is read at once, and what its keys and controls do
//! arrives as events in one shared place, the `Hub`, which the app reads each frame.
//!
//! The bytes are parsed here, with nothing of the operating system in it, so the rest of the app (and the tests)
//! can feed events in by hand. `reader` is the one part that talks to the system's MIDI (midir, MIT): it connects
//! to every input port, and looks again every two seconds for a keyboard plugged in or pulled out.
//!
//! Nothing is sent to a device, and no device is opened for output.

use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub mod reader;

/// What a MIDI message says, of the kinds the app uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A key went down: its note (60 is middle C) and how hard, 1 to 127.
    NoteOn { note: u8, velocity: u8 },
    /// A key came up.
    NoteOff { note: u8 },
    /// A knob, a pedal or a button: its number and its value, 0 to 127.
    Control { number: u8, value: u8 },
}

/// One thing a device did.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// The device's name, as the system gives it.
    pub device: String,
    /// Its MIDI channel, 0 to 15.
    pub channel: u8,
    pub kind: Kind,
    pub at: Instant,
}

/// Read one complete MIDI message: (channel, what it says). None for the kinds the app doesn't use (pitch bend,
/// pressure, clock, system messages) and for bytes that aren't a whole message.
pub fn parse(bytes: &[u8]) -> Option<(u8, Kind)> {
    let (&status, data) = bytes.split_first()?;
    if status < 0x80 || status >= 0xF0 {
        return None;
    }
    let channel = status & 0x0F;
    // (a data byte has its top bit clear: anything else isn't one)
    let d = |i: usize| data.get(i).copied().filter(|b| *b < 0x80);
    let kind = match status & 0xF0 {
        // a note-on with no force is how many keyboards say a key came up
        0x90 => match (d(0)?, d(1)?) {
            (note, 0) => Kind::NoteOff { note },
            (note, velocity) => Kind::NoteOn { note, velocity },
        },
        0x80 => {
            d(1)?;
            Kind::NoteOff { note: d(0)? }
        }
        0xB0 => Kind::Control {
            number: d(0)?,
            value: d(1)?,
        },
        _ => return None,
    };
    Some((channel, kind))
}

const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// A note's name with its octave: 60 is "C4" (middle C), 21 is "A0", the lowest key of a piano.
pub fn note_name(note: u8) -> String {
    format!("{}{}", NAMES[(note % 12) as usize], (note as i32 / 12) - 1)
}

/// How many events wait at most for the app to read them (a second of the fastest playing is far under this).
const QUEUE: usize = 1024;

#[derive(Default)]
struct State {
    devices: Vec<String>,
    queue: VecDeque<Event>,
    held: BTreeSet<(String, u8)>,
    last: Option<Event>,
    dropped: u64,
    tap: Option<Tap>,
}

/// Something that is told of every event the moment it arrives, on the thread that read it (`Hub::set_tap`).
pub type Tap = Arc<dyn Fn(&Event) + Send + Sync>;

/// What every device is doing, shared between the reader's threads and the app.
#[derive(Clone, Default)]
pub struct Hub {
    state: Arc<Mutex<State>>,
}

impl Hub {
    pub fn new() -> Hub {
        Hub::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One message from a device, as its bytes arrived. Returns whether it was one the app uses.
    pub fn feed(&self, device: &str, bytes: &[u8], at: Instant) -> bool {
        match parse(bytes) {
            Some((channel, kind)) => {
                self.push(Event {
                    device: device.to_string(),
                    channel,
                    kind,
                    at,
                });
                true
            }
            None => false,
        }
    }

    /// An event as it stands (the tests, and anything that makes events without a device).
    pub fn push(&self, ev: Event) {
        let mut s = self.lock();
        match ev.kind {
            Kind::NoteOn { note, .. } => {
                s.held.insert((ev.device.clone(), note));
            }
            Kind::NoteOff { note } => {
                s.held.remove(&(ev.device.clone(), note));
            }
            Kind::Control { .. } => {}
        }
        s.last = Some(ev.clone());
        if s.queue.len() >= QUEUE {
            // (nobody is reading: the oldest goes, and what is held stays right)
            s.queue.pop_front();
            s.dropped += 1;
        }
        let tap = s.tap.clone();
        s.queue.push_back(ev.clone());
        drop(s);
        // (outside the lock: the tap may ask the hub something)
        if let Some(tap) = tap {
            tap(&ev);
        }
    }

    /// Tell `tap` of every event as it arrives, on the reader's own thread, before the app next looks (the played
    /// keys' sound can't wait for a frame to be drawn). None: nobody. It must not block.
    pub fn set_tap(&self, tap: Option<Tap>) {
        self.lock().tap = tap;
    }

    /// Everything that happened since the last call, oldest first.
    pub fn drain(&self) -> Vec<Event> {
        self.lock().queue.drain(..).collect()
    }

    /// The notes held down now on any device, lowest first.
    pub fn held(&self) -> Vec<u8> {
        let notes: BTreeSet<u8> = self.lock().held.iter().map(|(_, n)| *n).collect();
        notes.into_iter().collect()
    }

    /// The last thing any device did.
    pub fn last(&self) -> Option<Event> {
        self.lock().last.clone()
    }

    /// The connected devices, by name.
    pub fn devices(&self) -> Vec<String> {
        self.lock().devices.clone()
    }

    /// Events thrown away because nothing read them.
    pub fn dropped(&self) -> u64 {
        self.lock().dropped
    }

    /// The reader's: which devices are connected now. A device that went away takes its held keys with it (a
    /// keyboard pulled out mid-chord must not leave keys lit).
    pub fn set_devices(&self, devices: Vec<String>) {
        let mut s = self.lock();
        s.held.retain(|(d, _)| devices.contains(d));
        s.devices = devices;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_hears_every_event_as_it_arrives() {
        let hub = Hub::new();
        let heard: Arc<Mutex<Vec<Kind>>> = Arc::default();
        let (h, hub2) = (heard.clone(), hub.clone());
        hub.set_tap(Some(Arc::new(move |e: &Event| {
            // (it may ask the hub: the hub isn't locked while it runs)
            let _ = hub2.held();
            h.lock().unwrap().push(e.kind);
        })));
        assert!(hub.feed("Keys", &[0x90, 60, 100], Instant::now()));
        assert!(hub.feed("Keys", &[0xB0, 64, 127], Instant::now()));
        assert!(!hub.feed("Keys", &[0xF8], Instant::now()));
        assert_eq!(
            *heard.lock().unwrap(),
            [
                Kind::NoteOn {
                    note: 60,
                    velocity: 100
                },
                Kind::Control {
                    number: 64,
                    value: 127
                }
            ]
        );
        // the app still gets them its own way
        assert_eq!(hub.drain().len(), 2);
        hub.set_tap(None);
        hub.feed("Keys", &[0x80, 60, 0], Instant::now());
        assert_eq!(heard.lock().unwrap().len(), 2);
    }

    #[test]
    fn messages_are_read_as_keys_and_controls() {
        assert_eq!(
            parse(&[0x90, 60, 100]),
            Some((
                0,
                Kind::NoteOn {
                    note: 60,
                    velocity: 100
                }
            ))
        );
        assert_eq!(
            parse(&[0x93, 61, 1]),
            Some((
                3,
                Kind::NoteOn {
                    note: 61,
                    velocity: 1
                }
            ))
        );
        // a key coming up, said both ways
        assert_eq!(parse(&[0x80, 60, 64]), Some((0, Kind::NoteOff { note: 60 })));
        assert_eq!(parse(&[0x90, 60, 0]), Some((0, Kind::NoteOff { note: 60 })));
        // the sustain pedal, on channel 16
        assert_eq!(
            parse(&[0xBF, 64, 127]),
            Some((
                15,
                Kind::Control {
                    number: 64,
                    value: 127
                }
            ))
        );
    }

    #[test]
    fn what_isnt_a_whole_message_the_app_uses_is_left_alone() {
        for bytes in [
            &[][..],
            &[0x90],
            &[0x90, 60],
            &[60, 100],             // no status byte
            &[0x90, 0x90, 100],     // a status byte where the note should be
            &[0x90, 60, 200],       // a force that isn't a data byte
            &[0xE0, 0, 64],         // pitch bend
            &[0xD0, 40],            // pressure
            &[0xF8],                // clock
            &[0xF0, 1, 2, 3, 0xF7], // a system message
            &[0xFE],                // active sensing
        ] {
            assert_eq!(parse(bytes), None, "{bytes:02x?}");
        }
    }

    #[test]
    fn notes_have_their_names() {
        assert_eq!(note_name(60), "C4");
        assert_eq!(note_name(21), "A0");
        assert_eq!(note_name(108), "C8");
        assert_eq!(note_name(61), "C#4");
        assert_eq!(note_name(0), "C-1");
        assert_eq!(note_name(127), "G9");
    }

    #[test]
    fn the_hub_keeps_events_in_order_and_knows_what_is_held() {
        let hub = Hub::new();
        let t = Instant::now();
        hub.set_devices(vec!["Keys".into(), "Pads".into()]);
        assert!(hub.feed("Keys", &[0x90, 60, 90], t));
        assert!(hub.feed("Keys", &[0x90, 64, 90], t));
        assert!(hub.feed("Pads", &[0x90, 36, 127], t));
        assert!(!hub.feed("Keys", &[0xF8], t), "clock is not an event");
        assert_eq!(hub.held(), [36, 60, 64]);
        assert!(hub.feed("Keys", &[0x80, 60, 0], t));
        assert_eq!(hub.held(), [36, 64]);
        let evs = hub.drain();
        assert_eq!(evs.len(), 4);
        assert_eq!(
            (evs[0].device.as_str(), evs[0].kind),
            (
                "Keys",
                Kind::NoteOn {
                    note: 60,
                    velocity: 90
                }
            )
        );
        assert_eq!(evs[3].kind, Kind::NoteOff { note: 60 });
        assert!(hub.drain().is_empty(), "read once");
        assert_eq!(hub.last().map(|e| e.kind), Some(Kind::NoteOff { note: 60 }));
        // the same key on two devices is held until both let go
        hub.feed("Pads", &[0x90, 64, 80], t);
        hub.feed("Keys", &[0x80, 64, 0], t);
        assert_eq!(hub.held(), [36, 64]);
        // a device pulled out takes its held keys with it
        hub.set_devices(vec!["Keys".into()]);
        assert_eq!(hub.held(), Vec::<u8>::new());
        assert_eq!(hub.devices(), ["Keys"]);
    }

    #[test]
    fn events_nobody_reads_dont_pile_up() {
        let hub = Hub::new();
        let t = Instant::now();
        for i in 0..(QUEUE + 10) {
            hub.feed("Keys", &[0x90, (i % 100) as u8, 1], t);
        }
        assert_eq!(hub.drain().len(), QUEUE);
        assert_eq!(hub.dropped(), 10);
    }
}
