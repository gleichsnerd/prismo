// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What's different between a song and how it was, a line for each thing: for whoever can't see it.

use crate::devices;
use crate::model::{Clip, Device, Kind, Set, Track};
use crate::time;

/// Each difference, in words. None: they're the same song.
pub fn between(was: &Set, is: &Set) -> Vec<String> {
    let mut all = vec![];
    if was == is {
        return all;
    }
    if was.name != is.name {
        all.push(format!("The song is called {}, not {}", is.name, was.name));
    }
    if was.tempo != is.tempo {
        all.push(format!("The tempo is {}, from {}", num(is.tempo), num(was.tempo)));
    }
    if was.beats_per_bar != is.beats_per_bar || was.meters != is.meters {
        let all_of = |s: &Set| {
            let one = |m: &wish::Meter| match m.bar {
                1 => format!("{}/{}", m.num, m.den),
                bar => format!("{}/{} from bar {bar}", m.num, m.den),
            };
            crate::script::routing::meters(s).iter().map(one).collect::<Vec<_>>().join(", ")
        };
        all.push(format!("The time signature is {}, from {}", all_of(is), all_of(was)));
    }
    if was.tempo_changes != is.tempo_changes {
        all.push("The changes of tempo along the song changed".into());
    }
    if (was.looping, was.loop_start, was.loop_end) != (is.looping, is.loop_start, is.loop_end) {
        all.push(match is.looping {
            true => format!("It repeats from {} to {}", at(is, is.loop_start), at(is, is.loop_end)),
            false => "It doesn't repeat".into(),
        });
    }
    if was.markers != is.markers {
        let names: Vec<_> = is.markers.iter().map(|m| format!("{} at {}", m.name, at(is, m.beat))).collect();
        all.push(match names.is_empty() {
            true => "The song's parts have no names now".into(),
            false => format!("The song's parts: {}", names.join(", ")),
        });
    }
    if was.script != is.script {
        all.push("The song's script changed".into());
    }
    let before = |t: &Track| was.all_tracks().find(|x| x.id == t.id);
    for t in is.all_tracks() {
        match before(t) {
            None => all.push(format!("Added the track {}: {}{}", t.name, what(t), holds(t))),
            Some(b) if b != t => track(b, t, was, is, &mut all),
            Some(_) => {}
        }
    }
    for t in was.tracks.iter().filter(|t| is.track(t.id).is_none()) {
        all.push(format!("Removed the track {}", t.name));
    }
    let order = |s: &Set, o: &Set| s.tracks.iter().map(|t| t.id).filter(|t| o.track(*t).is_some()).collect::<Vec<_>>();
    if order(was, is) != order(is, was) {
        all.push("The tracks are in another order".into());
    }
    if all.is_empty() {
        all.push("The song's other settings changed".into());
    }
    all
}

fn track(was: &Track, is: &Track, before: &Set, now: &Set, all: &mut Vec<String>) {
    let from = all.len();
    let name = &is.name;
    let mut say = |what: String| all.push(format!("{name}: {what}"));
    if was.name != is.name {
        say(format!("renamed, from {}", was.name));
    }
    if was.instrument != is.instrument {
        let (a, b) = (was.instrument.label(), is.instrument.label());
        say(if a == b { "its sound's controls changed".into() } else { format!("its sound is {b}, from {a}") });
    }
    for (what, a, b, unit) in
        [("volume", was.volume, is.volume, " dB"), ("pan", was.pan, is.pan, ""), ("timing", was.shift, is.shift, " ms")]
    {
        if a != b {
            say(format!("{what} {}{unit}, from {}{unit}", num(b as f64), num(a as f64)));
        }
    }
    for (a, b, on, off) in
        [(was.mute, is.mute, "muted", "not muted any more"), (was.solo, is.solo, "soloed", "not soloed any more")]
    {
        if a != b {
            say(if b { on } else { off }.into());
        }
    }
    for d in &is.devices {
        let called = effect(d);
        match was.devices.iter().find(|x| x.id == d.id) {
            None => say(format!("added {called}")),
            Some(b) if b != d => say(knobs(b, d, &called)),
            Some(_) => {}
        }
    }
    for d in was.devices.iter().filter(|d| is.devices.iter().all(|x| x.id != d.id)) {
        say(format!("took off {}", effect(d)));
    }
    for c in &is.clips {
        match was.clips.iter().find(|x| x.id == c.id) {
            None => say(format!("added the clip {} at {}{}", c.name, at(now, c.start), notes(c))),
            Some(b) if b != c => {
                let mut what = vec![];
                if b.name != c.name {
                    what.push(format!("renamed, from {}", b.name));
                }
                if b.start != c.start {
                    what.push(format!("moved to {}, from {}", at(now, c.start), at(before, b.start)));
                }
                if b.length != c.length {
                    what.push(format!("{} beats long, from {}", num(c.length), num(b.length)));
                }
                if b.mute != c.mute {
                    what.push(if c.mute { "muted" } else { "not muted any more" }.into());
                }
                if b.notes != c.notes {
                    what.push(format!("its notes changed ({} now, {} before)", c.notes.len(), b.notes.len()));
                }
                if what.is_empty() {
                    what.push("changed".into());
                }
                say(format!("the clip {}: {}", c.name, what.join(", ")));
            }
            Some(_) => {}
        }
    }
    for c in was.clips.iter().filter(|c| is.clips.iter().all(|x| x.id != c.id)) {
        say(format!("removed the clip {} at {}", c.name, at(before, c.start)));
    }
    crate::script::routing::between(was, is, before, now).into_iter().for_each(&mut say);
    for (same, what) in [
        (was.note_fx == is.note_fx, "what its notes go through changed"),
        (was.slots == is.slots, "its clips in the grid changed"),
    ] {
        if !same {
            say(what.into());
        }
    }
    if all.len() == from {
        all.push(format!("{name}: changed"));
    }
}

fn knobs(was: &Device, is: &Device, called: &str) -> String {
    let mut what = vec![];
    if was.on != is.on {
        what.push(if is.on { "switched on" } else { "switched off" }.to_string());
    }
    if let Some(spec) = devices::spec(&is.kind) {
        for (i, (p, name)) in spec.params.iter().zip(spec.knob_names()).enumerate() {
            let (Some(a), Some(b), Some(name)) = (was.params.get(i), is.params.get(i), name) else { continue };
            if a != b {
                let said = |v: f32| match p.choices.get(p.said(v).round() as usize) {
                    Some(c) if !p.choices.is_empty() => c.clone(),
                    _ => num(p.said(v) as f64),
                };
                what.push(format!("{name} {}, from {}", said(*b), said(*a)));
            }
        }
    }
    if what.is_empty() {
        what.push("changed".into());
    }
    format!("{called}: {}", what.join("; "))
}

fn effect(d: &Device) -> String {
    devices::spec(&d.kind).map_or(d.kind.clone(), |s| s.name.to_string())
}

fn what(t: &Track) -> String {
    match t.kind {
        Kind::Instrument => t.instrument.label(),
        k => format!("{k:?}").to_lowercase(),
    }
}

fn holds(t: &Track) -> String {
    match t.clips.len() {
        0 => String::new(),
        1 => ", with a clip".into(),
        n => format!(", with {n} clips"),
    }
}

fn notes(c: &Clip) -> String {
    match (c.audio.is_some(), c.notes.len()) {
        (true, _) => ", a recording".into(),
        (_, 1) => ", with 1 note".into(),
        (_, n) => format!(", with {n} notes"),
    }
}

/// "bar 5", or "bar 5, beat 2.5"
fn at(set: &Set, beat: f64) -> String {
    let (bar, start, _) = time::bar_of(set, beat + 1e-9);
    match beat - start {
        into if into < 1e-6 => format!("bar {}", bar + 1),
        into => format!("bar {}, beat {}", bar + 1, num(into + 1.0)),
    }
}

pub fn num(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_changed_is_said() {
        let was = Set::demo();
        assert!(between(&was, &was).is_empty());
        let mut is = was.clone();
        is.tempo += 2.0;
        let bass = is.tracks.iter().position(|t| t.name == "Bass").unwrap();
        let id = is.tracks[bass].id;
        is.tracks[bass].volume = -9.0;
        let clip = is.tracks[bass].clips.remove(0);
        let limiter = is.add_device(id, "limiter").unwrap();
        let said = between(&was, &is).join("\n");
        for words in ["The tempo is", "Bass: volume -9 dB", "added Limiter", &format!("removed the clip {}", clip.name)]
        {
            assert!(said.contains(words), "{words}\n{said}");
        }
        let mut then = is.clone();
        then.device_mut(limiter).unwrap().params[0] += 1.0;
        then.tracks.remove(0);
        let said = between(&is, &then);
        assert!(said.len() == 2 && said[0].contains("Limiter: gain "), "{said:?}");
        assert!(said[1].starts_with("Removed the track"), "{said:?}");
    }
}
