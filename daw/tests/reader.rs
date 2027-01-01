// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Prismo without a mouse, and without seeing it: every control has a name, Tab gets to all of
//! them, and what's done that way is what a press would have done.

use iced::Point;
use iced::advanced::renderer::Headless;
use iced::advanced::widget::operation::{Operation, Outcome, black_box};
use iced_test::runtime::{UserInterface, user_interface::Cache};
use prismo_daw::model::{Instrument, Kind, Set};
use prismo_daw::ui::keys::Act;
use prismo_daw::ui::say::{self, Ask, Node, Role};
use prismo_daw::ui::{App, Message, Tab, View};

fn through<T>(app: &App, op: impl Operation<T>) -> T {
    through_at(app, iced::Size::new(1480.0, 940.0), op)
}

fn through_at<T>(app: &App, size: iced::Size, mut op: impl Operation<T>) -> T {
    let mut renderer = iced_test::futures::futures::executor::block_on(<iced::Renderer as Headless>::new(
        prismo_daw::ui::style::SANS,
        13.0.into(),
        Some("tiny-skia"),
    ))
    .expect("a renderer");
    let mut ui = UserInterface::build(app.view(), size, Cache::new(), &mut renderer);
    ui.operate(&renderer, &mut black_box(&mut op));
    match op.finish() {
        Outcome::Some(t) => t,
        _ => panic!("it came back with nothing"),
    }
}

/// Words are as wide as they are in the window: without its own fonts, others are measured in their place.
fn own_fonts() {
    let settings = iced::Settings {
        fonts: prismo_daw::ui::style::FONTS.iter().map(|f| (*f).into()).collect(),
        default_font: prismo_daw::ui::style::SANS,
        ..Default::default()
    };
    drop(iced_test::simulator::Simulator::<Message>::with_settings(settings, iced::widget::Space::new()));
}

fn look(app: &App) -> Vec<Node> {
    through(app, say::look())
}

/// Ask something of a control by its name, in the group of that name if one's given, and do it.
fn ask(app: &mut App, group: &str, name: &str, a: Ask) {
    let all = look(app);
    let inside = |n: &Node| {
        let mut g = n.group;
        while let Some(i) = g {
            if all[i].name == group {
                return true;
            }
            g = all[i].group;
        }
        group.is_empty()
    };
    let n = all.iter().find(|n| n.name == name && n.does() && inside(n)).unwrap_or_else(|| panic!("no {name}"));
    let v = through(app, say::ask(n.key, a));
    let _ = app.update(Message::Seen(all.clone()));
    let _ = app.update(Message::Answered(n.name.clone(), a, v));
}

fn key(app: &mut App, k: &str) {
    let _ = app.update(Message::Key(k.into()));
    let _ = app.update(Message::Seen(look(app)));
}

/// Every page there is, with something on each.
fn pages() -> Vec<(String, App)> {
    // Files of their own, with a song in the recent ones, whatever else has been run here.
    static OWN: std::sync::Once = std::sync::Once::new();
    OWN.call_once(|| {
        let dir = std::env::temp_dir().join(format!("prismo-reader-{}", std::process::id()));
        let song = dir.join("A song of mine.prismo");
        std::fs::create_dir_all(dir.join("prismo")).unwrap();
        std::fs::write(&song, Set::demo().to_json()).unwrap();
        std::fs::write(dir.join("prismo/recent.json"), serde_json::to_string(&[song]).unwrap()).unwrap();
        // Before anything has read it: every test makes its pages first.
        unsafe { std::env::set_var("XDG_DATA_HOME", dir) };
    });
    let mut out = vec![];
    let mut add = |name: &str, f: &dyn Fn(&mut App)| {
        let mut app = App::new(Set::demo(), None, false);
        app.track = Some(app.set.tracks[0].id);
        f(&mut app);
        out.push((name.to_string(), app));
    };
    add("start", &|a| a.home = true);
    for v in [View::Arrange, View::Clips, View::Mixer, View::Stage, View::Score, View::Studio] {
        add(&format!("{v:?}"), &move |a| {
            let _ = a.update(Message::SetView(v));
        });
    }
    for t in [Tab::Browse, Tab::Devices, Tab::Song, Tab::Script, Tab::Setup, Tab::History] {
        add(&format!("{t:?}"), &move |a| {
            let _ = a.update(Message::SetTab(t));
            if t == Tab::Setup {
                let _ = a.update(Message::MoreSetup(true));
            }
        });
    }
    add("clip", &|a| {
        let c = a.set.tracks[0].clips[0].id;
        let _ = a.update(Message::OpenClip(c));
    });
    add("effects", &|a| {
        let t = a.set.tracks[0].id;
        for d in prismo_daw::devices::all() {
            a.set.add_device(t, d.kind);
        }
        let _ = a.update(Message::SetTab(Tab::Devices));
        let _ = a.update(Message::AddMod(t, false));
    });
    add("an effect's two settings", &|a| {
        let t = a.set.tracks[0].id;
        let d = a.set.add_device(t, "delay").unwrap();
        for m in [Message::Compare(d), Message::DeviceParam(d, 0, 0.9), Message::Released] {
            let _ = a.update(m);
        }
    });
    add("song's changes", &|a| {
        let _ = a.update(Message::SetTab(Tab::Song));
        let _ = a.update(Message::AddMeter);
        let _ = a.update(Message::SnapshotTake);
    });
    add("export", &|a| {
        let _ = a.update(Message::ExportOpen);
        let _ = a.update(Message::ExportMore);
    });
    add("finder", &|a| {
        let _ = a.update(Message::OpenPalette);
    });
    add("help", &|a| {
        let _ = a.update(Message::Help(Some(0)));
    });
    out
}

#[test]
fn everything_has_a_name() {
    let mut bad = vec![];
    let mut kinds = std::collections::HashMap::new();
    for (page, app) in places().into_iter().map(|(n, make)| (n, make())) {
        let all = look(&app);
        bad.extend(say::nameless().into_iter().map(|n| format!("{page}: {n}")));
        // The finder's own list and the start screen have few, and the rest have plenty.
        let does = all.iter().filter(|n| n.does()).count();
        assert!(does >= 2, "{page}: {does} things to do");
        let mut keys: Vec<u64> = all.iter().map(|n| n.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), all.len(), "{page}: two controls can't be told apart");
        for n in &all {
            *kinds.entry(n.role).or_insert(0) += 1;
            if n.does() && n.name.chars().count() < 2 && n.name != "Q" {
                bad.push(format!("{page}: only called {:?} ({:?}, {})", n.name, n.role, n.about));
            }
        }
        // What a reader's told is a whole tree: the tree's own check says so.
        let told = prismo_daw::reader::tree(&all, all.iter().find(|n| n.does()).map(|n| n.key), "Ready", 2.0);
        let _ = accesskit_consumer::Tree::new(told, true);
    }
    bad.sort();
    bad.dedup();
    assert!(bad.is_empty(), "{} without a name:\n{}", bad.len(), bad.join("\n"));
    for r in [Role::Button, Role::Slider, Role::Choice, Role::Field, Role::Editor, Role::Item, Role::Dialog] {
        assert!(kinds.contains_key(&r), "{r:?}");
    }
}

#[test]
fn a_song_without_a_mouse() {
    let mut app = App::new(Set::demo(), None, false);
    // Tab hides the panel, until F6 has it go round.
    key(&mut app, "F6");
    assert!(app.round.on);
    let all = look(&app);
    let does = all.iter().filter(|n| n.does()).count();
    let mut been = std::collections::HashSet::new();
    for _ in 0..does {
        key(&mut app, "Tab");
        been.insert(app.round.at.expect("it's somewhere"));
    }
    assert_eq!(been.len(), does, "round to every control, and none twice");
    let at = app.round.at;
    key(&mut app, "Tab");
    key(&mut app, "Shift+Tab");
    assert_eq!(app.round.at, at);
    key(&mut app, "Escape");
    assert!(!app.round.on);

    // A fader, a button that stays, and a list, by name.
    let bass = app.set.tracks.iter().position(|t| t.name == "Bass").unwrap();
    let was = app.set.tracks[bass].volume;
    ask(&mut app, "Track Bass", "Volume", Ask::Step(-1.0));
    assert!(app.set.tracks[bass].volume < was);
    ask(&mut app, "Track Bass", "Volume", Ask::Set(-12.0));
    assert_eq!(app.set.tracks[bass].volume, -12.0);
    let mute = look(&app).into_iter().find(|n| n.name.starts_with("Mute")).unwrap();
    ask(&mut app, "Track Bass", &mute.name, Ask::Press);
    assert!(app.set.tracks[bass].mute);
    // A list opens as one that can be searched, and picking from it does what it says.
    ask(&mut app, "Track Bass", "Sound", Ask::Options);
    assert_eq!(app.offer.as_ref().unwrap().0, "Sound");
    let dialog = look(&app);
    assert_eq!((dialog[0].role, dialog[0].name.as_str()), (Role::Dialog, "Sound"));
    let _ = app.update(Message::PaletteQuery("acid".into()));
    assert!(look(&app).iter().any(|n| n.role == Role::Item && n.on == Some(true) && n.name.contains("Acid")));
    let _ = app.update(Message::PaletteRun(0));
    assert!(app.set.tracks[bass].sound().contains("Acid"), "{}", app.set.tracks[bass].sound());
    let _ = app.update(Message::OpenPalette);
    assert!(app.offer.is_none());
    let _ = app.update(Message::ClosePalette);
    // A clip is opened, and a note in it chosen and moved.
    ask(&mut app, "Clips", "Line on Bass", Ask::Press);
    assert_eq!(app.open, Some(app.set.tracks[bass].clips[0].id));
    let note = look(&app).into_iter().find(|n| n.about.contains("chooses it")).unwrap();
    ask(&mut app, "Notes", &note.name, Ask::Press);
    assert_eq!(app.notes.len(), 1);
    let i = app.notes[0];
    let before = app.set.tracks[bass].clips[0].notes[i].key;
    let _ = app.update(Message::Key("Alt+Up".into()));
    assert_eq!(app.set.tracks[bass].clips[0].notes[i].key, before + 1);
    // And a new track, from nothing.
    let n = app.set.tracks.len();
    ask(&mut app, "", "Drums", Ask::Press);
    assert_eq!((app.set.tracks.len(), app.set.tracks[n].kind), (n + 1, Kind::Instrument));
}

/// No button's too small to press: a finger's width is best, and this is the least.
#[test]
fn buttons_are_big_enough() {
    let mut little = vec![];
    for (page, app) in places().into_iter().map(|(n, make)| (n, make())) {
        for n in look(&app) {
            let b = n.bounds;
            // What's scrolled out of sight has no size.
            if n.does()
                && matches!(n.role, Role::Button | Role::Choice)
                && b.height > 0.0
                && (b.height < 21.5 || b.width < 17.0)
            {
                little.push(format!("{page}: {:?} {:.0} x {:.0}", n.name, b.width, b.height));
            }
        }
    }
    little.sort();
    little.dedup();
    assert!(little.is_empty(), "{} are small:\n{}", little.len(), little.join("\n"));
}

/// In the window it opens with, a song of four tracks leaves the way to add another in sight.
#[test]
fn adding_a_track_is_in_sight() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(View::Arrange));
    let all = look(&app);
    let find = |n: &str| all.iter().find(|x| x.name == n).unwrap_or_else(|| panic!("no {n}")).bounds;
    let (more, tabs) = (find("More…"), find("Browse"));
    // What's cut off is seen by how tall it is.
    assert!(more.height > 21.5 && more.y + more.height < tabs.y, "{more:?}");
}

/// What controls say of themselves is in words that need no studio.
#[test]
fn words_are_plain() {
    let mut odd = vec![];
    for (page, app) in places().into_iter().map(|(n, make)| (n, make())) {
        for n in look(&app).iter().filter(|n| n.does()) {
            let said = format!("{} {}", n.name, n.about).to_lowercase();
            for w in ["armed", "modulator", "latch", "transient", "comp ", "sidechain", "bypass"] {
                if said.contains(w) {
                    odd.push(format!("{page}: {w} in {said}"));
                }
            }
        }
    }
    assert!(odd.is_empty(), "{}", odd.join("\n"));
}
/// Every page, and then what's further in: each kind of track and clip, every menu, page of the
/// studio and shelf of Browse. Each is made when it's asked for.
fn places() -> Vec<(String, Box<dyn Fn() -> App>)> {
    use prismo_daw::ui::menus::{Menu, MenuOf};
    use prismo_daw::{pool::Audio, studio::Page};
    let mut out: Vec<(String, Box<dyn Fn() -> App>)> = vec![];
    for (i, (name, _)) in pages().into_iter().enumerate() {
        out.push((name, Box::new(move || pages().swap_remove(i).1)));
    }
    let mut add = |name: String, f: Box<dyn Fn(&mut App)>| {
        out.push((
            name,
            Box::new(move || {
                let mut app = App::new(Set::demo(), None, false);
                app.track = Some(app.set.tracks[0].id);
                f(&mut app);
                app
            }),
        ));
    };
    fn recording(a: &mut App) {
        let _ = a.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
        let sound: Vec<f32> = (0..192_000).map(|i| (i as f32 * 0.03).sin() * 0.3).collect();
        let _ = a.update(Message::AudioLoaded(vec![("words.wav".into(), Ok(std::sync::Arc::new(Audio::new(sound))))]));
    }
    // Everything there can be over the notes at once.
    add(
        "a clip with a key picked, going round".into(),
        Box::new(|a| {
            let c = a.set.tracks[0].clips[0].id;
            for m in [Message::OpenClip(c), Message::ScaleKind("Minor pentatonic".into()), Message::LoopClip] {
                let _ = a.update(m);
            }
            assert!(a.clip_loops().is_some() && a.scale.is_some());
        }),
    );
    #[cfg(not(target_os = "macos"))]
    prismo_daw::au_host::sys::install();
    fn plugins(a: &mut App) {
        for (id, name, instrument) in [("aumu:Psin:Prsm", "Test sine", true), ("aufx:Gain:Prsm", "Test gain", false)] {
            a.found.push(prismo_daw::clap_host::Info {
                path: prismo_daw::au_host::PATH.into(),
                id: id.into(),
                name: name.into(),
                vendor: "Prsm".into(),
                instrument,
            });
        }
        a.looked = true;
    }
    for shelf in ["Instruments", "Beats & tunes", "Plugins", "Samples", "Scripts", "Projects", "Starred"] {
        add(
            format!("Browse {shelf}"),
            Box::new(move |a| {
                plugins(a);
                let _ = a.update(Message::SetTab(Tab::Browse));
                let _ = a.update(Message::BrowseShelf(shelf.into()));
            }),
        );
    }
    // Everything a clip's tools can have beside them: it loops, it has copies that differ, and all that's
    // in the menu's on.
    for (track, name) in [(1, "notes"), (2, "drums")] {
        add(
            format!("Clip of {name}, all at once"),
            Box::new(move |a| {
                let c = a.set.tracks[track].clips[0].id;
                let _ = a.update(Message::SelectClip(Some(c)));
                let _ = a.update(Message::Duplicate);
                let _ = a.update(Message::OpenClip(c));
                let _ = a.update(Message::AddNote { key: 38, start: 0.5, length: 0.25 });
                a.playing = true;
                let _ = a.update(Message::LoopClip);
                let _ = a.update(Message::StepInput);
            }),
        );
    }
    add(
        "Browse, nothing found".into(),
        Box::new(|a| {
            let _ = a.update(Message::SetTab(Tab::Browse));
            let _ = a.update(Message::BrowseQuery("qqqq".into()));
        }),
    );
    add(
        "Setup, plugins".into(),
        Box::new(|a| {
            plugins(a);
            let _ = a.update(Message::SetTab(Tab::Setup));
            let _ = a.update(Message::MoreSetup(true));
        }),
    );
    add(
        "plugin on a track".into(),
        Box::new(|a| {
            plugins(a);
            let _ = a.update(Message::AddPlugin(1, false));
            let _ = a.update(Message::AddPlugin(0, false));
            let _ = a.update(Message::SetTab(Tab::Devices));
        }),
    );
    for (i, name) in ["Pad", "Bass", "Drums", "Keys"].into_iter().enumerate() {
        for tab in [Tab::Devices, Tab::Editor] {
            add(
                format!("{name} {tab:?}"),
                Box::new(move |a| {
                    let (t, c) = (a.set.tracks[i].id, a.set.tracks[i].clips[0].id);
                    let _ = a.update(Message::SelectTrack(t));
                    let _ = a.update(Message::OpenClip(c));
                    let _ = a.update(Message::SetTab(tab));
                }),
            );
        }
        add(
            format!("menu of {name}"),
            Box::new(move |a| {
                let of = MenuOf::Track(a.set.tracks[i].id);
                let _ = a.update(Message::OpenMenu(Menu { at: Point::new(300.0, 100.0), of }));
            }),
        );
    }
    add(
        "Master".into(),
        Box::new(|a| {
            let _ = a.update(Message::SelectTrack(a.set.master.id));
            let _ = a.update(Message::SetTab(Tab::Devices));
        }),
    );
    add(
        "recording".into(),
        Box::new(|a| {
            recording(a);
            let c = a.set.tracks.last().unwrap().clips[0].id;
            let _ = a.update(Message::OpenClip(c));
        }),
    );
    add(
        "changed one of several copies".into(),
        Box::new(|a| {
            let _ = a.update(Message::MakeSong);
            // One with a scale to choose from as well: there's the most beside it.
            let c = a.set.tracks[1].clips[1].id;
            let _ = a.update(Message::OpenClip(c));
            let _ = a.update(Message::DeleteNote(0));
            assert_eq!(a.behind_it().len(), 2);
        }),
    );
    add(
        "changed a beat of several".into(),
        Box::new(|a| {
            let _ = a.update(Message::MakeSong);
            let c = a.set.tracks[2].clips[1].id;
            let _ = a.update(Message::OpenClip(c));
            let _ = a.update(Message::DeleteNote(0));
        }),
    );
    add(
        "recording with takes".into(),
        Box::new(|a| {
            recording(a);
            let (t, sound) = {
                let t = a.set.tracks.last().unwrap();
                (t.id, t.clips[0].audio.as_ref().unwrap().sound)
            };
            let c = prismo_daw::edit::lay_recording(&mut a.set, t, sound, 0.0, 21.0, 0.0).unwrap();
            let _ = a.update(Message::OpenClip(c));
        }),
    );
    add(
        "notes with takes, and as code".into(),
        Box::new(|a| {
            let t = a.set.tracks[0].id;
            let n = a.set.tracks[0].clips[0].notes[0].clone();
            let passes = vec![vec![(16.0, n.clone())], vec![(17.0, n)]];
            let c = prismo_daw::edit::add_takes(&mut a.set, t, &passes, 16.0, 32.0, false).unwrap();
            let _ = a.update(Message::OpenClip(c));
            let _ = a.update(Message::ClipWish);
        }),
    );
    add(
        "recording's track".into(),
        Box::new(|a| {
            recording(a);
            let _ = a.update(Message::SetTab(Tab::Devices));
        }),
    );
    add(
        "in the grid".into(),
        Box::new(|a| {
            let _ = a.update(Message::SetView(View::Clips));
            let _ = a.update(Message::GridFromSong);
            let _ = a.update(Message::GridChoose(a.set.tracks[0].id, 0));
        }),
    );
    type MenuFor = fn(&mut App) -> MenuOf;
    let menus: [(&str, MenuFor); 9] = [
        ("a clip", |a| MenuOf::Clip(a.set.tracks[0].clips[0].id, Some(2.0))),
        ("a drum clip", |a| MenuOf::Clip(a.set.tracks[2].clips[0].id, Some(2.0))),
        ("a recording", |a| {
            recording(a);
            MenuOf::Clip(a.set.tracks.last().unwrap().clips[0].id, Some(2.0))
        }),
        ("a clip, into", |a| MenuOf::ClipInto(a.set.tracks[0].clips[0].id, Some(2.0))),
        ("a recording, into", |a| {
            recording(a);
            MenuOf::ClipInto(a.set.tracks.last().unwrap().clips[0].id, Some(2.0))
        }),
        ("a square", |a| {
            let _ = a.update(Message::SetView(View::Clips));
            let _ = a.update(Message::GridFromSong);
            MenuOf::Square(a.set.tracks[0].id, 0)
        }),
        ("a scene", |a| {
            let _ = a.update(Message::SetView(View::Clips));
            let _ = a.update(Message::GridFromSong);
            MenuOf::Scene(0)
        }),
        ("the ruler", |_| MenuOf::Time(8.0)),
        ("an empty place", |a| MenuOf::Lane(a.set.tracks[3].id, 0.0)),
    ];
    for (name, of) in menus {
        add(
            format!("menu of {name}"),
            Box::new(move |a| {
                let of = of(a);
                let _ = a.update(Message::OpenMenu(Menu { at: Point::new(300.0, 100.0), of }));
            }),
        );
    }
    use prismo_daw::ui::menus::Tool;
    for tool in [Tool::Timing, Tool::Feel, Tool::Rhythm, Tool::Pitch, Tool::Chords, Tool::Swap, Tool::Ideas] {
        for (i, of) in [(0, "chords"), (2, "drums")] {
            // Drums have no chords to change.
            if tool == Tool::Swap && i == 2 {
                continue;
            }
            add(
                format!("menu of notes, {tool:?}, of {of}"),
                Box::new(move |a| {
                    let c = a.set.tracks[i].clips[0].id;
                    let _ = a.update(Message::OpenClip(c));
                    let of = MenuOf::Notes(Some(tool));
                    if tool == Tool::Swap {
                        // It's for a note that's in hand.
                        let _ = a.update(Message::NoteMenu(Some(0)));
                        let _ = a.update(Message::MenuPage(of));
                        return;
                    }
                    let _ = a.update(Message::OpenMenu(Menu { at: Point::new(300.0, 100.0), of }));
                }),
            );
        }
    }
    add(
        "menu of the notes".into(),
        Box::new(|a| {
            let c = a.set.tracks[0].clips[0].id;
            let _ = a.update(Message::OpenClip(c));
            let _ = a.update(Message::OpenMenu(Menu { at: Point::new(300.0, 100.0), of: MenuOf::Notes(None) }));
        }),
    );
    add(
        "menu of a drum".into(),
        Box::new(|a| {
            let of = MenuOf::Drum(a.set.tracks[2].id, 36);
            let _ = a.update(Message::OpenMenu(Menu { at: Point::new(300.0, 100.0), of }));
        }),
    );
    add(
        "menu of a knob".into(),
        Box::new(|a| {
            let of = MenuOf::Knob(a.set.tracks[0].id, prismo_daw::model::Target::Volume, "Volume".into(), -6.0);
            let _ = a.update(Message::OpenMenu(Menu { at: Point::new(300.0, 100.0), of }));
        }),
    );
    for page in [
        Page::Wave,
        Page::Recording,
        Page::Hit,
        Page::Light,
        Page::Shape,
        Page::Motion,
        Page::Space,
        Page::Effects,
        Page::Blend,
        Page::Body,
        Page::Tones,
        Page::Player,
        Page::Tape,
        Page::Keys,
    ] {
        add(
            format!("Studio {page:?}"),
            Box::new(move |a| {
                let _ = a.update(Message::SetView(View::Studio));
                let _ = a.update(Message::StudioPage(page));
            }),
        );
    }
    for (i, d) in prismo_daw::devices::all().iter().enumerate() {
        add(
            format!("effect {}", d.name),
            Box::new(move |a| {
                let t = a.set.tracks[0].id;
                a.set.add_device(t, prismo_daw::devices::all()[i].kind);
                let _ = a.update(Message::SetTab(Tab::Devices));
            }),
        );
    }
    add(
        "keys".into(),
        Box::new(|a| {
            let _ = a.update(Message::TogglePiano);
        }),
    );
    add(
        "More tracks".into(),
        Box::new(|a| {
            let _ = a.update(Message::MoreTracks(true));
        }),
    );
    for picked in [false, true] {
        add(
            format!("tracks from another song, {picked}"),
            Box::new(move |a| {
                let mut other =
                    prismo_daw::bring::Other::new(Set::demo(), std::path::Path::new("/old/tune.prismo"), &[]);
                other.song.tempo = 90.0;
                let _ = a.update(Message::BringRead(Some(Box::new(Ok(other)))));
                let _ = a.update(Message::BringAll(picked));
            }),
        );
    }
    add(
        "first steps, done".into(),
        Box::new(|a| {
            let _ = a.update(Message::FirstSteps(true));
            a.steps.as_mut().unwrap().done.fill(true);
        }),
    );
    add(
        "empty".into(),
        Box::new(|a| {
            *a = App::new(Set::default(), None, false);
        }),
    );
    out
}

/// No button leaves anybody wondering whether it was pressed: something changes, or it says why not.
#[test]
fn no_button_is_dead() {
    // At the start and stopped already, and the track that's open.
    let fine = ["Stop", "To the start", "Pad"];
    let (mut dead, mut nameless, mut open, mut undone) = (vec![], vec![], vec![], 0);
    let mut been = std::collections::HashSet::new();
    let button = |n: &&Node| n.does() && n.role == Role::Button;
    for (page, make) in places() {
        let app = make();
        for (i, b) in look(&app).iter().filter(button).enumerate() {
            if b.on == Some(true) || fine.contains(&b.name.as_str()) || !been.insert((b.name.clone(), b.about.clone()))
            {
                continue;
            }
            // Afresh each time: they're the same but for what's been pressed.
            let mut app = make();
            app.status.clear();
            let before = look(&app);
            let (was, kept) = (app.set.clone(), app.kept());
            let key = before.iter().filter(button).nth(i).expect("the same again").key;
            let mut later = false;
            for (_, m) in through(&app, say::ask(key, Ask::Press)) {
                later |= iced_test::runtime::task::into_stream(app.update(m)).is_some();
            }
            if app.turning() {
                open.push(format!("{page}: {:?}", b.name));
            }
            let nothing = app.status.is_empty() && !later && look(&app) == before;
            let word = app.history_names().first().cloned().unwrap_or_default();
            if app.set != was && word == prismo_daw::ui::NAMELESS {
                nameless.push(format!("{page}: {:?}", b.name));
            }
            if app.set == was && nothing {
                dead.push(format!("{page}: {:?}", b.name));
            }
            // And one Undo has it back (but a song begun afresh, or the code itself, isn't a step, nor
            // is what's only so while a clip goes round).
            if app.kept() != kept && !word.is_empty() {
                let _ = app.update(Message::Undo);
                assert!(app.kept() == kept, "{page}: {:?} isn't undone by one Undo", b.name);
                undone += 1;
            }
        }
    }
    assert!(nameless.is_empty(), "Undo has no words for:\n{}", nameless.join("\n"));
    assert!(open.is_empty(), "Not a step of their own:\n{}", open.join("\n"));
    assert!(undone > 45, "{undone}");
    assert!(been.len() > 270, "{}", been.len());
    assert!(dead.is_empty(), "{} do nothing:\n{}", dead.len(), dead.join("\n"));
}

/// What's picked from a list is a step to undo, there and then.
#[test]
fn picking_is_a_step() {
    let mut open = vec![];
    let mut been = std::collections::HashSet::new();
    let list = |n: &&Node| n.does() && n.role == Role::Choice;
    let mut undone = 0;
    for p in 0..pages().len() {
        let (page, app) = pages().swap_remove(p);
        for (i, b) in look(&app).iter().filter(list).enumerate() {
            if !been.insert(b.name.clone()) {
                continue;
            }
            for by in [1.0, -1.0] {
                let (_, mut app) = pages().swap_remove(p);
                let was = app.set.clone();
                let key = look(&app).iter().filter(list).nth(i).expect("the same again").key;
                for (_, m) in through(&app, say::ask(key, Ask::Step(by))) {
                    let _ = app.update(m);
                }
                if app.set == was {
                    continue;
                }
                if app.turning() {
                    open.push(format!("{page}: {:?}", b.name));
                }
                let _ = app.update(Message::Undo);
                assert!(app.set == was, "{page}: {:?} isn't undone by one Undo", b.name);
                undone += 1;
            }
        }
    }
    open.dedup();
    assert!(open.is_empty(), "Not a step of their own:\n{}", open.join("\n"));
    assert!(undone > 10, "{undone}");
}

/// Going round, the page follows: what's come to can be seen, and it's said to be where it is.
#[test]
fn what_is_come_to_can_be_seen() {
    let size = iced::Size::new(1100.0, 700.0);
    let (mut went, mut hidden) = (0, vec![]);
    for (page, mut app) in pages() {
        let _ = app.update(Message::Resized(size));
        let mut renderer = iced_test::futures::futures::executor::block_on(<iced::Renderer as Headless>::new(
            prismo_daw::ui::style::SANS,
            13.0.into(),
            Some("tiny-skia"),
        ))
        .expect("a renderer");
        let mut ui = UserInterface::build(app.view(), size, Cache::new(), &mut renderer);
        let look = |ui: &mut UserInterface<'_, _, _, _>| {
            let mut op = say::look();
            ui.operate(&renderer, &mut black_box(&mut op));
            match op.finish() {
                Outcome::Some(t) => t,
                _ => vec![],
            }
        };
        let all: Vec<Node> = look(&mut ui);
        // Each of the hundreds of sounds to hear is like the last.
        let some = all.iter().filter(|n| n.does() && !n.scrolls.is_empty() && n.role != Role::Item);
        for n in some.step_by(if all.len() > 400 { 9 } else { 1 }) {
            // From wherever the page was left.
            let now = look(&mut ui).into_iter().find(|x| x.key == n.key).expect("it's still there");
            let mut op = say::reveal(&now);
            let mut op: Box<dyn Operation> = Box::new(op_of(&mut op));
            ui.operate(&renderer, op.as_mut());
            drop(op);
            let is = look(&mut ui).into_iter().find(|x| x.key == n.key).expect("it's still there").bounds;
            went += (is != now.bounds) as usize;
            // The start screen has no strip along the bottom.
            let strip = if app.home { 0.0 } else { 28.0 };
            if is.x < 0.0 || is.y < 0.0 || is.x + is.width > size.width || is.y + is.height > size.height - strip {
                hidden.push(format!("{page}: {:?} {is:?}", n.name));
            }
        }
    }
    assert!(hidden.is_empty(), "{} out of sight:\n{}", hidden.len(), hidden.join("\n"));
    assert!(went > 30, "{went}");
}

/// A borrowed operation, as one.
fn op_of(op: &mut say::Reveal) -> impl Operation + '_ {
    black_box(op)
}

/// Whatever size the window is, every button's all there: none off the edge, none squeezed.
#[test]
fn every_button_has_its_room() {
    own_fonts();
    let look_at = |app: &App, size: iced::Size| -> Vec<Node> {
        let mut renderer = iced_test::futures::futures::executor::block_on(<iced::Renderer as Headless>::new(
            prismo_daw::ui::style::SANS,
            13.0.into(),
            Some("tiny-skia"),
        ))
        .expect("a renderer");
        let mut ui = UserInterface::build(app.view(), size, Cache::new(), &mut renderer);
        let mut op = say::look();
        ui.operate(&renderer, &mut black_box(&mut op));
        match op.finish() {
            Outcome::Some(t) => t,
            _ => vec![],
        }
    };
    let mut wide = std::collections::HashMap::new();
    let mut bad = vec![];
    // The bar along the bottom is over whatever doesn't fit above it.
    const BAR: f32 = 30.0;
    let mut in_bar = std::collections::HashSet::new();
    for (_, make) in places().into_iter().take(12) {
        let app = make();
        let all = look_at(&app, iced::Size::new(1480.0, 940.0));
        in_bar.extend(all.into_iter().filter(|n| n.bounds.y >= 940.0 - BAR).map(|n| n.name));
    }
    // The first is wide enough for anything: what the rest are held to.
    for (w, h) in
        [(2400, 1300), (1100, 700), (1180, 720), (1280, 800), (1366, 768), (1440, 820), (1512, 900), (1728, 1000)]
    {
        let size = iced::Size::new(w as f32, h as f32);
        for (page, mut app) in places().into_iter().map(|(n, make)| (n, make())) {
            let _ = app.update(Message::Resized(size));
            // The bar along the top is made to have less on it; two alike, there's no telling apart.
            let all = look_at(&app, size);
            let once = |n: &Node| all.iter().filter(|o| o.name == n.name).count() == 1;
            for n in all.iter().filter(|n| n.role == Role::Button && n.bounds.y > 45.0 && once(n)) {
                let (k, b) = (format!("{page}: {:?}", n.name), n.bounds);
                if w == 2400 {
                    wide.insert(k, b);
                    continue;
                }
                let off =
                    n.scrolls.is_empty() && (b.x + b.width > size.width + 0.5 || b.y + b.height > size.height + 0.5);
                let bar = size.height - BAR;
                let under = n.scrolls.is_empty()
                    && b.height > 0.0
                    && b.y + b.height > bar + 0.5
                    && !(b.y >= bar && in_bar.contains(&n.name));
                // And one with no size at all has been squeezed out, unless it's scrolled away.
                let gone = n.scrolls.is_empty() && (b.height < 1.0 || b.width < 1.0);
                let off = off || under || gone;
                let tight = wide.get(&k).is_some_and(|o| {
                    b.height > o.height + 4.0
                        || b.height < o.height - 3.0
                        || (b.width < o.width - 1.5 && o.width < 170.0)
                });
                if off || tight {
                    bad.push(format!("{w}x{h} {k}: {:.0}x{:.0}", b.width, b.height));
                }
            }
        }
    }
    assert!(wide.len() > 100, "{}", wide.len());
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// No list, slider or box to type a number in is dead either.
#[test]
fn no_list_or_slider_is_dead() {
    let mut dead = vec![];
    let mut open = vec![];
    let mut been = std::collections::HashSet::new();
    let kind = |n: &&Node| n.does() && matches!(n.role, Role::Choice | Role::Slider);
    for (page, make) in places() {
        let app = make();
        for (i, b) in look(&app).iter().filter(kind).enumerate() {
            if !been.insert((b.role, b.name.clone(), b.about.clone())) {
                continue;
            }
            // What there's one of, a computer without a microphone say, is no choice.
            if b.role == Role::Choice && through(&app, say::ask(b.key, Ask::Options)).len() < 2 {
                assert_ne!(b.name, "Which controls", "{page}: a choice of one");
                continue;
            }
            let mut any = false;
            for by in [1.0, -1.0] {
                let mut app = make();
                app.status.clear();
                let before = look(&app);
                let was = app.set.clone();
                let key = before.iter().filter(kind).nth(i).expect("the same again").key;
                let mut later = false;
                for (_, m) in through(&app, say::ask(key, Ask::Step(by))) {
                    later |= iced_test::runtime::task::into_stream(app.update(m)).is_some();
                }
                any |= later || app.set != was || !app.status.is_empty() || look(&app) != before;
                if app.set != was {
                    if app.turning() {
                        open.push(format!("{page}: {:?}", b.name));
                    }
                    let _ = app.update(Message::Undo);
                    if app.set != was {
                        open.push(format!("{page}: {:?} isn't undone by one Undo", b.name));
                    }
                }
            }
            if !any {
                dead.push(format!("{page}: {:?} {:?} {:?}", b.role, b.name, b.about));
            }
        }
    }
    assert!(been.len() > 150, "{}", been.len());
    open.dedup();
    assert!(
        dead.is_empty() && open.is_empty(),
        "{} do nothing:\n{}\n\n{}",
        dead.len(),
        dead.join("\n"),
        open.join("\n")
    );
}

/// A list steps on from what's chosen, though it's worded another way there.
#[test]
fn a_list_steps_from_where_it_is() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let from = |a: &App| a.set.tracks.last().unwrap().from;
    let was = from(&app);
    ask(&mut app, "", "Records from", Ask::Step(1.0));
    let next = from(&app);
    assert_ne!(next, was);
    ask(&mut app, "", "Records from", Ask::Step(1.0));
    assert!(from(&app) != next && from(&app) != was, "and on again");
    ask(&mut app, "", "Records from", Ask::Step(-1.0));
    assert_eq!(from(&app), next);
}

/// No shortcut leaves anybody wondering either, wherever it's pressed.
#[test]
fn no_shortcut_is_dead() {
    type Place = (&'static str, fn(&mut App));
    let there: [Place; 9] = [
        ("Arrange, nothing chosen", |a| {
            a.track = None;
            a.selected.clear();
        }),
        ("Arrange, a track", |a| a.track = Some(a.set.tracks[1].id)),
        ("Arrange, a clip", |a| {
            let c = a.set.tracks[1].clips[0].id;
            (a.track, a.selected) = (Some(a.set.tracks[1].id), vec![c]);
        }),
        ("notes, none chosen", |a| {
            let _ = a.update(Message::OpenClip(a.set.tracks[0].clips[0].id));
        }),
        ("notes, one chosen", |a| {
            let _ = a.update(Message::OpenClip(a.set.tracks[0].clips[0].id));
            a.notes = vec![1];
        }),
        ("Clips", |a| {
            let _ = a.update(Message::SetView(View::Clips));
        }),
        ("Mixer", |a| {
            let _ = a.update(Message::SetView(View::Mixer));
        }),
        ("Studio", |a| {
            let _ = a.update(Message::SetView(View::Studio));
        }),
        ("empty", |a| *a = App::new(Set::default(), None, false)),
    ];
    let mut dead = vec![];
    for k in prismo_daw::ui::keys::ALL.iter().flat_map(|g| g.1) {
        for (place, to) in there {
            let mut app = App::new(Set::demo(), None, false);
            to(&mut app);
            let _ = app.update(Message::Noop);
            app.status.clear();
            let state = |a: &App| {
                format!(
                    "{:?} {:?} {:?} {} {} {} {:?} {:?} {:?} {} {} {}",
                    a.track,
                    a.selected,
                    a.notes,
                    a.playhead,
                    a.zoom,
                    a.scroll,
                    a.view,
                    a.tab,
                    a.open,
                    a.top,
                    a.playing,
                    a.panel
                )
            };
            let (was, before, looked) = (app.set.clone(), state(&app), look(&app));
            let task = app.update(Message::Key(k.keys[0].into()));
            let later = iced_test::runtime::task::into_stream(task).is_some();
            // At the start, the top or where it goes already; or only for going round.
            let fine = match k.keys[0] {
                "Home" | "Left" | "Shift+Left" | "Up" | "Escape" | "Shift+Tab" => true,
                "Enter" => !place.ends_with("a clip"),
                s => {
                    matches!(k.act, Act::Do(m) if matches!(m(), Message::SetView(_) | Message::SetTab(_)))
                        && !s.is_empty()
                }
            };
            if fine {
                continue;
            }
            if !later && app.status.is_empty() && app.set == was && state(&app) == before && look(&app) == looked {
                dead.push(format!("{:<12} {place}  ({})", k.keys[0], k.what));
            }
        }
    }
    assert!(dead.is_empty(), "{} do nothing:\n{}", dead.len(), dead.join("\n"));
}

/// The keys for the pages go along the top of the window, in its order; and so do the panel's.
#[test]
fn numbers_go_along_the_screen() {
    let app = App::new(Set::demo(), None, false);
    let all = look(&app);
    let x = |name: &str| all.iter().find(|n| n.name == name && n.does()).unwrap_or_else(|| panic!("{name}")).bounds.x;
    for (first, last) in [("Cmd+", 6), ("", 7)] {
        let names = (1..=last).map(|n| prismo_daw::ui::keys::find(&format!("{first}{n}")).unwrap().what);
        let at: Vec<f32> = names.map(x).collect();
        assert!(at.is_sorted(), "{first}1 to {last}: {at:?}");
    }
}

/// The drum page has nothing on it that's about the piano roll: no list for a strip that isn't there.
#[test]
fn the_drum_page_has_only_whats_for_drums() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks.iter().find(|t| t.name == "Drums").unwrap().clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let value = |app: &App, name: &str| look(app).into_iter().find(|n| n.name == name).map(|n| n.value);
    assert_eq!(value(&app, "Grid").as_deref(), Some("1/16 squares"));
    assert_eq!(value(&app, "Strip under the notes"), None);
    // Said in full, as the effects say it.
    let _ = app.update(Message::Grid(1.0 / 6.0));
    assert_eq!(value(&app, "Grid").as_deref(), Some("1/16 triplet squares"));
    let _ = app.update(Message::Grid(0.25));
    ask(&mut app, "", "Piano roll", Ask::Press);
    assert_eq!(value(&app, "Grid").as_deref(), Some("Snap to 1/16"));
    assert_eq!(value(&app, "Strip under the notes").as_deref(), Some("How hard"));
}

/// What's been asked for in Find is looked for as the window does, till it's lit or given up on.
fn settle(app: &mut App, sought: say::Sought) -> Option<say::Spotted> {
    for _ in 0..10 {
        let found = through(app, say::find(sought.clone()));
        let _ = app.update(Message::Spotted(found.clone()));
        if found.is_some() || app.ways.words().is_none() {
            return found;
        }
    }
    panic!("it's still looking");
}

/// Everywhere Find says it can go to is there once it's gone to.
#[test]
fn everywhere_to_go_is_there() {
    use prismo_daw::ui::places::Place;
    let mut app = App::new(Set::demo(), None, false);
    let first = app.set.tracks[0].id;
    for d in prismo_daw::devices::all() {
        app.set.add_device(first, d.kind);
    }
    let bass = app.set.tracks.iter().find(|t| t.name == "Bass").unwrap().id;
    for e in prismo_daw::notefx::Does::all() {
        let _ = app.update(Message::AddNoteFx(bass, e));
    }
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::kit()));
    let _ = app.update(Message::GridFromSong);
    let _ = app.update(Message::Tick);
    let all = app.all_places(&[bass]);
    assert!(all.len() > 200, "{}", all.len());
    let (mut lost, mut names) = (vec![], std::collections::HashMap::<String, Place>::new());
    let mut kinds = std::collections::HashMap::<String, usize>::new();
    for (i, p) in all.iter().enumerate() {
        let name = prismo_daw::ui::palette::called(&app, p).unwrap_or_else(|| panic!("{p:?} has no name"));
        names.insert(name.clone(), p.clone());
        // All of what there's one of, and a share of the hundreds of knobs.
        let kind: String = format!("{p:?}").chars().take(24).collect();
        let n = kinds.entry(kind).or_default();
        *n += 1;
        if *n > 12 && i % 9 != 0 {
            continue;
        }
        let from = [View::Studio, View::Mixer, View::Score][i % 3];
        let _ = app.update(Message::SetView(from));
        let _ = app.update(Message::GoTo(p.clone()));
        match settle(&mut app, say::Sought::Place(p.clone())) {
            Some(_) => assert!(app.ways.words().is_some_and(|w| w.starts_with(&name)), "{name}"),
            None => lost.push(name),
        }
    }
    assert!(lost.is_empty(), "{} aren't there:\n{}", lost.len(), lost.join("\n"));
}

/// Back goes to where they were, as it was.
#[test]
fn back_from_where_find_went() {
    let mut app = App::new(Set::demo(), None, false);
    let (pad, bass) = (app.set.tracks[0].id, app.set.tracks.iter().find(|t| t.name == "Bass").unwrap().id);
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetView(View::Mixer));
    let _ = app.update(Message::SetTab(Tab::Song));
    let was = app.set.clone();
    let go = |app: &mut App, q: &str| {
        let _ = app.update(Message::OpenPalette);
        let _ = app.update(Message::PaletteQuery(q.into()));
        let _ = app.update(Message::PaletteRun(0));
    };
    go(&mut app, "bass brightness");
    assert_eq!((app.view, app.tab, app.track), (View::Mixer, Tab::Devices, Some(bass)));
    go(&mut app, "bar 5");
    assert_eq!((app.view, app.playhead), (View::Arrange, 16.0));
    go(&mut app, "pad");
    let _ = app.update(Message::GoBack);
    let _ = app.update(Message::GoBack);
    assert_eq!((app.view, app.tab, app.track), (View::Mixer, Tab::Devices, Some(bass)));
    let _ = app.update(Message::GoBack);
    assert_eq!((app.view, app.tab, app.track, app.playhead), (View::Mixer, Tab::Song, Some(pad), 0.0));
    let _ = app.update(Message::GoBack);
    assert!(app.status.starts_with("There's nowhere to go back to"), "{}", app.status);
    // Going somewhere changes nothing in the song; and what's been gone to is offered again.
    assert!(app.set == was);
    let again: Vec<String> = prismo_daw::ui::palette::matches(&app, "").into_iter().take(3).map(|f| f.0).collect();
    assert!(again[0].starts_with("Pad: go to") && again[1] == "Go to bar 5", "{again:?}");
}

/// Tab in Find shows the button a command has, on whatever page it is, and doesn't press it.
#[test]
fn find_shows_where_a_button_is() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Browse));
    let was = app.set.clone();
    let show = |app: &mut App, q: &str| {
        let _ = app.update(Message::OpenPalette);
        let _ = app.update(Message::PaletteQuery(q.into()));
        let does = format!("{:?}", prismo_daw::ui::palette::matches(app, q)[0].2);
        let _ = app.update(Message::Key("Tab".into()));
        assert!(app.palette.is_none(), "{q}");
        settle(app, say::Sought::Press(does))
    };
    let lit = show(&mut app, "metronome").expect("the metronome's button");
    assert!(lit.at.y < 46.0 && app.tab == Tab::Browse, "{lit:?}");
    assert!(app.status.starts_with("Metronome") && app.status.ends_with(" · C"), "{}", app.status);
    // One that's on another page.
    assert!(show(&mut app, "export a midi file").is_some());
    assert_eq!(app.tab, Tab::Setup);
    let _ = app.update(Message::GoBack);
    assert_eq!(app.tab, Tab::Browse);
    // And one that's nowhere: everything's as it was.
    assert!(show(&mut app, "take out the first bar").is_none());
    assert!(app.tab == Tab::Browse && app.status.contains("no button"), "{}", app.status);
    assert!(app.set == was);
}

/// Whichever dial it's for, all that can move it fits on its line, to the last word.
#[test]
fn what_moves_a_dial_has_its_room() {
    own_fonts();
    let mut app = App::new(Set::demo(), None, false);
    app.track = Some(app.set.tracks[0].id);
    let _ = app.update(Message::SetView(View::Studio));
    let mut bad = vec![];
    for dial in 0..5 {
        let _ = app.update(Message::StudioMoves(dial));
        ask(&mut app, "", "Back and forth", Ask::Press);
        for (w, h) in [(1100.0, 700.0), (1280.0, 800.0), (1366.0, 768.0), (1440.0, 900.0)] {
            let _ = app.update(Message::Resized(iced::Size::new(w, h)));
            let all = through_at(&app, iced::Size::new(w, h), say::look());
            let last = all.iter().find(|n| n.name == "Draw it").map(|n| n.bounds);
            // Its words on one line, and all of them in the window.
            if !last.is_some_and(|b| b.width > 40.0 && b.height < 40.0 && b.x + b.width <= w) {
                bad.push(format!("dial {dial} at {w}: {last:?}"));
            }
        }
        let _ = app.update(Message::Resized(iced::Size::new(1480.0, 940.0)));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A dial in the Studio is come to with its page and its wave open, and Back leaves the Studio as it was.
#[test]
fn find_goes_to_the_studios_dials() {
    use prismo_daw::studio::Page;
    use prismo_daw::ui::places::Place;
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(pad));
    let was = app.set.clone();
    let go = |app: &mut App, q: &str, want: Place| {
        let _ = app.update(Message::OpenPalette);
        let _ = app.update(Message::PaletteQuery(q.into()));
        let first = prismo_daw::ui::palette::matches(app, q)[0].clone();
        assert!(matches!(&first.2, Message::GoTo(p) if *p == want), "{q}: {first:?}");
        let _ = app.update(Message::PaletteRun(0));
        let lit = settle(app, say::Sought::Place(want)).unwrap_or_else(|| panic!("{q} isn't there"));
        assert!(lit.seen.is_some_and(|b| b.width > 100.0), "{q}: {lit:?}");
    };
    go(&mut app, "twist", Place::Dial(pad, Page::Wave, 0, 1));
    assert!(app.view == View::Studio && app.status.starts_with("Twist: Wave A"), "{}", app.status);
    // From one page to another, and to another of its waves.
    go(&mut app, "room", Place::Dial(pad, Page::Space, 0, 1));
    go(&mut app, "twist wave b", Place::Dial(pad, Page::Wave, 1, 1));
    // The Player starts as it's come to, and stops if Back leaves it.
    go(&mut app, "skips", Place::Dial(pad, Page::Player, 0, 2));
    assert!(app.studio.tune.is_some());
    let _ = app.update(Message::GoBack);
    assert!(app.studio.tune.is_none() && app.studio.page == Page::Wave && app.status == "Back where you were");
    let b = say::Sought::Place(Place::Dial(pad, Page::Wave, 1, 1));
    assert!(through(&app, say::find(b)).is_some());
    for _ in 0..3 {
        let _ = app.update(Message::GoBack);
    }
    assert!(app.view == View::Arrange && app.set == was);
}
