// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What went wrong in a script, for the person who wrote it: the line, what's the matter there,
//! and what to try. Wish's own functions make these themselves; what Lua says is put in the
//! same words here.

use std::fmt;

use mlua::{Error, Lua};

use crate::reference;

/// Something wrong with a script.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Trouble {
    /// The line it's on, from 1. A line typed on its own has none.
    pub line: Option<usize>,
    /// The loop it was in.
    pub within: Option<String>,
    pub what: String,
    /// What to try.
    pub hint: Option<String>,
    /// It was stopped for going on too long.
    pub endless: bool,
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match (self.line, &self.within) {
            (Some(n), Some(l)) => write!(f, "Line {n}, in the loop {l:?}: ")?,
            (Some(n), None) => write!(f, "Line {n}: ")?,
            (None, Some(l)) => write!(f, "In the loop {l:?}: ")?,
            (None, None) => {}
        }
        write!(f, "{}.", self.what)?;
        self.hint.iter().try_for_each(|h| write!(f, " {h}"))
    }
}

impl std::error::Error for Trouble {}

/// The chunk Wish's own functions are in. A script's writer hasn't seen it, so no line of it's given.
pub(crate) const OURS: &str = "prelude";
/// The chunks that are a line on their own, where a line number says nothing.
const ONE_LINE: [&str; 2] = ["repl", "shape"];

impl Trouble {
    pub(crate) fn new(what: impl Into<String>, hint: Option<String>) -> Trouble {
        Trouble { what: what.into(), hint, ..Trouble::default() }
    }

    /// From an error, and the script it's in if that's to hand.
    pub(crate) fn from_lua(e: &Error, source: &str) -> Trouble {
        let ours =
            e.chain().find_map(|e| e.downcast_ref::<Trouble>().or_else(|| e.downcast_ref::<Error>()?.downcast_ref()));
        let mut t = match (ours, e) {
            (Some(t), _) => t.clone(),
            (None, Error::SyntaxError { message, .. }) => {
                let (line, said) = place(message);
                let mut t = syntax(said, line, source);
                t.line = t.line.filter(|_| !one_line(message));
                return t;
            }
            (None, Error::MemoryError(_)) => no_room(),
            _ => Trouble::from_words(&e.to_string()),
        };
        if t.line.is_none() {
            t.line = traced(&e.to_string());
        }
        t
    }

    /// From what Lua says as it stops: "song:3: attempt to call a nil value (global 'tempo')".
    pub(crate) fn from_words(said: &str) -> Trouble {
        let first = said.lines().next().unwrap_or("").trim();
        let first = first.strip_prefix("runtime error: ").unwrap_or(first);
        let (line, what) = place(first);
        let mut t = running(what);
        t.line = line.filter(|_| !one_line(first) && !first.starts_with(OURS));
        t
    }

    /// The line of the script that's running now, if it isn't known from the error.
    pub(crate) fn placed(mut self, lua: &Lua) -> Trouble {
        if self.line.is_none() {
            self.line = line_now(lua);
        }
        self
    }
}

/// Which line of the script is running, whatever of Wish's own it has called.
pub(crate) fn line_now(lua: &Lua) -> Option<usize> {
    for level in 0..64 {
        let (name, line) = lua.inspect_stack(level, |d| {
            (d.source().short_src.map(|s| s.into_owned()).unwrap_or_default(), d.current_line())
        })?;
        if let Some(line) = line.filter(|_| name != OURS && !name.starts_with('[')) {
            return (!ONE_LINE.contains(&name.as_str())).then_some(line);
        }
    }
    None
}

/// "song:3: what" as the line and what.
fn place(said: &str) -> (Option<usize>, &str) {
    let mut parts = said.splitn(3, ':');
    let (_, line, what) = (parts.next(), parts.next(), parts.next());
    match (line.and_then(|l| l.parse().ok()), what) {
        (Some(line), Some(what)) => (Some(line), what.trim_start()),
        _ => (None, said),
    }
}

fn one_line(said: &str) -> bool {
    ONE_LINE.iter().any(|c| said.strip_prefix(c).is_some_and(|r| r.starts_with(':')))
}

/// The first line of the script in a traceback.
fn traced(said: &str) -> Option<usize> {
    let trace = said.split_once("stack traceback:")?.1;
    let at =
        trace.lines().map(str::trim).find(|l| !l.starts_with('[') && !l.starts_with(OURS) && place(l).0.is_some())?;
    place(at).0.filter(|_| !one_line(at))
}

pub(crate) fn no_room() -> Trouble {
    let hint = "Is something being added to a list, or to some text, over and over?";
    Trouble { endless: true, ..Trouble::new("This uses more memory than a script may have", Some(hint.into())) }
}

fn between<'a>(s: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let rest = &s[s.find(from)? + from.len()..];
    Some(&rest[..rest.find(to)?])
}

// ---- as it's read ----------------------------------------------------------------------------

/// What Lua says of code it can't read.
fn syntax(said: &str, line: Option<usize>, source: &str) -> Trouble {
    let text = line.and_then(|n| source.lines().nth(n - 1)).unwrap_or(source);
    let near = said.rsplit_once(" near ").map_or("", |(_, n)| n.trim());
    let near = near.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')).unwrap_or(near);
    let at_end = near == "<eof>";
    let here =
        |what: String, hint: &str| Trouble { line, ..Trouble::new(what, (!hint.is_empty()).then(|| hint.into())) };

    // What's written another way in other languages.
    if near.starts_with("<\\") || text.contains(['“', '”', '‘', '’']) && !near.starts_with('"') {
        if text.contains(['“', '”', '‘', '’']) {
            return here("These quotes are the curly kind".into(), "Use straight ones: \"Bass\"");
        }
        return here("There's a character here that code can't have".into(), "Is it left over from being pasted?");
    }
    if near.starts_with("//") || near == "#" && text.trim_start().starts_with('#') {
        return here(format!("{near} doesn't start a comment"), "In Wish it's two dashes: -- like this");
    }
    match near {
        "!" if text.contains("!=") => return here("!= isn't how Wish says \"is not\"".into(), "Write ~= instead"),
        "!" => return here("! isn't how Wish says \"not\"".into(), "Write the word: not"),
        "&" if text.contains("&&") => return here("&& isn't how Wish says \"and\"".into(), "Write the word: and"),
        "|" if text.contains("||") => return here("|| isn't how Wish says \"or\"".into(), "Write the word: or"),
        "+" | "-" | "*" | "/" if text.contains(&format!("{near}=")) => {
            let name = text.split(&format!("{near}=")).next().unwrap_or("").trim();
            return here(format!("{near}= isn't in Wish"), &format!("Write it out: {name} = {name} {near} …"));
        }
        "+" if text.contains("++") => {
            let name = text.split("++").next().unwrap_or("").trim();
            return here("++ isn't in Wish".into(), &format!("Write it out: {name} = {name} + 1"));
        }
        "=" if said.starts_with("'then' expected") || said.starts_with("'do' expected") => {
            return here(
                "One = puts something in a name. It doesn't compare".into(),
                "To ask if two things are the same, write ==",
            );
        }
        ")" if said.starts_with("unexpected symbol") => {
            return here(
                "This ) comes too soon".into(),
                "Is there an end missing before it? If not, it's one too many",
            );
        }
        _ => {}
    }
    if said.starts_with("<name> expected") && text.contains('{') && text.contains(':')
        || near == ":" && text.contains('{')
    {
        return here("Options are written with =, not :".into(), "For example: {every = 4}");
    }

    // Something begun and not finished.
    if let Some(open) = between(said, "(to close '", "'") {
        let from = between(said, "' at line ", ")").and_then(|n| n.parse().ok()).or(line);
        let on = |what: String, hint: String| Trouble { line: from, ..Trouble::new(what, Some(hint)) };
        let but = if at_end { String::new() } else { format!(" before the {near} on line {}", line.unwrap_or(0)) };
        return match open {
            "(" | "{" | "[" => {
                let close = [("(", ")"), ("{", "}"), ("[", "]")].iter().find(|p| p.0 == open).map_or("", |p| p.1);
                let hint = if at_end || !starts_something(near) {
                    format!("Put a {close} where it finishes")
                } else {
                    format!("Is there a comma missing before {near}? If not, put a {close} where it finishes")
                };
                on(format!("This {open} is never closed{but}"), hint)
            }
            _ if source.contains("else if") => on(
                format!("The {open} that starts here has no end{but}"),
                "Is it the else if? That's one word: elseif".into(),
            ),
            _ => {
                on(format!("The {open} that starts here has no end{but}"), "Put the word end where it finishes".into())
            }
        };
    }
    if said.starts_with("unfinished string") || said.starts_with("unfinished long string") {
        return here("This text has no closing quote".into(), "Put a \" where it finishes");
    }
    if let Some(missing) = said.strip_prefix('\'').and_then(|s| s.split_once("' expected")).map(|x| x.0) {
        return match missing {
            "<eof>" => here(
                format!("There's one {near} too many"),
                "Take it out, or see if something above it should have started",
            ),
            "then" => here("This if has no then".into(), "It goes like this: if … then … end"),
            "do" => here("This has no do".into(), "It goes like this: for … do … end, or while … do … end"),
            "end" => here("There's an end missing".into(), "Each function, if, for and while needs one"),
            ")" | "}" if starts_something(near) => {
                here(format!("{near} isn't expected here"), "Is there a comma missing before it?")
            }
            "=" => here("This line doesn't do anything yet".into(), "To put something in a name, write name = …"),
            _ if at_end => here(format!("There's a {missing} missing"), ""),
            _ => here(format!("There's a {missing} missing before {near}"), ""),
        };
    }
    if said.starts_with("malformed number") {
        return here(format!("{near} isn't a number"), "A note's name goes in quotes: \"c3\"");
    }
    if at_end && said.starts_with("syntax error") {
        return here("This doesn't do anything yet".into(), "To put something in a name, write name = …");
    }
    if at_end {
        return here("This stops before it's finished".into(), "Something should come after it");
    }
    if let Some(name) = between(said, "assign to const variable '", "'") {
        return here(format!("{name} is <const>, so it can't be changed"), "");
    }
    if ["end", "else", "elseif", "until"].contains(&near) {
        return here(
            format!("This {near} comes too soon"),
            "Either it's one too many, or what's before it isn't finished",
        );
    }
    if said.starts_with("syntax error") || said.starts_with("unexpected symbol") || said.starts_with("<name> expected")
    {
        return here(
            format!("{near} isn't expected here"),
            "Look just before it: a comma, a quote or a bracket may be missing",
        );
    }
    here(capital(said), "")
}

/// Whether a token begins something new, rather than going on with what's before it.
fn starts_something(near: &str) -> bool {
    const WORDS: [&str; 10] = ["end", "then", "do", "else", "elseif", "and", "or", "in", "until", "local"];
    near.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '"' | '\'' | '{' | '_')) && !WORDS.contains(&near)
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

// ---- as it runs ------------------------------------------------------------------------------

/// What Lua says of code that stopped.
fn running(said: &str) -> Trouble {
    let t = |what: String, hint: Option<String>| Trouble::new(what, hint);
    // (global 'tempo'): what it was, and what it's called.
    let named = said.rsplit_once(" (").and_then(|(_, r)| r.strip_suffix("')")).and_then(|r| r.split_once(" '"));
    let named = named.filter(|(_, name)| *name != "?");
    if matches!(named, Some(("global", "t"))) && said.contains("a nil value") {
        let hint = "It goes between function(t) and its end, in a seq.loop";
        return t("t is only there inside a loop".into(), Some(hint.into()));
    }
    let empty = |name: &str| {
        let hint = match named {
            Some(("global", _)) => meant(name).unwrap_or_else(|| "Is it spelt as it was where it was set?".into()),
            _ => "Nothing's been put in it by this point".into(),
        };
        (format!("{name} is empty here (nil)"), Some(hint))
    };
    if let Some(kind) = between(said, "attempt to call a ", " value") {
        return match (kind, named) {
            ("nil", Some((how, name))) => {
                let (what, hint) = match how {
                    "method" | "field" => {
                        (format!("There's nothing called {name} in that"), "Is it spelt as it is where it's made?")
                    }
                    _ => (
                        format!("There's nothing called {name}"),
                        "If you wrote it yourself, it has to come before it's used",
                    ),
                };
                t(what, meant(name).or(Some(hint.into())))
            }
            (_, Some((_, name))) => t(format!("{name} is {}, so it can't be called with ()", a(kind)), None),
            _ => t(
                format!("This is {}, so it can't be called with ()", a(kind)),
                Some("Is there a comma missing before the (?".into()),
            ),
        };
    }
    if let Some(kind) = between(said, "attempt to index a ", " value") {
        return match (kind, named) {
            ("nil", Some((_, name))) => {
                let (what, hint) = empty(name);
                t(format!("{what}, so there's nothing to find in it"), hint)
            }
            (_, Some((_, name))) => t(format!("{name} is {}, so there's nothing to find in it", a(kind)), None),
            _ => t(
                format!(
                    "This is {}, so there's nothing to find in it",
                    if kind == "nil" { "empty (nil)" } else { a(kind) }
                ),
                None,
            ),
        };
    }
    let sum = between(said, "attempt to perform arithmetic on a ", " value").map(|k| (k, "used in a sum"));
    let join = between(said, "attempt to concatenate a ", " value").map(|k| (k, "joined to text"));
    if let Some((kind, use_)) = sum.or(join) {
        return match (kind, named) {
            ("nil", Some((_, name))) => {
                let (what, hint) = empty(name);
                t(format!("{what}, so it can't be {use_}"), hint)
            }
            ("nil", None) => t(format!("Something here is empty (nil), so it can't be {use_}"), None),
            (_, Some((_, name))) => t(format!("{name} is {}, so it can't be {use_}", a(kind)), None),
            _ => t(format!("Something here is {}, so it can't be {use_}", a(kind)), None),
        };
    }
    if let Some(r) = said.strip_prefix("attempt to compare ") {
        let (what, hint) = match r.strip_prefix("two ").and_then(|r| r.strip_suffix(" values")) {
            Some(k) => (format!("Two of these can't be compared: {k}s"), None),
            None => {
                let (x, y) = r.split_once(" with ").unwrap_or((r, "something else"));
                let hint = (x == "nil" || y == "nil")
                    .then(|| "The one that's nil is empty: nothing's been put in it by this point".into());
                (format!("{} can't be compared with {}", capital(a(x)), a(y)), hint)
            }
        };
        return t(what, hint);
    }
    // bad argument #1 to 'ipairs' (table expected, got nil)
    if let Some(r) = said.strip_prefix("bad argument #") {
        let name = between(r, "to '", "'").unwrap_or("This");
        let nth = r.split(' ').next().unwrap_or("");
        let which = match nth {
            "1" => "first".to_string(),
            "2" => "second".into(),
            "3" => "third".into(),
            n => format!("number {n}"),
        };
        if let Some((want, got)) = between(r, "(", ")").and_then(|x| x.split_once(" expected, got ")) {
            let got = if got == "no value" { "there's nothing there" } else { &format!("this is {}", a(got)) };
            return t(format!("{name} needs {} as its {which} thing in the brackets, and {got}", a(want)), None);
        }
        let why = between(r, "(", ")").unwrap_or("it isn't one that works");
        return t(format!("{name} can't use the {which} thing in the brackets: {why}"), None);
    }
    if said.contains("stack overflow") {
        return t("A function here keeps calling itself".into(), Some("It needs a way to stop".into()));
    }
    if said.contains("not enough memory") {
        return no_room();
    }
    if ["'n%%0'", "'n%0'", "'n//0'", "divide by zero"].iter().any(|z| said.contains(z)) {
        return t("This divides by 0".into(), None);
    }
    if said.contains("'for' ") && said.contains("number") {
        let what = ["limit", "step"].into_iter().find(|w| said.contains(w)).unwrap_or("first number");
        return t(
            format!("The {what} of this for isn't a number"),
            Some("It goes like this: for i = 1, 4 do … end".into()),
        );
    }
    t(said.trim_end_matches('.').to_string(), None)
}

/// A kind of thing, as it's talked about.
fn a(kind: &str) -> &str {
    match kind {
        "nil" => "nothing (nil)",
        "table" => "a list or table",
        "string" => "text",
        "number" => "a number",
        "function" => "a function",
        "boolean" => "true or false",
        "userdata" => "something of Prismo's",
        k => k,
    }
}

// ---- what was meant --------------------------------------------------------------------------

/// What of Wish's a name was meant to be: where it is, if it's written without that, or the
/// nearest to it.
fn meant(name: &str) -> Option<String> {
    // Lua's own that are used most.
    const LUA: [&str; 31] = [
        "seq",
        "host",
        "patch",
        "pattern",
        "midi",
        "ipairs",
        "pairs",
        "math",
        "string",
        "table",
        "tostring",
        "tonumber",
        "type",
        "math.floor",
        "math.ceil",
        "math.sin",
        "math.cos",
        "math.pi",
        "math.abs",
        "math.min",
        "math.max",
        "math.random",
        "math.sqrt",
        "math.huge",
        "table.insert",
        "table.remove",
        "table.concat",
        "table.sort",
        "string.format",
        "string.rep",
        "string.sub",
    ];
    // (The rest of the reference is ways of writing, such as if and for.)
    let wish =
        reference::names().filter(|n| n.contains(['.', ':']) && !n.contains("..") || matches!(*n, "key" | "print"));
    let all: Vec<&str> = wish.chain(LUA).collect();
    let ends: Vec<&str> = all.iter().map(|n| n.rsplit(['.', ':']).next().unwrap_or("")).collect();
    let i = ends.iter().position(|e| e.eq_ignore_ascii_case(name)).or_else(|| {
        let word = near(name, ends.iter().copied())?;
        ends.iter().position(|e| *e == word)
    })?;
    Some(format!("Did you mean {}?", all[i]))
}

/// The nearest of some names to one that isn't among them, if any's near enough to have been meant.
pub(crate) fn near<'a>(word: &str, names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let plain = |s: &str| s.to_lowercase().replace(['.', ' ', '-'], "_");
    let word = plain(word);
    let long = word.chars().count();
    let score = |name: &str| {
        let name = plain(name);
        let d = apart(&word, &name);
        if d <= (long / 3).max(1) && d < long {
            return Some(d);
        }
        // "cutoff" for f1_cutoff, or "tri" for TRIANGLE.
        let part = long >= 3 && (name.starts_with(&word) || name.ends_with(&word));
        part.then(|| 100 + name.chars().count())
    };
    names.filter_map(|n| Some((score(n)?, n))).min_by_key(|x| x.0).map(|x| x.1)
}

/// How many letters must be added, dropped, changed or swapped to make one word the other.
fn apart(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows: Vec<Vec<usize>> = vec![(0..=b.len()).collect()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let same = usize::from(a[i - 1] != b[j - 1]);
            let mut d = (rows[i - 1][j] + 1).min(row[j - 1] + 1).min(rows[i - 1][j - 1] + same);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(rows[i - 2][j - 2] + 1);
            }
            row.push(d);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

/// "Drums, Bass and Pad", or the first few of a long list.
pub(crate) fn listed(names: &[String]) -> String {
    const FEW: usize = 8;
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [some @ .., last] if names.len() <= FEW => format!("{} and {last}", some.join(", ")),
        _ => format!("{} and {} more", names[..FEW].join(", "), names.len() - FEW),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_name() {
        let n = |w, l: &[&'static str]| near(w, l.iter().copied());
        assert_eq!(n("bas", &["Drums", "Bass", "Pad"]), Some("Bass"));
        assert_eq!(n("BASS", &["Drums", "Bass"]), Some("Bass"));
        assert_eq!(n("f1.cutof", &["f1_type", "f1_cutoff", "f2_cutoff"]), Some("f1_cutoff"));
        assert_eq!(n("cutoff", &["a_level", "f1_cutoff"]), Some("f1_cutoff"));
        assert_eq!(n("paly", &["play", "pick"]), Some("play"), "two letters swapped");
        assert_eq!(n("Strings", &["Drums", "Bass"]), None);
        assert_eq!(n("x", &["y"]), None);
    }

    #[test]
    fn a_long_list_is_cut_short() {
        let l = |n: usize| listed(&(1..=n).map(|i| i.to_string()).collect::<Vec<_>>());
        assert_eq!((l(1), l(3), l(20)), ("1".into(), "1, 2 and 3".into(), "1, 2, 3, 4, 5, 6, 7, 8 and 12 more".into()));
    }
}
