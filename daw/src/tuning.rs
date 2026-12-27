// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Tunings other than the usual twelve equal steps: some that come with Prismo, and any in a
//! Scala file (.scl).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tuning {
    pub name: String,
    /// Each step above the first, in cents, the last of them where it begins again.
    pub cents: Vec<f64>,
    /// The key it's built up from (0: C).
    #[serde(default)]
    pub root: u8,
}

/// Those that come with Prismo: a name, what it's for, and its steps.
pub const BUILT_IN: &[(&str, &[f64])] = &[
    (
        "Just: chords ring pure",
        &[111.731, 203.91, 315.641, 386.314, 498.045, 590.224, 701.955, 813.686, 884.359, 1017.596, 1088.269, 1200.0],
    ),
    (
        "Pythagorean: pure fifths",
        &[113.685, 203.91, 294.135, 407.82, 498.045, 611.73, 701.955, 815.64, 905.865, 996.09, 1109.775, 1200.0],
    ),
    (
        "Meantone: old organs",
        &[76.049, 193.157, 310.265, 386.314, 503.422, 579.471, 696.578, 772.627, 889.735, 1006.843, 1082.892, 1200.0],
    ),
    (
        "Werckmeister: Bach's day",
        &[90.225, 192.18, 294.135, 390.225, 498.045, 588.27, 696.09, 792.18, 888.27, 996.09, 1092.18, 1200.0],
    ),
    (
        "Quarter tones: 24 steps",
        &[
            50.0, 100.0, 150.0, 200.0, 250.0, 300.0, 350.0, 400.0, 450.0, 500.0, 550.0, 600.0, 650.0, 700.0, 750.0,
            800.0, 850.0, 900.0, 950.0, 1000.0, 1050.0, 1100.0, 1150.0, 1200.0,
        ],
    ),
    ("Five equal steps, near a slendro", &[240.0, 480.0, 720.0, 960.0, 1200.0]),
];

impl Tuning {
    pub fn built_in(name: &str) -> Option<Tuning> {
        let (name, cents) = BUILT_IN.iter().find(|t| t.0 == name)?;
        Some(Tuning { name: name.to_string(), cents: cents.to_vec(), root: 0 })
    }

    /// How far a key is from where it usually is, in semitones. The root nearest middle C stays
    /// where it was.
    pub fn off(&self, key: u8) -> f32 {
        let n = self.cents.len() as i32;
        if n == 0 {
            return 0.0;
        }
        let d = key as i32 - 60 - (self.root % 12) as i32;
        let (round, step) = (d.div_euclid(n), d.rem_euclid(n));
        let whole = self.cents[n as usize - 1];
        let up = if step == 0 { 0.0 } else { self.cents[step as usize - 1] };
        ((round as f64 * whole + up) / 100.0 - d as f64) as f32
    }

    pub fn table(&self) -> [f32; 128] {
        std::array::from_fn(|k| self.off(k as u8))
    }

    /// One from a Scala file: a line about it, how many steps, and each step as cents (with a
    /// point) or a ratio. Lines that begin with `!` are remarks.
    pub fn from_scala(name: &str, text: &str) -> Result<Tuning, String> {
        let mut lines = text.lines().map(str::trim).filter(|l| !l.starts_with('!'));
        let _about = lines.next().ok_or("it's empty")?;
        let first = |l: &str| l.split_whitespace().next().unwrap_or("").to_string();
        let count: usize =
            lines.next().map(first).and_then(|l| l.parse().ok()).ok_or("it doesn't say how many steps")?;
        let mut cents = vec![];
        for l in lines.map(first).filter(|l| !l.is_empty()).take(count) {
            let c = if l.contains('.') {
                l.parse::<f64>().ok()
            } else {
                let (a, b) = l.split_once('/').unwrap_or((&l, "1"));
                let (a, b) = (a.parse::<f64>().ok(), b.parse::<f64>().ok());
                a.zip(b).filter(|(a, b)| *a > 0.0 && *b > 0.0).map(|(a, b)| 1200.0 * (a / b).log2())
            };
            cents.push(c.filter(|c| c.is_finite()).ok_or(format!("\u{201c}{l}\u{201d} isn't a step"))?);
        }
        if cents.len() != count || !(1..=127).contains(&count) || cents[count - 1] <= 0.0 {
            return Err("some of its steps are missing".into());
        }
        Ok(Tuning { name: name.into(), cents, root: 0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_go_where_the_tuning_says() {
        let j = Tuning::built_in("Just: chords ring pure").unwrap();
        assert_eq!((j.off(60), j.off(72)), (0.0, 0.0));
        // A pure third is flatter than the piano's by a seventh of a semitone.
        assert!((j.off(64) + 0.13686).abs() < 1e-3 && (j.off(52) - j.off(64)).abs() < 1e-6);
        let g = Tuning { root: 7, ..j };
        assert!(g.off(67).abs() < 1e-6 && (g.off(71) + 0.13686).abs() < 1e-3);
        // More steps than keys to an octave: an octave's twice as far along the keyboard.
        let q = Tuning::built_in("Quarter tones: 24 steps").unwrap();
        assert!((q.off(61) + 0.5).abs() < 1e-6 && (q.off(84) + 12.0).abs() < 1e-6);
        for (name, c) in BUILT_IN {
            assert!(c.windows(2).all(|w| w[1] > w[0]) && c.last() == Some(&1200.0), "{name}");
        }
    }

    #[test]
    fn scala_files_are_read() {
        let t = Tuning::from_scala("x", "! x.scl\n!\nA fifth and an octave\n 3\n!\n 100.0 cents\n 3/2\n 2\n").unwrap();
        assert_eq!(t.cents[0], 100.0);
        assert!((t.cents[1] - 701.955).abs() < 1e-3 && t.cents[2] == 1200.0);
        assert!(Tuning::from_scala("x", "about\n 3\n 3/2\n").is_err());
        assert!(Tuning::from_scala("x", "about\n 1\n what\n").is_err());
        assert!(Tuning::from_scala("x", "").is_err());
    }
}
