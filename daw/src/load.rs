// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A song opened with no window: the song, the recordings it plays, and what of it couldn't be found.

use std::path::Path;
use std::sync::Arc;

use wish::Said;

use crate::model::Set;
use crate::pool::{self, Pool};

pub struct Song {
    pub set: Set,
    pub pool: Pool,
    /// What it plays that isn't there, each as it's told to whoever asked.
    pub lost: Vec<String>,
}

/// A song from its file, with its recordings at this rate.
pub fn song(path: &Path, rate: f64) -> Result<Song, String> {
    let wrong = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let text = std::fs::read_to_string(path).map_err(|e| wrong(&e))?;
    let set = Set::from_json(&text).map_err(|e| wrong(&e))?;
    Ok(with_sounds(set, path.parent().unwrap_or(Path::new("")), rate))
}

/// A song with its recordings, from the folder it's in.
fn with_sounds(mut set: Set, folder: &Path, rate: f64) -> Song {
    let mut lost: Vec<String> = crate::mine::locate(&mut set, folder)
        .into_iter()
        .map(|name| format!("the recording {name} plays couldn't be found"))
        .collect();
    let mut pool = Pool { rate, ..Default::default() };
    for sound in &set.sounds {
        // One beside the project is written without its folder.
        let path = folder.join(&sound.path);
        match pool::load(&path, rate) {
            Ok(audio) => {
                pool.sounds.insert(sound.id, Arc::new(audio));
            }
            Err(e) => lost.push(format!("{}: {e}", path.display())),
        }
    }
    set.settle(|id| pool.sounds.get(&id).map(|a| a.frames as f64 / pool.rate));
    Song { set, pool, lost }
}

/// The song a Wish script makes: its calls build it, and its loops are written out over so many beats. With
/// what it said.
pub fn script(path: &Path, beats: f64) -> Result<(Set, Vec<Said>), String> {
    let wrong = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let text = std::fs::read_to_string(path).map_err(|e| wrong(&e))?;
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut set = Set { name, ..Set::default() };
    let said = crate::script::bake(&mut set, &text, 0.0, beats).map_err(|e| wrong(&e))?;
    set.script = text;
    Ok((set, said))
}
