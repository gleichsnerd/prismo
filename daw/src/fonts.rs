// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Instruments other programs made: SoundFonts (.sf2, .sf3), and .sfz files with the recordings
//! beside them. Prismo Sampler's own reader (`sampler/fonts`, which the Brick has too) says what's
//! in one and how it's played; this reads the recordings, and keeps those that are in use. Songs
//! keep where the file is and which of its sounds they use; the file stays where it was.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use crate::ffi;
use crate::instrument::Holds;
use crate::model::Instrument;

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
    Ok(Font::open(path)?.choices())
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
    Font::open(path).and_then(|f| f.read(preset)).map(|s| s.values()).unwrap_or_default()
}

/// Every file an instrument needs: itself, and for an .sfz the ones it names.
pub fn files_of(path: &Path) -> Vec<PathBuf> {
    Font::open(path).map(|f| f.files()).unwrap_or_else(|_| vec![path.to_path_buf()])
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

// ---- the reader

/// A file, open.
struct Font(*mut ffi::prismo_font);

impl Drop for Font {
    fn drop(&mut self) {
        unsafe { ffi::prismo_font_close(self.0) }
    }
}

/// Text of the reader's own, which is always UTF-8.
unsafe fn text(s: *const c_char) -> String {
    if s.is_null() { String::new() } else { unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned() }
}

#[cfg(unix)]
fn path_of(s: *const c_char) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(unsafe { CStr::from_ptr(s) }.to_bytes()))
}
#[cfg(not(unix))]
fn path_of(s: *const c_char) -> PathBuf {
    PathBuf::from(unsafe { text(s) })
}

/// Whatever it was, or why not.
fn or_why<T>(make: impl FnOnce(*mut c_char, i32) -> *mut T) -> Result<*mut T, String> {
    let mut why = [0 as c_char; 200];
    let got = make(why.as_mut_ptr(), why.len() as i32);
    if got.is_null() { Err(unsafe { text(why.as_ptr()) }) } else { Ok(got) }
}

impl Font {
    fn open(path: &Path) -> Result<Font, String> {
        #[cfg(unix)]
        let bytes = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec();
        #[cfg(not(unix))]
        let bytes = path.to_string_lossy().into_owned().into_bytes();
        let path = CString::new(bytes).map_err(|_| "that isn't a file's name")?;
        or_why(|why, n| unsafe { ffi::prismo_font_open(path.as_ptr(), why, n) }).map(Font)
    }

    fn choices(&self) -> Vec<Choice> {
        let of = |i| unsafe {
            Choice { id: text(ffi::prismo_font_id(self.0, i)), name: text(ffi::prismo_font_name(self.0, i)) }
        };
        (0..unsafe { ffi::prismo_font_count(self.0) }).map(of).collect()
    }

    fn files(&self) -> Vec<PathBuf> {
        let n = unsafe { ffi::prismo_font_file_count(self.0) };
        (0..n).map(|i| path_of(unsafe { ffi::prismo_font_file(self.0, i) })).collect()
    }

    fn read(&self, preset: &str) -> Result<Sound, String> {
        let preset = CString::new(preset).map_err(|_| "that isn't one of its sounds")?;
        or_why(|why, n| unsafe { ffi::prismo_font_read(self.0, preset.as_ptr(), why, n) }).map(Sound)
    }
}

/// One of a file's sounds: where its recordings are on the keyboard, and how they're played.
struct Sound(*mut ffi::prismo_font_sound);

// (Once it's been read nothing changes it.)
unsafe impl Send for Sound {}
unsafe impl Sync for Sound {}

impl Drop for Sound {
    fn drop(&mut self) {
        unsafe { ffi::prismo_font_sound_free(self.0) }
    }
}

impl Sound {
    fn values(&self) -> Vec<(String, f32)> {
        let of = |i| unsafe { (text(ffi::prismo_font_value_id(self.0, i)), ffi::prismo_font_value(self.0, i)) };
        (0..unsafe { ffi::prismo_font_value_count(self.0) }).map(of).collect()
    }

    fn places(&self) -> impl Iterator<Item = &ffi::prismo_font_place> {
        (0..unsafe { ffi::prismo_font_place_count(self.0) }).map(|i| unsafe { &*ffi::prismo_font_place_at(self.0, i) })
    }

    fn sources(&self) -> Vec<Source> {
        let of = |i| {
            let s = unsafe { &*ffi::prismo_font_source_at(self.0, i) };
            if !s.path.is_null() {
                return Source::File(path_of(s.path));
            }
            let (channels, frames) = (s.channels as usize, s.frames as usize);
            Source::Inside { which: i, packed: s.packed as usize, channels, frames, rate: s.rate as f64 }
        };
        (0..unsafe { ffi::prismo_font_source_count(self.0) }).map(of).collect()
    }

    fn recording(&self, s: &Source) -> Result<Raw, String> {
        const LOST: &str = "the SoundFont is damaged";
        match *s {
            Source::File(ref p) => decode_file(p),
            Source::Inside { which, packed: 0, channels, frames, rate } => {
                let mut data = vec![0f32; channels * frames];
                let bad = unsafe { ffi::prismo_font_audio(self.0, which, data.as_mut_ptr()) };
                if bad == 0 { Ok(Raw { data, channels, rate }) } else { Err(LOST.into()) }
            }
            Source::Inside { which, packed, .. } => {
                let mut bytes = vec![0u8; packed];
                if unsafe { ffi::prismo_font_packed(self.0, which, bytes.as_mut_ptr() as *mut c_void) } != 0 {
                    return Err(LOST.into());
                }
                let (data, channels, rate) = crate::pool::decode(Box::new(std::io::Cursor::new(bytes)), Some("ogg"))?;
                Ok(Raw { data, channels, rate })
            }
        }
    }
}

/// Where a recording is.
#[derive(Clone, Debug)]
enum Source {
    File(PathBuf),
    /// In the SoundFont itself, `packed` bytes of it if it's packed.
    Inside {
        which: i32,
        packed: usize,
        channels: usize,
        frames: usize,
        rate: f64,
    },
}

impl Source {
    /// About how much it takes in memory, in bytes: it has copies of itself at lower rates there, which comes
    /// to twice as much.
    fn size(&self) -> usize {
        let p = match self {
            Source::Inside { packed: 0, channels, frames, .. } => return channels * frames * 8,
            Source::Inside { packed, .. } => return packed * 96,
            Source::File(p) => p,
        };
        let bytes = std::fs::metadata(p).map_or(0, |m| m.len() as usize);
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "wav" | "aif" | "aiff" => bytes * 4,
            "flac" => bytes * 6,
            _ => bytes * 48,
        }
    }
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

/// One of a file's sounds, ready to be played by as many tracks as like.
pub struct Loaded {
    /// Its recordings that are in memory, in a sampler that's only there to hold them.
    holds: Holds,
    /// And those that aren't. (Boxed: the samplers that play them know them by where they are.)
    #[allow(clippy::box_collection)]
    streams: Box<Vec<Stream>>,
    sound: Sound,
    /// Which of the sampler's samples each of its recordings is, and its rate.
    samples: Vec<i32>,
    rates: Vec<f32>,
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
            ffi::prismo_font_give(self.sound.0, s, self.samples.as_ptr(), self.rates.as_ptr());
        }
    }

    /// Where it has a controller when nobody's moved it.
    pub fn begins(&self, cc: u8) -> f32 {
        unsafe { ffi::prismo_font_begins(self.sound.0, cc as i32) }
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
    let sound = Font::open(path)?.read(preset)?;
    let sources = sound.sources();
    let big = sources.iter().map(Source::size).sum::<usize>() > room;

    enum Got {
        Memory(Raw),
        Disk(Stream),
        Nothing,
    }
    let read = |s: &Source| {
        let file = match s {
            Source::File(p) => p,
            _ => path,
        };
        let kept = big.then(|| cache_file(file, preset, s)).flatten();
        if let Some(x) = kept.as_deref().and_then(Stream::open) {
            return Got::Disk(x);
        }
        let Ok(raw) = sound.recording(s) else { return Got::Nothing };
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
    let sample = |p: &Option<(bool, i32, f64)>| p.map_or(-1, |(disk, i, _)| if disk { in_memory + i } else { i });
    let samples: Vec<i32> = place.iter().map(sample).collect();
    let rates = place.iter().map(|p| p.map_or(0.0, |p| p.2 as f32)).collect();
    let silent = sound.places().filter(|p| samples[p.source as usize] < 0).count();
    let missing = unsafe { ffi::prismo_font_missing(sound.0) } as usize + silent;
    if sound.places().count() == silent {
        return Err(if missing > 0 {
            "none of its recordings could be found or read".into()
        } else {
            "there's nothing in it to play".into()
        });
    }
    let wheel = unsafe { ffi::prismo_font_listens(sound.0, 1) } != 0;
    Ok(Loaded { holds, streams, sound, samples, rates, wheel, missing })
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
fn cache_file(path: &Path, preset: &str, s: &Source) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let base = crate::pool::cache_file(path, 0.0)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    if let Source::Inside { which, .. } = s {
        (which, preset).hash(&mut h);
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
