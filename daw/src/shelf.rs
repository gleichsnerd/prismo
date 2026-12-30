// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What Browse keeps of the user's: folders of sounds of any size, and the things they've
//! starred, with words to find them by.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The most sound files that are listed.
const MOST: usize = 500_000;
/// And of SoundFonts and .sfz files, which are each looked into.
const MOST_FONTS: usize = 5_000;

/// The kinds a sound file can be, by the words in its name or its folder's.
pub const KINDS: &[(&str, &[&str])] = &[
    ("Kicks", &["kick", "kicks", "bd", "bassdrum"]),
    ("Snares", &["snare", "snares", "sd", "rim", "rimshot"]),
    ("Claps", &["clap", "claps", "snap", "snaps"]),
    ("Hats", &["hat", "hats", "hihat", "hihats", "hh", "cymbal", "cymbals", "ride", "crash"]),
    (
        "Percussion",
        &["perc", "percs", "percussion", "tom", "toms", "conga", "bongo", "shaker", "tambourine", "cowbell"],
    ),
    ("Bass", &["bass", "basses", "808s", "sub"]),
    ("Loops", &["loop", "loops", "break", "breaks", "breakbeat", "fill", "fills"]),
    ("Voices", &["vocal", "vocals", "vox", "voice", "voices", "choir", "acapella"]),
    ("Effects", &["fx", "sfx", "riser", "risers", "impact", "impacts", "sweep", "noise", "foley", "effects", "sweeps"]),
    ("Notes", &["note", "notes"]),
    ("Chords", &["chord", "chords", "stab", "stabs"]),
    ("Textures", &["texture", "textures", "atmosphere", "atmospheres", "ambience", "drone", "drones"]),
];

/// The words of a path, small and without the numbers stuck to them.
fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric())
        .map(|w| if w == "808s" { w } else { w.trim_matches(|c: char| c.is_ascii_digit()) })
        .filter(|w| !w.is_empty())
}

/// A sound file, ready to be searched for.
#[derive(Clone, Debug)]
pub struct Found {
    pub path: PathBuf,
    /// Its path in small letters.
    low: String,
    /// Which of KINDS it is.
    pub kind: Option<u8>,
}

impl Found {
    pub fn new(path: PathBuf) -> Found {
        let low = path.to_string_lossy().to_lowercase();
        // Its own name says it best, then its folder's, then the one that's in.
        let kind = low.rsplit(['/', '\\']).take(3).find_map(|part| {
            // "Bass drum" isn't a bass; the last word says what a thing is: "Snare Loop".
            let w: Vec<&str> = words(part).collect();
            let kind = w.iter().rev().find_map(|w| KINDS.iter().position(|(_, k)| k.contains(w)))?;
            let kick = KINDS[kind].0 == "Bass" && w.windows(2).any(|p| p == ["bass", "drum"]);
            Some(if kick { 0 } else { kind as u8 })
        });
        Found { path, low, kind }
    }

    /// Whether every one of these words (small) is somewhere in its path.
    pub fn has(&self, words: &[String]) -> bool {
        words.iter().all(|w| self.low.contains(w))
    }
}

/// A search's words.
pub fn asked(q: &str) -> Vec<String> {
    q.to_lowercase().split_whitespace().map(Into::into).collect()
}

/// What else someone might call a sound or a tune, by what's in its name (small).
const ALSO: &[(&str, &str)] = &[
    ("bass \u{b7}", "low deep sub bottom"),
    ("keys \u{b7}", "keyboard piano"),
    ("pad \u{b7}", "soft calm ambient dreamy background chill relaxing sad emotional slow atmosphere cinematic long"),
    ("lead \u{b7}", "melody solo tune loud"),
    ("pluck \u{b7}", "short"),
    ("effect \u{b7}", "fx sfx sound noise"),
    ("drum kit", "drums beats percussion kick snare hat clap machine 808 909"),
    ("real \u{b7}", "acoustic natural live"),
    ("to build on", "blank empty plain scratch own"),
    ("guitar", "acoustic strings"),
    ("violin", "orchestra orchestral classical strings fiddle"),
    ("string", "orchestra orchestral classical violin cello viola"),
    ("double bass", "jazz upright"),
    ("piano", "classical jazz ballad keyboard"),
    ("electric keys", "rhodes wurlitzer electric piano"),
    ("suitcase piano", "rhodes electric jazz"),
    ("organ", "church hammond"),
    ("brass", "trumpet horn trombone"),
    ("saxophone", "sax jazz"),
    ("flute", "wind"),
    ("whistle", "flute wind"),
    ("recorder", "flute wind"),
    ("ocarina", "flute wind"),
    ("clarinet", "wind"),
    ("choir", "vocals singing human people"),
    ("voices", "vocals singing human people choir"),
    ("vocal", "singing human voice"),
    ("game", "8bit 8-bit 8 bit chiptune video arcade nintendo pixel"),
    ("dark", "scary horror spooky creepy"),
    ("bowed metal", "scary horror spooky creepy"),
    ("alarm", "siren scary"),
    ("angry", "scary horror monster"),
    ("giant gong", "horror cinematic"),
    ("dusty piano", "soft lofi old felt sad"),
    ("felt", "soft"),
    ("electric bass", "guitar"),
    ("picked bass", "guitar rock"),
    ("fuzzy bass", "guitar rock grunge"),
    ("round bass", "moog warm"),
    ("smooth lead", "moog"),
    ("film strings", "epic"),
    ("brass", "epic"),
    ("church organ", "epic"),
    ("deep impact", "epic"),
    ("heavy", "epic rock metal"),
    ("bubble", "happy cute weird water"),
    ("steel drum", "happy"),
    ("funky", "happy"),
    ("music box", "happy"),
    ("toy", "happy"),
    ("effect \u{b7}", "weird strange"),
    ("theremin", "weird spooky space"),
    ("talking", "weird"),
    ("underwater", "weird water"),
    ("broken robot", "weird glitch"),
    ("trance", "edm dance techno club"),
    ("hyper", "edm dance techno trance club"),
    ("wide lead", "edm dance trance club saw supersaw"),
    ("dance piano", "house edm club"),
    ("deep sub", "808 trap hip hop"),
    ("rising noise", "riser build up whoosh transition"),
    ("wind", "whoosh air"),
    ("deep impact", "boom drop hit cinematic explosion"),
    ("laser", "space sci-fi scifi gun"),
    ("robot", "space sci-fi scifi"),
    ("music box", "cute kids lullaby toy"),
    ("toy", "cute kids"),
    ("bell", "chime christmas"),
    ("glockenspiel", "chime christmas bells"),
    ("koto", "japanese asian"),
    ("balafon", "african wood"),
    ("marimba", "african wood"),
    ("steel drum", "caribbean island tropical"),
    ("accordion", "french folk"),
    ("banjo", "country folk"),
    ("four on the floor", "house techno dance edm disco club"),
    ("classic rock", "pop"),
    ("hip hop", "rap boom bap lofi lo-fi chill slow"),
    ("trap", "rap hip hop 808"),
    ("reggaeton", "latin dembow"),
    ("drum and bass", "dnb jungle fast"),
    ("half-time", "slow dubstep"),
    ("funk", "groove soul disco"),
    ("walking", "jazz blues"),
];

/// Those that go for this name.
pub fn also(name: &str) -> String {
    let n = name.to_lowercase();
    ALSO.iter().filter(|a| n.contains(a.0)).map(|a| a.1).collect::<Vec<_>>().join(" ")
}

/// Whether a search is for something of this name: every word that matters is in it, or in what else
/// it's called, whether there's one or several of them.
pub fn like(name: &str, more: &str, q: &str) -> bool {
    let n = name.to_lowercase();
    let q = q.trim().to_lowercase();
    if n.contains(&q) {
        return true;
    }
    const SMALL: [&str; 11] =
        ["a", "an", "the", "some", "of", "for", "with", "sound", "sounds", "instrument", "instruments"];
    let all: Vec<&str> = q.split_whitespace().collect();
    let said: Vec<&str> = all.iter().copied().filter(|w| !SMALL.contains(w)).collect();
    let said = if said.is_empty() { all } else { said };
    let too = format!("{} {more}", also(&n));
    said.iter().all(|w| {
        let one = w.strip_suffix('s').filter(|o| o.len() > 2).unwrap_or(w);
        n.contains(one) || too.split_whitespace().any(|t| t.starts_with(one))
    })
}

/// The sound files in these folders: each with how many folders deep to look.
pub fn find(dirs: &[(PathBuf, usize)]) -> Vec<Found> {
    find_all(dirs).0
}

/// The same, and the SoundFonts and .sfz files.
pub fn find_all(dirs: &[(PathBuf, usize)]) -> (Vec<Found>, Vec<PathBuf>) {
    let mut out: Vec<Found> = vec![];
    let mut fonts: Vec<PathBuf> = vec![];
    for (d, deep) in dirs {
        let mut left = vec![(d.clone(), 0)];
        while let Some((d, at)) = left.pop() {
            let Ok(there) = std::fs::read_dir(&d) else { continue };
            for e in there.flatten() {
                let name = e.file_name();
                if name.to_string_lossy().starts_with('.') || out.len() >= MOST {
                    continue;
                }
                let Ok(kind) = e.file_type() else { continue };
                // A link to a folder isn't followed: it can lead back here.
                if kind.is_dir() {
                    if at < *deep {
                        left.push((e.path(), at + 1));
                    }
                } else if crate::fonts::is_font(&e.path()) {
                    if fonts.len() < MOST_FONTS {
                        fonts.push(e.path());
                    }
                } else if is_sound(&e.path()) {
                    out.push(Found::new(e.path()));
                }
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    fonts.sort();
    fonts.dedup();
    (out, fonts)
}

pub fn is_sound(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["wav", "flac", "mp3", "ogg", "aif", "aiff", "m4a"].contains(&e.to_ascii_lowercase().as_str()))
}

/// What's the user's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shelf {
    pub folders: Vec<PathBuf>,
    /// SoundFonts and .sfz files.
    pub fonts: Vec<PathBuf>,
    /// What's starred, and the words it's been given.
    pub stars: BTreeMap<String, String>,
}

impl Shelf {
    pub fn read(s: &str) -> Shelf {
        let mut out = Shelf::default();
        for l in s.lines() {
            if let Some(f) = l.strip_prefix("folder ") {
                out.folders.push(f.into());
            } else if let Some(f) = l.strip_prefix("font ") {
                out.fonts.push(f.into());
            } else if let Some(x) = l.strip_prefix("star ") {
                let (key, tags) = x.split_once('\t').unwrap_or((x, ""));
                out.stars.insert(key.into(), tags.into());
            }
        }
        out
    }

    pub fn write(&self) -> String {
        let folders = self.folders.iter().map(|f| format!("folder {}\n", f.display()));
        let fonts = self.fonts.iter().map(|f| format!("font {}\n", f.display()));
        let stars = self.stars.iter().map(|(k, t)| format!("star {k}\t{t}\n"));
        folders.chain(fonts).chain(stars).collect()
    }

    pub fn starred(&self, key: &str) -> bool {
        self.stars.contains_key(key)
    }

    /// Put a star on something, or take it off.
    pub fn star(&mut self, key: &str) {
        if self.stars.remove(key).is_none() {
            self.stars.insert(key.replace(['\n', '\t'], " "), String::new());
        }
    }

    pub fn tag(&mut self, key: &str, tags: &str) {
        if let Some(t) = self.stars.get_mut(key) {
            *t = tags.replace(['\n', '\t'], " ");
        }
    }

    /// The words something's been given.
    pub fn tags<'a>(&'a self, key: &str) -> impl Iterator<Item = &'a str> + use<'a> {
        self.stars.get(key).into_iter().flat_map(|t| t.split(',')).map(str::trim).filter(|t| !t.is_empty())
    }

    /// Every word that's been given, once each.
    pub fn all_tags(&self) -> Vec<String> {
        let mut v: Vec<String> = self.stars.keys().flat_map(|k| self.tags(k)).map(str::to_lowercase).collect();
        v.sort();
        v.dedup();
        v
    }

    /// Whether a search for these words finds it by those it's been given.
    pub fn tagged(&self, key: &str, words: &[String]) -> bool {
        let t = self.stars.get(key).map(|t| t.to_lowercase()).unwrap_or_default();
        !words.is_empty() && words.iter().all(|w| t.contains(w))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_by_what_theyre_like() {
        for (q, name, is) in [
            ("soft piano", "Keys · Dusty piano", true),
            ("jazz piano", "Real · Grand piano", true),
            ("pianos", "Real · Grand piano", true),
            ("drums", "Drum kit · Tight", true),
            ("deep bass", "Bass · Round bass", true),
            ("some scary sounds", "Pad · Dark drone", true),
            ("trumpet", "Lead · Brass stabs", true),
            ("house", "Four on the floor Drums", true),
            ("violin", "Bass · Round bass", false),
            ("bass", "Bass · Round bass", true),
        ] {
            assert_eq!(like(name, "", q), is, "{q}: {name}");
        }
    }

    #[test]
    fn kinds_by_name() {
        let kind = |p: &str| Found::new(p.into()).kind.map(|k| KINDS[k as usize].0);
        for (p, k) in [
            ("/packs/Techno/Kick 01.wav", Some("Kicks")),
            ("/packs/BD909.wav", Some("Kicks")),
            ("/packs/Bass Drum 3.wav", Some("Kicks")),
            ("/packs/Snare Loop 120.wav", Some("Loops")),
            ("/packs/Hats/closed_03.wav", Some("Hats")),
            ("/packs/Sub Bass/C1.wav", Some("Bass")),
            ("/packs/that thing.wav", None),
            ("/Bassoon/C4.wav", None),
        ] {
            assert_eq!(kind(p), k, "{p}");
        }
        let f = Found::new("/packs/909/Kick Deep.wav".into());
        assert!(f.has(&asked("kick 909")) && f.has(&asked("deep")) && !f.has(&asked("kick 808")));
    }

    #[test]
    fn kept_as_it_was() {
        let mut s = Shelf { folders: vec!["/Volumes/Big disk/packs".into()], ..Shelf::default() };
        s.fonts.push("/Volumes/Big disk/General MIDI.sf2".into());
        s.star("sound:Pad: Glass pad");
        s.star("file:/a/b c.wav");
        s.tag("file:/a/b c.wav", "Dark, for the drop");
        s.star("pattern:Four");
        s.star("pattern:Four");
        assert_eq!(Shelf::read(&s.write()), s);
        assert_eq!(s.stars.len(), 2);
        assert_eq!(s.all_tags(), ["dark", "for the drop"]);
        assert!(s.tagged("file:/a/b c.wav", &asked("drop")) && !s.tagged("sound:Pad: Glass pad", &asked("drop")));
    }

    #[test]
    fn any_size_and_depth() {
        let dir = std::env::temp_dir().join(format!("prismo-shelf-{}", std::process::id()));
        let deep = dir.join("1/2/3/4/5/6");
        std::fs::create_dir_all(&deep).unwrap();
        for k in 0..2500 {
            std::fs::write(dir.join(format!("1/hat {k}.WAV")), "").unwrap();
        }
        std::fs::write(deep.join("kick.wav"), "").unwrap();
        std::fs::write(deep.join("notes.txt"), "").unwrap();
        assert_eq!(find(&[(dir.clone(), 24)]).len(), 2501);
        assert_eq!(find(&[(dir.clone(), 3), (dir.join("1"), 24)]).len(), 2501, "each once");
        assert_eq!(find(&[(dir.clone(), 3)]).len(), 2500);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
