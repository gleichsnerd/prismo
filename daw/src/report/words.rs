// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A report in words.

use std::fmt::{self, Display, Formatter};

use super::{Bars, Fault, Heard, Part, Report, What};

impl Display for Bars {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        if self.from == self.to {
            write!(f, "bar {}", self.from)
        } else {
            write!(f, "bars {} to {}", self.from, self.to)
        }
    }
}

/// "bars 1 to 4, 9 and 13 to 16"
pub(super) fn all_bars(bars: &[Bars]) -> String {
    let one = |b: &Bars| b.to_string().split_once(' ').map(|x| x.1.to_string()).unwrap_or_default();
    match bars {
        [] => "nowhere".into(),
        [b] => b.to_string(),
        all => format!("bars {}", listed(&all.iter().map(one).collect::<Vec<_>>())),
    }
}

/// "a, b and c"
pub(super) fn listed<S: AsRef<str>>(all: &[S]) -> String {
    let all: Vec<&str> = all.iter().map(|s| s.as_ref()).collect();
    match all.as_slice() {
        [] => String::new(),
        [one] => one.to_string(),
        [some @ .., last] => format!("{} and {last}", some.join(", ")),
    }
}

/// A number with no more to it than there is: 112, or 112.5.
pub(super) fn short(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub(super) fn pitch(hz: f32) -> String {
    if hz >= 1000.0 { format!("{} kHz", short((hz as f64 / 100.0).round() / 10.0)) } else { format!("{hz:.0} Hz") }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |first| first.to_uppercase().collect::<String>() + c.as_str())
}

/// Chords one after another: each only as it changes, and what goes round said once.
pub(super) fn chords(all: &[Option<String>]) -> Option<String> {
    all.iter().find(|c| c.is_some())?;
    let mut round = all;
    let mut times = 1;
    for n in 1..=all.len() / 2 {
        if all.len().is_multiple_of(n) && all.chunks(n).all(|c| c == &all[..n]) {
            (round, times) = (&all[..n], all.len() / n);
            break;
        }
    }
    let mut said: Vec<&str> = round.iter().map(|c| c.as_deref().unwrap_or("none")).collect();
    said.dedup();
    let said = said.join(", ");
    Some(if times > 1 && round.len() > 1 { format!("{said} ({times} times round)") } else { said })
}

impl Display for Report {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        writeln!(f, "{}", self.name)?;
        let [begins, ends] = self.tempo;
        let tempo = if begins == ends { short(begins) } else { format!("{} going to {}", short(begins), short(ends)) };
        let key = self.key.as_ref().map_or(String::new(), |k| format!(", in {k}"));
        let length = format!("{}:{:02}", self.seconds as u32 / 60, self.seconds as u32 % 60);
        writeln!(f, "{}, {length} long, at {tempo} BPM in {}{key}.", capital(&self.bars.to_string()), self.meter)?;
        match (self.loudness, self.peak) {
            (Some(l), Some(p)) => {
                let wide = self.width.map_or(String::new(), |w| format!(" It's {}.", width(w)));
                writeln!(f, "Loudness {l:.1} LUFS, highest peak {p:.1} dB.{wide}")?;
            }
            _ => writeln!(f, "There's nothing to hear: it's silent, or has nothing on the timeline.")?,
        }
        if !self.missing.is_empty() {
            writeln!(f, "\nMissing, so not in this report")?;
            self.missing.iter().try_for_each(|m| writeln!(f, "- {m}"))?;
        }
        writeln!(f, "\nParts")?;
        self.parts.iter().try_for_each(|p| write!(f, "{p}"))?;
        writeln!(f, "\nTracks, each by itself")?;
        self.tracks.iter().try_for_each(|t| write!(f, "{t}"))?;
        writeln!(f, "\nWorth a listen")?;
        if self.check.is_empty() {
            writeln!(f, "- Nothing stands out.")?;
        }
        self.check.iter().try_for_each(|c| writeln!(f, "- {c}"))
    }
}

pub(super) fn width(w: f32) -> &'static str {
    match w {
        ..0.02 => "mono",
        ..0.1 => "narrow",
        ..0.35 => "wide",
        _ => "very wide",
    }
}

impl Display for Part {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        let name = if self.name.is_empty() { String::new() } else { format!("{}, ", self.name) };
        let bars = if self.name.is_empty() { capital(&self.bars.to_string()) } else { self.bars.to_string() };
        write!(f, "- {name}{bars}: ")?;
        let Some(loud) = self.loudness else { return writeln!(f, "silent.") };
        write!(
            f,
            "{loud:.1} LUFS. {}.",
            if self.tracks.is_empty() { "No track".into() } else { listed(&self.tracks) }
        )?;
        if let Some(c) = chords(&self.chords) {
            write!(f, " Chords: {c}.")?;
        }
        writeln!(f)
    }
}

impl Display for Heard {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        let sound = self.sound.as_deref().unwrap_or("recordings");
        write!(f, "- {}: {sound}", self.name)?;
        if !self.effects.is_empty() {
            write!(f, ", through {}", listed(&self.effects))?;
        }
        write!(f, ". ")?;
        let Some(loud) = self.loudness else {
            return writeln!(f, "{}", if self.muted { "Muted." } else { "Silent." });
        };
        write!(f, "{loud:.1} LUFS")?;
        match self.over_balance {
            Some(by) if by.abs() < 1.5 => write!(f, ", about where Balance would have it")?,
            Some(by) => {
                let way = if by > 0.0 { "louder" } else { "quieter" };
                write!(f, ", {:.1} dB {way} than Balance would have it", by.abs())?;
            }
            None => {}
        }
        let mut most = self.spectrum.named();
        most.sort_by(|a, b| b.1.total_cmp(&a.1));
        let near = most.iter().filter(|m| m.1 > most[0].1 - 3.0).map(|m| m.0).take(2).collect::<Vec<_>>();
        write!(f, ". Strongest in the {}", listed(&near))?;
        writeln!(f, ". Plays in {}.", all_bars(&self.plays))
    }
}

impl Display for Fault {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        let (bars, who, n) = (capital(&all_bars(&self.bars)), listed(&self.tracks), self.amount);
        let hz = self.hz.map(pitch).unwrap_or_default();
        match self.what {
            What::Clipping => write!(
                f,
                "{bars}: the song goes {n:.1} dB over what a file can hold, which is cut off as distortion. Turn the \
                 master down, or put a limiter on it."
            ),
            What::ClippedRecording => write!(
                f,
                "{bars}: {who} has a recording with its tops cut off, about {n:.0} times a second. That's in the \
                 recording itself, so turning it down won't mend it."
            ),
            What::Clicks => {
                let s = if n == 1.0 { "a click" } else { "clicks" };
                write!(f, "{bars}: {who} may have {s} ({n:.0}), where no note begins. Fades on its clips could help.")
            }
            What::Overlap => write!(
                f,
                "{bars}: {who} are both strongest around {hz}, for {:.0}% of the time they're there together. One may \
                 be hiding the other.",
                n * 100.0
            ),
            What::TooLow => write!(
                f,
                "{bars}: up to {n:.0} dB more under 120 Hz than in all the rest, mostly from {who}. It may boom, and \
                 small speakers will hardly play it."
            ),
            What::Harsh => write!(
                f,
                "{bars}: at most {n:.0} dB more from 2.5 to 6.5 kHz than in the middle, mostly from {who}. It may \
                 sound harsh."
            ),
            What::LostInMono => {
                let who = if who.is_empty() { "the whole song".into() } else { who };
                write!(f, "{bars}: {who} gets {n:.0} dB quieter in mono, as on a phone's one speaker.")
            }
            What::Flat => write!(
                f,
                "{bars}: the drums' peaks are only {n:.1} dB over how loud it is, so they may not punch. Less \
                 compression or limiting would let them."
            ),
        }
    }
}
