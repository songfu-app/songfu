//! The part that talks to the system's MIDI: one connection to every input port, kept up as devices come and go.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use midir::{Ignore, MidiInput, MidiInputConnection};

use crate::Hub;

/// How often the ports are looked at again (a keyboard plugged in is heard within this).
pub const EVERY: Duration = Duration::from_secs(2);
/// What quickRS calls itself to the system's MIDI.
const CLIENT: &str = "quickRS";

/// The reader, running on a thread of its own until it is dropped.
pub struct Reader {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Reader {
    /// Start reading every MIDI input into `hub`. `wake` is called whenever something arrives or the list of
    /// devices changes (the app asks for a repaint). `skip`: devices not to open, by a part of their name (the
    /// tests' own ports, a port the app itself made).
    pub fn start(hub: Hub, wake: impl Fn() + Send + Sync + 'static, skip: Vec<String>) -> Reader {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let thread = std::thread::Builder::new()
            .name("midi-reader".into())
            .spawn(move || {
                let mut open: BTreeMap<String, MidiInputConnection<()>> = BTreeMap::new();
                while !flag.load(Ordering::Relaxed) {
                    if sync(&hub, &mut open, &wake, &skip) {
                        wake();
                    }
                    // (in short naps, so a drop doesn't wait out the whole interval)
                    let until = Instant::now() + EVERY;
                    while Instant::now() < until && !flag.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
                drop(open);
                hub.set_devices(Vec::new());
            })
            .ok();
        Reader { stop, thread }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The input ports there are now, by name. Two devices of one name are told apart with a number.
pub fn port_names() -> Vec<String> {
    let Ok(input) = MidiInput::new(CLIENT) else {
        return Vec::new();
    };
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    input
        .ports()
        .iter()
        .filter_map(|p| input.port_name(p).ok())
        .map(|name| {
            let n = seen.entry(name.clone()).or_insert(0);
            *n += 1;
            if *n == 1 { name } else { format!("{name} ({n})") }
        })
        .collect()
}

/// Bring the open connections in line with the ports there are: open the new ones, close those that went. Returns
/// whether anything changed.
fn sync(
    hub: &Hub,
    open: &mut BTreeMap<String, MidiInputConnection<()>>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    skip: &[String],
) -> bool {
    let Ok(probe) = MidiInput::new(CLIENT) else {
        return false;
    };
    let mut names: Vec<String> = Vec::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut changed = false;
    for port in probe.ports() {
        let Ok(raw) = probe.port_name(&port) else {
            continue;
        };
        if skip.iter().any(|s| raw.contains(s.as_str())) {
            continue;
        }
        let n = seen.entry(raw.clone()).or_insert(0);
        *n += 1;
        let name = if *n == 1 { raw } else { format!("{raw} ({n})") };
        names.push(name.clone());
        if open.contains_key(&name) {
            continue;
        }
        // (a connection uses up its MidiInput: one is made for each port)
        let Ok(mut input) = MidiInput::new(CLIENT) else {
            continue;
        };
        // clock and active sensing arrive many times a second and are never used
        input.ignore(Ignore::All);
        let (hub2, wake2, device) = (hub.clone(), wake.clone(), name.clone());
        let made = input.connect(
            &port,
            "quickRS in",
            move |_stamp, bytes, _| {
                if hub2.feed(&device, bytes, Instant::now()) {
                    wake2();
                }
            },
            (),
        );
        if let Ok(conn) = made {
            open.insert(name, conn);
            changed = true;
        }
    }
    let gone: Vec<String> = open.keys().filter(|k| !names.contains(k)).cloned().collect();
    for name in gone {
        open.remove(&name);
        changed = true;
    }
    let connected: Vec<String> = open.keys().cloned().collect();
    if hub.devices() != connected {
        hub.set_devices(connected);
        changed = true;
    }
    changed
}
