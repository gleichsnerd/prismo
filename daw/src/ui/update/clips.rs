// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Clips on the timeline: choosing, moving, cutting, copying and repeating them, and ready-made ones.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn clips_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Feel(name) => {
                let Some(id) = self.open else { return Task::none() };
                self.status = match &name {
                    Some(n) => format!("It plays with this feel: {n}. The notes stay where they're written"),
                    None => "It plays with the song's own swing".into(),
                };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        c.groove = name;
                    }
                });
            }
            Message::TakeFeel(clip) => {
                let Some((_, c)) = clip.or(self.open).and_then(|c| self.set.clip(c)) else { return Task::none() };
                let mut name = format!("{} feel", c.name);
                for n in 2.. {
                    if crate::groove::find(&self.set, &name).is_none() {
                        break;
                    }
                    name = format!("{} feel {n}", c.name);
                }
                let sound = c.audio.as_ref().and_then(|p| Some((p, self.pool.sounds.get(&p.sound)?)));
                let made = match sound {
                    Some((p, a)) => {
                        // where its hits are, and how loud each is
                        let hits: Vec<(f64, f32)> = crate::stretch::starts(&a.data, self.rate)
                            .into_iter()
                            .map(|t| (crate::stretch::content_of(&self.set, c, p, t), t))
                            .filter(|(b, _)| *b > -0.05 && *b < c.extent())
                            .map(|(b, t)| {
                                let at = (t * self.rate) as usize;
                                let end = (at + (0.05 * self.rate) as usize).min(a.frames);
                                (b, a.data[at * 2..end * 2].iter().fold(0f32, |m, v| m.max(v.abs())))
                            })
                            .collect();
                        crate::groove::Groove::of(&name, &hits, c.extent())
                    }
                    None => crate::groove::Groove::of_notes(&name, &c.notes, c.extent()),
                };
                match made {
                    Some(g) => {
                        self.edit(|s| s.grooves.push(g));
                        self.status = format!("Kept as \u{201c}{name}\u{201d}. It's under Change the notes, Feel");
                    }
                    None => self.status = "There's too little in it to tell its feel".into(),
                }
            }
            Message::FillPart(c) => {
                let mut part = None;
                self.edit(|s| part = edit::fill_part(s, c));
                if let Some(p) = part {
                    self.status = format!("It plays to the end of {p}. Drag its right edge for less or more");
                }
            }
            Message::AnotherOne => {
                let Some((c, p)) = self.another() else { return Task::none() };
                let Some((_, with)) = self.ready else { return Task::none() };
                let beats = self.set.clip(c).map_or(4.0, |(_, c)| time::bar_of(&self.set, c.start + 1e-6).2);
                self.edit(|s| {
                    let Some(total) = s.clip(c).map(|(_, c)| c.length) else { return };
                    edit::set_looping(s, c, false);
                    if let Some(c) = s.clip_mut(c) {
                        (c.name, c.notes, c.length) = (p.name.into(), p.notes_in(with, beats), p.length_in(beats));
                    }
                    // (as long as the last was)
                    if total > p.length_in(beats) + 1e-6 {
                        edit::set_looping(s, c, true);
                        if let Some(c) = s.clip_mut(c) {
                            c.length = total;
                        }
                    }
                });
                self.notes.clear();
                let go = if self.open == Some(c) { self.act(Message::OpenClip(c)) } else { Task::none() };
                let hear = if self.playing { "" } else { "Press Play to hear it. " };
                self.status = format!("{}. {hear}Undo goes back to the one before", p.name);
                return go;
            }
            Message::MatchTwins => {
                let (Some(c), others) = (self.open, self.behind_it()) else { return Task::none() };
                let n = others.len();
                self.edit(|s| edit::match_to(s, c, &others));
                self.know_twins(c);
                self.status = match n {
                    1 => "The other one's the same now".into(),
                    n => format!("The other {n} are the same now"),
                };
            }
            Message::HoldClips(id) => self.track = Some(id),
            Message::SelectClip(c) => {
                self.in_hand = None;
                self.selected = c.into_iter().collect();
                if let Some(c) = c
                    && let Some((t, _)) = self.set.clip(c)
                {
                    self.track = Some(t.id);
                    // what's open below is the one that's chosen: Loop it, and the rest there, would be
                    // for another clip than the one lit up
                    let below = self.panel && self.tab == Tab::Editor && self.open != Some(c);
                    // (one that's going round to be built up goes on: this one may only want muting)
                    if let Some(l) = self.clip_loops().map(|l| l.0).filter(|l| below && *l != c) {
                        let name = self.set.clip(l).map(|(_, c)| c.name.clone()).unwrap_or_default();
                        self.status = format!("{name} keeps going round. To work on this one, double-click it");
                    } else if below && !self.recording && !self.taking_square() {
                        return self.act(Message::OpenClip(c));
                    }
                }
            }
            Message::ToggleClip(c) => {
                if let Some(i) = self.selected.iter().position(|x| *x == c) {
                    self.selected.remove(i);
                } else {
                    self.selected.push(c);
                }
            }
            Message::SelectClips(ids) => self.selected = ids,
            Message::OpenClip(c) => {
                // (one of several chosen is opened with the rest behind it)
                if !self.selected.contains(&c) {
                    self.selected = vec![c];
                }
                self.know_twins(c);
                self.open = Some(c);
                self.notes.clear();
                self.tab = Tab::Editor;
                self.panel = true;
                if let Some((t, clip)) = self.set.clip(c) {
                    self.track = Some(t.id);
                    let low = t.name.to_lowercase().contains("bass") || t.instrument.label().starts_with("Bass");
                    let mut keys: Vec<u8> = clip.notes.iter().map(|n| n.key).collect();
                    if keys.is_empty() {
                        keys.extend(match t.instrument {
                            Instrument::Kit { .. } => [42, 42],
                            // (where a first line's shown, to be filled in)
                            _ if low => [36, 48],
                            _ => [62, 62],
                        });
                    }
                    self.top = roll::best_top(&keys, self.roll_rows());
                    self.warp_said();
                }
            }
            Message::CloseEditor => {
                self.open = None;
                self.notes.clear();
                self.step = None;
                self.tab = Tab::Devices;
            }
            Message::CreateClip { track, start } => {
                let (_, _, len) = time::bar_of(&self.set, start);
                let mut made = None;
                // two bars, or as long as what's going round, if that's shorter
                let (a, b) = (self.set.loop_start, self.set.loop_end);
                let round = (self.set.looping && (a - start).abs() < 1e-6).then_some(b - a);
                let long = round.filter(|r| *r >= 1.0).map_or(len * 2.0, |r| r.min(len * 2.0));
                // (the first thing in a song is what goes round, and not silence after it)
                let new = Set::default();
                let first = self.set.all_tracks().all(|t| t.clips.is_empty())
                    && round.is_some()
                    && (a, b) == (new.loop_start, new.loop_end);
                self.edit(|s| {
                    made = s.add_clip(track, start, long);
                    if first {
                        s.loop_end = start + long;
                    }
                });
                if let Some(c) = made {
                    return self.update(Message::OpenClip(c));
                }
            }
            Message::MoveClips { by, rows, copy } => {
                let order = self.order();
                let sel = self.selected.clone();
                let mut ids = vec![];
                let home = |s: &Set, id: u64| s.clip(id).map(|(t, c)| (t.id, c.audio.is_some()));
                let from: Vec<_> = sel.iter().filter_map(|id| home(&self.set, *id)).collect();
                let first =
                    |s: &Set, of: &[u64]| of.iter().filter_map(|c| s.clip(*c)).map(|(_, c)| c.start).reduce(f64::min);
                let was = first(&self.set, &sel);
                self.edit(|s| ids = edit::move_clips(s, &sel, by, rows, &order, copy));
                self.selected = ids;
                let to: Vec<_> = self.selected.iter().filter_map(|id| home(&self.set, *id)).collect();
                // (what's below is about the track the clip's on now)
                let gone = from.iter().zip(&to).find(|(a, _)| Some(a.0) == self.track).or(from.iter().zip(&to).next());
                if let Some((_, (t, _))) = gone.filter(|_| rows != 0) {
                    self.track = Some(*t);
                }
                let stayed = from.iter().zip(&to).find(|(a, b)| rows != 0 && a.0 == b.0);
                if let Some((_, (_, audio))) = stayed {
                    self.status = if *audio {
                        "Couldn't put it there: a recording goes on an audio track".into()
                    } else {
                        "Couldn't put it there: notes go on a synth, drum or piano track".into()
                    };
                } else {
                    // (what was in step with the bars, and isn't now, may not be meant to be)
                    let on = |b: f64| timeline::place(&self.set, b).1;
                    if let (Some(a), Some(b)) = (was, first(&self.set, &self.selected))
                        && on(a)
                        && !on(b)
                    {
                        let (said, _) = timeline::place(&self.set, b);
                        self.status =
                            format!("It starts at {said} now. To have it in step, drag it to the start of a bar");
                    }
                    self.say_if_stacked();
                }
                if self.open.is_some_and(|o| !self.selected.contains(&o) && self.set.clip(o).is_none()) {
                    self.open = None;
                }
            }
            Message::TrimClip { clip, start, length, left } => {
                let was = self.set.clip(clip).map(|(_, c)| c.length);
                self.edit(|s| {
                    for c in edit::alongside(s, clip) {
                        edit::trim(s, c, start, length);
                    }
                });
                if let Some(was) = was.filter(|_| !left) {
                    self.was_stretched(clip, was);
                }
            }
            // (what's marked in a recording is what's meant, not all of it)
            Message::DeleteSelected
                if self.tab == Tab::Editor
                    && self.panel
                    && self.open_clip().is_some_and(|(_, c)| self.marked_in(c).is_some()) =>
            {
                return self.update(Message::CutMarked(false));
            }
            Message::DeleteSelected => {
                if self.tab == Tab::Editor && self.panel && self.open.is_some() && !self.notes.is_empty() {
                    let (id, mut del) = (self.open.unwrap(), self.notes.clone());
                    del.sort();
                    self.edit(|s| {
                        if let Some(c) = s.clip_mut(id) {
                            for i in del.iter().rev() {
                                if *i < c.notes.len() {
                                    c.notes.remove(*i);
                                }
                            }
                        }
                    });
                    self.notes.clear();
                    return Task::none();
                }
                if self.in_notes() {
                    // pressed once more than there were notes: the clip isn't what was meant
                    self.status = "No note is chosen. To delete the clip, click it above first".into();
                    return Task::none();
                }
                let sel = self.selected.clone();
                if !sel.is_empty() {
                    let what = if sel.len() == 1 { "the clip".into() } else { format!("{} clips", sel.len()) };
                    let them = if sel.len() == 1 { "it" } else { "them" };
                    self.status = format!("Deleted {what}. Undo ({}) brings {them} back", tips::keys("Cmd+Z"));
                    self.edit(|s| {
                        for t in &mut s.tracks {
                            t.clips.retain(|c| !sel.contains(&c.id));
                        }
                    });
                    self.after_history();
                } else if let Some((id, _)) =
                    self.in_hand.filter(|(id, edits)| *edits == self.edits && self.track == Some(*id))
                {
                    let Some(t) = self.set.track(id) else { return Task::none() };
                    let bare = t.clips.is_empty()
                        && t.slots.is_empty()
                        && matches!(t.kind, Kind::Instrument | Kind::Audio | Kind::Group)
                        && self.set.children(id).next().is_none()
                        && self.set.layers(id).next().is_none();
                    if bare {
                        return self.act(Message::RemoveTrack(id));
                    }
                    // (a key pressed by mistake mustn't take away all that's on it)
                    self.status = match t.kind {
                        Kind::Master => "The master stays: the whole song goes through it".into(),
                        Kind::Instrument | Kind::Audio => {
                            format!(
                                "{} has music on it, so it's still here. To delete it, right-click its name",
                                t.name
                            )
                        }
                        _ => format!("Other tracks use {}. To delete it, right-click its name", t.name),
                    };
                } else {
                    self.status =
                        "Nothing's chosen. Click a clip first, or right-click a track's name to delete it".into();
                }
            }
            Message::Duplicate if self.on_notes() => {
                let (_, end) = self.notes_span();
                let from = self.notes_span().0;
                // after them, a whole number of beats on
                self.put_notes(self.picked_notes(from), from + (end - from - 1e-6).ceil().max(1.0));
            }
            Message::Copy | Message::Cut if self.on_notes() => {
                let from = self.notes_span().0;
                self.note_clipboard = (self.picked_notes(from), from);
                let cut = matches!(message, Message::Cut);
                let task = if cut { self.update(Message::DeleteSelected) } else { Task::none() };
                self.copied(self.note_clipboard.0.len(), "note", cut);
                return task;
            }
            Message::Copy | Message::Cut | Message::Duplicate if self.in_notes() => {
                self.status = format!("No notes are chosen. {} chooses them all", tips::keys("Cmd+A"));
            }
            Message::Copy | Message::Cut | Message::Duplicate | Message::Split | Message::ClipMute
                if self.selected.is_empty() =>
            {
                self.status = "No clip is chosen. Click one first".into();
            }
            Message::Duplicate => {
                let sel = self.selected.clone();
                let mut ids = vec![];
                self.edit(|s| ids = edit::duplicate(s, &sel));
                if !ids.is_empty() {
                    if self.open.is_some() && ids.len() == 1 {
                        self.open = Some(ids[0]);
                    }
                    self.selected = ids;
                    self.see_chosen();
                }
            }
            Message::EmptyBar(beat) => {
                let (bar, from, long) = crate::time::bar_of(&self.set, beat);
                let sel = self.selected.clone();
                if sel.is_empty() {
                    self.status = "Choose a clip first: that's what goes quiet for a bar".into();
                    return Task::none();
                }
                let mut left = vec![];
                let was = self.set.clone();
                self.edit(|s| left = sel.iter().flat_map(|c| edit::empty(s, *c, from, from + long)).collect());
                if self.set == was {
                    self.status = format!("There's nothing of it in bar {} to take out", bar + 1);
                    return Task::none();
                }
                self.selected = left;
                self.after_history();
                self.status = format!("Bar {} is empty there now, and what's after it stays where it was", bar + 1);
            }
            Message::Split | Message::SplitAt(_) => {
                let at = if let Message::SplitAt(b) = message { b } else { self.playhead };
                let sel = self.selected.clone();
                let mut made = vec![];
                self.edit(|s| {
                    for c in sel {
                        if let Some(id) = edit::split(s, c, at) {
                            made.push(id);
                        }
                    }
                });
                if made.is_empty() {
                    self.status =
                        "The playhead isn't over it. Click the ruler where you want the cut, then split".into();
                } else {
                    // (only what's after the cut: Delete straight away's for that, not for all of it)
                    self.selected = made;
                    self.status = "Cut in two. The part after the cut is chosen: drag it, or press Delete".into();
                }
            }
            Message::Join => {
                let sel = self.selected.clone();
                let mut kept = None;
                self.edit(|s| kept = edit::join(s, &sel));
                if let Some(k) = kept {
                    self.selected = vec![k];
                    self.after_history();
                } else {
                    let sound = |c: &u64| self.set.clip(*c).is_some_and(|(_, c)| c.audio.is_some());
                    self.status = if self.selected.iter().any(sound) {
                        "Only clips with notes in them can be joined, not recordings"
                    } else {
                        "To join clips, choose two or more on one track first: click one, then Shift-click the rest"
                    }
                    .into();
                }
            }
            Message::Copy | Message::Cut => {
                self.note_clipboard.0.clear();
                let order = self.order();
                let lo = self
                    .selected
                    .iter()
                    .filter_map(|c| self.set.clip(*c).map(|(_, c)| c.start))
                    .fold(f64::MAX, f64::min);
                let first_row = self
                    .selected
                    .iter()
                    .filter_map(|c| self.set.clip(*c).and_then(|(t, _)| order.iter().position(|x| *x == t.id)))
                    .min()
                    .unwrap_or(0);
                self.copied_from = match crate::time::bar_of(&self.set, lo + 1e-6).1 {
                    from if (from - lo).abs() < 1e-5 => Began::Bar,
                    _ if (lo - lo.round()).abs() < 1e-5 => Began::Beat,
                    _ => Began::Anywhere,
                };
                self.clipboard = self
                    .selected
                    .iter()
                    .filter_map(|c| self.set.clip(*c))
                    .map(|(t, c)| {
                        let row = order.iter().position(|x| *x == t.id).unwrap_or(0) as i32 - first_row as i32;
                        (row, Clip { start: c.start - lo, ..c.clone() })
                    })
                    .collect();
                let (cut, whole) = (matches!(message, Message::Cut), self.selected.clone());
                let task = if cut { self.update(Message::DeleteSelected) } else { Task::none() };
                // (a stretch marked in a recording is what goes, and that says so itself)
                if !cut || whole.iter().all(|c| self.set.clip(*c).is_none()) {
                    self.copied(self.clipboard.len(), "clip", cut);
                }
                return task;
            }
            Message::Paste if self.in_notes() && !self.note_clipboard.0.is_empty() => {
                let (notes, from) = self.note_clipboard.clone();
                let Some((_, c)) = self.open_clip() else { return Task::none() };
                let long = notes.iter().map(|n| n.start + n.length).fold(0.0, f64::max);
                let on_top = |at: f64| {
                    notes
                        .iter()
                        .any(|x| c.notes.iter().any(|n| x.key == n.key && (x.start + at - n.start).abs() < 1e-6))
                };
                // at the playhead (in whichever repeat that is); from anywhere else, back where they came
                // from; but never right on top of the ones that are there
                let over = (0.0..c.length).contains(&(self.playhead - c.start));
                let at = if over { c.content_at(self.playhead - c.start) } else { from };
                let at = if on_top(at) { from + (long - 1e-6).ceil().max(1.0) } else { at };
                self.put_notes(notes, at);
            }
            Message::Paste => {
                if self.clipboard.is_empty() {
                    self.status = "Nothing to paste. Copy a clip or some notes first".into();
                    return Task::none();
                }
                let order = self.order();
                if order.is_empty() {
                    self.status = "Couldn't paste it there: there are no tracks. Add one first".into();
                    return Task::none();
                }
                let base = self.track.and_then(|t| order.iter().position(|x| *x == t)).unwrap_or(0) as i32;
                let clips = self.clipboard.clone();
                let onto: Vec<u64> = clips
                    .iter()
                    .filter_map(|(row, _)| order.get((base + row).clamp(0, order.len() as i32 - 1) as usize).copied())
                    .collect();
                let at = self.in_step(&onto);
                let audio = clips.iter().any(|(_, c)| c.audio.is_some());
                let mut made = vec![];
                self.edit(|s| {
                    for (row, mut c) in clips {
                        let i = (base + row).clamp(0, order.len() as i32 - 1) as usize;
                        let Some(&tid) = order.get(i) else { continue };
                        c.start += at;
                        let fits = s.track(tid).is_some_and(|t| {
                            if c.audio.is_some() { t.kind == Kind::Audio } else { t.kind == Kind::Instrument }
                        });
                        if fits {
                            c.id = s.new_id();
                            made.push(c.id);
                            s.track_mut(tid).unwrap().clips.push(c);
                        }
                    }
                });
                if made.is_empty() {
                    self.status = if audio {
                        "Couldn't paste it there: a recording goes on an audio track. Click one first".into()
                    } else {
                        "Couldn't paste it there: notes go on a synth, drum or piano track. Click one first".into()
                    };
                    return Task::none();
                }
                self.selected = made;
                if (at - self.playhead).abs() > 1e-5 {
                    let bar = crate::time::bar_of(&self.set, at + 1e-6).0 + 1;
                    self.status = match self.copied_from {
                        Began::Bar => {
                            format!("It's at the start of bar {bar}, to be in step. Drag it to have it elsewhere")
                        }
                        _ => format!("It's on the beat, in bar {bar}. Drag it to have it elsewhere"),
                    };
                }
                self.say_if_stacked();
                // the next goes after it, not on top
                let ends = self.selected.iter().filter_map(|c| self.set.clip(*c)).map(|(_, c)| c.start + c.length);
                let end = ends.fold(at, f64::max);
                self.see_chosen();
                if !self.playing {
                    return self.update(Message::Seek(end));
                }
            }
            Message::ClipMute => {
                let sel = self.selected.clone();
                self.edit(|s| {
                    for id in sel {
                        if let Some(c) = s.clip_mut(id) {
                            c.mute = !c.mute;
                        }
                    }
                });
                let now: Vec<bool> = self.selected.iter().filter_map(|c| Some(self.set.clip(*c)?.1.mute)).collect();
                self.status = match (now.len(), now.iter().all(|m| *m)) {
                    (0, _) => "No clip is chosen. Click one first".into(),
                    (1, true) => "The clip is silent. The same again brings it back".into(),
                    (1, false) => "The clip is heard again".into(),
                    (n, true) => format!("{n} clips are silent. The same again brings them back"),
                    _ => "Those clips are changed over: silent or heard".into(),
                };
            }
            Message::ClipColor(col) => {
                let sel = self.selected.clone();
                self.edit(|s| {
                    for id in sel {
                        if let Some(c) = s.clip_mut(id) {
                            c.color = Some(col);
                        }
                    }
                });
            }
            Message::RenameClip(name) => {
                let Some(id) = self.open else { return Task::none() };
                self.gesture(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        c.name = name;
                    }
                });
            }
            Message::ClipBars(d) => {
                let Some(id) = self.open else { return Task::none() };
                let (_, _, bar) = time::bar_of(&self.set, self.set.clip(id).map(|(_, c)| c.start).unwrap_or(0.0));
                let was = self.set.clip(id).map_or(0.0, |(_, c)| c.length);
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        let by = d as f64 * bar;
                        match &mut c.looped {
                            // once round, longer; and on the timeline too if once round was all of it
                            Some(l) => {
                                let once = (c.length - (l.end - l.start)).abs() < 1e-6;
                                l.end = (l.end + by).max(l.start + bar);
                                if once {
                                    c.length = l.end - l.start;
                                }
                            }
                            None => c.length = (c.length + by).max(bar),
                        }
                    }
                });
                self.was_stretched(id, was);
            }
            Message::ClipLoop => {
                let clips =
                    if self.selected.is_empty() { self.open.into_iter().collect() } else { self.selected.clone() };
                let on = clips.iter().any(|c| self.set.clip(*c).is_some_and(|(_, c)| c.looped.is_none()));
                if clips.is_empty() {
                    self.status = "Choose a clip first".into();
                    return Task::none();
                }
                // (one that's been made longer goes round what there was, or it'd be round silence too)
                let long = |(c, _, now): &(u64, f64, f64)| {
                    self.set.clip(*c).is_some_and(|(_, x)| (x.length - now).abs() < 1e-6 && x.looped.is_none())
                };
                let fill = self.stretched.take().filter(|x| on && clips.contains(&x.0) && long(x));
                self.edit(|s| {
                    for c in &clips {
                        edit::set_looping(s, *c, on);
                    }
                    if let Some((c, once, _)) = fill
                        && let Some(l) = s.clip_mut(c).and_then(|c| c.looped.as_mut())
                    {
                        l.end = once;
                    }
                });
                if fill.is_some() {
                    self.status = "It repeats, to fill the new part. Drag its right edge to go on for longer".into();
                } else if on {
                    self.status = "It repeats: drag its right edge to go on for longer".into();
                }
            }
            Message::LoopPart(l) => {
                let Some(id) = self.open else { return Task::none() };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        let once = c.looped.is_some_and(|o| (c.length - (o.end - o.start)).abs() < 1e-6);
                        c.looped = Some(l);
                        if once {
                            c.length = l.end - l.start;
                        }
                    }
                });
            }
            Message::ReadyMade(id) => {
                let Some(t) = self.set.track(id) else { return Task::none() };
                let part = panel::part_for(t);
                let (_, bar, beats) = time::bar_of(&self.set, self.put_at());
                let Some(p) = crate::patterns::of(part, beats).into_iter().next() else { return Task::none() };
                let whole = p.length_in(beats);
                let mut made = None;
                let with = Harmony::of(&self.set, bar);
                // in the first steps it's as long as the beat it goes with: making the song longer
                // is a step of its own
                let most = if self.guided() { self.set.loop_end - bar } else { f64::MAX };
                let long = if most >= 1.0 { whole.min(most) } else { whole };
                let fill = !self.guided() && self.view != View::Clips;
                self.edit(|s| {
                    made = s.add_clip(id, bar, long);
                    if let Some(c) = made.and_then(|c| s.clip_mut(c)) {
                        (c.name, c.notes) = (p.name.into(), p.notes_in(with, beats));
                        c.notes.retain(|n| n.start < long - 1e-6);
                        c.notes.iter_mut().for_each(|n| n.length = n.length.min(long - n.start));
                    }
                    if let Some(c) = made.filter(|_| fill) {
                        edit::fill_loop(s, c);
                        edit::keep_up(s, c);
                    }
                });
                self.ready = made.map(|c| (c, with)).filter(|_| !self.guided());
                if let Some(c) = made
                    && self.view == View::Clips
                {
                    self.track = Some(id);
                    self.into_square(c);
                    self.status = "Press its arrow to hear it. Double-click it to change its notes".into();
                } else if let Some(c) = made {
                    let go = self.update(Message::OpenClip(c));
                    self.status = if self.playing {
                        "Its notes are above, to change as you like".into()
                    } else {
                        "Press Play to hear it. Its notes are above, to change as you like".into()
                    };
                    return go;
                }
            }
            Message::UsePattern(i) => {
                let Some(p) = crate::patterns::ALL.get(i) else { return Task::none() };
                self.heard = None;
                self.send(Command::Preview(None));
                let placed = self.drop.is_some();
                let (home, from) = match self.drop.take() {
                    // (let go of on a track that can play it, it's for that one)
                    Some(drop) => drop,
                    None => (self.pattern_home(p.part), self.put_at()),
                };
                let inst = instrument_from(p.part.sound()).unwrap_or(Instrument::kit());
                // on the bar the playhead's in, or after what's there
                let (_, bar, beats) = time::bar_of(&self.set, from.max(0.0));
                // a song with parts has it all through one: the playhead's, or the next with room
                let parts = if placed || self.view == View::Clips { vec![] } else { edit::parts(&self.set) };
                let free = |a: f64, b: f64| {
                    let t = home.and_then(|t| self.set.track(t));
                    t.is_none_or(|t| !t.clips.iter().any(|c| c.start < b - 1e-6 && c.start + c.length > a + 1e-6))
                };
                let part = parts.into_iter().find(|p| p.1 > from + 1e-6 && free(p.0, p.1));
                let bar = part.as_ref().map_or(bar, |p| p.0);
                let (mut follows, mut kept_up) = (false, false);
                let mut made = None;
                let fill = !self.guided() && self.view != View::Clips;
                self.edit(|s| {
                    let track = home.unwrap_or_else(|| {
                        let t = s.add_track(p.part.name(), inst);
                        if let Some(t) = s.track_mut(t) {
                            // leaving room for the rest of the band
                            t.volume = p.part.level();
                        }
                        t
                    });
                    let mut at = bar;
                    if let Some(t) = s.track(track) {
                        let (len, clips) = (p.length_in(beats), &t.clips);
                        if clips.iter().any(|c| c.start < at + len - 1e-6 && c.start + c.length > at + 1e-6) {
                            at = clips.iter().map(|c| c.start + c.length).fold(at, f64::max);
                        }
                    }
                    let with = Harmony::of(s, at);
                    follows = with.is_some() && p.part != crate::patterns::Part::Drums;
                    if let Some(c) = s.add_clip(track, at, p.length_in(beats)).and_then(|c| s.clip_mut(c)) {
                        c.name = p.name.into();
                        c.notes = p.notes_in(with, beats);
                        made = Some((track, c.id));
                    }
                    match (made, &part) {
                        (Some((_, c)), Some(_)) => drop(edit::fill_part(s, c)),
                        (Some((_, c)), None) if fill => {
                            edit::fill_loop(s, c);
                            kept_up = edit::keep_up(s, c);
                        }
                        _ => {}
                    }
                });
                if let Some((t, c)) = made
                    && self.view == View::Clips
                {
                    self.track = Some(t);
                    self.into_square(c);
                } else if let Some((t, c)) = made {
                    self.track = Some(t);
                    self.selected = std::iter::once(c).collect();
                    let name = self.set.track(t).map(|t| t.name.clone()).unwrap_or_default();
                    // (what's good to know, or it'd seem luck that it fits)
                    let over = if follows { ", over your chords" } else { "" };
                    self.status = match part {
                        Some((.., part)) => {
                            format!("{} is on {name}{over}, all through {part}. Drag its right edge for less", p.name)
                        }
                        None if kept_up => {
                            format!("{} is on {name}{over}. It's longer, so the rest goes round again to match", p.name)
                        }
                        None => format!("{} is on {name}{over}. Double-click it to change its notes", p.name),
                    };
                }
            }
            Message::SelectAll => {
                // a clip that's just been opened is what's in front of you: all of it is its notes, and
                // not all of the song (which would be gone with the next key, if that's Delete)
                let shown = self.panel && self.tab == Tab::Editor;
                let just = self.open.is_some_and(|o| self.selected[..] == [o]);
                let notes = self.open_clip().filter(|(_, c)| c.audio.is_none()).map(|(_, c)| c.notes.len());
                if let Some(n) = notes.filter(|_| self.in_notes() || shown && just) {
                    let task = self.update(Message::SelectAllNotes);
                    self.status = match n {
                        0 => "There are no notes in this clip yet".into(),
                        1 => "The clip's one note is chosen".into(),
                        n => format!("All {n} notes are chosen. For every clip, click an empty place above first"),
                    };
                    return task;
                }
                // (a recording that's open is marked from end to end)
                let sung = self.open_clip().filter(|(_, c)| c.audio.is_some() && shown && just);
                if let Some((from, to)) = sung.map(|(_, c)| (c.start, c.start + c.length)) {
                    let task = self.update(Message::MarkPart(Some((from, to))));
                    self.status =
                        "All of the recording is chosen. For every clip, click an empty place above first".into();
                    return task;
                }
                self.selected = self.set.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
                self.status = match self.selected.len() {
                    0 => "There are no clips to choose yet".into(),
                    1 => "The song's one clip is chosen".into(),
                    n => format!("All {n} clips in the song are chosen"),
                };
            }
            other => elsewhere(&other),
        }
        Task::none()
    }
}
