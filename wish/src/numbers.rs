// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The numbers in a script, for an editor to turn like knobs: where one is, how far it may go and
//! how much a step is.

use std::ops::Range;

use crate::code::{self, Kind, Piece, Within};

/// A number that's written in a script.
#[derive(Clone, Debug, PartialEq)]
pub struct Number {
    /// Where it is in its line, with the - before it if it's below 0.
    pub at: Range<usize>,
    pub value: f64,
    pub least: f64,
    pub most: f64,
    /// How many digits it has after the point.
    places: usize,
    /// It may only be a whole one: how many steps there are, say.
    whole: bool,
}

impl Number {
    /// It, so many steps up or down. Fine: each is a tenth of what it would be.
    pub fn turned(&self, by: i32, fine: bool) -> String {
        let small = self.places > 0 || self.most <= 1.0;
        let mut places = if small { self.places.max(2) } else { 0 };
        // A frequency has a long way to go.
        let mut step = match self.value.abs() {
            _ if small => 0.1f64.powi(places as i32),
            v if v >= 1000.0 => 10.0,
            v if v >= 300.0 => 5.0,
            _ => 1.0,
        };
        if fine && !(self.whole && step <= 1.0) {
            step /= 10.0;
            places += usize::from(step < 1.0);
        }
        let v = (self.value + by as f64 * step).clamp(self.least, self.most);
        let mut s = format!("{v:.places$}");
        // As it was written: 0.5 goes to 1.0, and not to 1.00.
        let keep = self.places.min(1);
        while s.contains('.') && s.len() - s.find('.').unwrap_or(0) > keep + 1 && s.ends_with('0') {
            s.pop();
        }
        let s = s.trim_end_matches('.');
        if s.trim_start_matches(['-', '0', '.']).is_empty() { s.trim_start_matches('-').into() } else { s.into() }
    }
}

/// The number at a place in a line, if there's one that can be turned.
pub fn number_at(text: &str, within: Within, column: usize) -> Option<Number> {
    let pieces = code::line(text, within).0;
    let word = |i: usize| pieces.get(i).map_or("", |p: &Piece| &text[p.at.clone()]);
    let i = pieces.iter().position(|p| p.kind == Kind::Number && (p.at.start..=p.at.end).contains(&column))?;
    let plain = word(i);
    if !plain.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let mut value: f64 = plain.parse().ok()?;
    let mut at = pieces[i].at.clone();
    let places = plain.split_once('.').map_or(0, |x| x.1.len());
    // A - is its own if there's nothing for it to be taken from.
    let mut before = i;
    let alone =
        i < 2 || matches!(pieces[i - 2].kind, Kind::Sign | Kind::Word) && !matches!(word(i - 2), ")" | "]" | "}");
    if i > 0 && word(i - 1) == "-" && alone {
        value = -value;
        at.start = pieces[i - 1].at.start;
        before -= 1;
    }
    let (least, most, whole) = reach(&pieces[..before], text);
    // Two of them together would start a comment.
    let least = if text[..at.start].ends_with('-') { 0.0 } else { least };
    Some(Number { at, value, least: least.min(value), most: most.max(value), places, whole })
}

/// The least and the most a number can be, and whether it's a whole one, from what's before it.
fn reach(before: &[Piece], text: &str) -> (f64, f64, bool) {
    const MOST: f64 = 1e9;
    let word = |i: usize| &text[before[i].at.clone()];
    let n = before.len();
    if n >= 2 && word(n - 1) == "=" {
        return match word(n - 2) {
            "vel" | "chance" => (0.0, 1.0, false),
            "every" | "over" | "len" => (0.01, MOST, false),
            "steps" => (1.0, MOST, true),
            "rotate" => (-MOST, MOST, true),
            _ => (-MOST, MOST, false),
        };
    }
    // Which call it's in, and how many things are before it there.
    let (mut deep, mut nth) = (0, 0);
    for i in (0..n).rev() {
        match word(i) {
            ")" | "}" | "]" => deep += 1,
            "(" if deep == 0 => {
                return match (if i > 0 { word(i - 1) } else { "" }, nth) {
                    ("chance", _) => (0.0, 1.0, false),
                    ("tempo", 0) => (20.0, 400.0, false),
                    ("swing", _) => (0.0, 1.0, false),
                    ("euclid", 2) | ("euclid", 0) => (0.0, 64.0, true),
                    ("euclid", 3) | ("euclid", 1) => (1.0, 64.0, true),
                    ("every", 0) => (1.0, MOST, true),
                    ("play", 1) | ("key", _) => (0.0, 127.0, true),
                    ("set" | "ramp" | "rand", _) => (-MOST, MOST, false),
                    _ => (0.0, MOST, false),
                };
            }
            "(" | "{" | "[" if deep > 0 => deep -= 1,
            "," if deep == 0 => nth += 1,
            _ => {}
        }
    }
    (0.0, MOST, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The number at the |, turned.
    fn turn(code: &str, by: i32, fine: bool) -> String {
        let column = code.find('|').unwrap();
        let text = code.replace('|', "");
        let n = number_at(&text, Within::Nothing, column).unwrap_or_else(|| panic!("{code}"));
        format!("{}{}{}", &text[..n.at.start], n.turned(by, fine), &text[n.at.end..])
    }

    #[test]
    fn steps_that_suit_it() {
        assert_eq!(turn("{vel = |0.5}", 7, false), "{vel = 0.57}");
        assert_eq!(turn("{vel = 0.5|}", 5, true), "{vel = 0.505}");
        assert_eq!(turn("{vel = |0.5}", 500, false), "{vel = 1.0}");
        assert_eq!(turn("{vel = |1}", -30, false), "{vel = 0.7}");
        assert_eq!(turn("seq.tempo(1|18)", 4, false), "seq.tempo(122)");
        assert_eq!(turn("seq.tempo(1|18)", 4, true), "seq.tempo(118.4)");
        assert_eq!(turn("t:set(a, \"cut\", 2400|)", -3, false), "t:set(a, \"cut\", 2370)");
        assert_eq!(turn("t:set(a, \"cut\", 2400|)", -3, true), "t:set(a, \"cut\", 2397)");
        assert_eq!(turn("t:euclid(a, \"c1\", |5, 16)", -9, true), "t:euclid(a, \"c1\", 0, 16)");
        assert_eq!(turn("t:euclid(a, \"c1\", 5, 1|6)", -99, false), "t:euclid(a, \"c1\", 5, 1)");
        assert_eq!(turn("t:chance(0.|25)", 99, false), "t:chance(1.0)");
    }

    #[test]
    fn below_nothing() {
        assert_eq!(turn("bass.volume = |3", -5, false), "bass.volume = -2");
        assert_eq!(turn("bass.volume = -|3", 3, false), "bass.volume = 0");
        assert_eq!(turn("bass.volume = -0.|01", 1, false), "bass.volume = 0.0");
        assert_eq!(turn("t:wait(|1)", -5, false), "t:wait(0)");
        // A sum's sign is the sum's, and never makes a comment.
        assert_eq!(turn("x = a -|3", -5, false), "x = a -0");
        assert_eq!(turn("x = (a) - |3", 1, false), "x = (a) - 4");
        assert_eq!(turn("x = a * -|3", 1, false), "x = a * -2");
    }

    #[test]
    fn what_isnt_one() {
        let at = |text: &str, column| number_at(text, Within::Nothing, column);
        assert!(at("t:play(a, \"c3\")", 12).is_none());
        assert!(at("x = 0xff", 5).is_none() && at("x = 1e3", 5).is_none());
        assert!(at("-- 12", 4).is_none() && at("x = 12", 2).is_none());
        assert!(number_at("12 ]] x = 3", Within::Comment(0), 1).is_none());
    }
}
