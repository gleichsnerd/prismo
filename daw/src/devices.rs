// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Effects for a track's chain. Fifteen are Prismo Engine's rack effects, run standalone
//! (`prismo_fx_*`), and so is the limiter (`prismo_limiter_*`); the rest are here in Rust: a
//! parametric EQ, a compressor that can listen to another track, a gate, and three that only
//! look (a tuner, a spectrum and a loudness meter: they pass the sound through and send it to
//! the window).

use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::OnceLock;

use crate::ffi;
use crate::params::ParamSpec;

pub struct DeviceSpec {
    pub kind: &'static str,
    pub name: &'static str,
    /// What shelf of the browser it's on.
    pub family: &'static str,
    pub params: Vec<ParamSpec>,
    /// The engine effect it runs, if it's one.
    pub engine: Option<i32>,
    /// It only looks: the sound passes through.
    pub analyzer: bool,
    /// It can listen to another track.
    pub sidechain: bool,
}

impl DeviceSpec {
    /// What its knobs are called in Wish, in the order of its parameters: as they're labelled, with _ for what
    /// can't be in a name. None: it's one that isn't shown.
    pub fn knob_names(&self) -> Vec<Option<String>> {
        // What an effect has besides its knobs.
        let mut taken: Vec<String> =
            ["on", "part", "kind", "name", "listens_to", "knobs", "remove", "device"].map(String::from).to_vec();
        let mut name = |p: &ParamSpec| {
            let whole = format!("{} {}", p.group, p.label).to_lowercase();
            let words: Vec<&str> = whole.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
            let mut stem = words.join("_");
            // (The language has some of these for itself.)
            if wish::code::WORDS.contains(&stem.as_str()) {
                stem.push('_');
            }
            let mut all = std::iter::once(stem.clone()).chain((2..).map(|n| format!("{stem}_{n}")));
            let new = all.find(|n| !n.is_empty() && !taken.contains(n))?;
            taken.push(new.clone());
            Some(new)
        };
        self.params.iter().map(|p| if p.hidden { None } else { name(p) }).collect()
    }
    pub fn defaults(&self) -> Vec<f32> {
        self.params.iter().map(|p| p.def).collect()
    }
}

/// The engine's effects: its type number, kind, name, the knobs it uses (A-H) and the
/// default mix. (That's set so adding one doesn't make a track jump in loudness: see the test
/// `effects_dont_jump_out`.)
const ENGINE: &[(i32, &str, &str, &[&str], f32)] = &[
    (1, "reverb", "Reverb", &["Size", "Decay", "Damping", "Pre-delay", "Width", "Low cut"], 0.13),
    (15, "hall", "Hall", &["Size", "Decay", "Damping", "Pre-delay", "Width", "Low damping", "Bloom"], 0.3),
    (2, "delay", "Delay", &["Time L", "Time R", "Feedback", "Tone", "Mode", "In time"], 0.3),
    (3, "chorus", "Chorus", &["Rate", "Depth", "Delay", "Feedback", "Tone", "Width"], 0.5),
    (4, "flanger", "Flanger", &["Rate", "Depth", "Feedback", "Delay", "Stereo"], 0.5),
    (5, "phaser", "Phaser", &["Rate", "Depth", "Feedback", "Centre", "Stages", "Stereo"], 0.4),
    (6, "comp", "Glue", &["Threshold", "Ratio", "Attack", "Release", "Makeup", "Knee"], 1.0),
    (7, "multiband", "Multiband", &["Depth", "Threshold", "Low", "Mid", "High", "Upward"], 1.0),
    (8, "eq", "Two-band EQ", &["Freq 1", "Gain 1", "Q 1", "Freq 2", "Gain 2", "Q 2"], 1.0),
    (
        9,
        "distortion",
        "Distortion",
        &["Drive", "Mode", "Low cut", "Tone", "Bias", "Output", "Filter", "Filter is"],
        1.0,
    ),
    (10, "filter", "Filter", &["Type", "Cutoff", "Resonance", "Drive"], 1.0),
    (11, "dimension", "Dimension", &["Size", "Rate", "Depth", "", "Width"], 0.13),
    (12, "freqshift", "Frequency shifter", &["Shift", "Feedback", "Stereo"], 0.35),
    (13, "utility", "Utility", &["Gain", "Width", "Pan", "Mono below", "Flip"], 1.0),
    (14, "convolve", "Convolution", &["Length", "", "Low cut", "High cut", "Width"], 0.19),
];

fn family(kind: &str) -> &'static str {
    match kind {
        "reverb" | "hall" | "delay" | "convolve" => "Space",
        "chorus" | "flanger" | "phaser" | "dimension" | "freqshift" => "Modulation",
        "comp" | "multiband" | "compressor" | "limiter" | "gate" => "Dynamics",
        "eq" | "eq4" | "filter" => "EQ and filter",
        "distortion" => "Colour",
        "utility" => "Utility",
        _ => "Analysis",
    }
}

/// What an engine effect's 0..1 knob stands for: its real unit, or the choices it runs through
/// (as each effect in engine/src/fx reads it).
fn meaning(kind: &str, label: &str, p: ParamSpec) -> ParamSpec {
    use crate::params::Real::*;
    const NOTES: &[&str] = &[
        "Off", "1/32", "1/16T", "1/16", "1/8T", "1/16D", "1/8", "1/4T", "1/8D", "1/4", "1/2T", "1/4D", "1/2", "1 bar",
        "2 bars", "4 bars",
    ];
    const STAGES: &[&str] =
        &["2", "4", "6", "8", "10", "12", "14", "16", "18", "20", "22", "24", "26", "28", "30", "32"];
    const SHAPES: &[&str] = &["Tube", "Soft", "Hard", "Diode", "Fold", "Sine fold", "Lopsided", "Crush", "Bits"];
    match (kind, label) {
        ("reverb" | "hall", "Decay") => p.means(Log(0.3, 20.0), "s"),
        ("reverb" | "hall", "Pre-delay") => p.means(Lin(0.0, 250.0), "ms"),
        ("reverb", "Low cut") => p.means(Log(10.0, 1000.0), "Hz"),
        ("hall", "Bloom") => p.means(Lin(0.0, 700.0), "ms"),
        ("delay", "Time L" | "Time R") => p.means(Log(1.0, 2000.0), "ms"),
        ("delay", "Tone") => p.means(Log(200.0, 20000.0), "Hz"),
        ("delay", "Mode") => p.picks(&["Stereo", "Ping-pong", "Mono"]),
        ("delay", "In time") => p.picks(NOTES),
        ("chorus", "Rate") => p.means(Log(0.05, 5.0), "Hz"),
        ("chorus", "Depth") => p.means(Lin(0.0, 8.0), "ms"),
        ("chorus", "Delay") => p.means(Lin(1.0, 30.0), "ms"),
        ("chorus", "Tone") => p.means(Log(500.0, 20000.0), "Hz"),
        ("chorus" | "utility" | "convolve", "Width") => p.means(Lin(0.0, 2.0), "%"),
        ("flanger", "Rate") => p.means(Log(0.02, 5.0), "Hz"),
        ("flanger", "Depth") => p.means(Lin(0.0, 5.0), "ms"),
        ("flanger", "Feedback") => p.means(Lin(-0.95, 0.95), "%"),
        ("flanger", "Delay") => p.means(Lin(0.1, 10.0), "ms"),
        ("phaser", "Rate") => p.means(Log(0.02, 10.0), "Hz"),
        ("phaser", "Centre") => p.means(Log(100.0, 8000.0), "Hz"),
        ("phaser", "Stages") => p.picks(STAGES),
        ("comp", "Threshold") => p.means(Lin(0.0, -60.0), "dB"),
        ("comp", "Ratio") => p.means(Lin(1.0, 20.0), ":1").high_end(0.991, "Limit"),
        ("comp", "Attack") => p.means(Log(0.05, 100.0), "ms"),
        ("comp", "Release") => p.means(Log(5.0, 2000.0), "ms"),
        ("comp", "Makeup") => p.means(Lin(0.0, 30.0), "dB"),
        ("comp", "Knee") => p.means(Lin(0.0, 12.0), "dB"),
        ("multiband", "Threshold") => p.means(Lin(0.0, -48.0), "dB"),
        ("multiband", "Low" | "Mid" | "High") => p.means(Lin(-24.0, 24.0), "dB"),
        ("eq", "Freq 1" | "Freq 2") => p.means(Log(20.0, 20000.0), "Hz"),
        ("eq", "Gain 1" | "Gain 2") => p.means(Lin(-24.0, 24.0), "dB"),
        ("eq", "Q 1" | "Q 2") => p.means(Log(0.1, 10.0), "").low_end(0.019, "Shelf"),
        ("distortion", "Drive") => p.means(Lin(0.0, 36.0), "dB"),
        ("distortion", "Mode") => p.picks(SHAPES),
        ("distortion", "Low cut") => p.means(Log(20.0, 2000.0), "Hz").low_end(0.009, "Off"),
        ("distortion", "Tone") => p.means(Log(500.0, 20000.0), "Hz").high_end(0.991, "Open"),
        ("distortion", "Bias") => p.means(Lin(-1.0, 1.0), "%"),
        ("distortion", "Output") => p.means(Lin(-24.0, 12.0), "dB"),
        ("distortion", "Filter") => p.means(Log(20.0, 20000.0), "Hz").low_end(0.0, "Off"),
        ("distortion", "Filter is") => p.picks(&["Before", "After"]),
        ("filter", "Type") => p.picks(&["Low", "Band", "High", "Notch"]),
        ("filter", "Cutoff") => p.means(Log(20.0, 20000.0), "Hz"),
        ("dimension", "Rate") => p.means(Log(0.05, 2.0), "Hz"),
        ("dimension", "Depth") => p.means(Lin(0.2, 3.2), "ms"),
        ("freqshift", "Shift") => p.means(Curve(2000.0), "Hz"),
        ("utility", "Gain") => p.means(Lin(-24.0, 24.0), "dB"),
        ("utility", "Pan") => p.means(Lin(-1.0, 1.0), "LR"),
        ("utility", "Mono below") => p.means(Log(20.0, 500.0), "Hz").low_end(0.009, "Off"),
        ("utility", "Flip") => p.picks(&["Off", "On"]),
        ("convolve", "Low cut") => p.means(Log(10.0, 2000.0), "Hz"),
        ("convolve", "High cut") => p.means(Log(500.0, 20000.0), "Hz"),
        _ => p,
    }
}

/// Which effect inside a synth this is a knob of, and which of its eight: they're only lettered there.
pub fn lettered(id: &str) -> Option<(usize, usize)> {
    let (n, k) = id.strip_prefix("fx")?.split_once('_')?;
    let k = "abcdefgh".find(k).filter(|_| k.len() == 1)?;
    Some((n.parse().ok()?, k))
}

/// The effect a synth has in that place, if it's on: it's one of these, with the same knobs.
pub fn inside(inst: &crate::model::Instrument, n: usize) -> Option<&'static DeviceSpec> {
    let kind = inst.at(&format!("fx{n}_type"), 0.0).round() as i32;
    all().iter().find(|d| kind > 0 && d.engine == Some(kind))
}

/// What a synth's control is really: a lettered knob is one of its effect's. (None: it does nothing.)
pub fn really<'a>(inst: &crate::model::Instrument, p: &'a ParamSpec) -> Option<&'a ParamSpec> {
    match lettered(&p.id) {
        Some((n, k)) => inside(inst, n)?.params.get(k + 1).filter(|p| !p.hidden),
        None => Some(p),
    }
}

/// What a control shows in place of its value while another decides it: a delay in time with
/// the song takes its times from the note, and the right side's knob is how far it strays.
pub fn instead(d: &crate::model::Device, param: usize) -> Option<String> {
    in_time(&d.kind, &d.params, param)
}

/// The same for an effect inside a synth.
pub fn instead_inside(inst: &crate::model::Instrument, id: &str) -> Option<String> {
    let (n, k) = lettered(id)?;
    let d = inside(inst, n)?;
    let knobs = "abcdefgh".chars().map(|c| inst.at(&format!("fx{n}_{c}"), 0.0));
    let all: Vec<f32> = std::iter::once(0.0).chain(knobs).collect();
    in_time(d.kind, &all, k + 1)
}

fn in_time(kind: &str, params: &[f32], param: usize) -> Option<String> {
    if kind != "delay" || !(1..=2).contains(&param) {
        return None;
    }
    let s = spec("delay")?;
    let note = s.params[6].choice(*params.get(6)?);
    let name = s.params[6].choices.get(note).filter(|_| note > 0)?;
    let ratio = 0.5 + params.get(2)?;
    Some(if param == 1 || (ratio - 1.0).abs() < 0.005 { name.clone() } else { format!("x{ratio:.2}") })
}

/// Why turning a control wouldn't be heard, with the others as they are, in words.
pub fn idle(d: &crate::model::Device, param: usize) -> Option<String> {
    let (gain, name) = match (d.kind.as_str(), param) {
        // Four to a band, after the low cut: its shape, where it is, how much, and how wide.
        ("eq4", 1..=16) if (param - 1) % 4 != 2 => ((param - 1) / 4 * 4 + 3, "Gain".to_string()),
        // Three to a band, after the mix.
        ("eq", 1..=6) if (param - 1) % 3 != 1 => ((param - 1) / 3 * 3 + 2, format!("Gain {}", (param - 1) / 3 + 1)),
        _ => return None,
    };
    let spec = spec(&d.kind)?;
    // As it's shown, whatever the control's own numbers are.
    let shown = spec.params.get(gain)?.show(*d.params.get(gain)?);
    let number: String = shown.chars().take_while(|c| c.is_ascii_digit() || "+-.".contains(*c)).collect();
    (number.parse::<f32>().ok()?.abs() < 0.05)
        .then(|| format!("To hear that, turn its {name} up or down: it's at nothing now"))
}

/// Where an engine effect's knob is when the effect is added: heard, and not too much.
fn start(kind: &str, label: &str) -> f32 {
    match (kind, label) {
        ("reverb" | "hall", "Pre-delay") => 0.08, // 20 ms
        ("reverb" | "hall", "Width") => 1.0,
        ("hall", "Bloom") => 0.0,
        ("delay", "Feedback") => 0.35,
        ("chorus" | "freqshift", "Feedback") => 0.0,
        ("phaser", "Stages") => 2.0 / 15.0, // 6
        ("comp", "Threshold") => 0.3,       // -18 dB
        ("comp", "Ratio") => 3.0 / 19.0,    // 4:1
        ("comp", "Attack") => 0.697,        // 10 ms
        ("comp", "Release") => 0.568,       // 150 ms
        ("comp", "Makeup") => 0.0,
        ("eq", "Freq 1") => 0.333, // 200 Hz
        ("eq", "Freq 2") => 0.767, // 4 kHz
        ("distortion", "Drive") => 0.333,
        ("distortion", "Mode" | "Low cut" | "Filter") => 0.0,
        ("distortion", "Tone") => 1.0,
        ("distortion", "Output") => 22.0 / 36.0, // -2 dB
        ("filter", "Type" | "Drive") => 0.0,
        ("filter", "Cutoff") => 0.667, // 2 kHz
        ("filter", "Resonance") => 0.2,
        ("freqshift", "Stereo") => 0.0,
        ("utility", "Mono below" | "Flip") => 0.0,
        _ => 0.5,
    }
}

fn engine_spec(t: i32, kind: &'static str, name: &'static str, knobs: &[&str], mix: f32) -> DeviceSpec {
    let mut params = vec![ParamSpec::new("mix", "Mix", "%", 0.0, 1.0, mix)];
    for i in 0..8 {
        let label = knobs.get(i).copied().unwrap_or("");
        let mut p = meaning(kind, label, ParamSpec::new(&format!("k{i}"), label, "%", 0.0, 1.0, 0.5));
        p.def = start(kind, label);
        p.hidden = label.is_empty();
        params.push(p);
    }
    params.push(ParamSpec::new("wet_lo", "Trim lows", "Hz", 20.0, 2000.0, 20.0).log());
    params.push(ParamSpec::new("wet_hi", "Trim highs", "Hz", 500.0, 20000.0, 20000.0).log());
    DeviceSpec { kind, name, family: family(kind), params, engine: Some(t), analyzer: false, sidechain: false }
}

fn rust_specs() -> Vec<DeviceSpec> {
    let p = ParamSpec::new;
    let mut eq = vec![p("low_cut", "Low cut", "Hz", 20.0, 2000.0, 20.0).log()];
    for (b, (f, kind)) in [(100.0, 1.0), (500.0, 0.0), (2500.0, 0.0), (8000.0, 2.0)].iter().enumerate() {
        let g = format!("Band {}", b + 1);
        eq.push(
            p(&format!("b{b}_type"), "Shape", "", 0.0, 2.0, *kind)
                .choices(&["Bell", "Low shelf", "High shelf"])
                .group(&g),
        );
        eq.push(p(&format!("b{b}_freq"), "Freq", "Hz", 20.0, 20000.0, *f).log().group(&g));
        eq.push(p(&format!("b{b}_gain"), "Gain", "dB", -24.0, 24.0, 0.0).group(&g));
        eq.push(p(&format!("b{b}_q"), "Q", "", 0.1, 10.0, 0.7).log().group(&g));
    }
    eq.push(p("high_cut", "High cut", "Hz", 500.0, 20000.0, 20000.0).log());
    eq.push(p("output", "Output", "dB", -24.0, 24.0, 0.0));
    let spec = |kind: &'static str, name: &'static str, params: Vec<ParamSpec>| DeviceSpec {
        kind,
        name,
        family: family(kind),
        params,
        engine: None,
        analyzer: matches!(kind, "tuner" | "spectrum" | "loudness"),
        sidechain: kind == "compressor" || kind == "gate",
    };
    vec![
        spec("eq4", "Parametric EQ", eq),
        spec(
            "compressor",
            "Compressor",
            vec![
                p("threshold", "Threshold", "dB", -60.0, 0.0, -18.0),
                p("ratio", "Ratio", "", 1.0, 20.0, 4.0).log(),
                p("attack", "Attack", "ms", 0.1, 100.0, 10.0).log(),
                p("release", "Release", "ms", 10.0, 2000.0, 150.0).log(),
                p("knee", "Knee", "dB", 0.0, 18.0, 6.0),
                p("makeup", "Makeup", "dB", 0.0, 24.0, 0.0),
                p("mix", "Mix", "%", 0.0, 1.0, 1.0),
            ],
        ),
        spec(
            "limiter",
            "Limiter",
            vec![
                p("gain", "Gain", "dB", 0.0, 24.0, 0.0),
                p("ceiling", "Ceiling", "dB", -12.0, 0.0, -0.3),
                p("release", "Release", "ms", 10.0, 1000.0, 100.0).log(),
            ],
        ),
        spec(
            "gate",
            "Gate",
            vec![
                p("threshold", "Threshold", "dB", -80.0, 0.0, -50.0),
                p("range", "Range", "dB", -80.0, 0.0, -80.0),
                p("attack", "Attack", "ms", 0.1, 50.0, 1.0).log(),
                p("hold", "Hold", "ms", 0.0, 500.0, 20.0),
                p("release", "Release", "ms", 5.0, 2000.0, 100.0).log(),
            ],
        ),
        spec("tuner", "Tuner", vec![p("reference", "A4", "Hz", 415.0, 466.0, 440.0)]),
        spec("spectrum", "Spectrum", vec![]),
        spec("loudness", "Loudness", vec![]),
    ]
    .into_iter()
    .chain(crate::effects::specs())
    .collect()
}

#[cfg(test)]
mod meaning_tests {
    #[test]
    fn effects_show_what_their_knobs_mean() {
        let show = |kind: &str, label: &str, v: f32| {
            super::spec(kind).unwrap().params.iter().find(|p| p.label == label).unwrap().show(v)
        };
        assert_eq!(show("delay", "Mode", 0.5), "Ping-pong");
        assert_eq!(show("delay", "In time", 0.5), "1/8D");
        assert_eq!(show("delay", "Time L", 1.0), "2.00 s");
        assert_eq!(show("comp", "Threshold", 0.5), "-30.0 dB");
        assert_eq!(show("comp", "Ratio", 0.0), "1:1");
        assert_eq!(show("utility", "Pan", 0.5), "Centre");
        assert_eq!(show("utility", "Pan", 0.0), "Left 100");
        // The engine flips past the middle, not at it.
        assert_eq!((show("utility", "Flip", 0.5), show("utility", "Flip", 1.0)), ("Off".into(), "On".into()));
        assert_eq!(show("freqshift", "Shift", 0.5), "0 Hz");
        assert_eq!(show("filter", "Type", 0.5), "High");
        assert_eq!(show("utility", "Mono below", 0.0), "Off");
        assert_eq!(show("comp", "Ratio", 1.0), "Limit");
        let new = |kind: &str, label: &str| {
            let s = super::spec(kind).unwrap();
            let p = s.params.iter().find(|p| p.label == label).unwrap();
            p.show(p.def)
        };
        assert_eq!((new("comp", "Ratio"), new("comp", "Makeup")), ("4:1".into(), "0 dB".into()));
        assert_eq!((new("comp", "Threshold"), new("comp", "Attack")), ("-18.0 dB".into(), "10 ms".into()));
        assert_eq!((new("distortion", "Output"), new("phaser", "Stages")), ("-2.0 dB".into(), "6".into()));
        // A choice picked is the choice shown, on every effect.
        for d in super::all() {
            for p in d.params.iter().filter(|p| p.stepped()) {
                for i in 0..p.choices.len() {
                    assert_eq!(p.choice(p.choice_value(i)), i, "{} {}", d.name, p.label);
                }
            }
        }
    }
}

fn table() -> &'static (Vec<DeviceSpec>, HashMap<&'static str, usize>) {
    static T: OnceLock<(Vec<DeviceSpec>, HashMap<&'static str, usize>)> = OnceLock::new();
    T.get_or_init(|| {
        let mut v: Vec<DeviceSpec> =
            ENGINE.iter().map(|(t, k, n, knobs, mix)| engine_spec(*t, k, n, knobs, *mix)).collect();
        v.extend(rust_specs());
        let map = v.iter().enumerate().map(|(i, d)| (d.kind, i)).collect();
        (v, map)
    })
}

pub fn spec(kind: &str) -> Option<&'static DeviceSpec> {
    if let Some((path, id)) = plugin_kind(kind) {
        return plugin_spec(&path, &id);
    }
    let t = table();
    t.1.get(kind).map(|i| &t.0[*i])
}

/// A plugin device's kind: "clap:<id>@<path>".
pub fn plugin_kind(kind: &str) -> Option<(String, String)> {
    let rest = kind.strip_prefix("clap:")?;
    let (id, path) = rest.split_once('@')?;
    Some((path.to_string(), id.to_string()))
}

pub fn plugin_kind_of(path: &str, id: &str) -> String {
    format!("clap:{id}@{path}")
}

/// A plugin's device description (made once per plugin type, from its parameters).
fn plugin_spec(path: &str, id: &str) -> Option<&'static DeviceSpec> {
    use std::sync::Mutex;
    static KNOWN: OnceLock<Mutex<HashMap<String, &'static DeviceSpec>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Default::default);
    let key = format!("{id}@{path}");
    if let Some(s) = known.lock().unwrap().get(&key) {
        return Some(s);
    }
    let params = crate::params::plugin(path, id).to_vec();
    let name = crate::clap_host::list(std::path::Path::new(path))
        .ok()
        .and_then(|l| l.into_iter().find(|i| i.id == id))
        .map(|i| i.name)
        .unwrap_or_else(|| id.to_string());
    let spec: &'static DeviceSpec = Box::leak(Box::new(DeviceSpec {
        kind: Box::leak(plugin_kind_of(path, id).into_boxed_str()),
        name: Box::leak(name.into_boxed_str()),
        family: "Plugins",
        params,
        engine: None,
        analyzer: false,
        sidechain: false,
    }));
    known.lock().unwrap().insert(key, spec);
    Some(spec)
}

pub fn all() -> &'static [DeviceSpec] {
    &table().0
}

// ---- running them ---------------------------------------------------------------------------

/// A device's state on the audio thread.
pub enum Running {
    Engine(*mut ffi::prismo_fx, i32),
    Eq(Eq),
    Comp(Comp),
    Limiter(Limiter),
    Gate(Gate),
    /// One of the DAW's own, from effects/
    Effect(Box<crate::effects::Effect>),
    /// A hosted plugin
    Plugin(Box<crate::clap_host::Processor>),
    /// Looks only
    Through,
}

unsafe impl Send for Running {}

impl Running {
    /// If it's a split, that.
    pub fn split(&mut self) -> Option<&mut crate::effects::Split> {
        if let Running::Effect(e) = self
            && let crate::effects::Effect::Split(s) = &mut **e
        {
            return Some(s);
        }
        None
    }
    /// If it's a box outside, that.
    pub fn outside(&mut self) -> Option<&mut crate::effects::Outside> {
        if let Running::Effect(e) = self
            && let crate::effects::Effect::Outside(o) = &mut **e
        {
            return Some(o);
        }
        None
    }
    /// Frames it delays the sound by.
    pub fn latency(&self) -> usize {
        match self {
            Running::Plugin(p) => p.latency() as usize,
            Running::Limiter(l) => l.latency(),
            Running::Effect(e) => e.latency(),
            _ => 0,
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Running::Engine(f, _) = self {
            unsafe { ffi::prismo_fx_free(*f) }
        }
    }
}

impl Running {
    /// Made on the UI thread (it allocates); None for an unknown kind.
    pub fn new(kind: &str, rate: f32) -> Option<Running> {
        let s = spec(kind)?;
        if let Some(t) = s.engine {
            let f = unsafe { ffi::prismo_fx_new(rate, crate::instrument::MAX_BLOCK as i32) };
            return (!f.is_null()).then_some(Running::Engine(f, t));
        }
        Some(match kind {
            "eq4" => Running::Eq(Eq::new(rate)),
            "compressor" => Running::Comp(Comp::new(rate)),
            "limiter" => Running::Limiter(Limiter::new(rate)?),
            "gate" => Running::Gate(Gate::new(rate)),
            _ => match crate::effects::Effect::new(kind, rate) {
                Some(e) => Running::Effect(Box::new(e)),
                None => Running::Through,
            },
        })
    }

    /// Have Convolution play through a room, till when it's a plain reverb. Not while it's running.
    fn load_room(&mut self, room: &crate::pool::Audio) {
        let Running::Engine(f, 14) = self else { return };
        let longest = crate::rooms::LONGEST as f32;
        unsafe {
            let rate = 0.0; // the effect's own
            ffi::prismo_fx_load_impulse(*f, room.data.as_ptr(), room.frames as i32, 2, rate, longest);
        }
    }

    /// A device's running end, plugins included (with their UI end).
    pub fn for_device(d: &crate::model::Device, rate: f32) -> Option<(Running, Option<crate::clap_host::Instance>)> {
        let Some((path, id)) = plugin_kind(&d.kind) else {
            let mut r = Running::new(&d.kind, rate)?;
            // One that can't be read is said to be missing, where the song's others are.
            if let Some(room) = d.room.as_ref().and_then(|p| crate::rooms::read(p, rate as f64).ok()) {
                r.load_room(&room);
            }
            if let Running::Effect(e) = &mut r {
                match &mut **e {
                    crate::effects::Effect::Looper(l) => l.is(d.id),
                    crate::effects::Effect::Outside(o) => o.is(d.id, &d.params),
                    _ => {}
                }
            }
            return Some((r, None));
        };
        let (ui, proc) =
            crate::clap_host::load(std::path::Path::new(&path), &id, rate as f64, crate::instrument::MAX_BLOCK).ok()?;
        crate::clap_host::params_for(std::path::Path::new(&path), &id, Some(&ui.params));
        if let Some(s) = &d.state {
            use base64::Engine as _;
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(s) {
                ui.load_state(&bytes);
            }
        }
        Some((Running::Plugin(Box::new(proc)), Some(ui)))
    }

    /// Process `io` (stereo interleaved) in place. `key`: the sidechain's signal, if any.
    pub fn process(&mut self, io: &mut [f32], p: &[f32], key: Option<&[f32]>, at: crate::effects::At) {
        let n = io.len() / 2;
        match self {
            Running::Engine(f, t) => {
                if p.len() >= 11 {
                    unsafe {
                        ffi::prismo_fx_process(
                            *f,
                            *t,
                            io.as_mut_ptr(),
                            n as i32,
                            p[1..9].as_ptr(),
                            p[0],
                            at.bpm,
                            p[9],
                            p[10],
                        )
                    }
                }
            }
            Running::Eq(e) => e.process(io, p),
            Running::Comp(c) => c.process(io, p, key),
            Running::Limiter(l) => l.process(io, p),
            Running::Gate(g) => g.process(io, p, key),
            Running::Effect(e) => e.process(io, p, key, at),
            Running::Plugin(x) => {
                x.set_params(p);
                x.process_in_place(io, n);
            }
            Running::Through => {}
        }
    }

    /// How much it's pulling the level down now (dB, 0 none), for a meter.
    pub fn reduction(&self) -> f32 {
        match self {
            Running::Comp(c) => c.gr,
            Running::Limiter(l) => l.gr,
            Running::Gate(g) => g.gr,
            _ => 0.0,
        }
    }
}

fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}
fn to_db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}
fn coef(ms: f32, rate: f32) -> f32 {
    (-1.0 / (ms.max(0.01) * 0.001 * rate)).exp()
}

/// RBJ biquad, two channels.
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: [f32; 2],
    z2: [f32; 2],
}

impl Biquad {
    /// Kind: 0 bell, 1 low shelf, 2 high shelf, 3 high-pass, 4 low-pass.
    pub fn set(&mut self, kind: u8, hz: f32, q: f32, gain_db: f32, rate: f32) {
        let a = 10f32.powf(gain_db / 40.0);
        let w = 2.0 * PI * hz.clamp(10.0, rate * 0.49) / rate;
        let (c, s) = (w.cos(), w.sin());
        let al = s / (2.0 * q.max(0.05));
        let (b0, b1, b2, a0, a1, a2) = match kind {
            0 => (1.0 + al * a, -2.0 * c, 1.0 - al * a, 1.0 + al / a, -2.0 * c, 1.0 - al / a),
            1 | 2 => {
                let sq = 2.0 * a.sqrt() * al;
                if kind == 1 {
                    (
                        a * ((a + 1.0) - (a - 1.0) * c + sq),
                        2.0 * a * ((a - 1.0) - (a + 1.0) * c),
                        a * ((a + 1.0) - (a - 1.0) * c - sq),
                        (a + 1.0) + (a - 1.0) * c + sq,
                        -2.0 * ((a - 1.0) + (a + 1.0) * c),
                        (a + 1.0) + (a - 1.0) * c - sq,
                    )
                } else {
                    (
                        a * ((a + 1.0) + (a - 1.0) * c + sq),
                        -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
                        a * ((a + 1.0) + (a - 1.0) * c - sq),
                        (a + 1.0) - (a - 1.0) * c + sq,
                        2.0 * ((a - 1.0) - (a + 1.0) * c),
                        (a + 1.0) - (a - 1.0) * c - sq,
                    )
                }
            }
            3 => ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al),
            _ => ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al),
        };
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }
    /// The first of the two filters in BS.1770: what a head does to the top. The standard gives it as numbers for
    /// 48 kHz, and this gives those numbers, and the same curve at other rates. (Its shape isn't `set`'s shelf.)
    fn k_shelf(rate: f32) -> Biquad {
        let (k, q) = ((std::f64::consts::PI * 1681.974450955533 / rate as f64).tan(), 0.7071752369554196);
        let vh = 10f64.powf(3.999843853973347 / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        Biquad {
            b0: ((vh + vb * k / q + k * k) / a0) as f32,
            b1: (2.0 * (k * k - vh) / a0) as f32,
            b2: ((vh - vb * k / q + k * k) / a0) as f32,
            a1: (2.0 * (k * k - 1.0) / a0) as f32,
            a2: ((1.0 - k / q + k * k) / a0) as f32,
            ..Biquad::default()
        }
    }
    /// The second: less of the lowest.
    fn k_low_cut(rate: f32) -> Biquad {
        let (k, q) = ((std::f64::consts::PI * 38.13547087602444 / rate as f64).tan(), 0.5003270373238773);
        let a0 = 1.0 + k / q + k * k;
        Biquad {
            b0: 1.0,
            b1: -2.0,
            b2: 1.0,
            a1: (2.0 * (k * k - 1.0) / a0) as f32,
            a2: ((1.0 - k / q + k * k) / a0) as f32,
            ..Biquad::default()
        }
    }
    #[inline]
    pub fn run(&mut self, ch: usize, x: f32) -> f32 {
        let y = self.b0 * x + self.z1[ch];
        self.z1[ch] = self.b1 * x - self.a1 * y + self.z2[ch];
        self.z2[ch] = self.b2 * x - self.a2 * y;
        y
    }
    pub fn clear(&mut self) {
        self.z1 = [0.0; 2];
        self.z2 = [0.0; 2];
    }
    /// The magnitude at `hz`, for drawing the curve.
    pub fn response(&self, hz: f32, rate: f32) -> f32 {
        let w = 2.0 * PI * hz / rate;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        ((nr * nr + ni * ni) / (dr * dr + di * di).max(1e-12)).sqrt()
    }
}

/// Four bands and two cuts (each cut two stages: 24 dB an octave).
pub struct Eq {
    rate: f32,
    bands: [Biquad; 4],
    lo: [Biquad; 2],
    hi: [Biquad; 2],
    last: Vec<f32>,
}

impl Eq {
    pub fn new(rate: f32) -> Eq {
        Eq { rate, bands: [Biquad::default(); 4], lo: [Biquad::default(); 2], hi: [Biquad::default(); 2], last: vec![] }
    }
    fn update(&mut self, p: &[f32]) {
        if self.last.as_slice() == p {
            return;
        }
        for b in 0..4 {
            let i = 1 + b * 4;
            let kind = p[i].round() as u8;
            self.bands[b].set(kind, p[i + 1], p[i + 3], p[i + 2], self.rate);
        }
        for s in &mut self.lo {
            s.set(3, p[0], 0.707, 0.0, self.rate);
        }
        for s in &mut self.hi {
            s.set(4, p[17], 0.707, 0.0, self.rate);
        }
        self.last.clear();
        self.last.extend_from_slice(p);
    }
    pub fn process(&mut self, io: &mut [f32], p: &[f32]) {
        if p.len() < 19 {
            return;
        }
        self.update(p);
        let lo = p[0] > 20.5;
        let hi = p[17] < 19900.0;
        let out = db(p[18]);
        let active: [bool; 4] = std::array::from_fn(|b| p[1 + b * 4 + 2].abs() > 0.01);
        for f in io.chunks_exact_mut(2) {
            for (c, x) in f.iter_mut().enumerate() {
                let mut v = *x;
                if lo {
                    let a = self.lo[0].run(c, v);
                    v = self.lo[1].run(c, a);
                }
                for (band, on) in self.bands.iter_mut().zip(active) {
                    if on {
                        v = band.run(c, v);
                    }
                }
                if hi {
                    let a = self.hi[0].run(c, v);
                    v = self.hi[1].run(c, a);
                }
                *x = v * out;
            }
        }
    }
}

/// The EQ's curve at `hz` for drawing: dB.
pub fn eq_curve(p: &[f32], hz: f32, rate: f32) -> f32 {
    if p.len() < 19 {
        return 0.0;
    }
    let mut g = 1.0;
    let mut b = Biquad::default();
    for band in 0..4 {
        let i = 1 + band * 4;
        if p[i + 2].abs() > 0.01 {
            b.set(p[i].round() as u8, p[i + 1], p[i + 3], p[i + 2], rate);
            g *= b.response(hz, rate);
        }
    }
    if p[0] > 20.5 {
        b.set(3, p[0], 0.707, 0.0, rate);
        g *= b.response(hz, rate).powi(2);
    }
    if p[17] < 19900.0 {
        b.set(4, p[17], 0.707, 0.0, rate);
        g *= b.response(hz, rate).powi(2);
    }
    to_db(g) + p[18]
}

/// A feed-forward compressor with a soft knee; its detector hears the sidechain when it has one.
pub struct Comp {
    rate: f32,
    env: f32,
    pub gr: f32,
}

impl Comp {
    pub fn new(rate: f32) -> Comp {
        Comp { rate, env: 0.0, gr: 0.0 }
    }
    pub fn process(&mut self, io: &mut [f32], p: &[f32], key: Option<&[f32]>) {
        if p.len() < 7 {
            return;
        }
        let (th, ratio, knee, makeup, mix) = (p[0], p[1].max(1.0), p[4], db(p[5]), p[6]);
        let (att, rel) = (coef(p[2], self.rate), coef(p[3], self.rate));
        let mut most = 0f32;
        for i in 0..io.len() / 2 {
            let k = key.unwrap_or(io);
            let lvl = to_db(k[2 * i].abs().max(k[2 * i + 1].abs()));
            let over = lvl - th;
            let gr = if 2.0 * over < -knee {
                0.0
            } else if 2.0 * over.abs() <= knee && knee > 0.0 {
                (1.0 / ratio - 1.0) * (over + knee / 2.0).powi(2) / (2.0 * knee)
            } else {
                (1.0 / ratio - 1.0) * over
            };
            let target = -gr;
            let c = if target > self.env { att } else { rel };
            self.env = target + (self.env - target) * c;
            most = most.max(self.env);
            let g = db(-self.env) * makeup;
            for ch in 0..2 {
                let x = io[2 * i + ch];
                io[2 * i + ch] = x * (1.0 - mix) + x * g * mix;
            }
        }
        self.gr = most;
    }
}

/// The engine's limiter (`prismo_limiter_*`): the gain falls ahead of a peak and rises after it.
pub struct Limiter {
    of: *mut ffi::prismo_limiter,
    pub gr: f32,
}

impl Limiter {
    pub fn new(rate: f32) -> Option<Limiter> {
        let of = unsafe { ffi::prismo_limiter_new(rate) };
        (!of.is_null()).then_some(Limiter { of, gr: 0.0 })
    }
    pub fn latency(&self) -> usize {
        unsafe { ffi::prismo_limiter_latency(self.of) as usize }
    }
    pub fn process(&mut self, io: &mut [f32], p: &[f32]) {
        if p.len() < 3 {
            return;
        }
        unsafe {
            ffi::prismo_limiter_process(self.of, io.as_mut_ptr(), (io.len() / 2) as i32, p[0], p[1], p[2]);
            self.gr = ffi::prismo_limiter_reduction(self.of);
        }
    }
}

impl Drop for Limiter {
    fn drop(&mut self) {
        unsafe { ffi::prismo_limiter_free(self.of) }
    }
}

/// A gate: below the threshold the sound drops by the range, after the hold.
pub struct Gate {
    rate: f32,
    env: f32,
    held: f32,
    pub gr: f32,
}

impl Gate {
    pub fn new(rate: f32) -> Gate {
        Gate { rate, env: 1.0, held: 0.0, gr: 0.0 }
    }
    pub fn process(&mut self, io: &mut [f32], p: &[f32], key: Option<&[f32]>) {
        if p.len() < 5 {
            return;
        }
        let (th, floor) = (db(p[0]), db(p[1]));
        let (att, rel) = (coef(p[2], self.rate), coef(p[4], self.rate));
        let hold = p[3] * 0.001 * self.rate;
        let mut least = 1f32;
        for i in 0..io.len() / 2 {
            let k = key.unwrap_or(io);
            let lvl = k[2 * i].abs().max(k[2 * i + 1].abs());
            let open = if lvl > th {
                self.held = hold;
                true
            } else if self.held > 0.0 {
                self.held -= 1.0;
                true
            } else {
                false
            };
            let target = if open { 1.0 } else { floor };
            let c = if target > self.env { att } else { rel };
            self.env = target + (self.env - target) * c;
            io[2 * i] *= self.env;
            io[2 * i + 1] *= self.env;
            least = least.min(self.env);
        }
        self.gr = -to_db(least);
    }
}

// ---- loudness (EBU R128 / ITU BS.1770) -----------------------------------------------------

/// Loudness as BS.1770 measures it: K-weighted, in 100 ms steps.
pub struct Loudness {
    rate: f32,
    pre: Biquad,
    rlb: Biquad,
    acc: f64,
    count: usize,
    step: usize,
    /// The last 30 steps' mean squares (3 s).
    blocks: [f64; 30],
    at: usize,
    filled: usize,
    /// 400 ms gating blocks for the integrated value: their loudness, kept as a histogram.
    gated: Vec<u32>,
    pub momentary: f32,
    pub short: f32,
    pub integrated: f32,
}

const HIST_LO: f32 = -70.0;
const HIST_STEP: f32 = 0.1;

impl Loudness {
    pub fn new(rate: f32) -> Loudness {
        let (pre, rlb) = (Biquad::k_shelf(rate), Biquad::k_low_cut(rate));
        Loudness {
            rate,
            pre,
            rlb,
            acc: 0.0,
            count: 0,
            step: (rate * 0.1) as usize,
            blocks: [0.0; 30],
            at: 0,
            filled: 0,
            gated: vec![0; 800],
            momentary: -70.0,
            short: -70.0,
            integrated: -70.0,
        }
    }
    pub fn reset(&mut self) {
        *self = Loudness::new(self.rate);
    }
    /// Integrated loudness so far (LUFS).
    pub fn integrated(&self) -> f32 {
        self.integrated
    }
    fn lufs(ms: f64) -> f32 {
        (-0.691 + 10.0 * ms.max(1e-12).log10()) as f32
    }
    pub fn feed(&mut self, io: &[f32]) {
        for f in io.chunks_exact(2) {
            let mut e = 0.0;
            for (c, x) in f.iter().enumerate() {
                let y = self.rlb.run(c, self.pre.run(c, *x));
                e += (y * y) as f64;
            }
            self.acc += e;
            self.count += 1;
            if self.count >= self.step {
                self.blocks[self.at] = self.acc / self.count as f64;
                self.at = (self.at + 1) % 30;
                self.filled = (self.filled + 1).min(30);
                self.acc = 0.0;
                self.count = 0;
                let mean = |n: usize| {
                    let n = n.min(self.filled).max(1);
                    (0..n).map(|k| self.blocks[(self.at + 30 - 1 - k) % 30]).sum::<f64>() / n as f64
                };
                self.momentary = Self::lufs(mean(4));
                self.short = Self::lufs(mean(30));
                if self.filled >= 4 && self.momentary > HIST_LO {
                    let i = ((self.momentary - HIST_LO) / HIST_STEP) as usize;
                    if let Some(h) = self.gated.get_mut(i) {
                        *h += 1;
                    }
                }
                self.integrated = self.integrate();
            }
        }
    }
    fn integrate(&self) -> f32 {
        let power = |i: usize| 10f64.powf(((HIST_LO + (i as f32 + 0.5) * HIST_STEP) as f64 + 0.691) / 10.0);
        let (mut sum, mut n) = (0.0, 0u64);
        for (i, &c) in self.gated.iter().enumerate() {
            sum += power(i) * c as f64;
            n += c as u64;
        }
        if n == 0 {
            return -70.0;
        }
        let rel = Self::lufs(sum / n as f64) - 10.0;
        let (mut sum, mut n) = (0.0, 0u64);
        for (i, &c) in self.gated.iter().enumerate() {
            if HIST_LO + (i as f32 + 0.5) * HIST_STEP >= rel {
                sum += power(i) * c as f64;
                n += c as u64;
            }
        }
        if n == 0 { -70.0 } else { Self::lufs(sum / n as f64) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, amp: f32, n: usize) -> Vec<f32> {
        (0..n)
            .flat_map(|i| {
                let v = amp * (2.0 * PI * hz * i as f32 / 48000.0).sin();
                [v, v]
            })
            .collect()
    }
    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0, |m, v| m.max(v.abs()))
    }

    #[test]
    fn every_device_runs() {
        for d in all() {
            let mut r = Running::new(d.kind, 48000.0).unwrap();
            let mut io = sine(220.0, 0.5, 4800);
            r.process(&mut io, &d.defaults(), None, crate::effects::At::still(120.0, 48000.0));
            assert!(io.iter().all(|x| x.is_finite()), "{}", d.kind);
            assert!(peak(&io) < 4.0, "{}", d.kind);
        }
    }

    #[test]
    fn limiter_holds_the_ceiling() {
        let mut l = Limiter::new(48000.0).unwrap();
        let mut io = sine(100.0, 2.0, 48000);
        l.process(&mut io, &[6.0, -1.0, 100.0]);
        assert!(peak(&io) <= db(-1.0) + 1e-4, "{}", peak(&io));
        assert!(l.gr > 10.0);
    }

    #[test]
    fn compressor_listens_to_its_sidechain() {
        let mut c = Comp::new(48000.0);
        let p = [-30.0, 10.0, 1.0, 100.0, 0.0, 0.0, 1.0];
        let mut quiet = sine(220.0, 0.01, 9600);
        let key = sine(50.0, 0.9, 9600);
        c.process(&mut quiet, &p, Some(&key));
        assert!(peak(&quiet[9000..]) < 0.01 * 0.2, "ducked under a loud key");
    }

    #[test]
    fn gate_closes() {
        let mut g = Gate::new(48000.0);
        let mut io = sine(220.0, 0.001, 9600);
        g.process(&mut io, &[-40.0, -80.0, 1.0, 0.0, 5.0], None);
        assert!(peak(&io[9000..]) < 1e-5);
    }

    #[test]
    fn eq_boosts_its_band() {
        let mut p = spec("eq4").unwrap().defaults();
        p[1 + 4 + 1] = 1000.0;
        p[1 + 4 + 2] = 12.0;
        assert!((eq_curve(&p, 1000.0, 48000.0) - 12.0).abs() < 0.1);
        let mut e = Eq::new(48000.0);
        let mut io = sine(1000.0, 0.1, 9600);
        e.process(&mut io, &p);
        assert!((peak(&io[9000..]) / 0.1 - 3.98).abs() < 0.1);
    }

    #[test]
    fn loudness_of_a_reference_tone() {
        // The standard's own: a sine of 997 Hz at -18 dB on both sides is -18 LUFS, whatever the rate.
        for rate in [44100.0, 48000.0, 96000.0] {
            let mut l = Loudness::new(rate);
            let one = |i: usize| db(-18.0) * (2.0 * std::f64::consts::PI * 997.0 * i as f64 / rate as f64).sin() as f32;
            let tone: Vec<f32> = (0..rate as usize * 4).flat_map(|i| [one(i); 2]).collect();
            l.feed(&tone);
            assert!((l.momentary + 18.0).abs() < 0.03 && (l.integrated + 18.0).abs() < 0.06, "{}", l.momentary);
        }
        // And its numbers for 48 kHz.
        let (s, h) = (Biquad::k_shelf(48000.0), Biquad::k_low_cut(48000.0));
        let ours = [s.b0, s.b1, s.b2, s.a1, s.a2, h.a1, h.a2];
        let theirs = [1.5351249, -2.6916962, 1.1983928, -1.6906593, 0.7324808, -1.9900475, 0.9900723];
        assert!(ours.iter().zip(theirs).all(|(a, b)| (a - b).abs() < 2e-6), "{ours:?}");
    }
}
