//! The on-screen keyboard's model (new in this fork): where each key sits, which range of keys fits a width, which
//! keys a song asks for at a moment in each hand, and what the keys pressed on a MIDI keyboard are against them.
//!
//! Nothing here draws or reads a device: the tile draws from it, and the tests feed it by hand.

// (the tile that draws from this comes next: until then nothing calls it but its tests)

use qrs_library::hands::Hand;

/// The lowest and highest keys of a piano: A0 and C8.
pub const PIANO: (u8, u8) = (21, 108);
/// The narrowest a white key is drawn, in points: under this the names can't be read and the keys can't be told.
pub const MIN_WHITE: f32 = 11.0;
/// How wide a black key is, as a part of a white one, and how far down the keyboard it reaches.
const BLACK_W: f32 = 0.62;
const BLACK_H: f32 = 0.62;
/// The shortest a chart's note stays lit, in seconds (a staccato note would flash by unseen).
pub const MIN_LIT: f64 = 0.12;

pub fn is_black(note: u8) -> bool {
    matches!(note % 12, 1 | 3 | 6 | 8 | 10)
}

/// How many white keys lie below `note` counting from C-1 (note 0).
fn whites_below(note: u8) -> i32 {
    const BEFORE: [i32; 12] = [0, 1, 1, 2, 2, 3, 4, 4, 5, 5, 6, 6];
    (note as i32 / 12) * 7 + BEFORE[(note % 12) as usize]
}

/// One key as the tile draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyRect {
    pub note: u8,
    pub black: bool,
    /// Its left edge and width, from the keyboard's own left edge, and its height as a part of the keyboard's.
    pub x: f32,
    pub w: f32,
    pub h: f32,
}

/// A stretch of keyboard, from a white key to a white key.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub lo: u8,
    pub hi: u8,
    pub white_w: f32,
    /// White keys first, then the black ones (the order to draw them in: black over white).
    pub keys: Vec<KeyRect>,
}

impl Layout {
    /// The keys from `lo` to `hi` across `width`. Both ends are moved out to a white key.
    pub fn new(lo: u8, hi: u8, width: f32) -> Layout {
        let (mut lo, mut hi) = (lo.min(hi), hi.max(lo).min(127));
        if is_black(lo) {
            lo -= 1;
        }
        if is_black(hi) {
            hi = (hi + 1).min(127);
        }
        let first = whites_below(lo);
        let whites = (whites_below(hi) - first + 1).max(1);
        let white_w = width / whites as f32;
        let mut keys = Vec::new();
        for note in lo..=hi {
            if !is_black(note) {
                keys.push(KeyRect {
                    note,
                    black: false,
                    x: (whites_below(note) - first) as f32 * white_w,
                    w: white_w,
                    h: 1.0,
                });
            }
        }
        for note in lo..=hi {
            if is_black(note) {
                // a black key sits over the line between the white key under it and the next
                let line = (whites_below(note) - first) as f32 * white_w;
                keys.push(KeyRect {
                    note,
                    black: true,
                    x: line - white_w * BLACK_W / 2.0,
                    w: white_w * BLACK_W,
                    h: BLACK_H,
                });
            }
        }
        Layout {
            lo,
            hi,
            white_w,
            keys,
        }
    }

    #[allow(dead_code)] // (for the guided keyboard setup and a click on a key: not drawn yet)
    pub fn key(&self, note: u8) -> Option<&KeyRect> {
        self.keys.iter().find(|k| k.note == note)
    }

    /// The key at a point (x from the left edge, y from the top as a part of the height): a black key where one
    /// covers the point, else the white one under it.
    #[allow(dead_code)] // (for the guided keyboard setup and a click on a key: not drawn yet)
    pub fn at(&self, x: f32, y: f32) -> Option<u8> {
        let hit = |k: &&KeyRect| x >= k.x && x < k.x + k.w && y >= 0.0 && y <= k.h;
        self.keys
            .iter()
            .filter(|k| k.black)
            .find(hit)
            .or_else(|| self.keys.iter().filter(|k| !k.black).find(hit))
            .map(|k| k.note)
    }
}

/// The range of keys to show: the whole piano when its keys are wide enough at `width`, else the range the song
/// uses (or the keyboard has), widened to whole octaves, and at least two of them. `song`: the lowest and highest
/// note asked for, when anything is.
pub fn fit(song: Option<(u8, u8)>, keyboard: Option<(u8, u8)>, width: f32) -> (u8, u8) {
    let whole = keyboard.unwrap_or(PIANO);
    let whites = |(lo, hi): (u8, u8)| (whites_below(hi) - whites_below(lo) + 1) as f32;
    if width / whites(whole) >= MIN_WHITE {
        return whole;
    }
    let (lo, hi) = song.unwrap_or((48, 72));
    // out to whole octaves: from a C up to a B
    let mut lo = lo.min(hi) / 12 * 12;
    let mut hi = (hi.max(lo) / 12 * 12 + 11).min(127);
    // at least two octaves, grown upward first, then downward
    while hi - lo < 23 {
        if hi + 12 <= 127 {
            hi += 12;
        } else if lo >= 12 {
            lo -= 12;
        } else {
            break;
        }
    }
    (lo, hi)
}

/// A note of a part's chart: when it starts, how long it is held, and its pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartNote {
    pub t: f64,
    pub len: f64,
    pub note: u8,
}

/// The notes of a hand that sound at `now`, lowest first: started, and not yet over (a short note stays lit for
/// `MIN_LIT`). `notes` is in time order.
pub fn sounding(notes: &[ChartNote], now: f64) -> Vec<u8> {
    // (a note can't start after now; everything before the first that could still sound is skipped by its end)
    let end = notes.partition_point(|n| n.t <= now);
    let mut out: Vec<u8> = notes[..end]
        .iter()
        .rev()
        // no note is longer than this: older ones are over
        .take_while(|n| now - n.t < 60.0)
        .filter(|n| now < n.t + n.len.max(MIN_LIT))
        .map(|n| n.note)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// What a key shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    /// The song asks for it now, in this hand, and it isn't pressed.
    ToPlay(Hand),
    /// Asked for and pressed.
    Right(Hand),
    /// Pressed, and not asked for.
    Wrong,
}

/// Every key that shows something: the keys the song asks for in each hand, and the keys held on a MIDI
/// keyboard. A note both hands ask for is the right hand's. Lowest first.
pub fn lights(right: &[u8], left: &[u8], held: &[u8]) -> Vec<(u8, Light)> {
    let mut out: Vec<(u8, Light)> = Vec::new();
    let asked = |n: u8| {
        if right.contains(&n) {
            Some(Hand::Right)
        } else if left.contains(&n) {
            Some(Hand::Left)
        } else {
            None
        }
    };
    for &n in right.iter().chain(left) {
        if out.iter().any(|(k, _)| *k == n) {
            continue;
        }
        let hand = asked(n).unwrap_or(Hand::Right);
        out.push((
            n,
            if held.contains(&n) {
                Light::Right(hand)
            } else {
                Light::ToPlay(hand)
            },
        ));
    }
    for &n in held {
        if asked(n).is_none() && !out.iter().any(|(k, _)| *k == n) {
            out.push((n, Light::Wrong));
        }
    }
    out.sort_by_key(|(n, _)| *n);
    out
}

/// Whether what is held is exactly what is asked for: every asked key down, and no other.
#[allow(dead_code)] // (for the guided keyboard setup and a click on a key: not drawn yet)
pub fn all_right(lights: &[(u8, Light)]) -> bool {
    !lights.is_empty() && lights.iter().all(|(_, l)| matches!(l, Light::Right(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piano_has_52_white_keys_and_36_black_ones_across_its_width() {
        let l = Layout::new(PIANO.0, PIANO.1, 1040.0);
        let (white, black): (Vec<&KeyRect>, Vec<&KeyRect>) = l.keys.iter().partition(|k| !k.black);
        assert_eq!((white.len(), black.len()), (52, 36));
        assert!((l.white_w - 20.0).abs() < 1e-4);
        // the white keys tile the width, in order, with no gap
        for (i, k) in white.iter().enumerate() {
            assert!(
                (k.x - i as f32 * 20.0).abs() < 1e-3 && (k.w - 20.0).abs() < 1e-4,
                "{k:?}"
            );
        }
        assert!((white.last().unwrap().x + 20.0 - 1040.0).abs() < 1e-2);
        assert_eq!((white[0].note, white.last().unwrap().note), (21, 108));
        // every black key is drawn after every white one, is narrower and shorter, and inside the keyboard
        assert!(l.keys[..52].iter().all(|k| !k.black) && l.keys[52..].iter().all(|k| k.black));
        for k in &black {
            assert!(
                k.w < l.white_w && k.h < 1.0 && k.x > 0.0 && k.x + k.w < 1040.0,
                "{k:?}"
            );
        }
    }

    #[test]
    fn a_black_key_sits_over_the_line_between_its_two_white_keys() {
        // one octave from C4: 7 white keys of 10
        let l = Layout::new(60, 71, 70.0);
        assert_eq!(l.keys.iter().filter(|k| !k.black).count(), 7);
        let centre = |n: u8| {
            let k = l.key(n).unwrap();
            k.x + k.w / 2.0
        };
        // C# over the C/D line (10), D# over D/E (20), F# over F/G (40), G# (50), A# (60); none over E/F or B/C
        for (note, line) in [(61, 10.0), (63, 20.0), (66, 40.0), (68, 50.0), (70, 60.0)] {
            assert!((centre(note) - line).abs() < 1e-3, "{note}");
        }
        assert_eq!(l.keys.iter().filter(|k| k.black).count(), 5);
        // a point on a black key is that key; under it, or beside it, the white one
        assert_eq!(l.at(10.0, 0.3), Some(61));
        assert_eq!(l.at(10.5, 0.9), Some(62));
        assert_eq!(l.at(4.0, 0.3), Some(60));
        assert_eq!(l.at(69.0, 0.5), Some(71));
        assert_eq!(
            (l.at(-1.0, 0.5), l.at(70.5, 0.5), l.at(5.0, 1.2)),
            (None, None, None)
        );
    }

    #[test]
    fn a_range_that_ends_on_a_black_key_is_moved_out_to_a_white_one() {
        let l = Layout::new(61, 70, 100.0);
        assert_eq!((l.lo, l.hi), (60, 71));
        // a range given upside down is still a range
        assert_eq!(Layout::new(72, 60, 100.0).lo, 60);
        // one key is a keyboard of one key
        let one = Layout::new(60, 60, 30.0);
        assert_eq!((one.keys.len(), one.white_w), (1, 30.0));
    }

    #[test]
    fn the_whole_piano_is_shown_when_it_fits_and_the_songs_range_when_it_does_not() {
        // wide: all 88 keys, whatever the song uses
        assert_eq!(fit(Some((60, 72)), None, 52.0 * MIN_WHITE), PIANO);
        assert_eq!(fit(None, None, 2000.0), PIANO);
        // narrow: the song's range, out to whole octaves
        assert_eq!(fit(Some((50, 77)), None, 400.0), (48, 83));
        // at least two octaves, grown upward
        assert_eq!(fit(Some((60, 64)), None, 400.0), (60, 83));
        // (at the very top there is no room upward: grown downward)
        assert_eq!(fit(Some((120, 127)), None, 400.0), (96, 127));
        // nothing asked for yet: the two octaves around middle C
        assert_eq!(fit(None, None, 400.0), (48, 83));
        // the person's keyboard is smaller than a piano: its own range when that fits
        assert_eq!(fit(Some((60, 72)), Some((36, 96)), 36.0 * MIN_WHITE), (36, 96));
        assert_eq!(fit(Some((60, 72)), Some((36, 96)), 200.0), (60, 83));
    }

    #[test]
    fn the_keys_to_play_now_are_the_notes_that_sound() {
        let n = |t, len, note| ChartNote { t, len, note };
        // a chord held a second, a short note inside it, a later note
        let notes = [
            n(1.0, 1.0, 60),
            n(1.0, 1.0, 64),
            n(1.5, 0.01, 72),
            n(3.0, 0.5, 67),
        ];
        assert_eq!(sounding(&notes, 0.9), Vec::<u8>::new());
        assert_eq!(sounding(&notes, 1.0), [60, 64]);
        // the short note stays lit long enough to be seen, then goes
        assert_eq!(sounding(&notes, 1.55), [60, 64, 72]);
        assert_eq!(sounding(&notes, 1.7), [60, 64]);
        assert_eq!(sounding(&notes, 2.0), Vec::<u8>::new());
        assert_eq!(sounding(&notes, 3.2), [67]);
        assert_eq!(sounding(&[], 1.0), Vec::<u8>::new());
        // the same note twice at once is one key
        assert_eq!(sounding(&[n(0.0, 1.0, 60), n(0.0, 1.0, 60)], 0.5), [60]);
    }

    #[test]
    fn pressed_keys_are_right_or_wrong_against_what_each_hand_plays() {
        use Hand::{Left, Right as R};
        // a chord in each hand, nothing pressed: each hand's keys in its own colour
        let (right, left) = ([72u8, 76, 79], [48u8, 55]);
        assert_eq!(
            lights(&right, &left, &[]),
            [
                (48, Light::ToPlay(Left)),
                (55, Light::ToPlay(Left)),
                (72, Light::ToPlay(R)),
                (76, Light::ToPlay(R)),
                (79, Light::ToPlay(R)),
            ]
        );
        assert!(!all_right(&lights(&right, &left, &[])));
        // exactly the keys shown: every one turns green
        let held = [48, 55, 72, 76, 79];
        let l = lights(&right, &left, &held);
        assert!(l.iter().all(|(_, s)| matches!(s, Light::Right(_))) && all_right(&l));
        // a wrong key: marked, and the keys still to play stay lit
        let l = lights(&right, &left, &[48, 72, 73]);
        assert_eq!(
            l,
            [
                (48, Light::Right(Left)),
                (55, Light::ToPlay(Left)),
                (72, Light::Right(R)),
                (73, Light::Wrong),
                (76, Light::ToPlay(R)),
                (79, Light::ToPlay(R)),
            ]
        );
        assert!(!all_right(&l));
        // every asked key down and one more: not all right
        assert!(!all_right(&lights(&right, &left, &[48, 55, 72, 76, 79, 80])));
        // a note both hands ask for is the right hand's, once
        assert_eq!(lights(&[60], &[60], &[]), [(60, Light::ToPlay(R))]);
        // nothing asked and nothing pressed shows nothing, and is not "all right"
        assert!(lights(&[], &[], &[]).is_empty() && !all_right(&[]));
        // free playing between the song's notes: the keys pressed are just wrong keys
        assert_eq!(lights(&[], &[], &[60]), [(60, Light::Wrong)]);
    }
}
