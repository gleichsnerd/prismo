// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! How well a command's name answers what was typed: by the words themselves, by words spelled nearly
//! so, and by what people are known to say.

use super::How;
use super::commands::Command;
use super::words::{ALSO, ASKED};
use crate::ui::places::Place;
use crate::ui::{App, Message, View};

/// What's only there to make a sentence of it, if there's more.
const SMALL: &str = "how do i the a an my to can it this is there with of in on for me and or at some please want need \
                     make get set put turn change everything as";

const NEW_TRACK: &str = "new track: ";

/// What was typed, taken apart.
pub(super) struct Query {
    typed: String,
    words: Vec<String>,
    /// The tracks it's likely about: the chosen one, and any it names.
    pub tracks: Vec<u64>,
    /// It's asked in the Studio.
    studio: bool,
}

impl Query {
    pub fn new(typed: &str) -> Query {
        let typed = typed.to_lowercase();
        let words: Vec<String> = typed.split_whitespace().map(String::from).collect();
        let small = |w: &String| SMALL.split_whitespace().any(|s| s == w);
        let telling: Vec<String> = words.iter().filter(|w| !small(w)).cloned().collect();
        Query { words: if telling.is_empty() { words } else { telling }, typed, tracks: vec![], studio: false }
    }

    pub fn of_tracks(&mut self, app: &App) {
        self.studio = app.view == View::Studio;
        let named = |name: &str| {
            let name = name.to_lowercase();
            self.words.iter().any(|w| w.chars().count() > 2 && parts(&name).any(|x| x.starts_with(w)))
        };
        let all = app.set.tracks.iter().chain([&app.set.master]);
        self.tracks = all.filter(|t| app.track == Some(t.id) || named(&t.name)).map(|t| t.id).collect();
    }

    /// Whether it's a knob or an effect of some track nobody's asked about (there may be one on each), or
    /// one that only has the words in where it is.
    fn is_far(&self, name: &str, m: &Message, how: How) -> bool {
        let Message::GoTo(p) = m else { return false };
        let far = |t| !self.tracks.contains(&t) || self.words_named(name, how) == 0;
        !self.is_empty() && p.part_of().is_some_and(far)
    }

    /// Whether it's a track, a clip or a knob, and its whole name was typed. (An effect's name is as likely
    /// to be for adding another; and one of the Studio's dials is a word like "speed" or "room", which means
    /// something else anywhere but there.)
    fn is_named(&self, name: &str, m: &Message) -> bool {
        let whole = match m {
            Message::GoTo(Place::Track(_) | Place::Clip(_) | Place::Control(..)) => true,
            Message::GoTo(Place::Dial(..)) => self.studio,
            _ => false,
        };
        whole && before_colon(name) == self.typed.trim()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// The commands that answer it, the best first. `None` if nothing does, looked for in this way.
    pub fn best<'a>(&self, all: &'a [Command], how: How) -> Option<(Vec<&'a Command>, How)> {
        let mut scored: Vec<(usize, &Command)> =
            all.iter().filter_map(|c| Some((self.misses(&c.0.to_lowercase(), how)?, c))).collect();
        if scored.is_empty() && !self.is_known() {
            return None;
        }
        scored.sort_by_cached_key(|(misses, (name, does))| {
            let name = name.to_lowercase();
            // Of two as good, the one it's the name of, not only in what's said about it. And of
            // those, the one with the very word: a key before a keyboard.
            let unnamed = self.words.len() - self.words_named(&name, how);
            let inexact = self.words.len() - self.words.iter().filter(|w| parts(&name).any(|x| x == *w)).count();
            let called = self.is_called(&name) || self.is_named(&name, does);
            // Somewhere else than the Studio, its dials are after what's nearer.
            let aside = !self.studio && matches!(does, Message::GoTo(Place::Dial(..)));
            (self.is_far(&name, does, how), !called, aside, *misses, unnamed, inexact)
        });
        // What was meant, if it's known, before what the words alone would find.
        let mut found = self.meant(all);
        let how = if found.is_empty() { how } else { How::Found };
        let known = found.clone();
        found.extend(scored.into_iter().map(|(_, c)| c).filter(|c| known.iter().all(|m| m.0 != c.0)));
        Some((found, how))
    }

    /// How far a name is from having every word: 0 if each begins a word of what it's called. `None` if
    /// it hasn't one of them. Asked for [`How::Near`], words spelled nearly so will do; for
    /// [`How::Lost`], only some of them.
    fn misses(&self, name: &str, how: How) -> Option<usize> {
        let also = match name.strip_prefix(NEW_TRACK) {
            Some(_) => crate::shelf::also(name),
            None => ALSO.iter().filter(|a| name.starts_with(a.0)).map(|a| a.1).collect::<Vec<_>>().join(" "),
        };
        // What it's called, before what's said about it.
        let called = if name.starts_with(NEW_TRACK) { name } else { before_colon(name) };
        let (mut misses, mut found) = (0, 0);
        for w in &self.words {
            misses += match () {
                _ if parts(called).any(|x| x.starts_with(w)) => 0,
                _ if parts(name).any(|x| x.starts_with(w)) => 1,
                _ if name.split_whitespace().any(|x| x == w) => 0,
                _ if parts(&also).any(|x| x.starts_with(w)) || also.split(' ').any(|x| x == w) => 1,
                _ if name.contains(w.as_str()) => 2,
                _ if how != How::Found && parts(name).any(|x| slip(w, x)) => 3,
                _ if how != How::Found && parts(&also).any(|x| slip(w, x)) => 4,
                _ if how == How::Lost => {
                    misses += 10;
                    continue;
                }
                _ => return None,
            };
            found += 1;
        }
        (found > 0 || self.is_empty()).then_some(misses)
    }

    /// How many of the words are in what it's called.
    fn words_named(&self, name: &str, how: How) -> usize {
        let called = name.split(':').next().unwrap_or(name);
        let has = |w: &&String| parts(called).any(|x| x.starts_with(*w) || (how != How::Found && slip(w, x)));
        self.words.iter().filter(has).count()
    }

    /// Whether it's called just what was typed. Whole words of it: half a word is still being typed.
    fn is_called(&self, name: &str) -> bool {
        let typed = self.typed.trim();
        let rest = name.strip_prefix(typed);
        typed.contains(' ') && rest.is_some_and(|r| !r.starts_with(char::is_alphanumeric))
    }

    /// After "=", it's all that was typed.
    fn says(&self, phrase: &str) -> bool {
        match phrase.strip_prefix('=') {
            Some(all) => self.typed.trim() == all,
            None => self.typed.contains(phrase),
        }
    }

    fn is_known(&self) -> bool {
        ASKED.iter().any(|(said, _)| said.iter().any(|s| self.says(s)))
    }

    fn meant<'a>(&self, all: &'a [Command]) -> Vec<&'a Command> {
        let mut found = vec![];
        for (_, answers) in ASKED.iter().filter(|(said, _)| said.iter().any(|s| self.says(s))) {
            for start in *answers {
                let mut these: Vec<&Command> = all.iter().filter(|c| c.0.to_lowercase().starts_with(start)).collect();
                // Of several alike, the one for the track that was named.
                let named =
                    |name: &str| self.words.iter().any(|w| w.len() > 3 && name.contains(w.trim_end_matches('s')));
                these.sort_by_key(|c| !named(&c.0.to_lowercase()));
                found.extend(these);
            }
        }
        found
    }
}

fn parts(name: &str) -> impl Iterator<Item = &str> {
    name.split(|ch: char| !ch.is_alphanumeric())
}

fn before_colon(name: &str) -> &str {
    name.split(": ").next().unwrap_or(name)
}

/// Whether two words are the same but for a slip of the fingers: one letter wrong, missing, extra or
/// swapped with the next (two, in a long word). `w` may also be only the start of the other.
fn slip(w: &str, other: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (w.chars().collect(), other.chars().collect());
    let allowed = match a.len() {
        0..=3 => return false,
        4..=7 => 1,
        _ => 2,
    };
    if a[0] != b.first().copied().unwrap_or(' ') {
        return false;
    }
    let mut rows = vec![(0..=b.len()).collect::<Vec<usize>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let mut d =
                (rows[i - 1][j] + 1).min(row[j - 1] + 1).min(rows[i - 1][j - 1] + (a[i - 1] != b[j - 1]) as usize);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(rows[i - 2][j - 2] + 1);
            }
            row.push(d);
        }
        rows.push(row);
    }
    rows[a.len()].iter().any(|d| *d <= allowed)
}
