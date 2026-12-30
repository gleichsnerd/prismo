// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A track's instrument, running: one of the C engines, made from a track's
//! [`model::Instrument`]. Made and freed on the UI thread; played on the audio thread, which
//! only calls note and render functions (none of them allocate).

use std::ffi::CString;
use std::sync::{Arc, Mutex, OnceLock};

use crate::ffi;
use crate::model::{self, Ctl};

/// The factory patches Prism ships (engine/presets), by name.
pub const PRISM_PATCHES: &[(&str, &str)] = &[
    ("Glass pad", include_str!("../../engine/presets/Glass pad.json")),
    ("Reese", include_str!("../../engine/presets/Reese.json")),
    ("Pluck", include_str!("../../engine/presets/Pluck.json")),
    ("Wide saws", include_str!("../../engine/presets/Wide saws.json")),
    ("Wobble", include_str!("../../engine/presets/Wobble.json")),
    ("Comb bell", include_str!("../../engine/presets/Comb bell.json")),
];

/// The sampler's built-in instruments, made in code (as the plugin's are).
pub const SAMPLER_INSTRUMENTS: &[&str] = &["Keys", "Choir"];

/// The largest block the engines are asked to render at once.
pub const MAX_BLOCK: usize = 256;

pub enum Engine {
    Prism(*mut ffi::prismo),
    Kit(*mut ffi::prismo_kit),
    /// With the SoundFont's or the .sfz's sound it plays, if it's one: that has to be there as long as it is.
    Sampler(*mut ffi::prismo_sampler, Option<Arc<crate::fonts::Loaded>>),
    Bodies(Box<crate::bodies::Bodies>),
    Fm(Box<crate::fm::Fm>),
    Gear(Box<crate::gear::Gear>),
    Model(Box<crate::models::Playing>),
    /// A hosted plugin (in `Running::plugin`).
    None,
}

/// An engine, owned. The C engines are single-threaded objects: one thread at a time uses
/// each, which is what moving it between threads (over the ring) gives.
pub struct Running {
    pub engine: Engine,
    pub plugin: Option<Box<crate::clap_host::Processor>>,
    /// Where the pitch wheel is, in semitones.
    bend: f32,
    /// The mod wheel, if it's vibrato here (0 where the sound has a use of its own for it).
    wheel: f32,
    vibrato: f32,
    rate: f64,
    /// How far each key should be from where it usually is, and where the engine has it now.
    tuning: [f32; 128],
    tuned: [f32; 128],
}

unsafe impl Send for Running {}

impl Drop for Running {
    fn drop(&mut self) {
        unsafe {
            match self.engine {
                Engine::None => {}
                Engine::Prism(p) => ffi::prismo_free(p),
                Engine::Kit(k) => ffi::prismo_kit_free(k),
                Engine::Sampler(s, _) => ffi::prismo_sampler_free(s),
                Engine::Bodies(_) | Engine::Fm(_) | Engine::Gear(_) | Engine::Model(_) => {}
            }
        }
    }
}

/// What an MPE controller moves per note.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Expression {
    Bend,
    Pressure,
    Slide,
}

impl Expression {
    pub const ALL: [Expression; 3] = [Expression::Bend, Expression::Pressure, Expression::Slide];
}

impl Running {
    /// Frames it delays its sound by.
    pub fn latency(&self) -> usize {
        if let Engine::Gear(g) = &self.engine {
            return g.late;
        }
        self.plugin.as_ref().map(|p| p.latency() as usize).unwrap_or(0)
    }

    /// The engine for an instrument, at `rate`. None if the engine can't be made.
    pub fn new(inst: &model::Instrument, rate: f32) -> Option<Running> {
        let block = MAX_BLOCK as i32;
        unsafe {
            match inst {
                model::Instrument::Prism { patch, values, .. } => {
                    let p = ffi::prismo_new(rate, block);
                    if p.is_null() {
                        return None;
                    }
                    if let Some(name) = patch
                        && let Some((_, json)) = PRISM_PATCHES.iter().find(|(n, _)| n == name)
                    {
                        apply_prism_json(p, json);
                    }
                    for (osc, d) in (0..3).filter_map(|o| Some((o, inst.table(o)?))) {
                        let (table, len) = (d.samples(), crate::waveform::POINTS as i32);
                        let count = d.waves.len() as i32;
                        ffi::prismo_load_wavetable(p, osc as i32, table.as_ptr(), len, count);
                    }
                    for m in inst.morphs() {
                        let (table, len) = (m.table.samples(), crate::waveform::POINTS as i32);
                        let count = m.table.waves.len() as i32;
                        ffi::prismo_load_morph(p, m.n as i32 - 1, table.as_ptr(), len, count);
                    }
                    for s in inst.shapes() {
                        ffi::prismo_draw_lfo(p, s.lfo as i32 - 1, s.points.as_ptr(), s.points.len() as i32);
                    }
                    for g in inst.samples() {
                        // One that isn't there is silent, and comes back with its file.
                        if let Ok(a) = crate::mine::recording(&g.path, rate) {
                            let frames = (a.data.len() / 2) as i32;
                            ffi::prismo_load_sample_simple(p, g.n as i32 - 1, a.data.as_ptr(), frames, 2, rate, g.note);
                        }
                    }
                    let mut r = Running {
                        engine: Engine::Prism(p),
                        plugin: None,
                        tuning: [0.0; 128],
                        tuned: [0.0; 128],
                        bend: 0.0,
                        wheel: 0.0,
                        vibrato: 0.0,
                        rate: rate as f64,
                    };
                    let sound = crate::sounds::values(inst);
                    if PRISM_PATCHES.iter().any(|(n, _)| Some(*n) == patch.as_deref()) {
                        // It's all there but how loud it's to be beside the others.
                        let level: Vec<_> = sound.iter().filter(|v| v.0 == "out_gain").cloned().collect();
                        r.apply(inst, &level);
                    } else {
                        r.apply(inst, sound);
                    }
                    r.apply(inst, values);
                    Some(r)
                }
                model::Instrument::Kit { values, name } => {
                    let k = ffi::prismo_kit_new(rate, block);
                    if k.is_null() {
                        return None;
                    }
                    let mut r = Running {
                        engine: Engine::Kit(k),
                        plugin: None,
                        tuning: [0.0; 128],
                        tuned: [0.0; 128],
                        bend: 0.0,
                        wheel: 0.0,
                        vibrato: 0.0,
                        rate: rate as f64,
                    };
                    if let Some(n) = name {
                        load_kit(k, n);
                    }
                    r.apply(inst, crate::sounds::values(inst));
                    r.apply(inst, values);
                    Some(r)
                }
                model::Instrument::Own { synth, values, .. } => {
                    let mut r = Running {
                        engine: match synth {
                            model::Synth::Bodies => Engine::Bodies(Box::new(crate::bodies::Bodies::new(rate))),
                            model::Synth::Fm => Engine::Fm(Box::new(crate::fm::Fm::new(rate))),
                        },
                        plugin: None,
                        tuning: [0.0; 128],
                        tuned: [0.0; 128],
                        bend: 0.0,
                        wheel: 0.0,
                        vibrato: 0.0,
                        rate: rate as f64,
                    };
                    r.apply(inst, crate::sounds::values(inst));
                    r.apply(inst, values);
                    Some(r)
                }
                model::Instrument::Model { model, values, samples, .. } => {
                    let mut playing = crate::models::Playing::new(model, rate)?;
                    for g in samples {
                        // One that isn't there is silent, and comes back with its file.
                        if let Ok(a) = crate::mine::recording(&g.path, rate) {
                            playing.give(g.n, &a, g.note, rate);
                        }
                    }
                    let mut r = Running {
                        engine: Engine::Model(Box::new(playing)),
                        plugin: None,
                        tuning: [0.0; 128],
                        tuned: [0.0; 128],
                        bend: 0.0,
                        wheel: 0.0,
                        vibrato: 0.0,
                        rate: rate as f64,
                    };
                    r.apply(inst, crate::sounds::values(inst));
                    r.apply(inst, values);
                    Some(r)
                }
                model::Instrument::Gear { port, channel, program, hear, ms, values } => {
                    let mut r = Running {
                        engine: Engine::Gear(Box::new(crate::gear::Gear::new(
                            port,
                            *channel,
                            *program,
                            hear.is_some(),
                            *ms,
                            rate,
                        ))),
                        plugin: None,
                        tuning: [0.0; 128],
                        tuned: [0.0; 128],
                        bend: 0.0,
                        wheel: 0.0,
                        vibrato: 0.0,
                        rate: rate as f64,
                    };
                    r.apply(inst, values);
                    Some(r)
                }
                model::Instrument::Plugin { .. } => Running::new_plugin(inst, rate).map(|(r, _)| r),
                model::Instrument::Font { path, preset, values, .. } => {
                    let s = ffi::prismo_sampler_new(rate, block);
                    if s.is_null() {
                        return None;
                    }
                    // One that isn't there is silent, and comes back with its file.
                    let font = crate::fonts::load(path, preset).ok();
                    if let Some(f) = &font {
                        f.give(s);
                    }
                    let mut r = Running {
                        engine: Engine::Sampler(s, font),
                        plugin: None,
                        tuning: [0.0; 128],
                        tuned: [0.0; 128],
                        bend: 0.0,
                        wheel: 0.0,
                        vibrato: 0.0,
                        rate: rate as f64,
                    };
                    r.apply(inst, values);
                    Some(r)
                }
                model::Instrument::Sampler { instrument, values, sample } => {
                    let s = ffi::prismo_sampler_new(rate, block);
                    if s.is_null() {
                        return None;
                    }
                    match sample {
                        // One that isn't there is silent, and comes back with its file.
                        Some(r) if !r.zones.is_empty() => load_zones(s, r, rate),
                        Some(r) => {
                            if let Ok(a) = crate::mine::recording(&r.path, rate) {
                                load_recorded(s, r, &a, rate);
                            }
                        }
                        None => load_factory(s, instrument),
                    }
                    let mut r = Running {
                        engine: Engine::Sampler(s, None),
                        plugin: None,
                        tuning: [0.0; 128],
                        tuned: [0.0; 128],
                        bend: 0.0,
                        wheel: 0.0,
                        vibrato: 0.0,
                        rate: rate as f64,
                    };
                    r.apply(inst, values);
                    Some(r)
                }
            }
        }
    }

    /// A plugin instrument: its running end, and its UI end (its window, its state).
    pub fn new_plugin(inst: &model::Instrument, rate: f32) -> Option<(Running, crate::clap_host::Instance)> {
        let model::Instrument::Plugin { path, id, state, values, .. } = inst else { return None };
        let (ui, proc) = crate::clap_host::load(std::path::Path::new(path), id, rate as f64, MAX_BLOCK).ok()?;
        crate::clap_host::params_for(std::path::Path::new(path), id, Some(&ui.params));
        if let Some(s) = state {
            use base64::Engine as _;
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(s) {
                ui.load_state(&bytes);
            }
        }
        let mut r = Running {
            engine: Engine::None,
            plugin: Some(Box::new(proc)),
            tuning: [0.0; 128],
            tuned: [0.0; 128],
            bend: 0.0,
            wheel: 0.0,
            vibrato: 0.0,
            rate: rate as f64,
        };
        r.apply(inst, values);
        Some((r, ui))
    }

    fn apply(&mut self, inst: &model::Instrument, values: &[(String, f32)]) {
        for (id, v) in values {
            if let Some(i) = crate::params::index_of(inst, id) {
                self.set_param(i, *v, true);
            }
        }
    }

    /// Set parameter `i` of the instrument's list (params::instrument): Prism's by engine index,
    /// the kit's own then each pad's, the sampler's. `now` skips the smoothing there is.
    pub fn set_param(&mut self, i: usize, v: f32, now: bool) {
        if let Some(p) = &mut self.plugin {
            p.set_param(i, v);
            return;
        }
        unsafe {
            match self.engine {
                Engine::None => {}
                Engine::Prism(p) => {
                    if now {
                        ffi::prismo_set_now(p, i as i32, v)
                    } else {
                        ffi::prismo_set(p, i as i32, v)
                    }
                }
                Engine::Kit(k) => {
                    let own = ffi::prismo_kit_param_count() as usize;
                    if i < own {
                        ffi::prismo_kit_set(k, i as i32, v);
                    } else {
                        let per = ffi::prismo_kit_pad_param_count() as usize;
                        let (pad, j) = ((i - own) / per, (i - own) % per);
                        if pad < 16 {
                            ffi::prismo_kit_pad_set(k, pad as i32, j as i32, v);
                        }
                    }
                }
                Engine::Sampler(s, _) => ffi::prismo_sampler_set(s, i as i32, v),
                Engine::Bodies(ref mut b) => b.set(i, v),
                Engine::Fm(ref mut f) => f.set(i, v),
                Engine::Gear(ref mut g) => g.set(i, v),
                Engine::Model(ref mut m) => m.set(i, v, now),
            }
        }
    }

    /// The pitch wheel or a controller. The mod wheel is vibrato, unless the sound's own
    /// modulation listens to it.
    pub fn control(&mut self, ctl: Ctl, v: f32) {
        if let Some(p) = &mut self.plugin {
            p.control(ctl, v);
            return;
        }
        if let Engine::Gear(g) = &mut self.engine {
            g.control(ctl, v);
            return;
        }
        if let (Ctl::Pressure, Engine::Model(m)) = (ctl, &mut self.engine) {
            m.pressure(None, v);
            return;
        }
        match (ctl, &self.engine) {
            (Ctl::Bend, _) => self.pitch_bend(v * 2.0),
            (Ctl::Pressure, Engine::Prism(p)) => unsafe { ffi::prismo_pressure(*p, -1, v) },
            (Ctl::WHEEL, Engine::Prism(p)) => {
                let (wheel, sources) = wheel_params();
                let used = sources.iter().any(|(i, n)| unsafe { ffi::prismo_get(*p, *i) }.round() as i32 == *n);
                if let Some(i) = wheel {
                    unsafe { ffi::prismo_set(*p, *i, v) };
                }
                self.set_wheel(if used { 0.0 } else { v });
            }
            (Ctl::Pressure, Engine::Sampler(s, Some(_))) => unsafe { ffi::prismo_sampler_control(*s, 128, v) },
            (Ctl::Cc(n), Engine::Sampler(s, Some(font))) => {
                let (s, own) = (*s, font.wheel);
                unsafe {
                    ffi::prismo_sampler_control(s, n as i32, v);
                    if n == 64 {
                        ffi::prismo_sampler_sustain(s, (v >= 0.5) as i32);
                    }
                }
                if ctl == Ctl::WHEEL {
                    self.set_wheel(if own { 0.0 } else { v });
                }
            }
            (Ctl::WHEEL, Engine::Sampler(..) | Engine::Bodies(_) | Engine::Fm(_) | Engine::Model(_)) => {
                self.set_wheel(v)
            }
            _ => {}
        }
    }

    /// The sustain pedal under a foot. Whoever plays it holds the notes: this is for what else a file's
    /// own instrument does with it, like its thump.
    pub fn pedal(&mut self, down: bool) {
        if let (None, Engine::Sampler(s, Some(_))) = (&self.plugin, &self.engine) {
            unsafe { ffi::prismo_sampler_control(*s, 64, down as i32 as f32) };
        }
    }

    /// Where a controller is when nothing moves it.
    pub fn rest(&self, ctl: Ctl) -> f32 {
        match (ctl, &self.engine) {
            (Ctl::Cc(n), Engine::Sampler(_, Some(font))) => font.begins(n),
            _ => ctl.rest(),
        }
    }

    fn set_wheel(&mut self, v: f32) {
        self.wheel = v;
        if v <= 0.0 {
            self.vibrato = 0.0;
            self.bend_now(self.bend);
        }
    }

    pub fn pitch_bend(&mut self, semitones: f32) {
        self.bend = semitones;
        if let Some(p) = &mut self.plugin {
            p.control(Ctl::Bend, semitones / 2.0);
            return;
        }
        self.bend_now(semitones);
    }

    fn bend_now(&mut self, semitones: f32) {
        unsafe {
            match self.engine {
                Engine::None => {}
                Engine::Prism(p) => ffi::prismo_pitch_bend(p, semitones),
                Engine::Sampler(s, _) => ffi::prismo_sampler_pitch_bend(s, semitones),
                Engine::Bodies(ref mut b) => b.pitch_bend(semitones),
                Engine::Fm(ref mut f) => f.pitch_bend(semitones),
                Engine::Gear(ref mut g) => g.pitch_bend(semitones),
                Engine::Model(ref mut m) => m.pitch_bend(semitones),
                Engine::Kit(_) => {}
            }
        }
    }

    /// MPE: one note's bend (semitones), pressure and slide (0 .. 1). Prism and the
    /// instruments take them; the others play on without.
    pub fn expression(&mut self, key: u8, what: Expression, v: f32) {
        if let Some(p) = &mut self.plugin {
            p.expression(key, what, v);
            return;
        }
        match (&mut self.engine, what) {
            (Engine::Bodies(b), Expression::Bend) => b.note_bend(key, v),
            (Engine::Fm(f), Expression::Bend) => f.note_bend(key, v),
            (Engine::Model(m), Expression::Bend) => m.note_bend(key, v),
            (Engine::Model(m), Expression::Pressure) => m.pressure(Some(key), v),
            (Engine::Model(m), Expression::Slide) => m.slide(key, v),
            _ => {}
        }
        if let Engine::Prism(p) = self.engine {
            unsafe {
                match what {
                    Expression::Bend => ffi::prismo_note_bend(p, key as i32, v),
                    Expression::Pressure => ffi::prismo_pressure(p, key as i32, v),
                    Expression::Slide => ffi::prismo_slide(p, key as i32, v),
                }
            }
        }
    }

    /// Another tuning, from the next note of each key on.
    pub fn tune(&mut self, table: &[f32; 128]) {
        self.tuning = *table;
    }

    pub fn note_on(&mut self, key: u8, velocity: f32) {
        let k = (key & 127) as usize;
        let off = self.tuning[k];
        let moves = self.tuned[k] != off;
        self.tuned[k] = off;
        if let Some(p) = &mut self.plugin {
            p.note_on(key, velocity);
            // A plugin's told of each note, as it forgets.
            if moves || off != 0.0 {
                p.expression(key, Expression::Bend, off);
            }
            return;
        }
        if moves {
            unsafe {
                match self.engine {
                    Engine::Prism(p) => ffi::prismo_tune(p, k as i32, off),
                    Engine::Sampler(s, _) => ffi::prismo_sampler_tune(s, k as i32, off),
                    Engine::Bodies(ref mut b) => b.tune(k, off),
                    Engine::Fm(ref mut f) => f.tune(k, off),
                    Engine::Model(ref mut m) => m.tune(k, off),
                    _ => {}
                }
            }
        }
        unsafe {
            match self.engine {
                Engine::None => {}
                Engine::Prism(p) => ffi::prismo_note_on(p, key as i32, velocity),
                Engine::Kit(k) => ffi::prismo_kit_note_on(k, key as i32, velocity),
                Engine::Sampler(s, _) => ffi::prismo_sampler_note_on(s, key as i32, velocity),
                Engine::Bodies(ref mut b) => b.note_on(key & 127, velocity),
                Engine::Fm(ref mut f) => f.note_on(key & 127, velocity),
                Engine::Gear(ref mut g) => g.note_on(key, velocity),
                Engine::Model(ref mut m) => m.note_on(key & 127, velocity),
            }
        }
    }

    pub fn note_off(&mut self, key: u8) {
        if let Some(p) = &mut self.plugin {
            p.note_off(key);
            return;
        }
        unsafe {
            match self.engine {
                Engine::None => {}
                Engine::Prism(p) => ffi::prismo_note_off(p, key as i32),
                Engine::Kit(k) => ffi::prismo_kit_note_off(k, key as i32),
                Engine::Sampler(s, _) => ffi::prismo_sampler_note_off(s, key as i32),
                Engine::Bodies(ref mut b) => b.note_off(key),
                Engine::Fm(ref mut f) => f.note_off(key),
                Engine::Gear(ref mut g) => g.note_off(key),
                Engine::Model(ref mut m) => m.note_off(key),
            }
        }
    }

    pub fn all_notes_off(&mut self) {
        if let Some(p) = &mut self.plugin {
            p.all_notes_off();
            return;
        }
        unsafe {
            match self.engine {
                Engine::None => {}
                Engine::Prism(p) => ffi::prismo_all_notes_off(p),
                Engine::Kit(_) => {}
                Engine::Sampler(s, _) => ffi::prismo_sampler_all_notes_off(s),
                Engine::Bodies(ref mut b) => b.all_notes_off(),
                Engine::Fm(ref mut f) => f.all_notes_off(),
                Engine::Gear(ref mut g) => g.all_notes_off(),
                Engine::Model(ref mut m) => m.all_notes_off(),
            }
        }
    }

    pub fn set_tempo(&mut self, bpm: f32) {
        if let Engine::Prism(p) = self.engine {
            unsafe { ffi::prismo_set_tempo(p, bpm) }
        }
        if let Engine::Model(m) = &mut self.engine {
            m.set_tempo(bpm);
        }
    }

    /// Add `frames` frames (stereo interleaved) into `out`.
    pub fn render_add(&mut self, out: &mut [f32], frames: usize) {
        if let Some(p) = &mut self.plugin {
            p.process(None, out, frames, true);
            return;
        }
        debug_assert!(out.len() >= frames * 2);
        if self.wheel > 0.0 {
            // Up to a third of a semitone each way, five and a half times a second.
            self.vibrato = (self.vibrato + (5.5 * frames as f64 / self.rate) as f32).fract();
            self.bend_now(self.bend + (self.vibrato * std::f32::consts::TAU).sin() * 0.35 * self.wheel);
        }
        let (o, n) = (out.as_mut_ptr(), frames as i32);
        unsafe {
            match self.engine {
                Engine::None => {}
                Engine::Prism(p) => ffi::prismo_render_add(p, o, n),
                Engine::Kit(k) => ffi::prismo_kit_render_add(k, o, n),
                Engine::Sampler(s, _) => ffi::prismo_sampler_render_add(s, o, n),
                Engine::Bodies(ref mut b) => b.render_add(out, frames),
                Engine::Fm(ref mut f) => f.render_add(out, frames),
                Engine::Gear(ref mut g) => g.render(frames),
                Engine::Model(ref mut m) => m.render_add(out, frames),
            }
        }
    }
}

type WheelParams = (Option<i32>, Vec<(i32, i32)>);

/// Prism's mod wheel, and the parameters that choose what moves what, each with the number that
/// means the mod wheel there.
fn wheel_params() -> &'static WheelParams {
    static P: OnceLock<WheelParams> = OnceLock::new();
    P.get_or_init(|| {
        let all = crate::params::prism();
        let wheel = all.iter().position(|p| p.id == "mod_wheel").map(|i| i as i32);
        let named = |p: &crate::params::ParamSpec| p.choices.iter().position(|c| c.eq_ignore_ascii_case("mod wheel"));
        (wheel, all.iter().enumerate().filter_map(|(i, p)| Some((i as i32, named(p)? as i32))).collect())
    })
}

/// The names of the kit's pads, by note: what the piano roll labels its rows with.
pub fn kit_pads() -> &'static [(u8, String)] {
    static PADS: OnceLock<Vec<(u8, String)>> = OnceLock::new();
    PADS.get_or_init(|| unsafe {
        let k = ffi::prismo_kit_new(48000.0, 64);
        if k.is_null() {
            return Vec::new();
        }
        let pads = (0..16)
            .map(|i| {
                let note = ffi::prismo_kit_pad_note(k, i) as u8;
                let name = ffi::prismo_kit_pad_name(k, i);
                let name = if name.is_null() {
                    format!("Pad {}", i + 1)
                } else {
                    std::ffi::CStr::from_ptr(name).to_string_lossy().into_owned()
                };
                (note, name)
            })
            .collect();
        ffi::prismo_kit_free(k);
        pads
    })
}

pub(crate) unsafe fn set_prism(p: *mut ffi::prismo, id: &str, v: f32) {
    let Ok(c) = CString::new(id) else { return };
    unsafe {
        let i = ffi::prismo_param_find(c.as_ptr());
        if i >= 0 {
            ffi::prismo_set_now(p, i, v);
        }
    }
}

unsafe fn apply_prism_json(p: *mut ffi::prismo, json: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return };
    if let Some(values) = v.get("values").and_then(|v| v.as_object()) {
        for (id, x) in values {
            if let Some(x) = x.as_f64() {
                unsafe { set_prism(p, id, x as f32) };
            }
        }
    }
}

// ---- the sampler's built-in instruments ---------------------------------------------------
// Keys (a struck tone: five roots, two velocity layers, two takes each, and a key-up thunk)
// and Choir (a breathing pad at three roots, looped while held), made at 48 kHz the first
// time one is asked for and shared after. The same recipes as the plugin's factory.c.

const RATE: f64 = 48000.0;

/// A sampler that's only there for others to play the recordings in. It's kept for as long as they
/// are, and nothing changes it.
pub(crate) struct Holds(pub(crate) *mut ffi::prismo_sampler);
unsafe impl Send for Holds {}
unsafe impl Sync for Holds {}
impl Drop for Holds {
    fn drop(&mut self) {
        unsafe { ffi::prismo_sampler_free(self.0) }
    }
}

struct Made {
    /// Each one's frames, and how many channels it has, till they're wanted.
    samples: Mutex<Vec<(Vec<f32>, usize)>>,
    /// The same, made ready to play.
    ready: OnceLock<Holds>,
    zones: Vec<ffi::prismo_sampler_zone>,
    values: Vec<(&'static str, f32)>,
}

impl Made {
    fn add(&mut self, x: (Vec<f32>, usize)) {
        self.samples.get_mut().unwrap_or_else(|e| e.into_inner()).push(x);
    }
    fn count(&mut self) -> usize {
        self.samples.get_mut().unwrap_or_else(|e| e.into_inner()).len()
    }
}

struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        let s = &mut self.0;
        *s ^= *s << 13;
        *s ^= *s >> 17;
        *s ^= *s << 5;
        *s as i32 as f32 / 2147483648.0
    }
}

fn struck(note: f64, bright: f64, take: i32, frames: usize) -> Vec<f32> {
    let mut x = vec![0f32; frames * 2];
    let hz = 440.0 * 2f64.powf((note - 69.0) / 12.0);
    for h in 1..=10 {
        let hf = h as f64;
        let f = hz * hf * (1.0 + 0.0004 * hf * hf);
        if f > RATE * 0.45 {
            break;
        }
        let amp = bright.powi(h - 1) / hf;
        let decay = (-1.0 / ((1.2 + 3.0 / hf + 0.3 * take as f64) * RATE)).exp();
        for c in 0..2 {
            let spread = if c == 1 { 1.0 + 0.0007 * if take != 0 { 1.0 } else { -1.0 } } else { 1.0 };
            let w = 2.0 * std::f64::consts::PI * f * spread / RATE;
            let ph = 0.3 * hf * (c + 1) as f64 + take as f64;
            let (cw, sw) = (w.cos(), w.sin());
            let (mut oc, mut os) = (ph.cos(), ph.sin());
            let mut e = 0.25 * amp;
            for i in 0..frames {
                let (nc, ns) = (oc * cw - os * sw, os * cw + oc * sw);
                oc = nc;
                os = ns;
                x[2 * i + c] += (e * os) as f32;
                e *= decay;
            }
        }
    }
    for i in 0..64 {
        x[2 * i] *= i as f32 / 64.0;
        x[2 * i + 1] *= i as f32 / 64.0;
    }
    x
}

fn choir(note: f64, frames: usize) -> Vec<f32> {
    let mut x = vec![0f32; frames * 2];
    let hz = 440.0 * 2f64.powf((note - 69.0) / 12.0);
    const FORMANT: [f32; 12] = [1.0, 0.6, 0.9, 0.5, 0.35, 0.5, 0.25, 0.15, 0.2, 0.1, 0.08, 0.05];
    for h in 1..=12 {
        let hf = h as f64;
        if hz * hf > RATE * 0.45 {
            break;
        }
        for c in 0..2 {
            for voice in 0..3 {
                let det = 1.0 + (voice as f64 - 1.0) * 0.0035 + c as f64 * 0.0011;
                let w = 2.0 * std::f64::consts::PI * hz * hf * det / RATE;
                let (cw, sw) = (w.cos(), w.sin());
                let ph = hf * 1.7 + voice as f64 * 2.1 + c as f64;
                let (mut oc, mut os) = (ph.cos(), ph.sin());
                let a = 0.06 * FORMANT[h - 1];
                let lw = 2.0 * std::f64::consts::PI * (0.23 + 0.07 * voice as f64 + 0.05 * hf) / RATE;
                let mut level = 0f32;
                for i in 0..frames {
                    if i & 63 == 0 {
                        level = a * (0.75 + 0.25 * ((lw * i as f64) as f32).sin());
                    }
                    let (nc, ns) = (oc * cw - os * sw, os * cw + oc * sw);
                    oc = nc;
                    os = ns;
                    x[2 * i + c] += level * os as f32;
                }
            }
        }
    }
    for i in 0..2400 {
        x[2 * i] *= i as f32 / 2400.0;
        x[2 * i + 1] *= i as f32 / 2400.0;
    }
    x
}

fn zone(sample: usize) -> ffi::prismo_sampler_zone {
    let mut z = ffi::prismo_sampler_zone::default();
    unsafe { ffi::prismo_sampler_zone_init(&mut z, sample as i32) };
    z
}

fn make_keys() -> Made {
    let mut m = Made { samples: Mutex::default(), ready: OnceLock::new(), zones: vec![], values: vec![] };
    let len = (2.5 * RATE) as usize;
    for r in 0..5 {
        let root = 36.0 + 12.0 * r as f32;
        for layer in 0..2 {
            for take in 0..2 {
                m.add((struck(root as f64, if layer == 1 { 0.75 } else { 0.4 }, take, len), 2));
                let mut z = zone(m.count() - 1);
                z.root = root;
                z.key_lo = if r > 0 { root - 6.0 } else { 0.0 };
                z.key_hi = if r < 4 { root + 7.0 } else { 127.0 };
                z.key_fade_lo = if r > 0 { 2.0 } else { 0.0 };
                z.key_fade_hi = if r < 4 { 2.0 } else { 0.0 };
                if layer == 1 {
                    z.vel_lo = 0.45;
                    z.vel_fade_lo = 0.2;
                } else {
                    z.vel_hi = 0.65;
                    z.vel_fade_hi = 0.2;
                }
                z.rr_group = 1 + r * 2 + layer;
                z.rr_slot = take + 1;
                m.zones.push(z);
            }
        }
    }
    let tl = (RATE / 4.0) as usize;
    let mut t = vec![0f32; tl * 2];
    let (mut noise, mut lp) = (Noise(0x12345678), 0f32);
    for i in 0..tl {
        lp += 0.05 * (noise.next() - lp);
        let v = 0.6 * lp * (-(i as f32) / (0.02 * RATE as f32)).exp();
        t[2 * i] = v;
        t[2 * i + 1] = v;
    }
    m.add((t, 2));
    let mut z = zone(m.count() - 1);
    z.trigger = 1;
    z.key_track = 0.0;
    z.gain_db = -12.0;
    z.release_decay_db = 6.0;
    m.zones.push(z);
    m.values = vec![("amp_release", 0.4), ("vel_amp", 0.5), ("volume", -4.0)];
    m
}

fn make_choir() -> Made {
    let mut m = Made { samples: Mutex::default(), ready: OnceLock::new(), zones: vec![], values: vec![] };
    let len = (5.0 * RATE) as usize;
    for r in 0..3 {
        let root = 48.0 + 12.0 * r as f32;
        m.add((choir(root as f64, len), 2));
        let mut z = zone(m.count() - 1);
        z.root = root;
        z.key_lo = if r > 0 { root - 6.0 } else { 0.0 };
        z.key_hi = if r < 2 { root + 5.0 } else { 127.0 };
        z.loop_mode = 1;
        z.loop_start = (1.2 * RATE) as i32;
        z.loop_end = (4.6 * RATE) as i32;
        z.loop_fade = RATE as i32;
        m.zones.push(z);
    }
    m.values = vec![
        ("amp_attack", 0.35),
        ("amp_release", 1.6),
        ("filter", 2.0),
        ("cutoff", 1800.0),
        ("resonance", 0.2),
        ("fenv_amount", 1.5),
        ("fenv_attack", 0.6),
        ("fenv_decay", 2.0),
        ("fenv_sustain", 0.4),
        ("vel_amp", 0.3),
    ];
    m
}

fn factory(name: &str) -> Option<&'static Made> {
    static KEYS: OnceLock<Made> = OnceLock::new();
    static CHOIR: OnceLock<Made> = OnceLock::new();
    match name {
        "Keys" => Some(KEYS.get_or_init(make_keys)),
        "Choir" => Some(CHOIR.get_or_init(make_choir)),
        _ => real(name),
    }
}

/// A real instrument's recordings, read the first time it's asked for and kept.
fn real(name: &str) -> Option<&'static Made> {
    static ALL: [OnceLock<Made>; crate::real::INSTRUMENTS.len()] =
        [const { OnceLock::new() }; crate::real::INSTRUMENTS.len()];
    let i = crate::real::INSTRUMENTS.iter().position(|n| *n == name)?;
    Some(ALL[i].get_or_init(|| {
        let mut m = Made { samples: Mutex::default(), ready: OnceLock::new(), zones: vec![], values: vec![] };
        let Some(r) = crate::real::instrument(name) else { return m };
        let files: Vec<&str> = r.zones.iter().map(|z| z.file.as_str()).collect();
        for (x, sound) in r.zones.iter().zip(crate::real::sounds(&files)) {
            let Some(sound) = sound else { continue };
            m.add(sound);
            let mut z = zone(m.count() - 1);
            z.root = x.note;
            (z.key_lo, z.key_hi) = (x.lo as f32, x.hi as f32);
            z.vel_lo = if x.soft == 0 { 0.0 } else { (x.soft as f32 - 0.5) / 127.0 };
            z.vel_hi = if x.hard >= 127 { 1.0 } else { (x.hard as f32 + 0.4999) / 127.0 };
            if let Some([from, to, over]) = x.round {
                (z.loop_mode, z.loop_start, z.loop_end, z.loop_fade) = (1, from, to, over);
            }
            m.zones.push(z);
        }
        m.values = r.values.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        m
    }))
}

/// Give a kit's pads their recordings.
unsafe fn load_kit(k: *mut ffi::prismo_kit, name: &str) {
    type Sounds = Vec<Option<(Vec<f32>, usize)>>;
    static ALL: Mutex<Vec<(String, Arc<Sounds>)>> = Mutex::new(Vec::new());
    let Some(real) = crate::real::kit(name) else { return };
    let layers = || real.pads.iter().enumerate().flat_map(|(i, p)| p.layers.iter().map(move |l| (i, l)));
    let sounds = {
        let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
        match all.iter().find(|a| a.0 == name) {
            Some(a) => a.1.clone(),
            None => {
                let files: Vec<&str> = layers().map(|(_, l)| l.file.as_str()).collect();
                let s = Arc::new(crate::real::sounds(&files));
                all.push((name.into(), s.clone()));
                s
            }
        }
    };
    for ((pad, l), sound) in layers().zip(sounds.iter()) {
        let Some((x, ch)) = sound else { continue };
        let (frames, rate) = (ffi_len(x.len() / ch), crate::real::RATE as f32);
        unsafe {
            ffi::prismo_kit_pad_add_layer(k, pad as i32, x.as_ptr(), frames, *ch as i32, rate, l.soft, l.hard, l.take)
        };
    }
}

/// Where a built-in sampler instrument has one of its controls.
pub(crate) fn factory_value(name: &str, id: &str) -> Option<f32> {
    factory(name)?.values.iter().find(|v| v.0 == id).map(|v| v.1)
}

unsafe fn load_recorded(s: *mut ffi::prismo_sampler, r: &model::Recorded, a: &crate::pool::Audio, rate: f32) {
    let n = ffi_len(a.frames);
    let mut z = zone(unsafe { ffi::prismo_sampler_add_sample(s, a.data.as_ptr(), n, 2, rate) }.max(0) as usize);
    if !r.chops.is_empty() {
        for (i, start) in r.chops.iter().take(crate::mine::PIECES).enumerate() {
            let frame = |s: f32| (s * rate) as i32;
            z.start = frame(*start).clamp(0, (n - 2).max(0));
            z.end = r.chops.get(i + 1).map_or(n, |e| frame(*e)).clamp(z.start + 1, n);
            (z.key_lo, z.key_hi) = (crate::mine::FIRST as f32 + i as f32, crate::mine::FIRST as f32 + i as f32);
            // Each at its own speed, to its end however short the press.
            (z.key_track, z.one_shot) = (0.0, 1);
            unsafe { ffi::prismo_sampler_add_zone(s, &z) };
        }
        return;
    }
    z.root = r.note;
    if r.hold {
        go_round(&mut z, n);
    }
    unsafe { ffi::prismo_sampler_add_zone(s, &z) };
}

/// The middle of it goes round for as long as a key's held.
fn go_round(z: &mut ffi::prismo_sampler_zone, n: i32) {
    z.loop_mode = 1;
    z.loop_start = (n as f32 * 0.35) as i32;
    z.loop_end = (n as f32 * 0.85) as i32;
    z.loop_fade = (n as f32 * 0.3) as i32;
}

/// Several recordings, each on its keys. (Any that aren't there are silent.)
unsafe fn load_zones(s: *mut ffi::prismo_sampler, r: &model::Recorded, rate: f32) {
    let mut turn = std::collections::HashMap::<i32, i32>::new();
    for x in &r.zones {
        // Its place in the turns is its own, whether or not it's there.
        let group = x.note.round() as i32;
        let slot = turn.entry(group).or_insert(0);
        *slot += 1;
        let Ok(a) = crate::mine::recording(&x.path, rate) else { continue };
        let n = ffi_len(a.frames);
        let mut z = zone(unsafe { ffi::prismo_sampler_add_sample(s, a.data.as_ptr(), n, 2, rate) }.max(0) as usize);
        z.root = x.note;
        (z.key_lo, z.key_hi) = (x.lo as f32, x.hi as f32);
        // From just over the one below it: nothing falls between two.
        z.vel_lo = if x.soft == 0 { 0.0 } else { (x.soft as f32 - 0.5) / 127.0 };
        z.vel_hi = if x.hard >= 127 { 1.0 } else { (x.hard as f32 + 0.4999) / 127.0 };
        if r.turns {
            (z.rr_group, z.rr_slot) = (group + 1, *slot);
        }
        if r.hold {
            go_round(&mut z, n);
        }
        unsafe { ffi::prismo_sampler_add_zone(s, &z) };
    }
}

fn ffi_len(frames: usize) -> i32 {
    frames.min(i32::MAX as usize) as i32
}

unsafe fn load_factory(s: *mut ffi::prismo_sampler, name: &str) {
    let Some(m) = factory(name) else { return };
    unsafe {
        let ready = m.ready.get_or_init(|| {
            let all = ffi::prismo_sampler_new(RATE as f32, MAX_BLOCK as i32);
            for (audio, ch) in std::mem::take(&mut *m.samples.lock().unwrap_or_else(|e| e.into_inner())) {
                ffi::prismo_sampler_add_sample(all, audio.as_ptr(), (audio.len() / ch) as i32, ch as i32, RATE as f32);
            }
            Holds(all)
        });
        ffi::prismo_sampler_share_samples(s, ready.0);
        for z in &m.zones {
            ffi::prismo_sampler_add_zone(s, z);
        }
        for (id, v) in &m.values {
            let c = CString::new(*id).unwrap();
            ffi::prismo_sampler_set_by_id(s, c.as_ptr(), *v);
        }
    }
}

#[cfg(test)]
mod zone_tests {
    use super::Running;
    use crate::model::{Instrument, Recorded, Zone};

    #[test]
    fn several_recordings_each_on_their_keys() {
        let dir = std::env::temp_dir().join(format!("prismo-zones-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Each is a different steady level, so which one's playing can be read off it.
        let z = |name: &str, level: f32, note: f32, loud: f32| {
            let path = dir.join(format!("{name}.wav"));
            crate::pool::write_wav(&path, &vec![level; 48000 * 2], 48000).unwrap();
            let path = path.to_string_lossy().into_owned();
            Zone { path, name: name.into(), note, lo: 0, hi: 127, soft: 0, hard: 127, loud }
        };
        let mut zones = vec![z("a", 0.1, 48.0, 0.0), z("b", 0.2, 60.0, -9.0), z("c", 0.4, 60.0, 0.0)];
        let inst = |zones: &[Zone], turns| Instrument::Sampler {
            instrument: "Mine".into(),
            // As loud however it's played.
            values: vec![("vel_amp".into(), 0.0)],
            sample: Some(Recorded {
                path: zones[0].path.clone(),
                note: 48.0,
                hold: false,
                chops: vec![],
                zones: zones.to_vec(),
                turns,
            }),
        };
        let play = |r: &mut Running, key: u8, v: f32| {
            r.note_on(key, v);
            let mut out = vec![0f32; 9600];
            for b in out.chunks_mut(480) {
                r.render_add(b, 240);
            }
            r.note_off(key);
            let mut rest = vec![0f32; 96000];
            for b in rest.chunks_mut(480) {
                r.render_add(b, 240);
            }
            out[8000]
        };
        crate::mine::spread(&mut zones, false);
        let mut r = Running::new(&inst(&zones, false), 48000.0).unwrap();
        let one = play(&mut r, 48, 0.8) / 0.1;
        let is = |x: f32, level: f32| assert!((x / one - level).abs() < level * 0.02, "{x} isn't {level}");
        is(play(&mut r, 40, 0.8), 0.1);
        is(play(&mut r, 54, 0.8), 0.1);
        is(play(&mut r, 55, 0.2), 0.2);
        is(play(&mut r, 55, 0.9), 0.4);
        // Nothing's silent between the two.
        for v in 1..=127 {
            assert!(play(&mut r, 60, v as f32 / 127.0) > 0.0, "{v}");
        }
        // In turns, the same key goes from one to the other.
        crate::mine::spread(&mut zones, true);
        let mut r = Running::new(&inst(&zones, true), 48000.0).unwrap();
        let heard: Vec<f32> = (0..4).map(|_| play(&mut r, 60, 0.8) / one).collect();
        assert!((heard[0] - heard[2]).abs() < 0.01 && (heard[0] - heard[1]).abs() > 0.1, "{heard:?}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
