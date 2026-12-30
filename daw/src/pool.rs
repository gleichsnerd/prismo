// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The sound pool: audio files read once, at the engine's rate, shared by every clip that plays
//! them. Also what's made from them: stretched copies for warped clips (pitch kept), and the
//! overview each clip draws its waveform from.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use symphonia::core::io::MediaSource;

/// Samples in memory, or in a file on disk the system reads in as they're played (long
/// sounds: they stream from disk rather than sit in memory).
pub enum Samples {
    Memory(Vec<f32>),
    Disk { map: memmap2::Mmap, len: usize },
}

impl std::ops::Deref for Samples {
    type Target = [f32];
    fn deref(&self) -> &[f32] {
        match self {
            Samples::Memory(v) => v,
            // A map starts on a page, so it's aligned for f32.
            Samples::Disk { map, len } => unsafe { std::slice::from_raw_parts(map.as_ptr() as *const f32, *len) },
        }
    }
}

impl Samples {
    pub fn on_disk(&self) -> bool {
        matches!(self, Samples::Disk { .. })
    }
}

/// Sounds longer than this (seconds) stream from disk.
pub const STREAM_SECONDS: f64 = 30.0;

/// Audio: stereo, interleaved, at the pool's rate.
pub struct Audio {
    pub data: Samples,
    pub frames: usize,
    /// Min and max of each channel-summed stretch of PEAK frames, for drawing.
    pub peaks: Vec<(f32, f32)>,
}

pub const PEAK: usize = 256;

impl std::fmt::Debug for Audio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Audio({} frames)", self.frames)
    }
}

impl Audio {
    pub fn new(data: Vec<f32>) -> Audio {
        let peaks = peaks_of(&data);
        Audio { frames: data.len() / 2, data: Samples::Memory(data), peaks }
    }

    /// Audio kept in a file of raw f32 frames, mapped (read in from disk as it's played).
    pub fn mapped(file: &Path) -> Result<Audio, String> {
        let f = std::fs::File::open(file).map_err(|e| e.to_string())?;
        let map = unsafe { memmap2::Mmap::map(&f) }.map_err(|e| e.to_string())?;
        let len = map.len() / 4 / 2 * 2;
        let data = Samples::Disk { map, len };
        let peaks = peaks_of(&data);
        Ok(Audio { frames: len / 2, data, peaks })
    }

    /// The same audio, streaming from a file in `cache` if it's long (else as it is).
    pub fn to_disk_if_long(self, rate: f64, cache: &Path) -> Audio {
        if self.data.on_disk() || (self.frames as f64) < STREAM_SECONDS * rate {
            return self;
        }
        let write = || -> std::io::Result<()> {
            if let Some(d) = cache.parent() {
                std::fs::create_dir_all(d)?;
            }
            use std::io::Write;
            let mut w = std::io::BufWriter::new(std::fs::File::create(cache)?);
            for x in self.data.iter() {
                w.write_all(&x.to_le_bytes())?;
            }
            w.flush()
        };
        if write().is_err() {
            return self;
        }
        Audio::mapped(cache).unwrap_or(self)
    }
}

fn peaks_of(data: &[f32]) -> Vec<(f32, f32)> {
    {
        data.chunks(PEAK * 2)
            .map(|c| {
                c.chunks(2).fold((0f32, 0f32), |(lo, hi), f| {
                    let v = 0.5 * (f[0] + f.get(1).copied().unwrap_or(f[0]));
                    (lo.min(v), hi.max(v))
                })
            })
            .collect()
    }
}

impl Audio {
    /// The frame at a fractional position, linearly between neighbours (zero outside).
    #[inline]
    pub fn at(&self, pos: f64) -> (f32, f32) {
        if pos < 0.0 {
            return (0.0, 0.0);
        }
        let i = pos as usize;
        if i + 1 >= self.frames {
            if i < self.frames {
                return (self.data[2 * i], self.data[2 * i + 1]);
            }
            return (0.0, 0.0);
        }
        let t = (pos - i as f64) as f32;
        let (a, b) = (&self.data[2 * i..2 * i + 4], t);
        (a[0] + (a[2] - a[0]) * b, a[1] + (a[3] - a[1]) * b)
    }
}

pub use crate::stretch::{Job, Variant};

/// The pool: sounds by id and their stretched copies. Cloned cheaply (it's all Arcs) and sent
/// to the player whole when it changes.
#[derive(Clone, Default)]
pub struct Pool {
    pub rate: f64,
    pub sounds: HashMap<u64, Arc<Audio>>,
    pub variants: HashMap<Variant, Arc<Audio>>,
}

/// A FLAC whose header gives its last block's length as its shortest, as Prismo's own did up to
/// December 2026: read with the length the others have, without which none of it can be.
struct Mended {
    file: Box<dyn MediaSource>,
    at: u64,
    shortest: [u8; 2],
}

/// Where a FLAC's header says how short its blocks get.
const SHORTEST: u64 = 8;

/// The file, mended if it's one of those.
fn mended(mut file: Box<dyn MediaSource>) -> std::io::Result<Box<dyn MediaSource>> {
    if !file.is_seekable() {
        return Ok(file);
    }
    let start = file.stream_position()?;
    let longest = one_length(&mut file);
    file.seek(SeekFrom::Start(start))?;
    Ok(match longest {
        Some(shortest) if start == 0 => Box::new(Mended { file, at: 0, shortest }),
        _ => file,
    })
}

/// The length of a FLAC's blocks, if they're all the one length and its header says otherwise.
fn one_length(file: &mut Box<dyn MediaSource>) -> Option<[u8; 2]> {
    let mut head = [0; 12];
    file.read_exact(&mut head).ok()?;
    if !head.starts_with(b"fLaC") || head[8..10] == head[10..12] {
        return None;
    }
    // Past what's said about it, to the first block, which says if they're all one length.
    file.seek(SeekFrom::Start(4)).ok()?;
    loop {
        let mut b = [0; 4];
        file.read_exact(&mut b).ok()?;
        file.seek(SeekFrom::Current(u32::from_be_bytes([0, b[1], b[2], b[3]]) as i64)).ok()?;
        if b[0] & 0x80 != 0 {
            break;
        }
    }
    let mut sync = [0; 2];
    file.read_exact(&mut sync).ok()?;
    (sync == [0xff, 0xf8]).then_some([head[10], head[11]])
}

impl Read for Mended {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(buf)?;
        for (at, b) in (SHORTEST..).zip(self.shortest) {
            if (self.at..self.at + n as u64).contains(&at) {
                buf[(at - self.at) as usize] = b;
            }
        }
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Mended {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.at = self.file.seek(to)?;
        Ok(self.at)
    }
}

impl MediaSource for Mended {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        self.file.byte_len()
    }
}

/// What a sound file has in it, as it is: its frames (interleaved, one channel or the first two),
/// how many channels that is, and its rate.
pub fn decode(file: Box<dyn MediaSource>, ext: Option<&str>) -> Result<(Vec<f32>, usize, f64), String> {
    decode_some(file, ext, f64::INFINITY)
}

/// The same, of only its first so many seconds, or a little more.
pub fn decode_some(
    file: Box<dyn MediaSource>,
    ext: Option<&str>,
    seconds: f64,
) -> Result<(Vec<f32>, usize, f64), String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let mss = MediaSourceStream::new(mended(file).map_err(|e| e.to_string())?, Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = ext {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("can't read it: {e}"))?;
    let mut format = probed.format;
    // A film has a picture too, which may be the first thing in it.
    let track = (format.default_track().into_iter().chain(format.tracks()))
        .find(|t| t.codec_params.sample_rate.is_some())
        .ok_or("no audio in it")?;
    let id = track.id;
    let src_rate = track.codec_params.sample_rate.ok_or("no sample rate")? as f64;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("can't decode it: {e}"))?;
    let mut out: Vec<f32> = Vec::new();
    let mut channels = None;
    while (out.len() / channels.unwrap_or(1)) as f64 <= seconds * src_rate {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(symphonia::core::errors::Error::IoError(_)) => break,
            Err(symphonia::core::errors::Error::ResetRequired) => break,
            Err(e) => return Err(e.to_string()),
        };
        if packet.track_id() != id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
            Err(e) => return Err(e.to_string()),
        };
        let spec = *decoded.spec();
        let ch = spec.channels.count();
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        // (As many all through as there are to begin with.)
        let keep = *channels.get_or_insert(ch.clamp(1, 2));
        for f in buf.samples().chunks_exact(ch.max(1)) {
            out.extend((0..keep).map(|c| f[c.min(ch - 1)]));
        }
    }
    if out.is_empty() {
        return Err("it's empty".into());
    }
    Ok((out, channels.unwrap_or(1), src_rate))
}

/// Read an audio file (WAV, AIFF, FLAC, MP3, Ogg Vorbis) and bring it to `rate`, stereo.
pub fn load(path: &Path, rate: f64) -> Result<Audio, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let (mut out, channels, src_rate) = decode(Box::new(file), path.extension().and_then(|e| e.to_str()))?;
    if channels == 1 {
        out = out.into_iter().flat_map(|x| [x, x]).collect();
    }
    let a = Audio::new(resample(&out, src_rate, rate));
    drop(out);
    // A long sound streams from disk: its decoded frames kept in the cache, mapped.
    Ok(match cache_file(path, rate) {
        Some(c)
            if c.exists() && std::fs::metadata(&c).map(|m| m.len() as usize == a.data.len() * 4).unwrap_or(false) =>
        {
            Audio::mapped(&c).unwrap_or(a)
        }
        Some(c) => a.to_disk_if_long(rate, &c),
        None => a,
    })
}

/// Where a long sound's decoded frames are kept: the user's cache folder, named by the file,
/// its size, when it changed, and the rate.
pub fn cache_file(path: &Path, rate: f64) -> Option<std::path::PathBuf> {
    use std::hash::{Hash, Hasher};
    let m = std::fs::metadata(path).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf()).hash(&mut h);
    m.len().hash(&mut h);
    m.modified().ok()?.hash(&mut h);
    (rate as u64).hash(&mut h);
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    Some(base.join("prismo").join("sounds").join(format!("{:016x}.f32", h.finish())))
}

/// Stereo interleaved audio from one rate to another, through a windowed-sinc (Lanczos, 16 taps
/// each side), band-limited when going down.
pub fn resample(x: &[f32], from: f64, to: f64) -> Vec<f32> {
    if (from - to).abs() < 1e-6 || x.len() < 4 {
        return x.to_vec();
    }
    const A: i64 = 16;
    let frames = x.len() / 2;
    let ratio = to / from;
    let out_frames = ((frames as f64) * ratio).floor() as usize;
    let cutoff = ratio.min(1.0);
    let mut out = vec![0f32; out_frames * 2];
    let sinc =
        |t: f64| if t.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * t).sin() / (std::f64::consts::PI * t) };
    for (o, f) in out.chunks_exact_mut(2).enumerate() {
        let pos = o as f64 / ratio;
        let c = pos.floor() as i64;
        let (mut l, mut r, mut wsum) = (0.0f64, 0.0f64, 0.0f64);
        let reach = (A as f64 / cutoff).ceil() as i64;
        for i in (c - reach + 1)..=(c + reach) {
            if i < 0 || i as usize >= frames {
                continue;
            }
            let t = (pos - i as f64) * cutoff;
            if t.abs() >= A as f64 {
                continue;
            }
            let w = sinc(t) * sinc(t / A as f64);
            l += x[2 * i as usize] as f64 * w;
            r += x[2 * i as usize + 1] as f64 * w;
            wsum += w;
        }
        let g = if wsum.abs() > 1e-9 { 1.0 / wsum } else { 0.0 };
        f[0] = (l * g) as f32;
        f[1] = (r * g) as f32;
    }
    out
}

/// Make a stretched copy.
pub fn make_variant(src: &Audio, job: &Job, rate: f64) -> Audio {
    let a = Audio::new(crate::stretch::render(src, job, rate));
    // A long one streams from disk too, kept apart from others by what it is.
    if (a.frames as f64) < STREAM_SECONDS * rate {
        return a;
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    let name = format!("variant-{}-{}-{:016x}-{}.f32", std::process::id(), job.key.sound, job.key.how, rate as u64);
    a.to_disk_if_long(rate, &base.join("prismo").join("sounds").join(name))
}

/// Write stereo interleaved audio as a 32-bit float WAV.
pub fn write_wav(path: &Path, audio: &[f32], rate: u32) -> Result<(), String> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for x in audio {
        w.write_sample(*x).map_err(|e| e.to_string())?;
    }
    w.finalize().map_err(|e| e.to_string())
}

/// 24-bit integer WAV, for stems people take elsewhere.
pub fn write_wav24(path: &Path, audio: &[f32], rate: u32) -> Result<(), String> {
    let spec =
        hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 24, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for x in audio {
        w.write_sample((x.clamp(-1.0, 1.0) * 8_388_607.0) as i32).map_err(|e| e.to_string())?;
    }
    w.finalize().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, secs: f64, rate: f64) -> Vec<f32> {
        (0..(secs * rate) as usize)
            .flat_map(|i| {
                let v = (0.5 * (2.0 * std::f64::consts::PI * hz * i as f64 / rate).sin()) as f32;
                [v, v]
            })
            .collect()
    }
    /// Zero crossings per second of the left channel: twice the frequency.
    fn crossings(x: &[f32], rate: f64) -> f64 {
        let l: Vec<f32> = x.chunks(2).map(|f| f[0]).collect();
        let n = l.windows(2).filter(|w| (w[0] <= 0.0) != (w[1] <= 0.0)).count();
        n as f64 / (l.len() as f64 / rate)
    }

    #[test]
    fn resampling_keeps_the_pitch() {
        let x = tone(440.0, 1.0, 44100.0);
        let y = resample(&x, 44100.0, 48000.0);
        assert_eq!(y.len() / 2, 48000);
        assert!((crossings(&y, 48000.0) / 2.0 - 440.0).abs() < 2.0);
    }

    /// The FLACs Prismo made before it wrote their headers right still open.
    #[test]
    fn a_flac_with_its_last_block_for_its_shortest_opens() {
        use crate::export::{Format, Options, encode};
        let x = tone(440.0, 0.5, 48000.0);
        let mut bytes = encode(&x, &Options { format: Format::Flac16, ..Options::default() }).unwrap();
        for last in [3u16, 3520] {
            bytes[8..10].copy_from_slice(&last.to_be_bytes());
            let (back, ..) = decode(Box::new(std::io::Cursor::new(bytes.clone())), Some("flac")).unwrap();
            assert_eq!(back.len(), x.len(), "{last}");
        }
    }

    #[test]
    fn wav_round_trip() {
        let x = tone(220.0, 0.25, 48000.0);
        let p = std::env::temp_dir().join("prismo-pool-test.wav");
        write_wav(&p, &x, 48000).unwrap();
        let a = load(&p, 48000.0).unwrap();
        assert_eq!(a.frames, 12000);
        assert!((a.data[1000] - x[1000]).abs() < 1e-6);
        let b = load(&p, 44100.0).unwrap();
        assert_eq!(b.frames, 11025);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn long_sounds_stream_from_disk() {
        let dir = std::env::temp_dir().join(format!("prismo-stream-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("long.wav");
        // 40 s at 8 kHz, a ramp, so every frame is told apart.
        let n = 8000 * 40;
        let v: Vec<f32> = (0..n)
            .flat_map(|i| {
                let x = (i % 1000) as f32 / 1000.0;
                [x, -x]
            })
            .collect();
        write_wav(&file, &v, 8000).unwrap();
        let a = load(&file, 8000.0).unwrap();
        assert!(a.data.on_disk(), "a long sound is mapped");
        assert_eq!(a.frames, n);
        assert_eq!((a.data[2 * 1234], a.data[2 * 1234 + 1]), (0.234, -0.234));
        assert!(!a.peaks.is_empty());
        // Opened again: the cache is used as it is.
        let b = load(&file, 8000.0).unwrap();
        assert!(b.data.on_disk() && b.data[2 * 999] == v[2 * 999]);
        // A short one stays in memory.
        write_wav(&dir.join("short.wav"), &v[..2 * 8000], 8000).unwrap();
        assert!(!load(&dir.join("short.wav"), 8000.0).unwrap().data.on_disk());
        let cache = cache_file(&file, 8000.0).unwrap();
        let _ = std::fs::remove_file(cache);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
