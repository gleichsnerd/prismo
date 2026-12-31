// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! `prismo` opens the start screen, and `prismo SONG.prismo` a song. What it does without a window is in
//! `commands.rs`.

mod commands;

use std::path::{Path, PathBuf};

use prismo_daw::model::Set;
use prismo_daw::ui::{self, App, Message, style};

fn main() -> iced::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(done) = commands::run(&args) {
        if let Err(e) = done {
            fail(&e);
        }
        return Ok(());
    }
    let start = Start::from(args.first());
    ui::load_look();
    ui::load_sandbox();
    prismo_daw::clap_host::set_main_thread();
    let mut app = iced::daemon(move || start.open(), App::update, App::view_window)
        .title(App::title_window)
        .subscription(App::subscription)
        .theme(|a: &App, _| a.theme())
        .scale_factor(|a: &App, id| a.scale_window(Some(id)))
        .default_font(style::SANS)
        .antialiasing(smooth());
    for font in style::FONTS {
        app = app.font(font);
    }
    app.run()
}

fn fail(why: &str) -> ! {
    eprintln!("prismo: {why}");
    std::process::exit(1)
}

/// What to begin with.
struct Start {
    set: Set,
    /// Where it's saved.
    path: Option<PathBuf>,
    /// The start screen first.
    home: bool,
    /// Another kind of file, for the window to open once there is one.
    then: Option<PathBuf>,
}

impl Start {
    fn from(file: Option<&String>) -> Start {
        let nothing = Start { set: Set::demo(), path: None, home: false, then: None };
        let Some(file) = file else {
            return Start { home: std::env::var_os("PRISMO_PLUGIN").is_none(), ..nothing };
        };
        let path = PathBuf::from(file);
        if file.ends_with(".prismo") || file.ends_with(".json") {
            return match commands::open(file) {
                Ok(set) => Start { set, path: Some(path), ..nothing },
                // The window says what's wrong too, where it can be read.
                Err(e) => {
                    eprintln!("prismo: {e}");
                    Start { then: Some(path), ..nothing }
                }
            };
        }
        if !path.is_file() {
            fail(&format!("{file}: there's no such file"));
        }
        // A script has a project to itself, as from the start screen, and so has a sound.
        Start { home: is_script(&path) || ui::for_a_song(&path), then: Some(path), ..nothing }
    }

    fn open(&self) -> (App, iced::Task<Message>) {
        prismo_daw::opened::listen();
        let mut app = App::new(self.set.clone(), self.path.clone(), true);
        app.load_size();
        // Iced opens a window as much bigger as what's in it: this one's to be the size it says.
        let by = app.scale_window(None);
        let (id, open) = iced::window::open(iced::window::Settings {
            size: iced::Size::new(1480.0 / by, 940.0 / by),
            min_size: Some(iced::Size::new(1100.0, 700.0)),
            // Windows wants a screen reader's ear put to a window before it's seen: `ReaderReady`
            visible: !cfg!(windows),
            // It asks first, if something isn't saved.
            exit_on_close_request: false,
            ..Default::default()
        });
        app.main = Some(id);
        app.home = self.home;
        // Only on the way to the start screen: a song that's asked for is there at once.
        app.splash = (self.home && self.then.is_none()).then(Default::default);
        let boot = app.boot();
        let then = self.then.clone().map_or(iced::Task::none(), |p| iced::Task::done(Message::OpenPath(p)));
        (app, iced::Task::batch([open.discard(), boot, then]))
    }
}

fn is_script(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "wish")
}

/// Smooth lines, but not where OpenGL might be what draws them: there, iced loses all but the last
/// picture on a page when it smooths. Only Linux ever comes to that.
fn smooth() -> bool {
    match std::env::var("PRISMO_SMOOTH").as_deref() {
        Ok("0") => false,
        Ok(_) => true,
        Err(_) => cfg!(not(target_os = "linux")),
    }
}
