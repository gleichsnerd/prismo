// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Lines of automation: drawn, cut, thinned and recorded.

use std::sync::Arc;

use crate::model::{Clip, Moved, Note, Point, Set, Touch, along};
use crate::ui::roll::Under;

/// The controllers that were moved while recording, each with its points over the song's beats.
pub fn recorded_moves(events: &[crate::audio::RecNote]) -> Vec<Moved> {
    let mut out: Vec<Moved> = vec![];
    for e in events {
        let crate::audio::Played::Moved(ctl) = e.what else { continue };
        let p = Point { beat: e.beat, value: e.velocity, bend: 0.0 };
        match out.iter_mut().find(|m| m.ctl == ctl) {
            Some(m) => m.points.push(p),
            None => out.push(Moved { ctl, points: vec![p] }),
        }
    }
    for m in &mut out {
        thin(&mut m.points, 0.008);
    }
    out
}

/// Drop points a straight line through their neighbours says as well, to within `by`. Where
/// nothing moved for a while, both ends of the while are kept.
pub fn thin(p: &mut Vec<Point>, by: f32) {
    let mut out: Vec<Point> = Vec::with_capacity(p.len());
    let mut from = 0;
    let mut i = 0;
    while i < p.len() {
        if i == 0 {
            out.push(p[0]);
            i += 1;
            continue;
        }
        // As far as one line from the last point kept does for everything between.
        let mut far = i;
        while far + 1 < p.len() && far + 1 - from < 256 {
            let (a, b) = (p[from], p[far + 1]);
            let on = |x: &Point| {
                let t = if b.beat > a.beat { ((x.beat - a.beat) / (b.beat - a.beat)) as f32 } else { 1.0 };
                (a.value + (b.value - a.value) * t - x.value).abs() <= by
            };
            if !p[from + 1..=far].iter().all(on) {
                break;
            }
            far += 1;
        }
        out.push(p[far]);
        from = far;
        i = far + 1;
    }
    *p = out;
}

/// Put a point on a line where it's going by, so that it goes just as it did.
pub fn cut_line(p: &mut Vec<Point>, at: f64) {
    let i = p.partition_point(|x| x.beat < at - 1e-9);
    if i == 0 || i >= p.len() || (p[i].beat - at).abs() < 1e-9 {
        return;
    }
    let Some(value) = along(p, at) else { return };
    let (a, b) = (p[i - 1], p[i]);
    // A part of a bend is as much of one.
    let part = ((at - a.beat) / (b.beat - a.beat)) as f32;
    p[i - 1].bend = a.bend * part;
    p.insert(i, Point { beat: at, value, bend: a.bend * (1.0 - part) });
}

/// The part of a line from `from` to `to`, its beats counted from `from`.
pub fn piece(p: &[Point], from: f64, to: f64) -> Vec<Point> {
    let mut all = p.to_vec();
    cut_line(&mut all, from);
    cut_line(&mut all, to);
    let p = &all;
    let mut out: Vec<Point> =
        p.iter().filter(|x| x.beat >= from && x.beat < to).map(|x| Point { beat: x.beat - from, ..*x }).collect();
    if out.first().is_none_or(|x| x.beat > 1e-9)
        && let Some(value) = along(p, from)
    {
        out.insert(0, Point { beat: 0.0, value, bend: 0.0 });
    }
    // On its way somewhere: it gets as far as it had.
    if p.last().is_some_and(|x| x.beat >= to)
        && let Some(value) = along(p, to)
    {
        out.push(Point { beat: to - from, value, bend: 0.0 });
    }
    out
}

/// Put points into a line, in place of what it had over the stretch they cover.
pub fn redraw(line: &mut Vec<Point>, new: &[Point]) {
    let (Some(a), Some(b)) = (new.first(), new.last()) else { return };
    line.retain(|x| x.beat < a.beat || x.beat > b.beat);
    line.extend_from_slice(new);
    line.sort_by(|a, b| a.beat.total_cmp(&b.beat));
}

/// Draw into a line: what's before and after stays as it was, right up to the new part's ends.
fn draw_into(l: &mut Vec<Point>, line: &[Point], rest: f32, extent: f64) {
    let (Some(a), Some(b)) = (line.first(), line.last()) else { return };
    let (v0, v1) = (along(l, a.beat).unwrap_or(rest), along(l, b.beat).unwrap_or(rest));
    let mut new = line.to_vec();
    if a.beat > 0.02 {
        new.insert(0, Point { beat: a.beat - 0.01, value: v0, bend: 0.0 });
    }
    if b.beat + 0.02 < extent {
        new.push(Point { beat: b.beat + 0.01, value: v1, bend: 0.0 });
    } else {
        l.retain(|x| x.beat < b.beat);
    }
    redraw(l, &new);
    thin(l, 0.004);
}

/// A line drawn under a clip's notes: into the clip's controller, or the notes it goes across
/// (the chosen ones only, if it crosses any of those).
pub fn draw_under(c: &mut Clip, under: Under, line: &[Point], chosen: &[usize]) {
    let (Some(a), Some(b)) = (line.first(), line.last()) else { return };
    match under {
        Under::Velocity => {}
        Under::Moved(ctl) => {
            let i = c.moved.iter().position(|x| x.ctl == ctl).unwrap_or_else(|| {
                c.moved.push(Moved { ctl, points: vec![Point { beat: 0.0, value: ctl.rest(), bend: 0.0 }] });
                c.moved.len() - 1
            });
            let extent = c.extent();
            draw_into(&mut c.moved[i].points, line, ctl.rest(), extent);
        }
        Under::Carried(i) => {
            let extent = c.extent();
            if let Some(x) = c.carries.get_mut(i) {
                if x.points.is_empty() {
                    x.points.push(Point { beat: 0.0, value: x.rest, bend: 0.0 });
                }
                draw_into(&mut x.points, line, x.rest, extent);
            }
        }
        Under::Touch(what) => {
            let across = |n: &Note| n.start < b.beat + 1e-6 && n.start + n.length > a.beat;
            let some = chosen.iter().any(|i| c.notes.get(*i).is_some_and(across));
            for (i, n) in c.notes.iter_mut().enumerate() {
                if !across(n) || (some && !chosen.contains(&i)) {
                    continue;
                }
                let new: Vec<Point> = line
                    .iter()
                    .filter(|p| p.beat >= n.start && p.beat <= n.start + n.length)
                    .map(|p| Point { beat: p.beat - n.start, ..*p })
                    .collect();
                let mut t = n.touch.as_deref().cloned().unwrap_or_default();
                redraw(t.of_mut(what), &new);
                thin(t.of_mut(what), 0.004);
                n.touch = Some(Arc::new(t));
            }
        }
    }
}

/// Put a stretch of that back to rest.
pub fn wipe_under(c: &mut Clip, under: Under, from: f64, to: f64) {
    match under {
        Under::Velocity => {}
        Under::Moved(ctl) => {
            let rest = |beat| Point { beat, value: ctl.rest(), bend: 0.0 };
            let to = to.min(c.extent());
            if !c.moved.iter().any(|m| m.ctl == ctl) || to <= from {
                return;
            }
            draw_under(c, under, &[rest(from), rest(to)], &[]);
            c.moved.retain(|m| m.points.iter().any(|p| (p.value - m.ctl.rest()).abs() > 1e-3));
        }
        Under::Carried(i) => {
            let to = to.min(c.extent());
            let Some(rest) = c.carries.get(i).map(|x| x.rest).filter(|_| to > from) else { return };
            let p = |beat| Point { beat, value: rest, bend: 0.0 };
            draw_under(c, under, &[p(from), p(to)], &[]);
            // All of it at rest is nothing: the control's free again.
            let x = &mut c.carries[i];
            if x.points.iter().all(|p| (p.value - rest).abs() < 1e-3) {
                x.points.clear();
            }
        }
        Under::Touch(what) => {
            for n in c.notes.iter_mut().filter(|n| n.start < to && n.start + n.length > from) {
                let Some(t) = &n.touch else { continue };
                let mut t = (**t).clone();
                t.of_mut(what).clear();
                n.touch = (t != Touch::default()).then(|| Arc::new(t));
            }
        }
    }
}

/// Lay recorded controllers into the clips they were moved over.
pub fn add_moves(set: &mut Set, track: u64, moves: &[Moved]) {
    let Some(t) = set.track_mut(track) else { return };
    for c in t.clips.iter_mut().filter(|c| c.audio.is_none()) {
        for m in moves {
            let mut new: Vec<Point> = vec![];
            for p in m.points.iter().filter(|p| p.beat >= c.start && p.beat < c.start + c.length) {
                let p = Point { beat: c.content_at(p.beat - c.start), ..*p };
                // Going round again: what was done last is what stays.
                new.retain(|x| x.beat < p.beat);
                new.push(p);
            }
            if new.is_empty() {
                continue;
            }
            let i = c.moved.iter().position(|x| x.ctl == m.ctl).unwrap_or_else(|| {
                // It rests until it's first moved.
                let rest = Point { beat: 0.0, value: m.ctl.rest(), bend: 0.0 };
                let before = Point { beat: (new[0].beat - 0.01).max(0.0), value: m.ctl.rest(), bend: 0.0 };
                c.moved.push(Moved { ctl: m.ctl, points: vec![rest, before] });
                c.moved.len() - 1
            });
            redraw(&mut c.moved[i].points, &new);
        }
    }
}
