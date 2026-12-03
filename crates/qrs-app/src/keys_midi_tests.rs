//! The keys setup against real MIDI ports (OpenSpec `add-instrument-setups` 4.2, 4.5): virtual MIDI outputs this
//! test makes, which the system lists as inputs like any keyboard, read by the app's own reader. Unix only (Windows'
//! MIDI has no virtual ports), and skipped where the system has no MIDI or makes no virtual ports. Only the ports this
//! test makes are looked at: a keyboard really plugged in changes nothing.

use std::time::{Duration, Instant};

use midir::MidiOutput;
use midir::os::unix::VirtualOutput;
use qrs_instrument::Kind;
use qrs_midi::Hub;
use qrs_midi::reader::Reader;

use crate::playcheck::{self as pc, KeyPress, Mark};
use crate::played::{Pick, pick};

fn wait(what: &str, mut ok: impl FnMut() -> bool) {
    let t0 = Instant::now();
    while !ok() {
        assert!(t0.elapsed() < Duration::from_secs(12), "waited 12 s for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// This test's ports among those the reader lists.
fn ours(hub: &Hub, tag: &str) -> Vec<String> {
    hub.devices().into_iter().filter(|d| d.contains(tag)).collect()
}

#[test]
fn the_setup_finds_one_keyboard_asks_among_several_and_waits_for_none() {
    let tag = format!("qrs-isetup-find-{}", std::process::id());
    let hub = Hub::new();
    let _reader = Reader::start(hub.clone(), || {}, Vec::new());
    // none of ours yet: the setup waits
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(pick(&ours(&hub, &tag), None), Pick::None);
    let Ok(out) = MidiOutput::new("qrs isetup test") else {
        eprintln!("no MIDI on this system: skipped");
        return;
    };
    let Ok(a) = out.create_virtual(&format!("{tag} Digital Piano")) else {
        eprintln!("this system makes no virtual MIDI ports: skipped");
        return;
    };
    // one: found by itself, by its name
    wait("one keyboard", || ours(&hub, &tag).len() == 1);
    match pick(&ours(&hub, &tag), None) {
        Pick::One(name) => assert!(name.contains("Digital Piano"), "{name}"),
        p => panic!("{p:?}"),
    }
    // several: asked which, unless one was picked before
    let out2 = MidiOutput::new("qrs isetup test 2").unwrap();
    let b = out2.create_virtual(&format!("{tag} Pads")).unwrap();
    wait("two keyboards", || ours(&hub, &tag).len() == 2);
    let two = ours(&hub, &tag);
    assert!(matches!(pick(&two, None), Pick::Ask(v) if v.len() == 2));
    let piano = two.iter().find(|d| d.contains("Digital Piano")).unwrap().clone();
    assert_eq!(pick(&two, Some(&piano)), Pick::One(piano.clone()));
    // pulled out: back to one, then none
    drop(b);
    wait("one left", || ours(&hub, &tag).len() == 1);
    assert_eq!(pick(&ours(&hub, &tag), Some(&piano)), Pick::One(piano));
    drop(a);
    wait("none left", || ours(&hub, &tag).is_empty());
    assert_eq!(pick(&ours(&hub, &tag), None), Pick::None);
}

/// Ode to Joy played on a virtual keyboard against a running clock, with a wrong key, a late key and a missed one,
/// read by the app's reader and scored from the note-ons' arrival times. The clock runs four times faster than the
/// tune's tempo so the test takes seconds; the scoring reads it as the tune's own time.
#[test]
fn ode_to_joy_on_a_virtual_keyboard_is_scored_from_its_note_ons() {
    let tag = format!("qrs-isetup-ode-{}", std::process::id());
    let Ok(out) = MidiOutput::new("qrs isetup ode") else {
        eprintln!("no MIDI on this system: skipped");
        return;
    };
    let hub = Hub::new();
    let _reader = Reader::start(hub.clone(), || {}, Vec::new());
    let Ok(mut keys) = out.create_virtual(&format!("{tag} Keys")) else {
        eprintln!("this system makes no virtual MIDI ports: skipped");
        return;
    };
    wait("the keyboard", || ours(&hub, &tag).len() == 1);
    let device = ours(&hub, &tag).remove(0);
    let _ = hub.drain();
    const FAST: f64 = 4.0;
    let tune = pc::tune_for(Kind::Piano);
    // the jam's clock: the count-in's first click now, `FAST` times the tune's beats a second
    let clock = qrs_audio::clock::SongClock {
        wall_ns: qrs_audio::clock::now_ns(),
        song_time: -(pc::COUNT_IN as f64),
        rate: FAST / pc::period(),
        limit: 1e9,
        playing: true,
    };
    let start = Instant::now();
    // (the 3rd note played as G4 instead of F4, the 7th 180 ms late, the 9th not played, the rest 20 ms behind)
    let plan: Vec<(f64, u8)> = tune
        .iter()
        .enumerate()
        .filter(|(k, _)| *k != 8)
        .map(|(k, n)| {
            let off = if k == 6 { 0.18 } else { 0.02 };
            let note = if k == 2 { 67 } else { n.midi() as u8 };
            (n.time() + off, note)
        })
        .collect();
    for (t, note) in &plan {
        let due = start + Duration::from_secs_f64(t / FAST);
        while Instant::now() < due {
            std::thread::sleep(Duration::from_micros(300));
        }
        keys.send(&[0x90, *note, 90]).unwrap();
        keys.send(&[0x80, *note, 0]).unwrap();
    }
    // (read as the app reads them: drained a frame at a time, until all 14 have come)
    let mut presses: Vec<KeyPress> = Vec::new();
    wait("every key", || {
        for e in hub.drain().into_iter().filter(|e| e.device == device) {
            // (the clock runs `FAST` beats for each of the tune's: what it reads is the tune's own time)
            if let qrs_midi::Kind::NoteOn { note, .. } = e.kind {
                presses.push(KeyPress {
                    t: pc::press_time(&clock, e.at),
                    note,
                });
            }
        }
        presses.len() >= 14
    });
    assert_eq!(presses.len(), 14);
    let o = pc::score_keys(&tune, &presses, crate::timing_cal::SANE_OFFSET);
    let marks: Vec<Mark> = o.played.iter().map(|p| p.mark).collect();
    assert_eq!(marks[2], Mark::Wrong, "{marks:?}");
    assert_eq!(marks[6], Mark::Late, "{marks:?}");
    assert_eq!(marks[8], Mark::Missed, "{marks:?}");
    for (k, m) in marks.iter().enumerate() {
        if ![2, 6, 8].contains(&k) {
            assert_eq!(*m, Mark::Hit, "note {k}: {marks:?}");
        }
    }
    assert!(o.ok(), "{o:?}");
    // the timing: about 20 ms behind (a few ms of the system's MIDI and the test's sleeps either way)
    assert!((o.fit.offset - 0.02).abs() < 0.015, "{}", o.fit.offset);
    assert_eq!(
        pc::notes_words_for(&o, Kind::Piano),
        "13 of 15 notes right; the 3rd note should be F4: you played G4. 1 late."
    );
}
