// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A script as it's written, a line at a time: its words, numbers, text and comments. An editor
//! colours it by these, and [`suggest`](crate::suggest) reads them to see what's being written.

use std::ops::Range;

use crate::reference;

/// What a piece of a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Comment,
    /// Text in quotes. One that isn't closed goes on to the end of its line.
    Text,
    Number,
    /// One of the language's own words: if, end, local.
    Word,
    /// Something that comes with Wish: seq, t:play, print.
    Known,
    /// Any other name.
    Name,
    Sign,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub at: Range<usize>,
    pub kind: Kind,
}

/// What a line begins in the middle of: a comment or some text in long brackets, and how many
/// = signs those have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Within {
    #[default]
    Nothing,
    Comment(usize),
    Text(usize),
}

pub const WORDS: [&str; 22] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in", "local", "nil",
    "not", "or", "repeat", "return", "then", "true", "until", "while",
];

/// What there is without anything before it, besides the reference's.
const LOOSE: [&str; 13] = [
    "seq", "host", "patch", "pattern", "midi", "math", "string", "table", "ipairs", "pairs", "tostring", "tonumber",
    "type",
];

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The pieces of a line, and what the next begins within.
pub fn line(text: &str, within: Within) -> (Vec<Piece>, Within) {
    let mut pieces: Vec<Piece> = vec![];
    let mut at = 0;
    let mut now = within;
    loop {
        let (kind, level) = match now {
            Within::Nothing => break,
            Within::Comment(n) => (Kind::Comment, n),
            Within::Text(n) => (Kind::Text, n),
        };
        // (Only what a line begins within gets here: the rest are ended or carried on below.)
        let Some(end) = text[at..].find(&closing(level)).map(|i| at + i + level + 2) else {
            pieces.push(Piece { at: at..text.len(), kind });
            return (pieces, now);
        };
        pieces.push(Piece { at: at..end, kind });
        (at, now) = (end, Within::Nothing);
    }
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let run = |is: &dyn Fn(char) -> bool| rest.find(|c| !is(c)).unwrap_or(rest.len());
        let (long, kind) = match c {
            c if c.is_whitespace() => {
                at += c.len_utf8();
                continue;
            }
            '-' if rest.starts_with("--") => match opening(&rest[2..]) {
                Some(level) => match rest[level + 4..].find(&closing(level)) {
                    Some(i) => (level + 4 + i + level + 2, Kind::Comment),
                    None => {
                        pieces.push(Piece { at: at..text.len(), kind: Kind::Comment });
                        return (pieces, Within::Comment(level));
                    }
                },
                None => (rest.len(), Kind::Comment),
            },
            '[' if opening(rest).is_some() => {
                let level = opening(rest).unwrap_or(0);
                match rest[level + 2..].find(&closing(level)) {
                    Some(i) => (level + 2 + i + level + 2, Kind::Text),
                    None => {
                        pieces.push(Piece { at: at..text.len(), kind: Kind::Text });
                        return (pieces, Within::Text(level));
                    }
                }
            }
            '"' | '\'' => (quoted(rest, c), Kind::Text),
            c if c.is_ascii_digit() || c == '.' && rest[1..].starts_with(|c: char| c.is_ascii_digit()) => {
                (number(rest), Kind::Number)
            }
            c if is_name(c) => {
                let long = run(&is_name);
                (long, name(&rest[..long], text, &pieces))
            }
            _ => {
                let two = ["..", "==", "~=", "<=", ">=", "//", "::"].iter().any(|s| rest.starts_with(s));
                (if two { 2 } else { c.len_utf8() }, Kind::Sign)
            }
        };
        pieces.push(Piece { at: at..at + long, kind });
        at += long;
    }
    (pieces, Within::Nothing)
}

/// How many = signs a long bracket that starts here has.
fn opening(s: &str) -> Option<usize> {
    let rest = s.strip_prefix('[')?;
    let level = rest.len() - rest.trim_start_matches('=').len();
    rest[level..].starts_with('[').then_some(level)
}

fn closing(level: usize) -> String {
    format!("]{}]", "=".repeat(level))
}

/// How long some text in quotes is, with them.
fn quoted(s: &str, quote: char) -> usize {
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            c if c == quote => return i + 1,
            _ => {}
        }
    }
    s.len()
}

fn number(s: &str) -> usize {
    let mut before = ' ';
    for (i, c) in s.char_indices() {
        let sign = matches!(c, '+' | '-') && matches!(before, 'e' | 'E') && !s.starts_with("0x");
        // Two dots join things, and aren't in a number.
        let dot = c == '.' && !s[i + 1..].starts_with('.') && before != '.';
        if !(c.is_ascii_alphanumeric() || sign || dot) {
            return i;
        }
        before = c;
    }
    s.len()
}

/// What a name is, from what's before it.
fn name(word: &str, text: &str, before: &[Piece]) -> Kind {
    let sign = before.last().map_or("", |p| &text[p.at.clone()]);
    if matches!(sign, "." | ":") {
        // Whatever it's of: a track may be called anything, and so may t.
        let ours = reference::names().any(|n| n.rsplit_once(['.', ':']).is_some_and(|x| x.1 == word));
        let of = before.len().checked_sub(2).map_or("", |i| &text[before[i].at.clone()]);
        return if ours || matches!(of, "math" | "string" | "table") { Kind::Known } else { Kind::Name };
    }
    if WORDS.contains(&word) {
        Kind::Word
    } else if LOOSE.contains(&word) || matches!(word, "key" | "print") {
        Kind::Known
    } else {
        Kind::Name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(text: &str) -> Vec<(&str, Kind)> {
        line(text, Within::Nothing).0.into_iter().map(|p| (&text[p.at], p.kind)).collect()
    }

    #[test]
    fn a_lines_pieces() {
        use Kind::*;
        assert_eq!(
            pieces("  t:play(bass, \"c3\", {vel = 0.5}) -- soft"),
            [
                ("t", Name),
                (":", Sign),
                ("play", Known),
                ("(", Sign),
                ("bass", Name),
                (",", Sign),
                ("\"c3\"", Text),
                (",", Sign),
                ("{", Sign),
                ("vel", Name),
                ("=", Sign),
                ("0.5", Number),
                ("}", Sign),
                (")", Sign),
                ("-- soft", Comment),
            ]
        );
        assert_eq!(pieces("if seq.lop"), [("if", Word), ("seq", Known), (".", Sign), ("lop", Name)]);
        // Not a number with dots in it, and quotes that are in the text.
        assert_eq!(pieces("1..2"), [("1", Number), ("..", Sign), ("2", Number)]);
        assert_eq!(pieces("1e-3-.5"), [("1e-3", Number), ("-", Sign), (".5", Number)]);
        assert_eq!(pieces(r#"'a\'b' "é"#), [(r"'a\'b'", Text), ("\"é", Text)]);
    }

    #[test]
    fn what_goes_on_over_lines() {
        let (p, w) = line("a --[[ one", Within::Nothing);
        assert_eq!((p.len(), w), (2, Within::Comment(0)));
        assert_eq!(line("two", w), (vec![Piece { at: 0..3, kind: Kind::Comment }], w));
        let (p, w) = line("]] b", w);
        assert_eq!((p[0].at.clone(), p[1].kind, w), (0..2, Kind::Name, Within::Nothing));
        let (_, w) = line("x = [=[ ]] ", w);
        assert_eq!(w, Within::Text(1));
        assert_eq!(line("]=]", w).1, Within::Nothing);
        assert_eq!(line("a[1] --[[ b ]] c", Within::Nothing).0.last().map(|p| p.kind), Some(Kind::Name));
        assert_eq!(line("", Within::Comment(0)).1, Within::Comment(0));
    }
}
