//! The two hands of a keyboard part (new in this fork): which of a song's parts are the right hand and the left
//! hand of the same instrument, so they can be shown as one grand staff and one "Piano" entry.
//!
//! A part is a hand when its name says so ("Piano RH", "Piano (left hand)") or, failing that, its id does
//! (`piano_rh`, `keys-left`). Two hands are a pair when what is left of their names, the hand taken out, is the
//! same: "Piano RH (concert)" goes with "Piano LH (concert)", not with "Organ LH".

/// Which hand a part is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hand {
    Right,
    Left,
}

/// A right-hand part and a left-hand part of one instrument, by their places in the song's list of parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandPair {
    pub right: usize,
    pub left: usize,
    /// What the pair is called: the parts' name with the hand taken out ("Piano (concert)").
    pub name: String,
}

/// The words that name a hand, longest first (so "right hand" is taken whole, not as "right" with "hand" left).
const RIGHT: [&str; 5] = ["right hand", "r.h.", "rh", "r.h", "right"];
const LEFT: [&str; 5] = ["left hand", "l.h.", "lh", "l.h", "left"];

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

/// Take a hand's word out of `text` where it stands as a word of its own. Returns (the hand, the rest tidied).
fn take_hand(text: &str) -> Option<(Hand, String)> {
    let lower = text.to_lowercase();
    // (lowercasing can change a string's length in bytes only for letters outside ASCII: such names are matched
    // on their lowercase form, and the rest is taken from it too)
    let src = if lower.len() == text.len() {
        text
    } else {
        lower.as_str()
    };
    let mut best: Option<(usize, usize, Hand)> = None;
    for (hand, words) in [(Hand::Right, RIGHT), (Hand::Left, LEFT)] {
        for w in words {
            let mut from = 0;
            while let Some(i) = lower[from..].find(w) {
                let (a, b) = (from + i, from + i + w.len());
                let before = lower[..a].chars().next_back().is_none_or(|c| !is_word_char(c));
                let after = lower[b..].chars().next().is_none_or(|c| !is_word_char(c));
                if before && after && best.is_none_or(|(ba, bb, _)| a < ba || (a == ba && b > bb)) {
                    best = Some((a, b, hand));
                }
                from = b;
            }
        }
    }
    let (a, b, hand) = best?;
    // the hand taken out, and with it the brackets it stood alone in ("Piano (RH)") and doubled spaces
    let rest = format!("{}{}", &src[..a], &src[b..]);
    let rest = rest.split_whitespace().collect::<Vec<_>>().join(" ");
    let rest = ["( )", "()", "[ ]", "[]"]
        .iter()
        .fold(rest, |r, empty| r.replace(empty, " "));
    let rest = rest.split_whitespace().collect::<Vec<_>>().join(" ");
    let rest = rest
        .trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | ':' | ',' | '/' | '.'))
        .to_string();
    Some((hand, rest))
}

/// Which hand a part is, and its name with the hand taken out. The name is asked first, then the id (with its
/// `_` and `-` as spaces). None for a part that is no hand.
pub fn hand_of(key: &str, name: &str) -> Option<(Hand, String)> {
    if let Some((hand, rest)) = take_hand(name) {
        return Some((hand, rest));
    }
    let spaced = key.replace(['_', '-'], " ");
    // (the id says the hand, the name says what to call it)
    take_hand(&spaced).map(|(hand, _)| (hand, name.trim().to_string()))
}

/// The hand pairs among a song's parts, given as (id, name) in the song's order. A part is in one pair at most:
/// each right hand takes the first left hand, not yet taken, that is the same instrument.
pub fn pairs(parts: &[(String, String)]) -> Vec<HandPair> {
    let hands: Vec<Option<(Hand, String)>> = parts.iter().map(|(k, n)| hand_of(k, n)).collect();
    let mut taken = vec![false; parts.len()];
    let mut out = Vec::new();
    for (r, h) in hands.iter().enumerate() {
        let Some((Hand::Right, name)) = h else { continue };
        let left = hands.iter().enumerate().position(|(l, h)| {
            !taken[l] && matches!(h, Some((Hand::Left, n)) if n.to_lowercase() == name.to_lowercase())
        });
        if let Some(l) = left {
            taken[l] = true;
            out.push(HandPair {
                right: r,
                left: l,
                name: if name.is_empty() {
                    "Piano".into()
                } else {
                    name.clone()
                },
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(k, n)| (k.to_string(), n.to_string())).collect()
    }

    #[test]
    fn a_parts_name_says_which_hand_it_is() {
        let h = |name: &str| hand_of("x", name);
        assert_eq!(h("Piano RH"), Some((Hand::Right, "Piano".into())));
        assert_eq!(h("Piano LH"), Some((Hand::Left, "Piano".into())));
        assert_eq!(h("Piano (right hand)"), Some((Hand::Right, "Piano".into())));
        assert_eq!(h("Left Hand Piano"), Some((Hand::Left, "Piano".into())));
        assert_eq!(h("Piano R.H."), Some((Hand::Right, "Piano".into())));
        assert_eq!(h("Keys - Left"), Some((Hand::Left, "Keys".into())));
        // a real pair of names, from a transcription: what is left is the same for both hands
        assert_eq!(
            h("Piano RH (concert): MuScriptor"),
            Some((Hand::Right, "Piano (concert): MuScriptor".into()))
        );
        assert_eq!(
            h("Piano LH (concert): MuScriptor"),
            Some((Hand::Left, "Piano (concert): MuScriptor".into()))
        );
        // the letters inside another word are not a hand
        for name in [
            "Rhythm",
            "Lead",
            "Bass",
            "Alright Now",
            "Leftfield Lead",
            "Brightest",
            "Although",
        ] {
            assert_eq!(h(name), None, "{name}");
        }
    }

    #[test]
    fn a_parts_id_says_it_when_its_name_does_not() {
        assert_eq!(
            hand_of("piano_rh", "Piano, upper"),
            Some((Hand::Right, "Piano, upper".into()))
        );
        assert_eq!(hand_of("keys-left", "Keys"), Some((Hand::Left, "Keys".into())));
        assert_eq!(
            hand_of("piano_rh_ms", "Melody"),
            Some((Hand::Right, "Melody".into()))
        );
        // the name is asked first
        assert_eq!(
            hand_of("piano_rh", "Piano LH"),
            Some((Hand::Left, "Piano".into()))
        );
        assert_eq!(hand_of("rhythm", "Rhythm"), None);
        assert_eq!(hand_of("lead2", "Lead"), None);
    }

    #[test]
    fn two_hands_of_one_instrument_are_a_pair() {
        // a real song's parts, in its order
        let parts = p(&[
            ("sax_ms_8", "Sax (Bb): MuScriptor, eighths"),
            ("bass_ms", "Bass: MuScriptor"),
            ("piano_rh_ms", "Piano RH (concert): MuScriptor"),
            ("piano_lh_ms", "Piano LH (concert): MuScriptor"),
            ("bass", "Bass"),
            ("lead", "Lead"),
        ]);
        assert_eq!(
            pairs(&parts),
            [HandPair {
                right: 2,
                left: 3,
                name: "Piano (concert): MuScriptor".into()
            }]
        );
        // the left hand listed first is still the left hand
        let parts = p(&[("a", "Piano LH"), ("b", "Piano RH")]);
        assert_eq!(
            pairs(&parts),
            [HandPair {
                right: 1,
                left: 0,
                name: "Piano".into()
            }]
        );
    }

    #[test]
    fn hands_that_do_not_belong_together_are_not_paired() {
        // one hand alone
        assert_eq!(pairs(&p(&[("a", "Piano RH"), ("b", "Lead")])), []);
        // hands of different instruments
        assert_eq!(pairs(&p(&[("a", "Piano RH"), ("b", "Organ LH")])), []);
        // two instruments, each with both hands: each pairs with its own
        let parts = p(&[
            ("a", "Piano RH"),
            ("b", "Organ RH"),
            ("c", "Organ LH"),
            ("d", "Piano LH"),
        ]);
        assert_eq!(
            pairs(&parts),
            [
                HandPair {
                    right: 0,
                    left: 3,
                    name: "Piano".into()
                },
                HandPair {
                    right: 1,
                    left: 2,
                    name: "Organ".into()
                },
            ]
        );
        // two right hands and one left: the left hand is in one pair only
        let parts = p(&[("a", "Piano RH"), ("b", "Piano RH"), ("c", "Piano LH")]);
        assert_eq!(pairs(&parts).len(), 1);
        // parts named only by their hand are a piano
        assert_eq!(
            pairs(&p(&[("rh", "RH"), ("lh", "LH")])),
            [HandPair {
                right: 0,
                left: 1,
                name: "Piano".into()
            }]
        );
        assert_eq!(pairs(&[]), []);
    }
}
