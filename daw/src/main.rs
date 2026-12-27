// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! `prismo`            open the demo set
//! `prismo SONG.prismo`   open a set
//! `prismo --bounce SONG.prismo OUT.wav`   render a set to a WAV file, no window
//! `prismo --write-demo OUT.prismo`       write the demo set
//! `prismo --wish SONG.wish OUT.wav`     run a Wish script into a set and bounce it

use std::path::PathBuf;

use prismo_daw::audio;
use prismo_daw::model::Set;
use prismo_daw::ui::{App, style};

fn main() -> iced::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--bounce") {
        let (Some(input), Some(output)) = (args.get(1), args.get(2)) else {
            eprintln!("usage: prismo --bounce SONG.prismo OUT.wav|.flac|.mp3|.ogg [--lufs N]");
            std::process::exit(2);
        };
        let set = std::fs::read_to_string(input).map_err(|e| e.to_string()).and_then(|t| Set::from_json(&t));
        match set {
            Ok(set) => {
                let mut pool = prismo_daw::pool::Pool { rate: 48000.0, ..Default::default() };
                let base = std::path::Path::new(input).parent().map(|p| p.to_path_buf()).unwrap_or_default();
                let mut set = set;
                for n in prismo_daw::mine::locate(&mut set, &base) {
                    eprintln!("prismo: the recording {n} plays couldn't be found");
                }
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
                set.settle(|id| pool.sounds.get(&id).map(|a| a.frames as f64 / pool.rate));
                // The format by the file's extension (.wav is 32-bit float); --lufs N to bring it there.
                use prismo_daw::export::{Format, Options};
                let format = match std::path::Path::new(output).extension().and_then(|e| e.to_str()) {
                    Some("flac") => Format::Flac24,
                    Some("mp3") => Format::Mp3(320),
                    Some("ogg") => Format::Ogg(8),
                    _ => Format::WavFloat,
                };
                let lufs =
                    args.iter().position(|a| a == "--lufs").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok());
                let o = Options { format, lufs, ..Options::default() };
                let (a, _) = prismo_daw::export::render(&set, &pool, &o);
                if let Err(e) = prismo_daw::export::encode(&a, &o)
                    .and_then(|b| std::fs::write(output, b).map_err(|e| e.to_string()))
                {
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
    if args.first().map(String::as_str) == Some("--wish") {
        // Run a Wish script into a new set: its calls build it, its loops are baked over
        // --beats (32); then bounce it (out.wav) or save the set (out.prismo).
        let Some(input) = args.get(1) else {
            eprintln!("usage: prismo --wish SONG.wish [OUT.wav|OUT.prismo] [--beats N]");
            std::process::exit(2);
        };
        let beats = args
            .iter()
            .position(|a| a == "--beats")
            .and_then(|i| args.get(i + 1))
            .and_then(|b| b.parse().ok())
            .unwrap_or(32.0);
        let src = std::fs::read_to_string(input).unwrap_or_else(|e| {
            eprintln!("prismo: {input}: {e}");
            std::process::exit(1)
        });
        let mut set = Set {
            name: std::path::Path::new(input).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            ..Set::default()
        };
        match prismo_daw::script::bake(&mut set, &src, 0.0, beats) {
            Ok(log) => {
                for l in log {
                    println!("{l}");
                }
            }
            Err(e) => {
                eprintln!("prismo: {input}: {e}");
                std::process::exit(1);
            }
        }
        set.script = src;
        match args.get(2).filter(|a| !a.starts_with("--")) {
            Some(out) if out.ends_with(".prismo") || out.ends_with(".json") => {
                std::fs::write(out, set.to_json()).expect("writing the set");
                println!("{out}: {} tracks", set.tracks.len());
            }
            Some(out) => {
                let pool = prismo_daw::pool::Pool { rate: 48000.0, ..Default::default() };
                let a = audio::bounce(&set, &pool, 48000.0, 2.0);
                std::fs::write(out, audio::wav(&a, 48000)).expect("writing the file");
                println!("{out}: {:.2} s", a.len() as f64 / 96000.0);
            }
            None => println!("{}", set.to_json()),
        }
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--library") {
        // Make Prismo's own sounds in a folder.
        let Some(dir) = args.get(1).map(PathBuf::from) else {
            eprintln!("usage: prismo --library FOLDER");
            std::process::exit(2);
        };
        match prismo_daw::library::make(&dir, &Default::default()) {
            Ok(n) => println!("{}: {n} sounds made", dir.display()),
            Err(e) => {
                eprintln!("prismo: {}: {e}", dir.display());
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--write-demo") {
        let out = args.get(1).map(String::as_str).unwrap_or("first-light.prismo");
        std::fs::write(out, Set::demo().to_json()).expect("writing the demo set");
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--plugin-host") {
        prismo_daw::sandbox::host_main(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("--plugins") {
        // What a plugin file offers, or every plugin in the usual folders.
        let list = match args.get(1) {
            Some(f) => prismo_daw::clap_host::list(std::path::Path::new(f)).unwrap_or_else(|e| {
                eprintln!("prismo: {f}: {e}");
                std::process::exit(1);
            }),
            None => prismo_daw::ui::scan_safely(),
        };
        for i in list {
            println!(
                "{}#{}\t{}\t{}{}",
                i.path.display(),
                i.id,
                i.name,
                i.vendor,
                if i.instrument { "\tinstrument" } else { "" }
            );
        }
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--convert") {
        // A set to or from DAWproject, by the files' extensions.
        let (Some(input), Some(output)) = (args.get(1), args.get(2)) else {
            eprintln!(
                "prismo --convert IN.prismo|IN.als|IN.dawproject OUT.dawproject|OUT.prismo\nprismo --plugins [PLUGIN.clap|PLUGIN.vst3]"
            );
            std::process::exit(2);
        };
        let inp = PathBuf::from(input);
        let out = PathBuf::from(output);
        let is_dp = |p: &PathBuf| p.extension().is_some_and(|e| e == "dawproject");
        let set = if is_dp(&inp) {
            let into = out.with_extension("").with_file_name(format!(
                "{} audio",
                out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
            ));
            std::fs::read(&inp).map_err(|e| e.to_string()).and_then(|b| prismo_daw::dawproject::import(&b, &into))
        } else if inp.extension().is_some_and(|e| e == "als") {
            prismo_daw::als::open(&inp).map(|(s, left)| {
                left.iter().for_each(|l| eprintln!("couldn't bring over: {l}"));
                s
            })
        } else {
            std::fs::read_to_string(&inp).map_err(|e| e.to_string()).and_then(|t| Set::from_json(&t))
        };
        let set = set.unwrap_or_else(|e| {
            eprintln!("prismo: {input}: {e}");
            std::process::exit(1);
        });
        let written = if is_dp(&out) {
            prismo_daw::dawproject::export(&set, inp.parent())
                .and_then(|b| std::fs::write(&out, b).map_err(|e| e.to_string()))
        } else {
            std::fs::write(&out, set.to_json()).map_err(|e| e.to_string())
        };
        if let Err(e) = written {
            eprintln!("prismo: {output}: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if args.first().map(String::as_str).is_some_and(|a| a == "-h" || a == "--help") {
        println!(
            "prismo [SONG.prismo|SONG.wish|SET.als|SONG.dawproject|SOUND.wav|NOTES.mid]\nprismo --bounce SONG.prismo OUT.wav|.flac|.mp3|.ogg [--lufs N]\nprismo --wish SONG.wish [OUT.wav|OUT.prismo] [--beats N]\nprismo --library FOLDER\nprismo --write-demo OUT.prismo\nprismo --convert IN.prismo|IN.als|IN.dawproject OUT.dawproject|OUT.prismo\nprismo --plugins [PLUGIN.clap|PLUGIN.vst3]"
        );
        return Ok(());
    }
    // Started without a set: the start screen first.
    let home = args.first().is_none() && std::env::var_os("PRISMO_PLUGIN").is_none();
    // Another kind of file is opened by the window, once there is one.
    let ours = |p: &str| p.ends_with(".prismo") || p.ends_with(".json");
    let mut first = args.first().filter(|p| !ours(p)).map(PathBuf::from);
    if let Some(p) = first.as_ref().filter(|p| !p.is_file()) {
        eprintln!("prismo: {}: there's no such file", p.display());
        std::process::exit(1);
    }
    // A script has a project to itself, as from the start screen, and so has a sound.
    let own = |p: &PathBuf| p.extension().is_some_and(|e| e == "wish") || prismo_daw::ui::for_a_song(p);
    let home = home || first.as_ref().is_some_and(own);
    let (set, path) = match args.first().filter(|p| ours(p)) {
        Some(p) => match std::fs::read_to_string(p).map_err(|e| e.to_string()).and_then(|t| Set::from_json(&t)) {
            Ok(s) => (s, Some(PathBuf::from(p))),
            // Said in the window, where it can be read.
            Err(e) => {
                eprintln!("prismo: {p}: {e}");
                first = Some(PathBuf::from(p));
                (Set::demo(), None)
            }
        },
        None => (Set::demo(), None),
    };
    prismo_daw::ui::load_look();
    prismo_daw::ui::load_sandbox();
    prismo_daw::clap_host::set_main_thread();
    let boot = move || {
        prismo_daw::opened::listen();
        let mut app = App::new(set.clone(), path.clone(), true);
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
        app.home = home;
        let task = app.boot();
        let first =
            first.clone().map_or(iced::Task::none(), |p| iced::Task::done(prismo_daw::ui::Message::OpenPath(p)));
        (app, iced::Task::batch([open.discard(), task, first]))
    };
    // Smooth lines, but not where OpenGL might be what draws them: there, iced loses all but the
    // last picture on a page when it smooths. Only Linux ever comes to that.
    let smooth = match std::env::var("PRISMO_SMOOTH").as_deref() {
        Ok("0") => false,
        Ok(_) => true,
        Err(_) => cfg!(not(target_os = "linux")),
    };
    let mut app = iced::daemon(boot, App::update, App::view_window)
        .title(App::title_window)
        .subscription(App::subscription)
        .theme(|a: &App, _| a.theme())
        .scale_factor(|a: &App, id| a.scale_window(Some(id)))
        .default_font(style::SANS)
        .antialiasing(smooth);
    for f in style::FONTS {
        app = app.font(f);
    }
    app.run()
}
