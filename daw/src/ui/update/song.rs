// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The song as a whole: its parts, bars, speeds, key and mixes.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn song_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tuning(name) if name == SCALA => {
                return Task::perform(
                    async {
                        let f = rfd::AsyncFileDialog::new().add_filter("Scala tuning", &["scl"]).pick_file().await?;
                        let name = f.path().file_stem().map_or("Tuning".into(), |n| n.to_string_lossy().into_owned());
                        // (old ones aren't always written in Unicode)
                        let text = String::from_utf8_lossy(&f.read().await).into_owned();
                        Some(crate::tuning::Tuning::from_scala(&name, &text))
                    },
                    |t| t.map_or(Message::Noop, Message::TuningRead),
                );
            }
            Message::Tuning(name) => {
                let root = self.set.tuning.as_ref().map(|t| t.root).or(self.key_now().map(|s| s.0)).unwrap_or(0);
                let kept = self.set.tuning.clone().filter(|t| t.name == name);
                let new = kept.or(crate::tuning::Tuning::built_in(&name)).map(|t| crate::tuning::Tuning { root, ..t });
                self.edit(|s| s.tuning = new);
            }
            Message::TuningRead(Ok(t)) => {
                self.status = format!("Tuned to {}: {} steps", t.name, t.cents.len());
                self.edit(|s| s.tuning = Some(t));
            }
            Message::TuningRead(Err(e)) => self.status = format!("Couldn't read that tuning: {e}"),
            Message::TuningRoot(k) => self.edit(|s| {
                if let Some(t) = &mut s.tuning {
                    t.root = k;
                }
            }),
            Message::AddMarker(b) => {
                // (one that's here already is there to be renamed, not to have another put on top of it)
                if let Some(i) = self.set.markers.iter().position(|m| (m.beat - b).abs() < 1e-3) {
                    return self.name_part(i);
                }
                let taken = |n: &str| self.set.markers.iter().any(|m| m.name == n);
                let name = (1..).map(|n| format!("Part {n}")).find(|n| !taken(n)).unwrap_or_default();
                let called = name.clone();
                self.edit(|s| {
                    s.markers.push(Marker { beat: b, name });
                    s.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                });
                if self.playing {
                    // (keys are for playing with then, not for typing names)
                    self.status = format!("{called} starts here. Name it in Song, below");
                } else if let Some(i) = self.set.markers.iter().position(|m| m.name == called) {
                    return self.name_part(i);
                }
            }
            Message::SnapshotTake => {
                let n = self.set.snapshots.len() + 1;
                self.edit(|s| {
                    let snap = s.snapshot(&format!("Mix {n}"));
                    s.snapshots.push(snap);
                });
            }
            Message::SnapshotRecall(i) => {
                if let Some(snap) = self.set.snapshots.get(i).cloned() {
                    self.edit(|s| s.recall(&snap));
                    self.status = format!("Back to {}", snap.name);
                }
            }
            Message::SnapshotLaunch(i) => {
                if !self.playing {
                    return self.update(Message::SnapshotRecall(i));
                }
                let (_, start, len) = time::bar_of(&self.set, self.playhead.max(0.0));
                self.snap_at = Some((i, start + len, self.playhead));
                if let Some(s) = self.set.snapshots.get(i) {
                    self.status = format!("Changing to “{}” when this bar's done", s.name);
                }
            }
            Message::SnapshotRemove(i) => self.edit(|s| {
                if i < s.snapshots.len() {
                    s.snapshots.remove(i);
                }
            }),
            Message::SnapshotRename(i, name) => self.gesture(|s| {
                if let Some(x) = s.snapshots.get_mut(i) {
                    x.name = name;
                }
            }),
            Message::Balance => {
                self.capture_states();
                let (set, pool, rate) = (self.set.clone(), self.pool.clone(), self.rate as u32);
                self.status = "Listening to each track…".into();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || crate::balance::balance(&set, &pool, rate))
                            .await
                            .unwrap_or_default()
                    },
                    Message::Balanced,
                );
            }
            Message::Balanced(to) => {
                if to.is_empty() {
                    self.status = "There's nothing on the timeline to balance yet".into();
                    return Task::none();
                }
                let far = |(id, v): &(u64, f32)| self.set.track(*id).is_some_and(|t| (t.volume - v).abs() > 0.6);
                if !to.iter().any(far) {
                    self.status = "It's well balanced as it is".into();
                    return Task::none();
                }
                self.edit(|s| {
                    for (id, v) in &to {
                        if let Some(t) = s.track_mut(*id) {
                            t.volume = *v;
                        }
                    }
                });
                self.over = None;
                self.status = format!(
                    "Drums and tune in front, chords underneath. Drag a fader to change it, or Undo ({})",
                    tips::keys("Cmd+Z")
                );
            }
            Message::RemoveMarker(i) => self.edit(|s| {
                if i < s.markers.len() {
                    s.markers.remove(i);
                }
            }),
            Message::PartTwice(i) => {
                let Some(name) = self.set.markers.get(i).map(|m| m.name.clone()) else { return Task::none() };
                self.edit(|s| edit::part_twice(s, i));
                self.after_history();
                self.status = format!("{name} plays twice now, and all after it is later");
            }
            Message::PartOut(i) => {
                let Some(name) = self.set.markers.get(i).map(|m| m.name.clone()) else { return Task::none() };
                if let Some((from, n)) = edit::part_bars(&self.set, i) {
                    self.edit(|s| edit::remove_bars(s, from, n));
                    self.after_history();
                    self.status = format!("Took out {name}. Undo ({}) puts it back", tips::keys("Cmd+Z"));
                }
            }
            Message::PartLater(i, of) => {
                let name = |k: usize| self.set.markers.get(k).map(|m| m.name.clone());
                let (Some(a), Some(b)) = (name(of), name(if of == i { i + 1 } else { i })) else {
                    return Task::none();
                };
                self.edit(|s| edit::part_later(s, i));
                self.after_history();
                self.status = format!("{a} comes {} {b} now", if of == i { "after" } else { "before" });
            }
            Message::MoveMarker(i, b) => {
                let Some(m) = self.set.markers.get(i).cloned() else { return Task::none() };
                if (m.beat - b).abs() < 1e-6 {
                    return Task::none();
                }
                if let Some(o) = self.set.markers.iter().find(|o| (o.beat - b).abs() < 1e-3) {
                    self.status = format!("{} begins there already", o.name);
                    return Task::none();
                }
                self.edit(|s| {
                    s.markers[i].beat = b;
                    s.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                });
                let bar = time::bar_of(&self.set, b).0 + 1;
                self.status = format!("{} begins at bar {bar} now. The music stays where it is", m.name);
            }
            Message::RenameMarker(i, name) => self.gesture(|s| {
                if let Some(m) = s.markers.get_mut(i) {
                    m.name = name;
                }
            }),
            Message::TempoSmooth(i) => self.edit(|s| {
                if let Some(c) = s.tempo_changes.get_mut(i) {
                    c.smooth = !c.smooth;
                }
            }),
            Message::InsertBars(at, n) => {
                self.edit(|s| edit::insert_bars(s, at, n));
                self.after_history();
                self.status = "Made room on every track".into();
            }
            Message::RemoveBars(at, n) => {
                self.edit(|s| edit::remove_bars(s, at, n));
                self.after_history();
                self.status = format!("Took out {n} bar{} on every track", if n == 1 { "" } else { "s" });
            }
            Message::RepeatBars(at, n) => {
                self.edit(|s| edit::repeat_bars(s, at, n));
                // (the open clip may have been cut, with fewer notes left in it)
                self.after_history();
                self.status = "Those bars play twice now".into();
            }
            Message::MakeSong => {
                let mut s = self.set.clone();
                // (what's only in the grid is put on the timeline first; several rows of it are a song already)
                let rows = if edit::only_in_grid(&s) { edit::lay_out(&mut s) } else { 0 };
                let made = match rows {
                    2.. => Ok(s.markers.iter().map(|m| m.name.clone()).collect()),
                    // one part by itself is still something to be going on with
                    1 => edit::make_song(&mut s).or(Ok(vec![])),
                    0 => edit::make_song(&mut s),
                };
                match made {
                    Ok(parts) if parts.is_empty() => {
                        self.edit(|x| *x = s);
                        let _ = self.update(Message::SetView(View::Arrange));
                        self.status =
                            "It's on the timeline now. Add another track, and it can be made a whole song".into();
                    }
                    Ok(parts) => {
                        self.edit(|x| *x = s);
                        self.selected.clear();
                        (self.open, self.part) = (None, None);
                        // (asked for on the Stage, it's for the parts to jump between there)
                        let stage = self.view == View::Stage;
                        if !stage {
                            let _ = self.update(Message::SetView(View::Arrange));
                        }
                        let _ = self.update(Message::ToStart);
                        let _ = self.update(Message::ZoomAll);
                        let next = if stage {
                            "Press one to play from there"
                        } else {
                            "Press Play, then move things about, or Undo"
                        };
                        let long = self.set.seconds(self.set.length()).round() as u64;
                        self.status = format!(
                            "Your song has {} parts and lasts {}:{:02}. {next}",
                            parts.len(),
                            long / 60,
                            long % 60
                        );
                    }
                    Err(why) => self.status = why.into(),
                }
            }
            Message::AddTempo => {
                // on the beat: it's where changes are said to be
                let at = self.playhead.round().max(1.0);
                let bpm = time::tempo_at(&self.set, at);
                self.edit(|s| {
                    s.tempo_changes.retain(|c| (c.beat - at).abs() > 1e-6);
                    s.tempo_changes.push(TempoChange { beat: at, bpm, smooth: false });
                    s.tempo_changes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                });
            }
            Message::TempoAt(i, beat, bpm) => {
                let Some(b) = time::beat_of(&self.set, &beat) else {
                    self.status = "Can't make that out: a place is a bar, such as 5, or a bar and a beat: 5.3".into();
                    return Task::none();
                };
                let Some(t) = a_tempo(&bpm) else {
                    self.status = NO_TEMPO.into();
                    return Task::none();
                };
                self.edit(|s| {
                    if let Some(c) = s.tempo_changes.get_mut(i) {
                        c.beat = b.max(0.0);
                        c.bpm = t;
                    }
                    s.tempo_changes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                });
            }
            Message::RemoveTempo(i) => self.edit(|s| {
                if i < s.tempo_changes.len() {
                    s.tempo_changes.remove(i);
                }
            }),
            Message::AddMeter => {
                let (bar, ..) = time::bar_of(&self.set, self.playhead);
                self.edit(|s| {
                    s.meters.retain(|m| m.bar != bar.max(1));
                    s.meters.push(MeterChange { bar: bar.max(1), num: 3, den: 4 });
                    s.meters.sort_by_key(|m| m.bar);
                });
            }
            Message::MeterAt(i, bar, num, den) => {
                let (Ok(bar), Ok(num), Ok(den)) =
                    (bar.trim().parse::<u32>(), num.trim().parse::<u32>(), den.trim().parse::<u32>())
                else {
                    self.status = "Can't make that out: these are whole numbers, such as bar 5, and 3 / 4".into();
                    return Task::none();
                };
                if bar == 0 || !(1..=32).contains(&num) {
                    self.status = "Can't do that: bars begin at 1, and have from 1 to 32 beats".into();
                    return Task::none();
                }
                if ![1, 2, 4, 8, 16].contains(&den) {
                    self.status = "Can't do that: the second number is 1, 2, 4, 8 or 16".into();
                    return Task::none();
                }
                self.edit(|s| {
                    if let Some(m) = s.meters.get_mut(i) {
                        *m = MeterChange { bar: bar - 1, num, den };
                    }
                    s.meters.sort_by_key(|m| m.bar);
                });
            }
            Message::RemoveMeter(i) => self.edit(|s| {
                if i < s.meters.len() {
                    s.meters.remove(i);
                }
            }),
            Message::BeatsPerBar(n) => {
                let (was, now) = (self.set.beats_per_bar.max(1), n.clamp(1, 16));
                if was == now {
                    return Task::none();
                }
                let any = self.set.tracks.iter().any(|t| !t.clips.is_empty() || !t.slots.is_empty());
                let mut fits = false;
                self.edit(|s| {
                    // (what's come ready-made, and is as it came, goes over to the new bars with them)
                    fits = crate::patterns::refit(s, was as f64, now as f64);
                    s.beats_per_bar = now;
                });
                let kept = "What was there was made for";
                self.status = match (any, fits) {
                    (false, _) => format!("There are {now} beats in a bar now"),
                    (_, true) if now == 3 => {
                        "Three beats in a bar now, and what was there has been made to fit. Ready-made parts have waltzes, too".into()
                    }
                    (_, true) => format!("{now} beats in a bar now, and what was there has been made to fit"),
                    _ => format!("{now} beats in a bar now. {kept} {was}, so it may not line up with the bars"),
                };
            }
            Message::SetName(n) => self.gesture(|s| s.name = n),
            Message::FadeOut => {
                if self.set.tracks.iter().all(|t| t.clips.is_empty()) {
                    self.status = "There's no song on the timeline to fade yet".into();
                    return Task::none();
                }
                let bars = edit::fade_out(&mut self.set.clone());
                self.edit(|s| {
                    edit::fade_out(s);
                });
                let said = format!(
                    "The last {bars} bars fade out: that's the line under Master. If the song gets longer, do this again"
                );
                let master = self.set.master.id;
                self.view = View::Arrange;
                self.track = Some(master);
                let task = self.update(Message::ShowLane(master, "Volume".into()));
                self.status = said;
                return task;
            }
            Message::ShiftSong(by) => {
                let seen = self.notes_seen();
                let mut song = self.set.clone();
                if self.song_key().is_none() {
                    self.status = "There are no notes in the song to move yet".into();
                } else if !edit::shift_song(&mut song, by) {
                    let end = if by > 0 { "high" } else { "low" };
                    self.status = format!("Some of the song's as {end} as notes go");
                } else {
                    self.edit(|s| *s = song);
                    if let Some((root, _)) = &mut self.scale {
                        *root = (*root as i32 + by).rem_euclid(12) as u8;
                    }
                    self.follow_notes(seen);
                    let way = if by > 0 { "higher" } else { "lower" };
                    let key = self.song_key_name().map(|k| format!(", in {k}")).unwrap_or_default();
                    let but = if edit::left_behind_key(&self.set) {
                        (self.tab, self.panel) = (Tab::Song, true);
                        ". “Recordings too” moves your singing with it"
                    } else {
                        ""
                    };
                    self.status = format!("The whole song's a little {way} now{key}{but}");
                }
            }
            Message::ShiftSung => {
                self.edit(edit::shift_sung);
                self.status = "The recordings are in the song's key now, at the same speed".into();
            }
            other => elsewhere(&other),
        }
        Task::none()
    }
}
