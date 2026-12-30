// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Getting audio out: the whole song or the loop, brought to a loudness, in WAV (16 or 24-bit
//! with dither, or 32-bit float), FLAC, MP3 or Ogg Vorbis.

use std::num::{NonZeroU8, NonZeroU32};

use crate::devices::Loudness;
use crate::model::Set;
use crate::pool::Pool;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Wav16,
    Wav24,
    WavFloat,
    Flac16,
    Flac24,
    /// Kilobits a second
    Mp3(u32),
    /// Vorbis quality, 0 .. 10.
    Ogg(u8),
}

impl Format {
    pub const ALL: [Format; 7] = [
        Format::Wav24,
        Format::Wav16,
        Format::WavFloat,
        Format::Flac24,
        Format::Flac16,
        Format::Mp3(320),
        Format::Ogg(8),
    ];
    pub fn name(self) -> &'static str {
        match self {
            Format::Wav16 => "WAV 16-bit",
            Format::Wav24 => "WAV 24-bit",
            Format::WavFloat => "WAV 32-bit float",
            Format::Flac16 => "FLAC 16-bit",
            Format::Flac24 => "FLAC 24-bit",
            Format::Mp3(_) => "MP3 320",
            Format::Ogg(_) => "Ogg Vorbis",
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            Format::Wav16 | Format::Wav24 | Format::WavFloat => "wav",
            Format::Flac16 | Format::Flac24 => "flac",
            Format::Mp3(_) => "mp3",
            Format::Ogg(_) => "ogg",
        }
    }
    /// Bits per sample, for the ones made of whole numbers.
    fn bits(self) -> Option<u32> {
        match self {
            Format::Wav16 | Format::Flac16 | Format::Mp3(_) => Some(16),
            Format::Wav24 | Format::Flac24 => Some(24),
            _ => None,
        }
    }
}

/// What part of the song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    Song,
    Loop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub format: Format,
    pub range: Range,
    pub rate: u32,
    /// Bring it to this loudness (integrated LUFS), as far as a -1 dBFS peak allows.
    pub lufs: Option<f32>,
    /// Triangular dither when the bits are cut.
    pub dither: bool,
    /// The most seconds it's let ring on for after the end.
    pub tail: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options { format: Format::Wav24, range: Range::Song, rate: 48000, lufs: None, dither: true, tail: RINGS }
    }
}

/// What an export is for, so that nobody has to know what a bit depth is.
pub struct For {
    pub name: &'static str,
    pub words: &'static str,
    format: Format,
    rate: u32,
    lufs: Option<f32>,
}

impl For {
    pub fn options(&self) -> Options {
        Options { format: self.format, rate: self.rate, lufs: self.lufs, ..Options::default() }
    }
    /// Whether these options are this one's.
    pub fn is(&self, o: &Options) -> bool {
        *o == Options { range: o.range, ..self.options() }
    }
}

pub const FOR: [For; 3] = [
    For {
        name: "Send it to someone",
        words: "A small MP3 that plays anywhere",
        format: Format::Mp3(320),
        rate: 44100,
        lufs: Some(-14.0),
    },
    For {
        name: "Release it",
        words: "A WAV for Spotify, Bandcamp and the rest",
        format: Format::Wav24,
        rate: 44100,
        lufs: Some(-14.0),
    },
    For {
        name: "Keep working on it",
        words: "Best quality, at the level you mixed it",
        format: Format::Wav24,
        rate: 48000,
        lufs: None,
    },
];

/// Integrated loudness of stereo interleaved audio.
pub fn loudness(audio: &[f32], rate: u32) -> f32 {
    let mut l = Loudness::new(rate as f32);
    l.feed(audio);
    l.integrated()
}

/// The loudest an export that's brought to a level gets (dB), and the most its peaks are held down
/// by to get it there: more, if it's asked to be really loud.
const CEILING: f32 = -1.0;
fn most_held(lufs: f32) -> f32 {
    if lufs > -12.0 { 16.0 } else { 8.0 }
}

/// The highest a side of some stereo audio gets between one frame and the next: what's played back
/// goes higher in between than any of the numbers do.
fn between(audio: &[f32], frame: usize, side: usize) -> f32 {
    use std::sync::OnceLock;
    const REACH: usize = 6;
    static TAPS: OnceLock<[[f32; 2 * REACH]; 3]> = OnceLock::new();
    let taps = TAPS.get_or_init(|| {
        std::array::from_fn(|k| {
            let at = (k + 1) as f32 / 4.0 + (REACH - 1) as f32;
            std::array::from_fn(|i| {
                let x = (i as f32 - at) * std::f32::consts::PI;
                (x.sin() / x) * (x / (2.0 * REACH as f32)).cos().powi(2)
            })
        })
    });
    let first = (frame + 1).saturating_sub(REACH);
    let Some(near) = audio.get(first * 2..(first + 2 * REACH) * 2).filter(|_| frame + 1 >= REACH) else { return 0.0 };
    let one = |t: &[f32; 2 * REACH]| t.iter().zip(near.chunks(2)).map(|(t, f)| t * f[side]).sum::<f32>().abs();
    taps.iter().map(one).fold(0.0, f32::max)
}

/// How high audio gets at each frame, and on the way to the next.
fn tops(audio: &[f32], over: f32) -> Vec<f32> {
    let own = |f: &[f32]| f.iter().fold(0f32, |m, x| m.max(x.abs()));
    let mut v: Vec<f32> = audio.chunks(2).map(own).collect();
    for i in 0..v.len().saturating_sub(1) {
        // Only where it's loud enough to matter.
        if v[i].max(v[i + 1]) > over * 0.6 {
            let b = between(audio, i, 0).max(between(audio, i, 1));
            v[i] = v[i].max(b);
            v[i + 1] = v[i + 1].max(b);
        }
    }
    v
}

/// Audio turned up by so much, with the moments that would be over the ceiling held down: from
/// just before they come, and let go of gently, so it isn't heard. (In stereo: both sides alike.)
fn raised(audio: &[f32], gain_db: f32, rate: u32) -> Vec<f32> {
    let (gain, top) = (10f32.powf(gain_db / 20.0), 10f32.powf(CEILING / 20.0));
    let mut out: Vec<f32> = audio.iter().map(|x| x * gain).collect();
    // How far each moment has to come down.
    let need: Vec<f32> = tops(&out, top).into_iter().map(|t| (top / t.max(top)).min(1.0)).collect();
    if need.iter().all(|n| *n >= 1.0) {
        return out;
    }
    let ahead = (rate as usize * 4 / 1000).max(1);
    let back = 1.0 - (-1.0 / (0.12 * rate as f32)).exp();
    // The least of what's coming (a queue of those that might be), eased back up after.
    let mut least: std::collections::VecDeque<usize> = Default::default();
    let mut held = Vec::with_capacity(need.len());
    let (mut now, mut next) = (1.0f32, 0);
    for i in 0..need.len() {
        while next < need.len() && next <= i + ahead {
            while least.back().is_some_and(|b| need[*b] >= need[next]) {
                least.pop_back();
            }
            least.push_back(next);
            next += 1;
        }
        while least.front().is_some_and(|f| *f < i) {
            least.pop_front();
        }
        let low = least.front().map_or(1.0, |f| need[*f]);
        now = low.min(now + (1.0 - now) * back);
        held.push(now);
    }
    // Evened out over the time it looks ahead: each of these is low enough for the moment it's for.
    let mut sum = held[0] as f64 * (ahead + 1) as f64;
    for (i, f) in out.chunks_mut(2).enumerate() {
        sum += held[i] as f64 - held[i.saturating_sub(ahead + 1)] as f64;
        let g = (sum / (ahead + 1) as f64) as f32;
        f.iter_mut().for_each(|x| *x *= g);
    }
    out
}

/// The longest a song's let ring on after its last note, in seconds.
pub const RINGS: f64 = 15.0;

/// Ends songs that have been let ring on: a moment after they've died away, all at once so that
/// they still line up. What's going on even then (some echoes never stop) fades.
pub fn end(songs: &mut [&mut Vec<f32>], rate: f64, tail: f64) {
    const QUIET: f32 = 0.0004; // -68 dB
    let frames = songs.iter().map(|s| s.len() / 2).max().unwrap_or(0);
    let over = frames.saturating_sub((tail * rate) as usize);
    let last = songs.iter().filter_map(|s| s.iter().rposition(|x| x.abs() > QUIET)).max().map_or(0, |i| i / 2);
    let to = (last + (0.3 * rate) as usize).max(over + (tail.min(0.5) * rate) as usize).min(frames);
    let fade = ((tail / 4.0).min(4.0) * rate) as usize;
    for s in songs {
        s.truncate(to * 2);
        if last + 2 >= frames && fade > 0 {
            let from = ((to - fade.min(to)) * 2).min(s.len());
            for (i, f) in s[from..].chunks_mut(2).enumerate() {
                let left = 1.0 - i as f32 / fade as f32;
                f.iter_mut().for_each(|x| *x *= left * left);
            }
        }
    }
}

/// Render the set as the options say: the audio and what was done to it (gain in dB).
pub fn render(set: &Set, pool: &Pool, o: &Options) -> (Vec<f32>, f32) {
    let rate = o.rate as f64;
    let mut audio = match o.range {
        Range::Song => crate::audio::bounce(set, pool, rate, o.tail),
        Range::Loop => {
            // The song played from the start, the loop cut out (so what rings into it is there).
            let mut s = set.clone();
            let end = s.loop_end;
            for t in s.tracks.iter_mut() {
                t.clips.retain(|c| c.start < end);
            }
            let all = crate::audio::bounce(&s, pool, rate, o.tail);
            let a = (s.seconds(s.loop_start) * rate) as usize;
            let b = ((s.seconds(end) + o.tail) * rate) as usize;
            all[(a * 2).min(all.len())..(b * 2).min(all.len())].to_vec()
        }
    };
    end(&mut [&mut audio], rate, o.tail);
    let mut gain_db = 0.0;
    if let Some(target) = o.lufs {
        let now = loudness(&audio, o.rate);
        if now > -69.0 {
            let peak = audio.iter().fold(0f32, |m, x| m.max(x.abs())).max(1e-9);
            let (room, held) = (CEILING - 20.0 * peak.log10(), most_held(target));
            gain_db = (target - now).min(room + held);
            let mut out = raised(&audio, gain_db, o.rate);
            // What's held down makes it a little quieter: that's made up for.
            for _ in 0..8 {
                let short = target - loudness(&out, o.rate);
                if gain_db <= room || short.abs() < 0.1 || (short > 0.0 && gain_db >= room + held) {
                    break;
                }
                gain_db = (gain_db + short * 1.3).min(room + held);
                out = raised(&audio, gain_db, o.rate);
            }
            audio = out;
        }
    }
    (audio, gain_db)
}

/// Whether it's louder than this format can hold, more than once in passing: its tops are cut off.
pub fn too_loud(audio: &[f32], o: &Options) -> bool {
    o.format != Format::WavFloat && audio.iter().filter(|x| x.abs() > 1.001).count() > 20
}

/// Whole numbers at `bits`, with triangular dither if asked.
fn quantize(audio: &[f32], bits: u32, dither: bool) -> Vec<i32> {
    let full = (1i64 << (bits - 1)) as f32 - 1.0;
    let mut seed = 0x1234_5678u32;
    let mut rand = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    audio
        .iter()
        .map(|x| {
            let d = if dither { rand() - rand() } else { 0.0 };
            (x.clamp(-1.0, 1.0) * full + d).round().clamp(-full - 1.0, full) as i32
        })
        .collect()
}

/// The file's bytes.
pub fn encode(audio: &[f32], o: &Options) -> Result<Vec<u8>, String> {
    let rate = o.rate;
    match o.format {
        Format::WavFloat => Ok(crate::audio::wav(audio, rate)),
        Format::Wav16 | Format::Wav24 => {
            let bits = o.format.bits().unwrap();
            let q = quantize(audio, bits, o.dither);
            let mut out = std::io::Cursor::new(Vec::new());
            let spec = hound::WavSpec {
                channels: 2,
                sample_rate: rate,
                bits_per_sample: bits as u16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut w = hound::WavWriter::new(&mut out, spec).map_err(|e| e.to_string())?;
            for s in q {
                w.write_sample(s).map_err(|e| e.to_string())?;
            }
            w.finalize().map_err(|e| e.to_string())?;
            Ok(out.into_inner())
        }
        Format::Flac16 | Format::Flac24 => {
            use flacenc::component::BitRepr;
            use flacenc::error::Verify;
            let bits = o.format.bits().unwrap();
            let q = quantize(audio, bits, o.dither);
            let config = flacenc::config::Encoder::default().into_verified().map_err(|e| format!("{e:?}"))?;
            let source = flacenc::source::MemSource::from_samples(&q, 2, bits as usize, rate as usize);
            let mut stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
                .map_err(|e| format!("{e:?}"))?;
            // The shortest block leaves out the last one (RFC 9639, 8.2), which flacenc counts. Readers
            // take that for blocks of many lengths, and find none that fit, or refuse it outright.
            stream
                .stream_info_mut()
                .set_block_sizes(config.block_size, config.block_size)
                .map_err(|e| e.to_string())?;
            let mut sink = flacenc::bitsink::ByteSink::new();
            stream.write(&mut sink).map_err(|e| format!("{e:?}"))?;
            Ok(sink.as_slice().to_vec())
        }
        Format::Mp3(kbps) => {
            use mp3lame_encoder::{Bitrate, Builder, FlushNoGap, InterleavedPcm, Quality};
            let mut b = Builder::new().ok_or("no MP3 encoder")?;
            b.set_num_channels(2).map_err(|e| e.to_string())?;
            b.set_sample_rate(rate).map_err(|e| e.to_string())?;
            let br = match kbps {
                ..=128 => Bitrate::Kbps128,
                129..=192 => Bitrate::Kbps192,
                193..=256 => Bitrate::Kbps256,
                _ => Bitrate::Kbps320,
            };
            b.set_brate(br).map_err(|e| e.to_string())?;
            b.set_quality(Quality::Best).map_err(|e| e.to_string())?;
            let mut enc = b.build().map_err(|e| e.to_string())?;
            let pcm: Vec<i16> = quantize(audio, 16, o.dither).into_iter().map(|x| x as i16).collect();
            let mut out: Vec<u8> = Vec::new();
            for chunk in pcm.chunks(2 * 4096) {
                out.reserve(mp3lame_encoder::max_required_buffer_size(chunk.len() / 2));
                let n = enc.encode(InterleavedPcm(chunk), out.spare_capacity_mut()).map_err(|e| e.to_string())?;
                unsafe { out.set_len(out.len() + n) };
            }
            out.reserve(7200);
            let n = enc.flush::<FlushNoGap>(out.spare_capacity_mut()).map_err(|e| e.to_string())?;
            unsafe { out.set_len(out.len() + n) };
            Ok(out)
        }
        Format::Ogg(q) => {
            let mut out: Vec<u8> = Vec::new();
            {
                let mut b = vorbis_rs::VorbisEncoderBuilder::new(
                    NonZeroU32::new(rate).ok_or("no rate")?,
                    NonZeroU8::new(2).unwrap(),
                    &mut out,
                )
                .map_err(|e| e.to_string())?;
                b.bitrate_management_strategy(vorbis_rs::VorbisBitrateManagementStrategy::QualityVbr {
                    target_quality: (q.min(10) as f32 / 10.0).clamp(-0.1, 1.0),
                });
                let mut enc = b.build().map_err(|e| e.to_string())?;
                for chunk in audio.chunks(2 * 4096) {
                    let l: Vec<f32> = chunk.iter().step_by(2).copied().collect();
                    let r: Vec<f32> = chunk.iter().skip(1).step_by(2).copied().collect();
                    enc.encode_audio_block([l, r]).map_err(|e| e.to_string())?;
                }
                enc.finish().map_err(|e| e.to_string())?;
            }
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_writes() {
        let set = Set::demo();
        let pool = Pool::default();
        let mut o = Options { tail: 0.5, ..Options::default() };
        o.range = Range::Loop;
        o.lufs = Some(-14.0);
        let (audio, gain) = render(&set, &pool, &o);
        let secs = audio.len() as f64 / 2.0 / 48000.0;
        let want = set.seconds(set.loop_end) - set.seconds(set.loop_start) + 0.5;
        assert!((secs - want).abs() < 0.05, "{secs} vs {want}");
        let l = loudness(&audio, 48000);
        let peak = audio.iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!((l - -14.0).abs() < 0.3 && peak <= 0.8925, "{l} LUFS, peak {peak}, {gain} dB");
        for f in Format::ALL {
            o.format = f;
            let bytes = encode(&audio, &o).unwrap_or_else(|e| panic!("{}: {e}", f.name()));
            assert!(bytes.len() > 1000, "{}", f.name());
            let magic: &[u8] = match f.extension() {
                "wav" => b"RIFF",
                "flac" => b"fLaC",
                "ogg" => b"OggS",
                _ => &bytes[..0],
            };
            assert!(bytes.starts_with(magic), "{}", f.name());
        }
        // 24-bit WAV reads back as it went in.
        o.format = Format::Wav24;
        o.dither = false;
        let bytes = encode(&audio, &o).unwrap();
        let r = hound::WavReader::new(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(r.spec().bits_per_sample, 24);
        assert_eq!(r.len() as usize, audio.len());
    }

    /// A FLAC opens again, all of it, however its length falls into blocks.
    #[test]
    fn a_flac_reads_back() {
        for frames in [1000, 4096, 3 * 4096, 3 * 4096 + 1, 3 * 4096 + 15, 3 * 4096 + 1000, 48000] {
            let audio: Vec<f32> = (0..frames * 2).map(|i| (i as f32 * 0.03).sin() * 0.5).collect();
            for (format, close) in [(Format::Flac16, 1e-4), (Format::Flac24, 1e-6)] {
                let o = Options { format, dither: false, ..Options::default() };
                let bytes = encode(&audio, &o).unwrap();
                let (back, channels, rate) =
                    crate::pool::decode(Box::new(std::io::Cursor::new(bytes)), Some("flac")).unwrap();
                assert_eq!((back.len(), channels, rate), (audio.len(), 2, o.rate as f64), "{frames}");
                assert!(back.iter().zip(&audio).all(|(a, b)| (a - b).abs() < close), "{frames}");
            }
        }
    }

    /// An export's as loud as it says it'll be, whatever the song's peaks, and never over the top.
    #[test]
    fn it_is_as_loud_as_it_says() {
        for (pad, bass) in [("Glass pad", "Reese"), ("Warm pad", "Round bass"), ("Velvet", "Deep sub")] {
            for volume in [-6.0, -15.0, 3.0] {
                let mut s = Set::demo();
                s.tracks[0].instrument = crate::model::Instrument::prism(Some(pad));
                s.tracks[1].instrument = crate::model::Instrument::prism(Some(bass));
                s.tracks.iter_mut().for_each(|t| t.volume = volume);
                for lufs in [-9.0, -14.0, -16.0, -23.0] {
                    let o = Options { lufs: Some(lufs), ..Options::default() };
                    let (a, _) = render(&s, &Pool::default(), &o);
                    let (l, peak) = (loudness(&a, 48000), a.iter().fold(0f32, |m, x| m.max(x.abs())));
                    assert!((l - lufs).abs() < 0.3 && peak <= 0.8925, "{pad} {volume} {lufs}: {l} {peak}");
                    let high = tops(&a, 0.89).into_iter().fold(0f32, f32::max);
                    assert!(high < 0.905, "between the numbers, too: {high}");
                }
            }
        }
    }

    /// A song ends when it's died away, not in the middle of its last echo.
    #[test]
    fn it_rings_out() {
        let ends = |fx: Option<&str>| {
            let mut s = Set::demo();
            if let Some(ds) = fx.and_then(|n| crate::presets::get(None, n)) {
                let ds = ds.into_iter().map(|d| crate::model::Device { id: s.new_id(), ..d }).collect();
                s.tracks[0].devices = ds;
            }
            let (a, _) = render(&s, &Pool::default(), &Options::default());
            let last = a[a.len() - 960..].iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!(last < 0.001, "{fx:?}: {last}");
            a.len() as f64 / 96000.0 - s.seconds(s.length())
        };
        let (dry, wet) = (ends(None), ends(Some("Deep space")));
        assert!((0.5..3.0).contains(&dry), "no long silence after: {dry}");
        assert!((5.0..=15.01).contains(&wet), "{wet}");
        // Tracks apart end together.
        let (mut a, mut b) = (vec![0.5f32; 96000 * 4], vec![0.0; 96000 * 4]);
        a[96000 * 3..].fill(0.0);
        end(&mut [&mut a, &mut b], 48000.0, 3.0);
        assert!(a.len() == b.len() && a.len() < 96000 * 4 && a[96000 * 3 - 1] == 0.5);
    }

    /// Only the moments that are too loud are touched, and smoothly.
    #[test]
    fn peaks_are_held_down_without_a_click() {
        // A quiet low note with one loud burst in it.
        let x: Vec<f32> = (0..96000)
            .flat_map(|i| {
                let loud = if (48000..50000).contains(&i) { 2.0 } else { 0.4 };
                let v = loud * (i as f32 * 110.0 * std::f32::consts::TAU / 48000.0).sin();
                [v, v * 0.5]
            })
            .collect();
        let y = raised(&x, 0.0, 48000);
        assert!(y.iter().all(|v| v.abs() <= 0.8925));
        assert_eq!(x[..2 * 47000], y[..2 * 47000], "well before it, nothing's changed");
        // How much it was turned down never jumps, and it's the same on both sides.
        let g: Vec<f32> =
            x.chunks(2).zip(y.chunks(2)).filter(|(a, _)| a[0].abs() > 0.05).map(|(a, b)| b[0] / a[0]).collect();
        assert!(g.windows(2).all(|w| (w[1] - w[0]).abs() < 0.05));
        assert!(x.chunks(2).zip(y.chunks(2)).all(|(a, b)| (b[0] * a[1] - b[1] * a[0]).abs() < 1e-5));
        assert!(g.last().unwrap() > &0.97, "and it's let go of again");
    }

    /// What's only for listening is in the file, too: that's why it's said before one's made.
    #[test]
    fn a_solo_is_in_the_file() {
        let o = Options { format: Format::Wav24, tail: 0.0, ..Options::default() };
        let whole = render(&Set::demo(), &Pool::default(), &o).0;
        let mut s = Set::demo();
        s.tracks[1].solo = true;
        let one = render(&s, &Pool::default(), &o).0;
        let power = |a: &[f32]| a.iter().map(|x| x * x).sum::<f32>();
        assert!(power(&one) > 0.0 && power(&one) < power(&whole) * 0.8);
        assert!(!too_loud(&whole, &o));
        let up: Vec<f32> = whole.iter().map(|x| x * 40.0).collect();
        assert!(too_loud(&up, &o) && !too_loud(&up, &Options { format: Format::WavFloat, ..o }));
    }

    /// Each track by itself: none that's muted, all of them heard though the song's silenced, and
    /// turned down together if one's too loud.
    #[test]
    fn tracks_by_themselves() {
        let mut s = Set::demo();
        s.master.mute = true;
        s.tracks[2].mute = true;
        s.tracks[1].solo = true;
        let mut of = crate::audio::stems(&s, &Pool::default(), 48000.0, 0.0);
        let peak = |a: &[f32]| a.iter().fold(0f32, |m, x| m.max(x.abs()));
        assert_eq!(of.len(), 3);
        assert!(of.iter().all(|s| peak(&s.1) > 0.01));
        assert_eq!(crate::audio::fit(&mut of), None);
        of[0].1.iter_mut().for_each(|x| *x *= 100.0);
        let (a, b) = (peak(&of[0].1), peak(&of[1].1));
        assert!(crate::audio::fit(&mut of).unwrap() > 0.0);
        assert!(peak(&of[0].1) <= 0.99 && (peak(&of[0].1) / peak(&of[1].1) / (a / b) - 1.0).abs() < 1e-3);
    }
}
