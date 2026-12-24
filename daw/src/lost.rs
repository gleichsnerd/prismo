// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Sounds a song's lost touch with, because they or it moved: finding them again by name, and
//! copying them beside it so it doesn't happen.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Files looked at before giving up: a whole disk would take all day.
const MOST: usize = 300_000;

/// A path's parts, whichever computer wrote it.
fn parts(p: &str) -> Vec<String> {
    p.split(['/', '\\']).filter(|s| !s.is_empty()).map(str::to_lowercase).collect()
}

/// What a path's file is called.
pub fn name(p: &str) -> &str {
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}

/// Look in a folder, and those in it, for files by the names these have. Where there are
/// several of a name, the one whose folders are the most alike.
pub fn look(dir: &Path, want: &[String]) -> HashMap<String, PathBuf> {
    let mut by_name: HashMap<String, Vec<(&String, Vec<String>)>> = HashMap::new();
    for w in want {
        let p = parts(w);
        if let Some(n) = p.last().cloned() {
            by_name.entry(n).or_default().push((w, p));
        }
    }
    let mut found: HashMap<String, (usize, PathBuf)> = HashMap::new();
    let mut dirs = vec![(dir.to_path_buf(), 0)];
    let mut seen = 0;
    while let Some((d, deep)) = dirs.pop() {
        let Ok(there) = std::fs::read_dir(&d) else { continue };
        for e in there.flatten() {
            seen += 1;
            if seen > MOST {
                dirs.clear();
                break;
            }
            // (links aren't followed: they can go round in circles)
            let Ok(kind) = e.file_type() else { continue };
            let file = e.file_name().to_string_lossy().to_lowercase();
            if kind.is_dir() {
                if deep < 16 && !file.starts_with('.') {
                    dirs.push((e.path(), deep + 1));
                }
                continue;
            }
            let Some(these) = by_name.get(&file) else { continue };
            let here = parts(&e.path().to_string_lossy());
            for (w, p) in these {
                let alike = p.iter().rev().zip(here.iter().rev()).take_while(|(a, b)| a == b).count();
                if found.get(*w).is_none_or(|(k, _)| alike > *k) {
                    found.insert((*w).clone(), (alike, e.path()));
                }
            }
        }
    }
    found.into_iter().map(|(w, (_, p))| (w, p)).collect()
}

/// Copy a file into a folder, never over another: one that's there already and the same is used,
/// and a different one of the same name gets a number. Where it is now, and whether it was copied.
pub fn bring(file: &Path, dir: &Path) -> std::io::Result<(PathBuf, bool)> {
    let name = file.file_name().unwrap_or_default();
    let to = dir.join(name);
    if to == file {
        return Ok((to, false));
    }
    let bytes = std::fs::read(file)?;
    let stem = Path::new(name).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = Path::new(name).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut to = to;
    let mut n = 2;
    while to.exists() {
        if std::fs::read(&to).is_ok_and(|b| b == bytes) {
            return Ok((to, false));
        }
        to = dir.join(format!("{stem} {n}{ext}"));
        n += 1;
    }
    std::fs::write(&to, bytes)?;
    Ok((to, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn found_by_name_and_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("prismo-lost-{}", std::process::id()));
        let put = |p: &str, s: &str| {
            let p = dir.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, s).unwrap();
            p
        };
        let (a, b) = (put("disk/808/Kick.wav", "808"), put("disk/909/Kick.wav", "909"));
        let want = ["/Users/me/packs/909/kick.wav", "C:\\packs\\808\\Kick.wav", "/gone/snare.wav"];
        let got = look(&dir, &want.map(String::from));
        assert_eq!((&got[want[0]], &got[want[1]], got.len()), (&b, &a, 2));
        // two of a name are kept apart; the same again isn't copied again
        let to = dir.join("Samples");
        std::fs::create_dir_all(&to).unwrap();
        assert_eq!(bring(&a, &to).unwrap(), (to.join("Kick.wav"), true));
        assert_eq!(bring(&b, &to).unwrap(), (to.join("Kick 2.wav"), true));
        assert_eq!(bring(&b, &to).unwrap(), (to.join("Kick 2.wav"), false));
        assert_eq!(std::fs::read_to_string(to.join("Kick.wav")).unwrap(), "808");
        assert!(bring(&dir.join("nowhere.wav"), &to).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
