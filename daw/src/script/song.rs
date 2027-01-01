// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What a script says of the whole song: how fast it goes, its time signatures, its swing and its tuning. Told to it,
//! made into changes of the set, and written as Wish.

use serde_json::{Value, json};
use wish::{Call, Meter, SongInfo, Tempo};

use super::{num, quoted};
use crate::model::{MeterChange, Set, TempoChange};
use crate::tuning::{BUILT_IN, Tuning};

/// The tunings that come with Prismo.
pub(super) fn tunings() -> Vec<wish::Tuning> {
    BUILT_IN.iter().filter_map(|t| Tuning::built_in(t.0)).map(|t| tuning_info(&t)).collect()
}

fn tuning_info(t: &Tuning) -> wish::Tuning {
    wish::Tuning { name: t.name.clone(), cents: t.cents.clone(), root: t.root }
}

/// What a script sees of all this.
pub(crate) fn info(set: &Set) -> SongInfo {
    SongInfo {
        tempos: tempos(set),
        meters: meters(set),
        swing: set.swing,
        tuning: set.tuning.as_ref().map(tuning_info),
    }
}

/// The tempo the song begins with, and each change.
fn tempos(set: &Set) -> Vec<Tempo> {
    let first = Tempo { beat: 0.0, bpm: set.tempo, smooth: false };
    let mut all = vec![first];
    for c in &set.tempo_changes {
        // One at the very start takes the place of the song's own.
        let beat = c.beat.max(0.0);
        wish::put_tempo(&mut all, Tempo { beat, bpm: c.bpm, smooth: c.smooth && beat > 0.0 });
    }
    all
}

/// The song's time signatures as scripts have them: the one it begins with is always there.
pub(crate) fn meters(set: &Set) -> Vec<Meter> {
    let (num, den) = crate::time::meter_at_bar(set, 0);
    let mut all = vec![Meter { bar: 1, num, den }];
    let mut later: Vec<&MeterChange> = set.meters.iter().filter(|m| m.bar > 0).collect();
    later.sort_by_key(|m| m.bar);
    all.extend(later.iter().map(|m| Meter { bar: m.bar + 1, num: m.num, den: m.den }));
    all
}

fn set_meter(set: &mut Set, new: Meter) {
    let mut all = meters(set);
    wish::put_meter(&mut all, new);
    let first = all[0];
    // Those the song's own number of beats can say are said by that, as the Song page does.
    let plain = first.den == 4 && first.num <= 16;
    if plain {
        set.beats_per_bar = first.num;
    }
    let rest = all.iter().skip(plain as usize);
    set.meters = rest.map(|m| MeterChange { bar: m.bar - 1, num: m.num, den: m.den }).collect();
}

/// Do one of these calls. What couldn't be done is the error.
pub(super) fn apply(set: &mut Set, c: &Call) -> Result<(), String> {
    match c {
        Call::Tempo(t) => {
            let bpm = t.bpm.clamp(20.0, 400.0);
            set.tempo_changes.retain(|c| !wish::same_beat(c.beat.max(0.0), t.beat));
            if wish::same_beat(t.beat, 0.0) {
                set.tempo = bpm;
            } else {
                let at = set.tempo_changes.partition_point(|c| c.beat < t.beat);
                set.tempo_changes.insert(at, TempoChange { beat: t.beat, bpm, smooth: t.smooth });
            }
        }
        Call::RemoveTempo(beat) => {
            let were = set.tempo_changes.len();
            set.tempo_changes.retain(|c| !wish::same_beat(c.beat, *beat));
            if set.tempo_changes.len() == were {
                return Err(format!("The tempo doesn't change at beat {}", num(*beat)));
            }
        }
        Call::Meter(m) => set_meter(set, *m),
        Call::Swing(v) => set.swing = v.clamp(0.0, 1.0),
        Call::Tuning(t) => {
            set.tuning = t.as_ref().map(|t| Tuning { name: t.name.clone(), cents: t.cents.clone(), root: t.root % 12 });
        }
        _ => {}
    }
    Ok(())
}

// ---- told to agents ----------------------------------------------------------------------------

/// All of it, leaving out the swing and the tuning if there's none.
pub(crate) fn told(set: &Set) -> Vec<(&'static str, Value)> {
    let of = |m: &Meter| json!({"bar": m.bar, "signature": format!("{}/{}", m.num, m.den)});
    let mut out = vec![("time_signatures", meters(set).iter().map(of).collect())];
    let changes = tempos(set).split_off(1);
    if !changes.is_empty() {
        let of = |t: &Tempo| json!({"beat": t.beat, "tempo": t.bpm, "smooth": t.smooth});
        out.push(("tempo_changes", changes.iter().map(of).collect()));
    }
    if set.swing != 0.0 {
        out.push(("swing", json!((set.swing as f64 * 1000.0).round() / 1000.0)));
    }
    if let Some(t) = &set.tuning {
        out.push(("tuning", json!({"name": t.name, "root": root(t), "steps": t.cents.len()})));
    }
    out
}

fn root(t: &Tuning) -> &'static str {
    ["c", "c#", "d", "d#", "e", "f", "f#", "g", "g#", "a", "a#", "b"][t.root as usize % 12]
}

/// What's different in all this, a line for each thing.
pub(crate) fn between(was: &Set, is: &Set) -> Vec<String> {
    let mut all = vec![];
    if was.tempo != is.tempo {
        all.push(format!("The tempo is {}, from {}", num(is.tempo), num(was.tempo)));
    }
    if was.tempo_changes != is.tempo_changes {
        let one = |t: &Tempo| {
            let how = if t.smooth { "gets to" } else { "is" };
            format!("{how} {} at beat {}", num(t.bpm), num(t.beat))
        };
        let changes: Vec<_> = tempos(is).iter().skip(1).map(one).collect();
        all.push(match changes.is_empty() {
            true => "The tempo is the same all through now".into(),
            false => format!("Along the song, the tempo {}", changes.join(", ")),
        });
    }
    if was.beats_per_bar != is.beats_per_bar || was.meters != is.meters {
        let all_of = |s: &Set| {
            let one = |m: &Meter| match m.bar {
                1 => format!("{}/{}", m.num, m.den),
                bar => format!("{}/{} from bar {bar}", m.num, m.den),
            };
            meters(s).iter().map(one).collect::<Vec<_>>().join(", ")
        };
        all.push(format!("The time signature is {}, from {}", all_of(is), all_of(was)));
    }
    if was.swing != is.swing {
        all.push(format!("The swing is {}, from {}", num(is.swing as f64), num(was.swing as f64)));
    }
    if was.tuning != is.tuning {
        all.push(match &is.tuning {
            Some(t) => format!("It's tuned to {}, built up from {}", t.name, root(t)),
            None => "It's tuned to twelve equal steps, as usual".into(),
        });
    }
    all
}

// ---- written as Wish ---------------------------------------------------------------------------

/// All of it, leaving out what's as it is in a new song, but for the tempo.
pub(super) fn written(set: &Set) -> String {
    let mut out = String::new();
    for t in tempos(set) {
        out += &match (t.beat, t.smooth) {
            (0.0, _) => format!("seq.tempo({})\n", num(t.bpm)),
            (beat, false) => format!("seq.tempo({}, {})\n", num(t.bpm), num(beat)),
            (beat, true) => format!("seq.tempo({}, {}, {{smooth = true}})\n", num(t.bpm), num(beat)),
        };
    }
    for m in meters(set) {
        out += &match (m.bar, m.num, m.den) {
            (1, 4, 4) => continue,
            (1, num, den) => format!("host.time_signature(\"{num}/{den}\")\n"),
            (bar, num, den) => format!("host.time_signature(\"{num}/{den}\", {bar})\n"),
        };
    }
    if set.swing != 0.0 {
        out += &format!("seq.swing({})\n", set.swing);
    }
    if let Some(t) = &set.tuning {
        let ours = Tuning::built_in(&t.name).is_some_and(|b| b.cents == t.cents);
        let cents = || t.cents.iter().map(f64::to_string).collect::<Vec<_>>().join(", ");
        let what = if ours { quoted(&t.name) } else { format!("{{name = {}, {}}}", quoted(&t.name), cents()) };
        out += &format!("host.tuning({what}, \"{}\")\n", root(t));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{bake, describe};
    use super::*;

    fn run(s: &mut Set, src: &str) {
        let log = bake(s, src, 0.0, 0.0).unwrap_or_else(|t| panic!("{t}\n{src}"));
        assert!(log.is_empty(), "{log:?}\n{src}");
    }

    const ALL: &str = r#"
        seq.tempo(96) seq.tempo(96, 8) seq.tempo(140.5, 16, {smooth = true}) seq.tempo(70, 24)
        host.time_signature("6/8", 3)
        seq.swing(0.35)
        host.tuning({name = 'My "own"', "9/8", 386.3, "3/2", 1200}, "f#")"#;

    #[test]
    fn its_all_put_in() {
        let mut s = Set::demo();
        run(&mut s, ALL);
        let at = |b| crate::time::tempo_at(&s, b);
        assert_eq!((at(0.0), at(8.0), at(16.0), at(30.0)), (96.0, 96.0, 140.5, 70.0));
        assert!(at(12.0) > 100.0 && at(12.0) < 135.0);
        let t = s.tuning.as_ref().unwrap();
        assert!((t.cents[0] - 203.91).abs() < 1e-2 && t.root == 6 && (s.swing - 0.35).abs() < 1e-6);
        run(&mut s, "host.remove_tempo(16) host.tuning('equal')");
        assert!(s.tempo_changes.len() == 2 && s.tuning.is_none());
        assert!(super::apply(&mut s, &Call::RemoveTempo(16.0)).is_err());
    }

    /// What the Code view writes makes the same song again, whoever's tuning it is.
    #[test]
    fn its_written_as_it_is() {
        let mut s = Set::demo();
        run(&mut s, ALL);
        let ours = BUILT_IN.iter().filter_map(|t| Tuning::built_in(t.0)).map(|t| Tuning { root: 7, ..t });
        for tuning in std::iter::once(s.tuning.clone()).chain(ours.map(Some)) {
            s.tuning = tuning;
            let src: String = describe(&s).into_iter().map(|(_, b)| b + "\n").collect();
            assert!(!src.contains("This isn't all"), "{src}");
            let mut back = Set::default();
            run(&mut back, &src);
            assert_eq!(info(&back), info(&s), "{src}");
        }
    }

    /// Every name that's suggested is one.
    #[test]
    fn they_go_by_short_names() {
        for (name, full) in [
            ("just", "Just: chords ring pure"),
            ("Werckmeister", "Werckmeister: Bach's day"),
            ("five equal steps", "Five equal steps, near a slendro"),
            ("quarter tones", "Quarter tones: 24 steps"),
            ("pythagorean", "Pythagorean: pure fifths"),
            ("meantone", "Meantone: old organs"),
        ] {
            let mut s = Set::default();
            run(&mut s, &format!("host.tuning('{name}')"));
            assert_eq!(s.tuning, Tuning::built_in(full), "{name}");
        }
    }
}
