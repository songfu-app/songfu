//! The reader against a real port: a virtual MIDI output this test makes, which the system shows as an input like
//! any keyboard. Unix only (Windows' MIDI has no virtual ports), and skipped where the system has no MIDI at all.

#![cfg(unix)]

use std::time::{Duration, Instant};

use midir::MidiOutput;
use midir::os::unix::VirtualOutput;
use qrs_midi::reader::{Reader, port_names};
use qrs_midi::{Hub, Kind};

fn wait(what: &str, mut ok: impl FnMut() -> bool) {
    let t0 = Instant::now();
    while !ok() {
        assert!(t0.elapsed() < Duration::from_secs(10), "waited 10 s for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_keyboard_that_appears_is_read_and_one_that_goes_is_dropped() {
    let name = format!("quickRS test keys {}", std::process::id());
    let Ok(out) = MidiOutput::new("quickRS test") else {
        eprintln!("no MIDI on this system: skipped");
        return;
    };
    let hub = Hub::new();
    let woken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let w = woken.clone();
    let _reader = Reader::start(
        hub.clone(),
        move || {
            w.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        },
        Vec::new(),
    );
    // plugged in after the reader started: found on its next look, by its name
    let Ok(mut keys) = out.create_virtual(&name) else {
        eprintln!("this system makes no virtual MIDI ports: skipped");
        return;
    };
    wait("the keyboard to be listed", || {
        hub.devices().iter().any(|d| d.contains(&name))
    });
    assert!(port_names().iter().any(|d| d.contains(&name)));
    let device = hub.devices().into_iter().find(|d| d.contains(&name)).unwrap();

    // a chord, a pedal, and what a keyboard sends all the time and the app ignores
    keys.send(&[0x90, 60, 100]).unwrap();
    keys.send(&[0x90, 64, 90]).unwrap();
    keys.send(&[0xF8]).unwrap();
    keys.send(&[0xB0, 64, 127]).unwrap();
    wait("three events", || {
        hub.last().is_some_and(|e| matches!(e.kind, Kind::Control { .. }))
    });
    assert_eq!(hub.held(), [60, 64]);
    let evs: Vec<_> = hub.drain().into_iter().filter(|e| e.device == device).collect();
    assert_eq!(
        evs.iter().map(|e| e.kind).collect::<Vec<_>>(),
        [
            Kind::NoteOn {
                note: 60,
                velocity: 100
            },
            Kind::NoteOn {
                note: 64,
                velocity: 90
            },
            Kind::Control {
                number: 64,
                value: 127
            },
        ]
    );
    assert!(
        woken.load(std::sync::atomic::Ordering::Relaxed) >= 3,
        "the app is told to look"
    );
    keys.send(&[0x80, 60, 0]).unwrap();
    wait("the key to come up", || hub.held() == [64]);

    // pulled out with a key still down: it leaves the list, and no key stays held
    drop(keys);
    wait("the keyboard to go", || {
        !hub.devices().iter().any(|d| d.contains(&name))
    });
    assert_eq!(hub.held(), Vec::<u8>::new());
}
