// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The sound card: opening it, what comes in from it, and headphones apart from the song.

use super::*;

/// The sound card. Holds the streams; dropping it stops the audio.
pub struct Output {
    pub(super) _stream: cpal::Stream,
    pub(super) _cue: Option<cpal::Stream>,
    /// Whether there's somewhere to listen privately.
    pub cue: bool,
    pub(super) input: Listening,
    pub output_name: String,
}

/// The sound card's input. It's opened when it's first wanted, not at the start: a system may
/// ask leave to use the microphone, and nobody should be asked who only wants to play. The
/// asking can hold up whoever opens it, so that's a thread of its own, which keeps the stream.
pub(super) struct Listening {
    pub(super) rate: f64,
    pub(super) buffer: cpal::BufferSize,
    /// Which one (None: the system's choice).
    pub(super) device: Option<String>,
    /// Where the input goes, until it's opened.
    pub(super) to: Option<Producer<f32>>,
    /// Its name once it's open, or why it isn't.
    pub(super) got: Arc<OnceLock<Result<String, String>>>,
    /// Dropped, it ends the thread, and the stream with it.
    pub(super) hold: Option<std::sync::mpsc::Sender<()>>,
}

/// How the input is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum InputState {
    /// Nothing has wanted it yet.
    Closed,
    /// On its way (perhaps waiting for leave).
    Opening,
    Open(String),
    Failed(String),
}

impl Output {
    /// Open the input, if it isn't open or opening. Returns at once.
    pub fn listen(&mut self) {
        let l = &mut self.input;
        let Some(to) = l.to.take() else { return };
        let (hold, held) = std::sync::mpsc::channel::<()>();
        let (rate, buffer, got, device) = (l.rate, l.buffer, l.got.clone(), l.device.clone());
        let made = std::thread::Builder::new().name("prismo input".into()).spawn(move || {
            match open_input(device.as_deref(), rate, buffer, to) {
                Ok((_stream, name)) => {
                    let _ = got.set(Ok(name));
                    // Until the output lets go.
                    let _ = held.recv();
                }
                Err(e) => {
                    let _ = got.set(Err(e));
                }
            }
        });
        if let Err(e) = made {
            let _ = l.got.set(Err(e.to_string()));
        }
        l.hold = Some(hold);
    }

    pub fn input(&self) -> InputState {
        match self.input.got.get() {
            Some(Ok(name)) => InputState::Open(name.clone()),
            Some(Err(e)) => InputState::Failed(e.clone()),
            None if self.input.hold.is_some() => InputState::Opening,
            None => InputState::Closed,
        }
    }
}

/// All of a frame or none: a part of one would mix up the inputs from there on.
pub(super) fn push_frame(to: &mut Producer<f32>, f: &[f32; INPUTS]) {
    if to.slots() >= INPUTS {
        for x in f {
            let _ = to.push(*x);
        }
    }
}

/// Sound at one rate brought to another as it comes in: a microphone and speakers seldom agree.
pub struct Resampler {
    /// How far through what comes in each frame out goes.
    pub(super) step: f64,
    pub(super) at: f64,
    /// The last frames in, the newest last.
    pub(super) last: [[f32; INPUTS]; TAPS],
    /// A windowed sinc, at so many places between two frames.
    pub(super) table: Vec<[f32; TAPS]>,
}

pub(super) const TAPS: usize = 32;

pub(super) const PLACES: usize = 256;

impl Resampler {
    pub fn new(from: f64, to: f64) -> Resampler {
        // Going down, what the lower rate can't hold is taken out.
        let cut = (to / from).min(1.0) * 0.94;
        let half = TAPS as f64 / 2.0;
        let table = (0..=PLACES)
            .map(|p| {
                let mut row: [f64; TAPS] = std::array::from_fn(|i| {
                    let x = i as f64 - (half - 1.0) - p as f64 / PLACES as f64;
                    let sinc = if x.abs() < 1e-9 {
                        1.0
                    } else {
                        let y = std::f64::consts::PI * x * cut;
                        y.sin() / y
                    };
                    let w = (std::f64::consts::PI * x / half).cos() * 0.5 + 0.5;
                    if x.abs() >= half { 0.0 } else { sinc * w }
                });
                let sum: f64 = row.iter().sum();
                row.iter_mut().for_each(|v| *v /= sum);
                row.map(|v| v as f32)
            })
            .collect();
        Resampler { step: from / to, at: 0.0, last: [[0.0; INPUTS]; TAPS], table }
    }

    /// Take a frame in; give the frames out (none, one, or several).
    pub fn push(&mut self, f: &[f32; INPUTS], channels: usize, mut out: impl FnMut(&[f32; INPUTS])) {
        self.last.rotate_left(1);
        self.last[TAPS - 1] = *f;
        while self.at < 1.0 {
            let row = &self.table[(self.at * PLACES as f64).round() as usize];
            let mut o = [0f32; INPUTS];
            for (frame, k) in self.last.iter().zip(row) {
                for (o, x) in o.iter_mut().zip(frame).take(channels) {
                    *o += x * k;
                }
            }
            out(&o);
            self.at += self.step;
        }
        self.at -= 1.0;
    }
}

/// Open an input (the default, unless it's named), all its channels into `to`, at `rate`.
pub(super) fn open_input(
    device: Option<&str>,
    rate: f64,
    buffer: cpal::BufferSize,
    mut to: Producer<f32>,
) -> Result<(cpal::Stream, String), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let named = |d: &cpal::Device| d.description().ok().map(|x| x.to_string());
    let d = device
        .and_then(|n| host.input_devices().ok()?.find(|d| named(d).as_deref() == Some(n)))
        .or_else(|| host.default_input_device())
        .ok_or("there's no audio input")?;
    let mut cfg = d.default_input_config().map_err(|e| e.to_string())?;
    if cfg.sample_rate() as f64 != rate {
        // At the output's rate, if it can.
        let want = rate as cpal::SampleRate;
        let ch = cfg.channels();
        if let Some(c) = d.supported_input_configs().ok().and_then(|mut all| {
            all.find(|c| {
                c.sample_format() == cpal::SampleFormat::F32
                    && c.channels() == ch
                    && (c.min_sample_rate()..=c.max_sample_rate()).contains(&want)
            })
        }) {
            cfg = c.with_sample_rate(want);
        }
    }
    let ch = (cfg.channels() as usize).max(1);
    let own = cfg.sample_rate() as f64;
    let mut convert = (own != rate).then(|| Resampler::new(own, rate));
    let mut cfg: cpal::StreamConfig = cfg.into();
    if convert.is_none() {
        cfg.buffer_size = buffer;
    }
    let name = named(&d).unwrap_or_else(|| "Input".into());
    let s = d
        .build_input_stream(
            cfg,
            move |data: &[f32], info: &cpal::InputCallbackInfo| {
                let t = info.timestamp();
                let ago = t.callback.duration_since(t.capture).as_micros().min(500_000) as u32;
                MICROPHONE.store(ago, Ordering::Relaxed);
                for f in data.chunks_exact(ch) {
                    let mut all = [0f32; INPUTS];
                    for (a, x) in all.iter_mut().zip(f) {
                        *a = *x;
                    }
                    if ch == 1 {
                        // One microphone is in the middle.
                        all[1] = all[0];
                    }
                    match &mut convert {
                        Some(c) => c.push(&all, ch.max(2), |o| push_frame(&mut to, o)),
                        None => push_frame(&mut to, &all),
                    }
                }
            },
            |e| eprintln!("prismo: input: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    s.play().map_err(|e| e.to_string())?;
    Ok((s, name))
}

/// The inputs there are: each one's name and how many channels it has. The first is the
/// system's own choice.
pub fn inputs() -> Vec<(String, u16)> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let about = |d: &cpal::Device| {
        let n = d.default_input_config().ok()?.channels();
        Some((d.description().ok()?.to_string(), n))
    };
    let first = host.default_input_device().as_ref().and_then(about);
    let rest = host.input_devices().map(|ds| ds.filter_map(|d| about(&d)).collect::<Vec<_>>()).unwrap_or_default();
    first.iter().cloned().chain(rest.into_iter().filter(|r| Some(r) != first.as_ref())).collect()
}

/// Open the default output and play through it (the input waits for [`Output::listen`]).
/// Which output, at what rate, with what buffer (None: the system's choice).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AudioSetup {
    pub device: Option<String>,
    /// What to record from.
    #[serde(default)]
    pub input: Option<String>,
    /// Where to listen privately: a sound card of its own, or `NEXT` for the same one's next two.
    #[serde(default)]
    pub cue: Option<String>,
    pub rate: Option<u32>,
    pub buffer: Option<u32>,
    /// Cores to play on (None: all of them).
    #[serde(default)]
    pub cores: Option<usize>,
}

/// The outputs there are, by name.
pub fn outputs() -> Vec<String> {
    use cpal::traits::{DeviceTrait, HostTrait};
    cpal::default_host()
        .output_devices()
        .map(|ds| ds.filter_map(|d| d.description().ok().map(|x| x.to_string())).collect())
        .unwrap_or_default()
}

/// To listen privately through the main sound card's third and fourth outputs.
pub const NEXT: &str = "Outputs 3 and 4";

/// How many outputs a sound card has (None: the system's choice).
pub fn channels(device: Option<&str>) -> u16 {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let named = |d: &cpal::Device| d.description().ok().map(|x| x.to_string());
    device
        .and_then(|n| host.output_devices().ok()?.find(|d| named(d).as_deref() == Some(n)))
        .or_else(|| host.default_output_device())
        .and_then(|d| d.default_output_config().ok())
        .map_or(2, |c| c.channels())
}

/// Sound from one card's clock played by another's: what's waiting is kept to a few hundredths
/// of a second, however the two drift apart.
pub(super) struct Catch {
    pub(super) from: Consumer<f32>,
    pub(super) turn: Resampler,
    pub(super) ready: std::collections::VecDeque<(f32, f32)>,
    /// Frames that should be waiting.
    pub(super) hold: usize,
    pub(super) going: bool,
}

impl Catch {
    pub(super) fn new(from: Consumer<f32>, rate: f64, own: f64) -> Catch {
        Catch {
            from,
            turn: Resampler::new(rate, own),
            ready: std::collections::VecDeque::with_capacity(4096),
            hold: (rate * 0.03) as usize,
            going: false,
        }
    }
    pub(super) fn next(&mut self) -> (f32, f32) {
        let waiting = self.from.slots() / 2;
        if waiting > self.hold * 4 {
            for _ in 0..(waiting - self.hold) * 2 {
                let _ = self.from.pop();
            }
        }
        // Once it's run dry, it waits till there's enough again.
        self.going = waiting > if self.going { 0 } else { self.hold };
        while self.going && self.ready.is_empty() {
            let (Ok(l), Ok(r)) = (self.from.pop(), self.from.pop()) else { break };
            let mut f = [0.0; INPUTS];
            (f[0], f[1]) = (l, r);
            let ready = &mut self.ready;
            self.turn.push(&f, 2, |o| ready.push_back((o[0], o[1])));
        }
        self.ready.pop_front().unwrap_or((0.0, 0.0))
    }
}

/// Open another sound card to listen privately through.
pub(super) fn open_cue(name: &str, rate: f64, from: Consumer<f32>) -> Result<cpal::Stream, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let named = |d: &cpal::Device| d.description().ok().map(|x| x.to_string());
    let mut all = host.output_devices().map_err(|e| e.to_string())?;
    let d = all.find(|d| named(d).as_deref() == Some(name)).ok_or("it isn't there")?;
    let cfg: cpal::StreamConfig = d.default_output_config().map_err(|e| e.to_string())?.into();
    let ch = (cfg.channels as usize).max(1);
    let mut catch = Catch::new(from, rate, cfg.sample_rate as f64);
    let s = d
        .build_output_stream(
            cfg,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                for f in data.chunks_mut(ch) {
                    let (l, r) = catch.next();
                    f.fill(0.0);
                    match f {
                        [one] => *one = 0.5 * (l + r),
                        [a, b, ..] => (*a, *b) = (l, r),
                        [] => {}
                    }
                }
            },
            |e| eprintln!("prismo: headphones: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    s.play().map_err(|e| e.to_string())?;
    Ok(s)
}

pub fn open() -> Result<(Output, Handle), String> {
    open_with(&AudioSetup::default())
}

pub fn open_with(setup: &AudioSetup) -> Result<(Output, Handle), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let device = match &setup.device {
        Some(name) => host
            .output_devices()
            .map_err(|e| e.to_string())?
            .find(|d| d.description().ok().map(|x| x.to_string()).as_deref() == Some(name.as_str()))
            .or_else(|| host.default_output_device()),
        None => host.default_output_device(),
    }
    .ok_or("no audio output device")?;
    let default = device.default_output_config().map_err(|e| e.to_string())?;
    let mut config: cpal::StreamConfig = default.into();
    if let Some(r) = setup.rate {
        let ok = device
            .supported_output_configs()
            .map(|mut cs| cs.any(|c| c.min_sample_rate() <= r && c.max_sample_rate() >= r))
            .unwrap_or(false);
        if ok {
            config.sample_rate = r as _;
        }
    }
    if let Some(b) = setup.buffer {
        config.buffer_size = cpal::BufferSize::Fixed(b);
    }
    let channels = config.channels as usize;
    let rate = config.sample_rate as f64;
    let output_name = device.description().map(|d| d.to_string()).unwrap_or_else(|_| "Output".into());
    // The ring the input will fill, once it's wanted.
    let (to, from) = RingBuffer::<f32>::new(rate as usize * INPUTS);
    let input = Listening {
        rate,
        buffer: config.buffer_size,
        device: setup.input.clone(),
        to: Some(to),
        got: Arc::new(OnceLock::new()),
        hold: None,
    };
    let (mut p, h) = player_with_input(rate, Some((from, INPUTS)));
    let all = crate::cores::available();
    p.use_cores(setup.cores.unwrap_or(all).clamp(1, all), false);
    // Somewhere to listen privately: this card's next two outputs, or another card.
    let mut apart = None;
    let mut elsewhere = None;
    if let Some(name) = &setup.cue {
        let (to, from) = RingBuffer::<f32>::new((rate as usize / 4) * 2);
        if name == NEXT {
            if channels >= 4 {
                apart = Some(from);
                p.listen_apart(to);
            }
        } else if *name != output_name
            && let Ok(s) = open_cue(name, rate, from)
        {
            elsewhere = Some(s);
            p.listen_apart(to);
        }
    }
    let cue = apart.is_some() || elsewhere.is_some();
    let mut scratch = vec![0f32; 8192 * 2];
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let frames = data.len() / channels;
                let t = info.timestamp();
                let ahead = t.playback.duration_since(t.callback).as_micros().min(500_000) as u32;
                crate::gear::SPEAKERS.store(ahead, Ordering::Relaxed);
                let mut done = 0;
                while done < frames {
                    let n = (frames - done).min(scratch.len() / 2);
                    p.process(&mut scratch[..n * 2]);
                    for i in 0..n {
                        let frame = &mut data[(done + i) * channels..(done + i + 1) * channels];
                        for (c, x) in frame.iter_mut().enumerate() {
                            *x = if c < 2 { scratch[i * 2 + c] } else { 0.0 };
                        }
                        if let Some(from) = &mut apart {
                            frame[2] = from.pop().unwrap_or(0.0);
                            frame[3] = from.pop().unwrap_or(0.0);
                        }
                        if channels == 1 {
                            frame[0] = 0.5 * (scratch[i * 2] + scratch[i * 2 + 1]);
                        }
                    }
                    done += n;
                }
                crate::effects::go_out(data, channels);
            },
            |e| eprintln!("prismo: audio: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((Output { _stream: stream, _cue: elsewhere, cue, input, output_name }, h))
}

/// A player that nobody hears, keeping time as a sound card would. It stops when this is dropped.
pub struct Silence {
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Silence {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // It has the instruments to put away, which can't be while Prismo's closing under it.
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub fn silence(rate: f64) -> (Silence, Handle) {
    const BLOCK: usize = 256;
    let (mut p, h) = player_with_input(rate, None);
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopped = stop.clone();
    let thread = std::thread::Builder::new()
        .name("silence".into())
        .spawn(move || {
            let mut out = [0f32; BLOCK * 2];
            let mut next = std::time::Instant::now();
            let long = std::time::Duration::from_secs_f64(BLOCK as f64 / rate);
            while !stopped.load(Ordering::Relaxed) {
                p.process(&mut out);
                next += long;
                let now = std::time::Instant::now();
                // Too slow to keep up, it's late from here on, and doesn't rush.
                if next + std::time::Duration::from_millis(200) < now {
                    next = now;
                }
                std::thread::sleep(next.saturating_duration_since(now));
            }
        })
        .expect("a thread starts");
    (Silence { stop, thread: Some(thread) }, h)
}
