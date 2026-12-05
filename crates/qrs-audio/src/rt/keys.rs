//! The keys played on a MIDI keyboard, sounding (new in SongFu): a synthesizer of its own in the output callback,
//! fed the keyboard's notes and its sustain pedal through the output's command queue, and mixed in with the song.
//! Rendering a part ahead of time, as `crate::gm` does, can't answer a key press: this one makes its sound in the
//! block the message arrives in, so a key is heard within a buffer or two.
//!
//! The synthesizer is made off the audio thread (`make_synth`), handed in whole, and leaves through the trash
//! queue when it is replaced or taken away. A replaced one takes its ringing notes with it, so nothing is left
//! held on a sound set that is gone.

use std::sync::Arc;

use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};

use super::Ramp;

/// The keyboard's messages go to this channel of the synthesizer (whatever channel the keyboard sends on).
const CHANNEL: i32 = 0;
/// Notes that may ring at once (two hands and a held pedal; the oldest give way after that).
const VOICES: usize = 64;

/// A synthesizer for the played keys at `rate`, on the piano of `font` (program 0), warmed up: a first note has
/// been played and thrown away, so the first key a person presses doesn't pay for memory touched the first time.
/// None when the sound set can't be played at this rate. Not for the audio thread (it allocates).
pub fn make_synth(font: &Arc<SoundFont>, rate: u32) -> Option<Box<Synthesizer>> {
    let mut settings = SynthesizerSettings::new(rate as i32);
    settings.maximum_polyphony = VOICES;
    let mut synth = Box::new(Synthesizer::new(font, &settings).ok()?);
    let n = (rate as usize / 20).max(64);
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    for key in [33, 60, 96] {
        synth.process_midi_message(CHANNEL, 0x90, key, 100);
    }
    synth.render(&mut l, &mut r);
    synth.reset();
    Some(synth)
}

/// The played keys in the output callback.
pub struct LiveKeys {
    synth: Option<Box<Synthesizer>>,
    gain: Ramp,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl LiveKeys {
    pub fn new(max_block: usize, gain: f32) -> LiveKeys {
        LiveKeys {
            synth: None,
            gain: Ramp::new(gain),
            left: vec![0.0; max_block],
            right: vec![0.0; max_block],
        }
    }

    /// Play through `synth` from now on (None: the keys are silent). The one before comes back, to be freed
    /// elsewhere.
    pub fn set_synth(&mut self, synth: Option<Box<Synthesizer>>) -> Option<Box<Synthesizer>> {
        std::mem::replace(&mut self.synth, synth)
    }

    pub fn set_gain(&mut self, gain: f32) {
        self.gain.target = gain;
    }

    /// A message from the keyboard: a key down or up, or a controller (the sustain pedal is controller 64).
    pub fn message(&mut self, cmd: u8, d1: u8, d2: u8) {
        if let Some(s) = self.synth.as_mut() {
            s.process_midi_message(CHANNEL, (cmd & 0xF0) as i32, d1 as i32, d2 as i32);
        }
    }

    /// Add the next `frames` of the played keys to `mix` (interleaved stereo).
    pub fn mix(&mut self, mix: &mut [f32], frames: usize) {
        let (g0, step) = self.gain.block(frames);
        let Some(s) = self.synth.as_mut() else {
            return;
        };
        let n = frames.min(self.left.len());
        s.render(&mut self.left[..n], &mut self.right[..n]);
        for i in 0..n {
            let g = g0 + step * i as f32;
            mix[2 * i] += self.left[i] * g;
            mix[2 * i + 1] += self.right[i] * g;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> Arc<SoundFont> {
        let bytes = crate::gm::tiny_sf2("Tiny", 0);
        Arc::new(SoundFont::new(&mut std::io::Cursor::new(bytes)).unwrap())
    }

    fn peak(v: &[f32]) -> f32 {
        v.iter().fold(0.0f32, |m, x| m.max(x.abs()))
    }

    fn block(k: &mut LiveKeys, frames: usize) -> Vec<f32> {
        let mut mix = vec![0.0f32; 2 * frames];
        k.mix(&mut mix, frames);
        mix
    }

    #[test]
    fn a_key_sounds_in_the_block_it_arrives_in_and_stops_when_let_go() {
        let mut k = LiveKeys::new(256, 1.0);
        // no synthesizer yet: a key makes nothing, and nothing breaks
        k.message(0x90, 69, 100);
        assert_eq!(peak(&block(&mut k, 256)), 0.0);
        assert!(k.set_synth(make_synth(&font(), 48000)).is_none());
        // (warmed up, and silent again after it)
        assert_eq!(peak(&block(&mut k, 256)), 0.0);
        k.message(0x90, 69, 100);
        let first = block(&mut k, 128);
        assert!(peak(&first) > 0.01, "{}", peak(&first));
        // 128 frames at 48 kHz: 2.7 ms after the message, far inside the 20 ms asked for
        let at = first.iter().position(|x| x.abs() > 1e-4).unwrap() / 2;
        assert!(at < 128, "first sound at frame {at}");
        k.message(0x80, 69, 0);
        for _ in 0..200 {
            block(&mut k, 256);
        }
        assert!(peak(&block(&mut k, 256)) < 1e-3);
    }

    #[test]
    fn the_pedal_holds_a_key_that_was_let_go() {
        let mut k = LiveKeys::new(256, 1.0);
        k.set_synth(make_synth(&font(), 48000));
        k.message(0xB0, 64, 127);
        k.message(0x90, 69, 100);
        block(&mut k, 256);
        k.message(0x80, 69, 0);
        for _ in 0..200 {
            block(&mut k, 256);
        }
        assert!(peak(&block(&mut k, 256)) > 0.01, "the pedal holds it");
        k.message(0xB0, 64, 0);
        for _ in 0..200 {
            block(&mut k, 256);
        }
        assert!(peak(&block(&mut k, 256)) < 1e-3, "and lets it go");
    }

    #[test]
    fn a_harder_key_is_louder_and_the_volume_turns_it_down() {
        let level = |vel: u8, gain: f32| {
            let mut k = LiveKeys::new(256, gain);
            k.set_synth(make_synth(&font(), 48000));
            k.message(0x90, 69, vel);
            block(&mut k, 256);
            peak(&block(&mut k, 256))
        };
        let (soft, hard) = (level(30, 1.0), level(120, 1.0));
        assert!(hard > 4.0 * soft, "{soft} then {hard}");
        let half = level(120, 0.5);
        assert!((half / hard - 0.5).abs() < 0.02, "{half} of {hard}");
    }

    #[test]
    fn a_new_sound_set_takes_over_with_no_note_left_held() {
        let mut k = LiveKeys::new(256, 1.0);
        k.set_synth(make_synth(&font(), 48000));
        k.message(0xB0, 64, 127);
        for key in [60, 64, 67] {
            k.message(0x90, key, 100);
        }
        assert!(peak(&block(&mut k, 256)) > 0.01);
        // the other set arrives while those ring: the old synthesizer comes back whole, its notes with it
        let old = k.set_synth(make_synth(&font(), 48000));
        assert!(old.is_some());
        assert_eq!(peak(&block(&mut k, 256)), 0.0, "nothing rings on");
        // the keys are let go on the new one (which never saw them go down): nothing breaks, and it plays
        for key in [60, 64, 67] {
            k.message(0x80, key, 0);
        }
        k.message(0xB0, 64, 0);
        k.message(0x90, 72, 100);
        assert!(peak(&block(&mut k, 256)) > 0.01);
        // taken away: silent
        assert!(k.set_synth(None).is_some());
        assert_eq!(peak(&block(&mut k, 256)), 0.0);
    }

    #[test]
    fn playing_makes_no_allocation() {
        let mut k = LiveKeys::new(256, 1.0);
        k.set_synth(make_synth(&font(), 48000));
        let mut mix = vec![0.0f32; 512];
        crate::alloc_count::watch();
        for i in 0..40u8 {
            k.message(0x90, 40 + i, 90);
            k.mix(&mut mix, 256);
        }
        k.message(0xB0, 64, 127);
        for i in 0..40u8 {
            k.message(0x80, 40 + i, 0);
            k.mix(&mut mix, 256);
        }
        assert_eq!(crate::alloc_count::calls(), 0);
    }
}
