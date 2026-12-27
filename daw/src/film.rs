// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A film to make music to: its picture at any moment, found on a thread of its own so the
//! song never waits for it.
//!
//! H.264 in an MP4 or a MOV, which is most of what there is, is read here (OpenH264). Anything
//! else is left to ffmpeg, where the computer has it.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};

use openh264::decoder::{DecodeOptions, Decoder, Flush};
use openh264::formats::YUVSource;

/// The widest a picture's kept: it's for a corner of the screen, or another one.
const WIDEST: usize = 960;

/// The kinds of file one can be.
pub const KINDS: &[&str] = &["mp4", "mov", "m4v", "mkv", "webm", "avi"];

#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Four bytes a dot: red, green, blue, and nothing seen through.
    pub dots: Vec<u8>,
    /// When it comes on, in seconds from the film's start.
    pub at: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct About {
    pub seconds: f64,
    pub width: u32,
    pub height: u32,
    /// Pictures a second
    pub rate: f64,
}

enum Source {
    Own(Box<Own>),
    Ffmpeg(Ffmpeg),
}

/// A film, open.
pub struct Film {
    pub about: About,
    source: Source,
}

impl Film {
    pub fn open(path: &Path) -> Result<Film, String> {
        let why = match Own::open(path) {
            Ok((own, about)) => return Ok(Film { about, source: Source::Own(Box::new(own)) }),
            Err(e) => e,
        };
        match Ffmpeg::open(path) {
            Ok((f, about)) => Ok(Film { about, source: Source::Ffmpeg(f) }),
            // What ffmpeg says of a file nobody could read is no help.
            Err(true) => Err(why),
            Err(false) => Err(format!("{why}. With ffmpeg installed, Prismo can show nearly any film")),
        }
    }

    /// The picture that's on at a moment, unless it's the one there was last.
    pub fn at(&mut self, secs: f64) -> Result<Option<Picture>, String> {
        let secs = secs.clamp(0.0, (self.about.seconds - 1e-6).max(0.0));
        match &mut self.source {
            Source::Own(o) => o.at(secs),
            Source::Ffmpeg(f) => f.at(secs),
        }
    }
}

// ---- H.264 in an MP4 ------------------------------------------------------------------------

struct Sample {
    from: u64,
    size: usize,
    key: bool,
}

struct Own {
    file: std::fs::File,
    samples: Vec<Sample>,
    /// When each picture's on, in the order they're shown.
    shown: Vec<f64>,
    /// For each sample that starts afresh: its place, and that of its picture as shown.
    keys: Vec<(usize, usize)>,
    /// What a decoder has to be told first, and how the lengths in the file are written.
    first: Vec<u8>,
    lengths: usize,
    decoder: Option<Decoder>,
    /// The next sample to go in, and which picture comes out next.
    next: usize,
    out: usize,
    last: Option<usize>,
}

impl Own {
    fn open(path: &Path) -> Result<(Own, About), String> {
        let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        let mp4 = re_mp4::Mp4::read(std::io::BufReader::new(&mut file), size)
            .map_err(|_| "Prismo can't read this kind of film".to_string())?;
        let t = (mp4.tracks().values())
            .find(|t| t.kind == Some(re_mp4::TrackKind::Video))
            .ok_or("there's no picture in it")?;
        let re_mp4::StsdBoxContent::Avc1(avc) = &t.trak(&mp4).mdia.minf.stbl.stsd.contents else {
            return Err("its picture isn't H.264".into());
        };
        let mut first = vec![];
        for n in avc.avcc.sequence_parameter_sets.iter().chain(&avc.avcc.picture_parameter_sets) {
            first.extend_from_slice(&[0, 0, 0, 1]);
            first.extend_from_slice(&n.bytes);
        }
        let scale = t.timescale.max(1) as f64;
        let mut order: Vec<(i64, usize)> =
            t.samples.iter().enumerate().map(|(i, s)| (s.composition_timestamp, i)).collect();
        order.sort();
        let zero = order.first().ok_or("there's nothing in it")?.0;
        let mut place = vec![0; order.len()];
        order.iter().enumerate().for_each(|(k, (_, i))| place[*i] = k);
        let shown: Vec<f64> = order.iter().map(|(at, _)| (at - zero) as f64 / scale).collect();
        let samples: Vec<Sample> =
            t.samples.iter().map(|s| Sample { from: s.offset, size: s.size as usize, key: s.is_sync }).collect();
        let keys: Vec<(usize, usize)> =
            samples.iter().enumerate().filter(|(i, s)| s.key || *i == 0).map(|(i, _)| (i, place[i])).collect();
        let seconds = t.duration as f64 / scale;
        let about = About {
            seconds: seconds.max(shown.last().copied().unwrap_or(0.0)),
            width: t.width as u32,
            height: t.height as u32,
            rate: shown.len() as f64 / seconds.max(1e-3),
        };
        let lengths = avc.avcc.length_size_minus_one as usize % 4 + 1;
        drop(mp4);
        let mut own = Own { file, samples, shown, keys, first, lengths, decoder: None, next: 0, out: 0, last: None };
        // Some that say they're H.264 are of a kind that isn't read here.
        own.at(0.0)?.ok_or("its first picture can't be read")?;
        own.last = None;
        Ok((own, about))
    }

    fn at(&mut self, secs: f64) -> Result<Option<Picture>, String> {
        let want = self.shown.partition_point(|t| *t <= secs + 1e-6).saturating_sub(1);
        if self.last == Some(want) {
            return Ok(None);
        }
        // On from where it is, unless it's behind, or there's a fresh start nearer.
        let key = self.keys[self.keys.partition_point(|k| k.1 <= want).saturating_sub(1)];
        if self.decoder.is_none() || self.out > want || key.1 > self.out {
            let mut d = Decoder::new().map_err(|e| e.to_string())?;
            let _ = d.decode_with_options(&self.first, DecodeOptions::new().flush_after_decode(Flush::NoFlush));
            self.decoder = Some(d);
            (self.next, self.out) = key;
        }
        let at = self.shown[want];
        let mut found = None;
        while found.is_none() && self.next < self.samples.len() {
            let mut bytes = std::mem::take(&mut self.first);
            let start = bytes.len();
            let read = self.sample(self.next, &mut bytes);
            self.next += 1;
            let d = self.decoder.as_mut().ok_or("it's shut")?;
            // One that's spoiled is passed over.
            if read.is_ok()
                && let Ok(Some(p)) =
                    d.decode_with_options(&bytes[start..], DecodeOptions::new().flush_after_decode(Flush::NoFlush))
            {
                if self.out == want {
                    found = Some(picture(&p, at));
                }
                self.out += 1;
            }
            bytes.truncate(start);
            self.first = bytes;
        }
        // The last few wait inside till they're asked for.
        if found.is_none()
            && let Some(mut d) = self.decoder.take()
        {
            for p in d.flush_remaining().map_err(|e| e.to_string())? {
                if self.out <= want {
                    found = Some(picture(&p, at));
                }
                self.out += 1;
            }
        }
        self.last = Some(want);
        Ok(found)
    }

    /// A sample as a decoder wants it: each piece after a mark, not a length.
    fn sample(&mut self, i: usize, out: &mut Vec<u8>) -> std::io::Result<()> {
        let s = &self.samples[i];
        let mut raw = vec![0; s.size];
        self.file.seek(SeekFrom::Start(s.from))?;
        self.file.read_exact(&mut raw)?;
        let mut r = &raw[..];
        while r.len() > self.lengths {
            let long = r[..self.lengths].iter().fold(0usize, |n, b| n << 8 | *b as usize);
            r = &r[self.lengths..];
            let Some(piece) = r.get(..long) else { break };
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(piece);
            r = &r[long..];
        }
        Ok(())
    }
}

/// How big a picture's kept: no wider than it need be, and even.
fn kept(w: usize, h: usize) -> (usize, usize) {
    let by = w.div_ceil(WIDEST).max(1);
    ((w / by).max(2) & !1, (h / by).max(2) & !1)
}

/// A decoded picture, made smaller by taking each few dots together, as red, green and blue.
fn picture(p: &openh264::decoder::DecodedYUV, at: f64) -> Picture {
    let (w, h) = p.dimensions();
    let (sy, su, sv) = p.strides();
    let (y, u, v) = (p.y(), p.u(), p.v());
    let (ow, oh) = kept(w, h);
    let by = (w / ow).max(1);
    // The two ways of writing colour: that of small pictures and that of big ones.
    let (rv, gu, gv, bu) = if h >= 720 { (1.793, 0.213, 0.533, 2.112) } else { (1.596, 0.392, 0.813, 2.017) };
    let mut dots = Vec::with_capacity(ow * oh * 4);
    for r in 0..oh {
        for c in 0..ow {
            let (x0, y0) = (c * by, r * by);
            let mut sum = 0u32;
            for j in 0..by {
                let row = &y[(y0 + j).min(h - 1) * sy + x0..];
                sum += row[..by].iter().map(|v| *v as u32).sum::<u32>();
            }
            let l = (sum as f32 / (by * by) as f32 - 16.0) * 1.164;
            let (cx, cy) = (x0 / 2, y0 / 2);
            let (a, b) = (u[cy * su + cx] as f32 - 128.0, v[cy * sv + cx] as f32 - 128.0);
            dots.extend_from_slice(&[(l + rv * b) as u8, (l - gu * a - gv * b) as u8, (l + bu * a) as u8, 255]);
        }
    }
    Picture { width: ow as u32, height: oh as u32, dots, at }
}

// ---- anything else, by way of ffmpeg ---------------------------------------------------------

struct Ffmpeg {
    path: PathBuf,
    size: (usize, usize),
    rate: f64,
    /// How long after the file begins its picture does (its sound can come first).
    begins: f64,
    run: Option<Child>,
    /// Which picture comes next.
    out: usize,
    last: Option<usize>,
}

/// Whether the computer has ffmpeg.
pub fn has_ffmpeg() -> bool {
    static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAS.get_or_init(|| quiet("ffmpeg").arg("-version").status().is_ok_and(|s| s.success()))
}

fn quiet(what: &str) -> Command {
    // An app that's opened from a Mac's Dock isn't told where Homebrew keeps things.
    let brew = ["/opt/homebrew/bin", "/usr/local/bin"].iter().map(|d| Path::new(d).join(what)).find(|p| p.is_file());
    let mut c = Command::new(brew.unwrap_or(what.into()));
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

impl Ffmpeg {
    /// Or whether there's one to ask.
    fn open(path: &Path) -> Result<(Ffmpeg, About), bool> {
        if !has_ffmpeg() {
            return Err(false);
        }
        let said = quiet("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
            .args([
                "stream=width,height,avg_frame_rate,start_time:format=duration,start_time",
                "-of",
                "default=noprint_wrappers=1",
            ])
            .arg(path)
            .stdout(Stdio::piped())
            .output()
            .map_err(|_| true)?;
        let said = String::from_utf8_lossy(&said.stdout).into_owned();
        let get = |k: &str| said.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::to_string);
        let num = |k: &str| get(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| *v > 0.0);
        let (w, h, seconds) = (num("width").ok_or(true)?, num("height").ok_or(true)?, num("duration").ok_or(true)?);
        let rate = get("avg_frame_rate").and_then(|r| {
            let (a, b) = r.split_once('/')?;
            Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?)
        });
        let rate = rate.filter(|r| r.is_finite() && *r > 0.0).unwrap_or(25.0).min(60.0);
        // Said twice: the picture's, then the file's.
        let starts: Vec<f64> =
            said.lines().filter_map(|l| l.strip_prefix("start_time=")).filter_map(|v| v.parse().ok()).collect();
        let begins = if let [picture, file] = starts[..] { (picture - file).max(0.0) } else { 0.0 };
        let f = Ffmpeg {
            begins,
            path: path.into(),
            size: kept(w as usize, h as usize),
            rate,
            run: None,
            out: 0,
            last: None,
        };
        Ok((f, About { seconds, width: w as u32, height: h as u32, rate }))
    }

    fn at(&mut self, secs: f64) -> Result<Option<Picture>, String> {
        let want = (secs * self.rate + 1e-6) as usize;
        if self.last == Some(want) {
            return Ok(None);
        }
        self.last = Some(want);
        let found = self.find(want)?;
        if found.is_some() || want == 0 {
            return Ok(found);
        }
        // Its sound can go on after its picture: then it's the last there was.
        self.stop();
        let mut last = None;
        for i in want.saturating_sub(self.rate.ceil() as usize)..want {
            match self.find(i)? {
                Some(p) => last = Some(p),
                None => break,
            }
        }
        Ok(last)
    }

    fn find(&mut self, want: usize) -> Result<Option<Picture>, String> {
        let (w, h) = self.size;
        // Begun again where it is, if that's behind or far on.
        if self.run.is_none() || self.out > want || want > self.out + (self.rate * 4.0) as usize {
            self.stop();
            // From a little before it, so it's not just missed.
            let from = (self.begins + (want as f64 - 0.4) / self.rate).max(0.0);
            let run = quiet("ffmpeg")
                .args(["-v", "error", "-ss", &format!("{from:.6}"), "-i"])
                .arg(&self.path)
                .args(["-an", "-vf", &format!("setpts=PTS-STARTPTS,scale={w}:{h},fps={}", self.rate)])
                .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|e| e.to_string())?;
            self.run = Some(run);
            self.out = want;
        }
        let mut dots = vec![0; w * h * 4];
        let mut got = false;
        while self.out <= want {
            let from = self.run.as_mut().and_then(|r| r.stdout.as_mut()).ok_or("it's shut")?;
            if from.read_exact(&mut dots).is_err() {
                self.stop();
                break;
            }
            got = true;
            self.out += 1;
        }
        let at = want as f64 / self.rate;
        Ok(got.then_some(Picture { width: w as u32, height: h as u32, dots, at }))
    }

    fn stop(&mut self) {
        if let Some(mut r) = self.run.take() {
            let _ = r.kill();
            let _ = r.wait();
        }
    }
}

impl Drop for Ffmpeg {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---- on a thread of its own ------------------------------------------------------------------

#[derive(Default)]
struct Asked {
    want: Mutex<(Option<f64>, bool)>,
    bell: Condvar,
    got: Mutex<Option<Picture>>,
}

/// A film that's shown: asked for a moment, it has the picture ready soon after.
pub struct Show {
    pub about: About,
    asked: Arc<Asked>,
}

impl Show {
    pub fn new(mut film: Film) -> Show {
        let asked = Arc::new(Asked::default());
        let about = film.about.clone();
        let on = asked.clone();
        std::thread::spawn(move || {
            loop {
                let secs = {
                    let mut w = on.want.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if w.1 {
                            return;
                        }
                        // Only the last asked for: those it didn't get to are gone by.
                        if let Some(s) = w.0.take() {
                            break s;
                        }
                        w = on.bell.wait(w).unwrap_or_else(|e| e.into_inner());
                    }
                };
                if let Ok(Some(p)) = film.at(secs) {
                    *on.got.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
                }
            }
        });
        Show { about, asked }
    }

    pub fn ask(&self, secs: f64) {
        self.asked.want.lock().unwrap_or_else(|e| e.into_inner()).0 = Some(secs);
        self.asked.bell.notify_one();
    }

    /// A picture that's come since the last.
    pub fn take(&self) -> Option<Picture> {
        self.asked.got.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

impl Drop for Show {
    fn drop(&mut self) {
        self.asked.want.lock().unwrap_or_else(|e| e.into_inner()).1 = true;
        self.asked.bell.notify_one();
    }
}

/// The film again, its picture just as it was, with this sound in place of its own. `from`: how
/// far into the sound (seconds) the film begins, which may be before it.
pub fn with_sound(film: &Path, sound: &Path, from: f64, seconds: f64, to: &Path) -> Result<(), String> {
    let mut c = quiet("ffmpeg");
    c.args(["-v", "error", "-y", "-i"]).arg(film);
    if from > 0.0 {
        c.args(["-ss", &format!("{from:.6}")]);
    } else {
        c.args(["-itsoffset", &format!("{:.6}", -from)]);
    }
    c.arg("-i").arg(sound).args(["-map", "0:v:0", "-map", "1:a:0", "-c:v", "copy", "-c:a", "aac", "-b:a", "256k"]);
    c.args(["-t", &format!("{seconds:.6}")]).arg(to).stderr(Stdio::piped());
    let out = c.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    Err(said.lines().last().unwrap_or("ffmpeg couldn't").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A film whose pictures say which they are: twelve patches, dark or light, count in twos.
    fn film(dir: &Path, name: &str, how: &[&str]) -> Option<PathBuf> {
        if !has_ffmpeg() {
            println!("(there's no ffmpeg here to make one with)");
            return None;
        }
        let to = dir.join(name);
        let raw: Vec<u8> = (0..300usize)
            .flat_map(|n| (0..192 * 144usize).map(move |i| if n >> (i % 192 / 16) & 1 == 1 { 235u8 } else { 20 }))
            .collect();
        std::fs::write(dir.join("raw"), raw).unwrap();
        let ok = quiet("ffmpeg")
            .args(["-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", "192x144", "-r", "30", "-i"])
            .arg(dir.join("raw"))
            .args(["-f", "lavfi", "-i", "sine=440:duration=10", "-shortest", "-c:a", "aac", "-pix_fmt", "yuv420p"])
            .args(how)
            .arg(&to)
            .status();
        assert!(ok.unwrap().success());
        Some(to)
    }

    fn number(p: &Picture) -> usize {
        let at = |c: usize| {
            p.dots[(p.width as usize * (p.height as usize / 2) + c * p.width as usize / 12 + p.width as usize / 24) * 4]
        };
        (0..12).filter(|c| at(*c) > 128).map(|c| 1 << c).sum()
    }

    #[test]
    fn a_film_is_where_its_asked_to_be() {
        let dir = std::env::temp_dir().join(format!("prismo-film-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Pictures kept in another order than they're shown; and a kind that's left to ffmpeg.
        let ways: [(&str, &[&str]); 3] = [
            ("b.mp4", &["-c:v", "libx264", "-bf", "3", "-g", "48"]),
            ("plain.mov", &["-c:v", "libx264", "-bf", "0", "-g", "300"]),
            ("other.mkv", &["-c:v", "ffv1"]),
        ];
        for (name, how) in ways {
            let Some(path) = film(&dir, name, how) else { return };
            let mut f = Film::open(&path).unwrap();
            assert_eq!(matches!(f.source, Source::Own(_)), name != "other.mkv", "{name}");
            assert_eq!((f.about.width, f.about.height, f.about.rate.round()), (192, 144, 30.0));
            assert!((f.about.seconds - 10.0).abs() < 0.1, "{name}: {}", f.about.seconds);
            // On, on again, far on, back, the very end, and past it.
            for want in [0usize, 1, 2, 3, 10, 11, 150, 151, 149, 48, 47, 290, 299, 5] {
                let p = f.at((want as f64 + 0.5) / 30.0).unwrap().unwrap_or_else(|| panic!("{name}: no {want}"));
                assert_eq!(number(&p), want, "{name}");
                assert!((p.at - want as f64 / 30.0).abs() < 1e-3);
                assert!(f.at((want as f64 + 0.7) / 30.0).unwrap().is_none(), "the same one isn't found again");
            }
            assert_eq!(number(&f.at(99.0).unwrap().unwrap()), 299);
        }
        // Its own sound can be brought in.
        let a = crate::pool::load(&dir.join("b.mp4"), 48000.0).unwrap();
        assert!((a.frames as f64 / 48000.0 - 10.0).abs() < 0.1, "{}", a.frames);
        // And it can be given another, from part way into it.
        let sound = dir.join("new.wav");
        let x: Vec<f32> = (0..48000 * 14).flat_map(|i| [if i / 48000 == 3 { 0.5 } else { 0.0 }; 2]).collect();
        crate::pool::write_wav(&sound, &x, 48000).unwrap();
        with_sound(&dir.join("b.mp4"), &sound, 2.0, 10.0, &dir.join("made.mp4")).unwrap();
        let a = crate::pool::load(&dir.join("made.mp4"), 48000.0).unwrap();
        let loud = |s: f64| a.data[(s * 48000.0) as usize * 2].abs() > 0.2;
        assert_eq!((loud(0.7), loud(1.5), loud(2.3)), (false, true, false));
        assert_eq!(number(&Film::open(&dir.join("made.mp4")).unwrap().at(5.01).unwrap().unwrap()), 150);
        // On its own thread, the last asked for is what comes.
        let s = Show::new(Film::open(&dir.join("b.mp4")).unwrap());
        (0..100).for_each(|i| s.ask(i as f64 / 30.0));
        s.ask(7.01);
        let from = std::time::Instant::now();
        while s.take().is_none_or(|p| number(&p) != 210) {
            assert!(from.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        std::fs::write(dir.join("no.mp4"), "nothing").unwrap();
        assert!(Film::open(&dir.join("no.mp4")).is_err() && Film::open(&dir.join("gone.mp4")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
