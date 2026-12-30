// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What tracks are called when nobody's said.

use super::*;

/// What a track's called, when nobody's said: after the sound it plays.
pub(super) fn called_after(inst: &Instrument) -> String {
    match inst {
        Instrument::Prism { patch, .. } => crate::sounds::group(patch.as_deref()).into(),
        i @ Instrument::Own { .. } => i.label().split(" · ").next().unwrap_or("Synth").into(),
        Instrument::Kit { .. } => "Drums".into(),
        Instrument::Model { model, .. } => crate::models::get(model).map_or(model.clone(), |m| m.name.clone()),
        Instrument::Sampler { instrument, .. } if crate::real::INSTRUMENTS.contains(&instrument.as_str()) => {
            instrument.clone()
        }
        Instrument::Sampler { .. } => "Sampler".into(),
        i @ Instrument::Font { .. } if i.is_drums() => "Drums".into(),
        Instrument::Font { name, .. } => name.clone(),
        Instrument::Plugin { name, .. } | Instrument::Gear { port: name, .. } => name.clone(),
    }
}

/// Whether that's a name, or that name with a number after it.
pub(super) fn is_called(name: &str, base: &str) -> bool {
    let rest = name.strip_prefix(base);
    rest.is_some_and(|r| r.is_empty() || r.strip_prefix(' ').is_some_and(|n| n.parse::<u32>().is_ok()))
}

/// That name, with a number after it if another track has it.
pub(super) fn free_name(set: &Set, base: &str, but: Option<u64>) -> String {
    let taken = |name: &str| set.tracks.iter().any(|t| Some(t.id) != but && t.name == name);
    let more = (2..).map(|n| format!("{base} {n}"));
    std::iter::once(base.to_string()).chain(more).find(|n| !taken(n)).unwrap_or_default()
}

/// What a track's to be called once it plays something else, if it was called after what it played: a
/// harp called "Grand piano" helps nobody. A name somebody gave it stays, and so does one a script uses.
pub(super) fn renamed_with(set: &Set, id: u64, inst: &Instrument, mine: Option<&str>) -> Option<String> {
    let t = set.track(id)?;
    let was = t.mine.clone().unwrap_or_else(|| called_after(&t.instrument));
    let is = mine.map_or_else(|| called_after(inst), Into::into);
    // A song's begun with a "Piano".
    let piano = t.name == "Piano" && was.ends_with("piano");
    let after = (is_called(&t.name, &was) || piano) && !is_called(&t.name, &is) && !set.script.contains(&t.name);
    after.then(|| free_name(set, &is, Some(id)))
}
