// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Find (Cmd/Ctrl+K): everything there is to do and everywhere there is to go, by name,
//! narrowed down as it's typed.

mod commands;
mod search;
mod words;

use self::commands::Command;
use self::search::Query;
use super::places::Place;
use super::{App, Message, Tab};

/// How many are listed at once.
pub const SHOWN: usize = 14;

/// Of how many tracks that are named every last knob is looked through.
const EVERY: usize = 4;

/// A command: what it's called, its keys, and what it does.
pub type Found = (String, String, Message);

/// With nothing typed yet, what people come for most.
const FIRST: [&str; 11] = [
    "Add a drum track",
    "Add a synth track",
    "Add a piano",
    "Add an audio track",
    "Find a sound",
    "Record",
    "Undo",
    "Save",
    "Export the song as audio",
    "First steps",
    "Keyboard shortcuts",
];

/// When nothing's called that.
const ELSEWHERE: [&str; 4] = ["First steps", "Help:", "Keyboard shortcuts", "Browse sounds"];

/// How what's shown was found.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    /// By what was typed.
    Found,
    /// By something like it.
    Near,
    /// It wasn't: these are places to look instead.
    Lost,
}

/// What each command's called, for a script to say.
pub fn names(app: &App) -> Vec<String> {
    commands::all(app, false).into_iter().map(|c| c.0).collect()
}

/// Every command there is for the song as it is, and what it does.
pub(super) fn every(app: &App) -> Vec<(String, Message)> {
    commands::all(app, true)
}

/// The commands that answer what was typed, the best first.
pub fn matches(app: &App, query: &str) -> Vec<Found> {
    find(app, query).0
}

/// What a place is called here.
pub fn called(app: &App, place: &Place) -> Option<String> {
    app.place_name(place)
}

/// What can be done that's called this, for someone who looked for it among the sounds: the first few.
pub fn instead(app: &App, query: &str) -> Vec<(String, Message)> {
    if app.offer.is_some() {
        return vec![];
    }
    let (found, how) = find(app, query);
    if how == How::Lost {
        return vec![];
    }
    // Not to look among the sounds: that's been done.
    let back = |m: &Message| format!("{m:?}").contains("BrowseQuery");
    found.into_iter().filter(|(_, _, m)| !back(m)).take(4).map(|(n, _, m)| (n, m)).collect()
}

pub fn find(app: &App, typed: &str) -> (Vec<Found>, How) {
    if let Some((_, offered)) = &app.offer {
        return among_offered(offered, typed);
    }
    let mut query = Query::new(typed);
    let mut all = commands::all(app, !typed.trim().is_empty());
    // How a place is now takes some working out, and only the first few are to be seen.
    let keyed = |(i, c): (usize, &Command)| match &c.1 {
        Message::GoTo(_) if i >= SHOWN => (c.0.clone(), String::new(), c.1.clone()),
        _ => with_keys(app, c),
    };
    if query.is_empty() {
        let place = |name: &str| FIRST.iter().position(|f| name == *f || f.contains(' ') && name.starts_with(f));
        all.sort_by_key(|c| place(&c.0).unwrap_or(FIRST.len()));
        // Where they've been comes before that: it's likely they're going back and forth.
        let been: Vec<Command> = app.been_places().collect();
        if !been.is_empty() {
            all.splice(0..0, been);
        }
    } else {
        query.of_tracks(app);
        let places = app.all_places(&query.tracks[..query.tracks.len().min(EVERY)]);
        all.extend(places.into_iter().filter_map(|p| Some((app.place_name(&p)?, Message::GoTo(p)))));
    }
    if let Some(bar) = a_bar(app, typed) {
        let found = query.best(&all, How::Found).map_or(vec![], |f| f.0);
        return ([&bar].into_iter().chain(found).enumerate().map(keyed).collect(), How::Found);
    }
    // By the words; then by words spelled nearly so; then by most of them.
    for how in [How::Found, How::Near, How::Lost] {
        match query.best(&all, how) {
            Some((found, How::Found)) => return (found.into_iter().enumerate().map(keyed).collect(), How::Found),
            // Guesses are few: a long list of them is no help.
            Some((guesses, _)) => {
                let few = guesses.into_iter().take(5).enumerate().map(keyed);
                return (few.chain([in_browse(typed)]).collect(), How::Near);
            }
            None => {}
        }
    }
    let elsewhere = ELSEWHERE.iter().filter_map(|w| all.iter().find(|c| c.0.starts_with(w)));
    ([in_browse(typed)].into_iter().chain(elsewhere.enumerate().map(keyed)).collect(), How::Lost)
}

/// What's to choose from is only what was offered: the drums to have instead, say.
fn among_offered(offered: &[Command], typed: &str) -> (Vec<Found>, How) {
    let typed = typed.trim().to_lowercase();
    let found: Vec<Found> = offered
        .iter()
        .filter(|(name, _)| name.to_lowercase().contains(&typed))
        .map(|(name, does)| (name.clone(), String::new(), does.clone()))
        .collect();
    let how = if found.is_empty() { How::Lost } else { How::Found };
    (found, how)
}

/// "Bar 9", or only 9, if the song has one.
fn a_bar(app: &App, typed: &str) -> Option<Command> {
    let typed = typed.trim().to_lowercase();
    let n = typed.strip_prefix("go to ").unwrap_or(&typed);
    let n: u32 = n.strip_prefix("bar ").unwrap_or(n).trim().parse().ok()?;
    let last = crate::time::position(&app.set, app.set.length()).0;
    let bar = Place::Bar(n);
    (1..=last).contains(&n).then(|| Some((app.place_name(&bar)?, Message::GoTo(bar))))?
}

/// With its keys, or how things are there if it's somewhere to go.
fn with_keys(app: &App, (name, does): &Command) -> Found {
    if let Message::GoTo(p) = does {
        return (name.clone(), app.place_now(p), does.clone());
    }
    (name.clone(), super::tips::keys(super::keys::of(does).unwrap_or("")), does.clone())
}

/// It may be the name of a sound, a loop or a plugin.
fn in_browse(typed: &str) -> Found {
    let typed = typed.trim();
    let look = vec![Message::SetTab(Tab::Browse), Message::BrowseQuery(typed.into())];
    (format!("Look for “{typed}” in Browse"), String::new(), Message::MenuDo(look))
}

fn big(app: &App) -> bool {
    app.big > 1.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Set;
    use crate::ui::View;

    /// Something to do that's looked for among the sounds is found there; nonsense isn't.
    #[test]
    fn asked_among_the_sounds() {
        let app = App::new(Set::demo(), None, false);
        for (q, name) in [("fade out", "Fade out the end"), ("metronome", "Metronome"), ("export", "Export")] {
            let could = instead(&app, q);
            assert!(could.first().is_some_and(|c| c.0.starts_with(name)), "{q}: {could:?}");
        }
        assert!(instead(&app, "qqqq").is_empty());
    }

    /// What people say when something's not as they'd like, and what's for it.
    #[test]
    fn complaints_are_understood() {
        let app = App::new(Set::demo(), None, false);
        for (q, name) in [
            ("sounds robotic", "Humanize"),
            ("make it groovier", "Swing"),
            ("song too short", "Make it a song"),
            ("make it sound bigger", "Add Hall"),
            ("warmer", "Add Filter"),
            ("punchier", "Add Compressor"),
            ("telephone", "Add Filter"),
            ("delay in sound", "Buffer"),
            ("share with a friend", "Export the song"),
            ("ringtone", "Export the song"),
            ("mp3", "Export the song"),
            ("sing", "Add an audio track"),
            ("full screen", "Full screen"),
            ("sheet music", "Export a MIDI"),
            ("lost my song", "Open a project"),
            ("volume slowly up", "Draw changes to the track's volume"),
            ("left ear", "Add Utility"),
            ("note louder", "How hard each"),
            ("louder", "Louder: turn"),
            ("chop up", "Split clips"),
            ("move everything", "Select everything"),
            ("too quiet", "Louder"),
            ("mute the drums", "Mute Drums"),
        ] {
            let (l, how) = find(&app, q);
            assert!(
                how == How::Found && l[0].0.starts_with(name),
                "{q}: {how:?} {:?}",
                l.iter().take(3).collect::<Vec<_>>()
            );
        }
    }

    /// One way to say each thing: two that do the same leave you wondering which is right.
    #[test]
    fn nothing_is_there_twice() {
        let mut twice = std::collections::BTreeSet::new();
        for view in [View::Arrange, View::Clips, View::Mixer, View::Studio] {
            let mut app = App::new(Set::demo(), None, false);
            let _ = app.update(Message::SetView(view));
            let _ = app.update(Message::OpenClip(app.set.tracks[1].clips[0].id));
            let all = matches(&app, "");
            assert!(all.len() > 80, "{}", all.len());
            for (i, a) in all.iter().enumerate() {
                for b in &all[i + 1..] {
                    // A page can be the answer to several questions.
                    let page = matches!(a.2, Message::SetTab(_) | Message::MoreSetup(_));
                    if a.0 == b.0 || !page && format!("{:?}", a.2) == format!("{:?}", b.2) {
                        twice.insert(format!("{:?} and {:?}", a.0, b.0));
                    }
                }
            }
        }
        assert!(twice.is_empty(), "{}", twice.into_iter().collect::<Vec<_>>().join("\n"));
    }
}
