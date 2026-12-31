// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! From the grid to the timeline and back: what was played, laid down, and the song's clips as scenes.

use super::*;

impl App {
    /// Put the song into the grid: a row for each of its parts, or if they've no names, for each
    /// place where some clips start.
    pub(in crate::ui) fn grid_from_song(&mut self) {
        let tracks: Vec<u64> = columns(&self.set).iter().map(|t| t.id).collect();
        let mut starts: Vec<f64> = columns(&self.set).iter().flat_map(|t| t.clips.iter().map(|c| c.start)).collect();
        starts.sort_by(f64::total_cmp);
        starts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        let Some(begins) = starts.first().copied() else {
            self.status = "There's nothing on the timeline yet. Press a square to add a clip".into();
            return;
        };
        let mut parts = edit::parts(&self.set);
        if let Some(named) = parts.first().map(|p| p.0).filter(|n| begins < n - 1e-6) {
            // What comes before the first name.
            parts.insert(0, (0.0, named, String::new()));
        }
        // Each row's name, and what's in it.
        let mut rows: Vec<(String, Vec<(u64, Clip)>)> = vec![];
        // A recording can't have quiet put before it, as notes can.
        let mut early = None;
        for (from, to, name) in &parts {
            let all: Vec<_> = tracks.iter().map(|t| (*t, edit::as_loops(&self.set, *t, *from, *to))).collect();
            let late = |c: &Clip| c.audio.is_some() && c.start > from + 0.01;
            early = early.or(all.iter().find(|(_, c)| c.first().is_some_and(late)).map(|(t, _)| *t));
            // A row more for each recording there wasn't room for, with all the rest playing on.
            for n in 0..all.iter().map(|(_, c)| c.len()).max().unwrap_or(0) {
                let row = all.iter().filter_map(|(t, c)| c.get(n).or(c.last()).map(|c| (*t, c.clone()))).collect();
                let name = if n == 0 || name.is_empty() { name.clone() } else { format!("{name} {}", n + 1) };
                rows.push((name, row));
            }
        }
        let by_part = !parts.is_empty();
        if !by_part {
            for at in &starts {
                let here = |c: &&Clip| (c.start - at).abs() < 1e-6;
                let of = |t: &&Track| t.clips.iter().find(here).map(|c| (t.id, c.clone()));
                rows.push((String::new(), columns(&self.set).iter().filter_map(of).collect()));
            }
        }
        rows.truncate(32);
        let first = self
            .set
            .scenes
            .iter()
            .rposition(|x| self.set.tracks.iter().any(|t| t.slots.iter().any(|s| s.scene == x.id)));
        let first = first.map_or(0, |i| i + 1);
        self.edit(|s| {
            for (i, (name, row)) in rows.into_iter().enumerate() {
                let sc = scene(s, first + i);
                if !name.is_empty() {
                    s.scenes[first + i].name = name;
                }
                for (t, c) in row {
                    let id = s.new_id();
                    s.put_in_slot(t, sc, Clip { id, ..round(c) });
                }
            }
        });
        self.status = if let Some(t) = early.and_then(|t| self.set.track(t)) {
            format!(
                "Each part of your song is a row. {} starts with its row, not partway in as it does in the song",
                t.name
            )
        } else if by_part {
            "Each part of your song is a row. Press the arrow by its name to play it".into()
        } else {
            "Your song's clips are here now. Press one to start it".into()
        };
    }

    /// A clip from the grid onto the timeline: at the playhead's bar, or after what's there.
    pub(in crate::ui) fn grid_to_song(&mut self, clip: u64) {
        let Some((t, c)) = self.set.clip(clip) else { return };
        let (track, c) = (t.id, c.clone());
        let mut at = time::bar_of(&self.set, self.playhead.max(0.0)).1;
        let mut id = 0;
        self.edit(|s| {
            id = s.new_id();
            if let Some(t) = s.track_mut(track) {
                if t.clips.iter().any(|x| x.start < at + c.length - 1e-6 && x.start + x.length > at + 1e-6) {
                    at = t.clips.iter().map(|x| x.start + x.length).fold(at, f64::max);
                }
                t.clips.push(Clip { id, start: at, ..c });
            }
        });
        let _ = self.update(Message::SetView(View::Arrange));
        self.selected = vec![id];
        self.status = "It's on the timeline too. Drag its right edge to go on for longer".into();
    }

    /// Lay what the grid played while recording onto the timeline.
    pub fn lay_down(&mut self, end: f64) {
        let turned = std::mem::take(&mut self.launcher.turned);
        let tracks: Vec<u64> = columns(&self.set).iter().map(|t| t.id).collect();
        if !turned.iter().any(|t| tracks.contains(&t.track)) {
            return;
        }
        let began = turned.iter().map(|t| t.beat).fold(f64::INFINITY, f64::min);
        let over = |c: &Clip| c.start < end - 1e-6 && c.start + c.length > began + 1e-6;
        let was_there = columns(&self.set)
            .iter()
            .any(|t| turned.iter().any(|x| x.track == t.id && x.on != On::Song) && t.clips.iter().any(over));
        let rows = self.rows_played(&turned);
        self.edit(|s| {
            // Whole rows are parts of the song, by their names, in place of the parts there were.
            if !rows.is_empty() {
                let after = edit::parts(s).into_iter().find(|p| p.0 < end - 1e-6 && p.1 > end + 1e-6).map(|p| p.2);
                let goes_on = !s.markers.iter().any(|m| (m.beat - end).abs() < 1e-6);
                s.markers.retain(|m| m.beat < began - 1e-6 || m.beat >= end - 1e-6);
                s.markers.extend(rows.into_iter().map(|(beat, name)| Marker { beat, name }));
                if let Some(name) = after.filter(|_| goes_on) {
                    s.markers.push(Marker { beat: end, name });
                }
                s.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            }
            for track in tracks {
                let mine: Vec<&Turned> = turned.iter().filter(|t| t.track == track).collect();
                for (i, t) in mine.iter().enumerate() {
                    let to = mine.get(i + 1).map_or(end, |n| n.beat);
                    if to - t.beat < 1.0 / 64.0 || t.on == On::Song {
                        continue;
                    }
                    edit::clear(s, track, t.beat, to);
                    let On::Clip { clip, .. } = t.on else { continue };
                    let Some(c) = s.slot(clip).map(|(_, x)| x.clip.clone()) else { continue };
                    let id = s.new_id();
                    let mut c = Clip { id, start: t.beat - t.into, length: t.into + to - t.beat, ..c };
                    if c.looped.is_none() {
                        c.length = c.length.min(s.clip(clip).map_or(c.length, |(_, c)| c.length));
                    }
                    if let Some(x) = s.track_mut(track) {
                        x.clips.push(c);
                    }
                    if t.into > 1e-6 {
                        edit::trim(s, id, t.beat, to - t.beat);
                    }
                }
            }
        });
        // There to be looked at in Arrange, and heard with Play.
        self.launcher.began = Some(began);
        self.status = if was_there {
            format!(
                "What you played is in Arrange now, in place of what was there. Undo ({}) puts that back",
                tips::keys("Cmd+Z")
            )
        } else {
            "What you played is a song now. It's in Arrange".into()
        };
    }

    /// When whole rows of the grid began, of all that was played, and what they're called.
    fn rows_played(&self, turned: &[Turned]) -> Vec<(f64, String)> {
        let tracks: Vec<u64> = columns(&self.set).iter().map(|t| t.id).collect();
        let mut times: Vec<f64> = turned.iter().map(|t| t.beat).collect();
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        let mut rows: Vec<(f64, String)> = vec![];
        for at in times {
            let on = |track: u64| turned.iter().rfind(|t| t.track == track && t.beat < at + 0.01).map(|t| t.on);
            let row = self.set.scenes.iter().find(|x| {
                let mut any = false;
                tracks.iter().all(|t| {
                    let slot = self.set.track(*t).and_then(|t| t.slots.iter().find(|s| s.scene == x.id));
                    any |= slot.is_some();
                    match (slot, on(*t)) {
                        (Some(s), Some(On::Clip { clip, .. })) => s.clip.id == clip,
                        (None, Some(On::Nothing)) => true,
                        // Nothing on it anywhere, so it makes no difference.
                        (None, None | Some(On::Song)) => self.set.track(*t).is_some_and(|t| t.clips.is_empty()),
                        _ => false,
                    }
                }) && any
            });
            if let Some(x) = row
                && rows.last().is_none_or(|(_, n)| *n != x.name)
            {
                rows.push((at, x.name.clone()));
            }
        }
        rows
    }
}
