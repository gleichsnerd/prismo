// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! How the windows are: their size, what's shown in them, and how near.

use super::super::*;
use super::elsewhere;

impl App {
    pub(super) fn windows_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::LanesScrolled(y) => self.lanes_y = y,
            Message::Resizing(id) => return iced::window::size(id).map(Message::Resized),
            Message::Resized(s) => {
                self.window = (s.width, s.height);
                self.fit_size();
            }
            Message::Size(x) => {
                self.big = x;
                self.fit_size();
                let _ = std::fs::create_dir_all(data_dir());
                let _ = std::fs::write(data_dir().join("size"), x.to_string());
                if self.scale_window(self.main) + 0.01 < x {
                    self.status = "That's as big as fits. Make the window bigger for more".into();
                }
            }
            Message::XyTarget(y, name) => {
                if let Some(id) = self.track
                    && let Some(t) = self.set.track(id)
                    && let Some((_, g)) = arrange::lane_targets(&self.set, t).into_iter().find(|(n, _)| *n == name)
                {
                    if y {
                        self.xy.1 = Some((id, g));
                    } else {
                        self.xy.0 = Some((id, g));
                    }
                }
            }
            Message::XyMove(x, y) => {
                if self.gesture.is_none() {
                    self.gesture = Some(self.set.clone());
                    self.gesture_name = "X/Y pad".into();
                }
                for (axis, v) in [(self.xy.0.clone(), x), (self.xy.1.clone(), y)] {
                    let Some((track, target)) = axis else { continue };
                    let Some((_, range, _)) = self.set.track(track).and_then(|t| plan::range_of(t, &target)) else {
                        continue;
                    };
                    let value = range.moved(range.min, v);
                    self.set_control(track, &target, value);
                    self.write_auto(track, target, value);
                }
                self.dirty = true;
                self.sync();
            }
            Message::DrumView => self.drum_grid = !self.drum_grid,
            Message::AllDrums(on) => self.all_drums = on,
            Message::HomeClose => self.home = false,
            Message::ShowHome => self.home = true,
            Message::Paper(on) => {
                style::set_paper(on);
                let _ = std::fs::create_dir_all(data_dir());
                let _ = std::fs::write(data_dir().join("look"), if on { "paper" } else { "dark" });
            }
            Message::AllFx(on) => self.all_fx = on,
            Message::InstGroup(g) => self.inst_group = g,
            Message::ParamFilter(f) => self.filter = f,
            Message::Zoom { factor, anchor } => {
                let z = (self.zoom * factor).clamp(2.0, 400.0);
                let x = (anchor - self.scroll) * self.zoom as f64;
                self.zoom = z;
                self.scroll = (anchor - x / z as f64).max(0.0);
            }
            Message::Scroll(d) => self.scroll = (self.scroll + d).max(0.0),
            Message::SetView(v) => {
                let new = self.view != v;
                if new && self.off_stage.take() == Some(true) {
                    self.panel = true;
                }
                match (self.view == View::Studio, v == View::Studio) {
                    (true, false) => self.leave_studio(),
                    (false, true) => self.enter_studio(),
                    _ => {}
                }
                self.view = v;
                // (in a short window there isn't room for the panel as well as something to play with)
                if new && v == View::Stage && self.size.1 < 800.0 {
                    self.off_stage = Some(self.panel);
                    self.panel = false;
                }
                if v == View::Stage && self.xy == (None, None) {
                    self.xy = self.pad_to_start();
                }
                if new {
                    return self.show_chosen();
                }
            }
            Message::SetTab(t) => {
                if (t, self.tab, self.panel) == (Tab::Setup, Tab::Setup, true) && self.output.is_none() {
                    // (that's what "No sound. Fix it" comes to, and it's here that it's fixed)
                    return self.update(Message::AudioLook);
                }
                if t == Tab::Browse && !(self.tab == t && self.panel) {
                    self.sort_tunes(false);
                }
                self.tab = t;
                self.panel = true;
                // (one that's chosen is the one that's meant)
                if t == Tab::Editor && self.open_clip().is_none() && !self.recording {
                    let chosen = self.selected.iter().copied().find(|c| self.set.clip(*c).is_some());
                    if let Some(c) = chosen {
                        return self.update(Message::OpenClip(c));
                    }
                }
            }
            Message::TogglePanel => self.panel = !self.panel,
            Message::Close(Close::Ask) => {
                self.leaving = None;
                if self.recording {
                    self.finish_recording();
                    self.recording = false;
                    self.launcher.began = None;
                }
                if !self.dirty {
                    return self.close_now();
                }
                self.closing = Some(false);
            }
            Message::Close(Close::Stay) => (self.closing, self.leaving) = (None, None),
            Message::Close(Close::Save) => {
                self.closing = Some(true);
                let save = self.update(Message::Save);
                return Task::batch([save, self.close_if_saved()]);
            }
            Message::Close(Close::Lose) => {
                // (one that was never saved is kept aside even so, in case that was a slip)
                match self.path.clone() {
                    Some(p) => drop_backup(&backup_of(&p)),
                    None => {
                        let _ = self.update(Message::Autosave);
                        // (set aside: it wasn't lost, so it isn't what's shown first next time)
                        if self.kept && !matches!(self.leaving.as_deref(), Some(Message::RestoreAutosave)) {
                            let _ = std::fs::rename(backup_of_new(), backup_before());
                            self.kept = false;
                        }
                    }
                }
                return self.close_now();
            }
            Message::Newer(false) => self.newer = None,
            Message::Newer(true) => {
                let Some(p) = self.newer.take() else { return Task::none() };
                match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| Set::from_json(&t)) {
                    Ok(s) => {
                        self.edit(|x| *x = s);
                        self.dirty = true;
                        self.after_history();
                        self.status = "That's how it was last. Save to keep it, or Undo to go back".into();
                        return self.load_sounds();
                    }
                    Err(e) => self.status = format!("Couldn't open the backup: {e}"),
                }
            }
            Message::MoreTracks(on) => self.more_tracks = on,
            Message::MoreSetup(on) => {
                self.more_setup = on;
                self.panel = true;
                self.tab = Tab::Setup;
            }
            Message::FullScreen => {
                self.status = format!("{} goes between full screen and a window", tips::keys("F11"));
                let Some(id) = self.main else { return Task::none() };
                // (the system has ways of its own in and out of it, so the window's asked how it is)
                return iced::window::mode(id).then(move |now| {
                    use iced::window::Mode;
                    let to = if now == Mode::Fullscreen { Mode::Windowed } else { Mode::Fullscreen };
                    iced::window::set_mode(id, to)
                });
            }
            Message::Scale(s) => self.round.scale = s,
            Message::ZoomAll => {
                let wide = (self.size.0 - arrange::HEADER - 40.0).max(100.0);
                self.zoom = (wide / self.set.length().max(4.0) as f32).clamp(2.0, 400.0);
                self.scroll = 0.0;
            }
            Message::WindowClosed(id) => {
                if Some(id) == self.main {
                    return iced::exit();
                }
                if Some(id) == self.screen.window {
                    self.screen.window = None;
                }
                if let Some(owner) = self.windows.remove(&id)
                    && let Some(p) = self.plugins.get(&owner)
                {
                    p.close_gui();
                }
            }
            other => elsewhere(&other),
        }
        Task::none()
    }
}
