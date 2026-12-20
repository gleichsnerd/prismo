// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The sound pool: audio files read once, at the engine's rate, shared by every clip that plays
//! them. Also what's made from them: stretched copies for warped clips (pitch kept), and the
//! overview each clip draws its waveform from.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// Audio in memory: stereo, interleaved, at the pool's rate.
pub struct Audio {
    pub data: Vec<f32>,
    pub frames: usize,
    /// min and max of each channel-summed stretch of PEAK frames, for drawing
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
        let frames = data.len() / 2;
        let peaks = data
            .chunks(PEAK * 2)
            .map(|c| {
                c.chunks(2).fold((0f32, 0f32), |(lo, hi), f| {
                    let v = 0.5 * (f[0] + f.get(1).copied().unwrap_or(f[0]));
                    (lo.min(v), hi.max(v))
                })
            })
            .collect();
        Audio { data, frames, peaks }
    }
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

/// A stretched copy's key: the sound, how much longer it is (×1000), and its transpose (cents).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Variant {
    pub sound: u64,
    pub length_milli: i64,
    pub cents: i32,
}

impl Variant {
    pub fn length(&self) -> f64 {
        self.length_milli as f64 / 1000.0
    }
}

/// The pool: sounds by id and their stretched copies. Cloned cheaply (it's all Arcs) and sent
/// to the player whole when it changes.
#[derive(Clone, Default)]
pub struct Pool {
    pub rate: f64,
    pub sounds: HashMap<u64, Arc<Audio>>,
    pub variants: HashMap<Variant, Arc<Audio>>,
}

/// Read an audio file (WAV, AIFF, FLAC, MP3, Ogg Vorbis) and bring it to `rate`, stereo.
pub fn load(path: &Path, rate: f64) -> Result<Audio, String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("can't read it: {e}"))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or("no audio in it")?;
    let id = track.id;
    let src_rate = track.codec_params.sample_rate.ok_or("no sample rate")? as f64;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("can't decode it: {e}"))?;
    let mut out: Vec<f32> = Vec::new();
    loop {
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
        for f in buf.samples().chunks(ch.max(1)) {
            let (l, r) = if ch >= 2 { (f[0], f[1]) } else { (f[0], f[0]) };
            out.push(l);
            out.push(r);
        }
    }
    if out.is_empty() {
        return Err("it's empty".into());
    }
    Ok(Audio::new(resample(&out, src_rate, rate)))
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

/// Stretch stereo audio to `length` times as long, pitch kept: WSOLA, 40 ms windows at 50%
/// overlap, each placed where it best continues the last (within ±10 ms).
pub fn stretch(x: &[f32], length: f64, rate: f64) -> Vec<f32> {
    let frames = x.len() / 2;
    if (length - 1.0).abs() < 1e-4 || frames < 16 {
        return x.to_vec();
    }
    let win = ((0.04 * rate) as usize).max(64) & !1;
    let hop = win / 2;
    let seek = (0.01 * rate) as usize;
    let out_frames = (frames as f64 * length) as usize;
    let mut out = vec![0f32; out_frames * 2 + win * 2];
    let mut norm = vec![0f32; out_frames + win];
    let window: Vec<f32> =
        (0..win).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / win as f32).cos()).collect();
    let mut prev_end: Option<usize> = None; // where the last window's natural continuation starts in x
    let mut o = 0usize;
    while o < out_frames {
        let ideal = ((o as f64 / length) as usize).min(frames.saturating_sub(1));
        let start = match prev_end {
            None => ideal,
            Some(p) => {
                // the best match to the natural continuation, near where we should be
                let lo = ideal.saturating_sub(seek);
                let hi = (ideal + seek).min(frames.saturating_sub(win));
                let mut best = (f32::MIN, ideal.min(frames.saturating_sub(1)));
                let cmp = hop.min(512);
                let mut s = lo;
                while s <= hi {
                    let mut c = 0.0;
                    for k in (0..cmp).step_by(2) {
                        if p + k >= frames || s + k >= frames {
                            break;
                        }
                        c += x[2 * (p + k)] * x[2 * (s + k)] + x[2 * (p + k) + 1] * x[2 * (s + k) + 1];
                    }
                    if c > best.0 {
                        best = (c, s);
                    }
                    s += 4;
                }
                best.1
            }
        };
        for k in 0..win {
            let i = start + k;
            if i >= frames || o + k >= norm.len() {
                break;
            }
            let w = window[k];
            out[2 * (o + k)] += x[2 * i] * w;
            out[2 * (o + k) + 1] += x[2 * i + 1] * w;
            norm[o + k] += w;
        }
        prev_end = Some(start + hop);
        o += hop;
    }
    for (i, n) in norm.iter().enumerate().take(out_frames) {
        if *n > 1e-3 {
            out[2 * i] /= n;
            out[2 * i + 1] /= n;
        }
    }
    out.truncate(out_frames * 2);
    out
}

/// A variant: stretched by `length` and shifted by `cents` (the stretch then a resample).
pub fn make_variant(src: &Audio, v: Variant, rate: f64) -> Audio {
    let speed = 2f64.powf(v.cents as f64 / 1200.0);
    let stretched = stretch(&src.data, v.length() * speed, rate);
    Audio::new(if v.cents != 0 { resample(&stretched, rate * speed, rate) } else { stretched })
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
    /// zero crossings per second of the left channel: twice the frequency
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

    #[test]
    fn stretching_keeps_the_pitch() {
        let x = tone(440.0, 1.0, 48000.0);
        let y = stretch(&x, 1.5, 48000.0);
        assert_eq!(y.len() / 2, 72000);
        assert!((crossings(&y[4800..y.len() - 4800], 48000.0) / 2.0 - 440.0).abs() < 6.0);
        let a = Audio::new(x);
        let v = make_variant(&a, Variant { sound: 1, length_milli: 1000, cents: 1200 }, 48000.0);
        assert!((v.frames as i64 - 48000).abs() < 10);
        assert!((crossings(&v.data[4800..v.data.len() - 4800], 48000.0) / 2.0 - 880.0).abs() < 12.0);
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
}
