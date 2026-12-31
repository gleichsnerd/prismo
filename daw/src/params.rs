// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What a control is: a name, a range, a unit, how it moves. The instruments' parameters (read
//! from the C engines) and the devices' all come out as these, so one set of knobs and one
//! automation lane serve them all.

use std::ffi::CStr;
use std::sync::OnceLock;

use crate::ffi;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ParamSpec {
    pub id: String,
    pub label: String,
    pub unit: String,
    pub min: f32,
    pub max: f32,
    pub def: f32,
    /// Best moved through logarithmically.
    pub log: bool,
    /// A choice of named steps.
    pub choices: Vec<String>,
    /// A section to show it under ("Osc A", "Filter 1").
    pub group: String,
    /// Not shown (a knob the effect doesn't use).
    pub hidden: bool,
    /// What a 0..1 control stands for, when that's something else.
    #[serde(default)]
    pub real: Option<Real>,
    /// What it says at or below the first value, or at or above the second: "Off", "Open".
    #[serde(default)]
    pub ends: Vec<(f32, f32, String)>,
    /// What it does, where its name alone wouldn't say (tips::explains).
    #[serde(skip)]
    pub about: &'static str,
}

/// What the ends of a 0..1 control mean, and the way between them; the unit is the spec's.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Real {
    Lin(f32, f32),
    Log(f32, f32),
    /// Either way from nothing in the middle, finely near it.
    Curve(f32),
}

impl Real {
    pub fn at(self, x: f32) -> f32 {
        match self {
            Real::Lin(a, b) => a + (b - a) * x,
            Real::Log(a, b) => a * (b / a).powf(x),
            Real::Curve(m) => {
                let a = (x - 0.5) * 2.0;
                a * a.abs() * m
            }
        }
    }
    /// Where the control is for it to mean this.
    pub fn of(self, v: f32) -> f32 {
        let x = match self {
            Real::Lin(a, b) => (v - a) / (b - a),
            Real::Log(a, b) => (v.max(1e-6) / a).ln() / (b / a).ln(),
            Real::Curve(m) => 0.5 + 0.5 * (v / m).signum() * (v / m).abs().sqrt(),
        };
        x.clamp(0.0, 1.0)
    }
}

impl ParamSpec {
    pub fn new(id: &str, label: &str, unit: &str, min: f32, max: f32, def: f32) -> ParamSpec {
        ParamSpec {
            id: id.into(),
            label: label.into(),
            unit: unit.into(),
            min,
            max,
            def,
            log: false,
            choices: vec![],
            group: String::new(),
            hidden: false,
            real: None,
            ends: Vec::new(),
            about: "",
        }
    }
    pub fn log(mut self) -> Self {
        self.log = self.min > 0.0;
        self
    }
    pub fn choices(mut self, c: &[&str]) -> Self {
        self.choices = c.iter().map(|s| s.to_string()).collect();
        self.min = 0.0;
        self.max = (c.len().max(1) - 1) as f32;
        self
    }
    /// A 0..1 control that means this, in this unit.
    pub fn means(mut self, r: Real, unit: &str) -> Self {
        self.real = Some(r);
        self.unit = unit.into();
        self
    }
    /// Says this at the bottom of its range, up to `at`.
    pub fn low_end(mut self, at: f32, says: &str) -> Self {
        self.ends.push((at, f32::INFINITY, says.into()));
        self
    }
    /// Says this at the top of its range, from `at`.
    pub fn high_end(mut self, at: f32, says: &str) -> Self {
        self.ends.push((f32::NEG_INFINITY, at, says.into()));
        self
    }
    /// A 0..1 control that's a choice of these.
    pub fn picks(mut self, c: &[&str]) -> Self {
        self.choices = c.iter().map(|s| s.to_string()).collect();
        self
    }
    /// Where nothing is, for a control that goes either way from it.
    pub fn middle(&self) -> Option<f32> {
        match self.real {
            Some(Real::Lin(a, b)) if a * b < 0.0 => Some(a / (a - b)),
            Some(Real::Curve(_)) => Some(0.5),
            None if self.min < 0.0 && self.max > 0.0 => Some(self.to_norm(0.0)),
            _ => None,
        }
    }
    /// Which choice a value is, and the value a choice has: they lie evenly along the range.
    pub fn choice(&self, v: f32) -> usize {
        let last = self.choices.len().saturating_sub(1);
        let x = ((v - self.min) / (self.max - self.min).max(1e-6)).clamp(0.0, 1.0);
        // A switch is on once it's past the middle.
        if self.is_switch() { (x > 0.5) as usize } else { (x * last as f32).round() as usize }
    }
    pub fn choice_value(&self, i: usize) -> f32 {
        let last = self.choices.len().saturating_sub(1).max(1);
        self.min + (self.max - self.min) * i as f32 / last as f32
    }
    pub fn is_switch(&self) -> bool {
        self.choices.len() == 2 && self.choices[1].eq_ignore_ascii_case("on")
    }
    pub fn group(mut self, g: &str) -> Self {
        self.group = g.into();
        self
    }
    pub fn stepped(&self) -> bool {
        !self.choices.is_empty()
    }
    /// A value as it's said: in its unit, or which of its choices it is.
    pub fn said(&self, v: f32) -> f32 {
        let said = match self.real {
            _ if self.stepped() => return self.choice(v) as f32,
            Some(r) => r.at(v),
            None => v,
        };
        // (Working it out leaves crumbs a long way after the point.)
        format!("{said:.5e}").parse().unwrap_or(said)
    }
    /// And the value for what's been said.
    pub fn meant(&self, said: f32) -> f32 {
        match self.real {
            _ if self.stepped() => self.choice_value((said.max(0.0).round() as usize).min(self.choices.len() - 1)),
            Some(r) => r.of(said).clamp(self.min, self.max),
            None => said.clamp(self.min, self.max),
        }
    }
    /// 0..1 for a value, along the way the control moves.
    pub fn to_norm(&self, v: f32) -> f32 {
        if self.max <= self.min {
            return 0.0;
        }
        let v = v.clamp(self.min, self.max);
        if self.log && self.min > 0.0 {
            (v / self.min).ln() / (self.max / self.min).ln()
        } else {
            (v - self.min) / (self.max - self.min)
        }
    }
    pub fn from_norm(&self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        let v = if self.log && self.min > 0.0 {
            self.min * (self.max / self.min).powf(x)
        } else {
            self.min + (self.max - self.min) * x
        };
        if self.stepped() { self.choice_value(self.choice(v)) } else { v }
    }
    /// The value as a person reads it.
    pub fn show(&self, v: f32) -> String {
        if let Some(c) = self.choices.get(self.choice(v)) {
            return c.clone();
        }
        if let Some((_, _, says)) = self.ends.iter().find(|(lo, hi, _)| v <= *lo || v >= *hi) {
            return says.clone();
        }
        let v = self.real.map(|r| r.at(v)).unwrap_or(v);
        let u = self.unit.as_str();
        match u {
            "%" => format!("{:.0}%", v * 100.0),
            "Hz" if v >= 1000.0 => format!("{:.2} kHz", v / 1000.0),
            "Hz" if v.abs() < 10.0 => format!("{} Hz", trimmed(v, 2)),
            "Hz" => format!("{v:.0} Hz"),
            "ms" if v >= 1000.0 => format!("{:.2} s", v / 1000.0),
            "ms" if v >= 100.0 => format!("{v:.0} ms"),
            "ms" => format!("{} ms", trimmed(v, 1)),
            ":1" => format!("{}:1", trimmed(v, 1)),
            "LR" if v.abs() < 0.005 => "Centre".into(),
            "LR" => format!("{} {:.0}", if v < 0.0 { "Left" } else { "Right" }, v.abs() * 100.0),
            "s" if v >= 1.0 => format!("{} s", trimmed(v, 1)),
            "s" if v < 1.0 => format!("{:.0} ms", v * 1000.0),
            "dB" if v.abs() < 0.05 => "0 dB".into(),
            "dB" => format!("{v:+.1} dB"),
            "" if self.real.is_none() && self.max == 1.0 && (self.min == 0.0 || self.min == -1.0)
                || self.real.is_none() && self.max == 2.0 && self.min == 0.0 =>
            {
                format!("{:.0}%", v * 100.0)
            }
            "" if (self.max - self.min) <= 2.0 => format!("{v:.2}"),
            "" => trimmed(v, 1),
            "#" => format!("{v:.0}"),
            "ct" => format!("{} cents", trimmed(v, 0)),
            "x" => format!("{}x", trimmed(v, 2)),
            _ => format!("{} {u}", trimmed(v, 2)),
        }
    }
}

/// A number with no zeros on its end: 7, not 7.00.
fn trimmed(v: f32, digits: usize) -> String {
    let t = format!("{v:.digits$}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" || t.is_empty() { "0".into() } else { t.into() }
}

/// An engine's shouted name as a person writes it: "WARP MODE" is "Warp mode", an LFO is an LFO.
pub(crate) fn spoken(s: &str) -> String {
    const LETTERS: &[&str] =
        &["LFO", "FM", "PM", "AM", "RM", "EQ", "PWM", "FX", "A", "B", "C", "F1", "F2", "BPM", "DC"];
    if s.chars().any(|c| c.is_lowercase()) {
        return s.into();
    }
    let mut out: Vec<String> = vec![];
    for w in s.split(' ') {
        out.push(match w {
            ">" => "To".into(),
            "SEMI" => "Semitones".into(),
            "RESO" => "Resonance".into(),
            "VAR" => "Variation".into(),
            "LO" => "Low".into(),
            "HI" => "High".into(),
            "DEST" => "Target".into(),
            w if LETTERS.contains(&w) || w.chars().any(|c| c.is_ascii_digit()) => w.into(),
            w => w.to_lowercase(),
        });
    }
    let t = out.join(" ");
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn cstr(p: *const std::ffi::c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

/// Where a Prism parameter goes on screen, by its id's prefix.
fn prism_group(id: &str) -> String {
    let head = id.split('_').next().unwrap_or("");
    match head {
        "a" => "Oscillator A".into(),
        "b" => "Oscillator B".into(),
        "c" => "Oscillator C".into(),
        "sub" => "Sub".into(),
        "noise" => "Noise".into(),
        "f1" => "Filter 1".into(),
        "f2" => "Filter 2".into(),
        "env" => "Volume envelope".into(),
        h if h.starts_with("env") => format!("Envelope {}", &h[3..]),
        h if h.starts_with("lfo") => format!("LFO {}", &h[3..]),
        h if h.starts_with("fx") => format!("Effect {}", &h[2..]),
        h if h.starts_with("mod") || h.starts_with("m") && h[1..].chars().all(|c| c.is_ascii_digit()) => {
            "Modulation".into()
        }
        "amp" | "volume" | "voices" | "glide" | "porta" | "mono" | "legato" | "bend" | "master" => "Global".into(),
        _ => "Global".into(),
    }
}

/// Prism's parameters, read from the engine once.
pub fn prism() -> &'static [ParamSpec] {
    static P: OnceLock<Vec<ParamSpec>> = OnceLock::new();
    P.get_or_init(|| unsafe {
        (0..ffi::prismo_param_count())
            .filter_map(|i| {
                let p = ffi::prismo_param_info(i);
                if p.is_null() {
                    return None;
                }
                let p = &*p;
                let id = cstr(p.id);
                let unit = cstr(p.unit);
                let mut s = ParamSpec::new(&id, &cstr(p.label), &unit, p.min, p.max, p.def);
                s.log = p.flags & 1 != 0 && p.min > 0.0;
                if p.flags & 2 != 0 && unit.contains('|') {
                    s.choices = unit.split('|').map(|c| c.to_string()).collect();
                    s.unit.clear();
                } else if p.flags & 4 != 0 {
                    s.choices = vec!["OFF".into(), "ON".into()];
                    s.unit.clear();
                }
                s.group = prism_group(&id);
                // "A LEVEL" under Osc A reads as "LEVEL".
                if s.group != "Global"
                    && let Some((_, rest)) = s.label.split_once(' ')
                {
                    s.label = rest.to_string();
                }
                // And "1 RATE", under LFO 1, as "RATE" (but the modulation page has them all).
                if s.group != "Modulation"
                    && let Some((n, rest)) = s.label.split_once(' ')
                    && s.group.ends_with(n)
                {
                    s.label = rest.to_string();
                }
                s.label = spoken(&s.label);
                for c in &mut s.choices {
                    *c = spoken(c);
                }
                Some(s)
            })
            .collect()
    })
}

unsafe fn kit_param(p: *const ffi::prismo_kit_param, prefix: &str, group: &str) -> Option<ParamSpec> {
    if p.is_null() {
        return None;
    }
    let p = unsafe { &*p };
    let mut s = ParamSpec::new(&format!("{prefix}{}", cstr(p.id)), &cstr(p.label), &cstr(p.unit), p.min, p.max, p.def);
    if p.choices > 0 && !p.choice_names.is_null() {
        s.choices = (0..p.choices).map(|i| cstr(unsafe { *p.choice_names.add(i as usize) })).collect();
    }
    s.log = matches!(s.unit.as_str(), "Hz" | "s") && s.min > 0.0;
    s.group = group.into();
    Some(s)
}

/// The kit's parameters: its own, then each pad's as "padN.id" (N from 1).
pub fn kit() -> &'static [ParamSpec] {
    static P: OnceLock<Vec<ParamSpec>> = OnceLock::new();
    P.get_or_init(|| unsafe {
        let mut v: Vec<ParamSpec> = (0..ffi::prismo_kit_param_count())
            .filter_map(|i| kit_param(ffi::prismo_kit_param_info(i), "", "Kit"))
            .collect();
        let pads = crate::instrument::kit_pads();
        // Each drum has its own way of being, where it's not been told: a kick's as long as a kick.
        let fresh = ffi::prismo_kit_new(48000.0, 64);
        for pad in 0..16 {
            let name = pads.get(pad).map(|p| p.1.clone()).unwrap_or_else(|| format!("Pad {}", pad + 1));
            for i in 0..ffi::prismo_kit_pad_param_count() {
                if let Some(s) = kit_param(ffi::prismo_kit_pad_param_info(i), &format!("pad{}.", pad + 1), &name) {
                    let own = (!fresh.is_null()).then(|| ffi::prismo_kit_pad_get(fresh, pad as i32, i));
                    v.push(ParamSpec { def: own.unwrap_or(s.def), ..s });
                }
            }
        }
        if !fresh.is_null() {
            ffi::prismo_kit_free(fresh);
        }
        v
    })
}

/// The sampler's parameters.
pub fn sampler() -> &'static [ParamSpec] {
    static P: OnceLock<Vec<ParamSpec>> = OnceLock::new();
    P.get_or_init(|| unsafe {
        (0..ffi::prismo_sampler_param_count())
            .filter_map(|i| {
                let p = ffi::prismo_sampler_param_info(i);
                if p.is_null() {
                    return None;
                }
                let p = &*p;
                let id = cstr(p.id);
                let mut s = ParamSpec::new(&id, &cstr(p.label), &cstr(p.unit), p.min, p.max, p.def);
                if p.choices > 0 && !p.choice_names.is_null() {
                    s.choices = (0..p.choices).map(|i| cstr(*p.choice_names.add(i as usize))).collect();
                }
                s.log = matches!(s.unit.as_str(), "Hz" | "s") && s.min > 0.0;
                s.group = match id.split('_').next().unwrap_or("") {
                    "amp" => "Amp",
                    "filter" | "cutoff" | "resonance" | "fenv" => "Filter",
                    "vel" => "Velocity",
                    "lfo" => "LFO",
                    _ => "Sampler",
                }
                .into();
                Some(s)
            })
            .collect()
    })
}

/// What has to be on for a control to be heard, where it isn't: a filter for how bright it is, and
/// more than one voice for how far apart they are. What to set, and why, in words.
pub fn needs(inst: &crate::model::Instrument, id: &str) -> Option<(&'static str, f32, &'static str)> {
    use crate::model::Instrument;
    let off = |id: &str| inst.at(id, 0.0) < 0.5;
    const FILTER: &str = "That needs a filter, so there's one on now";
    match (inst, id) {
        (Instrument::Prism { .. }, "f1_cutoff" | "f1_reso") if off("f1_type") => Some(("f1_type", 1.0, FILTER)),
        (Instrument::Sampler { .. } | Instrument::Font { .. }, "cutoff" | "resonance") if off("filter") => {
            Some(("filter", 1.0, FILTER))
        }
        (Instrument::Prism { .. }, "a_detune" | "a_width") if inst.at("a_unison", 1.0) < 1.5 => {
            Some(("a_unison", 2.0, "That's how far apart its voices are, so there are two now"))
        }
        _ => None,
    }
}

/// Why turning a control wouldn't be heard, where what it waits on is for whoever's turning it to
/// choose.
pub fn quiet(inst: &crate::model::Instrument, id: &str) -> Option<&'static str> {
    use crate::model::{Instrument, Synth};
    let holds = || inst.at("env_sustain", 1.0) > 0.99;
    match (inst, id) {
        (Instrument::Prism { .. }, "env_decay") if holds() => {
            Some("To hear that, turn Sustain down: a note stays at full strength now")
        }
        (Instrument::Own { synth: Synth::Fm, .. }, "env_decay") if holds() => {
            Some("To hear that, turn Hold down: a note stays at full strength now")
        }
        (Instrument::Own { synth: Synth::Fm, .. }, "bright" | "t2_ratio") => {
            let still = |from: usize| (1..=4).all(|to| inst.at(&format!("{from}>{to}"), 0.0) < 0.001);
            let alone = if id == "bright" { (1..=4).all(still) } else { still(2) && inst.at("t2_heard", 0.0) < 0.001 };
            alone.then_some("To hear that, turn Metal up: it's what this changes, and it's at nothing now")
        }
        _ => None,
    }
}

/// The few controls that change an instrument most, in plain words, for the first page: each is
/// one of its parameters under another name. Empty for a plugin, whose controls are its own.
pub fn main(inst: &crate::model::Instrument) -> &'static [ParamSpec] {
    use crate::model::Instrument;
    static P: OnceLock<[Vec<ParamSpec>; 4]> = OnceLock::new();
    let all = P.get_or_init(|| {
        let pick = |from: &[ParamSpec], list: &[(&str, &str)]| -> Vec<ParamSpec> {
            list.iter()
                .filter_map(|(id, name)| {
                    let mut p = from.iter().find(|p| p.id == *id)?.clone();
                    p.label = name.to_string();
                    p.group = MAIN.into();
                    Some(p)
                })
                .collect()
        };
        // A pluck has died away before it's let go of: how long that takes is what there is to change.
        let synth = |end| {
            let list = [
                ("f1_type", "Filter"),
                ("f1_cutoff", "Brightness"),
                ("f1_reso", "Resonance"),
                ("env_attack", "Fade in"),
                (end, "Fade out"),
                ("a_unison", "Voices"),
                ("a_detune", "Detune"),
                ("a_width", "Width"),
                ("glide", "Glide"),
                ("level", "Loudness"),
            ];
            pick(prism(), &list)
        };
        let sampler = pick(
            sampler(),
            &[
                ("filter", "Filter"),
                ("cutoff", "Brightness"),
                ("resonance", "Resonance"),
                ("amp_attack", "Fade in"),
                ("amp_release", "Fade out"),
                ("vel_amp", "Touch"),
                ("tune", "Tune"),
                ("glide", "Glide"),
                ("volume", "Loudness"),
            ],
        );
        let mut drums = pick(kit(), &[("volume", "Loudness")]);
        for (n, (_, name)) in crate::instrument::kit_pads().iter().enumerate().take(16) {
            drums.extend(pick(kit(), &[(&format!("pad{}.level", n + 1), name)]));
        }
        [synth("env_release"), drums, sampler, synth("env_decay")]
    });
    match inst {
        Instrument::Prism { .. } if inst.at("env_sustain", 1.0) < 0.02 => &all[3],
        Instrument::Prism { .. } => &all[0],
        Instrument::Kit { .. } => &all[1],
        Instrument::Sampler { .. } | Instrument::Font { .. } => &all[2],
        Instrument::Own { synth: crate::model::Synth::Bodies, .. } => crate::bodies::main(),
        Instrument::Own { synth: crate::model::Synth::Fm, .. } => crate::fm::main(),
        Instrument::Model { model, .. } => crate::models::get(model).map_or(&[], |m| &m.main),
        Instrument::Gear { port, .. } if crate::volts::pair(port).is_some() => crate::volts::specs(),
        Instrument::Gear { .. } => crate::gear::main(),
        Instrument::Plugin { .. } => &[],
    }
}

/// The name of that page.
pub const MAIN: &str = "Main controls";

/// What to call one of an instrument's parameters where nothing around it says which it is.
pub fn full_name(inst: &crate::model::Instrument, id: &str) -> Option<String> {
    let is_drums = matches!(inst, crate::model::Instrument::Kit { .. });
    if !is_drums && let Some(p) = main(inst).iter().find(|p| p.id == id) {
        return Some(p.label.clone());
    }
    let p = &instrument(inst)[index_of(inst, id)?];
    // (One that begins with where it is has said so.)
    Some(if p.group.is_empty() || p.label.starts_with(&p.group) {
        p.label.clone()
    } else {
        format!("{} · {}", p.group, p.label)
    })
}

/// Where a parameter id sits in its instrument's list.
pub fn index_of(inst: &crate::model::Instrument, id: &str) -> Option<usize> {
    use std::collections::HashMap;
    static MAPS: OnceLock<[HashMap<String, usize>; 3]> = OnceLock::new();
    let maps = MAPS.get_or_init(|| {
        let m = |l: &[ParamSpec]| l.iter().enumerate().map(|(i, p)| (p.id.clone(), i)).collect();
        [m(prism()), m(kit()), m(sampler())]
    });
    let k = match inst {
        crate::model::Instrument::Prism { .. } => 0,
        crate::model::Instrument::Kit { .. } => 1,
        crate::model::Instrument::Sampler { .. } | crate::model::Instrument::Font { .. } => 2,
        crate::model::Instrument::Own { .. }
        | crate::model::Instrument::Model { .. }
        | crate::model::Instrument::Gear { .. }
        | crate::model::Instrument::Plugin { .. } => {
            return instrument(inst).iter().position(|p| p.id == id);
        }
    };
    maps[k].get(id).copied()
}

/// The parameters of an instrument kind.
pub fn instrument(inst: &crate::model::Instrument) -> &'static [ParamSpec] {
    match inst {
        crate::model::Instrument::Prism { .. } => prism(),
        crate::model::Instrument::Kit { .. } => kit(),
        crate::model::Instrument::Sampler { .. } | crate::model::Instrument::Font { .. } => sampler(),
        crate::model::Instrument::Own { synth, .. } => synth.specs(),
        crate::model::Instrument::Model { model, .. } => crate::models::get(model).map_or(&[], |m| &m.specs),
        crate::model::Instrument::Gear { port, .. } if crate::volts::pair(port).is_some() => crate::volts::specs(),
        crate::model::Instrument::Gear { .. } => crate::gear::specs(),
        crate::model::Instrument::Plugin { path, id, .. } => plugin(path, id),
    }
}

/// A plugin's parameters (loading it once to read them, if nothing has yet).
pub fn plugin(path: &str, id: &str) -> &'static [ParamSpec] {
    let p = std::path::Path::new(path);
    if let Some(l) = crate::clap_host::params_for(p, id, None) {
        return l;
    }
    match crate::clap_host::load(p, id, 48000.0, 64) {
        Ok((inst, _)) => crate::clap_host::params_for(p, id, Some(&inst.params)).unwrap_or(&[]),
        Err(_) => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engines_parameters() {
        assert!(prism().len() > 500);
        assert!(prism().iter().any(|p| p.id == "f1_cutoff" && p.log));
        assert!(prism().iter().any(|p| p.id == "fx1_type" && p.choices.len() == 16));
        assert!(kit().iter().any(|p| p.id == "pad1.decay" || p.id.starts_with("pad1.")));
        assert!(!sampler().is_empty());
        let p = ParamSpec::new("x", "X", "Hz", 20.0, 20000.0, 1000.0).log();
        assert!((p.from_norm(p.to_norm(440.0)) - 440.0).abs() < 0.01);
        assert_eq!(p.show(1500.0), "1.50 kHz");
        let st = ParamSpec::new("s", "S", "st", -12.0, 12.0, 0.0);
        assert_eq!((st.show(0.0), st.show(-7.0), st.show(0.25)), ("0 st".into(), "-7 st".into(), "0.25 st".into()));
        assert_eq!(
            (spoken("WARP 2 MODE"), spoken("> BUS 1"), spoken("LFO 1")),
            ("Warp 2 mode".into(), "To bus 1".into(), "LFO 1".into())
        );
    }

    #[test]
    fn the_main_controls_are_real_ones() {
        use crate::model::Instrument;
        for (inst, n) in [
            (Instrument::prism(None), 10),
            (Instrument::sampler("Keys"), 9),
            (Instrument::kit(), 17),
            (Instrument::own("Church bell").unwrap(), 14),
            (Instrument::own("Wire lead").unwrap(), 11),
        ] {
            assert_eq!(main(&inst).len(), n, "{}", inst.label());
            // Every parameter has a name of its own, or automation couldn't be asked for by name.
            let names: Vec<String> = instrument(&inst).iter().map(|p| full_name(&inst, &p.id).unwrap()).collect();
            let mut once = names.clone();
            once.sort();
            once.dedup();
            assert_eq!(once.len(), names.len(), "{}", inst.label());
        }
    }
}

#[cfg(test)]
mod heard {
    use super::*;
    use crate::model::Instrument;

    /// What a control needs is said for every sound where it's off, and is what puts it right.
    #[test]
    fn what_is_needed_is_enough() {
        let sounds = crate::sounds::SYNTH.iter().map(|p| Instrument::prism(Some(p.0)));
        let real = crate::real::INSTRUMENTS.iter().map(|n| Instrument::sampler(n));
        let mut n = 0;
        for i in sounds.chain(real) {
            for p in main(&i) {
                if let Some((with, on, _)) = needs(&i, &p.id) {
                    let mut j = i.clone();
                    j.set_value(with, on);
                    assert!(needs(&j, &p.id).is_none(), "{} {}", i.label(), p.id);
                    n += 1;
                }
            }
        }
        assert!(n > 100, "{n}");
    }
}
