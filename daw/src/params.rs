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
    /// best moved through logarithmically
    pub log: bool,
    /// a choice of named steps
    pub choices: Vec<String>,
    /// a section to show it under ("Osc A", "Filter 1")
    pub group: String,
    /// not shown (a knob the effect doesn't use)
    pub hidden: bool,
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
    pub fn group(mut self, g: &str) -> Self {
        self.group = g.into();
        self
    }
    pub fn stepped(&self) -> bool {
        !self.choices.is_empty()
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
        if self.stepped() { v.round() } else { v }
    }
    /// The value as a person reads it.
    pub fn show(&self, v: f32) -> String {
        if let Some(c) = self.choices.get(v.round().max(0.0) as usize)
            && self.stepped()
        {
            return c.clone();
        }
        let u = self.unit.as_str();
        match u {
            "%" => format!("{:.0}%", v * 100.0),
            "Hz" if v >= 1000.0 => format!("{:.2} kHz", v / 1000.0),
            "Hz" => format!("{v:.0} Hz"),
            "ms" if v >= 1000.0 => format!("{:.2} s", v / 1000.0),
            "ms" => format!("{v:.1} ms"),
            "s" if v < 1.0 => format!("{:.0} ms", v * 1000.0),
            "dB" => format!("{v:+.1} dB"),
            "" => {
                if (self.max - self.min) <= 2.0 {
                    format!("{v:.2}")
                } else {
                    format!("{v:.1}")
                }
            }
            _ => format!("{v:.2} {u}"),
        }
    }
}

fn cstr(p: *const std::ffi::c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

/// Where a Prism parameter goes on screen, by its id's prefix.
fn prism_group(id: &str) -> String {
    let head = id.split('_').next().unwrap_or("");
    match head {
        "a" => "Osc A".into(),
        "b" => "Osc B".into(),
        "c" => "Osc C".into(),
        "sub" => "Sub".into(),
        "noise" => "Noise".into(),
        "f1" => "Filter 1".into(),
        "f2" => "Filter 2".into(),
        h if h.starts_with("env") => format!("Env {}", &h[3..]),
        h if h.starts_with("lfo") => format!("LFO {}", &h[3..]),
        h if h.starts_with("fx") => format!("FX {}", &h[2..]),
        h if h.starts_with("mod") || h.starts_with("m") && h[1..].chars().all(|c| c.is_ascii_digit()) => {
            "Matrix".into()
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
                // "A LEVEL" under Osc A reads as "LEVEL"
                if s.group != "Global"
                    && let Some((_, rest)) = s.label.split_once(' ')
                {
                    s.label = rest.to_string();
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
        for pad in 0..16 {
            let name = pads.get(pad).map(|p| p.1.clone()).unwrap_or_else(|| format!("Pad {}", pad + 1));
            for i in 0..ffi::prismo_kit_pad_param_count() {
                if let Some(s) = kit_param(ffi::prismo_kit_pad_param_info(i), &format!("pad{}.", pad + 1), &name) {
                    v.push(s);
                }
            }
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
        crate::model::Instrument::Sampler { .. } => 2,
        crate::model::Instrument::Plugin { .. } => return instrument(inst).iter().position(|p| p.id == id),
    };
    maps[k].get(id).copied()
}

/// The parameters of an instrument kind.
pub fn instrument(inst: &crate::model::Instrument) -> &'static [ParamSpec] {
    match inst {
        crate::model::Instrument::Prism { .. } => prism(),
        crate::model::Instrument::Kit { .. } => kit(),
        crate::model::Instrument::Sampler { .. } => sampler(),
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
    }
}
