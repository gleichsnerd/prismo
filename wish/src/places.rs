// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Where in a script things are, for an editor to point at: what a note was played from, and
//! what's wrong. Lua knows the line and no more, so the rest is found by reading it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::Trouble;
use crate::code::{self, Kind, Piece, Within};

/// A piece of a script: a note in some steps, or a track's name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    /// The script it's in, as it was when it was run.
    pub source: Arc<str>,
    /// From 0.
    pub line: usize,
    /// Where it is in the line, in bytes.
    pub at: Range<usize>,
}

/// What was given to be played, as it was written.
#[derive(Clone, Debug)]
pub(crate) enum Written {
    /// "c3", in quotes.
    Name(String),
    Number(f64),
    /// Steps, and where in them this one is.
    Step(String, usize),
}

/// A line, and where in it.
type Spot = (usize, Range<usize>);
/// Where the calls on a line play something, by the line, the call and what it was.
type Found = HashMap<(usize, &'static str, String), Vec<Spot>>;

/// A script that's been run, read into its pieces.
pub(crate) struct Source {
    text: Arc<str>,
    lines: Vec<(Range<usize>, Vec<Piece>)>,
    /// What's been looked for already: the same few things are played over and over.
    found: RefCell<Found>,
}

impl Source {
    pub fn new(text: &str) -> Source {
        let mut within = Within::Nothing;
        let mut from = 0;
        let lines = text.split('\n').map(|l| {
            let (pieces, next) = code::line(l, within);
            within = next;
            let at = from..from + l.len();
            from = at.end + 1;
            (at, pieces)
        });
        Source { lines: lines.collect(), text: text.into(), found: RefCell::default() }
    }

    fn word(&self, line: usize, p: &Piece) -> &str {
        &self.text[self.lines[line].0.clone()][p.at.clone()]
    }

    /// What was played by a call to `t:play`, `t:steps` or `t:euclid` on a line (from 1). `turns` counts how often
    /// each has been asked for, as two calls on a line may play the same note, and they take turns.
    pub fn place(
        &self,
        line: usize,
        call: &'static str,
        what: &Written,
        turns: &mut HashMap<(usize, String), usize>,
    ) -> Option<Place> {
        let line = line.checked_sub(1).filter(|l| *l < self.lines.len())?;
        let (said, step) = match what {
            Written::Name(s) => (format!("\"{s}"), None),
            Written::Number(n) => (n.to_string(), None),
            Written::Step(s, at) => (format!("\"{s}"), Some(*at)),
        };
        let mut found = self.found.borrow_mut();
        let all = found.entry((line, call, said.clone())).or_insert_with(|| self.look(line, call, what));
        let turn = turns.entry((line, format!("{said} {step:?}"))).or_default();
        let (line, mut at) = all.get(*turn % all.len().max(1))?.clone();
        *turn += 1;
        let text = &self.text[self.lines[line].0.clone()];
        // One of the steps, unless it's the call that was found and not what's in it.
        if let Some(step) = step
            && let Some(from) = at.start.checked_add(step).filter(|_| text[at.clone()].starts_with(['"', '\'', '[']))
        {
            let from = from + opened(&text[at.clone()]);
            let rest = text.get(from..at.end)?;
            let long = rest.find(|c: char| c.is_whitespace() || matches!(c, '[' | ']' | '"' | '\''));
            at = from..from + long.unwrap_or(rest.len());
        }
        Some(Place { source: self.text.clone(), line, at })
    }

    fn look(&self, line: usize, call: &str, what: &Written) -> Vec<Spot> {
        let is = |l: usize, p: &Piece| match (what, p.kind) {
            (Written::Name(s) | Written::Step(s, _), Kind::Text) => unquoted(self.word(l, p)) == s,
            (Written::Number(n), Kind::Number) => self.word(l, p).parse() == Ok(*n),
            _ => false,
        };
        let mut calls = vec![];
        let mut inside = vec![];
        let here = &self.lines[line].1;
        for i in 1..here.len() {
            let called = self.word(line, &here[i]) == call && matches!(self.word(line, &here[i - 1]), ":" | ".");
            if !called {
                continue;
            }
            calls.push((line, here[i].at.clone()));
            let mut deep = 0;
            // What's in its brackets, which may close some lines down.
            let after = here[i + 1..].iter().map(|p| (line, p));
            let below = (line + 1..self.lines.len()).flat_map(|l| self.lines[l].1.iter().map(move |p| (l, p)));
            for (l, p) in after.chain(below) {
                match self.word(l, p) {
                    "(" | "{" => deep += 1,
                    ")" | "}" => deep -= 1,
                    _ if deep > 0 && is(l, p) => inside.push((l, p.at.clone())),
                    _ => {}
                }
                if deep <= 0 {
                    break;
                }
            }
        }
        if !inside.is_empty() {
            return inside;
        }
        // It was put in a name first: wherever that was, if there's only one it could be.
        if !matches!(what, Written::Number(_)) {
            let all = (0..self.lines.len()).flat_map(|l| self.lines[l].1.iter().map(move |p| (l, p)));
            let mut all = all.filter(|(l, p)| is(*l, p));
            if let (Some((l, p)), None) = (all.next(), all.next()) {
                return vec![(l, p.at.clone())];
            }
        }
        calls
    }
}

/// How long what some text is opened with is: a quote, or long brackets.
fn opened(s: &str) -> usize {
    match s.strip_prefix('[') {
        Some(rest) => rest.find('[').map_or(1, |i| i + 2),
        None => 1,
    }
}

fn unquoted(s: &str) -> &str {
    let n = opened(s);
    s.get(n..s.len().saturating_sub(n)).unwrap_or("")
}

// ---- what's wrong ----------------------------------------------------------------------------

impl Trouble {
    /// Where in the script it is: its line from 0, and the word it's about, or all of the line if there's no telling.
    pub fn place(&self, source: &str) -> Option<(usize, Range<usize>)> {
        let lines: Vec<&str> = source.split('\n').collect();
        let mut n = self.line?.checked_sub(1)?.min(lines.len() - 1);
        // What's missing at the end is missing after the last thing that's written.
        while n > 0 && lines[n].trim().is_empty() {
            n -= 1;
        }
        let mut within = Within::Nothing;
        for l in &lines[..n] {
            within = code::line(l, within).1;
        }
        let text = lines[n];
        let mut pieces = code::line(text, within).0;
        pieces.retain(|p| p.kind != Kind::Comment);
        if let Some(at) = self.names().find_map(|name| find(text, &pieces, name)) {
            return Some((n, at));
        }
        let all = pieces.first().map_or(0, |p| p.at.start)..pieces.last().map_or(text.trim_end().len(), |p| p.at.end);
        Some((n, all))
    }

    /// What's talked about, the likeliest first.
    fn names(&self) -> impl Iterator<Item = &str> {
        let what = self.what.as_str();
        let called = what.split_once(" called ").map(|x| x.1);
        // A name may have spaces in it, and there may be more said after it.
        let called = called.into_iter().flat_map(|c| {
            let first = c.split(' ').next().unwrap_or(c);
            [c, last_part(c), first, last_part(first)]
        });
        let quoted = what.split('"').skip(1).step_by(2);
        // These are in what's said, whatever it's about.
        let words = what.split_whitespace().map(|w| w.trim_end_matches(','));
        let words = words.filter(|w| !matches!(*w, "and" | "or" | "not" | "in" | "do" | "t"));
        called.chain(quoted).chain(words.flat_map(|w| [w, last_part(w)])).filter(|w| !w.is_empty())
    }
}

/// "t:play" as "play".
fn last_part(s: &str) -> &str {
    s.rsplit_once([':', '.']).map_or(s, |x| x.1)
}

/// Where a word is: a piece of the line, or in some text.
fn find(text: &str, pieces: &[Piece], word: &str) -> Option<Range<usize>> {
    let whole = pieces.iter().find(|p| match p.kind {
        Kind::Text => unquoted(&text[p.at.clone()]) == word,
        _ => &text[p.at.clone()] == word,
    });
    if let Some(p) = whole {
        return Some(p.at.clone());
    }
    // Two signs that aren't one in Wish: !=.
    if !word.contains(char::is_alphanumeric) {
        let signs = pieces.iter().filter(|p| p.kind == Kind::Sign);
        return signs.map(|p| p.at.start).find(|i| text[*i..].starts_with(word)).map(|i| i..i + word.len());
    }
    let ends = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '#'));
    pieces.iter().filter(|p| p.kind == Kind::Text).find_map(|p| {
        let s = &text[p.at.clone()];
        let (i, _) = s
            .match_indices(word)
            .find(|(i, _)| ends(s[..*i].chars().next_back()) && ends(s[i + word.len()..].chars().next()))?;
        Some(p.at.start + i..p.at.start + i + word.len())
    })
}
