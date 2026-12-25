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
    /// kilobits a second
    Mp3(u32),
    /// Vorbis quality, 0 .. 10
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
    /// bits per sample, for the ones made of whole numbers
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
    /// bring it to this loudness (integrated LUFS), as far as a -1 dBFS peak allows
    pub lufs: Option<f32>,
    /// triangular dither when the bits are cut
    pub dither: bool,
    /// seconds of tail after the end
    pub tail: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options { format: Format::Wav24, range: Range::Song, rate: 48000, lufs: None, dither: true, tail: 2.0 }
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

/// Render the set as the options say: the audio and what was done to it (gain in dB).
pub fn render(set: &Set, pool: &Pool, o: &Options) -> (Vec<f32>, f32) {
    let rate = o.rate as f64;
    let mut audio = match o.range {
        Range::Song => crate::audio::bounce(set, pool, rate, o.tail),
        Range::Loop => {
            // the song played from the start, the loop cut out (so what rings into it is there)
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
    let mut gain_db = 0.0;
    if let Some(target) = o.lufs {
        let now = loudness(&audio, o.rate);
        if now > -69.0 {
            let peak = audio.iter().fold(0f32, |m, x| m.max(x.abs())).max(1e-9);
            let room = -1.0 - 20.0 * peak.log10();
            gain_db = (target - now).min(room);
            let g = 10f32.powf(gain_db / 20.0);
            for x in &mut audio {
                *x *= g;
            }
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
            let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
                .map_err(|e| format!("{e:?}"))?;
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
        assert!(
            (l - -14.0).abs() < 0.5 || (peak - 10f32.powf(-1.0 / 20.0)).abs() < 0.01,
            "{l} LUFS, peak {peak}, {gain} dB"
        );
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
        // 24-bit WAV reads back as it went in
        o.format = Format::Wav24;
        o.dither = false;
        let bytes = encode(&audio, &o).unwrap();
        let r = hound::WavReader::new(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(r.spec().bits_per_sample, 24);
        assert_eq!(r.len() as usize, audio.len());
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
