// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Instruments other programs made: SoundFonts (.sf2, .sf3), and .sfz files with the recordings
//! beside them. Either is read as places on the keyboard, each with a recording, an envelope and
//! a filter, and played by Prismo Sampler. Songs keep where the file is and which of its sounds
//! they use; the file stays where it was.
//!
//! What isn't played: an .sfz's effects, its equalizer and the curves it draws itself.

mod routes;
mod sf2;
mod sfz;

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use crate::ffi;
use crate::instrument::Holds;
use crate::model::Instrument;
use routes::Route;

pub const KINDS: [&str; 3] = ["sf2", "sf3", "sfz"];

/// The recordings an instrument may have in memory, in bytes. One with more is played from disk.
const ROOM: usize = 1_500_000_000;
/// Those shorter than this are in memory all the same (seconds).
const SHORT: f64 = 2.0;
/// How much of a streamed one is handed over at a time, in frames.
const BLOCK: usize = 4096;

/// One of the sounds in a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// Which it is: "bank:program" in a SoundFont, the key that switches to it in an .sfz with several.
    pub id: String,
    pub name: String,
}

/// Whether it's a file of this kind.
pub fn is_font(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| KINDS.contains(&e.to_ascii_lowercase().as_str()))
}

fn is_sfz(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sfz"))
}

/// What a file's called, without its ending.
pub fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().replace('·', "-")).unwrap_or_default()
}

/// The sounds in a file. Quick: no recording is read.
pub fn contents(path: &Path) -> Result<Vec<Choice>, String> {
    let mut all = if is_sfz(path) { sfz::contents(path)? } else { sf2::Font::open(path)?.presets() };
    if all.is_empty() {
        return Err("there are no sounds in it".into());
    }
    // They're told apart by name, so no two have the same.
    let mut seen = HashMap::<String, usize>::new();
    for c in &all {
        *seen.entry(c.name.clone()).or_default() += 1;
    }
    for c in all.iter_mut().filter(|c| seen[&c.name] > 1) {
        c.name = format!("{} ({})", c.name, c.id);
    }
    Ok(all)
}

/// One of a file's sounds as an instrument, its controls where the file has them.
pub fn instrument(path: &Path, choice: &Choice) -> Instrument {
    Instrument::Font {
        path: path.to_string_lossy().into_owned(),
        preset: choice.id.clone(),
        name: choice.name.clone(),
        values: settings(path, &choice.id),
    }
}

/// Where a sound has the sampler's controls. None, if it can't be read.
pub fn settings(path: &Path, preset: &str) -> Vec<(String, f32)> {
    parse(path, preset).map(|p| Env::values(&p)).unwrap_or_default()
}

/// Every file an instrument needs: itself, and for an .sfz the ones it names.
pub fn files_of(path: &Path) -> Vec<PathBuf> {
    if is_sfz(path) { sfz::files(path) } else { vec![path.to_path_buf()] }
}

/// Copy a file into a folder with all it needs, unless it's there: where it is now, and how many were
/// copied. An .sfz goes in a folder of its own, with its recordings as far from it as they were.
pub fn bring(path: &Path, dir: &Path) -> std::io::Result<(PathBuf, usize)> {
    let mut files: Vec<PathBuf> = files_of(path).iter().filter(|f| f.is_file()).map(|f| straight(f)).collect();
    let path = &straight(path);
    files.sort();
    files.dedup();
    let mut over = path.parent().unwrap_or(Path::new("")).to_path_buf();
    while !files.iter().all(|f| f.starts_with(&over)) && over.pop() {}
    let name = |n: usize| if n == 1 { stem(path) } else { format!("{} {n}", stem(path)) };
    let ending = path.extension().unwrap_or_default().to_string_lossy();
    let place = |n: usize, f: &Path| match is_sfz(path) {
        true => dir.join(name(n)).join(f.strip_prefix(&over).unwrap_or(f)),
        false => dir.join(format!("{}.{ending}", name(n))),
    };
    // Where nothing's in the way but the same again.
    let free = |n: &usize| files.iter().all(|f| !place(*n, f).exists() || same(f, &place(*n, f)));
    let n = (1..).find(free).unwrap_or(1);
    let mut copied = 0;
    for f in &files {
        let to = place(n, f);
        if to.exists() {
            continue;
        }
        std::fs::create_dir_all(to.parent().unwrap_or(dir))?;
        // Whole, or not there: half a file would be taken for a different one ever after.
        let part = to.with_extension("part");
        std::fs::copy(f, &part).and_then(|_| std::fs::rename(&part, &to)).inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })?;
        copied += 1;
    }
    Ok((place(n, path), copied))
}

/// A path that doesn't go up and down again.
fn straight(p: &Path) -> PathBuf {
    use std::path::Component::{CurDir, Normal, ParentDir};
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            CurDir => {}
            ParentDir if matches!(out.components().next_back(), Some(Normal(_))) => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// Whether two files have the same in them.
fn same(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let open = |p: &Path| std::fs::File::open(p).ok().map(|f| (f.metadata().map_or(0, |m| m.len()), f));
    let (Some((x, mut a)), Some((y, mut b))) = (open(a), open(b)) else { return false };
    let (mut p, mut q) = (vec![0; 1 << 20], vec![0; 1 << 20]);
    let mut left = x;
    while x == y && left > 0 {
        let n = left.min(p.len() as u64) as usize;
        if a.read_exact(&mut p[..n]).is_err() || b.read_exact(&mut q[..n]).is_err() || p[..n] != q[..n] {
            return false;
        }
        left -= n as u64;
    }
    x == y
}

fn parse(path: &Path, preset: &str) -> Result<Parsed, String> {
    if is_sfz(path) { sfz::parse(path, preset) } else { sf2::Font::open(path)?.parse(preset) }
}

// ---- what either kind of file is read into

/// Where a recording is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Source {
    File(PathBuf),
    /// One of a SoundFont's own, or two that are the left and the right of one.
    Inside(usize, Option<usize>),
}

/// A place's envelopes and filter, in the sampler's own terms.
#[derive(Clone, Debug, PartialEq)]
struct Env {
    delay: f32,
    attack: f32,
    hold: f32,
    decay: f32,
    sustain: f32,
    release: f32,
    vel_amp: f32,
    /// As the sampler's "filter" has them; 0 for none.
    filter: f32,
    cutoff: f32,
    resonance: f32,
    vel_cutoff: f32,
    key_track: f32,
    /// Octaves the filter's envelope moves it, and that envelope.
    sweep: f32,
    sweep_attack: f32,
    sweep_decay: f32,
    sweep_sustain: f32,
    sweep_release: f32,
}

impl Default for Env {
    fn default() -> Env {
        Env {
            delay: 0.0,
            attack: 0.001,
            hold: 0.0,
            decay: 1.0,
            sustain: 1.0,
            release: 0.02,
            vel_amp: 1.0,
            filter: 0.0,
            cutoff: OPEN,
            resonance: FLAT,
            vel_cutoff: 0.0,
            key_track: 0.0,
            sweep: 0.0,
            sweep_attack: 0.001,
            sweep_decay: 1.0,
            sweep_sustain: 0.0,
            sweep_release: 0.02,
        }
    }
}

const LOW_PASS: f32 = 1.0;
const HIGH_PASS: f32 = 3.0;
const BAND_PASS: f32 = 4.0;
const NOTCH: f32 = 5.0;
/// Where a low pass lets everything through, in Hz.
const OPEN: f32 = 20000.0;
/// The resonance that neither lifts nor rounds the corner.
const FLAT: f32 = 0.299;

/// The sampler's resonance for so many decibels at the corner.
fn resonance(db: f32) -> f32 {
    // Its filter has 1/Q = 2 - 1.96 r, and at none there's no lift: Q is the square root of a half.
    let q = 10f32.powf((db.clamp(0.0, 40.0) - 3.01) / 20.0);
    ((2.0 - 1.0 / q) / 1.96).clamp(0.0, 0.99)
}

/// A recording's place on the keyboard.
#[derive(Clone, Debug)]
struct Place {
    source: Source,
    /// (Its `sample` is filled in once there is one.)
    zone: ffi::prismo_sampler_zone,
    env: Env,
    /// How long its loop takes to fade into itself, in seconds.
    fade: f32,
    /// Its vibrato and the like, and what wheels, pedals and how it's hit do to it.
    motion: ffi::prismo_sampler_motion,
    routes: Vec<Route>,
}

#[derive(Default)]
struct Parsed {
    places: Vec<Place>,
    /// Turns are taken by chance.
    random: bool,
    /// Where controllers are to begin with.
    knobs: Vec<(i32, f32)>,
    /// Places that are left out: their recording isn't there, or it's made in a way of its own.
    missing: usize,
}

impl Env {
    /// The controls' own place: as the zone nearest the middle of the keyboard has them. What another
    /// has of its own is said as so much more or less than that.
    fn middle(p: &Parsed) -> Env {
        let knobs = &p.knobs;
        let attack = |p: &&Place| p.zone.trigger == 0 && routes::rests(&p.routes, knobs);
        let far = |p: &&Place| {
            let z = &p.zone;
            let off = if z.key_lo <= 60.0 && 60.0 <= z.key_hi { 0.0 } else { 1000.0 };
            off + (z.key_lo + z.key_hi - 120.0).abs() + (1.0 - z.vel_hi)
        };
        let nearest = p.places.iter().filter(attack).min_by(|a, b| far(a).total_cmp(&far(b)));
        let mut e = nearest.or(p.places.first()).map(|p| p.env.clone()).unwrap_or_default();
        // One filter does for all of them, so it's one that any of them has.
        if e.filter == 0.0
            && let Some(other) = p.places.iter().map(|p| &p.env).find(|e| e.filter > 0.0)
        {
            (e.filter, e.cutoff) = (other.filter, other.open());
        }
        if e.filter == 0.0 {
            // Open, it does nothing but wait to be turned.
            e.filter = LOW_PASS;
        }
        let within = |v: &mut f32, lo: f32, hi: f32| *v = v.clamp(lo, hi);
        within(&mut e.attack, 0.0, 20.0);
        within(&mut e.hold, 0.0, 10.0);
        within(&mut e.sweep_attack, 0.0, 20.0);
        for t in [&mut e.decay, &mut e.release, &mut e.sweep_decay, &mut e.sweep_release] {
            within(t, 0.001, 30.0);
        }
        within(&mut e.cutoff, 20.0, OPEN);
        within(&mut e.vel_cutoff, 0.0, 8.0);
        within(&mut e.key_track, 0.0, 1.0);
        within(&mut e.sweep, -8.0, 8.0);
        e
    }

    /// Where this filter lets everything through.
    fn open(&self) -> f32 {
        if self.filter == HIGH_PASS { 20.0 } else { OPEN }
    }

    fn values(p: &Parsed) -> Vec<(String, f32)> {
        let e = Env::middle(p);
        let mut v = vec![
            ("amp_attack", e.attack),
            ("amp_hold", e.hold),
            ("amp_decay", e.decay),
            ("amp_sustain", e.sustain),
            ("amp_release", e.release),
            ("vel_amp", e.vel_amp),
            ("filter", e.filter),
            ("cutoff", e.cutoff),
            ("resonance", e.resonance),
            ("polyphony", 96.0),
        ];
        let sweeps = p.places.iter().any(|p| p.env.sweep != 0.0);
        if sweeps {
            v.extend([
                ("fenv_amount", e.sweep),
                ("fenv_attack", e.sweep_attack),
                ("fenv_decay", e.sweep_decay),
                ("fenv_sustain", e.sweep_sustain),
                ("fenv_release", e.sweep_release),
            ]);
        }
        let more = [("vel_cutoff", e.vel_cutoff), ("key_track", e.key_track), ("round_robin", p.random as i32 as f32)];
        v.extend(more.into_iter().filter(|x| x.1 != 0.0));
        v.into_iter().map(|(k, x)| (k.to_string(), (x * 1e5).round() / 1e5)).collect()
    }

    /// This one as so much more or less than `e`, the controls'.
    fn shape(&self, e: &Env) -> ffi::prismo_sampler_shape {
        // (Another kind of filter than the one there is can't be had: it's left open.)
        let cutoff = if self.filter == e.filter { self.cutoff } else { e.open() };
        let sweep = if self.filter == e.filter { self.sweep } else { 0.0 };
        ffi::prismo_sampler_shape {
            delay: self.delay,
            amp_attack: self.attack - e.attack,
            amp_hold: self.hold - e.hold,
            amp_decay: self.decay / e.decay,
            amp_release: self.release / e.release,
            amp_sustain: self.sustain - e.sustain,
            vel_amp: self.vel_amp - e.vel_amp,
            cutoff: (cutoff.max(1.0) / e.cutoff).log2(),
            resonance: self.resonance - e.resonance,
            fenv_amount: sweep - e.sweep,
            fenv_attack: self.sweep_attack - e.sweep_attack,
            fenv_decay: self.sweep_decay / e.sweep_decay,
            fenv_release: self.sweep_release / e.sweep_release,
            fenv_sustain: self.sweep_sustain - e.sweep_sustain,
        }
    }
}

/// A plain zone, on every key.
fn zone() -> ffi::prismo_sampler_zone {
    let mut z = ffi::prismo_sampler_zone::default();
    unsafe { ffi::prismo_sampler_zone_init(&mut z, 0) };
    z
}

/// MIDI strengths as the sampler's 0..1, meeting half way between two of them.
fn strength(lo: i32, hi: i32) -> (f32, f32) {
    let soft = if lo <= 1 { 0.0 } else { (lo as f32 - 0.5) / 127.0 };
    (soft, if hi >= 127 { 1.0 } else { (hi as f32 + 0.4999) / 127.0 })
}

// ---- made ready to play

/// A recording: its frames, interleaved.
struct Raw {
    data: Vec<f32>,
    channels: usize,
    rate: f64,
}

/// A recording on disk, read in by the system as it's played: a few numbers, then all of the left
/// and all of the right.
struct Stream {
    map: memmap2::Mmap,
    channels: usize,
    frames: usize,
    rate: f32,
}

const HEAD: usize = 32;
const MARK: &[u8; 8] = b"prismo-1";

impl Stream {
    fn open(p: &Path) -> Option<Stream> {
        let map = unsafe { memmap2::Mmap::map(&std::fs::File::open(p).ok()?) }.ok()?;
        let n = |at: usize| Some(u64::from_le_bytes(map.get(at..at + 8)?.try_into().ok()?));
        let (channels, frames, rate) = (n(8)? as usize, n(16)? as usize, f64::from_bits(n(24)?) as f32);
        let whole = (1..=2).contains(&channels)
            && frames <= i32::MAX as usize
            && map.len() == HEAD + channels * frames * 4
            && rate > 0.0;
        if map.get(..8) != Some(MARK) || !whole {
            return None;
        }
        // Its beginning is wanted at once: have it in memory already.
        let mut there = 0u8;
        for c in 0..channels {
            let from = HEAD + c * frames * 4;
            let to = from + (frames * 4).min((rate * 0.5) as usize * 4);
            there ^= map[from..to].iter().step_by(4096).fold(0, |a, b| a ^ b);
        }
        std::hint::black_box(there);
        Some(Stream { map, channels, frames, rate })
    }

    fn write(p: &Path, raw: &Raw) -> std::io::Result<()> {
        use std::io::Write;
        std::fs::create_dir_all(p.parent().unwrap_or(p))?;
        static N: AtomicUsize = AtomicUsize::new(0);
        let part = p.with_extension(format!("{}-{}.part", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let done = (|| {
            let mut w = std::io::BufWriter::new(std::fs::File::create(&part)?);
            w.write_all(MARK)?;
            for n in [raw.channels as u64, (raw.data.len() / raw.channels) as u64, raw.rate.to_bits()] {
                w.write_all(&n.to_le_bytes())?;
            }
            for c in 0..raw.channels {
                for x in raw.data.iter().skip(c).step_by(raw.channels) {
                    w.write_all(&x.to_le_bytes())?;
                }
            }
            w.flush()?;
            std::fs::rename(&part, p)
        })();
        if done.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        done
    }
}

unsafe extern "C" fn stream_frames(user: *mut c_void, stream: i32) -> i32 {
    let all = unsafe { &*(user as *const Vec<Stream>) };
    all.get(stream as usize / 2).map_or(0, |s| s.frames as i32)
}

unsafe extern "C" fn stream_block(user: *mut c_void, stream: i32, block: i32) -> *const f32 {
    let all = unsafe { &*(user as *const Vec<Stream>) };
    let Some(s) = all.get(stream as usize / 2) else { return std::ptr::null() };
    let (c, at) = (stream as usize % 2, block as usize * BLOCK);
    if c >= s.channels || at >= s.frames {
        return std::ptr::null();
    }
    // (A map starts on a page and its numbers are 32 bytes, so it's aligned for f32.)
    s.map[HEAD + (c * s.frames + at) * 4..].as_ptr() as *const f32
}

/// A place as the sampler takes it.
struct Zone {
    zone: ffi::prismo_sampler_zone,
    shape: ffi::prismo_sampler_shape,
    motion: ffi::prismo_sampler_motion,
    routes: Vec<Route>,
}

/// One of a file's sounds, ready to be played by as many tracks as like.
pub struct Loaded {
    /// Its recordings that are in memory, in a sampler that's only there to hold them.
    holds: Holds,
    /// And those that aren't. (Boxed: the samplers that play them know them by where they are.)
    #[allow(clippy::box_collection)]
    streams: Box<Vec<Stream>>,
    zones: Vec<Zone>,
    knobs: Vec<(i32, f32)>,
    /// Whether the wheel does something of the file's own.
    pub wheel: bool,
    /// How many of its places are silent.
    pub missing: usize,
}

impl Loaded {
    /// Have a sampler play it. This has to outlast the sampler.
    ///
    /// # Safety
    /// `s` is a sampler nothing else is using, with nothing in it.
    pub unsafe fn give(&self, s: *mut ffi::prismo_sampler) {
        unsafe {
            ffi::prismo_sampler_share_samples(s, self.holds.0);
            if !self.streams.is_empty() {
                let from = ffi::prismo_sampler_streams {
                    block_frames: BLOCK as i32,
                    user: &*self.streams as *const Vec<Stream> as *mut c_void,
                    block: stream_block,
                    frames: stream_frames,
                };
                ffi::prismo_sampler_set_streams(s, &from);
                for (i, x) in self.streams.iter().enumerate() {
                    let left = 2 * i as i32;
                    let right = if x.channels == 2 { left + 1 } else { -1 };
                    ffi::prismo_sampler_add_sample_stream(s, left, right, x.rate);
                }
            }
            for z in &self.zones {
                let i = ffi::prismo_sampler_add_zone(s, &z.zone);
                if i < 0 {
                    continue;
                }
                ffi::prismo_sampler_shape_zone(s, i, &z.shape);
                if z.motion != Default::default() {
                    ffi::prismo_sampler_move_zone(s, i, &z.motion);
                }
                if !z.routes.is_empty() {
                    ffi::prismo_sampler_route_zone(s, i, z.routes.as_ptr(), z.routes.len() as i32);
                }
            }
            for (cc, at) in &self.knobs {
                ffi::prismo_sampler_control(s, *cc, *at);
            }
        }
    }

    /// Where it has a controller when nobody's moved it, if it says.
    pub fn begins(&self, cc: u8) -> Option<f32> {
        self.knobs.iter().rev().find(|k| k.0 == cc as i32).map(|k| k.1)
    }

    /// Whether any of it is played from disk.
    pub fn on_disk(&self) -> bool {
        !self.streams.is_empty()
    }
}

/// Do something with each of a list, on as many cores as there are. In order.
fn on_every_core<T: Sync, R: Send + Sync>(all: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let hands = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(all.len());
    let next = AtomicUsize::new(0);
    let out: Vec<OnceLock<R>> = all.iter().map(|_| OnceLock::new()).collect();
    std::thread::scope(|s| {
        for _ in 0..hands {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(x) = all.get(i) else { break };
                    let _ = out[i].set(f(x));
                }
            });
        }
    });
    out.into_iter().filter_map(OnceLock::into_inner).collect()
}

fn make(path: &Path, preset: &str, room: usize) -> Result<Loaded, String> {
    let font = if is_sfz(path) { None } else { Some(sf2::Font::open(path)?) };
    let mut parsed = match &font {
        Some(f) => f.parse(preset)?,
        None => sfz::parse(path, preset)?,
    };
    let most = (ffi::PRISMO_SAMPLER_MAX_ZONES, ffi::PRISMO_SAMPLER_MAX_SAMPLES);
    parsed.missing += parsed.places.len().saturating_sub(most.0);
    parsed.places.truncate(most.0);
    let mut sources: Vec<Source> = vec![];
    let mut known = HashMap::<Source, usize>::new();
    for p in &parsed.places {
        known.entry(p.source.clone()).or_insert_with(|| {
            sources.push(p.source.clone());
            sources.len() - 1
        });
    }
    sources.truncate(most.1);

    // In memory each has copies of itself at lower rates, which comes to twice as much.
    let size = |s: &Source| match (s, &font) {
        (Source::Inside(..), Some(f)) => f.size(s) * 8,
        (Source::File(p), _) => {
            let bytes = std::fs::metadata(p).map_or(0, |m| m.len() as usize);
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            match ext.as_str() {
                "wav" | "aif" | "aiff" => bytes * 4,
                "flac" => bytes * 6,
                _ => bytes * 48,
            }
        }
        _ => 0,
    };
    let big = sources.iter().map(size).sum::<usize>() > room;

    enum Got {
        Memory(Raw),
        Disk(Stream),
        Nothing,
    }
    let read = |s: &Source| {
        let raw = || match (s, &font) {
            (Source::File(p), _) => decode_file(p),
            (_, Some(f)) => f.sound(s),
            _ => Err("it isn't there".into()),
        };
        let file = match s {
            Source::File(p) => p,
            _ => path,
        };
        let kept = big.then(|| cache_file(file, s)).flatten();
        if let Some(x) = kept.as_deref().and_then(Stream::open) {
            return Got::Disk(x);
        }
        let Ok(raw) = raw() else { return Got::Nothing };
        let frames = raw.data.len() / raw.channels;
        if frames == 0 || frames > i32::MAX as usize {
            return Got::Nothing;
        }
        if let Some(to) = kept.filter(|_| frames as f64 > SHORT * raw.rate)
            && Stream::write(&to, &raw).is_ok()
            && let Some(x) = Stream::open(&to)
        {
            return Got::Disk(x);
        }
        Got::Memory(raw)
    };
    let got = on_every_core(&sources, read);

    let holds = Holds(unsafe { ffi::prismo_sampler_new(48000.0, crate::instrument::MAX_BLOCK as i32) });
    if holds.0.is_null() {
        return Err("there isn't the memory for it".into());
    }
    // Which sample each is, and its rate: those in memory first, then those on disk.
    let mut place: Vec<Option<(bool, i32, f64)>> = vec![];
    let mut streams = Box::new(vec![]);
    for g in got {
        place.push(match g {
            Got::Nothing => None,
            Got::Disk(x) => {
                let rate = x.rate as f64;
                streams.push(x);
                Some((true, streams.len() as i32 - 1, rate))
            }
            Got::Memory(r) => {
                let (n, ch) = ((r.data.len() / r.channels) as i32, r.channels as i32);
                let i = unsafe { ffi::prismo_sampler_add_sample(holds.0, r.data.as_ptr(), n, ch, r.rate as f32) };
                (i >= 0).then_some((false, i, r.rate))
            }
        });
    }
    let in_memory = unsafe { ffi::prismo_sampler_sample_count(holds.0) };
    let middle = Env::middle(&parsed);
    let mut zones = vec![];
    for p in &parsed.places {
        let Some((disk, i, rate)) = known.get(&p.source).and_then(|i| place.get(*i).copied().flatten()) else {
            parsed.missing += 1;
            continue;
        };
        let mut z = p.zone;
        z.sample = if disk { in_memory + i } else { i };
        z.loop_fade = (p.fade as f64 * rate) as i32;
        let (shape, routes) =
            (p.env.shape(&middle), p.routes.iter().take(ffi::PRISMO_SAMPLER_MAX_ROUTES).copied().collect());
        zones.push(Zone { zone: z, shape, motion: p.motion, routes });
    }
    if zones.is_empty() {
        return Err(if parsed.missing > 0 {
            "none of its recordings could be found or read".into()
        } else {
            "there's nothing in it to play".into()
        });
    }
    let wheel = zones.iter().any(|z| routes::wheeled(&z.routes));
    Ok(Loaded { holds, streams, zones, knobs: parsed.knobs, wheel, missing: parsed.missing })
}

/// Which sound of which file, as it is now.
type Key = (String, String, Option<std::time::SystemTime>);

fn key(path: &str, preset: &str) -> Key {
    let when = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    (path.into(), preset.into(), when)
}

static LOADED: Mutex<Vec<(Key, Weak<Loaded>)>> = Mutex::new(vec![]);
/// The last one, so that one that's been heard needn't be read again to be used.
static LAST: Mutex<Option<Arc<Loaded>>> = Mutex::new(None);

/// A sound that's been read already, while anything has it.
pub fn ready(path: &str, preset: &str) -> Option<Arc<Loaded>> {
    let k = key(path, preset);
    let all = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    all.iter().find(|x| x.0 == k)?.1.upgrade()
}

/// A sound, read if it hasn't been. That can take seconds: not for the window's thread.
pub fn load(path: &str, preset: &str) -> Result<Arc<Loaded>, String> {
    if let Some(l) = ready(path, preset) {
        return Ok(l);
    }
    let k = key(path, preset);
    let l = Arc::new(make(Path::new(path), preset, ROOM)?);
    let mut all = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|x| x.1.strong_count() > 0 && x.0 != k);
    all.push((k, Arc::downgrade(&l)));
    drop(all);
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(l.clone());
    Ok(l)
}

/// Where one of a big instrument's recordings is kept, ready to be played from disk.
fn cache_file(path: &Path, s: &Source) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let base = crate::pool::cache_file(path, 0.0)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    if let Source::Inside(..) = s {
        s.hash(&mut h);
    }
    Some(base.with_file_name(format!("{}-{:016x}.part-of", base.file_stem()?.to_string_lossy(), h.finish())))
}

fn decode_file(p: &Path) -> Result<Raw, String> {
    let f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let (data, channels, rate) = crate::pool::decode(Box::new(f), p.extension().and_then(|e| e.to_str()))?;
    Ok(Raw { data, channels, rate })
}

#[cfg(test)]
mod tests;
