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
            Message::Size(x) => self.set_word_size(x),
            Message::XyTarget(y, name) => self.set_xy_target(y, name),
            Message::XyMove(x, y) => self.move_xy(x, y),
            Message::DrumView => self.drum_grid = !self.drum_grid,
            Message::AllDrums(on) => self.all_drums = on,
            Message::HomeClose => self.home = false,
            Message::ShowHome => self.home = true,
            Message::Paper(on) => self.set_light_theme(on),
            Message::AllFx(on) => self.all_fx = on,
            Message::InstGroup(g) => self.inst_group = g,
            Message::ParamFilter(f) => self.filter = f,
            Message::Zoom { factor, anchor } => self.zoom_by(factor, anchor),
            Message::Scroll(d) => self.scroll = (self.scroll + d).max(0.0),
            Message::SetView(v) => return self.set_view(v),
            Message::SetTab(t) => return self.set_tab(t),
            Message::TogglePanel => self.panel = !self.panel,
            Message::Close(Close::Ask) => return self.close_or_ask(),
            Message::Close(Close::Stay) => (self.closing, self.leaving) = (None, None),
            Message::Close(Close::Save) => {
                self.closing = Some(true);
                let save = self.update(Message::Save);
                return Task::batch([save, self.close_if_saved()]);
            }
            Message::Close(Close::Lose) => return self.close_without_saving(),
            Message::Newer(false) => self.newer = None,
            Message::Newer(true) => return self.reload_newer(),
            Message::MoreTracks(on) => self.more_tracks = on,
            Message::MoreSetup(on) => self.show_more_setup(on),
            Message::FullScreen => return self.toggle_full_screen(),
            Message::Scale(s) => self.round.scale = s,
            Message::ZoomAll => self.zoom_to_song(),
            Message::WindowClosed(id) => return self.window_closed(id),
            other => elsewhere(&other),
        }
        Task::none()
    }

    fn reload_newer(&mut self) -> Task<Message> {
        let Some(p) = self.newer.take() else { return Task::none() };
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| Set::from_json(&t)) {
            Ok(s) => {
                self.edit(|x| *x = s);
                self.dirty = true;
                self.after_history();
                self.status = "That's how it was last. Save to keep it, or Undo to go back".into();
                self.bring_back_takes();
                return self.load_sounds();
            }
            Err(e) => self.status = format!("Couldn't open the backup: {e}"),
        }
        Task::none()
    }

    fn close_without_saving(&mut self) -> Task<Message> {
        // One that was never saved is kept aside even so, in case that was a slip.
        match self.path.clone() {
            Some(p) => drop_backup(&backup_of(&p)),
            None => {
                let _ = self.update(Message::Autosave);
                // Set aside: it wasn't lost, so it isn't what's shown first next time.
                if self.kept && !matches!(self.leaving.as_deref(), Some(Message::RestoreAutosave)) {
                    let _ = std::fs::rename(backup_of_new(), backup_before());
                    self.kept = false;
                }
            }
        }
        self.close_now()
    }

    fn close_or_ask(&mut self) -> Task<Message> {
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
        Task::none()
    }

    fn set_word_size(&mut self, x: f32) {
        self.big = x;
        self.fit_size();
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(data_dir().join("size"), x.to_string());
        if self.scale_window(self.main) + 0.01 < x {
            self.status = "That's as big as fits. Make the window bigger for more".into();
        }
    }

    fn set_xy_target(&mut self, y: bool, name: String) {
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

    fn move_xy(&mut self, x: f32, y: f32) {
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

    fn set_light_theme(&mut self, on: bool) {
        style::set_paper(on);
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(data_dir().join("look"), if on { "paper" } else { "dark" });
    }

    fn zoom_by(&mut self, factor: f32, anchor: f64) {
        let z = (self.zoom * factor).clamp(2.0, 400.0);
        let x = (anchor - self.scroll) * self.zoom as f64;
        self.zoom = z;
        self.scroll = (anchor - x / z as f64).max(0.0);
    }

    fn set_view(&mut self, v: View) -> Task<Message> {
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
        // In a short window there isn't room for the panel as well as something to play with.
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

        Task::none()
    }

    fn set_tab(&mut self, t: Tab) -> Task<Message> {
        if (t, self.tab, self.panel) == (Tab::Setup, Tab::Setup, true) && self.output.is_none() {
            // That's what "No sound. Fix it" comes to, and it's here that it's fixed.
            return self.update(Message::AudioLook);
        }
        if t == Tab::Browse && !(self.tab == t && self.panel) {
            self.sort_tunes(false);
        }
        self.tab = t;
        self.panel = true;
        // One that's chosen is the one that's meant.
        if t == Tab::Editor && self.open_clip().is_none() && !self.recording {
            let chosen = self.selected.iter().copied().find(|c| self.set.clip(*c).is_some());
            if let Some(c) = chosen {
                return self.update(Message::OpenClip(c));
            }
        }

        Task::none()
    }

    fn show_more_setup(&mut self, on: bool) {
        self.more_setup = on;
        self.panel = true;
        self.tab = Tab::Setup;
    }

    fn toggle_full_screen(&mut self) -> Task<Message> {
        self.status = format!("{} goes between full screen and a window", tips::keys("F11"));
        let Some(id) = self.main else { return Task::none() };
        // The system has ways of its own in and out of it, so the window's asked how it is.
        iced::window::mode(id).then(move |now| {
            use iced::window::Mode;
            let to = if now == Mode::Fullscreen { Mode::Windowed } else { Mode::Fullscreen };
            iced::window::set_mode(id, to)
        })
    }

    fn zoom_to_song(&mut self) {
        let wide = (self.size.0 - arrange::HEADER - 40.0).max(100.0);
        self.zoom = (wide / self.set.length().max(4.0) as f32).clamp(2.0, 400.0);
        self.scroll = 0.0;
    }

    fn window_closed(&mut self, id: iced::window::Id) -> Task<Message> {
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

        Task::none()
    }
}
