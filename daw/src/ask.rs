// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What an agent, or another program, can ask of the song that's open, and what it's answered. Each request does all
//! it was to or nothing, and is one step for Undo. `App::request` (`ui/asked.rs`) carries them out, and they're listed
//! for whoever sends them in `docs/agents.md`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use wish::Trouble;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Ask {
    /// What's in the song, and what it's doing: all of it, or only some tracks and what's in some bars ("9-16").
    Song {
        tracks: Option<Vec<String>>,
        bars: Option<String>,
    },
    /// The same, as the Wish that would make it.
    Code {
        tracks: Option<Vec<String>>,
        bars: Option<String>,
    },
    /// Try some Wish out, and change nothing.
    Check {
        wish: String,
    },
    Wish {
        wish: String,
    },
    /// Something in Find, by its name, for the track that's named or the one that's chosen.
    Command {
        name: String,
        track: Option<String>,
    },
    /// What can be asked for by name: all of it, or what answers some words.
    Commands {
        find: Option<String>,
    },
    /// The sounds a track can have: how many there are of each kind, or the names that have some words in them.
    Sounds {
        find: Option<String>,
    },
    /// The effects there are, or the knobs of one.
    Effects {
        kind: Option<String>,
    },
    Play,
    Stop,
    /// To the start of a bar, from 1.
    GoTo {
        bar: u32,
    },
    Undo,
    Redo,
    /// The script in the Wish tab, what's wrong with it and what of it's playing.
    Script,
    /// Write it, or put something in place of a piece of it that's there once. Then run it, if that's wanted: if it
    /// can't be run, it isn't written.
    WriteScript {
        script: Option<String>,
        replace: Option<String>,
        with: Option<String>,
        #[serde(default)]
        run: bool,
    },
    RunScript,
    /// The song's saves, or what going back to one would change.
    Versions {
        version: Option<usize>,
    },
    /// Have the song as it was at one of its saves, by its number.
    GoBack {
        version: usize,
    },
    /// What it sounds like: all of it, or some bars ("9-16").
    Report {
        bars: Option<String>,
        /// Draw it as well, or one track of it.
        #[serde(default)]
        picture: bool,
        track: Option<String>,
        /// Only what's different from how the song was then.
        against: Option<Then>,
    },
    /// The loops that an agent's scripts have going.
    StopLoops,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Then {
    /// When the agent first asked for something.
    Start,
    /// Before the last step that Undo would take back.
    LastChange,
}

/// What went wrong, where in the script that was, and what to try.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Wrong {
    pub what: String,
    #[serde(rename = "try", skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(rename = "loop", skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
}

impl Wrong {
    pub fn new(what: impl Into<String>, hint: Option<&str>) -> Wrong {
        Wrong { what: what.into(), hint: hint.map(str::to_string), ..Wrong::default() }
    }
}

impl From<Trouble> for Wrong {
    fn from(t: Trouble) -> Wrong {
        Wrong { what: t.what, hint: t.hint, line: t.line, within: t.within }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Answer {
    /// Whether it was done. If it wasn't, the song's as it was.
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrong: Option<Wrong>,
    /// What a script printed, what a command had to say, and what loops have said since the last answer.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub said: Vec<String>,
    /// What's different in the song.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<String>,
    /// What was asked to be told.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<Value>,
    /// The agent's loops that are going.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub loops: Vec<String>,
    pub playing: bool,
    /// Where the playhead is: the bar, from 1, and in beats from the start of the song.
    pub bar: u32,
    pub beat: f64,
}

impl Answer {
    pub fn wrong(w: Wrong) -> Answer {
        Answer { wrong: Some(w), ..Answer::default() }
    }
}
