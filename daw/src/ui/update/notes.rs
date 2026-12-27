// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The open clip's notes, and the drum squares.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn notes_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::HitPlays(key, start, of4) => self.set_hit_chance(key, start, of4),
            Message::Strum => self.notes_made(|n, _| edit::strum(n, 0.05)),
            Message::Arpeggio => self.notes_made(edit::arpeggio),
            Message::Chop(step) => self.notes_made(|n, _| edit::chop(n, step)),
            Message::Ornament => {
                let scale = self.key_now().map(|(r, i)| (r, &roll::SCALES[i].1));
                self.notes_made(|n, _| edit::ornament(n, scale));
            }
            Message::Idea(what) => self.write_idea(what),
            Message::GridHit(h) => self.hit = h,
            Message::GridPaint { key, from, to, step, on } => self.paint_hits(key, from, to, step, on),
            Message::GridAccent(key, start) => self.toggle_loud_hit(key, start),
            Message::GridFlam(key, start) => self.toggle_double_hit(key, start),
            Message::GridChance(key, start) => self.lower_hit_chance(key, start),
            Message::SelectNotes(n) => self.notes = n,
            Message::ToggleNote(i) => self.toggle_note(i),
            Message::SelectAllNotes => self.select_all_notes(),
            Message::AddNote { key, start, length } => self.add_note(key, start, length),
            Message::MoveNotes { keys, beats, copy } => self.move_notes(keys, beats, copy),
            Message::ResizeNotes { index, length } => self.resize_notes(index, length),
            Message::DeleteNote(index) => self.delete_note(index),
            Message::SetVelocity { index, value } => self.set_velocity(index, value),
            Message::Audition { key, on } => self.audition(key, on),
            Message::RollScroll(rows) => self.top = (self.top as i32 + rows).clamp(12, 127) as u8,
            Message::Under(u) => self.under = u,
            Message::Carry(target) => self.carry_control(target),
            Message::DrawUnder(line) => self.draw_under_notes(line),
            Message::WipeUnder { from, to } => self.wipe_under_notes(from, to),
            Message::Grid(g) => self.grid = g,
            Message::Quantize => self.quantize_notes(),
            Message::Legato | Message::FitScale | Message::Humanize if !self.has_notes() => {
                self.status = "Open a clip with notes in it first".into()
            }
            Message::HowHard => self.show_note_velocities(),
            Message::Legato => {
                let len = self.open_clip().map(|(_, c)| c.extent()).unwrap_or(4.0);
                self.notes_op(|n, _| edit::legato(n, len));
                self.status =
                    self.notes_said("lasts till the next now, with no gaps", "last till the next now, with no gaps");
            }
            Message::Transpose(_) if self.open_clip().is_none_or(|(_, c)| c.notes.is_empty()) => {
                self.status = "Open a clip with notes in it first".into()
            }
            Message::Transpose(k) => self.transpose_notes(k),
            Message::FitScale => self.fit_notes_to_scale(),
            Message::Humanize => self.humanize_notes(),
            Message::Chord(name) => self.stack_chords(name),
            Message::OtherChords => self.offer_chords(),
            Message::SwapChord(root, minor) => self.swap_chord(root, minor),
            Message::ScaleRoot(r) => self.set_scale_root(r),
            Message::ScaleKind(k) => self.set_scale_kind(k),
            Message::StepInput => self.toggle_step_input(),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn transpose_notes(&mut self, k: i32) {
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
            self.status =
                format!("Every note in the clip went {way} {far}. Undo ({}) puts them back", tips::keys("Cmd+Z"));
        }
    }

    fn set_hit_chance(&mut self, key: u8, start: f64, of4: u8) {
        let Some(c) = self.open else { return };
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

    fn write_idea(&mut self, what: edit::Idea) {
        let Some((_, c)) = self.open_clip() else { return };
        let (id, long) = (c.id, c.extent());
        // The song's key if it has one, and A minor if it hasn't.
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
        // Where they can be seen.
        let keys = self.notes_shown();
        if !keys.is_empty() {
            self.top = roll::best_top(&keys, self.roll_rows());
        }
        self.status = "Not this one? Ask again, or Undo to have back what was there".into();
    }

    fn paint_hits(&mut self, key: u8, from: f64, to: f64, step: f64, on: bool) {
        if self.drums_hit.0 != self.open {
            self.drums_hit = (self.open, vec![]);
        }
        self.drums_hit.1.push(key);
        let Some(c) = self.open else { return };
        let n = ((to - from) / step).round().max(0.0) as usize;
        let is = |n: &Note, at: f64| n.key == key && (n.start - at).abs() < step * 0.5;
        let Some((_, cl)) = self.set.clip(c) else { return };
        let there = |at: f64| cl.notes.iter().any(|n| is(n, at));
        let todo: Vec<f64> = (0..=n).map(|i| from + i as f64 * step).filter(|at| there(*at) != on).collect();
        if todo.is_empty() {
            return;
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

    fn toggle_loud_hit(&mut self, key: u8, start: f64) {
        let Some(hit) = self.change_hit(key, start, |n| n.velocity = if n.velocity > 0.95 { 0.75 } else { 1.0 }) else {
            return;
        };
        self.status = if hit.velocity > 0.95 { "That one's loud" } else { "That one's as loud as the rest" }.into();
    }

    fn toggle_double_hit(&mut self, key: u8, start: f64) {
        let Some(hit) = self.change_hit(key, start, |n| n.flam = !n.flam) else { return };
        self.status = if hit.flam { "That one's a quick double hit" } else { "That one's a single hit" }.into();
    }

    /// One time in four less each press, and back to every time after the last.
    fn lower_hit_chance(&mut self, key: u8, start: f64) {
        let lower = |n: &mut Note| n.chance = if n.chance <= 0.26 { 1.0 } else { n.chance - 0.25 };
        let Some(hit) = self.change_hit(key, start, lower) else { return };
        self.status = match (hit.chance * 4.0).round() as u32 {
            4.. => "That one plays every time".into(),
            1 => "That one plays about 1 time in 4".into(),
            n => format!("That one plays about {n} times in 4"),
        };
    }

    /// Change the hit in a drum square, putting one there first if it's empty. Returns the hit as it is now.
    fn change_hit(&mut self, key: u8, start: f64, change: impl FnOnce(&mut Note)) -> Option<Note> {
        let (clip, step) = (self.open?, self.grid);
        let mut now = None;
        self.edit(|s| {
            let Some(clip) = s.clip_mut(clip) else { return };
            let here = |n: &Note| n.key == key && (n.start - start).abs() < step * 0.5;
            let i = clip.notes.iter().position(here).unwrap_or_else(|| {
                clip.notes.push(Note { key, start, length: step, velocity: 0.75, ..Default::default() });
                clip.notes.len() - 1
            });
            change(&mut clip.notes[i]);
            now = Some(clip.notes[i].clone());
        });
        now
    }

    fn toggle_note(&mut self, i: usize) {
        if let Some(k) = self.notes.iter().position(|x| *x == i) {
            self.notes.remove(k);
        } else {
            self.notes.push(i);
        }
    }

    fn select_all_notes(&mut self) {
        if let Some((_, c)) = self.open_clip() {
            self.notes = (0..c.notes.len()).collect();
        }
    }

    fn add_note(&mut self, key: u8, start: f64, length: f64) {
        let Some(id) = self.open else { return };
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

    fn move_notes(&mut self, keys: i32, beats: f64, copy: bool) {
        let Some(id) = self.open else { return };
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
            self.status = format!("It's right on top of another note. Undo ({}) puts it back", tips::keys("Cmd+Z"));
        }
    }

    fn resize_notes(&mut self, index: usize, length: f64) {
        let Some(id) = self.open else { return };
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

    fn delete_note(&mut self, index: usize) {
        let Some(id) = self.open else { return };
        self.edit(|s| {
            if let Some(c) = s.clip_mut(id)
                && index < c.notes.len()
            {
                c.notes.remove(index);
            }
        });
        self.notes.clear();
    }

    fn set_velocity(&mut self, index: usize, value: f32) {
        let Some(id) = self.open else { return };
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

    fn audition(&mut self, key: u8, on: bool) {
        self.send_note(key, on);
        if on && let Some(step) = self.step {
            // Step input: a note at the cursor, the cursor on a step.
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

    fn carry_control(&mut self, target: Target) {
        let Some((t, c)) = self.open_clip() else { return };
        let (id, i) = (c.id, c.carries.len());
        let (lo, hi, def) = timeline::range(&self.set, t.id, &target);
        let now = self.static_value(t.id, &target).unwrap_or(def);
        let rest = if hi > lo { ((now - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.0 };
        self.edit(|s| {
            if let Some(c) = s.clip_mut(id) {
                // Ones nobody drew are only in the way.
                c.carries.retain(|x| !x.points.is_empty());
                c.carries.push(crate::model::Carried { target, rest, points: vec![] });
            }
        });
        let n = self.open_clip().map_or(i, |(_, c)| c.carries.len() - 1);
        self.under = roll::Under::Carried(n);
    }

    fn draw_under_notes(&mut self, line: Vec<crate::model::Point>) {
        let Some(id) = self.open else { return };
        let under = self.open_clip().map(|(_, c)| self.under_now(c)).unwrap_or_default();
        let sel = self.notes.clone();
        self.edit(|s| {
            if let Some(c) = s.clip_mut(id) {
                edit::draw_under(c, under, &line, &sel);
            }
        });
    }

    fn wipe_under_notes(&mut self, from: f64, to: f64) {
        let Some(id) = self.open else { return };
        let under = self.open_clip().map(|(_, c)| self.under_now(c)).unwrap_or_default();
        self.edit(|s| {
            if let Some(c) = s.clip_mut(id) {
                edit::wipe_under(c, under, from, to);
            }
        });
    }

    fn quantize_notes(&mut self) {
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

    fn show_note_velocities(&mut self) {
        if !self.has_notes() {
            self.status = "Open a clip with notes in it first".into();
            return;
        }
        (self.tab, self.panel, self.under) = (Tab::Editor, true, roll::Under::Velocity);
        self.status = if self.on_drum_grid() {
            "Pick “A loud one” below, then click a hit. Again, and it's as it was".into()
        } else {
            "Each line at the bottom is how hard a note's played. Drag one up for louder, down for softer".into()
        };
    }

    fn fit_notes_to_scale(&mut self) {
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

    fn humanize_notes(&mut self) {
        self.notes_op(|n, _| edit::humanize(n, 0.02, 0.08));
        self.status = self
            .notes_said("is a touch looser now, as if played by hand", "are a touch looser now, as if played by hand");
    }

    fn stack_chords(&mut self, name: String) {
        let Some(iv) = roll::CHORDS.iter().find(|(n, _)| *n == name).map(|(_, i)| *i) else {
            return;
        };
        self.notes_made(|n, _| edit::chordify(n, iv));
    }

    fn offer_chords(&mut self) {
        if self.chord_in_hand().is_none() {
            self.status = "Click a note of the chord in its clip first, then ask for this again".into();
            return;
        }
        let of = menus::MenuOf::Notes(Some(menus::Tool::Swap));
        self.menu = Some(menus::Menu { at: pointer(), of });
    }

    fn swap_chord(&mut self, root: u8, minor: bool) {
        let Some((of, _)) = self.chord_in_hand() else { return };
        let Some((t, c)) = self.open_clip() else { return };
        let (track, clip) = (t.id, c.id);
        let keys: Vec<u8> = of.iter().map(|i| c.notes[*i].key).collect();
        // Each is tried in place of what was there first, so they don't wander off.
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

    fn set_scale_root(&mut self, r: String) {
        if let Some(i) = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"].iter().position(|n| *n == r)
        {
            self.scale = Some((i as u8, self.scale.map(|s| s.1).unwrap_or(0)));
        }
    }

    fn set_scale_kind(&mut self, k: String) {
        // One like the song's starts on the note the song's does.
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

    fn toggle_step_input(&mut self) {
        if self.step.is_none() && self.open_clip().is_none() {
            self.status = "Open a clip first: that's where the notes go".into();
            return;
        }
        self.step = if self.step.is_some() { None } else { Some(0.0) };
        self.status = if self.step.is_some() {
            "Play a key and its note goes in, then the line moves on for the next. The same again stops".into()
        } else {
            "Keys only play again now".into()
        };
    }
}
