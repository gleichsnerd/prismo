// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Studio's tape: a loop to lay sounds on, and what goes from it to the song.

use std::time::Instant;

use iced::Color;
use iced::widget::Space;

use crate::audio::Command;
use crate::model::Instrument;
use crate::studio::{self, Dial, Page};
use crate::tape::{LAYERS, Layer};
use crate::ui::neon::*;
use crate::ui::{App, Message};

/// What's asked of the tape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TapeDo {
    /// A layer, or stop recording one.
    Record,
    Go(bool),
    Back,
    /// How long it is, while it's empty.
    Bars(u32),
    Mic(bool),
    Mute(usize),
    /// The last layer
    TakeOff,
    Wipe,
    /// Turned by hand, this fast (None: let go of).
    Spin(Option<f32>),
    Keys,
    Song,
}

impl App {
    /// Tell the player how the tape is now.
    pub(super) fn send_tape(&mut self) {
        let track = self.track.unwrap_or(0);
        let m = &mut self.studio.machine;
        m.tape.track = track;
        m.tape.speed = match m.spin {
            Some((v, _)) => v,
            None if !m.going => 0.0,
            None if m.back => -m.speed,
            None => m.speed,
        };
        let t = Box::new(m.tape.clone());
        self.send(Command::Tape(Some(t)));
    }

    /// Record a layer, or stop what's being recorded.
    pub(in crate::ui) fn tape_record(&mut self) {
        if self.output.is_none() {
            self.status = "No sound. Open Setup below to choose where to play".into();
            return;
        }
        if let Some(i) = self.studio.machine.tape.onto.take() {
            // Called off: it was never a whole layer.
            self.studio.machine.tape.layers[i] = None;
            self.status = "Stopped. That layer's gone".into();
            return self.send_tape();
        }
        let (tempo, bar, rate) = (self.set.tempo, self.set.beats_per_bar.max(1) as f64, self.rate);
        if self.studio.machine.tape.mic && !self.microphone() {
            return;
        }
        let m = &mut self.studio.machine;
        if m.tape.empty() {
            m.tape.frames = ((m.bars as f64 * bar * 60.0 / tempo) * rate).round() as usize;
        }
        let Some(i) = m.tape.layers.iter().position(|l| l.is_none()) else {
            self.status = format!("The tape holds {LAYERS} layers. Take one off first");
            return;
        };
        m.tape.layers[i] = Some(Layer::new(m.tape.frames));
        m.tape.on[i] = true;
        m.tape.onto = Some(i);
        m.going = true;
        m.full = 0;
        self.status = match i {
            0 => "Play something: it starts when you do".into(),
            _ => "Recording once round".into(),
        };
        self.send_tape();
    }

    pub(super) fn tape_tick(&mut self) {
        let m = &mut self.studio.machine;
        // Held still under the finger.
        if let Some((v, when)) = m.spin
            && v != 0.0
            && when.elapsed().as_millis() > 60
        {
            m.spin = Some((0.0, when));
            self.send_tape();
        }
        let m = &mut self.studio.machine;
        if let Some(l) = m.tape.onto.and_then(|i| m.tape.layers[i].as_ref())
            && l.filled() >= m.tape.frames
        {
            m.full += 1;
            // Its end is still being joined to its start on the first.
            if m.full > 1 {
                m.tape.onto = None;
                self.status = "That's a layer. Record another over it, or change the speed".into();
                self.send_tape();
            }
        }
        // What it records from goes with the track that's chosen.
        if self.studio.machine.going && self.track != Some(self.studio.machine.tape.track) {
            self.send_tape();
        }
    }

    pub(in crate::ui) fn tape_do(&mut self, what: TapeDo) {
        let empty = self.studio.machine.tape.empty();
        let m = &mut self.studio.machine;
        match what {
            TapeDo::Record => return self.tape_record(),
            TapeDo::Go(on) => m.going = on,
            TapeDo::Back => m.back = !m.back,
            TapeDo::Bars(n) if empty => m.bars = n,
            TapeDo::Bars(_) => self.status = "Its length is set by the first layer. Wipe it to change that".into(),
            TapeDo::Mic(on) => {
                m.tape.mic = on;
                if on {
                    self.microphone();
                }
            }
            TapeDo::Mute(i) => {
                m.spin = None;
                if let Some(on) = m.tape.on.get_mut(i) {
                    *on = !*on;
                }
            }
            TapeDo::TakeOff => {
                m.tape.onto = None;
                if let Some(l) = m.tape.layers.iter_mut().rev().find(|l| l.is_some()) {
                    *l = None;
                }
            }
            TapeDo::Wipe => {
                m.tape.layers = Default::default();
                m.tape.onto = None;
                m.going = false;
            }
            TapeDo::Spin(v) => m.spin = v.map(|v| (v, Instant::now())),
            TapeDo::Keys => {
                let sound = m.tape.mixed(self.rate);
                self.studio.machine.going = false;
                self.set_tune(None);
                self.send_tape();
                self.make_keys("Tape", &sound);
                return self.studio_page(Page::Recording);
            }
            TapeDo::Song => return self.tape_to_song(),
        }
        self.send_tape();
    }

    /// Once round the tape, as audio at the playhead.
    fn tape_to_song(&mut self) {
        let sound = self.studio.machine.tape.mixed(self.rate);
        let dir = self.recordings_dir();
        let path = crate::mine::free_path(&dir, "Tape");
        if let Err(e) = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| crate::pool::write_wav(&path, &sound, self.rate as u32))
        {
            self.status = format!("Couldn't write it: {e}");
            return;
        }
        let here = self.track;
        let _ = self.own_audio(vec![(path, Ok(std::sync::Arc::new(crate::pool::Audio::new(sound))))]);
        self.track = here;
        let bar = crate::time::position(&self.set, self.playhead.max(0.0)).0;
        self.status = format!("The tape's in your song, on a track of its own from bar {bar}");
    }

    pub(super) fn tape_dials(&self) -> [Dial; 4] {
        let m = &self.studio.machine;
        let share = |x: f32| if x < 0.005 { "Off".to_string() } else { format!("{:.0}%", x * 100.0) };
        let speed = match m.speed {
            v if (v - 1.0).abs() < 0.01 => "As it was".into(),
            v if (v - 0.5).abs() < 0.005 => "Half".into(),
            v if (v - 2.0).abs() < 0.01 => "Double".into(),
            v if (v - 0.25).abs() < 0.003 => "Quarter".into(),
            v => format!("{v:.2} times"),
        };
        let dial = Dial::new;
        [
            dial("Speed", ((m.speed.log2() + 2.0) / 3.0).clamp(0.0, 1.0), speed, "Slower is lower, faster is higher"),
            dial("Wobble", m.tape.wobble, share(m.tape.wobble), "A tired machine that can't keep its speed"),
            dial("Warmth", m.tape.warmth, share(m.tape.warmth), "Old tape: softer, and thicker"),
            dial("Loudness", m.tape.loudness, share(m.tape.loudness), "The tape against what you play over it"),
        ]
    }

    /// What can be done with the tape, along the top of it.
    pub(super) fn tape_buttons<'a>(
        &self,
        mut r: iced::widget::Row<'a, Message>,
        c: Color,
    ) -> iced::widget::Row<'a, Message> {
        let m = &self.studio.machine;
        let t = |label: &'static str, on, d| word(label, on, c, Message::StudioTape(d));
        let now = |label: &'static str, c, d| word_in(label, c, Message::StudioTape(d));
        let empty = m.tape.empty();
        if empty {
            for n in [1, 2, 4] {
                r = r.push(t(["1 bar", "2 bars", "4 bars"][n as usize / 2], m.bars == n, TapeDo::Bars(n)));
            }
            r = r.push(Space::new().width(6));
        }
        r = r
            .push(t("This track", !m.tape.mic, TapeDo::Mic(false)))
            .push(t("Microphone", m.tape.mic, TapeDo::Mic(true)))
            .push(Space::new().width(6));
        let recording = m.tape.onto.is_some();
        r = r.push(now(if recording { "Stop recording" } else { "Record a layer" }, RED, TapeDo::Record));
        if empty {
            return r;
        }
        r.push(now(if m.going { "Stop" } else { "Play" }, if m.going { c } else { WHITE }, TapeDo::Go(!m.going)))
            .push(t("Backwards", m.back, TapeDo::Back))
            .push(t("Take one off", false, TapeDo::TakeOff))
            .push(t("Wipe it", false, TapeDo::Wipe))
            .push(Space::new().width(6))
            .push(now("Play it on the keys", WHITE, TapeDo::Keys))
            .push(now("Put it in the song", WHITE, TapeDo::Song))
    }
}

/// The Speed dial: a quarter to double, with places that are easy to find.
pub(super) fn tape_speed(x: f32) -> f32 {
    let v = 2f32.powf(x.clamp(0.0, 1.0) * 3.0 - 2.0);
    [0.25, 0.5, 1.0, 2.0].into_iter().find(|s| (v / s - 1.0).abs() < 0.035).unwrap_or(v)
}

/// The outline of a sampler's sound: a recording's own, or a note of a built-in one.
pub(super) fn tape(inst: &Instrument) -> Vec<[f32; studio::POINTS]> {
    let audio: Vec<f32> = match inst {
        Instrument::Sampler { sample: Some(r), .. } => match crate::mine::recording(&r.path, 48000.0) {
            Ok(a) => a.data.to_vec(),
            Err(_) => return vec![],
        },
        _ => {
            let Some(mut r) = crate::instrument::Running::new(inst, 48000.0) else { return vec![] };
            r.note_on(57, 0.8);
            let mut out = vec![0f32; 48000 * 2 * 2];
            for b in out.chunks_mut(512) {
                let n = b.len() / 2;
                r.render_add(b, n);
            }
            out
        }
    };
    outline(&audio)
}

/// The same, of a sound file.
pub(super) fn tape_of(path: Option<&str>) -> Vec<[f32; studio::POINTS]> {
    let read = path.and_then(|p| crate::mine::recording(p, 48000.0).ok());
    read.map_or(vec![], |a| outline(&a.data))
}

fn outline(audio: &[f32]) -> Vec<[f32; studio::POINTS]> {
    // Four lines' worth of points, end to end: finer than one.
    let n = studio::POINTS * 4;
    let step = (audio.len() / n).max(1);
    let mut v: Vec<f32> = audio.chunks(step).take(n).map(|c| c.iter().fold(0f32, |m, x| m.max(x.abs()))).collect();
    v.resize(n, 0.0);
    let peak = v.iter().fold(1e-4f32, |m, x| m.max(*x));
    v.chunks(studio::POINTS).map(|c| std::array::from_fn(|i| c[i] / peak)).collect()
}
