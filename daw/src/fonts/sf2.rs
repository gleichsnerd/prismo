// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! SoundFonts: many sounds in one file, their recordings among them. A preset is some
//! instruments, an instrument some samples, and each step says more of how they're played (the
//! SoundFont 2.04 specification; the numbers below are its generators). An .sf3 is the same with
//! its recordings packed as Ogg Vorbis.

use std::path::Path;

use crate::ffi;

use super::routes::{self, Route, route};
use super::{Choice, Env, LOW_PASS, OPEN, Parsed, Place, Raw, Source, resonance, strength, zone};

const START: u16 = 0;
const END: u16 = 1;
const LOOP: u16 = 2;
const LOOP_END: u16 = 3;
const START_COARSE: u16 = 4;
/// How far the first LFO moves the pitch, the second does, and the filter's envelope does.
const WOBBLE: u16 = 5;
const VIBRATO: u16 = 6;
const PITCH_SWEEP: u16 = 7;
const CUTOFF: u16 = 8;
const RESONANCE: u16 = 9;
const WOBBLE_CUTOFF: u16 = 10;
const SWEEP: u16 = 11;
const END_COARSE: u16 = 12;
const TREMOLO: u16 = 13;
const PAN: u16 = 17;
/// The first LFO's delay and rate, and then the second's.
const LFOS: u16 = 21;
/// The filter's envelope: delay, attack, hold, decay, sustain, release from here; and the loudness's.
const SWEEP_ENV: u16 = 25;
const ENV: u16 = 33;
const HOLD_BY_KEY: u16 = 39;
const DECAY_BY_KEY: u16 = 40;
const INSTRUMENT: u16 = 41;
const KEYS: u16 = 43;
const STRENGTHS: u16 = 44;
const LOOP_COARSE: u16 = 45;
const KEY_IS: u16 = 46;
const QUIETER: u16 = 48;
const LOOP_END_COARSE: u16 = 50;
const COARSE: u16 = 51;
const FINE: u16 = 52;
const SAMPLE: u16 = 53;
const MODE: u16 = 54;
const SCALE: u16 = 56;
const CHOKE: u16 = 57;
const ROOT: u16 = 58;
const MANY: usize = 61;

/// What a preset can't say: it's for the instrument alone.
const NOT_IN_A_PRESET: [u16; 13] =
    [START, END, LOOP, LOOP_END, START_COARSE, END_COARSE, LOOP_COARSE, LOOP_END_COARSE, KEY_IS, 47, MODE, CHOKE, ROOT];

/// What's said of a zone, by generator.
type Said = [Option<i16>; MANY];

/// A modulator: what it's from, where it goes, how much, and a second one it's multiplied by.
#[derive(Clone, Copy, PartialEq)]
struct Mod {
    from: u16,
    to: u16,
    amount: i16,
    by: u16,
    bent: u16,
}

impl Mod {
    /// Two of these are one, and the nearer to the sample is the one that's heeded.
    fn same(&self, o: &Mod) -> bool {
        (self.from, self.to, self.by, self.bent) == (o.from, o.to, o.by, o.bent)
    }
}

/// How hard a key's hit makes it louder.
const HIT: Mod = Mod { from: 0x502, to: QUIETER, amount: 960, by: 0, bent: 0 };
/// What every instrument has unless it says otherwise: that, the wheel's vibrato and pressure's, and the
/// volume and expression pedals. (The balance and the pitch wheel are the track's. Being hit softly
/// making it darker is in the specification too, but what fonts are made with leaves that out.)
const PLAIN: [Mod; 5] = [
    HIT,
    Mod { from: 0x81, to: VIBRATO, amount: 50, by: 0, bent: 0 },
    Mod { from: 0x0d, to: VIBRATO, amount: 50, by: 0, bent: 0 },
    Mod { from: 0x587, to: QUIETER, amount: 960, by: 0, bent: 0 },
    Mod { from: 0x58b, to: QUIETER, amount: 960, by: 0, bent: 0 },
];

/// A zone of a preset or an instrument.
struct Zone {
    said: Said,
    mods: Vec<Mod>,
}

/// A modulator's source: which it is, whether it goes from most to least, and both ways, and its curve.
fn source(x: u16) -> Option<(i32, bool, bool, i32)> {
    let n = (x & 0x7f) as i32;
    let from = match (x & 0x80 != 0, n) {
        (true, 0..=119) => n,
        (false, 0) => routes::NOTHING,
        (false, 2) => routes::VELOCITY,
        (false, 3) => routes::KEY,
        (false, 10 | 13) => routes::PRESSURE,
        _ => return None,
    };
    let curve = (x >> 10) as i32;
    (curve < 4).then_some((from, x & 0x100 != 0, x & 0x200 != 0, curve))
}

struct Head {
    name: String,
    start: usize,
    end: usize,
    loop_start: usize,
    loop_end: usize,
    rate: u32,
    root: u8,
    cents: i8,
    link: usize,
    kind: u16,
}

const PACKED: u16 = 0x10;
const IN_ROM: u16 = 0x8000;

#[derive(Clone, Copy, Default)]
struct Chunk {
    at: usize,
    len: usize,
}

/// A SoundFont, open. Its tables are read where they lie.
pub(super) struct Font {
    map: memmap2::Mmap,
    phdr: Chunk,
    pbag: Chunk,
    pmod: Chunk,
    pgen: Chunk,
    inst: Chunk,
    ibag: Chunk,
    imod: Chunk,
    igen: Chunk,
    shdr: Chunk,
    smpl: Chunk,
    sm24: Chunk,
}

/// The modulators of one level with those of the next in, which come before their like.
fn over(all: &[Mod], more: Vec<Mod>) -> Vec<Mod> {
    all.iter().filter(|m| !more.iter().any(|x| x.same(m))).copied().chain(more.iter().copied()).collect()
}

impl Mod {
    /// As the sampler has them. `rings` is the filter's resonance in dB, and `rates` the LFOs'.
    fn routes(&self, rings: f32, rates: [f32; 2]) -> Vec<Route> {
        let (Some(mut a), Some(mut b)) = (source(self.from), source(self.by)) else { return vec![] };
        // Only one of the two can have a curve: the other's as it comes.
        let as_it_comes = |s: &(i32, bool, bool, i32)| (s.1, s.2, s.3) == (false, false, routes::LINEAR);
        if !as_it_comes(&b) {
            (a, b) = (b, a);
        }
        if !as_it_comes(&b) || self.bent != 0 || self.amount == 0 {
            return vec![];
        }
        let x = self.amount as f32;
        let faster = |n: usize| rates[n] * (2f32.powf(x.clamp(-12000.0, 12000.0) / 1200.0) - 1.0);
        let doubled = x / 1200.0;
        let to = match self.to {
            WOBBLE => vec![(routes::LFO_PITCH, x / 100.0)],
            VIBRATO => vec![(routes::LFO_PITCH + 1, x / 100.0)],
            PITCH_SWEEP => vec![(routes::PITCH_ENV, x / 100.0)],
            CUTOFF => vec![(routes::CUTOFF, doubled)],
            RESONANCE => {
                let x = x.max(-10.0 * rings.max(0.0));
                vec![(routes::RESONANCE, resonance(rings + x / 10.0) - resonance(rings)), (routes::LEVEL, -x / 20.0)]
            }
            WOBBLE_CUTOFF => vec![(routes::LFO_CUTOFF, doubled)],
            SWEEP => vec![(routes::SWEEP, doubled)],
            TREMOLO => vec![(routes::LFO_LEVEL, x / 10.0)],
            PAN => vec![(routes::PAN, x / 500.0)],
            22 => vec![(routes::LFO_RATE, faster(0))],
            24 => vec![(routes::LFO_RATE + 1, faster(1))],
            26 => vec![(routes::SWEEP_ATTACK, doubled)],
            28 => vec![(routes::SWEEP_DECAY, doubled)],
            30 => vec![(routes::SWEEP_RELEASE, doubled)],
            34 => vec![(routes::ATTACK, doubled)],
            35 => vec![(routes::HOLD, doubled)],
            36 => vec![(routes::DECAY, doubled)],
            38 => vec![(routes::RELEASE, doubled)],
            QUIETER => vec![(routes::LEVEL, -x / 10.0)],
            COARSE => vec![(routes::PITCH, x)],
            FINE => vec![(routes::PITCH, x / 100.0)],
            _ => vec![],
        };
        let (lo, mut hi) = if a.1 { (1.0, 0.0) } else { (0.0, 1.0) };
        if self.to == RESONANCE && x < 0.0 && a.3 == routes::LINEAR && !a.2 {
            // It can't ring less than not at all: that's as far as it goes.
            hi = lo + (hi - lo) * (rings / (-x / 10.0)).clamp(0.01, 1.0);
        }
        let whole =
            |(to, amount)| Route { lo, hi, curve: a.3, both_ways: a.2 as i32, by: b.0, ..route(a.0, to, amount) };
        to.into_iter().map(whole).collect()
    }
}

const DAMAGED: &str = "the SoundFont is damaged";

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}

fn text(b: &[u8]) -> String {
    let b = b.split(|c| *c == 0).next().unwrap_or(b);
    // Most are plain; some are written as Windows has it.
    let s = std::str::from_utf8(b).map(String::from).unwrap_or_else(|_| b.iter().map(|c| *c as char).collect());
    s.chars().map(|c| if c.is_control() || c == '·' { ' ' } else { c }).collect::<String>().trim().to_string()
}

/// The time a number stands for, in seconds.
fn seconds(cents: f32) -> f32 {
    if cents <= -11950.0 { 0.0 } else { 2f32.powf(cents.min(8000.0) / 1200.0) }
}

/// Where two ranges, each a low byte and a high one, meet.
fn meet(a: Option<i16>, b: Option<i16>) -> Option<(i32, i32)> {
    let mut r = (0, 127);
    for x in [a, b].into_iter().flatten() {
        let [lo, hi] = x.to_le_bytes();
        r = (r.0.max(lo as i32), r.1.min(hi as i32));
    }
    (r.0 <= r.1).then_some(r)
}

impl Font {
    pub fn open(path: &Path) -> Result<Font, String> {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let map = unsafe { memmap2::Mmap::map(&file) }.map_err(|e| e.to_string())?;
        if map.len() < 12 || &map[..4] != b"RIFF" || &map[8..12] != b"sfbk" {
            return Err("it isn't a SoundFont".into());
        }
        let none = Chunk::default();
        let mut f = Font {
            map,
            phdr: none,
            pbag: none,
            pmod: none,
            pgen: none,
            inst: none,
            ibag: none,
            imod: none,
            igen: none,
            shdr: none,
            smpl: none,
            sm24: none,
        };
        f.walk(12, f.map.len(), true);
        if [f.phdr, f.pbag, f.pgen, f.inst, f.ibag, f.igen, f.shdr, f.smpl].iter().any(|c| c.len == 0) {
            return Err("the SoundFont is incomplete".into());
        }
        Ok(f)
    }

    /// The tables are one list deep.
    fn walk(&mut self, mut at: usize, end: usize, lists: bool) {
        while at + 8 <= end {
            let len = u32_at(&self.map, at + 4);
            let name: [u8; 4] = self.map[at..at + 4].try_into().unwrap();
            if lists && &name == b"LIST" {
                self.walk(at + 12, end.min((at + 8).saturating_add(len)), false);
            }
            let c = Chunk { at: at + 8, len: len.min(self.map.len() - at - 8) };
            match &name {
                b"phdr" => self.phdr = c,
                b"pbag" => self.pbag = c,
                b"pmod" => self.pmod = c,
                b"pgen" => self.pgen = c,
                b"inst" => self.inst = c,
                b"ibag" => self.ibag = c,
                b"imod" => self.imod = c,
                b"igen" => self.igen = c,
                b"shdr" => self.shdr = c,
                b"smpl" => self.smpl = c,
                b"sm24" => self.sm24 = c,
                _ => {}
            }
            at = at.saturating_add(8).saturating_add(len);
            // An odd one has a byte after it to make it even, but some programs leave it out.
            let left_out = lists && at.checked_add(4).and_then(|e| self.map.get(at..e)) == Some(b"LIST");
            at = at.saturating_add(if left_out { 0 } else { len & 1 });
        }
    }

    /// A row of one of the tables.
    fn row(&self, c: Chunk, size: usize, i: usize) -> Result<&[u8], String> {
        let from = i.checked_mul(size).filter(|f| f + size <= c.len).ok_or(DAMAGED)?;
        Ok(&self.map[c.at + from..c.at + from + size])
    }

    /// How many presets there are. (The last row is a full stop.)
    fn count(&self) -> usize {
        (self.phdr.len / 38).saturating_sub(1)
    }

    /// Its program, its bank and the first of its zones.
    fn preset(&self, i: usize) -> Result<(u16, u16, usize), String> {
        let r = self.row(self.phdr, 38, i)?;
        Ok((u16_at(r, 20), u16_at(r, 22), u16_at(r, 24) as usize))
    }

    pub fn presets(&self) -> Vec<Choice> {
        let mut all = vec![];
        for i in 0..self.count() {
            let (Ok(r), Ok((program, bank, _))) = (self.row(self.phdr, 38, i), self.preset(i)) else { continue };
            let id = format!("{bank}:{program}");
            let name = text(&r[..20]);
            let name = if name.is_empty() { id.clone() } else { name };
            all.push(((bank, program), Choice { id, name }));
        }
        all.sort_by_key(|x| x.0);
        // One that's hidden behind another with its number can't be asked for.
        all.dedup_by_key(|x| x.0);
        all.into_iter().map(|x| x.1).collect()
    }

    fn head(&self, i: usize) -> Result<Head, String> {
        let r = self.row(self.shdr, 46, i)?;
        Ok(Head {
            name: text(&r[..20]),
            start: u32_at(r, 20),
            end: u32_at(r, 24),
            loop_start: u32_at(r, 28),
            loop_end: u32_at(r, 32),
            rate: u32_at(r, 36) as u32,
            root: r[40],
            cents: r[41] as i8,
            link: u16_at(r, 42) as usize,
            kind: u16_at(r, 44),
        })
    }

    /// The zones from one bag to another, with what's said for all of them put in.
    fn zones(&self, [bags, gens, mods]: [Chunk; 3], from: usize, to: usize, last: u16) -> Result<Vec<Zone>, String> {
        let (mut out, mut common, mut common_mods) = (vec![], [None; MANY], vec![]);
        for i in from..to {
            let first = u16_at(self.row(bags, 4, i)?, 0) as usize;
            let end = u16_at(self.row(bags, 4, i + 1)?, 0) as usize;
            let mut said = common;
            said[last as usize] = None;
            for g in first..end {
                let r = self.row(gens, 4, g)?;
                if let Some(x) = said.get_mut(u16_at(r, 0) as usize) {
                    *x = Some(u16_at(r, 2) as i16);
                }
            }
            let own = self.mods(mods, u16_at(self.row(bags, 4, i)?, 2), u16_at(self.row(bags, 4, i + 1)?, 2));
            if said[last as usize].is_some() {
                out.push(Zone { said, mods: over(&common_mods, own) });
            } else if i == from {
                (common, common_mods) = (said, own);
            }
        }
        Ok(out)
    }

    /// Modulators from one to another. A font without them, or with some that are damaged, does without.
    fn mods(&self, all: Chunk, from: u16, to: u16) -> Vec<Mod> {
        let mut out: Vec<Mod> = vec![];
        for r in (from..to).map_while(|i| self.row(all, 10, i as usize).ok()) {
            let n = |at| u16_at(r, at);
            let m = Mod { from: n(0), to: n(2), amount: n(4) as i16, by: n(6), bent: n(8) };
            out.retain(|x| !x.same(&m));
            out.push(m);
        }
        out
    }

    pub fn parse(&self, preset: &str) -> Result<Parsed, String> {
        let is = |i: &usize| self.preset(*i).is_ok_and(|(program, bank, _)| format!("{bank}:{program}") == preset);
        let i = (0..self.count()).find(is).ok_or("that sound isn't in the SoundFont")?;
        let mut out = Parsed::default();
        for p in self.zones([self.pbag, self.pgen, self.pmod], self.preset(i)?.2, self.preset(i + 1)?.2, INSTRUMENT)? {
            let n = p.said[INSTRUMENT as usize].unwrap_or(0) as u16 as usize;
            let first = |i| Ok::<_, String>(u16_at(self.row(self.inst, 22, i)?, 20) as usize);
            for z in self.zones([self.ibag, self.igen, self.imod], first(n)?, first(n + 1)?, SAMPLE)? {
                let keys = meet(p.said[KEYS as usize], z.said[KEYS as usize]);
                let hits = meet(p.said[STRENGTHS as usize], z.said[STRENGTHS as usize]);
                let (Some(keys), Some(hits)) = (keys, hits) else { continue };
                if out.places.len() > 4 * crate::ffi::PRISMO_SAMPLER_MAX_ZONES {
                    return Err(DAMAGED.into());
                }
                match self.place(&p, &z, keys, hits)? {
                    Some(x) => out.places.push(x),
                    None => out.missing += 1,
                }
            }
        }
        self.pair(&mut out.places);
        out.knobs = routes::opened(out.places.iter().map(|p| &p.routes), &[]);
        Ok(out)
    }

    fn place(
        &self,
        preset: &Zone,
        instrument: &Zone,
        keys: (i32, i32),
        hits: (i32, i32),
    ) -> Result<Option<Place>, String> {
        let (p, z) = (&preset.said, &instrument.said);
        // The instrument's, or what it is if nobody says; and what the preset adds.
        let get = |g: u16, plain: i32| {
            let more = if NOT_IN_A_PRESET.contains(&g) { None } else { p[g as usize] };
            (z[g as usize].map_or(plain, |x| x as i32) + more.map_or(0, |x| x as i32)) as f32
        };
        let own = |g: u16| z[g as usize].map(|x| x as i64);
        let far = |fine: u16, coarse: u16| own(fine).unwrap_or(0) + 32768 * own(coarse).unwrap_or(0);

        let id = own(SAMPLE).unwrap_or(0) as u16 as usize;
        let h = self.head(id)?;
        if h.kind & IN_ROM != 0 || h.end <= h.start || h.rate == 0 {
            return Ok(None);
        }
        // An .sf3's loop is counted from its own start, and how long it is is known once it's unpacked.
        let packed = h.kind & PACKED != 0;
        let base = if packed { 0 } else { h.start as i64 };
        let frame = |x: i64| x.clamp(0, i32::MAX as i64) as i32;
        let mut to = zone();
        to.start = frame(far(START, START_COARSE));
        to.end = if packed { 0 } else { frame((h.end - h.start) as i64 + far(END, END_COARSE)) };
        to.loop_start = frame(h.loop_start as i64 - base + far(LOOP, LOOP_COARSE));
        to.loop_end = frame(h.loop_end as i64 - base + far(LOOP_END, LOOP_END_COARSE));
        to.loop_mode = match own(MODE).unwrap_or(0) & 3 {
            _ if to.loop_end - to.loop_start <= 1 => 0,
            1 => 1,
            3 => 3,
            _ => 0,
        };
        (to.key_lo, to.key_hi) = (keys.0 as f32, keys.1 as f32);
        (to.vel_lo, to.vel_hi) = strength(hits.0, hits.1);
        to.root = match own(ROOT) {
            Some(r @ 0..=127) => r as f32,
            _ if h.root <= 127 => h.root as f32,
            _ => 60.0,
        };
        to.key_track = get(SCALE, 100) / 100.0;
        to.tune = get(COARSE, 0) + (get(FINE, 0) + h.cents as f32) / 100.0;
        if let Some(k @ 0..=127) = own(KEY_IS) {
            // Every key plays it as if it were this one.
            to.tune += (k as f32 - to.root) * to.key_track;
            to.key_track = 0.0;
        }
        // It's said in hundredths of a bel, but what the first cards did, and so what every font is
        // made for, is four tenths of that.
        to.gain_db = -0.04 * get(QUIETER, 0);
        // A filter that rings is turned down for it, by half of what it adds at its corner.
        to.gain_db -= get(RESONANCE, 0).clamp(0.0, 960.0) / 20.0;
        // As loud wherever it is between the two: the sampler turns one side down, so the rest is its level.
        let turn = (get(PAN, 0).clamp(-500.0, 500.0) / 1000.0 + 0.5) * std::f32::consts::FRAC_PI_2;
        let (l, r) = (turn.cos(), turn.sin());
        to.pan = if l > r { r / l - 1.0 } else { 1.0 - l / r };
        to.gain_db += 20.0 * l.max(r).log10();
        to.choke_group = own(CHOKE).unwrap_or(0).max(0) as i32;

        // How long a note's held and dies away can go by its key: as it is in the middle of these.
        let mid = 60.0 - (keys.0 + keys.1) as f32 / 2.0;
        let time = |at: u16| seconds(get(at, -12000));
        let kept = |at: u16| 1.0 - (get(at, 0) / 1000.0).clamp(0.0, 1.0);
        let by_key = |at: u16, by: u16| {
            let t = get(at, -12000);
            if t <= -11950.0 { 0.0 } else { seconds(t + get(by, 0) * mid) }
        };
        // What the preset's modulators say is besides what the instrument's do.
        let mut mods = over(&PLAIN, instrument.mods.clone());
        mods.extend(&preset.mods);
        let plain_hit = mods.iter().filter(|m| m.same(&HIT)).map(|m| m.amount as i32).sum::<i32>() == 960;
        if plain_hit {
            // The sampler's own control for it does that, and can be turned.
            mods.retain(|m| !m.same(&HIT));
        }
        let rings = get(RESONANCE, 0) / 10.0;
        let rate = |n: u16| 8.176 * 2f32.powf(get(LFOS + 2 * n + 1, 0).clamp(-16000.0, 4500.0) / 1200.0);
        let routes: Vec<Route> = mods.iter().flat_map(|m| m.routes(rings, [rate(0), rate(1)])).collect();
        let cutoff = get(CUTOFF, 13500);
        let sweep = get(SWEEP, 0) / 1200.0;
        let filtered = cutoff < 13500.0 || sweep != 0.0 || get(WOBBLE_CUTOFF, 0) != 0.0 || routes::filters(&routes);
        // Theirs count to 100 dB down, the sampler's to 60.
        const TO_60: f32 = 0.6;
        // The filter's falls in a straight line, where the sampler's has most of its fall at first: as much
        // time for it as leaves it open for as long on the whole.
        const STRAIGHT: f32 = 3.5;
        // And it rises most of the way at once, where the sampler's takes all of its time.
        const EARLY: f32 = 0.36;
        let sweep_rest = kept(SWEEP_ENV + 4);
        let env = Env {
            delay: time(ENV),
            attack: time(ENV + 1).max(0.001),
            hold: by_key(ENV + 2, HOLD_BY_KEY),
            decay: (TO_60 * by_key(ENV + 3, DECAY_BY_KEY)).max(0.001),
            sustain: match get(ENV + 4, 0) {
                // (Down there it's silence.)
                x if x >= 960.0 => 0.0,
                x => 10f32.powf(-x.max(0.0) / 200.0),
            },
            release: (TO_60 * time(ENV + 5)).max(0.01),
            vel_amp: if plain_hit { 1.0 } else { 0.0 },
            filter: if filtered { LOW_PASS } else { 0.0 },
            cutoff: if filtered { (8.176 * 2f32.powf(cutoff / 1200.0)).clamp(20.0, OPEN) } else { OPEN },
            resonance: resonance(get(RESONANCE, 0) / 10.0),
            sweep,
            sweep_attack: (time(SWEEP_ENV) + EARLY * time(SWEEP_ENV + 1)).max(0.001),
            sweep_decay: (time(SWEEP_ENV + 2) + STRAIGHT * (1.0 - sweep_rest) * time(SWEEP_ENV + 3)).max(0.001),
            sweep_sustain: sweep_rest,
            sweep_release: (STRAIGHT * sweep_rest * time(SWEEP_ENV + 5)).max(0.01),
            ..Env::default()
        };
        let lfo = |n: u16, pitch: u16| ffi::prismo_sampler_lfo {
            wave: routes::TRIANGLE,
            delay: time(LFOS + 2 * n),
            rate: rate(n),
            pitch: get(pitch, 0) / 100.0,
            ..Default::default()
        };
        let (mut first, second) = (lfo(0, WOBBLE), lfo(1, VIBRATO));
        first.level = get(TREMOLO, 0) / 10.0;
        first.cutoff = get(WOBBLE_CUTOFF, 0) / 1200.0;
        let motion = ffi::prismo_sampler_motion {
            lfo: [first, second, Default::default()],
            penv_amount: get(PITCH_SWEEP, 0) / 100.0,
            penv_delay: time(SWEEP_ENV),
            penv_attack: EARLY * time(SWEEP_ENV + 1),
            penv_hold: time(SWEEP_ENV + 2),
            penv_decay: (STRAIGHT * (1.0 - sweep_rest) * time(SWEEP_ENV + 3)).max(0.001),
            penv_sustain: sweep_rest,
            penv_release: env.sweep_release,
        };
        Ok(Some(Place { source: Source::Inside(id, None), zone: to, env, fade: 0.0, motion, routes }))
    }

    /// A left and a right that go together become one in stereo: half the work to play.
    fn pair(&self, places: &mut Vec<Place>) {
        let mut gone = vec![false; places.len()];
        for i in 0..places.len() {
            let Source::Inside(a, None) = places[i].source else { continue };
            let Ok(h) = self.head(a) else { continue };
            if gone[i] || places[i].zone.pan.abs() < 0.999 || h.kind & 6 == 0 || h.kind & PACKED != 0 {
                continue;
            }
            let goes = |j: &usize| {
                let (x, y) = (&places[i], &places[*j]);
                let mut z = y.zone;
                z.pan = x.zone.pan;
                let other = self
                    .head(h.link)
                    .is_ok_and(|o| o.rate == h.rate && o.end.checked_sub(o.start) == Some(h.end - h.start));
                !gone[*j]
                    && y.source == Source::Inside(h.link, None)
                    && y.zone.pan == -x.zone.pan
                    && z == x.zone
                    && y.env == x.env
                    && y.motion == x.motion
                    && y.routes == x.routes
                    && other
            };
            let Some(j) = (i + 1..places.len()).find(goes) else { continue };
            let (left, right) = if places[i].zone.pan < 0.0 { (a, h.link) } else { (h.link, a) };
            places[i].source = Source::Inside(left, Some(right));
            places[i].zone.pan = 0.0;
            gone[j] = true;
        }
        let mut gone = gone.into_iter();
        places.retain(|_| !gone.next().unwrap_or(false));
    }

    /// About how many numbers a recording is.
    pub fn size(&self, s: &Source) -> usize {
        let Source::Inside(a, b) = s else { return 0 };
        let one = |i: usize| {
            self.head(i).map_or(0, |h| (h.end.saturating_sub(h.start)) * if h.kind & PACKED != 0 { 12 } else { 1 })
        };
        one(*a) + b.map_or(0, one)
    }

    pub fn sound(&self, s: &Source) -> Result<Raw, String> {
        let Source::Inside(a, b) = *s else { return Err("it isn't in the SoundFont".into()) };
        let left = self.mono(a)?;
        let Some(b) = b else { return Ok(left) };
        let right = self.mono(b)?;
        let data = left.data.iter().zip(&right.data).flat_map(|(l, r)| [*l, *r]).collect();
        Ok(Raw { data, channels: 2, rate: left.rate })
    }

    fn mono(&self, i: usize) -> Result<Raw, String> {
        let h = self.head(i)?;
        let all = &self.map[self.smpl.at..self.smpl.at + self.smpl.len];
        if h.kind & PACKED != 0 {
            let packed = all.get(h.start..h.end.min(all.len())).ok_or(DAMAGED)?.to_vec();
            let (data, channels, rate) = crate::pool::decode(Box::new(std::io::Cursor::new(packed)), Some("ogg"))
                .map_err(|e| format!("{}: {e}", h.name))?;
            return Ok(Raw { data, channels, rate });
        }
        let end = h.end.min(all.len() / 2);
        let words = all.get(h.start.saturating_mul(2)..end * 2).ok_or(DAMAGED)?;
        // The last eight bits of each, if they're there, are in a table of their own.
        let fine = &self.map[self.sm24.at..self.sm24.at + self.sm24.len];
        let fine = if fine.len() >= all.len() / 2 { fine.get(h.start..end) } else { None };
        let data = match fine {
            Some(low) => words
                .chunks_exact(2)
                .zip(low)
                .map(|(w, l)| (i32::from_le_bytes([0, *l, w[0], w[1]]) >> 8) as f32 / 8_388_608.0)
                .collect(),
            None => words.chunks_exact(2).map(|w| i16::from_le_bytes([w[0], w[1]]) as f32 / 32768.0).collect(),
        };
        Ok(Raw { data, channels: 1, rate: h.rate as f64 })
    }
}
