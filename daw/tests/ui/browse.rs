// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Browse: hearing sounds and tunes, and bringing them in.

use super::*;

/// Sounds are listed by what they are, and every name finds its sound again.
#[test]
fn sounds_have_plain_names() {
    use prismo_daw::ui::{choices, instrument_from};
    for c in choices() {
        assert_eq!(instrument_from(&c).unwrap().label(), c);
    }
    assert!(choices().contains(&"Bass · Growling bass".into()));
    // What scripts and older versions call them.
    assert_eq!(instrument_from("Prism · Reese").unwrap().label(), "Bass · Growling bass");
}

#[test]
fn browse_knows_both_names() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::BrowseQuery("reese".into()));
    let mut ui = Simulator::with_size(settings(), SIZE, app.view());
    ui.click("New track").expect("the growling bass is listed");
}

/// Sounds are heard from Browse without being added, and the arrows go down the list.
#[test]
fn hearing_before_adding() {
    use prismo_daw::preview::{self, Hear};
    let mut app = App::new(Set::demo(), None, false);
    let before = app.set.clone();
    let _ = app.update(Message::SetTab(Tab::Browse));
    let list = app.can_hear();
    let first = list[0].clone();
    drive(&mut app, |ui| {
        ui.click("Hear").unwrap();
    });
    assert!(app.hearing(&first));
    let Hear::Sound(label) = &first else { panic!() };
    let inst = prismo_daw::ui::instrument_from(label).unwrap();
    let audio = std::sync::Arc::new(preview::sound(inst, 120.0, 48000.0));
    let _ = app.update(Message::HearLoaded(first.clone(), Ok(audio.clone())));
    assert!(app.heard_so_far().is_some());
    shot(&app, "browse-hear");
    // The next one down; what's late for the last isn't played over it.
    key(&mut app, "Down");
    assert!(app.hearing(&list[1]));
    let _ = app.update(Message::HearLoaded(first, Ok(audio)));
    assert!(app.heard_so_far().is_none());
    // Again to stop it.
    let _ = app.update(Message::Hear(Some(list[1].clone())));
    assert!(!app.hearing(&list[1]));
    assert_eq!(app.set, before, "the song isn't touched");
}

/// Beats and tunes land where they belong, one after another, as notes.
#[test]
fn beats_and_tunes() {
    use prismo_daw::patterns::{ALL, Part};
    let first = |p: Part| ALL.iter().position(|x| x.part == p).unwrap();
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::New);
    for p in [Part::Drums, Part::Bass, Part::Chords, Part::Melody] {
        let _ = app.update(Message::UsePattern(first(p)));
    }
    let names: Vec<&str> = app.set.tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Drums", "Bass", "Chords", "Melody"]);
    assert!(app.set.tracks.iter().all(|t| t.clips.len() == 1 && t.clips[0].start == 0.0));
    // Another of the same goes after the first, on the same track.
    let _ = app.update(Message::UsePattern(first(Part::Drums) + 1));
    assert_eq!(app.set.tracks.len(), 4);
    // The first goes on to the end of the loop, or there would be silence for the rest of it.
    assert_eq!((app.set.tracks[0].clips[0].length, app.set.tracks[0].clips[1].start), (16.0, 16.0));
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::BrowseShelf("Beats & tunes".into()));
    shot(&app, "shelf-beats");
    let _ = app.update(Message::BrowseShelf("Instruments".into()));
    let _ = app.update(Message::BrowseGroup("Pad".into()));
    let pads = app.can_hear();
    assert!(pads.len() >= 8, "{}", pads.len());
    shot(&app, "shelf-pads");
}

/// A loop sets an empty song's tempo, and keeps to one that has its own.
#[test]
fn loops_come_in_on_the_beat() {
    // A kick on each beat at 90, two bars.
    let beat = 48000 * 60 / 90;
    let mut a = vec![0f32; beat * 8 * 2];
    for b in 0..8 {
        for i in 0..1500 {
            a[(b * beat + i) * 2] = 0.8 * (1.0 - i as f32 / 1500.0) * if i % 50 < 25 { 1.0 } else { -1.0 };
        }
    }
    let sound = || {
        let a = std::sync::Arc::new(prismo_daw::pool::Audio::new(a.clone()));
        Message::AudioLoaded(vec![("beat.wav".into(), Ok(a))])
    };
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(sound());
    assert_eq!(app.set.tempo, 112.0, "the song keeps its own");
    let clip = app.set.tracks.last().unwrap().clips[0].clone();
    assert_eq!(clip.length, 8.0);
    assert!((clip.audio.unwrap().warp.unwrap() - 90.0).abs() < 0.1);
    assert!(app.status.contains("stretched"), "{}", app.status);
    go_on(&mut app, Message::New);
    let _ = app.update(sound());
    assert_eq!(app.set.tempo, 90.0);
    assert_eq!(app.set.tracks[0].clips[0].length, 16.0, "all round the loop");
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tempo, 120.0, "one step back");
}

#[test]
fn folders_and_stars() {
    use prismo_daw::preview::Hear;
    use prismo_daw::shelf::{Found, KINDS};
    let mut app = App::new(Set::demo(), None, false);
    app.shelf = Default::default();
    let there = |app: &mut App, s: &str| {
        let mut yes = false;
        drive(app, |ui| yes = ui.find(s.to_string()).is_ok());
        yes
    };
    let _ = app.update(Message::SetTab(Tab::Browse));
    assert!(!there(&mut app, "Starred"), "nothing's starred: it isn't in the way");
    // A folder dropped on the window, or picked.
    let dir = std::path::PathBuf::from("/packs/Techno");
    let _ = app.update(Message::FolderAdded(Some(dir.clone())));
    let mut list: Vec<Found> = (0..900)
        .map(|k| Found::new(dir.join(format!("{}/{} {k:03}.wav", k % 3, ["Kick", "Snare", "Odd"][k % 3]))))
        .collect();
    list.push(Found::new("/home/me/Music/Kick of mine.wav".into()));
    list.sort_by(|a, b| a.path.cmp(&b.path));
    let _ = app.update(Message::BrowseFound(list));
    assert_eq!(app.picked_of, 900, "only that folder's");
    shot(&app, "shelf-folder");
    let kicks = KINDS.iter().position(|k| k.0 == "Kicks").map(|k| k as u8);
    let _ = app.update(Message::SampleKind(kicks));
    assert_eq!(app.picked_of, 300);
    let _ = app.update(Message::BrowseQuery("kick 007".into()));
    assert_eq!(app.picked_of, 0);
    let _ = app.update(Message::BrowseQuery("techno 006".into()));
    assert_eq!(app.picked_of, 1);
    let _ = app.update(Message::BrowseQuery("".into()));
    let _ = app.update(Message::SampleFolder(None));
    assert_eq!(app.picked_of, 301);
    // Stars, on things of any sort, and words for them.
    let kick = Hear::File(dir.join("0/Kick 006.wav")).key();
    let _ = app.update(Message::Star(kick.clone()));
    let _ = app.update(Message::Star(Hear::Pattern(0).key()));
    let _ = app.update(Message::BrowseShelf("Starred".into()));
    let _ = app.update(Message::StarTags(kick.clone(), "Dusty, drop".into()));
    assert_eq!(app.can_hear().len(), 2);
    shot(&app, "shelf-starred");
    let _ = app.update(Message::StarTag(Some("dusty".into())));
    assert_eq!(app.can_hear().len(), 1);
    // The words find it anywhere.
    let _ = app.update(Message::StarTag(None));
    let _ = app.update(Message::BrowseShelf("All".into()));
    let _ = app.update(Message::BrowseQuery("dusty".into()));
    assert!(app.can_hear().contains(&Hear::File(dir.join("0/Kick 006.wav"))));
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
    let _ = app.update(Message::Star(kick));
    let _ = app.update(Message::Star(Hear::Pattern(0).key()));
    let _ = app.update(Message::DropFolder(dir));
    assert_eq!(app.shelf, Default::default());
}

#[test]
fn others_sounds_are_recorded() {
    use prismo_daw::model::{From, Instrument};
    use prismo_daw::ui::{Shares, With};
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.add_track_of("Guest", Kind::Audio, Instrument::kit());
    let _ = app.update(Message::SetTab(Tab::Setup));
    let _ = app.update(Message::KeepTime(With::Link));
    let _ = app.update(Message::Early(prismo_daw::ui::early::Early::Network, true));
    let _ = app.update(Message::Tick);
    let Some(theirs) = prismo_daw::together::Link::join(120.0).map(std::sync::Arc::new) else { return };
    prismo_daw::network::on(&theirs, true);
    let _drums = prismo_daw::network::Sink::new(&theirs, "Drums").unwrap();
    let began = std::time::Instant::now();
    while app.net.there.is_empty() {
        if began.elapsed() > std::time::Duration::from_secs(6) {
            return; // no network here
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        let _ = app.update(Message::Tick);
    }
    shot(&app, "network-setup");
    let choice = app.record_choices(t).into_iter().find(|c| c.1.starts_with("Drums from")).unwrap();
    let _ = app.update(Message::RecordFrom(t, choice.0));
    assert_eq!(app.set.track(t).unwrap().from, From::Net(0));
    assert_eq!(app.set.network[0].what, "Drums");
    // It's still what it was among the choices, and in the file.
    assert!(app.record_choices(t).iter().any(|c| c.0 == From::Net(0)));
    let again = Set::from_json(&app.set.to_json()).unwrap();
    assert_eq!((again.track(t).unwrap().from, again.network), (From::Net(0), app.set.network.clone()));
    let _ = app.update(Message::ShareSound(Shares::Tracks));
    let _ = app.update(Message::KeepTime(With::Alone));
    let _ = app.update(Message::Tick);
    assert!(app.net.there.is_empty());
    shot(&app, "network-gone");
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

/// A sound opened with Prismo has a song of its own; into a song that's going, it's added.
#[test]
fn a_sound_is_opened() {
    let p = std::path::PathBuf::from("/nowhere/My voice.wav");
    let mut app = App::new(Set::demo(), None, false);
    app.home = true;
    let _ = app.update(Message::OpenPath(p.clone()));
    assert!(!app.home && app.set.tracks.is_empty() && app.closing.is_none(), "not the demo");
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetName("Mine".into()));
    let _ = app.update(Message::OpenPath(p));
    assert!(app.set.tracks.len() == 4 && app.closing.is_none(), "nothing's lost, so nothing's asked");
}

/// Sounds dropped together each have a track of their own, all from the same place, in one step.
#[test]
fn dropping_several_sounds() {
    use iced_test::futures::futures::StreamExt;
    let dir = std::env::temp_dir().join(format!("prismo-drop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread().enable_time().build().unwrap();
    let names = ["kick", "bass", "vocal", "guitar"];
    for (i, n) in names.iter().enumerate() {
        let a: Vec<f32> = (0..96000 * (i + 1)).map(|i| (i as f32 * 0.03).sin() * 0.3).collect();
        prismo_daw::pool::write_wav24(&dir.join(format!("{n}.wav")), &a, 48000).unwrap();
    }
    // As the window has them: all the drops, and then whatever comes of them.
    let go = |app: &mut App, ms: Vec<Message>| {
        let mut next = ms;
        while !next.is_empty() {
            let tasks: Vec<_> = next.drain(..).map(|m| app.update(m)).collect();
            for s in tasks.into_iter().filter_map(iced_test::runtime::task::into_stream) {
                for a in rt.block_on(s.collect::<Vec<_>>()) {
                    if let iced_test::runtime::Action::Output(m) = a {
                        next.push(m);
                    }
                }
            }
        }
    };
    let drops: Vec<Message> = names.iter().map(|n| Message::FileDropped(dir.join(format!("{n}.wav")))).collect();
    let mut app = App::new(Set::demo(), None, false);
    go(&mut app, drops.clone());
    let of: Vec<(&str, usize, f64)> =
        app.set.tracks[4..].iter().map(|t| (t.name.as_str(), t.clips.len(), t.clips[0].start)).collect();
    assert_eq!(of, names.map(|n| (n, 1, 0.0)), "{}", app.status);
    assert!(app.status.contains("4 sounds, each on a track of its own"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks.len(), 4, "one step");
    // Onto a chosen track that has room, and then hasn't.
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    go(&mut app, vec![drops[0].clone()]);
    assert_eq!((app.set.tracks.len(), app.set.tracks[4].clips.len()), (5, 1));
    let _ = app.update(Message::SelectTrack(app.set.tracks[4].id));
    go(&mut app, vec![drops[1].clone()]);
    assert_eq!((app.set.tracks.len(), app.set.tracks[4].clips.len()), (6, 1), "not on top of the other");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Sounds are found by what they're like, and a search that finds none says what to do.
#[test]
fn browse_knows_what_sounds_are_like() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Browse));
    for q in
        ["sad", "scary", "808", "kick", "house beat", "trumpet", "soft piano", "8 bit", "jazz", "pianos", "bass guitar"]
    {
        let _ = app.update(Message::BrowseQuery(q.into()));
        assert!(!app.can_hear().is_empty(), "{q}");
    }
    let _ = app.update(Message::BrowseShelf("Instruments".into()));
    let _ = app.update(Message::BrowseQuery("qqqq".into()));
    assert!(app.can_hear().is_empty());
    shot(&app, "nothing-found");
    drive(&mut app, |ui| {
        ui.click("Look everywhere").unwrap();
    });
    drive(&mut app, |ui| {
        ui.click("Clear the search").unwrap();
    });
    assert!(app.can_hear().len() > 100);
}

/// Sounds, beats and files are dragged from Browse onto the song.
#[test]
fn sounds_are_dragged_in() {
    use prismo_daw::preview::Hear;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Browse));
    let at = |lane: usize, beat: f32, app: &App| Point::new(280.0 + beat * app.zoom + 3.0, row_y(lane));
    let let_go = |app: &mut App, p: Point| {
        drive(app, |ui| release(ui, p));
    };
    // Taken hold of by its name.
    let _ = app.update(Message::BrowseQuery("trap".into()));
    let i = prismo_daw::patterns::ALL.iter().position(|p| p.name == "Trap").unwrap();
    drive(&mut app, |ui| {
        let p = ui.find("Trap").unwrap().bounds();
        press(ui, Point::new(p.x + 10.0, p.center_y()));
    });
    assert_eq!(app.holding, Some(Hear::Pattern(i)));
    // A beat, on the drums, further on.
    let p = at(2, 33.0, &app);
    let_go(&mut app, p);
    let drums = &app.set.tracks[2];
    assert!(
        drums.clips.len() == 2 && drums.clips[1].start == 32.0,
        "{:?}",
        drums.clips.iter().map(|c| c.start).collect::<Vec<_>>()
    );
    // A sound, on a track: it plays that now; under them all, it has a track of its own.
    let _ = app.update(Message::PickUp(Hear::Sound("Keys · Church organ".into())));
    let p = at(0, 2.0, &app);
    let_go(&mut app, p);
    assert_eq!(app.set.tracks[0].instrument.label(), "Keys · Church organ");
    let _ = app.update(Message::PickUp(Hear::Sound("Real · Marimba".into())));
    let n = app.set.tracks.len();
    let p = Point::new(700.0, row_y(4) + 60.0);
    let_go(&mut app, p);
    assert_eq!((app.set.tracks.len(), app.set.tracks[n].instrument.label().as_str()), (n + 1, "Real · Marimba"));
    // A bass line on nothing gets a track, though there's a bass already.
    let line = prismo_daw::patterns::ALL.iter().position(|p| p.name == "Walking").unwrap();
    let _ = app.update(Message::PickUp(Hear::Pattern(line)));
    let _ = app.update(Message::DropOn(None, 4.0));
    assert_eq!(app.set.tracks.len(), n + 2);
    // A beat isn't for a pad: it gets its own drums, where it was let go.
    let pad = app.set.tracks[0].clone();
    let _ = app.update(Message::PickUp(Hear::Pattern(i)));
    let p = at(0, 17.0, &app);
    let_go(&mut app, p);
    assert_eq!(app.set.tracks[0], pad);
    assert_eq!((app.set.tracks.len(), app.set.tracks[n + 2].clips[0].start), (n + 3, 16.0));
    // A recording goes where it was let go, whatever's clicked while it loads; one that can't be
    // read doesn't leave its place to the next.
    let sound = std::sync::Arc::new(prismo_daw::pool::Audio::new(vec![0.1; 96000]));
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let voice = app.track.unwrap();
    let _ = app.update(Message::PickUp(Hear::File("words.wav".into())));
    let _ = app.update(Message::DropOn(Some(voice), 6.0));
    app.track = None;
    let _ = app.update(Message::AudioLoaded(vec![("words.wav".into(), Ok(sound.clone()))]));
    assert_eq!(app.set.track(voice).unwrap().clips.iter().map(|c| c.start).collect::<Vec<_>>(), [6.0]);
    let _ = app.update(Message::PickUp(Hear::File("gone.wav".into())));
    let _ = app.update(Message::DropOn(Some(voice), 30.0));
    let _ = app.update(Message::AudioLoaded(vec![("gone.wav".into(), Err("no such file".into()))]));
    (app.track, app.playhead) = (Some(voice), 12.0);
    let _ = app.update(Message::AudioLoaded(vec![("words.wav".into(), Ok(sound))]));
    assert_eq!(app.set.track(voice).unwrap().clips.last().unwrap().start, 12.0);
    // Let go of nowhere, it says how.
    let _ = app.update(Message::PickUp(Hear::Pattern(i)));
    let was = app.set.clone();
    let _ = app.update(Message::TrackDrop);
    assert!(app.holding.is_none() && app.set == was && app.status.contains("drag it up"), "{}", app.status);
}

/// A name in Browse that's only clicked is heard; a recording goes in the square it's let go over.
#[test]
fn a_name_is_clicked_to_hear_it() {
    use prismo_daw::{preview::Hear, ui::View};
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Browse));
    let _ = app.update(Message::BrowseQuery("trap".into()));
    let was = app.set.clone();
    let m = drive(&mut app, |ui| {
        let p = ui.find("Trap").unwrap().bounds();
        click(ui, Point::new(p.x + 10.0, p.center_y()));
    });
    assert!(matches!(m[..], [Message::PickUp(_), Message::PutDown(_)]), "{m:?}");
    assert!(app.holding.is_none() && app.set == was);
    assert!(matches!(app.heard.as_ref().map(|h| &h.what), Some(Hear::Pattern(_))));
    // Onto the grid
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let col = app.set.tracks.len() - 1;
    let sound = std::sync::Arc::new(prismo_daw::pool::Audio::new(vec![0.1; 96000]));
    let _ = app.update(Message::PickUp(Hear::File("words.wav".into())));
    drive(&mut app, |ui| release(ui, square(col, 3, false)));
    let _ = app.update(Message::AudioLoaded(vec![("words.wav".into(), Ok(sound))]));
    let t = &app.set.tracks[col];
    assert!(t.clips.is_empty() && t.slots.len() == 1);
    assert_eq!(app.set.scenes.iter().position(|s| s.id == t.slots[0].scene), Some(3));
}

/// One click on a sound in Browse is to hear it; two, to use it.
#[test]
fn a_double_click_in_browse_adds_it() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::BrowseShelf("Instruments".into()));
    let click = |app: &mut App, name: &str| {
        drive(app, |ui| {
            ui.click(name).unwrap();
        })
    };
    let had = app.set.tracks.len();
    click(&mut app, "Harp");
    assert_eq!(app.set.tracks.len(), had, "once is to listen");
    click(&mut app, "Harpsichord");
    assert_eq!(app.set.tracks.len(), had, "nor is it two different ones");
    click(&mut app, "Harpsichord");
    assert_eq!(app.set.tracks.len(), had + 1);
    // A third is a first again.
    click(&mut app, "Harpsichord");
    assert_eq!(app.set.tracks.len(), had + 1);
    let _ = app.update(Message::BrowseShelf("Beats & tunes".into()));
    let clips = |a: &App| a.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let was = clips(&app);
    click(&mut app, "Trap");
    click(&mut app, "Trap");
    assert!(clips(&app) > was, "{}", app.status);
}

/// An .sfz with two ways to be played, and its one recording, in a folder of its own.
fn an_sfz(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("prismo-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    let tone: Vec<f32> = (0..96000).map(|i| (i as f32 / 2.0 * 0.03).sin() * 0.4).collect();
    std::fs::write(dir.join("lib/a.wav"), prismo_daw::audio::wav(&tone, 48000)).unwrap();
    let text = "<global> sample=a.wav\n<group> sw_last=1 sw_label=Long\n<region>\n<group> sw_last=2 sw_label=Pluck\n<region>\n";
    std::fs::write(dir.join("lib/Fiddle.sfz"), text).unwrap();
    dir
}

/// Till what's read in the background has been.
fn wait_for(app: &mut App, done: impl Fn(&App) -> bool) {
    for _ in 0..500 {
        let _ = app.update(Message::Tick);
        if done(app) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("it never came: {}", app.status);
}

/// A SoundFont or an .sfz is chosen, heard, given to a track, saved and found again.
#[test]
fn instruments_from_a_file() {
    use prismo_daw::ui::fonts::FontDo;
    let dir = an_sfz("font");
    let path = dir.join("lib/Fiddle.sfz");
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::BrowseShelf("SoundFonts".into()));
    shot(&app, "shelf-fonts-none");
    let _ = app.update(Message::Font(FontDo::Read(path.clone(), prismo_daw::fonts::contents(&path))));
    assert_eq!(app.can_hear().len(), 2);
    shot(&app, "shelf-fonts");
    assert_eq!(app.can_hear()[1].name(), "Fiddle (Pluck)");

    // On a new track, named for it. It's read in its own time.
    let before = app.set.tracks.len();
    drive(&mut app, |ui| {
        ui.click("New track").unwrap();
    });
    let t = app.set.tracks[before].clone();
    assert_eq!((t.name.as_str(), t.instrument.label().as_str()), ("Fiddle (Long)", "SFZ · Fiddle (Long)"));
    assert!(!t.instrument.values().is_empty());
    shot(&app, "font-track");

    // The rest of the file is what's next to it.
    let _ = app.update(Message::SetInstrument(t.id, "SFZ · Fiddle (Pluck)".into()));
    let now = app.set.track(t.id).unwrap().instrument.clone();
    assert!(matches!(&now, Instrument::Font { preset, .. } if preset == "2"), "{now:?}");
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.track(t.id).unwrap().instrument, t.instrument);

    // Copied beside the song, it's there wherever the two are taken.
    let song = dir.join("song/Tune.prismo");
    std::fs::create_dir_all(song.parent().unwrap()).unwrap();
    app.path = Some(song.clone());
    let _ = app.update(Message::Collect);
    assert!(dir.join("song/Samples/Fiddle/a.wav").is_file(), "{}", app.status);
    std::fs::rename(dir.join("song"), dir.join("moved")).unwrap();
    std::fs::remove_dir_all(dir.join("lib")).unwrap();
    let mut set = Set::from_json(&std::fs::read_to_string(dir.join("moved/Tune.prismo")).unwrap()).unwrap();
    assert!(prismo_daw::mine::locate(&mut set, &dir.join("moved")).is_empty());
    let Instrument::Font { path, .. } = &set.track(t.id).unwrap().instrument else { panic!() };
    assert_eq!(std::path::Path::new(path), dir.join("moved/Samples/Fiddle/Fiddle.sfz"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A song that's opened has what's in its files read; one that's gone is said to be, once.
#[test]
fn songs_with_files() {
    let dir = an_sfz("gone");
    let path = dir.join("lib/Fiddle.sfz");
    let all = prismo_daw::fonts::contents(&path).unwrap();
    let mut set = Set::demo();
    set.tracks[0].instrument = prismo_daw::fonts::instrument(&path, &all[0]);
    let bass = set.tracks[1].id;
    let mut app = App::new(set.clone(), None, false);
    let _ = app.update(Message::SetInstrument(bass, "Synth · Bell".into()));
    wait_for(&mut app, |a| a.status == "Fiddle (Long) is ready");
    assert_eq!(app.fonts[0].sounds.len(), 2);

    std::fs::remove_dir_all(&dir).unwrap();
    let Instrument::Font { path, .. } = &mut set.tracks[0].instrument else { panic!() };
    path.push_str(".gone.sfz");
    let mut app = App::new(set, None, false);
    let _ = app.update(Message::SetInstrument(bass, "Synth · Bell".into()));
    wait_for(&mut app, |a| a.status.starts_with("Couldn't read Fiddle (Long)"));
    let _ = app.update(Message::SetInstrument(bass, "Synth · Bell".into()));
    assert!(!app.status.starts_with("Reading"), "{}", app.status);
}
