// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Early features: what works here but hasn't been tried enough to be shown to everyone. Each is
//! switched on in Setup, under More settings. Off, there's no way in to it; a song that has it already
//! goes on playing it.
//!
//! To release one, have [`Early::released`] say so. Once nobody would want it off, take it out of
//! [`Early`], and the compiler shows where it's asked about.

use std::path::PathBuf;

use super::files::data_dir;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Early {
    /// A film beside the timeline.
    Film,
    /// A recording taken apart, into drums, bass, voice and the rest.
    Parts,
    /// Sound to and from others on the network (Link Audio). Keeping time with them isn't part of it.
    Network,
    /// A modular played by a sound card's spare outputs.
    Modular,
}

impl Early {
    pub const ALL: [Early; 4] = [Early::Film, Early::Parts, Early::Network, Early::Modular];

    /// Whether it's on for everyone who hasn't said otherwise.
    fn released(self) -> bool {
        match self {
            Early::Film | Early::Parts | Early::Network | Early::Modular => false,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Early::Film => "Films",
            Early::Parts => "Taking apart",
            Early::Network => "Network sound",
            Early::Modular => "Modular synths",
        }
    }

    pub fn does(self) -> &'static str {
        match self {
            Early::Film => "Make music to a film, shown beside the song: Film…, under More… where tracks are added",
            Early::Parts => "Split a recording into drums, bass, voice and the rest: right-click it, Turn it into",
            Early::Network => "Send sound to Live and others that have Link Audio, and record theirs",
            Early::Modular => "Play one from a sound card's spare outputs. It's listed under Your gear",
        }
    }

    /// What it's called in the file. It stays the same, whatever the window calls it.
    fn key(self) -> &'static str {
        match self {
            Early::Film => "film",
            Early::Parts => "parts",
            Early::Network => "network",
            Early::Modular => "modular",
        }
    }
}

/// Which are on.
pub struct Flags {
    on: [bool; Early::ALL.len()],
    /// Where they're kept, if they are.
    file: Option<PathBuf>,
}

impl Flags {
    /// As they were left. A window without sound is a test's: it has them as they come, and keeps nothing.
    pub fn load(kept: bool) -> Flags {
        Flags::from(kept.then(|| data_dir().join("early")))
    }

    /// The file has a line for each that isn't as it comes: `on film`, or `off film`.
    fn from(file: Option<PathBuf>) -> Flags {
        let said = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let on = Early::ALL.map(|e| {
            let last = said.lines().rev().find_map(|l| {
                let (word, key) = l.trim().split_once(' ')?;
                (key == e.key()).then_some(word == "on")
            });
            last.unwrap_or(e.released())
        });
        Flags { on, file }
    }

    #[cfg(test)]
    pub fn all() -> Flags {
        Flags { on: [true; Early::ALL.len()], file: None }
    }

    pub fn has(&self, e: Early) -> bool {
        self.on[e as usize]
    }

    pub fn set(&mut self, e: Early, on: bool) {
        self.on[e as usize] = on;
        let Some(file) = &self.file else { return };
        let changed = Early::ALL.into_iter().filter(|e| self.has(*e) != e.released());
        let lines: String =
            changed.map(|e| format!("{} {}\n", if self.has(e) { "on" } else { "off" }, e.key())).collect();
        let _ = file.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(file, lines);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_switched_on_is_on_next_time() {
        let file = std::env::temp_dir().join(format!("prismo-early-{}", std::process::id())).join("early");
        let mut flags = Flags::from(Some(file.clone()));
        assert!(Early::ALL.iter().all(|e| flags.has(*e) == e.released()));
        flags.set(Early::Parts, true);
        let again = Flags::from(Some(file.clone()));
        assert!(again.has(Early::Parts) && !again.has(Early::Film));
        flags.set(Early::Parts, false);
        assert!(!Flags::from(Some(file.clone())).has(Early::Parts));
        // One from another version is let be.
        std::fs::write(&file, "on telepathy\nnonsense\non film").unwrap();
        assert!(Flags::from(Some(file.clone())).has(Early::Film));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}
