// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! .sfz: a text file that says how the recordings beside it are played. `<region>` is one of
//! them on some keys; what's said under `<group>`, `<master>` and `<global>` is so for all the
//! regions after it, unless one says otherwise itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ffi;

use super::routes::{self, Route, route};
use super::{
    BAND_PASS, Choice, Env, HIGH_PASS, LOW_PASS, NOTCH, OPEN, Parsed, Place, Source, resonance, strength, zone,
};

type Said = HashMap<String, String>;

/// Regions read before giving up, and how much text: it's a mistake, or meant badly.
const MOST: usize = 100_000;
const MOST_TEXT: usize = 64 << 20;

/// One region with all that's said of it, and where its recordings are said to be from.
struct Region {
    said: Said,
    folder: String,
    up: i32,
}

struct File {
    regions: Vec<Region>,
    /// Where each controller is to begin with.
    knobs: Vec<(i32, f32)>,
}

fn num(s: &str) -> Option<f32> {
    let s = s.trim();
    let end = s
        .char_indices()
        .find(|(i, c)| !(c.is_ascii_digit() || *c == '.' || *i == 0 && "+-".contains(*c)))
        .map_or(s.len(), |x| x.0);
    s[..end].parse().ok()
}

/// A key, as a number or by name (c4 is 60).
fn key(s: &str) -> Option<i32> {
    let s = s.trim();
    if let Some(n) = num(s) {
        return Some(n as i32);
    }
    let mut c = s.chars();
    let step = "c d ef g a b".find(c.next()?.to_ascii_lowercase())? as i32;
    let rest = c.as_str();
    let (bend, rest) = match rest.chars().next()? {
        '#' | '♯' => (1, &rest[rest.chars().next()?.len_utf8()..]),
        'b' | '♭' => (-1, &rest[rest.chars().next()?.len_utf8()..]),
        _ => (0, rest),
    };
    Some((rest.parse::<i32>().ok()?.clamp(-10, 20) + 1) * 12 + step + bend)
}

// ---- the text

/// A line without its remark. (Two slashes in the middle of a path aren't one.)
fn without_remark(line: &str) -> &str {
    let mut from = 0;
    while let Some(i) = line[from..].find("//").map(|i| i + from) {
        if line[..i].chars().next_back().is_none_or(char::is_whitespace) {
            return &line[..i];
        }
        from = i + 2;
    }
    line
}

fn without_blocks(text: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        // What's on either side of it are still two lines, if they were.
        let end = rest[i + 2..].find("*/").map_or(rest.len(), |e| i + e + 4);
        out.push_str(if rest[i..end].contains('\n') { "\n" } else { " " });
        rest = &rest[end..];
    }
    out + rest
}

/// All of it as one text: what it includes put in, and the names it gives things made what they stand for.
struct Reader<'a> {
    beside: &'a Beside,
    names: Vec<(String, String)>,
    out: String,
    files: Vec<PathBuf>,
}

impl Reader<'_> {
    fn read(&mut self, path: &Path, deep: usize) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let text = without_blocks(&String::from_utf8_lossy(&bytes));
        self.files.push(path.to_path_buf());
        for line in text.trim_start_matches('\u{feff}').lines() {
            let mut line = without_remark(line).trim().to_string();
            while let Some(i) = line.find("#define") {
                let mut words = line[i + 7..].split_whitespace();
                let (Some(name), value) = (words.next(), words.next().unwrap_or("")) else { break };
                let value = self.put_in(value);
                let end = if value.is_empty() && !name.starts_with('$') {
                    line.len()
                } else {
                    let after = i + 7 + line[i + 7..].find(name).unwrap_or(0) + name.len();
                    let word = line[after..].trim_start();
                    line.len() - word.len() + word.find(char::is_whitespace).unwrap_or(word.len())
                };
                let name = name.to_string();
                self.names.retain(|n| n.0 != name);
                self.names.push((name, value));
                // A longer name is looked for before one it begins with.
                self.names.sort_by_key(|n| std::cmp::Reverse(n.0.len()));
                line.replace_range(i..end, " ");
            }
            if let Some(i) = line.find("#include") {
                let name = line[i + 8..].split('"').nth(1).map(|n| self.put_in(n));
                self.add(&line[..i]);
                if let Some(p) = name.and_then(|n| self.beside.find(&n))
                    && deep < 16
                    && self.files.len() < 2000
                {
                    // One that can't be read is left out, as one that isn't there is.
                    let _ = self.read(&p, deep + 1);
                }
                continue;
            }
            self.add(&line);
            if self.out.len() > MOST_TEXT {
                return Err("it's too big to be an instrument".into());
            }
        }
        Ok(())
    }

    fn put_in(&self, s: &str) -> String {
        let mut s = s.to_string();
        if s.contains('$') {
            for (name, value) in self.names.iter().filter(|n| n.0.starts_with('$')) {
                s = s.replace(name, value);
            }
        }
        s
    }

    fn add(&mut self, line: &str) {
        let line = self.put_in(line);
        if !line.trim().is_empty() {
            self.out.push_str(&line);
            self.out.push('\n');
        }
    }
}

/// What's in a line, in order: a heading, or something said and what it is.
fn words(line: &str) -> Vec<(&str, Option<&str>)> {
    let (mut out, mut rest) = (vec![], line.trim());
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('<') {
            let end = r.find('>').unwrap_or(r.len());
            out.push((&r[..end], None));
            rest = r.get(end + 1..).unwrap_or("").trim_start();
            continue;
        }
        let Some(eq) = rest.find('=') else { break };
        let name = rest[..eq].split_whitespace().next_back().unwrap_or("");
        let value = &rest[eq + 1..];
        // It goes on till the next thing that's said (a file's name can have spaces), or a heading.
        let next = value.find('=').and_then(|e| value[..e].rfind(char::is_whitespace));
        let head = value.char_indices().find(|(i, c)| {
            *c == '<' && value[..*i].chars().next_back().is_none_or(char::is_whitespace) && value[*i..].contains('>')
        });
        let end = [next, head.map(|h| h.0)].into_iter().flatten().min().unwrap_or(value.len());
        out.push((name, Some(value[..end].trim())));
        rest = value[end..].trim_start();
    }
    out
}

fn read(path: &Path, beside: &Beside) -> Result<(File, Vec<PathBuf>), String> {
    let mut r = Reader { beside, names: vec![], out: String::new(), files: vec![] };
    r.read(path, 0)?;
    const LEVELS: [&str; 4] = ["global", "master", "group", "region"];
    let mut said: [Said; 4] = Default::default();
    let (mut at, mut control) = (None, Said::new());
    let mut file = File { regions: vec![], knobs: vec![] };
    let finish = |said: &[Said; 4], control: &Said, file: &mut File| {
        let mut all = said[0].clone();
        said[1..].iter().for_each(|s| all.extend(s.iter().map(|(k, v)| (k.clone(), v.clone()))));
        let n = |k: &str| control.get(k).and_then(|v| num(v)).unwrap_or(0.0) as i32;
        file.regions.push(Region {
            said: all,
            folder: control.get("default_path").cloned().unwrap_or_default(),
            up: n("note_offset").clamp(-127, 127) + 12 * n("octave_offset").clamp(-10, 10),
        });
    };
    for line in r.out.lines() {
        for (name, value) in words(line) {
            let name = name.to_ascii_lowercase();
            let Some(value) = value else {
                if at == Some(3) {
                    finish(&said, &control, &mut file);
                }
                at = LEVELS.iter().position(|l| *l == name);
                match at {
                    Some(l) => said[l..].iter_mut().for_each(Said::clear),
                    None if name == "control" => at = Some(LEVELS.len()),
                    None => {}
                }
                if file.regions.len() > MOST {
                    return Err("it's too big to be an instrument".into());
                }
                continue;
            };
            match at {
                Some(l) if l < LEVELS.len() => {
                    said[l].insert(plain(name), value.into());
                }
                Some(_) => {
                    if let Some(cc) = name.strip_prefix("set_cc").and_then(|n| n.parse().ok()) {
                        file.knob(cc, num(value).unwrap_or(0.0) / 127.0);
                    } else if let Some(cc) = name.strip_prefix("set_hdcc").and_then(|n| n.parse().ok()) {
                        file.knob(cc, num(value).unwrap_or(0.0));
                    }
                    control.insert(name, value.into());
                }
                None => {}
            }
        }
    }
    if at == Some(3) {
        finish(&said, &control, &mut file);
    }
    Ok((file, r.files))
}

/// One name for what has several.
fn plain(name: String) -> String {
    match name.as_str() {
        "loopmode" => "loop_mode",
        "loopstart" => "loop_start",
        "loopend" => "loop_end",
        "pitch" => "tune",
        "polyphony_group" => "group",
        "gain" => "volume",
        "filtype" => "fil_type",
        _ => return name,
    }
    .into()
}

// ---- the recordings beside it

/// Finds an instrument's recordings, whatever case or slashes they were written with.
struct Beside {
    home: PathBuf,
    folders: std::cell::RefCell<HashMap<PathBuf, HashMap<String, PathBuf>>>,
}

impl Beside {
    fn new(path: &Path) -> Beside {
        Beside { home: path.parent().unwrap_or(Path::new("")).to_path_buf(), folders: Default::default() }
    }

    fn find(&self, name: &str) -> Option<PathBuf> {
        let name = name.replace('\\', "/");
        let straight = self.home.join(&name);
        if straight.is_file() {
            return Some(straight);
        }
        let mut at = self.home.clone();
        for part in name.split('/').filter(|p| !p.is_empty() && *p != ".") {
            if part == ".." {
                at = if at.as_os_str().is_empty() { "..".into() } else { at.join("..") };
                continue;
            }
            let mut folders = self.folders.borrow_mut();
            let there = folders.entry(at.clone()).or_insert_with(|| {
                let dir = if at.as_os_str().is_empty() { Path::new(".") } else { &at };
                let all = std::fs::read_dir(dir).into_iter().flatten().flatten();
                all.map(|e| (e.file_name().to_string_lossy().to_lowercase(), e.path())).collect()
            });
            let next = there.get(&part.to_lowercase())?.clone();
            drop(folders);
            at = next;
        }
        at.is_file().then_some(at)
    }
}

/// What a WAV says of itself: the note it is, and the first and last frames of its loop.
#[derive(Clone, Copy, Default)]
struct Own {
    root: Option<f32>,
    round: Option<(i32, i32)>,
}

fn own(path: &Path) -> Own {
    use std::io::{Read, Seek, SeekFrom};
    let look = || -> std::io::Result<Own> {
        let mut f = std::fs::File::open(path)?;
        let mut head = [0u8; 12];
        f.read_exact(&mut head)?;
        let mut own = Own::default();
        if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
            return Ok(own);
        }
        loop {
            let mut c = [0u8; 8];
            if f.read_exact(&mut c).is_err() {
                return Ok(own);
            }
            let len = u32::from_le_bytes([c[4], c[5], c[6], c[7]]);
            if &c[..4] != b"smpl" {
                f.seek(SeekFrom::Current(len as i64 + (len & 1) as i64))?;
                continue;
            }
            let mut b = vec![0u8; (len as usize).min(60)];
            f.read_exact(&mut b)?;
            let n = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
            if let (Some(k @ 1..=127), Some(part)) = (n(12), n(16)) {
                own.root = Some(k as f32 + part as f32 / 4_294_967_296.0);
            }
            if let (Some(1..), Some(a), Some(z)) = (n(28), n(44), n(48))
                && z > a
            {
                own.round = i32::try_from(a).ok().zip(i32::try_from(z).ok());
            }
            return Ok(own);
        }
    };
    look().unwrap_or_default()
}

// ---- what moves

/// Which of the sampler's sources a controller's number is. Those over 127 are .sfz's own.
fn controller(n: &str) -> Option<i32> {
    match n.parse().ok()? {
        n @ 0..=127 => Some(n),
        129 | 130 => Some(routes::PRESSURE),
        131 => Some(routes::VELOCITY),
        133 => Some(routes::KEY),
        _ => None,
    }
}

/// What a controller moves, and which one: "cutoff_oncc74", "pitchlfo_depthcc1", "cutoff_chanaft".
fn moved(name: &str) -> Option<(&str, i32)> {
    if let Some(what) = name.strip_suffix("chanaft") {
        return Some((what.trim_end_matches('_'), routes::PRESSURE));
    }
    let digits = name.len() - name.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let (what, n) = name.split_at(name.len() - digits);
    let what = what.strip_suffix("_oncc").or(what.strip_suffix("_cc")).or(what.strip_suffix("cc"))?;
    Some((what, controller(n)?))
}

impl Region {
    /// Its LFOs, its pitch envelope, and what's done to it by controllers and by how hard a key's hit.
    fn moves(&self, env: &Env) -> (ffi::prismo_sampler_motion, Vec<Route>) {
        let mut m = ffi::prismo_sampler_motion::default();
        let time = |k: &str| self.num(k, 0.0).clamp(0.0, 100.0);
        // The first three LFOs that are said anything of, by the start of their names.
        let mut lfos: Vec<&str> = vec![];
        let mut names: Vec<&String> = self.said.keys().collect();
        names.sort();
        for name in &names {
            let Some((lfo, _)) = name.split_once('_').filter(|(l, _)| is_lfo(l)) else { continue };
            if !lfos.contains(&lfo) && lfos.len() < m.lfo.len() {
                lfos.push(lfo);
            }
        }
        for (to, name) in m.lfo.iter_mut().zip(&lfos) {
            let n = |what: &str| self.num(&format!("{name}_{what}"), 0.0);
            let depth = n("depth");
            *to = ffi::prismo_sampler_lfo {
                wave: match self.get(&format!("{name}_wave")).and_then(num).map(|w| w as i32) {
                    Some(0) => routes::TRIANGLE,
                    Some(2..=5) => routes::BLOCKY,
                    Some(6 | 7) => routes::SAW,
                    _ => routes::SINE,
                },
                delay: n("delay").clamp(0.0, 100.0),
                fade: n("fade").clamp(0.0, 100.0),
                rate: n("freq").clamp(0.0, 200.0),
                pitch: (if *name == "pitchlfo" { depth } else { n("pitch") }) / 100.0,
                level: if *name == "amplfo" { depth } else { n("volume") + in_db(n("amplitude")) },
                cutoff: (if *name == "fillfo" { depth } else { n("cutoff") }) / 1200.0,
            };
        }
        m.penv_amount = self.num("pitcheg_depth", 0.0) / 100.0;
        (m.penv_delay, m.penv_attack) = (time("pitcheg_delay"), time("pitcheg_attack"));
        (m.penv_hold, m.penv_decay) = (time("pitcheg_hold"), time("pitcheg_decay"));
        m.penv_sustain = (self.num("pitcheg_sustain", 100.0) / 100.0).clamp(0.0, 1.0);
        m.penv_release = time("pitcheg_release");

        let mut all = vec![];
        for name in names {
            let v = self.num(name, 0.0);
            if let Some((what, from)) = moved(name) {
                let Some((to, amount)) = self.reaches(what, v, env, &lfos) else { continue };
                let curve = name.rsplit_once("cc").map_or(String::new(), |(_, n)| format!("{what}_curvecc{n}"));
                let mut r = route(from, to, amount);
                match self.get(&curve).and_then(num).map(|c| c as i32) {
                    Some(1) => r.both_ways = 1,
                    Some(2) => (r.lo, r.hi) = (1.0, 0.0),
                    Some(3) => (r.lo, r.hi, r.both_ways) = (1.0, 0.0, 1),
                    Some(4) => r.curve = routes::SQUARE,
                    Some(5) => r.curve = routes::POWER,
                    Some(6) => (r.lo, r.hi, r.curve) = (1.0, 0.0, routes::POWER),
                    _ => {}
                }
                all.push(r);
            } else if let Some((env_name, what)) = name.split_once("_vel2")
                && let Some((to, amount)) = self.reaches(&format!("{env_name}_{what}"), v, env, &lfos)
            {
                all.push(route(routes::VELOCITY, to, amount));
            }
        }
        if let Some(v) = self.get("pitch_veltrack").and_then(num) {
            all.push(route(routes::VELOCITY, routes::PITCH, v / 100.0));
        }
        self.when(&mut all);
        // The volume and expression pedals do what they do everywhere, unless they've another job here.
        for cc in [7, 11] {
            if !all.iter().any(|r| r.from == cc) {
                all.push(Route { curve: routes::SQUARE, ..route(cc, routes::GAIN, 1.0) });
            }
        }
        (m, all)
    }

    /// Where something that's added to goes in the sampler, and how far.
    fn reaches(&self, what: &str, v: f32, env: &Env, lfos: &[&str]) -> Option<(i32, f32)> {
        // Times are added to in seconds here, and doubled there.
        let longer = |t: f32| ((t + v).max(0.001) / t).log2();
        Some(match what {
            "tune" | "pitch" => (routes::PITCH, v / 100.0),
            "volume" | "gain" => (routes::LEVEL, v),
            "amplitude" => (routes::GAIN, v / 100.0),
            "pan" => (routes::PAN, v / 100.0),
            "cutoff" => (routes::CUTOFF, v / 1200.0),
            "resonance" => {
                let from = self.num("resonance", 0.0);
                (routes::RESONANCE, resonance(from + v) - resonance(from))
            }
            "ampeg_attack" => (routes::ATTACK, longer(env.attack)),
            "ampeg_hold" if env.hold > 0.0 => (routes::HOLD, longer(env.hold)),
            "ampeg_decay" => (routes::DECAY, longer(env.decay)),
            "ampeg_release" => (routes::RELEASE, longer(env.release)),
            "fileg_attack" => (routes::SWEEP_ATTACK, longer(env.sweep_attack)),
            "fileg_decay" => (routes::SWEEP_DECAY, longer(env.sweep_decay)),
            "fileg_release" => (routes::SWEEP_RELEASE, longer(env.sweep_release)),
            "fileg_depth" => (routes::SWEEP, v / 1200.0),
            "pitcheg_depth" => (routes::PITCH_ENV, v / 100.0),
            _ => {
                let (name, part) = what.split_once('_')?;
                let n = lfos.iter().position(|l| *l == name)? as i32;
                match (part, name) {
                    ("freq", _) => (routes::LFO_RATE + n, v),
                    ("pitch", _) | ("depth", "pitchlfo") => (routes::LFO_PITCH + n, v / 100.0),
                    ("volume", _) | ("depth", "amplfo") => (routes::LFO_LEVEL + n, v),
                    ("amplitude", _) => (routes::LFO_LEVEL + n, in_db(v)),
                    ("cutoff", _) | ("depth", "fillfo") => (routes::LFO_CUTOFF + n, v / 1200.0),
                    _ => return None,
                }
            }
        })
    }

    /// Where controllers have to be for it to be played, and where they fade it in and out.
    fn when(&self, all: &mut Vec<Route>) {
        const ENDS: [(&str, &str); 6] = [
            ("locc", "hicc"),
            ("on_locc", "on_hicc"),
            ("start_locc", "start_hicc"),
            ("lohdcc", "hihdcc"),
            ("on_lohdcc", "on_hihdcc"),
            ("start_lohdcc", "start_hihdcc"),
        ];
        let numbers = |a: &str, b: &str| {
            let mut n: Vec<&str> = self.said.keys().filter_map(|k| k.strip_prefix(a).or(k.strip_prefix(b))).collect();
            n.sort();
            n.dedup();
            n.into_iter().filter_map(|n| Some((n.to_string(), controller(n)?))).collect::<Vec<_>>()
        };
        let at = |k: &str, n: &str| self.get(&format!("{k}{n}")).and_then(num);
        for (a, b) in ENDS {
            // Halfway to the next of the 128 there are, so that it's the same whoever rounds it.
            let (whole, over) = if a.contains("hd") { (1.0, 1e-5) } else { (127.0, 0.5) };
            for (n, from) in numbers(a, b) {
                let (lo, hi) = (at(a, &n).unwrap_or(0.0), at(b, &n).unwrap_or(whole));
                let (lo, hi) = ((lo - over) / whole, (hi + over) / whole);
                all.push(Route { lo, hi, ..route(from, routes::PLAYS, 1.0) });
            }
        }
        let even = self.get("xf_cccurve") == Some("gain");
        let curve = if even { routes::LINEAR } else { routes::POWER };
        for (a, b, out) in [("xfin_locc", "xfin_hicc", false), ("xfout_locc", "xfout_hicc", true)] {
            for (n, from) in numbers(a, b) {
                let (lo, hi) = (at(a, &n).unwrap_or(0.0) / 127.0, at(b, &n).unwrap_or(127.0) / 127.0);
                if hi > lo {
                    let (lo, hi) = if out { (hi, lo) } else { (lo, hi) };
                    all.push(Route { lo, hi, curve, ..route(from, routes::GAIN, 1.0) });
                }
            }
        }
    }
}

fn is_lfo(name: &str) -> bool {
    ["pitchlfo", "amplfo", "fillfo"].contains(&name)
        || name.strip_prefix("lfo").is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}

/// So many percent more, in decibels.
fn in_db(percent: f32) -> f32 {
    20.0 * (1.0 + percent / 100.0).max(0.01).log10()
}

// ---- what's played

impl Region {
    fn get(&self, k: &str) -> Option<&str> {
        self.said.get(k).map(String::as_str)
    }
    fn num(&self, k: &str, plain: f32) -> f32 {
        self.get(k).and_then(num).unwrap_or(plain)
    }
    /// Whether it's played at all: when a key's pressed or let go of, or a pedal is.
    fn plays(&self) -> bool {
        let trigger = self.get("trigger").unwrap_or("attack");
        let after_another = |k: &String| k.starts_with("sw_down") || k.starts_with("sw_previous");
        ["attack", "first", "release", "release_key"].contains(&trigger)
            && self.get("end") != Some("-1")
            && !self.said.keys().any(after_another)
    }

    /// Whether it's a controller that plays it, not a key.
    fn by_pedal(&self) -> bool {
        self.said.keys().any(|k| k.starts_with("on_") || k.starts_with("start_"))
    }

    /// The key that switches to it.
    fn switch(&self) -> Option<i32> {
        self.get("sw_last").and_then(key)
    }
}

impl File {
    fn knob(&mut self, cc: i32, at: f32) {
        if (0..routes::PRESSURE).contains(&cc) {
            self.knobs.retain(|k| k.0 != cc);
            self.knobs.push((cc, at.clamp(0.0, 1.0)));
        }
    }

    /// Its ways of being played, each behind a key that switches to it: the one it begins with first.
    fn switches(&self) -> Vec<(i32, Option<String>)> {
        let mut all: Vec<(i32, Option<String>)> = vec![];
        let mut first = None;
        for r in self.regions.iter().filter(|r| r.plays()) {
            first = first.or(r.get("sw_default").and_then(key));
            let Some(k) = r.switch() else { continue };
            let label = r.get("sw_label").map(String::from);
            match all.iter_mut().find(|x| x.0 == k) {
                Some(x) => x.1 = x.1.take().or(label),
                None => all.push((k, label)),
            }
        }
        all.sort_by_key(|x| (Some(x.0) != first, x.0));
        all
    }
}

pub(super) fn contents(path: &Path) -> Result<Vec<Choice>, String> {
    let (file, _) = read(path, &Beside::new(path))?;
    if file.regions.is_empty() {
        return Err("it isn't an SFZ instrument, or there's nothing in it".into());
    }
    let name = super::stem(path);
    let all = file.switches();
    if all.len() < 2 {
        return Ok(vec![Choice { id: String::new(), name }]);
    }
    let called = |k: i32, label: Option<String>| label.unwrap_or_else(|| format!("switch {k}")).replace('·', "-");
    Ok(all
        .into_iter()
        .map(|(k, label)| Choice { id: k.to_string(), name: format!("{name} ({})", called(k, label)) })
        .collect())
}

/// The recordings it names, and the texts it's in.
pub(super) fn files(path: &Path) -> Vec<PathBuf> {
    let beside = Beside::new(path);
    let Ok((file, mut out)) = read(path, &beside) else { return vec![path.to_path_buf()] };
    let mut names: Vec<String> =
        file.regions.iter().filter_map(|r| Some(format!("{}{}", r.folder, r.get("sample")?))).collect();
    names.sort();
    names.dedup();
    out.extend(names.iter().filter_map(|n| beside.find(n)));
    out.sort();
    out.dedup();
    out
}

pub(super) fn parse(path: &Path, preset: &str) -> Result<Parsed, String> {
    let beside = Beside::new(path);
    let (file, _) = read(path, &beside)?;
    let switch = preset.trim().parse().ok().or_else(|| Some(file.switches().first()?.0));
    let mut out = Parsed::default();
    let mut found = HashMap::<String, Option<(PathBuf, Own)>>::new();
    let mut groups = Groups::default();
    for r in file.regions.iter().filter(|r| r.plays()) {
        if r.switch().is_some_and(|k| Some(k) != switch) {
            continue;
        }
        let Some(name) = r.get("sample").filter(|n| !n.is_empty() && *n != "*silence") else { continue };
        // (One that begins with a star is a tone it asks the player to make.)
        let at = found.entry(format!("{}{name}", r.folder)).or_insert_with_key(|n| {
            let p = if name.starts_with('*') { None } else { beside.find(n) }?;
            let own = own(&p);
            Some((p, own))
        });
        let Some((file_at, own)) = at else {
            out.missing += 1;
            continue;
        };
        if let Some(p) = place(r, file_at, *own, &mut groups) {
            out.random |= r.get("lorand").is_some() || r.get("hirand").is_some();
            out.places.push(p);
        }
    }
    out.knobs = file.knobs;
    let more = routes::opened(out.places.iter().map(|p| &p.routes), &out.knobs);
    out.knobs.extend(more);
    for p in &mut out.places {
        p.zone.choke_group = groups.cuts(p.zone.choke_group);
    }
    Ok(out)
}

/// Groups that cut each other off. The sampler has them cut each other both ways, so any that has to
/// do with another is one with it.
#[derive(Default)]
struct Groups {
    same: HashMap<i32, i32>,
    /// Those that something's cut off by: the rest are only ways of naming regions.
    cut: Vec<i32>,
}

impl Groups {
    fn of(&self, mut g: i32) -> i32 {
        while let Some(x) = self.same.get(&g) {
            g = *x;
        }
        g
    }
    /// Once all have been read: the group to cut, or none.
    fn cuts(&self, g: i32) -> i32 {
        let g = self.of(g);
        if self.cut.iter().any(|c| self.of(*c) == g) { g } else { 0 }
    }
    fn join(&mut self, a: i32, b: i32) -> i32 {
        let (a, b) = (self.of(a), self.of(b));
        if a != b {
            self.same.insert(a, b);
        }
        b
    }
}

fn place(r: &Region, file: &Path, own: Own, groups: &mut Groups) -> Option<Place> {
    let mut z = zone();
    let one = r.get("key").and_then(key);
    let end = |k: &str, plain: i32| r.get(k).and_then(key).unwrap_or(one.unwrap_or(plain));
    let (lo, hi) = (end("lokey", 0), end("hikey", 127));
    // (A pedal's noise is often put on no key at all.)
    let (lo, hi) = if r.by_pedal() { (0, 127) } else { (lo, hi) };
    if hi < 0 || lo > hi {
        return None;
    }
    let (lo, hi) = ((lo + r.up).max(0), (hi + r.up).min(127));
    let (soft, hard) = (r.num("lovel", 0.0) as i32, r.num("hivel", 127.0) as i32);
    if lo > hi || soft > hard {
        return None;
    }
    (z.key_lo, z.key_hi) = (lo as f32, hi as f32);
    (z.vel_lo, z.vel_hi) = strength(soft, hard);
    // Where it fades in and out, over keys and over how hard they're hit.
    let shift = r.up as f32;
    let k = |n: &str| r.get(n).and_then(key).map(|k| k as f32 + shift);
    fade(
        (k("xfin_lokey"), k("xfin_hikey")),
        (k("xfout_lokey"), k("xfout_hikey")),
        [&mut z.key_lo, &mut z.key_hi, &mut z.key_fade_lo, &mut z.key_fade_hi],
    );
    let v = |n: &str| r.get(n).and_then(num).map(|v| v / 127.0);
    fade(
        (v("xfin_lovel"), v("xfin_hivel")),
        (v("xfout_lovel"), v("xfout_hivel")),
        [&mut z.vel_lo, &mut z.vel_hi, &mut z.vel_fade_lo, &mut z.vel_fade_hi],
    );
    if z.key_lo > z.key_hi || z.vel_lo > z.vel_hi {
        return None;
    }

    z.root = match r.get("pitch_keycenter") {
        Some("sample") => own.root.unwrap_or(60.0),
        Some(c) => key(c).unwrap_or(60) as f32,
        None => one.unwrap_or(60) as f32,
    } + shift;
    z.key_track = r.num("pitch_keytrack", 100.0) / 100.0;
    z.tune = r.num("transpose", 0.0) + r.num("tune", 0.0) / 100.0;
    let levels = ["volume", "group_volume", "master_volume", "global_volume"];
    z.gain_db = levels.iter().map(|k| r.num(k, 0.0)).sum();
    let times = r.num("amplitude", 100.0).max(0.0) / 100.0;
    z.gain_db = (z.gain_db + 20.0 * times.max(1e-6).log10()).clamp(-96.0, 24.0);
    z.pan = (r.num("pan", 0.0) / 100.0).clamp(-1.0, 1.0);

    let frame = |k: &str| r.get(k).and_then(|v| v.trim().parse::<f64>().ok()).map(|v| v.clamp(0.0, 2e9) as i32);
    z.start = frame("offset").unwrap_or(0);
    z.end = frame("end").map_or(0, |e| e + 1);
    let by_pedal = r.by_pedal();
    let let_go = !by_pedal && r.get("trigger").is_some_and(|t| t.starts_with("release"));
    let round = own.round;
    z.loop_start = frame("loop_start").or(round.map(|r| r.0)).unwrap_or(0);
    z.loop_end = frame("loop_end").or(round.map(|r| r.1)).map_or(0, |e| e + 1);
    let mode = r.get("loop_mode").unwrap_or(if round.is_some() { "loop_continuous" } else { "no_loop" });
    z.loop_mode = match mode {
        // Nothing would ever stop it.
        _ if let_go || by_pedal => 0,
        "loop_continuous" if r.get("loop_type") == Some("alternate") => 2,
        "loop_continuous" => 1,
        "loop_sustain" => 3,
        _ => 0,
    };
    z.one_shot = (mode == "one_shot" || by_pedal) as i32;
    if by_pedal {
        z.trigger = ffi::PRISMO_SAMPLER_TRIGGER_CONTROL;
    }
    if let_go {
        z.trigger = 1;
        z.release_decay_db = r.num("rt_decay", 0.0).max(0.0);
    }

    // Turns: each key's are its own, or two held together would always get the same ones.
    let turns = r.num("seq_length", 1.0) as i32;
    if turns > 1 {
        z.rr_group = 1 + lo % 127 + 127 * (turns % 2);
        z.rr_slot = (r.num("seq_position", 1.0) as i32).clamp(1, turns);
    } else if r.get("lorand").is_some() || r.get("hirand").is_some() {
        z.rr_group = 1 + lo % 127;
        z.rr_slot = 1 + (r.num("lorand", 0.0).clamp(0.0, 1.0) * 1000.0) as i32;
    }
    let group = |k: &str| r.get(k).and_then(num).map(|g| g as i32).filter(|g| *g != 0);
    if let Some(by) = group("off_by") {
        if !groups.cut.contains(&by) {
            groups.cut.push(by);
        }
        z.choke_group = group("group").map_or(by, |g| groups.join(g, by));
    } else if let Some(g) = group("group") {
        z.choke_group = g;
    }

    let filter = match r.get("fil_type").unwrap_or("lpf_2p") {
        t if t.starts_with("lpf") => LOW_PASS,
        t if t.starts_with("hpf") => HIGH_PASS,
        t if t.starts_with("bpf") => BAND_PASS,
        t if t.starts_with("brf") => NOTCH,
        _ => 0.0,
    };
    let filter = if r.num("cutoff", 0.0) > 0.0 { filter } else { 0.0 };
    // How hard a key's hit adds to it from the bottom, where the sampler takes away from the top.
    let by_hit = r.num("fil_veltrack", 0.0) / 1200.0;
    let cutoff = r.num("cutoff", OPEN) * 2f32.powf(by_hit.clamp(0.0, 10.0));
    let time = |k: &str, plain: f32| r.num(k, plain).clamp(0.0, 100.0);
    let part = |k: &str, plain: f32| (r.num(k, plain) / 100.0).clamp(0.0, 1.0);
    let plain = Env::default();
    let env = Env {
        delay: time("delay", 0.0) + time("ampeg_delay", 0.0),
        attack: time("ampeg_attack", 0.0).max(0.001),
        hold: time("ampeg_hold", 0.0),
        decay: time("ampeg_decay", 0.0).max(0.001),
        sustain: part("ampeg_sustain", 100.0),
        release: time("ampeg_release", 0.0).max(plain.release),
        vel_amp: part("amp_veltrack", 100.0),
        filter,
        cutoff: if filter > 0.0 { cutoff.clamp(20.0, OPEN) } else { OPEN },
        resonance: resonance(r.num("resonance", 0.0)),
        vel_cutoff: if filter > 0.0 { by_hit.max(0.0) } else { 0.0 },
        key_track: if filter > 0.0 { (r.num("fil_keytrack", 0.0) / 100.0).clamp(0.0, 1.0) } else { 0.0 },
        sweep: if filter > 0.0 { (r.num("fileg_depth", 0.0) / 1200.0).clamp(-8.0, 8.0) } else { 0.0 },
        sweep_attack: (time("fileg_delay", 0.0) + time("fileg_attack", 0.0)).max(0.001),
        sweep_decay: (time("fileg_hold", 0.0) + time("fileg_decay", 0.0)).max(0.001),
        sweep_sustain: part("fileg_sustain", 100.0),
        sweep_release: time("fileg_release", 0.0).max(plain.sweep_release),
    };
    let (motion, mut routes) = r.moves(&env);
    if by_hit < 0.0 {
        routes.push(route(routes::VELOCITY, routes::CUTOFF, by_hit.max(-10.0)));
    }
    if filter == 0.0 {
        routes.retain(|r| !routes::filters(std::slice::from_ref(r)));
    }
    let source = Source::File(file.to_path_buf());
    Some(Place { source, zone: z, env, fade: r.num("loop_crossfade", 0.0).max(0.0), motion, routes })
}

/// A side that fades in from one place to another begins at the first and takes till the second.
fn fade(fin: (Option<f32>, Option<f32>), out: (Option<f32>, Option<f32>), [lo, hi, over_lo, over_hi]: [&mut f32; 4]) {
    if let (Some(a), Some(b)) = fin
        && b > a
        && b > *lo
    {
        *lo = lo.max(a);
        *over_lo = b - *lo;
    }
    if let (Some(a), Some(b)) = out
        && b > a
        && a < *hi
    {
        *hi = hi.min(b);
        *over_hi = *hi - a;
    }
}
