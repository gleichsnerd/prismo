// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! `prismo`            open the demo set
//! `prismo SET.json`   open a set
//! `prismo --bounce SET.json OUT.wav`   render a set to a WAV file, no window
//! `prismo --write-demo OUT.json`       write the demo set

use std::path::PathBuf;

use prismo_daw::audio;
use prismo_daw::model::Set;
use prismo_daw::ui::{App, style};

fn main() -> iced::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--bounce") {
        let (Some(input), Some(output)) = (args.get(1), args.get(2)) else {
            eprintln!("usage: prismo --bounce SET.json OUT.wav");
            std::process::exit(2);
        };
        let set = std::fs::read_to_string(input).map_err(|e| e.to_string()).and_then(|t| Set::from_json(&t));
        match set {
            Ok(set) => {
                let mut pool = prismo_daw::pool::Pool { rate: 48000.0, ..Default::default() };
                let base = std::path::Path::new(input).parent().map(|p| p.to_path_buf()).unwrap_or_default();
                for s in &set.sounds {
                    let p = std::path::PathBuf::from(&s.path);
                    let p = if p.is_absolute() { p } else { base.join(p) };
                    match prismo_daw::pool::load(&p, 48000.0) {
                        Ok(a) => {
                            pool.sounds.insert(s.id, std::sync::Arc::new(a));
                        }
                        Err(e) => eprintln!("prismo: {}: {e}", p.display()),
                    }
                }
                let a = audio::bounce(&set, &pool, 48000.0, 2.0);
                if let Err(e) = std::fs::write(output, audio::wav(&a, 48000)) {
                    eprintln!("prismo: {output}: {e}");
                    std::process::exit(1);
                }
                println!("{output}: {:.2} s", a.len() as f64 / 96000.0);
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("prismo: {input}: {e}");
                std::process::exit(1);
            }
        }
    }
    if args.first().map(String::as_str) == Some("--write-demo") {
        let out = args.get(1).map(String::as_str).unwrap_or("first-light.json");
        std::fs::write(out, Set::demo().to_json()).expect("writing the demo set");
        return Ok(());
    }
    if args.first().map(String::as_str).is_some_and(|a| a == "-h" || a == "--help") {
        println!("prismo [SET.json]\nprismo --bounce SET.json OUT.wav\nprismo --write-demo OUT.json");
        return Ok(());
    }
    let (set, path) = match args.first() {
        Some(p) => match std::fs::read_to_string(p).map_err(|e| e.to_string()).and_then(|t| Set::from_json(&t)) {
            Ok(s) => (s, Some(PathBuf::from(p))),
            Err(e) => {
                eprintln!("prismo: {p}: {e}");
                std::process::exit(1);
            }
        },
        None => (Set::demo(), None),
    };
    prismo_daw::clap_host::set_main_thread();
    let boot = move || {
        let mut app = App::new(set.clone(), path.clone(), true);
        let (id, open) = iced::window::open(iced::window::Settings {
            size: iced::Size::new(1480.0, 940.0),
            min_size: Some(iced::Size::new(1100.0, 700.0)),
            ..Default::default()
        });
        app.main = Some(id);
        let task = app.boot();
        (app, iced::Task::batch([open.discard(), task]))
    };
    let mut app = iced::daemon(boot, App::update, App::view_window)
        .title(App::title_window)
        .subscription(App::subscription)
        .theme(|a: &App, _| a.theme())
        .default_font(style::SANS)
        .antialiasing(false);
    for f in style::FONTS {
        app = app.font(f);
    }
    app.run()
}
