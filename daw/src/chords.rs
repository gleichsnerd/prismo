//! Chords as they're found in a clip: which notes are one, what it's called, and others to have in
//! its place.

use crate::model::Note;
use crate::ui::roll::{NAMES, SCALES};

/// Kinds of chord, by the steps up from its root, as they're said. Of two that have the same notes,
/// the first is meant.
const KINDS: &[(&str, &[u8])] = &[
    ("major", &[0, 4, 7]),
    ("minor", &[0, 3, 7]),
    ("major 7", &[0, 4, 7, 11]),
    ("minor 7", &[0, 3, 7, 10]),
    ("7", &[0, 4, 7, 10]),
    ("6", &[0, 4, 7, 9]),
    ("diminished", &[0, 3, 6]),
    ("augmented", &[0, 4, 8]),
    ("sus4", &[0, 5, 7]),
    ("sus2", &[0, 2, 7]),
    ("add 9", &[0, 2, 4, 7]),
];

/// The most notes a chord has: more is something else.
const MOST: usize = 8;

/// The chord that notes in hand are of, or are part of: which notes those are. They set off together
/// (or nearly, as when they're strummed) and sound together.
pub fn around(notes: &[Note], picked: &[usize]) -> Option<Vec<usize>> {
    let first = notes.get(*picked.first()?)?;
    let with = |n: &Note| {
        let both = (n.start + n.length).min(first.start + first.length) - n.start.max(first.start);
        (n.start - first.start).abs() < 0.24 && both >= 0.5 * n.length.min(first.length)
    };
    let of: Vec<usize> = (0..notes.len()).filter(|i| with(&notes[*i])).collect();
    let mut keys: Vec<u8> = of.iter().map(|i| notes[*i].key).collect();
    keys.sort();
    keys.dedup();
    let whole = keys.len() == of.len() && picked.iter().all(|p| of.contains(p));
    (whole && (3..=MOST).contains(&of.len())).then_some(of)
}

/// A chord's root and kind, if it's one with a name.
fn known(keys: &[u8]) -> Option<(u8, &'static str)> {
    let has = |k: u8| keys.iter().any(|x| x % 12 == k % 12);
    let many = (0..12).filter(|k| has(*k)).count();
    let low = keys.iter().min()?;
    // Named for its lowest note, if it can be.
    (0..12).map(|i| (low + i) % 12).find_map(|root| {
        let (name, _) = KINDS.iter().find(|(_, of)| of.len() == many && of.iter().all(|s| has(root + s)))?;
        Some((root, *name))
    })
}

/// What a chord's called: "A minor".
pub fn name(keys: &[u8]) -> Option<String> {
    known(keys).map(|(root, kind)| format!("{} {kind}", NAMES[root as usize]))
}

/// The plain chords that go with a key: the root of each, and whether it's minor.
pub fn that_fit(root: u8, scale: usize) -> Vec<(u8, bool)> {
    let steps = |of: &[bool; 12]| (0..12u8).filter(|i| of[*i as usize]).collect::<Vec<_>>();
    let mut own = steps(&SCALES[scale.min(SCALES.len() - 1)].1);
    // A scale with fewer notes hasn't all of them: those of the major or minor it's from.
    if own.len() != 7 {
        own = steps(&SCALES[own.contains(&3) as usize].1);
    }
    let has = |a: u8, by: u8| own.contains(&((a + by) % 12));
    own.iter().filter(|s| has(**s, 7) && (has(**s, 3) || has(**s, 4))).map(|s| ((root + s) % 12, !has(*s, 4))).collect()
}

/// The keys of another chord in place of these: as many of them, each as near as can be to where
/// one was, so it follows on from what's around it.
pub fn instead(keys: &[u8], root: u8, minor: bool) -> Vec<u8> {
    let third = if minor { 3 } else { 4 };
    let tones = [root % 12, (root + third) % 12, (root + 7) % 12];
    let mut from: Vec<(usize, u8)> = keys.iter().copied().enumerate().collect();
    from.sort_by_key(|x| x.1);
    let (Some(low), Some(high)) = (from.first(), from.last()) else { return vec![] };
    let near: Vec<u8> =
        (low.1.saturating_sub(6)..=high.1.saturating_add(6).min(127)).filter(|k| tones.contains(&(k % 12))).collect();
    // Every way to pick as many of them, for the one that moves the least and has each of its notes.
    fn pick(near: &[u8], left: usize, sofar: &mut Vec<u8>, see: &mut dyn FnMut(&[u8])) {
        if left == 0 {
            return see(sofar);
        }
        for i in 0..near.len().saturating_sub(left - 1) {
            sofar.push(near[i]);
            pick(&near[i + 1..], left - 1, sofar, see);
            sofar.pop();
        }
    }
    let mut best: Option<(i32, Vec<u8>)> = None;
    pick(&near, from.len(), &mut vec![], &mut |to| {
        let moved: i32 = to.iter().zip(&from).map(|(a, b)| (*a as i32 - b.1 as i32).abs()).sum();
        let missing = tones.iter().filter(|t| !to.iter().any(|k| k % 12 == **t)).count() as i32;
        // Of two as near, the one that stands on its root.
        let cost = (moved + missing * 1000) * 2 + (to[0] % 12 != root % 12) as i32;
        if best.as_ref().is_none_or(|b| cost < b.0) {
            best = Some((cost, to.to_vec()));
        }
    });
    let Some((_, to)) = best else { return keys.to_vec() };
    // In the order they came.
    let mut out = keys.to_vec();
    for ((i, _), k) in from.iter().zip(to) {
        out[*i] = k;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_are_named() {
        for (keys, said) in [
            (&[57, 60, 64, 69][..], "A minor"),
            (&[57, 60, 65, 69], "F major"),
            (&[60, 64, 67, 71], "C major 7"),
            (&[57, 60, 64, 67], "A minor 7"),
            (&[60, 64, 67, 69], "C 6"),
            (&[55, 59, 62, 65], "G 7"),
            (&[62, 67, 69], "D sus4"),
        ] {
            assert_eq!(name(keys).as_deref(), Some(said));
        }
        assert_eq!(name(&[60, 61, 62]), None);
    }

    #[test]
    fn a_chord_is_found_from_one_of_its_notes() {
        let n = |key, start, length| Note { key, start, length, ..Default::default() };
        // One strummed, and the next.
        let notes = [n(57, 0.0, 4.0), n(60, 0.05, 3.95), n(64, 0.1, 3.9), n(65, 4.0, 4.0), n(69, 4.0, 4.0)];
        assert_eq!(around(&notes, &[1]), Some(vec![0, 1, 2]));
        assert_eq!(around(&notes, &[3]), None, "two notes aren't one");
        assert_eq!(around(&notes, &[1, 3]), None);
        assert_eq!(around(&notes, &[]), None);
    }

    #[test]
    fn those_that_fit_are_in_the_key() {
        let c = [(0, false), (2, true), (4, true), (5, false), (7, false), (9, true)];
        assert_eq!(that_fit(0, 0), c);
        // A minor has the same ones, and so have scales with fewer notes.
        for scale in [1, 8] {
            let mut a = that_fit(9, scale);
            a.sort();
            assert_eq!(a, c);
        }
    }

    #[test]
    fn another_chord_stays_near() {
        // What stays in both stays put.
        assert_eq!(instead(&[57, 60, 64, 69], 5, false), [57, 60, 65, 69]);
        assert_eq!(instead(&[69, 57, 64, 60], 5, false), [69, 57, 65, 60], "whatever order they're in");
        for root in 0..12 {
            for minor in [false, true] {
                for keys in [&[60, 64, 67][..], &[0, 3, 7], &[120, 124, 127], &[36, 48, 60, 63, 67, 72]] {
                    let to = instead(keys, root, minor);
                    let said = format!("{} {}", NAMES[root as usize], if minor { "minor" } else { "major" });
                    assert_eq!((to.len(), name(&to)), (keys.len(), Some(said)));
                    assert!(to.iter().zip(keys).all(|(a, b)| a.abs_diff(*b) <= 7), "{keys:?} {to:?}");
                }
            }
        }
    }
}
