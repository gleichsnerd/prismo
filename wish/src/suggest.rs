// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What could be written next, for an editor to offer: Wish's own functions and their options,
//! from the [`reference`], and names from the song, from whoever [knows](Known) it.
//!
//! It goes by what's written before the caret, which needn't be right or finished. So nothing here
//! runs any of it: it's read a piece at a time, as far as working out that `bass` is a track.

use std::collections::HashMap;

use crate::code::{self, Kind, Within};
use crate::reference::{self, Entry};

/// Something with a name, and a few words about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    pub what: String,
}

impl Named {
    pub fn new(name: impl Into<String>, what: impl Into<String>) -> Named {
        Named { name: name.into(), what: what.into() }
    }
}

/// What there is in the app. Each is only asked for where it could be written.
pub trait Known {
    fn tracks(&self) -> Vec<Named>;
    /// The instruments a track can have, by their whole names.
    fn sounds(&self) -> Vec<Named>;
    /// Those that patch.load can.
    fn patches(&self) -> Vec<Named>;
    fn effects(&self) -> Vec<Named>;
    fn commands(&self) -> Vec<Named>;
    fn loops(&self) -> Vec<String>;
    /// The controls of a track's sound, or of a patch.
    fn controls(&self, track: Option<&str>) -> Vec<Named>;
    /// What a patch's control can be set to, if that's one of a few things.
    fn choices(&self, control: &str) -> Vec<String>;
    /// An effect's knobs, by its kind, and what one of them can be. (Of none in particular: there are none.)
    fn knobs(&self, _kind: Option<&str>) -> Vec<Named> {
        vec![]
    }
    fn knob_choices(&self, _kind: Option<&str>, _knob: &str) -> Vec<String> {
        vec![]
    }
    /// The clips a track has.
    fn clips(&self, _track: Option<&str>) -> Vec<Named> {
        vec![]
    }
    /// The notes that mean something of their own on a track: a kit's drums.
    fn drums(&self, track: Option<&str>) -> Vec<Named>;
    /// The track that `here` is, in a clip's code.
    fn here(&self) -> Option<String>;
}

/// What sort of thing a suggestion is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sort {
    Function,
    /// Something to read or set: t.n, track.volume.
    Value,
    Option,
    /// One of the language's words, or a few that go together.
    Word,
    /// A name the script gave something.
    Yours,
    Track,
    Sound,
    Patch,
    Note,
    Control,
    Choice,
    Effect,
    Clip,
    Loop,
    Command,
}

/// Something that could be written.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub sort: Sort,
    pub name: String,
    pub what: String,
    /// All that the reference says of it, if it's in there.
    pub entry: Option<&'static Entry>,
    /// What's written if it's taken, and where in that the caret goes.
    pub text: String,
    pub caret: usize,
}

/// What's suggested, and what of the caret's line it would take the place of, in bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestions {
    pub from: usize,
    pub to: usize,
    /// The track that the notes are for, where that's known.
    pub track: Option<String>,
    pub all: Vec<Suggestion>,
}

/// What of Lua's own is used most in a script, besides what the reference has.
const LUA: &[Entry] = &[
    e("math.floor(x)", "The whole number below.", "print(math.floor(2.7))"),
    e("math.ceil(x)", "The whole number above.", "print(math.ceil(2.2))"),
    e("math.abs(x)", "How far a number is from 0.", "print(math.abs(-3))"),
    e("math.min(a, b)", "The smallest of some numbers.", "print(math.min(3, 5))"),
    e("math.max(a, b)", "The biggest of some numbers.", "print(math.max(3, 5))"),
    e("math.sin(x)", "Goes smoothly between -1 and 1 as x goes up.", "print(math.sin(math.pi / 2))"),
    e("math.cos(x)", "The same as math.sin, but starting from 1.", "print(math.cos(0))"),
    e("math.sqrt(x)", "The square root.", "print(math.sqrt(9))"),
    e("math.random(low, high)", "A whole number at random, from one to another.", "print(math.random(1, 6))"),
    e("math.pi", "Half the way round a circle: about 3.14.", "print(math.sin(math.pi / 2))"),
    e(
        "string.format(words, …)",
        "Puts numbers in some words, in place of each %d.",
        "print(string.format(\"Bar %d\", 4))",
    ),
    e("string.rep(words, n)", "The same words so many times.", "print(string.rep(\"c1 ~ \", 4))"),
    e(
        "string.sub(words, from, to)",
        "Part of some words, by the places of its letters.",
        "print(string.sub(\"c3 e3\", 1, 2))",
    ),
    e(
        "table.insert(list, value)",
        "Adds something to the end of a list.",
        "local l = {\"c3\"}\ntable.insert(l, \"e3\")",
    ),
    e("table.remove(list, n)", "Takes the nth thing out of a list.", "local l = {\"c3\", \"e3\"}\ntable.remove(l, 1)"),
    e("table.concat(list, between)", "Joins a list into words.", "print(table.concat({\"c3\", \"e3\"}, \" \"))"),
    e("table.sort(list)", "Puts a list in order.", "local l = {3, 1, 2}\ntable.sort(l)"),
    e(
        "ipairs(list)",
        "Each thing in a list in turn, for a for.",
        "for i, n in ipairs({\"c3\", \"e3\"}) do print(i, n) end",
    ),
    e(
        "pairs(table)",
        "Each name in a table and what it is, for a for.",
        "for k, v in pairs({a = 1}) do print(k, v) end",
    ),
    e("tostring(x)", "Something as words.", "print(tostring(4))"),
    e("tonumber(words)", "Words as a number.", "print(tonumber(\"4\") + 1)"),
    e("type(x)", "What kind of thing something is.", "print(type(\"c3\"))"),
];

/// Ways of writing: what's shown, what's written (with ‸ for the caret), and what it does.
const WAYS: &[(&str, &str, &str)] = &[
    ("if … then … end", "if ‸ then\n  \nend", "Does something only if something else is so."),
    ("if … then … else … end", "if ‸ then\n  \nelse\n  \nend", "Does one thing or another."),
    ("for i = 1, 4 do … end", "for i = 1, ‸ do\n  \nend", "Does something so many times."),
    (
        "for i, x in ipairs(list) do … end",
        "for i, x in ipairs(‸) do\n  \nend",
        "Does something with each thing in a list.",
    ),
    ("while … do … end", "while ‸ do\n  \nend", "Does something for as long as something else is so."),
    ("function name() … end", "function ‸()\n  \nend", "Some code with a name, to use again."),
    ("local name = value", "local ‸ = ", "Gives something a name, to use again."),
];

/// The kinds of motion, for track:motion.
const MOTION: &[(&str, &str)] = &[
    ("lfo", "Over and over, in time with the song."),
    ("envelope", "Each time a note plays."),
    ("follower", "By how loud a track is."),
    ("steps", "From one place to the next, in time."),
    ("shape", "A shape of your own, from a sum."),
    ("knob", "One knob that turns several things."),
];

/// What a song can be tuned to, for host.tuning.
const TUNING: &[(&str, &str)] = &[
    ("equal", "The usual twelve equal steps."),
    ("just", "Chords ring pure."),
    ("pythagorean", "Pure fifths."),
    ("meantone", "As old organs are."),
    ("werckmeister", "As it was in Bach's day."),
    ("quarter tones", "24 steps to an octave."),
    ("five equal steps", "Near a slendro."),
];

const fn e(how: &'static str, what: &'static str, example: &'static str) -> Entry {
    Entry { how, what, options: &[], example }
}

fn entries() -> impl Iterator<Item = &'static Entry> {
    // (What's left are ways of writing.)
    let ours = reference::SECTIONS.iter().flat_map(|s| s.entries);
    ours.filter(|e| is_name(e.name()) && !e.name().starts_with("p.") || matches!(e.name(), "print")).chain(LUA)
}

/// Whether it's a function's name, or something's that a function's in.
fn is_name(n: &str) -> bool {
    let word = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric());
    n == "key" || n.split_once(['.', ':']).is_some_and(|(a, b)| word(a) && word(b))
}

fn entry(name: &str) -> Option<&'static Entry> {
    entries().find(|e| e.name() == name)
}

/// What goes in an entry's brackets, one at a time.
fn args(e: &'static Entry) -> Vec<&'static str> {
    let Some(inner) = e.how[e.name().len()..].strip_prefix('(').and_then(|s| s.strip_suffix(')')) else {
        return vec![];
    };
    let (mut depth, mut from, mut out) = (0, 0, vec![]);
    for (i, c) in inner.char_indices() {
        match c {
            '(' | '{' => depth += 1,
            ')' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(inner[from..i].trim());
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(inner[from..].trim());
    out.retain(|a| !a.is_empty());
    out
}

/// Those that are often left out.
fn spare(arg: &str) -> bool {
    arg.starts_with('{')
        || matches!(arg, "channel" | "offset" | "rotate" | "group" | "settings" | "bar" | "from" | "root")
}

// ---- what's written so far -------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Word<'a> {
    text: &'a str,
    kind: Kind,
}

/// What some code comes to, as far as can be told.
#[derive(Clone, Debug, PartialEq)]
enum Is {
    Unknown,
    Module(String),
    /// One of the reference's, not called yet.
    Function(String),
    Cursor,
    Track(Option<String>),
    /// An effect, of this kind.
    Effect(Option<String>),
    Clip,
    /// Some motion, and the track it's on.
    Motion(Option<String>),
    /// A list of them.
    Many(Box<Is>),
    Patch,
    /// Controls of a patch whose names begin alike: "f1", "lfo3".
    Group(String),
    Text(String),
}

/// A call that's being written, and which of the things in its brackets that is.
struct Call {
    function: String,
    /// What it's called on, for track:set.
    of: Is,
    arg: usize,
    /// Where its brackets open.
    open: usize,
    /// It's in braces inside that, which begin here.
    brace: Option<usize>,
}

struct Reader<'a> {
    words: Vec<Word<'a>>,
    names: HashMap<&'a str, Is>,
    /// The names, in the order they were given.
    order: Vec<&'a str>,
    known: &'a dyn Known,
}

impl<'a> Reader<'a> {
    fn new(words: Vec<Word<'a>>, known: &'a dyn Known) -> Reader<'a> {
        let mut r = Reader { words, names: HashMap::new(), order: vec![], known };
        if let Some(here) = known.here() {
            r.name("here", Is::Text(here));
        }
        r.name_all();
        r
    }

    fn text(&self, i: usize) -> &'a str {
        self.words.get(i).map_or("", |w| if w.kind == Kind::Text { "\"" } else { w.text })
    }

    fn named(&self, i: usize) -> bool {
        self.words.get(i).is_some_and(|w| matches!(w.kind, Kind::Name | Kind::Known))
    }

    fn name(&mut self, name: &'a str, is: Is) {
        if self.names.insert(name, is).is_none() {
            self.order.push(name);
        }
    }

    /// Each name that's given to something, and what that is.
    fn name_all(&mut self) {
        for i in 0..self.words.len() {
            match self.text(i) {
                "=" if i > 0 && self.named(i - 1) => {
                    // An option's name, or something's that belongs to something.
                    let before = if i > 1 { self.text(i - 2) } else { "" };
                    if !matches!(before, "." | ":" | "{") && !(before == "," && self.in_braces(i)) {
                        let is = self.value(i + 1).0;
                        self.name(self.words[i - 1].text, is);
                    }
                }
                "function" => {
                    let mut at = i + 1;
                    if self.named(at) && self.text(at + 1) == "(" {
                        self.name(self.words[at].text, Is::Unknown);
                        at += 1;
                    }
                    let turn = self.call(i).is_some_and(|c| c.function == "seq.loop");
                    at += 1;
                    while self.named(at) {
                        self.name(self.words[at].text, if turn { Is::Cursor } else { Is::Unknown });
                        at += if self.text(at + 1) == "," { 2 } else { 1 };
                    }
                }
                "for" => {
                    let mut at = i + 1;
                    while self.named(at) {
                        self.name(self.words[at].text, Is::Unknown);
                        at += if self.text(at + 1) == "," { 2 } else { 1 };
                    }
                    // Each of a list of effects or clips is one.
                    if (self.text(at), self.text(at + 1), self.text(at + 2)) == ("in", "ipairs", "(")
                        && let Is::Many(one) = self.value(at + 3).0
                    {
                        self.name(self.words[at - 1].text, *one);
                    }
                }
                "local" if self.named(i + 1) && self.text(i + 2) != "=" => {
                    self.name(self.words[i + 1].text, Is::Unknown);
                }
                _ => {}
            }
        }
    }

    fn in_braces(&self, i: usize) -> bool {
        self.opens(i).is_some_and(|o| self.text(o) == "{")
    }

    /// Where the bracket that `end` is in was opened, if that's in the same bit of code.
    fn opens(&self, end: usize) -> Option<usize> {
        let mut depth = 0;
        for i in (0..end).rev() {
            match self.text(i) {
                ")" | "}" | "]" => depth += 1,
                "(" | "{" | "[" if depth == 0 => return Some(i),
                "(" | "{" | "[" => depth -= 1,
                "function" | "do" | "then" | "else" | "repeat" | "local" | "return" if depth == 0 => return None,
                // A function that's finished: what's in it is of no account.
                "end" if depth == 0 => return self.opens(self.begins(i)?),
                _ => {}
            }
        }
        None
    }

    /// What an end is the end of.
    fn begins(&self, end: usize) -> Option<usize> {
        let mut depth = 0;
        for i in (0..end).rev() {
            match self.text(i) {
                "end" => depth += 1,
                // (A for or a while has a do, which is what's counted.)
                "function" | "do" | "if" if depth == 0 => return Some(i),
                "function" | "do" | "if" => depth -= 1,
                _ => {}
            }
        }
        None
    }

    /// The call that what comes at `end` is in.
    fn call(&self, end: usize) -> Option<Call> {
        let mut open = self.opens(end)?;
        let mut from = end;
        let mut brace = None;
        while self.text(open) != "(" {
            if self.text(open) == "{" {
                brace = Some(open);
            }
            (from, open) = (open, self.opens(open)?);
        }
        let start = self.begin(open)?;
        let Is::Function(function) = self.value_to(start, open) else { return None };
        // What it's of is all but its own name and the dot before that.
        let of = if open >= start + 2 { self.value_to(start, open - 2) } else { Is::Unknown };
        let mut arg = 0;
        let (mut depth, mut i) = (0, open + 1);
        while i < from {
            match self.text(i) {
                "(" | "{" | "[" | "function" | "do" | "if" => depth += 1,
                ")" | "}" | "]" | "end" => depth -= 1,
                "," if depth == 0 => arg += 1,
                _ => {}
            }
            i += 1;
        }
        Some(Call { function, of, arg, open, brace })
    }

    /// Where something like a.b(c):d, up to `end`, begins.
    fn begin(&self, end: usize) -> Option<usize> {
        let mut i = end;
        loop {
            i = i.checked_sub(1)?;
            while matches!(self.text(i), ")" | "]") {
                i = self.opens(i)?.checked_sub(1)?;
            }
            if !self.named(i) {
                return None;
            }
            match i.checked_sub(1).map(|b| self.text(b)) {
                Some("." | ":") => i -= 1,
                _ => return Some(i),
            }
        }
    }

    /// What's written from here on comes to, and where it ends.
    fn value(&self, at: usize) -> (Is, usize) {
        self.follow(at, self.words.len())
    }

    fn value_to(&self, from: usize, to: usize) -> Is {
        let (is, end) = self.follow(from, to);
        if end == to { is } else { Is::Unknown }
    }

    fn follow(&self, at: usize, to: usize) -> (Is, usize) {
        let Some(first) = self.words.get(at).filter(|_| at < to) else { return (Is::Unknown, at) };
        if first.kind == Kind::Text {
            return (Is::Text(first.text.trim_matches(['"', '\'']).to_string()), at + 1);
        }
        if !self.named(at) {
            return (Is::Unknown, at);
        }
        let mut is = self.names.get(first.text).cloned().unwrap_or_else(|| match first.text {
            m @ ("seq" | "host" | "patch" | "pattern" | "midi" | "math" | "string" | "table") => Is::Module(m.into()),
            "key" => Is::Function("key".into()),
            // What a loop's turn is always called.
            "t" => Is::Cursor,
            _ => Is::Unknown,
        });
        let mut i = at + 1;
        // What the last name's of.
        let mut of = Is::Unknown;
        while i < to {
            match self.text(i) {
                sign @ ("." | ":") if self.named(i + 1) && i + 1 < to => {
                    of = std::mem::replace(&mut is, Is::Unknown);
                    is = part(&of, sign, self.words[i + 1].text);
                    i += 2;
                }
                open @ ("(" | "[") => {
                    let mut depth = 0;
                    let close = (i..to).find(|k| {
                        match self.text(*k) {
                            "(" | "{" | "[" => depth += 1,
                            ")" | "}" | "]" => depth -= 1,
                            _ => {}
                        }
                        depth == 0
                    });
                    let Some(close) = close else { return (is, i) };
                    is = match (open, &is) {
                        ("(", Is::Function(f)) => came_to(f, &of, || self.follow(i + 1, close).0),
                        ("[", Is::Many(one)) => (**one).clone(),
                        ("[", Is::Group(g)) if close == i + 2 => Is::Group(format!("{g}{}", self.text(i + 1))),
                        _ => Is::Unknown,
                    };
                    i = close + 1;
                }
                _ => break,
            }
        }
        (is, i)
    }
}

/// What something of something is.
fn part(of: &Is, sign: &str, name: &str) -> Is {
    let whole = match of {
        Is::Module(m) => format!("{m}{sign}{name}"),
        Is::Cursor => format!("t{sign}{name}"),
        Is::Track(_) => format!("track{sign}{name}"),
        Is::Effect(_) => format!("effect{sign}{name}"),
        Is::Clip => format!("clip{sign}{name}"),
        Is::Motion(_) => format!("motion{sign}{name}"),
        Is::Patch if sign == ":" => format!("p:{name}"),
        Is::Patch => return Is::Group(name.into()),
        Is::Group(g) => return Is::Group(format!("{g}_{name}")),
        _ => return Is::Unknown,
    };
    if entry(&whole).is_some() { Is::Function(whole) } else { Is::Unknown }
}

/// What a function gives.
fn came_to(function: &str, of: &Is, first: impl Fn() -> Is) -> Is {
    let track = || if let Is::Track(name) = of { name.clone() } else { None };
    match function {
        "track:motion" => Is::Motion(track()),
        "track:motions" => Is::Many(Box::new(Is::Motion(track()))),
        "track:send" | "track:unsend" | "track:automate" => Is::Track(track()),
        "effect:automate" | "motion:move" | "motion:automate" => of.clone(),
        "host.track" | "host.add" => Is::Track(if let Is::Text(name) = first() { Some(name) } else { None }),
        "track:clip" | "track:set" => Is::Track(None),
        "track:device" | "effect:device" => Is::Effect(if let Is::Text(kind) = first() { Some(kind) } else { None }),
        "track:devices" => Is::Many(Box::new(Is::Effect(if let Is::Text(kind) = first() { Some(kind) } else { None }))),
        "track:find" => Is::Clip,
        "track:clips" => Is::Many(Box::new(Is::Clip)),
        "patch.load" | "patch.new" | "patch.morph" | "p:mutate" | "p:copy" => Is::Patch,
        "t:play" | "t:steps" | "t:euclid" | "t:wait" | "t:at" | "t:set" | "t:ramp" => Is::Cursor,
        _ => Is::Unknown,
    }
}

// ---- what to suggest -------------------------------------------------------------------------

/// What's suggested at a place in some code: a line, from 0, and how many bytes along it. It's
/// nothing where there's nothing to go by, unless it's been `asked` for.
pub fn suggest(source: &str, line: usize, column: usize, known: &dyn Known, asked: bool) -> Option<Suggestions> {
    let mut words = vec![];
    let mut within = Within::Nothing;
    let mut lines = source.lines();
    for text in lines.by_ref().take(line) {
        let (pieces, next) = code::line(text, within);
        words.extend(pieces.into_iter().map(|p| Word { text: &text[p.at], kind: p.kind }));
        within = next;
    }
    let text = lines.next().unwrap_or("");
    let before = text.get(..column)?;
    let after = &text[column..];
    if within != Within::Nothing && !matches!(code::line(before, within).1, Within::Nothing) {
        return None;
    }
    let (pieces, next) = code::line(before, within);
    if next != Within::Nothing {
        return None;
    }
    let last = pieces.last().cloned();
    words.extend(pieces.into_iter().map(|p| Word { text: &before[p.at], kind: p.kind }));
    let words: Vec<Word> = words.into_iter().filter(|w| w.kind != Kind::Comment).collect();
    match last {
        Some(p) if p.kind == Kind::Comment => None,
        Some(p) if p.kind == Kind::Text && open_text(&before[p.at.clone()]) => {
            let r = Reader::new(words[..words.len() - 1].to_vec(), known);
            in_quotes(&r, before, p.at.start, after)
        }
        Some(p) if p.at.end == column && p.kind == Kind::Number => None,
        Some(p) if p.at.end == column && matches!(p.kind, Kind::Name | Kind::Known | Kind::Word) => {
            let r = Reader::new(words[..words.len() - 1].to_vec(), known);
            in_code(&r, &before[p.at.clone()], column, after, asked)
        }
        _ => in_code(&Reader::new(words, known), "", column, after, asked),
    }
}

/// Whether some text in quotes hasn't been closed.
fn open_text(s: &str) -> bool {
    let Some(quote) = s.chars().next().filter(|q| matches!(q, '"' | '\'')) else { return false };
    let mut escaped = false;
    !s.chars().skip(1).any(|c| {
        let ends = c == quote && !escaped;
        escaped = c == '\\' && !escaped;
        ends
    })
}

/// What goes somewhere, in quotes.
struct Quoted {
    all: Vec<Suggestion>,
    track: Option<String>,
    /// There can be several, one after another: a row of steps.
    row: bool,
    /// Something else has to come after it.
    more: bool,
}

/// The names there are for what comes next, after all of `r`.
fn quoted(r: &Reader) -> Option<Quoted> {
    let end = r.words.len();
    let named = |sort, all: Vec<Named>| all.into_iter().map(|n| plain(sort, n.name, n.what)).collect::<Vec<_>>();
    let one = |all| Some(Quoted { all, track: None, row: false, more: false });
    // Something being set, or compared.
    if matches!(r.text(end.wrapping_sub(1)), "=" | "==" | "~=") {
        let to = end - 1;
        let start = r.begin(to)?;
        let of = if to >= start + 2 { r.value_to(start, to - 2) } else { return None };
        let name = r.words[to - 1].text;
        return match (&of, r.value_to(start, to)) {
            (Is::Track(_), _) if name == "instrument" => one(named(Sort::Sound, r.known.sounds())),
            (Is::Track(_), _) if name == "kind" => {
                one(["instrument", "audio", "group", "return"].map(|k| plain(Sort::Choice, k, "")).to_vec())
            }
            (Is::Track(_), _) if name == "group" => one(named(Sort::Track, r.known.tracks())),
            (Is::Motion(_), _) if name == "follows" => one(named(Sort::Track, r.known.tracks())),
            (Is::Motion(_), _) if name == "wave" => {
                one(["sine", "triangle", "saw", "square", "random"].map(|w| plain(Sort::Choice, w, "")).to_vec())
            }
            (Is::Effect(_), _) if name == "listens_to" => one(named(Sort::Track, r.known.tracks())),
            (Is::Effect(kind), _) => {
                let all = r.known.knob_choices(kind.as_deref(), name).into_iter();
                one(all.map(|c| plain(Sort::Choice, c, "")).collect())
            }
            (_, Is::Group(id)) => one(r.known.choices(&id).into_iter().map(|c| plain(Sort::Choice, c, "")).collect()),
            _ => None,
        };
    }
    let call = r.call(end)?;
    let args = args(entry(&call.function)?);
    let arg = args.get(call.arg)?;
    if arg.starts_with('{') || call.brace.is_some() && !matches!(*arg, "note" | "notes" | "list") {
        return None;
    }
    // Whose notes or controls: the track that's said first, or the one it's called on.
    let track = || match (&call.of, call.function.starts_with("track:")) {
        (Is::Track(name), true) => name.clone(),
        _ if args.first() == Some(&"track") => match r.follow(call.open + 1, end).0 {
            Is::Text(name) | Is::Track(Some(name)) => Some(name),
            _ => None,
        },
        _ => None,
    };
    let more = call.brace.is_none() && args.get(call.arg + 1).is_some_and(|a| !spare(a));
    let of_track = |all, track| Some(Quoted { all, track, row: false, more });
    let known = r.known;
    match (call.function.as_str(), *arg) {
        ("patch.load", _) => of_track(named(Sort::Patch, known.patches()), None),
        ("seq.stop", _) => one(known.loops().into_iter().map(|l| plain(Sort::Loop, l, "")).collect()),
        ("host.command", _) => one(named(Sort::Command, known.commands())),
        ("host.track", _) | (_, "track") => of_track(named(Sort::Track, known.tracks()), None),
        (_, "sound") => {
            let others = [
                ("Audio", "A track for recordings."),
                ("Group", "A track that others go through."),
                ("Return", "A track for a shared effect."),
            ];
            let others = others.map(|(n, w)| plain(Sort::Sound, n, w));
            of_track(named(Sort::Sound, known.sounds()).into_iter().chain(others).collect(), None)
        }
        ("track:find", _) => {
            let track = track();
            let all = named(Sort::Clip, known.clips(track.as_deref()));
            of_track(all, track)
        }
        ("track:device" | "track:devices" | "effect:device", _) => one(named(Sort::Effect, known.effects())),
        ("track:motion", "kind") => one(MOTION.iter().map(|(k, what)| plain(Sort::Choice, *k, *what)).collect()),
        ("host.tuning", "tuning") => one(TUNING.iter().map(|(k, what)| plain(Sort::Choice, *k, *what)).collect()),
        ("track:automate" | "track:automation" | "motion:move", "control") => {
            let track = if let Is::Motion(t) = &call.of { t.clone() } else { track() };
            let mixer = [("volume", "How loud it is, in dB."), ("pan", "Where it is, from -1 to 1.")];
            let mixer = mixer.map(|(n, what)| plain(Sort::Control, n, what));
            let sound = named(Sort::Control, known.controls(track.as_deref()));
            of_track(mixer.into_iter().chain(sound).collect(), track)
        }
        (_, "control") => {
            let track = track();
            of_track(named(Sort::Control, known.controls(track.as_deref())), track)
        }
        ("effect:automate" | "effect:automation", "knob") => {
            let Is::Effect(kind) = &call.of else { return None };
            of_track(named(Sort::Control, known.knobs(kind.as_deref())), None)
        }
        ("p:mutate", "group") => {
            one(groups(&known.controls(None), "").into_iter().map(|g| plain(Sort::Control, g.name, g.what)).collect())
        }
        ("t:pick" | "key" | "pattern.parse", _) | (_, "note" | "steps" | "notes") => {
            let track = track();
            let row = matches!(*arg, "steps" | "notes") && call.brace.is_none();
            let mut q = of_track(notes(&known.drums(track.as_deref())), track)?;
            (q.row, q.more) = (row, q.more && *arg == "note" && call.function == "t:euclid");
            Some(q)
        }
        _ => None,
    }
}

fn plain(sort: Sort, name: impl Into<String>, what: impl Into<String>) -> Suggestion {
    let name: String = name.into();
    Suggestion { sort, what: what.into(), entry: None, text: name.clone(), caret: name.len(), name }
}

/// Every note, the likeliest first: a kit's drums, or from the middle up and then down.
fn notes(drums: &[Named]) -> Vec<Suggestion> {
    if !drums.is_empty() {
        return drums.iter().map(|d| plain(Sort::Note, d.name.as_str(), d.what.as_str())).collect();
    }
    const NAMES: [&str; 12] = ["c", "c#", "d", "d#", "e", "f", "f#", "g", "g#", "a", "a#", "b"];
    let octaves = [3, 4, 2, 1, 5, 0, 6, 7, -1, -2];
    let all = octaves.iter().flat_map(|o| NAMES.iter().map(move |n| (n, o)));
    all.map(|(n, o)| plain(Sort::Note, format!("{n}{o}"), if (*n, *o) == ("c", 3) { "Middle C." } else { "" }))
        .collect()
}

fn in_quotes(r: &Reader, before: &str, open: usize, after: &str) -> Option<Suggestions> {
    let quote = before[open..].chars().next()?;
    let q = quoted(r)?;
    let written = &before[open + 1..];
    if q.row {
        let from = written.rfind([' ', '[', ']', '\t']).map_or(open + 1, |i| open + 1 + i + 1);
        let all = fitting(q.all, &before[from..]);
        return offered(from, before.len(), q.track, all, &before[from..]);
    }
    // Up to the quote that closes it, if that's what the next one is.
    let close = after.find(quote).filter(|i| !after[..*i].contains([',', '(', ')', '{', '}', '=']));
    let to = before.len() + close.map_or(0, |i| i + 1);
    let last = after[close.map_or(0, |i| i + 1)..].trim();
    let on = if q.more && matches!(last, "" | ")") { ", " } else { "" };
    let mut all = fitting(q.all, written);
    // Written already, with nothing left to do but close it.
    if all.first().is_some_and(|s| s.name == written) && close.is_some() {
        return None;
    }
    for s in &mut all {
        s.text = format!("{}{quote}{on}", escaped(&s.name, quote));
        s.caret = s.text.len();
    }
    offered(open + 1, to, q.track, all, "")
}

fn escaped(s: &str, quote: char) -> String {
    s.replace('\\', "\\\\").replace(quote, &format!("\\{quote}"))
}

fn in_code(r: &Reader, word: &str, column: usize, after: &str, asked: bool) -> Option<Suggestions> {
    let end = r.words.len();
    let before = |n: usize| end.checked_sub(n).map_or("", |i| r.text(i));
    let from = column - word.len();
    // What's there already isn't written again.
    let called = after.starts_with('(');
    let shorten = |all: Vec<Suggestion>| -> Vec<Suggestion> {
        if !called {
            return all;
        }
        let cut = |s: Suggestion| match s.text.find('(') {
            Some(i) if s.sort == Sort::Function => Suggestion { caret: i, text: s.text[..i].into(), ..s },
            _ => s,
        };
        all.into_iter().map(cut).collect()
    };
    match before(1) {
        sign @ ("." | ":") => {
            let is = r.value_to(r.begin(end - 1)?, end - 1);
            let all = fitting(parts(r, &is, sign), word);
            // The sign's written again, as it may be the other that's wanted.
            return offered(from - sign.len(), column, None, shorten(all), &format!("{sign}{word}"));
        }
        // A new name: it's whatever its writer likes.
        "local" | "function" | "for" | "goto" | "::" => return None,
        _ => {}
    }
    if let Some(call) = r.call(end)
        && matches!(before(1), "(" | "{" | ",")
        && let Some(e) = entry(&call.function)
        && let Some(arg) = args(e).get(call.arg)
    {
        let options = arg.starts_with('{') && !e.options.is_empty();
        if let Some(open) = call.brace.filter(|_| options) {
            let used = |name: &str| (open..end).any(|i| r.words[i].text == name && r.text(i + 1) == "=");
            let left = e.options.iter().filter(|o| !used(o.0));
            let all = left.map(|(name, what)| {
                let text = format!("{name} = ");
                Suggestion { caret: text.len(), text, ..plain(Sort::Option, *name, format!("{}.", capital(what))) }
            });
            return offered(from, column, None, fitting(all.collect(), word), word);
        }
        if word.is_empty() && options && before(1) == "," {
            let all = e.options.iter().map(|(name, what)| {
                let text = format!("{{{name} = }}");
                let what = format!("{}.", capital(what));
                Suggestion { caret: text.len() - 1, text, ..plain(Sort::Option, format!("{{{name} = …}}"), what) }
            });
            return offered(from, column, None, all.collect(), word);
        }
        // Names that go in quotes, before there are any.
        if word.is_empty()
            && let Some(q) = quoted(r)
        {
            let on = if q.more && matches!(after.trim(), "" | ")") { ", " } else { "" };
            let mut all = q.all;
            for s in &mut all {
                s.text = format!("\"{}\"{on}", escaped(&s.name, '"'));
                // In a row of steps there's more to write before it's closed.
                s.caret = if q.row { s.text.len() - 1 } else { s.text.len() };
            }
            return offered(from, column, q.track, all, word);
        }
    }
    if word.is_empty() && !asked {
        return None;
    }
    offered(from, column, None, shorten(fitting(anything(r, word), word)), word)
}

/// What there is of something, after its dot or its colon.
fn parts(r: &Reader, is: &Is, sign: &str) -> Vec<Suggestion> {
    let of = match is {
        Is::Module(m) if sign == "." => m.as_str(),
        Is::Cursor => "t",
        Is::Track(_) => "track",
        Is::Effect(_) => "effect",
        Is::Clip => "clip",
        Is::Motion(_) => "motion",
        Is::Patch => "p",
        Is::Group(g) if sign == "." => {
            return groups(&r.known.controls(None), &format!("{g}_")).into_iter().map(control).collect();
        }
        _ => return vec![],
    };
    let ours = entries().filter_map(|e| Some((e, e.name().strip_prefix(of)?)));
    let mut all: Vec<Suggestion> =
        ours.filter(|(_, rest)| rest.starts_with([':', '.'])).map(|(e, rest)| written(e, rest)).collect();
    if *is == Is::Patch {
        all.extend(groups(&r.known.controls(None), "").into_iter().map(control));
        all.extend(r.known.controls(None).into_iter().map(control));
    }
    if let Is::Effect(kind) = is {
        all.retain(|s| s.name != "effect.knob");
        all.splice(0..0, r.known.knobs(kind.as_deref()).into_iter().map(control));
    }
    // Those that go with what's been written come first.
    all.sort_by_key(|s| !s.text.starts_with(sign));
    all
}

fn control(n: Named) -> Suggestion {
    let text = format!(".{}", n.name);
    Suggestion { caret: text.len(), text, ..plain(Sort::Control, n.name, n.what) }
}

/// The controls whose names begin this way, without that: or what several of those begin with.
fn groups(controls: &[Named], begin: &str) -> Vec<Named> {
    let rest = controls.iter().filter_map(|c| Some((c.name.strip_prefix(begin)?, c)));
    if !begin.is_empty() {
        return rest.map(|(n, c)| Named::new(n, c.what.as_str())).collect();
    }
    let mut all: Vec<Named> = vec![];
    for (name, _) in rest {
        let Some((group, _)) = name.split_once('_') else { continue };
        if !all.iter().any(|g| g.name == group) {
            all.push(Named::new(group, format!("The controls that begin with {group}.")));
        }
    }
    all
}

/// One of the reference's, as it's written: with its brackets, and what always goes in them.
fn written(e: &'static Entry, name: &str) -> Suggestion {
    let args = args(e);
    let call = e.how[e.name().len()..].starts_with('(');
    let mut text = name.to_string();
    let mut caret = None;
    if call {
        text.push('(');
        let needs = args.iter().any(|a| a.starts_with("function"));
        for (i, a) in args.iter().enumerate() {
            let first = i == 0;
            // Only the first is begun: what comes after it is suggested in its turn.
            if !first && !needs || needs && spare(a) && !a.starts_with('{') {
                break;
            }
            if !first {
                text += ", ";
            }
            if let Some(head) = a.strip_suffix(" … end") {
                text += head;
                text += "\n  ";
                caret.get_or_insert(text.len());
                text += "\nend";
            } else if a.starts_with('{') {
                text += &a.replace("beats", "4");
            } else if first {
                let quotes = matches!(*a, "name" | "track" | "sound" | "kind" | "control" | "steps" | "note");
                text.extend(quotes.then_some('"'));
                caret = Some(text.len());
                text.extend(quotes.then_some('"'));
            }
        }
        text.push(')');
    }
    let caret = caret.unwrap_or(text.len());
    let sort = if call { Sort::Function } else { Sort::Value };
    Suggestion { sort, name: e.name().into(), what: e.what.into(), entry: Some(e), text, caret }
}

/// What a line, or a value, could begin with.
fn anything(r: &Reader, word: &str) -> Vec<Suggestion> {
    let yours = r.order.iter().rev().map(|n| {
        let what = match &r.names[n] {
            Is::Track(Some(t)) | Is::Text(t) if *n == "here" || matches!(r.names[n], Is::Track(_)) => {
                format!("The track {t}, in this script.")
            }
            Is::Track(None) => "A track, in this script.".into(),
            Is::Patch => "A sound, in this script.".into(),
            Is::Effect(_) => "An effect, in this script.".into(),
            Is::Clip => "A clip, in this script.".into(),
            Is::Motion(_) => "Some motion, in this script.".into(),
            Is::Cursor => "Where the loop has got to.".into(),
            _ => "A name in this script.".into(),
        };
        plain(Sort::Yours, *n, what)
    });
    let ways = WAYS.iter().map(|(name, text, what)| {
        let caret = text.find('‸').unwrap_or(text.len());
        Suggestion { caret, text: text.replace('‸', ""), ..plain(Sort::Word, *name, *what) }
    });
    let modules = reference_modules().map(|(m, what)| {
        let text = format!("{m}.");
        Suggestion { caret: text.len(), text, ..plain(Sort::Value, m, what) }
    });
    let in_loop = r.names.values().any(|is| *is == Is::Cursor) || r.known.here().is_some();
    let whole = entries().filter(|e| {
        let n = e.name();
        // Those of a track or a patch need one to be of.
        !["track", "effect", "clip", "motion", "p:"].iter().any(|of| n.starts_with(of))
            && (in_loop || !n.starts_with("t:") && !n.starts_with("t."))
    });
    // Lua's own aren't what's most often meant by a letter.
    let whole = whole.filter(|e| word.len() != 1 || !LUA.contains(e)).map(|e| written(e, e.name()));
    // One of the language's words on its own, once it's plain that's what it is.
    let words = code::WORDS.iter().filter(|w| word.len() > 1 && !matches!(**w, "goto" | "if" | "for" | "while"));
    let words = words.map(|w| plain(Sort::Word, *w, ""));
    let mut seen = std::collections::HashSet::new();
    let all = yours.chain(modules).chain(whole).chain(ways).chain(words);
    all.filter(|s| seen.insert(s.name.clone())).collect()
}

fn reference_modules() -> impl Iterator<Item = (&'static str, &'static str)> {
    [
        ("seq", "Loops, and how fast the song goes."),
        ("host", "Prismo itself: your tracks, and playing the song."),
        ("patch", "Sounds, to make and to change."),
        ("pattern", "Rows of notes, to turn round and to spread out."),
        ("midi", "What a controller's knobs and keys do."),
        ("math", "Sums that are more than + and -."),
    ]
    .into_iter()
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

// ---- which of them fit -----------------------------------------------------------------------

/// Those that a word could be the start of, the likeliest first.
fn fitting(all: Vec<Suggestion>, word: &str) -> Vec<Suggestion> {
    let word = word.to_lowercase();
    let mut found: Vec<(u32, Suggestion)> = all.into_iter().filter_map(|s| Some((fits(&s.name, &word)?, s))).collect();
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1).collect()
}

/// How well a name goes with what's been written: less is better.
fn fits(name: &str, word: &str) -> Option<u32> {
    let name = name.to_lowercase();
    if name == word {
        return Some(0);
    }
    if name.starts_with(word) {
        return Some(1);
    }
    // The start of a word in it: "cut" for f1_cutoff, "play" for t:play.
    let inside = name.match_indices(word).any(|(i, _)| !name[..i].ends_with(char::is_alphanumeric));
    match word.chars().count() {
        n if n > 1 && inside => Some(2),
        n if n > 2 && name.contains(word) => Some(3),
        _ => None,
    }
}

/// What's found, unless there's nothing in it that isn't written already.
fn offered(from: usize, to: usize, track: Option<String>, all: Vec<Suggestion>, there: &str) -> Option<Suggestions> {
    let done =
        !there.is_empty() && all.iter().any(|s| s.text == there || code::WORDS.contains(&there) && s.name == there);
    (!all.is_empty() && !done).then_some(Suggestions { from, to, track, all })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Song;

    impl Known for Song {
        fn tracks(&self) -> Vec<Named> {
            vec![Named::new("Drums", "Kit"), Named::new("Bass", "Prism · Reese"), Named::new("Say \"hi\"", "")]
        }
        fn sounds(&self) -> Vec<Named> {
            vec![Named::new("Prism · Reese", ""), Named::new("Prism · Pluck", ""), Named::new("Kit", "")]
        }
        fn patches(&self) -> Vec<Named> {
            vec![Named::new("Reese", ""), Named::new("Pluck", "")]
        }
        fn effects(&self) -> Vec<Named> {
            vec![Named::new("reverb", "Reverb"), Named::new("limiter", "Limiter")]
        }
        fn commands(&self) -> Vec<Named> {
            vec![Named::new("Undo", ""), Named::new("Redo", "")]
        }
        fn loops(&self) -> Vec<String> {
            vec!["hats".into()]
        }
        fn controls(&self, track: Option<&str>) -> Vec<Named> {
            match track {
                Some("Drums") => vec![Named::new("kick_tune", "")],
                _ => ["a_level", "f1_cutoff", "f1_type", "lfo3_rate"].map(|n| Named::new(n, "")).to_vec(),
            }
        }
        fn choices(&self, control: &str) -> Vec<String> {
            if control == "f1_type" { vec!["LADDER".into(), "SVF".into()] } else { vec![] }
        }
        fn knobs(&self, kind: Option<&str>) -> Vec<Named> {
            if kind == Some("reverb") { vec![Named::new("decay", ""), Named::new("mode", "")] } else { vec![] }
        }
        fn knob_choices(&self, _: Option<&str>, knob: &str) -> Vec<String> {
            if knob == "mode" { vec!["Plate".into(), "Room".into()] } else { vec![] }
        }
        fn clips(&self, _: Option<&str>) -> Vec<Named> {
            vec![Named::new("Verse", "")]
        }
        fn drums(&self, track: Option<&str>) -> Vec<Named> {
            if track == Some("Drums") { vec![Named::new("c1", "Kick"), Named::new("d1", "Snare")] } else { vec![] }
        }
        fn here(&self) -> Option<String> {
            None
        }
    }

    /// With | for the caret.
    fn at(code: &str, asked: bool) -> Option<Suggestions> {
        let i = code.find('|').unwrap();
        let before = &code[..i];
        let line = before.matches('\n').count();
        let column = i - before.rfind('\n').map_or(0, |n| n + 1);
        suggest(&code.replacen('|', "", 1), line, column, &Song, asked)
    }
    fn names(code: &str) -> Vec<String> {
        at(code, false).map_or(vec![], |s| s.all.into_iter().map(|s| s.name).collect())
    }
    /// What's there once one of them's been taken.
    fn taken(code: &str, name: &str) -> String {
        let s = at(code, false).unwrap_or_else(|| panic!("nothing for {code}"));
        let one = s.all.iter().find(|x| x.name == name).unwrap_or_else(|| panic!("{name} isn't in {:?}", s.all));
        let i = code.find('|').unwrap();
        let start = code[..i].rfind('\n').map_or(0, |n| n + 1);
        let whole = code.replacen('|', "", 1);
        let (a, b) = one.text.split_at(one.caret);
        format!("{}{a}|{b}{}", &whole[..start + s.from], &whole[start + s.to..])
    }

    #[test]
    fn functions_as_theyre_begun() {
        assert_eq!(names("se|")[0], "seq");
        assert_eq!(names("seq.|"), ["seq.loop", "seq.stop", "seq.loops", "seq.tempo", "seq.swing"]);
        assert_eq!(names("seq.te|"), ["seq.tempo"]);
        assert_eq!(names("tem|"), ["seq.tempo", "host.tempo", "host.tempos"]);
        assert_eq!(taken("seq.te|", "seq.tempo"), "seq.tempo(|)");
        assert_eq!(taken("seq.te|(120)", "seq.tempo"), "seq.tempo|(120)");
        assert_eq!(taken("seq.lo|", "seq.loop"), "seq.loop(\"|\", {every = 4}, function(t)\n  \nend)");
        assert_eq!(taken("midi.cc|", "midi.cc"), "midi.cc(|, function(v)\n  \nend)");
        assert_eq!(taken("host.pl|", "host.play"), "host.play()|");
        let s = at("seq.te|", false).unwrap();
        assert!(s.all[0].entry.is_some_and(|e| e.example.contains("118")));
    }

    #[test]
    fn what_something_is() {
        let has = |code: &str, name: &str| names(code).iter().any(|n| n == name);
        let turn = "seq.loop(\"a\", {every = 1}, function(x)\n  x";
        assert!(has(&format!("{turn}:pl|"), "t:play") && has(&format!("{turn}:play(\"Bass\", 3):wa|"), "t:wait"));
        // The other sign's put right.
        assert_eq!(taken("t.pla|", "t:play"), "t:play(\"|\")");
        assert_eq!(names("host.track(\"Bass\").vo|"), ["track.volume"]);
        assert_eq!(names("local b = host.add(\"Bass\", \"Kit\")\nb.vol|"), ["track.volume"]);
        assert_eq!(names("local q = patch.load(\"Reese\"):copy()\nq.f1.|"), ["cutoff", "type"]);
        assert_eq!(names("local q = patch.new()\nq.lfo[3].|"), ["rate"]);
        assert_eq!(names("local q = patch.new()\nq.cut|"), ["f1_cutoff"]);
        assert_eq!(taken("local q = patch.new()\nq.cut|", "f1_cutoff"), "local q = patch.new()\nq.f1_cutoff|");
        // Nothing's known of it, so nothing's said.
        assert!(names("local z = 3\nz.|").is_empty() && names("host.stop().|").is_empty());
    }

    #[test]
    fn effects_and_clips() {
        let fx = "local r = host.track(\"Bass\"):device(\"reverb\")\n";
        assert_eq!(names(&format!("{fx}r.dec|")), ["decay"]);
        assert_eq!(names(&format!("{fx}r.mode = \"|")), ["Plate", "Room"]);
        assert_eq!(names(&format!("{fx}r.listens_to = \"ba|")), ["Bass"]);
        assert_eq!(names("host.track(\"Bass\"):devices(\"reverb\")[1].dec|"), ["decay"]);
        assert_eq!(names("for i, x in ipairs(host.track(\"Bass\"):devices(\"reverb\")) do x.dec|"), ["decay"]);
        assert_eq!(names("for i, c in ipairs(host.track(\"Bass\"):clips()) do c.no|"), ["clip.notes"]);
        assert_eq!(names("host.track(\"Bass\"):find(\"Verse\"):rem|"), ["clip:remove"]);
    }

    #[test]
    fn what_moves_and_where_it_goes() {
        let bass = "local b = host.track(\"Bass\")\n";
        assert_eq!(names(&format!("{bass}b:automate(\"cut|")), ["f1_cutoff"]);
        assert_eq!(names(&format!("{bass}b:automate(\"vol|")), ["volume"]);
        assert_eq!(names(&format!("{bass}b:device(\"reverb\"):automate(\"de|")), ["decay"]);
        assert_eq!(names(&format!("{bass}b:send(\"dr|")), ["Drums"]);
        assert_eq!(names(&format!("{bass}b.group = \"dr|")), ["Drums"]);
        assert_eq!(names(&format!("{bass}b:motion(\"en|")), ["envelope"]);
        assert_eq!(names(&format!("{bass}local m = b:motion(\"lfo\")\nm.be|")), ["motion.beats"]);
        assert_eq!(names(&format!("{bass}local m = b:motion(\"lfo\")\nm.wave = \"sq|")), ["square"]);
        assert_eq!(names("host.tuning(\"ju|"), ["just"]);
        // It goes by the track it's on, and so does what comes after.
        assert_eq!(names("host.track(\"Drums\"):motion(\"lfo\"):move(\"ki|"), ["kick_tune"]);
        assert_eq!(names("for i, m in ipairs(host.track(\"Drums\"):motions()) do m:move(\"ki|"), ["kick_tune"]);
        assert_eq!(names("host.track(\"Drums\"):send(\"Bass\", 1):automate(\"ki|"), ["kick_tune"]);
    }

    #[test]
    fn names_from_the_song() {
        assert_eq!(names("host.track(\"ba|"), ["Bass"]);
        assert_eq!(taken("t:play(\"|\")", "Bass"), "t:play(\"Bass\", |)");
        assert_eq!(taken("t:play(\"b|", "Bass"), "t:play(\"Bass\", |");
        assert_eq!(taken("t:play(\"b|\", \"c3\")", "Bass"), "t:play(\"Bass\"|, \"c3\")");
        // The next quote is another's, not the end of this.
        assert_eq!(taken("t:play(\"b|, \"c3\")", "Bass"), "t:play(\"Bass\"|, \"c3\")");
        assert_eq!(taken("t:play(\"sa|", "Say \"hi\""), "t:play(\"Say \\\"hi\\\"\", |");
        assert_eq!(names("host.track(\"Bass\").instrument = \"pl|"), ["Prism · Pluck"]);
        assert_eq!(names("host.add(\"New\", \"ree|"), ["Prism · Reese"]);
        assert_eq!(names("patch.load(\"|"), ["Reese", "Pluck"]);
        assert_eq!(names("host.track(\"Bass\"):device(\"rev|"), ["reverb"]);
        assert_eq!(names("host.track(\"Bass\"):find(\"ve|"), ["Verse"]);
        assert_eq!(names("seq.stop(\"|"), ["hats"]);
        assert_eq!(names("local p = patch.new()\np.f1_type = \"|"), ["LADDER", "SVF"]);
        assert_eq!(names("local p = patch.new()\np.f1.type = \"la|"), ["LADDER"]);
        // A name of its writer's own.
        assert!(names("seq.loop(\"|").is_empty() && names("host.add(\"|").is_empty());
        assert!(names("print(\"ba|").is_empty() && names("local x = \"ba|").is_empty());
    }

    #[test]
    fn notes_and_controls_go_by_the_track() {
        assert_eq!(names("t:play(\"Drums\", |"), ["c1", "d1"]);
        assert_eq!(names("local d = host.track(\"Drums\")\nt:play(d, \"|"), ["c1", "d1"]);
        assert_eq!(names("t:play(\"Bass\", |")[..2], ["c3", "c#3"]);
        assert_eq!(at("t:play(\"Bass\", \"|", false).unwrap().track.as_deref(), Some("Bass"));
        assert_eq!(names("t:play(\"Bass\", {\"a2\", \"e|")[0], "e3");
        assert_eq!(taken("t:steps(\"Drums\", \"c1 ~ [d|\")", "d1"), "t:steps(\"Drums\", \"c1 ~ [d1|\")");
        assert_eq!(taken("t:steps(\"Drums\", |)", "c1"), "t:steps(\"Drums\", \"c1|\")");
        assert_eq!(names("t:set(\"Drums\", \"|"), ["kick_tune"]);
        assert_eq!(names("host.track(\"Bass\"):set(\"cut|"), ["f1_cutoff"]);
        assert_eq!(taken("t:set(\"Bass\", |)", "f1_cutoff"), "t:set(\"Bass\", \"f1_cutoff\", |)");
        assert_eq!(names("host.track(\"Drums\"):clip(0, 4, \"c1 |"), ["c1", "d1"]);
    }

    #[test]
    fn options() {
        assert_eq!(names("t:play(\"Bass\", \"c3\", {|"), ["len", "vel", "at"]);
        assert_eq!(names("t:play(\"Bass\", \"c3\", {len = 1, |"), ["vel", "at"]);
        assert_eq!(names("seq.loop(\"a\", {ev|"), ["every"]);
        assert_eq!(taken("t:play(\"Bass\", \"c3\", |)", "{vel = …}"), "t:play(\"Bass\", \"c3\", {vel = |})");
        assert_eq!(taken("t:play(\"Bass\", {\"c3\"}, {v|})", "vel"), "t:play(\"Bass\", {\"c3\"}, {vel = |})");
        // A chord isn't options.
        assert!(!names("t:play(\"Bass\", {l|").contains(&"len".to_string()));
    }

    #[test]
    fn it_keeps_out_of_the_way() {
        for code in [
            "|",
            "  |",
            "end|",
            "x = 12|",
            "-- se|",
            "--[[ se|",
            "local s|",
            "function s|",
            "for i|",
            "x = [[ se|",
            "t|",
            "if x then|",
            "t:play(\"Bass\", \"c3\"|)",
            "seq.tempo(|",
            "host.track(\"Bass\"|)",
            "\"Bass\" |",
            "seq.tempo|(120)",
            "local bass = 1\nbass|",
            "t:play(\"Bass|\", \"c3\")",
            "",
        ] {
            let code = if code.is_empty() { "seq.loop(\"a\", {}, function(t)\n  |\nend)" } else { code };
            assert_eq!(names(code), Vec::<String>::new(), "{code}");
        }
        // Asked for, it's everything.
        assert!(at("|", true).unwrap().all.len() > 20);
    }

    #[test]
    fn what_the_script_has_named() {
        let code = "local bassline = {}\nfunction basic(one, two) end\nfor bat in x do\nprint(bas|";
        assert_eq!(names(code)[..2], ["basic", "bassline"]);
        assert_eq!(names("local bass = host.track(\"Bass\")\nt:play(ba|")[0], "bass");
        // What's in a function that's over isn't in the call after it.
        assert_eq!(names("seq.loop(\"a\", {}, function(t) if a then b() end end)\nseq.te|"), ["seq.tempo"]);
    }

    /// All that's suggested is there, whatever Wish comes to leave out of Lua.
    #[test]
    fn theres_nothing_that_isnt_there() {
        let mut w = crate::Runtime::new();
        for e in entries() {
            let there = match e.name().split_once(['.', ':']) {
                Some(("t" | "track" | "effect" | "clip" | "motion" | "p", _)) => continue,
                Some((m, _)) => format!("assert({m} and {})", e.name()),
                None => format!("assert({})", e.name()),
            };
            w.run(&there, "script").unwrap_or_else(|t| panic!("{}: {t}", e.name()));
        }
        for e in LUA {
            w.run(e.example, "script").unwrap_or_else(|t| panic!("{}: {t}", e.name()));
        }
        for (name, text, _) in WAYS {
            let code = if name.starts_with("function") { text.replace('‸', "f") } else { text.replace('‸', "x") };
            let code = if name.starts_with("local") { code + "1" } else { code };
            w.check(&code, "script").unwrap_or_else(|t| panic!("{name}: {t}"));
        }
    }

    /// Wherever the caret is in some real code, and however much of that's been written.
    #[test]
    fn every_place_in_a_song() {
        let song = include_str!("../examples/night-drive.wish");
        let mut lines = 0;
        for (n, line) in song.lines().enumerate().step_by(3) {
            let so_far: String = song.lines().take(n + 1).collect::<Vec<_>>().join("\n");
            for (i, _) in line.char_indices() {
                if let Some(s) = suggest(&so_far, n, i, &Song, i % 2 == 0) {
                    assert!(s.from <= i && i <= s.to && s.all.iter().all(|s| s.text.is_char_boundary(s.caret)));
                }
            }
            lines += 1;
        }
        assert!(lines > 10);
    }
}
