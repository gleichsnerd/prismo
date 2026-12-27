// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The open clip's notes, and the drum squares.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn notes_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::HitPlays(key, start, of4) => {
                let Some(c) = self.open else { return Task::none() };
                self.edit(|s| {
                    let notes = s.clip_mut(c).map(|c| c.notes.iter_mut()).into_iter().flatten();
                    for n in notes.filter(|n| n.key == key && (n.start - start).abs() < 1e-6) {
                        n.chance = of4 as f32 / 4.0;
                    }
                });
                self.status = match of4 {
                    4 => "That one plays every time".into(),
                    2 => "That one plays about half the time, by chance".into(),
                    1 => "That one plays about 1 time in 4, by chance".into(),
                    n => format!("That one plays about {n} times in 4, by chance"),
                };
            }
            Message::Strum => self.notes_made(|n, _| edit::strum(n, 0.05)),
            Message::Arpeggio => self.notes_made(edit::arpeggio),
            Message::Chop(step) => self.notes_made(|n, _| edit::chop(n, step)),
            Message::Ornament => {
                let scale = self.key_now().map(|(r, i)| (r, &roll::SCALES[i].1));
                self.notes_made(|n, _| edit::ornament(n, scale));
            }
            Message::Idea(what) => {
                let Some((_, c)) = self.open_clip() else { return Task::none() };
                let (id, long) = (c.id, c.extent());
                // the song's key if it has one, and A minor if it hasn't
                let (root, kind) = self.scale.or(self.song_key()).unwrap_or((9, 1));
                self.ideas += 1;
                let notes = edit::idea(what, long, root, &roll::SCALES[kind].1, self.ideas);
                if what != edit::Idea::Beat && self.song_key().is_none() {
                    self.scale = Some((root, kind));
                }
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        c.notes = notes;
                    }
                });
                self.notes.clear();
                // where they can be seen
                let keys = self.notes_shown();
                if !keys.is_empty() {
                    self.top = roll::best_top(&keys, self.roll_rows());
                }
                self.status = "Not this one? Ask again, or Undo to have back what was there".into();
            }
            Message::GridHit(h) => self.hit = h,
            Message::GridPaint { key, from, to, step, on } => {
                if self.drums_hit.0 != self.open {
                    self.drums_hit = (self.open, vec![]);
                }
                self.drums_hit.1.push(key);
                let Some(c) = self.open else { return Task::none() };
                let n = ((to - from) / step).round().max(0.0) as usize;
                let is = |n: &Note, at: f64| n.key == key && (n.start - at).abs() < step * 0.5;
                let Some((_, cl)) = self.set.clip(c) else { return Task::none() };
                let there = |at: f64| cl.notes.iter().any(|n| is(n, at));
                let todo: Vec<f64> = (0..=n).map(|i| from + i as f64 * step).filter(|at| there(*at) != on).collect();
                if todo.is_empty() {
                    return Task::none();
                }
                self.gesture(|s| {
                    let Some(cl) = s.clip_mut(c) else { return };
                    for at in todo {
                        if on {
                            cl.notes.push(Note { key, start: at, length: step, velocity: 0.75, ..Default::default() });
                        } else {
                            cl.notes.retain(|n| !is(n, at));
                        }
                    }
                });
                if on {
                    self.send_note(key, true);
                }
            }
            Message::GridAccent(key, start) | Message::GridFlam(key, start) | Message::GridChance(key, start) => {
                let Some(c) = self.open else { return Task::none() };
                let what = message.clone();
                let step = self.grid;
                self.edit(|s| {
                    let Some(cl) = s.clip_mut(c) else { return };
                    let i = match cl.notes.iter().position(|n| n.key == key && (n.start - start).abs() < step * 0.5) {
                        Some(i) => i,
                        None => {
                            cl.notes.push(Note { key, start, length: step, velocity: 0.75, ..Default::default() });
                            cl.notes.len() - 1
                        }
                    };
                    let n = &mut cl.notes[i];
                    match what {
                        Message::GridAccent(..) => n.velocity = if n.velocity > 0.95 { 0.75 } else { 1.0 },
                        Message::GridFlam(..) => n.flam = !n.flam,
                        _ => n.chance = if n.chance <= 0.26 { 1.0 } else { n.chance - 0.25 },
                    }
                });
                let hit = self
                    .set
                    .clip(c)
                    .and_then(|(_, cl)| cl.notes.iter().find(|n| n.key == key && (n.start - start).abs() < step * 0.5));
                if let Some(n) = hit {
                    let words = match message {
                        Message::GridAccent(..) if n.velocity > 0.95 => "That one's loud".into(),
                        Message::GridAccent(..) => "That one's as loud as the rest".into(),
                        Message::GridFlam(..) if n.flam => "That one's a quick double hit".into(),
                        Message::GridFlam(..) => "That one's a single hit".into(),
                        _ if n.chance > 0.99 => "That one plays every time".into(),
                        _ => format!("That one plays about {} times in 4", (n.chance * 4.0).round())
                            .replace("1 times", "1 time"),
                    };
                    self.status = words;
                }
            }
            Message::SelectNotes(n) => self.notes = n,
            Message::ToggleNote(i) => {
                if let Some(k) = self.notes.iter().position(|x| *x == i) {
                    self.notes.remove(k);
                } else {
                    self.notes.push(i);
                }
            }
            Message::SelectAllNotes => {
                if let Some((_, c)) = self.open_clip() {
                    self.notes = (0..c.notes.len()).collect();
                }
            }
            Message::AddNote { key, start, length } => {
                let Some(id) = self.open else { return Task::none() };
                self.send_note(key, false);
                let mut index = None;
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        c.notes.push(Note { key, start, length, velocity: 0.8, ..Default::default() });
                        index = Some(c.notes.len() - 1);
                    }
                });
                self.notes = index.into_iter().collect();
            }
            Message::MoveNotes { keys, beats, copy } => {
                let Some(id) = self.open else { return Task::none() };
                let sel = self.notes.clone();
                let mut new = vec![];
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        let len = c.extent();
                        for &i in &sel {
                            let Some(n) = c.notes.get(i).cloned() else { continue };
                            let moved = Note {
                                key: (n.key as i32 + keys).clamp(0, 127) as u8,
                                start: (n.start + beats).clamp(0.0, (len - 0.01).max(0.0)),
                                ..n
                            };
                            if copy {
                                c.notes.push(moved);
                                new.push(c.notes.len() - 1);
                            } else {
                                c.notes[i] = moved;
                            }
                        }
                    }
                });
                if copy {
                    self.notes = new;
                }
                let hides = self.open_clip().is_some_and(|(_, c)| {
                    self.notes
                        .iter()
                        .filter_map(|i| Some((*i, c.notes.get(*i)?)))
                        .any(|(i, m)| c.notes.iter().enumerate().any(|(k, n)| k != i && same_place(n, m.key, m.start)))
                });
                if hides {
                    self.status =
                        format!("It's right on top of another note. Undo ({}) puts it back", tips::keys("Cmd+Z"));
                }
            }
            Message::ResizeNotes { index, length } => {
                let Some(id) = self.open else { return Task::none() };
                let sel = if self.notes.contains(&index) { self.notes.clone() } else { vec![index] };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        let d = length - c.notes.get(index).map(|n| n.length).unwrap_or(length);
                        for i in sel {
                            if let Some(n) = c.notes.get_mut(i) {
                                n.length = (n.length + d).max(1.0 / 128.0);
                            }
                        }
                    }
                });
            }
            Message::DeleteNote(index) => {
                let Some(id) = self.open else { return Task::none() };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id)
                        && index < c.notes.len()
                    {
                        c.notes.remove(index);
                    }
                });
                self.notes.clear();
            }
            Message::SetVelocity { index, value } => {
                let Some(id) = self.open else { return Task::none() };
                let sel = if self.notes.contains(&index) { self.notes.clone() } else { vec![index] };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        let d = value - c.notes.get(index).map(|n| n.velocity).unwrap_or(value);
                        for i in sel {
                            if let Some(n) = c.notes.get_mut(i) {
                                n.velocity = if i == index { value } else { (n.velocity + d).clamp(0.0, 1.0) };
                            }
                        }
                    }
                });
            }
            Message::Audition { key, on } => {
                self.send_note(key, on);
                if on && let Some(step) = self.step {
                    // step input: a note at the cursor, the cursor on a step
                    let g = self.grid.max(1.0 / 16.0);
                    let id = self.open;
                    self.edit(|s| {
                        if let Some(c) = id.and_then(|i| s.clip_mut(i))
                            && step < c.extent()
                        {
                            c.notes.push(Note { key, start: step, length: g, velocity: 0.8, ..Default::default() });
                        }
                    });
                    self.step = Some(step + g);
                }
            }
            Message::RollScroll(rows) => self.top = (self.top as i32 + rows).clamp(12, 127) as u8,
            Message::Under(u) => self.under = u,
            Message::Carry(target) => {
                let Some((t, c)) = self.open_clip() else { return Task::none() };
                let (id, i) = (c.id, c.carries.len());
                let (lo, hi, def) = timeline::range(&self.set, t.id, &target);
                let now = self.static_value(t.id, &target).unwrap_or(def);
                let rest = if hi > lo { ((now - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.0 };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        // (ones nobody drew are only in the way)
                        c.carries.retain(|x| !x.points.is_empty());
                        c.carries.push(crate::model::Carried { target, rest, points: vec![] });
                    }
                });
                let n = self.open_clip().map_or(i, |(_, c)| c.carries.len() - 1);
                self.under = roll::Under::Carried(n);
            }
            Message::DrawUnder(line) => {
                let Some(id) = self.open else { return Task::none() };
                let under = self.open_clip().map(|(_, c)| self.under_now(c)).unwrap_or_default();
                let sel = self.notes.clone();
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        edit::draw_under(c, under, &line, &sel);
                    }
                });
            }
            Message::WipeUnder { from, to } => {
                let Some(id) = self.open else { return Task::none() };
                let under = self.open_clip().map(|(_, c)| self.under_now(c)).unwrap_or_default();
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        edit::wipe_under(c, under, from, to);
                    }
                });
            }
            Message::Grid(g) => self.grid = g,
            Message::Quantize => {
                let all = |app: &App| app.open_clip().map(|(_, c)| c.notes.clone()).unwrap_or_default();
                let was = all(self);
                self.notes_op(|n, app| edit::quantize(n, app.0, 1.0, false));
                let now = all(self);
                let moved = now.iter().filter(|n| !was.contains(n)).count();
                self.status = match moved {
                    _ if was.is_empty() => "Open a clip with notes in it first".into(),
                    0 => "Those notes are on the grid already".into(),
                    1 => format!("Moved a note onto the grid. Undo ({}) puts it back", tips::keys("Cmd+Z")),
                    n => format!("Moved {n} notes onto the grid. Undo ({}) puts them back", tips::keys("Cmd+Z")),
                };
            }
            Message::Legato | Message::FitScale | Message::Humanize if !self.has_notes() => {
                self.status = "Open a clip with notes in it first".into();
            }
            Message::HowHard => {
                if !self.has_notes() {
                    self.status = "Open a clip with notes in it first".into();
                    return Task::none();
                }
                (self.tab, self.panel, self.under) = (Tab::Editor, true, roll::Under::Velocity);
                self.status = if self.on_drum_grid() {
                    "Pick “A loud one” below, then click a hit. Again, and it's as it was".into()
                } else {
                    "Each line at the bottom is how hard a note's played. Drag one up for louder, down for softer"
                        .into()
                };
            }
            Message::Legato => {
                let len = self.open_clip().map(|(_, c)| c.extent()).unwrap_or(4.0);
                self.notes_op(|n, _| edit::legato(n, len));
                self.status =
                    self.notes_said("lasts till the next now, with no gaps", "last till the next now, with no gaps");
            }
            Message::Transpose(_) if self.open_clip().is_none_or(|(_, c)| c.notes.is_empty()) => {
                self.status = "Open a clip with notes in it first".into();
            }
            Message::Transpose(k) => {
                let whole = self.notes.is_empty();
                let seen = self.notes_seen();
                self.notes_op(|n, _| {
                    for x in n {
                        x.key = (x.key as i32 + k).clamp(0, 127) as u8;
                    }
                });
                self.follow_notes(seen);
                if whole && self.open_clip().is_some_and(|(_, c)| !c.notes.is_empty()) {
                    let far = match k.abs() {
                        12 => "an octave".into(),
                        1 => "a semitone".into(),
                        n => format!("{n} semitones"),
                    };
                    let way = if k > 0 { "up" } else { "down" };
                    self.status = format!(
                        "Every note in the clip went {way} {far}. Undo ({}) puts them back",
                        tips::keys("Cmd+Z")
                    );
                }
            }
            Message::FitScale => {
                if let Some((root, i)) = self.key_now() {
                    let mask = roll::SCALES[i].1;
                    let was = self.set.clone();
                    self.notes_op(|n, _| edit::fit_scale(n, root, &mask));
                    let key = format!("{} {}", roll::NAMES[root as usize], roll::SCALES[i].0.to_lowercase());
                    self.status = if self.set == was {
                        format!("They're all in {key} already")
                    } else {
                        format!("What wasn't in {key} is now. Undo ({}) puts it back", tips::keys("Cmd+Z"))
                    };
                } else {
                    self.status = "Choose a key first: where it says Any notes, above them".into();
                }
            }
            Message::Humanize => {
                self.notes_op(|n, _| edit::humanize(n, 0.02, 0.08));
                self.status = self.notes_said(
                    "is a touch looser now, as if played by hand",
                    "are a touch looser now, as if played by hand",
                );
            }
            Message::Chord(name) => {
                let Some(iv) = roll::CHORDS.iter().find(|(n, _)| *n == name).map(|(_, i)| *i) else {
                    return Task::none();
                };
                self.notes_made(|n, _| edit::chordify(n, iv));
            }
            Message::OtherChords => {
                if self.chord_in_hand().is_none() {
                    self.status = "Click a note of the chord in its clip first, then ask for this again".into();
                    return Task::none();
                }
                let of = guide::MenuOf::Notes(Some(guide::Tool::Swap));
                self.menu = Some(guide::Menu { at: pointer(), of });
            }
            Message::SwapChord(root, minor) => {
                let Some((of, _)) = self.chord_in_hand() else { return Task::none() };
                let Some((t, c)) = self.open_clip() else { return Task::none() };
                let (track, clip) = (t.id, c.id);
                let keys: Vec<u8> = of.iter().map(|i| c.notes[*i].key).collect();
                // (each is tried in place of what was there first, so they don't wander off)
                let first = self.swapped.take().filter(|s| s.1 == keys).map_or(keys, |s| s.0);
                let to = crate::chords::instead(&first, root, minor);
                self.swapped = Some((first, to.clone()));
                let seen = self.notes_seen();
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(clip) {
                        of.iter().zip(&to).for_each(|(i, k)| c.notes[*i].key = *k);
                    }
                });
                self.notes = of;
                self.follow_notes(seen);
                self.sound_chord(track, &to);
                self.status = format!("It's {} now", chord_name(root, minor));
            }
            Message::ScaleRoot(r) => {
                if let Some(i) =
                    ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"].iter().position(|n| *n == r)
                {
                    self.scale = Some((i as u8, self.scale.map(|s| s.1).unwrap_or(0)));
                }
            }
            Message::ScaleKind(k) => {
                // (one like the song's starts on the note the song's does)
                let song = self.song_key();
                let kind = roll::SCALES.iter().position(|(n, _)| *n == k);
                self.scale = kind.map(|i| {
                    let relative = song.map(|(root, own)| match (own, i) {
                        (0, 1) => (root + 9) % 12,
                        (1, 0) => (root + 3) % 12,
                        _ => root,
                    });
                    (self.scale.map(|s| s.0).or(relative).unwrap_or(0), i)
                });
                self.any_notes = k == "Any notes";
            }
            Message::StepInput => {
                if self.step.is_none() && self.open_clip().is_none() {
                    self.status = "Open a clip first: that's where the notes go".into();
                    return Task::none();
                }
                self.step = if self.step.is_some() { None } else { Some(0.0) };
                self.status = if self.step.is_some() {
                    "Play a key and its note goes in, then the line moves on for the next. The same again stops".into()
                } else {
                    "Keys only play again now".into()
                };
            }
            other => elsewhere(&other),
        }
        Task::none()
    }
}
