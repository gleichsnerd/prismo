// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The window, driven headless: clicks and drags go through iced's simulator, the messages
//! they make go back into the app, and screenshots land in `target/ui/` to look at (set
//! ICED_TEST_BACKEND=tiny-skia to draw them without a GPU).

use iced::{Point, Settings, Size, mouse};
use iced_test::simulator::Simulator;
use prismo_daw::model::{Instrument, Kind, Set, Target};
use prismo_daw::ui::{App, Message, Tab, View, arrange::HEADER, style, timeline};

/// Whether letters play notes is the whole program's: tests that turn it on take turns.
static PIANO: std::sync::Mutex<()> = std::sync::Mutex::new(());

const SIZE: Size = Size { width: 1480.0, height: 940.0 };

fn settings() -> Settings {
    Settings {
        fonts: style::FONTS.iter().map(|f| (*f).into()).collect(),
        default_font: style::SANS,
        ..Settings::default()
    }
}

/// To another song, whatever becomes of this one.
fn go_on(app: &mut App, m: Message) {
    let _ = app.update(m);
    if app.closing.is_some() {
        let _ = app.update(Message::Close(prismo_daw::ui::Close::Lose));
    }
}

/// Run `events` against the app's view, then apply the messages they made.
fn drive(app: &mut App, events: impl FnOnce(&mut Simulator<'_, Message>)) -> Vec<Message> {
    let messages: Vec<Message> = {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        events(&mut ui);
        ui.into_messages().collect()
    };
    for m in &messages {
        let _ = app.update(m.clone());
    }
    messages
}

fn shot(app: &App, name: &str) {
    let mut ui = Simulator::with_size(settings(), SIZE, app.view());
    let snap = ui.snapshot(&app.theme()).expect("a snapshot");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui");
    let _ = std::fs::create_dir_all(&dir);
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        if e.file_name().to_string_lossy().starts_with(&format!("{name}-")) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    assert!(snap.matches_image(dir.join(format!("{name}.png"))).unwrap());
}

#[test]
fn the_demo_set() {
    let app = App::new(Set::demo(), None, false);
    shot(&app, "timeline");
}

const TOP: f32 = 86.0; // the lanes' top: under the transport and the ruler
const PANEL_TOP: f32 = 582.0;

fn press(ui: &mut Simulator<'_, Message>, p: Point) {
    ui.point_at(p);
    ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))]);
}
fn release(ui: &mut Simulator<'_, Message>, p: Point) {
    ui.point_at(p);
    ui.simulate([
        iced::Event::Mouse(mouse::Event::CursorMoved { position: p }),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ]);
}
fn drag(ui: &mut Simulator<'_, Message>, from: Point, to: Point) {
    press(ui, from);
    for i in 1..=4 {
        let t = i as f32 / 4.0;
        let p = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        ui.point_at(p);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
    }
    release(ui, to);
}
fn click(ui: &mut Simulator<'_, Message>, p: Point) {
    press(ui, p);
    release(ui, p);
}
fn right_click(ui: &mut Simulator<'_, Message>, p: Point) {
    ui.point_at(p);
    ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))]);
}
// the icons in the top bar
const LOOP: Point = Point::new(474.0, 23.0);
const METRONOME: Point = Point::new(508.0, 23.0);
fn beat_x(app: &App, beat: f64) -> f32 {
    HEADER + ((beat - app.scroll) * app.zoom as f64) as f32
}
fn row_y(lane: usize) -> f32 {
    TOP + lane as f32 * timeline::ROW + timeline::ROW / 2.0
}

#[test]
fn transport_and_tracks() {
    let mut app = App::new(Set::demo(), None, false);
    drive(&mut app, |ui| {
        click(ui, LOOP);
    });
    assert!(!app.set.looping);
    drive(&mut app, |ui| {
        click(ui, METRONOME);
    });
    assert!(app.set.metronome);
    drive(&mut app, |ui| {
        ui.click("+").unwrap();
    });
    assert_eq!(app.set.tempo, 113.0);
    drive(&mut app, |ui| {
        ui.click("Play").unwrap();
    });
    assert!(!app.playing, "there's nothing here to play through");
    app.playing = true;
    drive(&mut app, |ui| {
        ui.click("Pause").unwrap();
    });
    assert!(!app.playing);
    let m = drive(&mut app, |ui| {
        ui.click("Mute").unwrap();
    });
    assert!(matches!(m[..], [Message::Mute(_)]));
    assert!(app.set.tracks[0].mute);
    drive(&mut app, |ui| {
        assert!(ui.find("Group").is_err(), "not till it's asked for");
        ui.click("More…").unwrap();
    });
    drive(&mut app, |ui| {
        ui.click("Group").unwrap();
    });
    let g = app.set.tracks.iter().find(|t| t.kind == Kind::Group).expect("a group");
    assert!(app.set.tracks[0].id == g.id && app.set.tracks[1].output == Some(g.id), "it took the selected track in");
    for _ in 0..5 {
        let _ = app.update(Message::Undo);
    }
    assert_eq!(app.set, Set::demo());
}

#[test]
fn clips_on_the_timeline() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    // double-click an empty stretch of the bass lane: a two-bar clip at bar 5, opened
    let p = Point::new(beat_x(&app, 17.5), row_y(1));
    drive(&mut app, |ui| {
        press(ui, p);
        release(ui, p);
        press(ui, p);
        release(ui, p);
    });
    let (t, c) = app.set.clip(app.open.expect("opened")).unwrap();
    assert_eq!((t.id, c.start, c.length), (bass, 16.0, 8.0));
    let made = c.id;
    // drag it two bars right and down onto the drums
    let (from, to) = (Point::new(beat_x(&app, 18.0), row_y(1)), Point::new(beat_x(&app, 26.0), row_y(2)));
    drive(&mut app, |ui| drag(ui, from, to));
    let (t, c) = app.set.clip(made).unwrap();
    assert_eq!((t.name.as_str(), c.start), ("Drums", 24.0));
    // trim its right edge to three bars
    let (a, b) = (Point::new(beat_x(&app, 32.0) - 3.0, row_y(2)), Point::new(beat_x(&app, 36.0), row_y(2)));
    drive(&mut app, |ui| drag(ui, a, b));
    assert_eq!(app.set.clip(made).unwrap().1.length, 12.0);
    // split at the playhead, then join
    let _ = app.update(Message::Seek(28.0));
    let _ = app.update(Message::Split);
    assert!(app.selected.len() == 1 && app.selected != [made], "the part after the cut");
    let _ = app.update(Message::ToggleClip(made));
    let _ = app.update(Message::Join);
    assert_eq!(app.set.clip(made).unwrap().1.length, 12.0);
    // the ruler: a click moves the playhead, a drag sets the loop
    let ry = TOP - 14.0;
    let at = Point::new(beat_x(&app, 6.0), ry);
    drive(&mut app, |ui| {
        press(ui, at);
        release(ui, at);
    });
    assert_eq!(app.playhead, 6.0);
    let (a, b) = (Point::new(beat_x(&app, 4.0), ry), Point::new(beat_x(&app, 12.0), ry));
    drive(&mut app, |ui| drag(ui, a, b));
    assert_eq!((app.set.loop_start, app.set.loop_end), (4.0, 12.0));
    // box-select everything in bars 1-2 of the first two tracks
    let (a, b) = (Point::new(beat_x(&app, 17.0), row_y(0) - 30.0), Point::new(beat_x(&app, 6.0), row_y(1)));
    drive(&mut app, |ui| drag(ui, a, b));
    assert_eq!(app.selected.len(), 2);
    // copy and paste at bar 9
    let _ = app.update(Message::Copy);
    let _ = app.update(Message::Seek(32.0));
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let _ = app.update(Message::Paste);
    assert_eq!(app.selected.len(), 2);
    assert!(app.selected.iter().all(|c| app.set.clip(*c).unwrap().1.start == 32.0));
    shot(&app, "arranged");
}

#[test]
fn automation_lanes() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::ShowLane(pad, "Volume".into()));
    // the volume lane sits under the pad's row: click in it to add a point
    let y = TOP + timeline::ROW + timeline::LANE / 2.0;
    let p = Point::new(beat_x(&app, 8.0), y);
    drive(&mut app, |ui| {
        press(ui, p);
        release(ui, p);
    });
    let lane = app.set.tracks[0].lane(&Target::Volume).expect("a lane");
    assert_eq!(lane.points.len(), 1);
    assert_eq!(lane.points[0].beat, 8.0);
    let _ = app.update(Message::AddPoint { track: pad, target: Target::Volume, beat: 0.0, value: -30.0 });
    shot(&app, "automation");
    let _ = app.update(Message::ShowLane(pad, "Pan".into()));
    let _ = app.update(Message::LaneShape(pad, Target::Pan, 0));
    let lane = app.set.tracks[0].lane(&Target::Pan).expect("a pan lane");
    assert!(lane.points.len() > 30, "{}", lane.points.len());
    let max = lane.points.iter().map(|p| p.value).fold(f32::MIN, f32::max);
    assert!(max > 0.0 && max <= 1.0);
    shot(&app, "automation-shape");
}

#[test]
fn the_drum_grid() {
    let mut app = App::new(Set::demo(), None, false);
    let beat = app.set.tracks[2].clips[0].id;
    let _ = app.update(Message::OpenClip(beat));
    let notes = |app: &App| app.set.clip(beat).unwrap().1.notes.clone();
    let n = notes(&app).len();
    // a clap (39) on step 3, accented, flammed, at 75%
    let _ = app.update(Message::GridPaint { key: 39, from: 0.5, to: 0.5, step: 0.25, on: true });
    let _ = app.update(Message::GridAccent(39, 0.5));
    let _ = app.update(Message::GridFlam(39, 0.5));
    let _ = app.update(Message::GridChance(39, 0.5));
    let c = notes(&app).into_iter().find(|x| x.key == 39 && x.start == 0.5).unwrap();
    assert_eq!((c.velocity, c.flam, c.chance), (1.0, true, 0.75));
    assert_eq!(notes(&app).len(), n + 1);
    shot(&app, "drum-grid");
    // the clip written as Wish
    let _ = app.update(Message::ClipWish);
    let _ = app.update(Message::ClipRun(false));
    let c = app.set.clip(beat).unwrap().1.clone();
    assert!(c.script.is_some() && !c.notes.is_empty(), "{}", app.status);
    shot(&app, "clip-wish");
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::ClipWish);
    let _ = app.update(Message::GridPaint { key: 39, from: 0.5, to: 0.5, step: 0.25, on: false });
    assert_eq!(notes(&app).len(), n);
}

#[test]
fn notes_in_the_piano_roll() {
    let mut app = App::new(Set::demo(), None, false);
    let keys = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::OpenClip(keys));
    let _ = app.update(Message::ScaleRoot("A".into()));
    let _ = app.update(Message::ScaleKind("Minor".into()));
    shot(&app, "piano-roll");
    let roll_top = PANEL_TOP + 32.0;
    let width = SIZE.width - prismo_daw::ui::roll::KEYS;
    let x = |b: f64| prismo_daw::ui::roll::KEYS + (b / 8.0) as f32 * width;
    let top = app.top;
    let y = |k: u8| roll_top + (top as f32 - k as f32) * prismo_daw::ui::roll::NOTE_ROW + 7.0;
    let before = app.set.clip(keys).unwrap().1.notes.len();
    // draw a note at beat 2.5, key 64, a beat long
    let (a, b) = (Point::new(x(2.55), y(64)), Point::new(x(3.45), y(64)));
    drive(&mut app, |ui| drag(ui, a, b));
    let notes = &app.set.clip(keys).unwrap().1.notes;
    assert_eq!(notes.len(), before + 1);
    let n = notes.last().unwrap();
    assert_eq!((n.key, n.start, n.length), (64, 2.5, 1.0));
    // move the first note (69 at beat 0) up two and right a beat
    let (a, b) = (Point::new(x(0.3), y(69)), Point::new(x(1.3), y(71)));
    drive(&mut app, |ui| drag(ui, a, b));
    let n = &app.set.clip(keys).unwrap().1.notes[0];
    assert_eq!((n.key, n.start), (71, 1.0));
    // delete it (it's selected), then quantize and transpose all
    let _ = app.update(Message::DeleteSelected);
    assert_eq!(app.set.clip(keys).unwrap().1.notes.len(), before);
    let _ = app.update(Message::SelectNotes(vec![]));
    let _ = app.update(Message::Transpose(12));
    assert!(app.set.clip(keys).unwrap().1.notes.iter().any(|n| n.key == 76 + 12 || n.key == 64 + 12));
    shot(&app, "piano-roll-edited");
}

#[test]
fn devices_and_the_mixer() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let bass = app.set.tracks[1].id;
    let drums = app.set.tracks[2].id;
    let _ = app.update(Message::SelectTrack(bass));
    for d in ["Parametric EQ", "Compressor", "Delay"] {
        let _ = app.update(Message::AddDevice(bass, d.into()));
    }
    let comp = app.set.track(bass).unwrap().devices[1].id;
    let _ = app.update(Message::Sidechain(comp, "Drums".into()));
    assert_eq!(app.set.track(bass).unwrap().devices[1].sidechain, Some(drums));
    let eq = app.set.track(bass).unwrap().devices[0].id;
    let _ = app.update(Message::DeviceParam(eq, 7, 9.0));
    let _ = app.update(Message::Released);
    shot(&app, "devices");
    // an LFO on the delay's mix and the bass's volume
    let delay = app.set.track(bass).unwrap().devices[2].id;
    let _ = app.update(Message::ModRoute(bass, Target::Device { device: delay, param: 0 }));
    let _ = app.update(Message::ModRoute(bass, Target::Volume));
    let m = &app.set.track(bass).unwrap().mods;
    assert_eq!((m.len(), m[0].routes.len()), (1, 2));
    let _ = app.update(Message::AddMod(bass, true));
    assert_eq!(app.set.track(bass).unwrap().mods.len(), 2);
    let lfo = app.set.track(bass).unwrap().mods[0].id;
    let _ = app.update(Message::ModSelect(lfo));
    let _ = app.update(Message::ModWave(bass, lfo, prismo_daw::model::Wave::Triangle));
    shot(&app, "modulators");
    let _ = app.update(Message::AddModOf(bass, "Steps".into()));
    shot(&app, "modulator-steps");
    let _ = app.update(Message::AddModOf(bass, "Wish".into()));
    let w = app.set.track(bass).unwrap().mods.last().unwrap().id;
    let _ = app.update(Message::ModExpr(bass, w, "x * 2 - 1".into()));
    match &app.set.track(bass).unwrap().mods.last().unwrap().source {
        prismo_daw::model::Source::Wish { table, .. } => assert!((table[0] + 1.0).abs() < 1e-6 && table.len() == 256),
        _ => panic!(),
    }
    shot(&app, "modulator-wish");
    // MIDI learn: move the pad's fader, then CC 21; the knob then moves it
    let _ = app.update(Message::Learn);
    let _ = app.update(Message::Volume(pad, -3.0));
    let _ = app.update(Message::Released);
    let _ = app.update(Message::MidiIn([0xb0, 21, 64]));
    assert_eq!(app.set.mappings.len(), 1);
    let _ = app.update(Message::MidiIn([0xb0, 21, 0]));
    assert_eq!(app.set.track(pad).unwrap().volume, -60.0);
    let _ = app.update(Message::MidiIn([0xb0, 21, 127]));
    assert!((app.set.track(pad).unwrap().volume - 6.0).abs() < 1e-4);
    let _ = app.update(Message::SetTab(Tab::Setup));
    shot(&app, "setup");
    let _ = app.update(Message::Bounce);
    let _ = app.update(Message::ExportFormat("FLAC 24-bit".into()));
    let _ = app.update(Message::ExportLufs("-14 LUFS (streaming)".into()));
    let o = app.export.unwrap();
    assert_eq!((o.format, o.lufs), (prismo_daw::export::Format::Flac24, Some(-14.0)));
    shot(&app, "export");
    let _ = app.update(Message::ExportClose);
    let _ = app.update(Message::SetTab(Tab::History));
    shot(&app, "history");
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::BrowseQuery("glass".into()));
    shot(&app, "browse");
    let n = app.set.tracks.len();
    let _ = app.update(Message::UseInstrument("Prism · Glass pad".into(), true));
    assert_eq!(app.set.tracks.len(), n + 1);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Paper(true));
    shot(&app, "paper");
    let _ = app.update(Message::Paper(false));
    let _ = app.update(Message::AddTrack(Kind::Return, Instrument::kit()));
    let _ = app.update(Message::AddSend(pad, "Reverb".into()));
    assert_eq!(app.set.track(pad).unwrap().sends.len(), 1);
    let _ = app.update(Message::SetView(View::Mixer));
    shot(&app, "mixer");
    // the stage: X/Y on the pad's volume and pan
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::AddMarker(0.0));
    let _ = app.update(Message::SetView(View::Stage));
    let _ = app.update(Message::XyTarget(false, "Pan".into()));
    let _ = app.update(Message::XyTarget(true, "Volume".into()));
    let _ = app.update(Message::XyMove(1.0, 0.0));
    let _ = app.update(Message::Released);
    let t = app.set.track(pad).unwrap();
    assert_eq!((t.pan, t.volume), (1.0, -60.0));
    let _ = app.update(Message::XyMove(0.25, 0.75));
    let _ = app.update(Message::Released);
    shot(&app, "stage");
    let _ = app.update(Message::SetView(View::Score));
    shot(&app, "score");
    let _ = app.update(Message::Help(Some(1)));
    shot(&app, "help-tour");
    let _ = app.update(Message::Help(Some(3)));
    shot(&app, "help-song");
    let _ = app.update(Message::Help(Some(prismo_daw::ui::help::TOUR.len())));
    shot(&app, "help-wish");
    let _ = app.update(Message::Help(None));
    let _ = app.update(Message::SetView(View::Mixer));
    let _ = app.update(Message::SetTab(Tab::Song));
    let _ = app.update(Message::AddTempo);
    let _ = app.update(Message::AddMarker(16.0));
    shot(&app, "song");
    let _ = app.update(Message::SetTab(Tab::Script));
    let _ = app.update(Message::ScriptRun);
    let _ = app.update(Message::ReplInput("host.tracks()".into()));
    let _ = app.update(Message::ReplRun);
    assert!(app.script_log.iter().any(|l| l.contains("Pad")), "{:?}", app.script_log);
    let before = app.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let _ = app.update(Message::ScriptBake);
    assert!(app.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>() > before, "{:?}", app.script_log);
    shot(&app, "wish");
    let _ = app.update(Message::OpenPalette);
    let _ = app.update(Message::PaletteQuery("add re".into()));
    shot(&app, "palette");
    let n = app.set.tracks.len();
    let _ = app.update(Message::PaletteRun(0));
    assert!(app.set.tracks.len() == n + 1 || app.set.track(bass).unwrap().devices.len() == 4);
    let n2 = app.set.tracks.len();
    let _ = app.update(Message::ShowHome);
    shot(&app, "home");
    go_on(&mut app, Message::Template("band".into()));
    assert!(
        !app.home && app.set.tracks.iter().filter(|t| t.kind == Kind::Audio).count() == 4 && app.set.tracks.len() != n2
    );
}

#[test]
fn a_set_saves_and_opens() {
    let mut app = App::new(Set::demo(), None, false);
    let path = std::env::temp_dir().join("prismo-ui-test.json");
    let _ = app.update(Message::Saved(Some(path.clone())));
    let text = std::fs::read_to_string(&path).unwrap();
    let mut other = App::new(Set::default(), None, false);
    let _ = other.update(Message::Opened(Some((path.clone(), text))));
    assert_eq!(other.set, app.set);
    assert!(other.title().contains("prismo-ui-test"));
    let _ = std::fs::remove_file(path);
}

/// Sounds are listed by what they are, and every name finds its sound again.
#[test]
fn sounds_have_plain_names() {
    use prismo_daw::ui::{choices, instrument_from};
    for c in choices() {
        assert_eq!(instrument_from(&c).unwrap().label(), c);
    }
    assert!(choices().contains(&"Bass · Growling bass".into()));
    // what scripts and older versions call them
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

#[test]
fn picking_a_sound_picks_its_track() {
    let mut app = App::new(Set::demo(), None, false);
    let (pad, bass) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetInstrument(bass, "Synth · Bell".into()));
    assert_eq!(app.track, Some(bass));
}

/// An empty track has a button for its first clip: one click, no knack to it.
#[test]
fn a_first_clip_is_one_click() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    drive(&mut app, |ui| {
        ui.click("Make your first beat").unwrap();
    });
    drive(&mut app, |ui| click(ui, Point::new(336.0, 257.0)));
    let (t, c) = app.set.clip(app.open.unwrap()).unwrap();
    assert_eq!((t.name.as_str(), c.start), ("Bass", 0.0));
    // with a clip there, a click there is only a click
    let n = app.set.all_tracks().map(|t| t.clips.len()).sum::<usize>();
    drive(&mut app, |ui| click(ui, Point::new(800.0, 257.0)));
    assert_eq!(app.set.all_tracks().map(|t| t.clips.len()).sum::<usize>(), n);
}

/// A newcomer's way through the first steps, clicking what's on screen.
#[test]
fn the_first_steps() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    shot(&app, "start-first-time");
    drive(&mut app, |ui| {
        ui.click("Make your first beat").unwrap();
    });
    assert!(!app.home && app.steps.is_some() && app.open.is_some(), "a drum clip's open");
    shot(&app, "steps-start");
    let done = |app: &App| app.steps.as_ref().unwrap().done;
    // three squares of the grid
    for x in [130.0, 300.0, 470.0] {
        drive(&mut app, |ui| click(ui, Point::new(x, PANEL_TOP + 60.0)));
    }
    assert!(done(&app)[0], "a beat's drawn");
    drive(&mut app, |ui| {
        ui.click("Play").unwrap();
    });
    // nothing to play through here: Play goes where that's put right, and claims nothing
    assert_eq!((app.tab, app.playing, done(&app)[1]), (Tab::Setup, false, false));
    app.playing = true;
    let _ = app.update(Message::Noop);
    assert!(done(&app)[1]);
    // the strip's own button goes to the next step: an empty bass clip, open
    drive(&mut app, |ui| {
        ui.click("Show me").unwrap();
    });
    let (t, c) = app.set.clip(app.open.unwrap()).unwrap();
    assert_eq!((t.name.as_str(), c.start, c.notes.len()), ("Bass", 0.0, 0));
    for x in [300.0, 700.0] {
        drive(&mut app, |ui| click(ui, Point::new(x, PANEL_TOP + 100.0)));
    }
    assert!(done(&app)[2], "notes in the bass");
    shot(&app, "steps-bass");
    let bass = app.track.unwrap();
    let _ = app.update(Message::SetInstrument(bass, "Synth · Glass pad".into()));
    assert!(done(&app)[3]);
    let _ = app.update(Message::AddDevice(bass, "Delay".into()));
    assert!(done(&app)[4]);
    // twice as long, and the loop with it
    assert_eq!((app.set.length(), app.set.loop_end), (4.0, 4.0));
    drive(&mut app, |ui| {
        ui.click("Show me").unwrap();
    });
    assert!(done(&app)[5]);
    assert_eq!((app.set.length(), app.set.loop_end), (8.0, 8.0));
    let _ = app.update(Message::Undo);
    assert_eq!((app.set.length(), app.set.loop_end), (4.0, 4.0), "one step back undoes both");
    // a loop round part of it stays where it was put
    let _ = app.update(Message::SetLoop(0.0, 2.0));
    let _ = app.update(Message::Duplicate);
    assert_eq!(app.set.loop_end, 2.0);
    let path = std::env::temp_dir().join("prismo-first-steps.json");
    let _ = app.update(Message::Saved(Some(path.clone())));
    let _ = std::fs::remove_file(path);
    assert!(done(&app).iter().all(|d| *d));
    shot(&app, "steps-done");
    drive(&mut app, |ui| {
        ui.click("Done").unwrap();
    });
    assert!(app.steps.is_none());
}

#[test]
fn right_click_menus() {
    let mut app = App::new(Set::demo(), None, false);
    let n = app.set.tracks[0].clips.len();
    let p = Point::new(beat_x(&app, 2.0), row_y(0));
    drive(&mut app, |ui| right_click(ui, p));
    shot(&app, "menu-clip");
    drive(&mut app, |ui| {
        ui.click("Duplicate").unwrap();
    });
    assert!(app.menu.is_none() && app.set.tracks[0].clips.len() == n + 1);
    // a press outside only closes it
    drive(&mut app, |ui| right_click(ui, p));
    let before = app.set.clone();
    drive(&mut app, |ui| click(ui, Point::new(1200.0, 700.0)));
    assert!(app.menu.is_none() && app.set == before);
    // a track's, from its header; the copy keeps its effects and what they're tied to
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::AddDevice(pad, "Delay".into()));
    let d = app.set.tracks[0].devices[0].id;
    let _ = app.update(Message::AddPoint {
        track: pad,
        target: Target::Device { device: d, param: 0 },
        beat: 0.0,
        value: 0.5,
    });
    drive(&mut app, |ui| right_click(ui, Point::new(40.0, row_y(0) + 38.0)));
    shot(&app, "menu-track");
    drive(&mut app, |ui| {
        ui.click("Duplicate the track").unwrap();
    });
    let t = &app.set.tracks[1];
    assert_eq!(t.name, "Pad 2");
    assert!(t.devices[0].id != d);
    assert_eq!(t.automation[0].target, Target::Device { device: t.devices[0].id, param: 0 });
    let ids: Vec<u64> = app.set.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
    assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), ids.len(), "no id twice");
    // an empty place on a lane
    let p = Point::new(beat_x(&app, 40.0), row_y(2));
    drive(&mut app, |ui| right_click(ui, p));
    drive(&mut app, |ui| {
        ui.click("Add a clip here").unwrap();
    });
    assert_eq!(app.set.clip(app.open.unwrap()).unwrap().1.start, 40.0);
}

#[test]
fn an_empty_project_says_what_to_do() {
    let mut app = App::new(Set::default(), None, false);
    shot(&app, "empty");
    drive(&mut app, |ui| {
        ui.click("A kit and a grid to click").unwrap();
    });
    assert_eq!(app.set.tracks.len(), 1);
    shot(&app, "one-track");
    // at the narrowest the window goes
    for (w, h) in [(1100.0, 700.0), (1280.0, 800.0)] {
        let _ = app.update(Message::Resized(Size::new(w, h)));
        let mut ui = Simulator::with_size(settings(), Size::new(w, h), app.view());
        // the last button in the bar is still there to press, and in its place
        ui.click("?").unwrap();
        let m: Vec<Message> = ui.into_messages().collect();
        assert!(matches!(m[..], [Message::Help(Some(0))]), "{w}: {m:?}");
        let mut ui = Simulator::with_size(settings(), Size::new(w, h), app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/narrow{w}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("narrow{w}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
    }
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    let _ = app.update(Message::SetView(View::Studio));
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
    let _ = app.update(Message::StudioPage(prismo_daw::studio::Page::Motion));
    // and the Studio, at its busiest
    for (w, h) in [(1100.0, 700.0), (1280.0, 800.0)] {
        let _ = app.update(Message::Resized(Size::new(w, h)));
        let mut ui = Simulator::with_size(settings(), Size::new(w, h), app.view());
        // the last button in the bar is still there to press, and in its place
        ui.click("?").unwrap();
        let m: Vec<Message> = ui.into_messages().collect();
        assert!(matches!(m[..], [Message::Help(Some(0))]), "{w}: {m:?}");
        let mut ui = Simulator::with_size(settings(), Size::new(w, h), app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/narrow-studio{w}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("narrow-studio{w}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
    }
    let _ = app.update(Message::SetView(View::Arrange));
}

/// Every button on every screen has a tooltip.
#[test]
fn every_button_explains_itself() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::AddDevice(pad, "Delay".into()));
    let _ = app.update(Message::AddDevice(pad, "Compressor".into()));
    for k in ["LFO", "Envelope", "Follower", "Steps", "Wish"] {
        let _ = app.update(Message::AddModOf(pad, k.into()));
        let _ = app.update(Message::ModRoute(pad, Target::Volume));
        let _ = app.view();
    }
    let _ = app.update(Message::AddTrack(Kind::Return, Instrument::kit()));
    let _ = app.update(Message::AddSend(pad, "Reverb".into()));
    let _ = app.update(Message::ShowLane(pad, "Volume".into()));
    let _ = app.update(Message::AddMarker(4.0));
    let _ = app.update(Message::SnapshotTake);
    let _ = app.update(Message::AddTempo);
    let _ = app.update(Message::AddMeter);
    let clips = [app.set.tracks[0].clips[0].id, app.set.tracks[2].clips[0].id];
    for c in clips {
        let _ = app.update(Message::OpenClip(c));
        let _ = app.view();
        let _ = app.update(Message::ClipWish);
        let _ = app.view();
    }
    for v in [View::Arrange, View::Studio, View::Mixer, View::Stage, View::Score] {
        let _ = app.update(Message::SetView(v));
        for t in [Tab::Devices, Tab::Editor, Tab::Song, Tab::Script, Tab::Setup, Tab::History, Tab::Browse] {
            let _ = app.update(Message::SelectTrack(pad));
            let _ = app.update(Message::SetTab(t));
            let _ = app.view();
        }
    }
    for p in 0..prismo_daw::ui::help::TOUR.len() + 2 {
        let _ = app.update(Message::Help(Some(p)));
        let _ = app.view();
    }
    let _ = app.update(Message::Help(None));
    let _ = app.update(Message::ExportOpen);
    let _ = app.view();
    let _ = app.update(Message::Dismiss);
    let _ = app.update(Message::FirstSteps(true));
    let _ = app.view();
    let _ = app.update(Message::ShowHome);
    let _ = app.view();
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn a_tracks_name_picks_it_and_a_double_click_renames_it() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    drive(&mut app, |ui| {
        ui.click("Bass").unwrap();
    });
    assert_eq!((app.track, app.renaming), (Some(bass), None));
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "sound-synth");
    let _ = app.update(Message::Rename(Some(bass)));
    let _ = app.update(Message::RenameTrack(bass, "Low".into()));
    let _ = app.update(Message::RenameTrack(bass, "Low end".into()));
    // going to another track is an end to it, and the whole of it is one step to undo
    let drums = app.set.tracks[2].id;
    let _ = app.update(Message::SelectTrack(drums));
    assert_eq!((app.renaming, app.set.tracks[1].name.as_str()), (None, "Low end"));
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks[1].name, "Bass");
    let _ = app.update(Message::SelectTrack(drums));
    shot(&app, "sound-drums");
}

#[test]
fn effects_are_a_click_away() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::OpenTrack(bass));
    drive(&mut app, |ui| {
        ui.click("Delay").unwrap();
    });
    assert_eq!(app.set.tracks[1].devices[0].kind, "delay");
    shot(&app, "sound-effect");
    // the times come from the note while it keeps in time with the song
    let says = |app: &App| prismo_daw::devices::instead(&app.set.tracks[1].devices[0], 1);
    let delay = app.set.tracks[1].devices[0].id;
    assert_eq!(says(&app).as_deref(), Some("1/8D"));
    let _ = app.update(Message::DeviceParam(delay, 6, 0.0));
    assert_eq!(says(&app), None);
    for kind in ["distortion", "comp", "utility"] {
        let _ = app.update(Message::AddDevice(bass, kind.into()));
        shot(&app, &format!("sound-effect-{kind}"));
    }
    // by what it does, for someone who doesn't know what it's called
    let found = |q: &str| prismo_daw::ui::palette::matches(&app, q).into_iter().map(|m| m.0).collect::<Vec<_>>();
    assert!(found("echo")[0].starts_with("Add Delay"), "{:?}", found("echo"));
    assert!(found("louder").iter().any(|n| n.starts_with("Add Limiter")), "{:?}", found("louder"));
}

#[test]
fn exporting_by_purpose() {
    use prismo_daw::export::{FOR, Format};
    let mut app = App::new(Set::demo(), None, false);
    drive(&mut app, |ui| {
        ui.click("Export").unwrap();
    });
    assert!(FOR[0].is(&app.export.unwrap()));
    shot(&app, "export-purpose");
    drive(&mut app, |ui| {
        ui.click("Keep working on it").unwrap();
    });
    let o = app.export.unwrap();
    assert!(FOR[2].is(&o) && o.format == Format::Wav24 && o.lufs.is_none());
    drive(&mut app, |ui| {
        ui.click("More choices").unwrap();
    });
    shot(&app, "export-more");
    // a press beside the card closes it
    drive(&mut app, |ui| click(ui, Point::new(60.0, 800.0)));
    assert!(app.export.is_none());
}

/// Nothing cuts a first take short, and the hints fit what's there.
#[test]
fn recording_a_band() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    drive(&mut app, |ui| {
        ui.click("Record a band").unwrap();
    });
    assert!(!app.set.looping && app.set.count_in == 1);
    let vocal = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(vocal));
    shot(&app, "band");
    // nothing to play through: it says so, and doesn't pretend to record
    let _ = app.update(Message::Record);
    assert!(!app.recording && app.tab == Tab::Setup);
}

/// Each audio track says what it records, and can record another track.
#[test]
fn choosing_what_a_track_records() {
    use prismo_daw::model::From;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    drive(&mut app, |ui| {
        ui.click("Record a band").unwrap();
    });
    app.inputs = vec![("Eight In".into(), 8)];
    let ids: Vec<u64> = app.set.tracks.iter().filter(|t| t.kind == Kind::Audio).map(|t| t.id).collect();
    let _ = app.update(Message::RecordFrom(ids[1], From::One(2)));
    let _ = app.update(Message::RecordFrom(ids[2], From::Track(ids[0])));
    assert_eq!(app.set.track(ids[1]).unwrap().from, From::One(2));
    shot(&app, "record-from");
    let _ = app.update(Message::SetTab(Tab::Setup));
    shot(&app, "record-from-setup");
}

/// A recording's own tempo: its beats found, pinned and dragged, and the song made to follow.
#[test]
fn pinning_a_recording_to_the_beat() {
    use prismo_daw::pool::Audio;
    let mut app = App::new(Set::demo(), None, false);
    app.set = Set { tempo: 120.0, looping: false, ..Set::default() };
    // a click that slows down, a deeper one on each bar
    let mut x = vec![0f32; 96000 * 24];
    let mut at = 0.4;
    let mut n = 0;
    while at < 23.0 {
        let hz = if n % 4 == 0 { 60.0 } else { 240.0 };
        for i in 0..9000 {
            let v = 0.7 * (-(i as f32) / 2500.0).exp() * (i as f32 / 48000.0 * hz * std::f32::consts::TAU).sin();
            let k = 2 * ((at * 48000.0) as usize + i);
            x[k] = v;
            x[k + 1] = v;
        }
        at += 60.0 / (108.0 - n as f64 * 0.4);
        n += 1;
    }
    let sound = std::sync::Arc::new(Audio::new(x));
    let _ = app.update(Message::AudioLoaded(vec![("song.wav".into(), Ok(sound.clone()))]));
    let clip = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    shot(&app, "warp-none");
    let found = prismo_daw::tempo::follow(&sound.data, app.rate, 4);
    let _ = app.update(Message::BeatsFound(clip, found));
    let part = |app: &App| app.set.clip(clip).unwrap().1.audio.clone().unwrap();
    let pins = part(&app).pins;
    assert!(pins.len() > 6 && (100.0..108.0).contains(&part(&app).warp.unwrap()), "{pins:?}");
    shot(&app, "warp-pinned");
    // one dragged a quarter of the way to the next, then taken out
    let _ = app.update(Message::PinTo(1, pins[1].beat + 1.0));
    assert_eq!(part(&app).pins[1].beat, pins[1].beat + 1.0);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::PinOut(1));
    assert_eq!(part(&app).pins.len(), pins.len() - 1);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::FollowClip);
    assert!(app.set.tempo_changes.len() > 4 && app.set.tempo > 100.0);
}

/// A recorded beat becomes drums, on a track beside it and in time with it.
#[test]
fn a_recording_becomes_notes() {
    use prismo_daw::hear::{self, What};
    use prismo_daw::pool::Audio;
    // a bar of the kit, recorded
    let mut s = Set { tempo: 120.0, looping: false, ..Set::default() };
    let t = s.add_track("Kit", Instrument::kit());
    let c = s.add_clip(t, 0.0, 4.0).unwrap();
    s.clip_mut(c).unwrap().notes = [(36, 0.0), (40, 0.5), (38, 1.0), (40, 1.5), (36, 2.0), (38, 3.0)]
        .map(|(key, start)| prismo_daw::model::Note { key, start, length: 0.25, velocity: 0.8, ..Default::default() })
        .to_vec();
    let beat = prismo_daw::audio::bounce(&s, &Default::default(), 48000.0, 0.0);
    let mut app = App::new(Set { tempo: 100.0, looping: false, ..Set::default() }, None, false);
    let sound = std::sync::Arc::new(Audio::new(beat));
    let _ = app.update(Message::AudioLoaded(vec![("beat 120bpm.wav".into(), Ok(sound.clone()))]));
    let clip = app.set.tracks[0].clips[0].id;
    let heard = hear::notes(&sound.data, app.rate, What::Beat);
    let _ = app.update(Message::NotesHeard(clip, What::Beat, heard));
    let made = &app.set.tracks[1];
    assert!(matches!(made.instrument, Instrument::Kit { .. }) && app.open == Some(made.clips[0].id));
    let notes: Vec<(u8, f64)> = made.clips[0].notes.iter().map(|n| (n.key, (n.start * 8.0).round() / 8.0)).collect();
    assert_eq!(notes, [(36, 0.0), (40, 0.5), (38, 1.0), (40, 1.5), (36, 2.0), (38, 3.0)]);
    shot(&app, "heard-beat");
}

/// The ruler's own menu: bars in, out and again; and a tempo that slides.
#[test]
fn bars_and_tempo_from_the_ruler() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    let _ = app.update(Message::ShowHome);
    app.home = false;
    app.set.looping = false;
    let long = app.set.length();
    let p = Point::new(beat_x(&app, 5.0), 66.0);
    drive(&mut app, |ui| right_click(ui, p));
    assert!(app.menu.is_some());
    shot(&app, "menu-ruler");
    drive(&mut app, |ui| {
        ui.click("Put an empty bar before it").unwrap();
    });
    assert_eq!((app.set.length(), app.menu.is_none()), (long + 4.0, true));
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Seek(8.0));
    let _ = app.update(Message::AddTempo);
    let _ = app.update(Message::TempoAt(0, "3".into(), "160".into()));
    let _ = app.update(Message::TempoSmooth(0));
    let _ = app.update(Message::SetTab(Tab::Song));
    assert!(app.set.tempo_changes[0].smooth && prismo_daw::time::sliding(&app.set, 4.0));
    // and a line that bends
    let t = app.set.tracks[0].id;
    let target = prismo_daw::model::Target::Volume;
    let _ = app.update(Message::ShowLane(t, "Volume".into()));
    for (beat, value) in [(0.0, -50.0), (8.0, 0.0), (16.0, -50.0)] {
        let _ = app.update(Message::AddPoint { track: t, target: target.clone(), beat, value });
    }
    let _ = app.update(Message::BendPoint { track: t, target: target.clone(), index: 0, bend: -0.6 });
    let _ = app.update(Message::BendPoint { track: t, target: target.clone(), index: 1, bend: 0.4 });
    shot(&app, "bent");
    let at = |app: &App| app.set.tracks[0].lane(&target).unwrap().at(4.0).unwrap();
    assert!(at(&app) > -10.0, "{}", at(&app));
}

/// A clip moves its track's volume; a clip becomes audio; a group's tracks are edited as one.
#[test]
fn clips_that_carry_turn_to_audio_and_go_together() {
    use prismo_daw::model::{Point as At, Target};
    let mut app = App::new(Set::demo(), None, false);
    let (bass, keys) = (app.set.tracks[1].clone(), app.set.tracks[3].id);
    let clip = bass.clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::Carry(Target::Volume));
    shot(&app, "carry-empty");
    let line = [(0.0, 0.9), (4.0, 0.2), (8.0, 0.9)].map(|(beat, value)| At { beat, value, bend: 0.0 });
    let _ = app.update(Message::DrawUnder(line.to_vec()));
    assert_eq!(app.set.clip(clip).unwrap().1.carries.len(), 1);
    shot(&app, "carry");
    // into audio: beneath it, as long, and the notes muted
    let dir = std::env::temp_dir().join("prismo-to-audio");
    app.path = Some(dir.join("song.prismo"));
    let mix = |app: &App| {
        let x = prismo_daw::audio::bounce(&app.set, &app.pool, app.rate, 0.0);
        x[..96000 * 4]
            .chunks(24000)
            .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / 24000.0).sqrt())
            .collect::<Vec<_>>()
    };
    let was = mix(&app);
    let _ = app.update(Message::ToAudio(clip));
    for (a, b) in was.iter().zip(mix(&app)) {
        assert!((a - b).abs() < 0.12 * a, "it sounds as it did: {a} {b}");
    }
    let made = app.set.tracks.iter().position(|t| t.name == format!("{} audio", bass.name)).unwrap();
    assert_eq!(made, 2);
    let new = app.set.tracks[made].clips[0].clone();
    assert!(new.audio.is_some() && new.start == bass.clips[0].start && new.length >= bass.clips[0].length);
    assert!(app.set.clip(clip).unwrap().1.mute);
    let sound = app.pool.sounds[&new.audio.as_ref().unwrap().sound].clone();
    let peak = |a: usize, b: usize| sound.data[2 * a..2 * b].iter().fold(0f32, |m, v| m.max(v.abs()));
    assert!(peak(0, 48000) > 0.01);
    shot(&app, "to-audio");
    // turning that into one piece again leaves it where it is, sounding the same
    let _ = app.update(Message::ToAudio(new.id));
    let again = app.set.clip(new.id).unwrap().1.clone();
    assert_eq!((again.start, again.length), (new.start, new.length));
    let other = app.pool.sounds[&again.audio.as_ref().unwrap().sound].clone();
    for i in (10000..90000).step_by(997) {
        assert!((other.data[2 * i] - sound.data[2 * i]).abs() < 1e-3, "{i}");
    }
    let _ = std::fs::remove_dir_all(&dir);

    // two tracks in a group, edited as one
    let group = app.set.add_track_of("Band", Kind::Group, Instrument::kit());
    let ids = [app.set.tracks[0].id, keys];
    for t in ids {
        app.set.track_mut(t).unwrap().output = Some(group);
        app.set.track_mut(t).unwrap().clips.truncate(1);
        let c = app.set.track_mut(t).unwrap().clips.first_mut().unwrap();
        (c.start, c.length) = (0.0, 8.0);
    }
    let clips = |app: &App| {
        ids.map(|t| app.set.track(t).unwrap().clips.iter().map(|c| (c.start, c.length)).collect::<Vec<_>>())
    };
    let first = app.set.track(ids[0]).unwrap().clips[0].id;
    let _ = app.update(Message::Together(group));
    let _ = app.update(Message::SelectClip(Some(first)));
    assert_eq!(app.selected.len(), 2);
    let _ = app.update(Message::MoveClips { by: 4.0, rows: 0, copy: false });
    let _ = app.update(Message::TrimClip { clip: first, left: false, start: 4.0, length: 4.0 });
    assert_eq!(clips(&app), [vec![(4.0, 4.0)], vec![(4.0, 4.0)]]);
    let _ = app.update(Message::Seek(6.0));
    let _ = app.update(Message::SelectClip(Some(first)));
    let _ = app.update(Message::Split);
    assert_eq!(clips(&app).map(|c| c.len()), [2, 2]);
    // (chosen beside what's after the cut, and let go of again: both of them, each time)
    let _ = app.update(Message::ToggleClip(first));
    assert_eq!(app.selected.len(), 4);
    let _ = app.update(Message::ToggleClip(first));
    assert_eq!(app.selected.iter().filter(|c| app.set.clip(**c).unwrap().1.start == 4.0).count(), 0);
}

/// The everyday jobs, done by someone who only reads what's on the screen: how many presses each
/// takes. More than three means it's been buried.
#[test]
fn everyday_jobs_are_in_sight() {
    let fresh = || App::new(Set::demo(), None, false);
    let press = |app: &mut App, words: &[&str]| {
        assert!(words.len() <= 3, "{words:?}");
        for w in words {
            drive(app, |ui| {
                ui.click(*w).unwrap_or_else(|_| panic!("there's no {w} to press, of {words:?}"));
            });
        }
    };
    let open_menu = |app: &mut App, row: usize| {
        let p = Point::new(beat_x(app, 2.0), row_y(row));
        drive(app, |ui| right_click(ui, p));
    };

    // more music
    let mut app = fresh();
    let n = app.set.tracks.len();
    press(&mut app, &["Drums"]);
    // (the track that's called that is picked, not another added)
    assert_eq!(app.set.tracks.len(), n);
    press(&mut app, &["Synth"]);
    assert_eq!(app.set.tracks.len(), n + 1);
    // (drawn on the empty track: "+ Add a clip")
    let p = Point::new(330.0, row_y(n));
    drive(&mut app, |ui| click(ui, p));
    assert_eq!(app.set.tracks[n].clips.len(), 1);

    // a clip twice over, round and round, silent, gone
    let mut app = fresh();
    open_menu(&mut app, 1);
    press(&mut app, &["Duplicate"]);
    assert_eq!(app.set.tracks[1].clips.len(), 2);
    open_menu(&mut app, 0);
    press(&mut app, &["Repeat it"]);
    assert!(app.set.tracks[0].clips[0].looped.is_some());
    open_menu(&mut app, 0);
    // (its tracks say Mute, too: it's the one between these two in the menu)
    drive(&mut app, |ui| {
        let over = ui.find("Leave bar 1 empty").unwrap().bounds();
        let under = ui.find("Copy").unwrap().bounds();
        click(ui, Point::new(under.center_x(), (over.center_y() + under.center_y()) / 2.0));
    });
    assert!(app.set.tracks[0].clips[0].mute);
    open_menu(&mut app, 0);
    press(&mut app, &["Delete"]);
    assert!(app.set.tracks[0].clips.is_empty());

    // an effect, a pattern, sharing it, help
    let mut app = fresh();
    press(&mut app, &["Bass", "Sound & effects", "Reverb"]);
    assert_eq!(app.set.tracks[1].devices.len(), 1);
    let mut app = fresh();
    press(&mut app, &["Export"]);
    assert!(app.export.is_some());
    let mut app = fresh();
    press(&mut app, &["Mixer"]);
    assert_eq!(app.view, View::Mixer);
    let mut app = fresh();
    press(&mut app, &["?"]);
    assert!(app.help.is_some());
}

/// A menu is short enough to read at a glance, its rarer things a page away.
#[test]
fn menus_stay_short() {
    use prismo_daw::pool::Audio;
    let mut app = App::new(Set::demo(), None, false);
    let x: Vec<f32> = (0..96000 * 4).map(|i| (i as f32 * 0.01).sin() * 0.3).collect();
    let _ = app.update(Message::AudioLoaded(vec![("a.wav".into(), Ok(std::sync::Arc::new(Audio::new(x))))]));
    let row = app.set.tracks.len() - 1;
    let p = Point::new(beat_x(&app, 2.0), row_y(row));
    drive(&mut app, |ui| right_click(ui, p));
    shot(&app, "short-one");
    let has = |app: &mut App, w: &str| {
        let mut there = false;
        drive(app, |ui| there = ui.find(w).is_ok());
        there
    };
    for w in ["Open", "Duplicate", "Repeat it", "Split here", "Leave bar 1 empty", "Mute", "Copy", "Cut", "Delete"] {
        assert!(has(&mut app, w), "{w}");
    }
    assert!(!has(&mut app, "Drums, from its beat"));
    let at = app.menu.as_ref().unwrap().at;
    drive(&mut app, |ui| {
        ui.click("Turn it into\u{2026}").unwrap();
    });
    assert!(has(&mut app, "Drums, from its beat") && !has(&mut app, "Duplicate"));
    assert_eq!(app.menu.as_ref().unwrap().at, at, "the page is where the menu was");
    shot(&app, "short-into");
    drive(&mut app, |ui| {
        ui.click("\u{2190} Turn it into").unwrap();
    });
    assert!(has(&mut app, "Duplicate"));
    let _ = app.update(Message::CloseMenu);
    let _ = app.update(Message::TrackMenu(app.set.tracks[1].id));
    shot(&app, "short-track");
}

/// Someone who only ever presses Show me gets a song, and one with no silence in it.
#[test]
fn show_me_all_the_way() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Template("first".into()));
    let show = |app: &mut App| {
        drive(app, |ui| {
            ui.click("Show me").unwrap();
        });
    };
    show(&mut app);
    assert_eq!(app.set.tracks[0].clips[0].notes.len(), 12);
    app.playing = true;
    let _ = app.update(Message::Noop);
    show(&mut app);
    // the notes suggested are where they can be seen
    for (key, _) in prismo_daw::ui::roll::FIRST_BASS {
        assert!(*key <= app.top && *key + 13 > app.top, "{key} is out of sight (the top's {})", app.top);
    }
    shot(&app, "steps-bass-outlined");
    show(&mut app);
    assert_eq!(app.set.tracks[1].clips[0].notes.len(), 4);
    assert_eq!(app.steps.as_ref().unwrap().now(), Some(3));
    // to where sounds are changed, then a change of one; then an effect, lit up and added
    show(&mut app);
    let was = app.set.tracks[1].instrument.clone();
    show(&mut app);
    assert!(app.set.tracks[1].instrument != was);
    shot(&app, "steps-effect");
    show(&mut app);
    assert_eq!(app.set.tracks[1].devices.len(), 1);
    // twice as long, which leaves saving
    show(&mut app);
    assert_eq!((app.steps.as_ref().unwrap().now(), app.set.loop_end), (Some(6), 8.0));
    let _ = app.update(Message::Undo);
    // each beat of what goes round has something on it
    assert_eq!((app.set.loop_start, app.set.loop_end), (0.0, 4.0));
    for b in 0..4 {
        assert!(app.set.tracks[0].clips[0].notes.iter().any(|n| n.start == b as f64));
    }
}

/// What's done to notes is found by reading: a kind of thing, then the thing.
#[test]
fn changing_notes_by_reading() {
    let mut app = App::new(Set::demo(), None, false);
    let press = |app: &mut App, words: &[&str]| {
        for w in words {
            drive(app, |ui| {
                ui.click(*w).unwrap_or_else(|_| panic!("there's no {w} to press, of {words:?}"));
            });
        }
    };
    let clip = app.set.tracks[0].clips[0].id;
    let notes = |app: &App, c: u64| app.set.clip(c).unwrap().1.notes.clone();
    let _ = app.update(Message::OpenClip(clip));
    let was = notes(&app, clip);
    press(&mut app, &["Change the notes…"]);
    shot(&app, "notes-menu");
    press(&mut app, &["Rhythm…"]);
    shot(&app, "notes-rhythm");
    press(&mut app, &["Strum the chords"]);
    assert_eq!(notes(&app, clip).len(), was.len());
    assert!(app.menu.is_none() && notes(&app, clip) != was);
    let _ = app.update(Message::Undo);
    // only the chosen ones, if some are
    let _ = app.update(Message::SelectNotes(vec![0, 1, 2]));
    press(&mut app, &["Change the notes…", "Rhythm…", "Play chords note by note"]);
    let now = notes(&app, clip);
    assert!(was[3..].iter().all(|n| now.contains(n)), "the rest are as they were");
    assert!(now.len() > was.len());
    let _ = app.update(Message::Undo);
    // a feel: the notes stay put, and the menu says which it is
    press(&mut app, &["Change the notes…", "Feel…", "Laid back"]);
    assert_eq!((app.set.clip(clip).unwrap().1.groove.as_deref(), notes(&app, clip)), (Some("Laid back"), was.clone()));
    press(&mut app, &["Change the notes…", "Feel…"]);
    shot(&app, "notes-feel");
    drive(&mut app, |ui| {
        ui.find("Laid back  \u{2713}").unwrap();
    });
    // one of its own, from the drums, for others
    let _ = app.update(Message::CloseMenu);
    let drums = app.set.tracks[2].clips[0].id;
    let _ = app.update(Message::OpenClip(drums));
    press(&mut app, &["Change the notes…", "Feel…", "Keep this clip's own, for others"]);
    assert_eq!(app.set.grooves.len(), 1);
    press(&mut app, &["Change the notes…", "Give me an idea…", "A beat"]);
    let first = notes(&app, drums);
    press(&mut app, &["Change the notes…", "Give me an idea…", "A beat"]);
    assert!(!first.is_empty() && first != notes(&app, drums));
    let _ = app.update(Message::OpenClip(clip));
    press(&mut app, &["Change the notes…", "Give me an idea…", "A tune"]);
    shot(&app, "notes-idea");
}

/// Two clips open at once: the other's notes show behind, a click on one goes to it, and what's
/// done to all the notes is done to both.
#[test]
fn several_clips_at_once() {
    let mut app = App::new(Set::demo(), None, false);
    let (pad, bass) = (app.set.tracks[0].clips[0].id, app.set.tracks[1].clips[0].id);
    let keys = |app: &App, c: u64| app.set.clip(c).unwrap().1.notes.iter().map(|n| n.key).collect::<Vec<_>>();
    let was = (keys(&app, pad), keys(&app, bass));
    let _ = app.update(Message::SelectClip(Some(pad)));
    let _ = app.update(Message::ToggleClip(bass));
    let _ = app.update(Message::OpenClip(pad));
    assert_eq!(app.selected.len(), 2, "opening one keeps them all chosen");
    app.top = 62;
    shot(&app, "clips-together");
    let _ = app.update(Message::Transpose(12));
    assert!(keys(&app, pad).iter().zip(&was.0).all(|(a, b)| *a == b + 12));
    assert!(keys(&app, bass).iter().zip(&was.1).all(|(a, b)| *a == b + 12));
    let _ = app.update(Message::Undo);
    // a click on one of the bass's notes: it's the one that's edited now, and the pad shows behind
    let n = app.set.clip(bass).unwrap().1.notes.iter().find(|n| n.start >= 1.0).unwrap().clone();
    app.top = n.key + 4;
    let wide = 1480.0 - prismo_daw::ui::roll::KEYS;
    let x = prismo_daw::ui::roll::KEYS + ((n.start + 0.05) / 16.0) as f32 * wide;
    let p = Point::new(x, PANEL_TOP + 32.0 + 4.5 * prismo_daw::ui::roll::NOTE_ROW);
    drive(&mut app, |ui| click(ui, p));
    assert_eq!((app.open, app.selected.len()), (Some(bass), 2));
    assert_eq!((keys(&app, pad), keys(&app, bass)), was, "it adds nothing");
    // or by its name, wherever its notes are
    drive(&mut app, |ui| {
        ui.click("Chords").unwrap();
    });
    assert_eq!((app.open, app.selected.len()), (Some(pad), 2));
    // one clip chosen by itself is by itself again
    let _ = app.update(Message::SelectClip(Some(pad)));
    let _ = app.update(Message::OpenClip(pad));
    let _ = app.update(Message::Transpose(12));
    assert_eq!(keys(&app, bass), was.1);
}

/// Delete pressed once too often leaves the clip alone; a right-click takes a note away.
#[test]
fn deleting_notes_never_deletes_the_clip() {
    let mut app = App::new(Set::demo(), None, false);
    let (t, clip) = (0, app.set.tracks[0].clips[0].id);
    let _ = app.update(Message::OpenClip(clip));
    let n = app.set.tracks[t].clips[0].notes.len();
    let _ = app.update(Message::SelectNotes(vec![0]));
    let _ = app.update(Message::DeleteSelected);
    assert_eq!(app.set.tracks[t].clips[0].notes.len(), n - 1);
    let _ = app.update(Message::DeleteSelected);
    assert!(app.set.clip(clip).is_some() && app.status.starts_with("No note"));
    // from its own menu it does go, whatever was touched before
    let p = Point::new(beat_x(&app, 2.0), row_y(0));
    drive(&mut app, |ui| right_click(ui, p));
    drive(&mut app, |ui| {
        ui.click("Cut").unwrap();
    });
    assert!(app.set.clip(clip).is_none());
    let _ = app.update(Message::Undo);
    // chosen itself, it goes, and it says how to get it back
    let _ = app.update(Message::SelectClip(Some(clip)));
    let _ = app.update(Message::DeleteSelected);
    assert!(app.set.clip(clip).is_none() && app.status.contains("Undo"));
}

/// A knob's own menu: draw its changes, make it move, or put it back.
#[test]
fn a_knobs_menu() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::OpenTrack(bass));
    let knob = Point::new(130.0, 657.0);
    drive(&mut app, |ui| right_click(ui, knob));
    assert!(app.menu.is_some());
    shot(&app, "menu-knob");
    drive(&mut app, |ui| {
        ui.click("Make it move by itself").unwrap();
    });
    assert!(app.menu.is_none());
    assert_eq!(app.set.tracks[1].mods[0].routes.len(), 1);
    drive(&mut app, |ui| right_click(ui, knob));
    drive(&mut app, |ui| {
        ui.click("Draw its changes over the song").unwrap();
    });
    shot(&app, "knob-drawn");
}

/// The Stage's box does something the first time it's touched.
#[test]
fn the_stages_box_is_ready() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetView(View::Stage));
    shot(&app, "stage-new");
    let before = app.set.tracks[0].instrument.clone();
    drive(&mut app, |ui| click(ui, Point::new(1300.0, 130.0)));
    assert!(app.set.tracks[0].instrument != before);
    // to the ends of it, and the dot's where it's taken hold of
    for (at, want) in [(Point::new(1450.0, 104.0), (1.0, 1.0)), (Point::new(318.0, 355.0), (0.0, 0.0))] {
        drive(&mut app, |ui| click(ui, at));
        let (x, y) = app.xy_values();
        assert!((x - want.0).abs() < 0.01 && (y - want.1).abs() < 0.01, "{at:?}: {x} {y}");
        shot(&app, if want.0 > 0.5 { "stage-top-corner" } else { "stage-bottom-corner" });
    }
    // and from a loop, a song with parts to jump between is one press away
    assert!(app.set.markers.is_empty());
    drive(&mut app, |ui| {
        ui.click("Make it a song").unwrap();
    });
    drive(&mut app, |ui| assert!(ui.find("Main again").is_ok() && ui.find("Make it a song").is_err()));
    shot(&app, "stage-song");
}

fn key(app: &mut App, k: &str) {
    assert!(prismo_daw::ui::keys::find(k).is_some(), "{k} isn't a shortcut");
    let _ = app.update(Message::Key(k.into()));
}

/// Every key shown anywhere is one that works, and does what it's shown beside.
#[test]
fn keys_shown_are_keys_that_work() {
    use prismo_daw::ui::{keys, palette, tips};
    let mut app = App::new(Set::demo(), None, false);
    app.track = Some(app.set.tracks[0].id);
    for (_, list) in keys::ALL {
        for s in *list {
            if let keys::Act::Do(m) = s.act {
                assert!(keys::of(&m()).is_some(), "{}", s.what);
                // a button that does the same shows the same keys
                if let Some((_, k)) = tips::about(&m()).and_then(|_| tips::tip_for(&m())) {
                    assert_eq!(k, keys::of(&m()).unwrap(), "{}", s.what);
                }
            }
        }
    }
    let id = app.track.unwrap();
    for m in [Message::Mute(id), Message::Solo(id), Message::Arm(id)] {
        let k = tips::tip_for(&m).unwrap().1;
        let keys::Act::Fit(does) = keys::find(k).unwrap().act else { panic!() };
        assert_eq!(format!("{:?}", does(&app).unwrap()), format!("{m:?}"));
    }
    for (name, k, m) in palette::matches(&app, "") {
        assert_eq!(k, keys::of(&m).map(tips::keys).unwrap_or_default(), "{name}");
    }
}

#[test]
fn getting_about_by_keyboard() {
    let mut app = App::new(Set::demo(), None, false);
    let ids: Vec<u64> = app.set.tracks.iter().map(|t| t.id).collect();
    app.track = None;
    key(&mut app, "Down");
    assert_eq!(app.track, Some(ids[0]));
    key(&mut app, "Down");
    assert_eq!(app.track, Some(ids[1]));
    key(&mut app, "M");
    assert!(app.set.tracks[1].mute && !app.set.tracks[0].mute);
    key(&mut app, "Up");
    key(&mut app, "Up");
    assert_eq!(app.track, Some(ids[0]), "the top is the top");
    // the playhead goes along the grid, and by bars
    key(&mut app, "Right");
    assert_eq!(app.playhead, 1.0);
    key(&mut app, "Shift+Right");
    assert_eq!(app.playhead, 4.0);
    key(&mut app, "Right");
    key(&mut app, "Shift+Left");
    assert_eq!(app.playhead, 4.0, "to this bar's start first");
    key(&mut app, "Shift+Left");
    key(&mut app, "Left");
    assert_eq!(app.playhead, 0.0);
    key(&mut app, "3");
    assert_eq!(app.tab, Tab::Editor);
    // nothing gets through a dialog but what puts it away
    key(&mut app, "?");
    shot(&app, "keys");
    key(&mut app, "M");
    assert!(!app.set.tracks[0].mute);
    key(&mut app, "?");
    assert!(app.help.is_none());
    // the command finder's list, by its arrows
    key(&mut app, "Cmd+K");
    let _ = app.update(Message::PaletteQuery("track".into()));
    key(&mut app, "Down");
    key(&mut app, "Down");
    assert_eq!(app.palette.as_ref().unwrap().1, 2);
    key(&mut app, "Escape");
    assert!(app.palette.is_none());
}

/// Copy, cut, paste and duplicate are for the notes picked, not the clip they're in.
#[test]
fn notes_copy_as_notes() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[0].clips[0].id;
    let clips = app.set.tracks[0].clips.len();
    let notes = |app: &App| app.set.clip(clip).unwrap().1.notes.clone();
    let _ = app.update(Message::OpenClip(clip));
    let n = notes(&app).len();
    let first = &notes(&app)[0];
    let _ = app.update(Message::SelectNotes(vec![0]));
    key(&mut app, "Cmd+C");
    key(&mut app, "Cmd+V");
    assert_eq!((notes(&app).len(), app.set.tracks[0].clips.len()), (n + 1, clips));
    let new = notes(&app).last().unwrap().clone();
    assert!(new.key == first.key && new.start >= first.start + first.length - 0.5, "after it, not on top");
    // an arrow moves what's picked, and the playhead stays
    key(&mut app, "Up");
    assert_eq!((notes(&app).last().unwrap().key, app.playhead), (new.key + 1, 0.0));
    // cut takes them away and paste brings them back where the playhead is
    key(&mut app, "Cmd+X");
    assert_eq!(notes(&app).len(), n);
    let _ = app.update(Message::Seek(2.0));
    key(&mut app, "Cmd+V");
    assert_eq!(notes(&app).last().unwrap().start, 2.0);
    key(&mut app, "Cmd+D");
    assert_eq!(notes(&app).len(), n + 2);
    assert_eq!(app.set.tracks[0].clips.len(), clips, "never the clip");
    // out in the song, the same keys are for clips
    let _ = app.update(Message::SelectClip(Some(clip)));
    key(&mut app, "Cmd+D");
    assert_eq!(app.set.tracks[0].clips.len(), clips + 1);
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
    // the next one down; what's late for the last isn't played over it
    key(&mut app, "Down");
    assert!(app.hearing(&list[1]));
    let _ = app.update(Message::HearLoaded(first, Ok(audio)));
    assert!(app.heard_so_far().is_none());
    // again to stop it
    let _ = app.update(Message::Hear(Some(list[1].clone())));
    assert!(!app.hearing(&list[1]));
    assert_eq!(app.set, before, "the song isn't touched");
}

/// The computer's keyboard plays the chosen track, and lets go when it should.
#[test]
fn letters_are_notes() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::ui::piano::{Press, press};
    let mut app = App::new(Set::demo(), None, false);
    let (bass, drums) = (app.set.tracks[1].id, app.set.tracks[2].id);
    let _ = app.update(Message::SelectTrack(bass));
    let stroke = |code, on: bool| {
        use iced::keyboard::{Event, Key, Location, Modifiers, key::Physical};
        let (key, physical_key, location) = (Key::Unidentified, Physical::Code(code), Location::Standard);
        let modifiers = Modifiers::empty();
        press(&match on {
            true => Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                physical_key,
                location,
                modifiers,
                text: None,
                repeat: false,
            },
            false => Event::KeyReleased { key: key.clone(), modified_key: key, physical_key, location, modifiers },
        })
    };
    use iced::keyboard::key::Code;
    assert_eq!(stroke(Code::KeyS, true), None, "a shortcut until it's asked for");
    let _ = app.update(Message::TogglePiano);
    assert_eq!(stroke(Code::KeyS, true), Some(Press::Note(2, true)));
    assert_eq!(stroke(Code::KeyS, false), Some(Press::Note(2, false)));
    assert_eq!(stroke(Code::KeyR, true), None, "R still records");
    let _ = app.update(Message::Piano(Press::Note(0, true)));
    let _ = app.update(Message::Piano(Press::Note(4, true)));
    let _ = app.update(Message::Piano(Press::Note(4, true)));
    assert_eq!(app.notes_held(), [36, 40], "a bass plays low, and held is held once");
    shot(&app, "piano-notes");
    let _ = app.update(Message::Piano(Press::Octave(1)));
    assert!(app.notes_held().is_empty(), "nothing's left sounding");
    let _ = app.update(Message::Piano(Press::Note(0, true)));
    assert_eq!(app.notes_held(), [48]);
    let _ = app.update(Message::SelectTrack(drums));
    assert!(app.notes_held().is_empty());
    shot(&app, "piano-drums");
    let _ = app.update(Message::TogglePiano);
    assert_eq!(stroke(Code::KeyS, true), None);
}

/// A key that's only tapped sounds for long enough to be heard, and then stops; one that's held stops when it's
/// let go of.
#[test]
fn a_tap_is_heard() {
    use futures::StreamExt;
    use prismo_daw::ui::piano::Press;
    use std::time::{Duration, Instant};
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let _ = app.update(Message::TogglePiano);
    let press = |app: &mut App, on: bool| app.update(Message::Piano(Press::Note(0, on)));
    let _ = press(&mut app, true);
    let began = Instant::now();
    let first = press(&mut app, false);
    assert_eq!(app.notes_held().len(), 1, "it's hardly begun");
    // what's to come of it: that note's end, when it's had its time
    let comes = |task| {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let mut s = iced_test::runtime::task::into_stream(task).expect("something to come");
            loop {
                match s.next().await.expect("a message") {
                    iced_test::runtime::Action::Output(m) => return m,
                    _ => continue,
                }
            }
        })
    };
    let end = comes(first);
    assert!(began.elapsed() >= Duration::from_millis(95), "{:?}", began.elapsed());
    // tapped again meanwhile, it's a new note: the first one's end isn't the end of it
    let _ = press(&mut app, true);
    let _ = app.update(end);
    assert_eq!(app.notes_held().len(), 1);
    let second = press(&mut app, false);
    let end = comes(second);
    let _ = app.update(end);
    assert!(app.notes_held().is_empty());
    // held, there's nothing to wait for
    let _ = press(&mut app, true);
    std::thread::sleep(Duration::from_millis(120));
    let _ = press(&mut app, false);
    assert!(app.notes_held().is_empty());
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
    // another of the same goes after the first, on the same track
    let _ = app.update(Message::UsePattern(first(Part::Drums) + 1));
    assert_eq!(app.set.tracks.len(), 4);
    // (the first goes on to the end of the loop, or there would be silence for the rest of it)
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
    // a kick on each beat at 90, two bars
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

/// A sound's knobs show where that sound has them.
#[test]
fn knobs_start_where_the_sound_has_them() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::OpenTrack(pad));
    shot(&app, "sound-pad");
    assert_eq!(app.set.tracks[0].instrument.at("f1_cutoff", 2000.0), 3000.0);
}

/// A track's menu has sounds like the one it has, and the rest are a pick away.
#[test]
fn a_tracks_menu_of_sounds_is_short() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let menu = Point::new(125.0, row_y(1));
    let mut ui = Simulator::with_size(settings(), SIZE, app.view());
    click(&mut ui, menu);
    let snap = ui.snapshot(&app.theme()).unwrap();
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui/menu-sounds-tiny-skia.png");
    let _ = std::fs::remove_file(&file);
    assert!(snap.matches_image(file.with_file_name("menu-sounds.png")).unwrap());
    // the second there is another bass, not whatever's second of all
    click(&mut ui, Point::new(125.0, row_y(1) + 45.0));
    let m: Vec<Message> = ui.into_messages().collect();
    assert!(matches!(&m[..], [Message::SetInstrument(t, l)] if *t == bass && l.starts_with("Bass")), "{m:?}");
    let _ = app.update(Message::MoreSounds(bass));
    assert_eq!((app.track, app.tab, app.browse_shelf.as_str()), (Some(bass), Tab::Browse, "Instruments"));
    shot(&app, "shelf-sounds");
}

#[test]
fn a_sound_of_ones_own() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("prismo-ui-mine-{}", std::process::id()));
    prismo_daw::mine::keep_in(dir.join("sounds"));
    let mut app = App::new(Set::demo(), Some(dir.join("song.json")), false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    // turn something, and keep it by a name
    let _ = app.update(Message::InstParam(bass, "f1_cutoff".into(), 400.0));
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Save this sound").unwrap();
    });
    let _ = app.update(Message::KeepName("Big one".into()));
    shot(&app, "own-naming");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Cancel").unwrap();
    });
    assert_eq!(app.keeping, None);
    let _ = app.update(Message::KeepSound(Some(bass)));
    let _ = app.update(Message::KeepName("Big one".into()));
    let _ = app.update(Message::KeepSoundAs);
    assert_eq!(app.set.track(bass).unwrap().sound(), "Mine · Big one");
    // it's listed, and is itself on another track
    let _ = app.update(Message::UseInstrument("Mine · Big one".into(), true));
    let new = app.set.tracks.iter().find(|t| t.name == "Big one").unwrap();
    assert_eq!(new.instrument, app.set.track(bass).unwrap().instrument);
    let new = new.id;
    // another sound isn't it any more; undo is
    let _ = app.update(Message::SetInstrument(bass, "Bass · Deep sub".into()));
    assert_eq!(app.set.track(bass).unwrap().sound(), "Bass · Deep sub");
    // by chance
    let before = app.set.track(new).unwrap().instrument.clone();
    let _ = app.update(Message::Surprise(new));
    assert_ne!(app.set.track(new).unwrap().instrument, before);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.track(new).unwrap().instrument, before);
    // a recording on the keys
    let hum: Vec<f32> = (0..48000)
        .flat_map(|i| {
            let x = (i as f32 / 48000.0 * 220.0 * std::f32::consts::TAU).sin() * 0.4;
            [x, x]
        })
        .collect();
    let a = std::sync::Arc::new(prismo_daw::pool::Audio::new(hum));
    let _ = app.update(Message::KeysFromRead("Hum".into(), Ok(a)));
    let t = app.set.tracks.iter().find(|t| t.name == "Hum keys").unwrap();
    let id = t.id;
    let Instrument::Sampler { sample: Some(r), .. } = &t.instrument else { panic!("{:?}", t.instrument) };
    assert!((r.note - 57.0).abs() < 0.1, "{}", r.note);
    shot(&app, "own-recording");
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
    let _ = app.update(Message::TogglePiano);
    // it's written as code by all there is to it, and comes back from a moved folder
    let i = app.set.track(id).unwrap().instrument.clone();
    let back = prismo_daw::ui::instrument_from(&prismo_daw::ui::written(&i)).unwrap();
    let (Instrument::Sampler { sample: a, .. }, Instrument::Sampler { sample: b, .. }) = (&i, &back) else { panic!() };
    assert_eq!(a, b);
    let to = dir.join("moved");
    std::fs::rename(dir.join("Recordings"), &to).unwrap();
    let mut s = app.set.clone();
    assert_eq!(prismo_daw::mine::locate(&mut s, &dir), vec!["Hum".to_string()]);
    std::fs::create_dir_all(dir.join("new")).unwrap();
    std::fs::rename(&to, dir.join("new/Recordings")).unwrap();
    let mut s = app.set.clone();
    assert!(prismo_daw::mine::locate(&mut s, &dir.join("new")).is_empty());
    std::fs::rename(dir.join("new/Recordings"), dir.join("Recordings")).unwrap();
    let _ = app.update(Message::KeepSound(Some(id)));
    let _ = app.update(Message::KeepSoundAs);
    assert_eq!(prismo_daw::mine::names(), ["Big one", "Hum"]);
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::BrowseShelf("Instruments".into()));
    let _ = app.update(Message::BrowseGroup("Mine".into()));
    shot(&app, "own-browse");
    // deleting asks twice, and the song keeps its own
    let _ = app.update(Message::ForgetSound("Hum".into()));
    assert_eq!(prismo_daw::mine::names().len(), 2);
    let _ = app.update(Message::ForgetSound("Hum".into()));
    assert_eq!(prismo_daw::mine::names(), ["Big one"]);
    let Instrument::Sampler { sample: Some(r), .. } = &app.set.track(id).unwrap().instrument else { panic!() };
    assert!(std::path::Path::new(&r.path).exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_studio() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::studio::{Page, Tune, dials};
    let mut app = App::new(Set::demo(), None, false);
    let (pad, drums, keys) = (app.set.tracks[0].id, app.set.tracks[2].id, app.set.tracks[3].id);
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let _ = app.update(Message::SetView(View::Studio));
    assert!(!app.panel && app.piano_on(), "room for the picture, and keys to play");
    let _ = app.update(Message::StudioTune(Some(Tune::Notes)));
    for (p, name) in [
        (Page::Wave, "wave"),
        (Page::Light, "light"),
        (Page::Shape, "shape"),
        (Page::Motion, "motion"),
        (Page::Space, "space"),
        (Page::Blend, "blend"),
    ] {
        let _ = app.update(Message::StudioPage(p));
        if p == Page::Blend {
            let _ = app.update(Message::StudioBlend(0.4, 0.35));
        } else {
            let _ = app.update(Message::StudioTurn(vec![(1, 0.6)]));
        }
        let _ = app.update(Message::Released);
        shot(&app, &format!("studio-{name}"));
    }
    // a blend is a step to undo, like any other
    let blended = app.set.track(pad).unwrap().instrument.clone();
    let _ = app.update(Message::Undo);
    assert_ne!(app.set.track(pad).unwrap().instrument, blended);
    // the picture's dragged, and the dials under it turn the same things
    let _ = app.update(Message::Key("2".into()));
    assert_eq!(app.studio.page, Page::Light);
    let before = dials(&app.set.track(pad).unwrap().instrument, Page::Light, 0);
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(300.0, 500.0));
        release(ui, Point::new(300.0, 500.0));
    });
    let after = dials(&app.set.track(pad).unwrap().instrument, Page::Light, 0);
    assert!((after[0].at - 0.09).abs() < 0.03, "{:?} {:?}", before[0], after[0]);
    // a dial comes to where its line's pressed, and goes on from there
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(172.0 + 144.0, 793.0));
        let p = Point::new(172.0 + 216.0, 793.0);
        ui.point_at(p);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
        release(ui, p);
    });
    let turned = dials(&app.set.track(pad).unwrap().instrument, Page::Light, 0)[0].at;
    assert!((turned - 0.75).abs() < 0.02, "{turned}");
    // drums and recordings have pages of their own
    let _ = app.update(Message::SelectTrack(drums));
    let _ = app.update(Message::StudioPage(Page::Hit));
    let _ = app.update(Message::StudioPad(1));
    let _ = app.update(Message::StudioTurn(vec![(0, 0.7)]));
    assert!(app.set.track(drums).unwrap().instrument.value("pad2.tune").unwrap() > 5.0);
    shot(&app, "studio-hit");
    let _ = app.update(Message::SelectTrack(keys));
    shot(&app, "studio-tape");
    let _ = app.update(Message::SetView(View::Arrange));
    assert!(app.panel && !app.piano_on(), "as it was");
    // nothing to work on yet
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::SetView(View::Studio));
    shot(&app, "studio-door");
    let m = drive(&mut app, |ui| {
        press(ui, Point::new(600.0, 400.0));
        release(ui, Point::new(600.0, 400.0));
    });
    assert!(matches!(m[..], [Message::AddTrack(Kind::Instrument, Instrument::Kit { .. })]), "{m:?}");
    let _ = app.update(Message::SetView(View::Arrange));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn the_player_and_the_tape() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::selfplay::Toy;
    use prismo_daw::studio::{Page, Tune};
    use prismo_daw::ui::studio::TapeDo;
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetView(View::Studio));
    let _ = app.update(Message::StudioPage(Page::Player));
    assert_eq!(app.studio.tune.unwrap().tune, Tune::Player, "it plays");
    std::thread::sleep(std::time::Duration::from_millis(700));
    shot(&app, "toy-dots");
    // a dot's put in with a click, and dragging puts in more
    let before = app.studio.player.dots;
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(254.0, 615.0));
        ui.point_at(Point::new(394.0, 615.0));
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: Point::new(394.0, 615.0) })]);
        release(ui, Point::new(394.0, 615.0));
    });
    let changed = before.iter().zip(&app.studio.player.dots).filter(|(a, b)| a != b).count();
    assert_eq!(changed, 2, "{:?}", app.studio.player.dots);
    for (toy, name) in [(Toy::Planets, "planets"), (Toy::Balls, "balls")] {
        let _ = app.update(Message::StudioToy(toy));
        shot(&app, &format!("toy-{name}"));
        // kept: a clip of what it plays, after what's there
        let n = app.set.track(pad).unwrap().clips.len();
        let _ = app.update(Message::StudioKeep);
        let t = app.set.track(pad).unwrap();
        assert_eq!(t.clips.len(), n + 1);
        let c = t.clips.last().unwrap();
        assert!(c.length == 16.0 && c.notes.len() > 4, "{} notes", c.notes.len());
        assert!(t.clips[..n].iter().all(|o| o.start + o.length <= c.start));
        for a in &c.notes {
            assert!(
                c.notes.iter().all(|b| b.key != a.key || b.start <= a.start || b.start >= a.start + a.length - 1e-9)
            );
        }
    }
    // the tape, with something on it
    let _ = app.update(Message::StudioPage(Page::Tape));
    shot(&app, "tape-empty");
    let mut tape = prismo_daw::tape::Tape::new(96000);
    for k in 0..3 {
        let l = prismo_daw::tape::Layer::new(96000);
        let hz = [110.0, 220.0, 331.0][k];
        let sound: Vec<f32> = (0..96000)
            .flat_map(|i| {
                let t = i as f32 / 48000.0;
                let x = (t * hz * std::f32::consts::TAU).sin() * (-(t * (2.0 + k as f32)).fract() * 4.0).exp() * 0.5;
                [x, x]
            })
            .collect();
        l.take(&sound);
        tape.layers[k] = Some(l);
    }
    app.studio.machine.tape = tape;
    let _ = app.update(Message::StudioTape(TapeDo::Go(true)));
    let _ = app.update(Message::StudioTape(TapeDo::Mute(1)));
    let _ = app.update(Message::StudioTurn(vec![(0, 1.0 / 3.0), (2, 0.4)]));
    shot(&app, "tape-layers");
    assert!((app.studio.machine.tape.speed - 0.5).abs() < 1e-3, "{}", app.studio.machine.tape.speed);
    for w in [1100.0, 1280.0] {
        let size = Size::new(w, 700.0);
        let _ = app.update(Message::Resized(size));
        let mut ui = Simulator::with_size(settings(), size, app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/tape-narrow{w}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("tape-narrow{w}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
    }
    let _ = app.update(Message::Resized(SIZE));
    let _ = app.update(Message::StudioTape(TapeDo::Back));
    assert!(app.studio.machine.tape.speed < 0.0);
    // spun by hand, and let go of
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(700.0, 500.0));
        ui.point_at(Point::new(600.0, 500.0));
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: Point::new(600.0, 500.0) })]);
    });
    assert!(app.studio.machine.tape.speed > 0.0, "{}", app.studio.machine.tape.speed);
    let _ = app.update(Message::StudioTape(TapeDo::Spin(None)));
    assert!((app.studio.machine.tape.speed + 0.5).abs() < 1e-3);
    // into the song, and onto the keys: twice as long, at half speed
    let dir = std::env::temp_dir().join(format!("prismo-ui-tape-{}", std::process::id()));
    app.path = Some(dir.join("song.json"));
    let _ = app.update(Message::StudioTape(TapeDo::Song));
    let t = app.set.tracks.iter().find(|t| t.name == "Tape").expect("a track of its own");
    assert_eq!(t.kind, Kind::Audio);
    let secs = t.clips[0].length * 60.0 / app.set.tempo;
    assert!((secs - 4.0).abs() < 0.01, "{secs}");
    let _ = app.update(Message::StudioTape(TapeDo::Keys));
    assert!(app.set.tracks.iter().any(|t| t.name == "Tape keys"));
    assert_eq!(app.studio.page, Page::Recording);
    let _ = app.update(Message::SetView(View::Arrange));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn drawing_chopping_and_space_for_all() {
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    use prismo_daw::selfplay::Toy;
    use prismo_daw::studio::{Page, chops};
    let dir = std::env::temp_dir().join(format!("prismo-ui-chop-{}", std::process::id()));
    let mut app = App::new(Set::demo(), Some(dir.join("song.json")), false);
    let (pad, drums) = (app.set.tracks[0].id, app.set.tracks[2].id);
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetView(View::Studio));
    // the wavetable: one picked, then opened up
    use prismo_daw::ui::waves::WaveDo;
    use prismo_daw::waveform::{Table, partials};
    let table = |app: &App| match &app.set.track(pad).unwrap().instrument {
        Instrument::Prism { drawn, .. } => drawn.clone(),
        _ => None,
    };
    let dial = |app: &App| app.set.track(pad).unwrap().instrument.at("a_position", 0.0);
    let to = |ui: &mut Simulator<'_, Message>, p: Point| {
        ui.point_at(p);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
    };
    let _ = app.update(Message::StudioWave(WaveDo::Table(Some("Voices"))));
    assert_eq!(table(&app).unwrap().name, "Voices");
    shot(&app, "wave-voices");
    let _ = app.update(Message::StudioWave(WaveDo::Table(None)));
    assert_eq!(table(&app), None);
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Edit the waves").unwrap();
    });
    let before: Table = table(&app).expect("it starts from the waves it had");
    let i = before.nearest(dial(&app));
    assert_eq!((before.waves.len(), i), (8, 1));
    shot(&app, "wave-edit");
    // drawn on
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(300.0, 200.0));
        for (x, y) in [(500.0, 200.0), (510.0, 380.0), (760.0, 380.0), (1000.0, 220.0), (1300.0, 300.0)] {
            to(ui, Point::new(x, y));
        }
        release(ui, Point::new(1300.0, 300.0));
    });
    let after = table(&app).unwrap();
    let changed = |a: &Table, b: &Table| (0..a.waves.len()).filter(|k| a.waves[*k] != b.waves[*k]).collect::<Vec<_>>();
    assert_eq!(changed(&before, &after), [1], "only the one that's open");
    assert!(
        after.waves[1][60..120].iter().all(|v| (v - after.waves[1][60]).abs() < 0.01),
        "straight where it was drawn straight"
    );
    // a harmonic turned up
    let _ = drive(&mut app, |ui| {
        // (each is a sixty-fourth of the width: this is the sixth)
        let x = 173.0 + 1278.0 * 5.5 / 64.0;
        press(ui, Point::new(x, 555.0));
        to(ui, Point::new(x, 530.0));
        release(ui, Point::new(x, 530.0));
    });
    let louder = |t: &Table| partials(&t.waves[1], 6)[5].0;
    let turned = table(&app).unwrap();
    assert!(louder(&turned) > louder(&after) + 0.1, "{} {}", louder(&after), louder(&turned));
    // the last one picked along the bottom, and one more after it
    let _ = drive(&mut app, |ui| {
        press(ui, Point::new(172.0 + 126.0 * 7.5, 680.0));
        release(ui, Point::new(172.0 + 126.0 * 7.5, 680.0));
    });
    assert_eq!(dial(&app), 1.0);
    let _ = drive(&mut app, |ui| press(ui, Point::new(172.0 + 126.0 * 8.0 + 20.0, 680.0)));
    let t = table(&app).unwrap();
    assert_eq!((t.waves.len(), &t.waves[8] == &t.waves[7], t.nearest(dial(&app))), (9, true, 8));
    let _ = app.update(Message::StudioWave(WaveDo::Shape("Square")));
    let _ = app.update(Message::StudioWave(WaveDo::Move(8, 0)));
    assert_eq!(table(&app).unwrap().waves[0], prismo_daw::waveform::shape("Square"));
    assert_eq!(dial(&app), 0.0, "the dial goes with it");
    let _ = app.update(Message::StudioTurn(vec![(1, 0.7)]));
    let _ = app.update(Message::Released);
    shot(&app, "own-wave");
    let _ = app.update(Message::StudioTurn(vec![(1, 0.5)]));
    let _ = app.update(Message::Released);
    let _ = app.update(Message::StudioWave(WaveDo::Remove(0)));
    assert_eq!(table(&app).unwrap().waves.len(), 8);
    let small = Size::new(1100.0, 700.0);
    let _ = app.update(Message::Resized(small));
    let mut ui = Simulator::with_size(settings(), small, app.view());
    let snap = ui.snapshot(&app.theme()).unwrap();
    let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui/wave-small.png");
    let _ = std::fs::remove_file(f.with_file_name("wave-small-tiny-skia.png"));
    assert!(snap.matches_image(f).unwrap());
    drop(ui);
    let _ = app.update(Message::Resized(SIZE));
    // it's all there in the code, and in a project
    let i = app.set.track(pad).unwrap().instrument.clone();
    let back = prismo_daw::ui::instrument_from(&prismo_daw::ui::written(&i)).unwrap();
    let Instrument::Prism { drawn: Some(b), .. } = back else { panic!() };
    assert_eq!(b.waves.len(), 8);
    let kept: Instrument = serde_json::from_str(&serde_json::to_string(&i).unwrap()).unwrap();
    assert!(matches!(kept, Instrument::Prism { drawn: Some(k), .. } if k == b));
    // a table from a sound
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("hum.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 44100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..44100 {
        let t = i as f32 / 44100.0 * 150.0 * std::f32::consts::TAU;
        w.write_sample(((t.sin() + (t * 2.0).sin() * i as f32 / 44100.0) * 12000.0) as i16).unwrap();
    }
    w.finalize().unwrap();
    let _ = app.update(Message::StudioWave(WaveDo::Read(prismo_daw::ui::waves::read(&wav, 48000.0))));
    let t = table(&app).unwrap();
    assert_eq!((t.name.as_str(), t.waves.len()), ("hum", 16));
    let _ = app.update(Message::Undo);
    assert_eq!((table(&app).unwrap().name.as_str(), table(&app).unwrap().waves.len()), ("Yours", 8));
    let _ = app.update(Message::StudioWave(WaveDo::Edit(false)));
    // the toys
    let _ = app.update(Message::StudioPage(Page::Player));
    std::thread::sleep(std::time::Duration::from_millis(900));
    for (toy, name) in [(Toy::Rain, "rain"), (Toy::Pendulums, "pendulums"), (Toy::Frog, "frog")] {
        let _ = app.update(Message::StudioToy(toy));
        shot(&app, &format!("toy-{name}"));
    }
    let _ = app.update(Message::Resized(Size::new(1100.0, 700.0)));
    let mut ui = Simulator::with_size(settings(), Size::new(1100.0, 700.0), app.view());
    let snap = ui.snapshot(&app.theme()).unwrap();
    let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui/small-toys.png");
    let _ = std::fs::remove_file(f.with_file_name("small-toys-tiny-skia.png"));
    assert!(snap.matches_image(f).unwrap());
    drop(ui);
    let _ = app.update(Message::Resized(SIZE));
    // a room for the drums: the track's own effects, put on when they're asked for
    let _ = app.update(Message::SelectTrack(drums));
    let _ = app.update(Message::StudioPage(Page::Space));
    let had = app.set.track(drums).unwrap().devices.len();
    let _ = app.update(Message::StudioTurn(vec![(0, 0.0)]));
    assert_eq!(app.set.track(drums).unwrap().devices.len(), had, "none of it needs no effect");
    let _ = app.update(Message::StudioTurn(vec![(0, 0.4), (1, 0.6)]));
    let _ = app.update(Message::StudioTurn(vec![(0, 0.5), (1, 0.5)]));
    let _ = app.update(Message::Released);
    let t = app.set.track(drums).unwrap();
    let mix = |kind: &str| t.devices.iter().filter(|d| d.kind == kind).map(|d| d.params[0]).collect::<Vec<_>>();
    assert_eq!((mix("delay"), mix("reverb")), (vec![0.5], vec![0.5]));
    let echo = t.devices.iter().find(|d| d.kind == "delay").unwrap();
    assert_eq!(prismo_daw::devices::spec("delay").unwrap().params[6].show(echo.params[6]), "1/8D");
    let id = echo.id;
    let _ = app.update(Message::StudioTurn(vec![(2, 0.6)]));
    let _ = app.update(Message::Released);
    let v = app.set.device(id).unwrap().1.params[6];
    assert_eq!(prismo_daw::devices::spec("delay").unwrap().params[6].show(v), "1/4");
    shot(&app, "studio-room");
    // a beat, chopped a piece a key
    let beat: Vec<f32> = (0..96000)
        .flat_map(|i| {
            let t = i as f32 / 48000.0;
            let k = (t * 2.0) as usize;
            let x = (t * [90.0, 400.0, 130.0, 700.0][k.min(3)] * std::f32::consts::TAU).sin()
                * (-(t * 2.0).fract() * 6.0).exp()
                * 0.7;
            [x, x]
        })
        .collect();
    let beat = std::sync::Arc::new(prismo_daw::pool::Audio::new(beat));
    let _ = app.update(Message::KeysFromRead("Beat".into(), Ok(beat)));
    let id = app.set.tracks.iter().find(|t| t.name == "Beat keys").unwrap().id;
    let _ = app.update(Message::StudioPage(Page::Recording));
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Chopped up").unwrap();
    });
    let pieces = |app: &App| chops(&app.set.track(id).unwrap().instrument).len();
    assert_eq!(pieces(&app), 4);
    let m = drive(&mut app, |ui| press(ui, Point::new(900.0, 400.0)));
    assert!(matches!(m[..], [Message::StudioPiece(2)]), "{m:?}");
    shot(&app, "chopped");
    let _ = app.update(Message::StudioTurn(vec![(0, 7.0 / 15.0)]));
    let _ = app.update(Message::Released);
    assert_eq!(pieces(&app), 8);
    let _ = app.update(Message::StudioChop(false));
    assert_eq!(pieces(&app), 0);
    let _ = app.update(Message::SetView(View::Arrange));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn bluetooth_says_what_to_do() {
    use prismo_daw::bluetooth::{Found, Say, State};
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Setup));
    let sees = |app: &App, words: &str| Simulator::with_size(settings(), SIZE, app.view()).find(words).is_ok();
    let keys = Found { id: "x".into(), name: "KeyStep Air".into() };
    let n = keys.name.clone();
    let states = [
        (State::Idle, "Find a Bluetooth keyboard"),
        (State::Looking, "Looking…"),
        (State::Connecting(n.clone()), "Cancel"),
        (State::On(n.clone()), "Disconnect"),
        (State::Waiting(n), "Find another"),
        (State::Off, "Bluetooth is off"),
        (State::NotAllowed, "Try again"),
        (State::NoRadio, "Try again"),
        (State::NotInApp, "Only in the Prismo app"),
    ];
    for (i, (s, words)) in states.into_iter().enumerate() {
        app.bluetooth_said(Say::State(s));
        shot(&app, &format!("bluetooth-{i}"));
        assert!(sees(&app, words), "{words}");
    }
    app.bluetooth_said(Say::State(State::Looking));
    app.bluetooth_said(Say::Found(vec![keys]));
    shot(&app, "bluetooth-found");
    assert!(sees(&app, "KeyStep Air"));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn drawing_under_the_notes() {
    use prismo_daw::model::{Ctl, Point as At};
    use prismo_daw::ui::roll::Under;
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[1].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    assert_eq!(app.under_now(app.set.clip(clip).unwrap().1), Under::Velocity);
    let _ = app.update(Message::Under(Under::Moved(Ctl::Bend)));
    shot(&app, "bend-empty");
    // across the strip, up to the top
    let y = SIZE.height - 60.0;
    drive(&mut app, |ui| drag(ui, Point::new(400.0, y), Point::new(900.0, y - 30.0)));
    let m = &app.set.clip(clip).unwrap().1.moved;
    assert_eq!(m.len(), 1, "a bend was drawn");
    assert!(m[0].points.iter().any(|p| p.value > 0.1) && m[0].points[0] == At { beat: 0.0, value: 0.0, bend: 0.0 });
    shot(&app, "bend");
    let _ = app.update(Message::WipeUnder { from: 0.0, to: 64.0 });
    assert!(app.set.clip(clip).unwrap().1.moved.is_empty());
}

#[test]
fn clips_repeat() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[1].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    drive(&mut app, |ui| {
        ui.click("Repeat").unwrap();
    });
    let l = app.set.clip(clip).unwrap().1.looped.unwrap();
    assert_eq!((l.start, l.end), (0.0, 16.0));
    // shorter round, longer on the timeline
    let _ = app.update(Message::ClipBars(-2));
    let _ = app.update(Message::TrimClip { clip, left: false, start: 0.0, length: 28.0 });
    let c = app.set.clip(clip).unwrap().1;
    assert_eq!((c.looped.unwrap().end, c.length), (8.0, 28.0));
    shot(&app, "repeat");
    // the end of the bar over the notes, pulled in
    let y = PANEL_TOP + 40.0;
    drive(&mut app, |ui| drag(ui, Point::new(1470.0, y), Point::new(770.0, y)));
    let l = app.set.clip(clip).unwrap().1.looped.unwrap();
    assert!((l.end - 4.0).abs() < 0.6, "{l:?}");
}

/// The middle of a square of the clip grid, or of its starting end.
fn square(col: usize, row: usize, start: bool) -> Point {
    Point::new(
        150.0 + 142.0 * col as f32 + if start { 14.0 } else { 80.0 },
        45.0 + 41.0 + 34.0 + 46.0 * row as f32 + 23.0,
    )
}

#[test]
fn a_grid_to_play_from() {
    use prismo_daw::ui::View;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(View::Clips));
    shot(&app, "clips-empty");
    drive(&mut app, |ui| {
        ui.click("Fill it from the timeline").unwrap();
    });
    assert_eq!(app.set.scenes.len(), 2, "clips start in two places");
    assert_eq!(app.set.tracks.iter().map(|t| t.slots.len()).sum::<usize>(), 4);
    // its left end starts it, the rest opens it
    let m = drive(&mut app, |ui| click(ui, square(1, 0, true)));
    let bass = app.set.tracks[1].slots[0].clip.id;
    assert!(matches!(m[..], [Message::GridPress(c), Message::GridRelease] if c == bass), "{m:?}");
    drive(&mut app, |ui| click(ui, square(1, 0, false)));
    assert_eq!(app.open, Some(bass));
    shot(&app, "clips");
    // an empty square: a click anywhere on it makes a clip that repeats
    drive(&mut app, |ui| click(ui, square(1, 1, true)));
    assert_eq!(app.set.tracks[1].slots.len(), 2);
    let _ = app.update(Message::Undo);
    drive(&mut app, |ui| click(ui, square(1, 2, false)));
    assert_eq!(app.set.tracks[1].slots.len(), 2);
    assert!(app.set.scenes.len() >= 3 && app.open_clip().unwrap().1.looped.is_some());
    // moved to another track, copied, deleted, and back
    let clip = app.open.unwrap();
    drive(&mut app, |ui| drag(ui, square(1, 2, false), square(0, 3, false)));
    assert_eq!(app.set.slot(clip).unwrap().0.id, app.set.tracks[0].id);
    let _ = app.update(Message::Duplicate);
    assert_eq!(app.set.tracks[0].slots.len(), 3);
    let _ = app.update(Message::DeleteSelected);
    assert_eq!(app.set.tracks[0].slots.len(), 2);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks[0].slots.len(), 3);
    // what follows it
    let _ = app.update(Message::GridChoose(app.set.tracks[1].id, 0));
    use prismo_daw::model::{Go, Launching, Then};
    let then = Some(Then { after: 16.0, go: Go::Random, chance: 0.5 });
    let _ = app.update(Message::Launching(bass, Launching { then, ..Default::default() }));
    shot(&app, "clips-then");
    // a tune from Browse lands in the grid, not on the timeline
    let on_timeline = app.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let _ = app.update(Message::ClipToGrid(app.set.tracks[2].clips[0].id));
    assert_eq!(app.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>(), on_timeline);
    // a beat goes into an empty clip that's been made for it, if that's what's chosen
    let drums = app.set.tracks[2].id;
    let _ = app.update(Message::GridAdd(drums, 6));
    let (n, blank) = (app.set.tracks[2].slots.len(), app.open.unwrap());
    let beat = prismo_daw::patterns::ALL.iter().position(|p| p.part.name() == "Drums").unwrap();
    let _ = app.update(Message::UsePattern(beat));
    let (t, c) = app.open_clip().unwrap();
    assert!(t.id == drums && t.slots.len() == n && !c.notes.is_empty(), "filled, and no other made: {}", app.status);
    assert!(app.set.clip(blank).is_none());
    let _ = app.update(Message::GridToSong(bass));
    assert!(app.view == View::Arrange && app.set.tracks[1].clips.len() == 2);
    // it all saves
    let again = Set::from_json(&app.set.to_json()).unwrap();
    assert_eq!(again, app.set);
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn keeping_what_was_played() {
    use prismo_daw::audio::{Heard, On, RecNote, Turned};
    use prismo_daw::ui::View;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(View::Clips));
    let play = |app: &mut App, at: f64, key: u8, on: bool, playing: bool| {
        let note = RecNote { beat: at, pass: 0, key, velocity: 0.8, on, what: Default::default(), who: 0 };
        app.launcher.heard.push_back(Heard { note, playing });
    };
    let _ = app.update(Message::KeepPlayed);
    assert!(app.set.scenes.is_empty(), "nothing to keep");
    // while it plays: something long ago, then a phrase over bars 11 and 12 with a long last note
    for (at, key, on) in
        [(3.0, 50, true), (3.5, 50, false), (40.02, 60, true), (41.0, 60, false), (42.0, 64, true), (47.9, 64, false)]
    {
        play(&mut app, at, key, on, true);
    }
    let _ = app.update(Message::KeepPlayed);
    let c = &app.set.tracks[0].slots[0].clip;
    assert_eq!((c.length, c.notes.len()), (8.0, 2));
    assert!((c.notes[0].start - 0.02).abs() < 1e-6 && c.notes[1].start == 2.0);
    // from a standstill, it's in seconds, and starts where the first note did
    app.set.tempo = 120.0;
    for (at, on) in [(100.0, true), (100.4, false), (101.0, true), (101.3, false)] {
        play(&mut app, at, 62, on, false);
    }
    let _ = app.update(Message::KeepPlayed);
    let c = &app.set.tracks[0].slots[1].clip;
    assert_eq!((c.length, c.notes.len(), c.notes[0].start, c.notes[1].start), (4.0, 2, 0.0, 2.0));

    // what the grid played, onto the timeline: a clip started late, then quiet, then the song
    let (t, clip) = (app.set.tracks[0].id, c.id);
    let turn = |beat, on, into| Turned { beat, track: t, on, into };
    app.launcher.turned =
        vec![turn(4.0, On::Clip { clip, since: 0.0 }, 1.0), turn(10.0, On::Nothing, 0.0), turn(12.0, On::Song, 0.0)];
    app.lay_down(16.0);
    let at: Vec<(f64, f64)> = app.set.tracks[0].clips.iter().map(|c| (c.start, c.length)).collect();
    assert!(at.contains(&(0.0, 4.0)) && at.contains(&(12.0, 4.0)) && at.contains(&(4.0, 6.0)), "{at:?}");
    let laid = app.set.tracks[0].clips.iter().find(|c| c.start == 4.0).unwrap();
    assert_eq!(laid.looped.unwrap().from, 1.0);
}

#[test]
fn note_effects_have_cards() {
    use prismo_daw::notefx::Does;
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(t));
    let _ = app.update(Message::SetTab(Tab::Devices));
    drive(&mut app, |ui| {
        ui.click("Arpeggiator").unwrap();
    });
    assert!(matches!(app.set.tracks[0].note_fx[0].does, Does::Arp { .. }));
    for does in Does::all().into_iter().skip(1) {
        let _ = app.update(Message::AddNoteFx(t, does));
    }
    assert_eq!(app.set.tracks[0].note_fx.len(), 7);
    shot(&app, "notefx");
    drive(&mut app, |ui| {
        ui.click("Remove").unwrap();
    });
    assert_eq!(app.set.tracks[0].note_fx.len(), 6);
    assert_eq!(Set::from_json(&app.set.to_json()).unwrap(), app.set);
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn layers_and_drums_of_their_own() {
    let mut app = App::new(Set::demo(), None, false);
    let (bass, drums) = (app.set.tracks[1].id, app.set.tracks[2].id);
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    drive(&mut app, |ui| {
        ui.click("+ Layer").unwrap();
    });
    let layer = &app.set.tracks[2];
    assert!(layer.hears.unwrap().track == bass && app.track == Some(layer.id) && app.set.depth(layer.id) == 1);
    shot(&app, "layer");
    // a drum by its name in the grid
    let clip = app.set.track(drums).unwrap().clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    drive(&mut app, |ui| right_click(ui, Point::new(40.0, PANEL_TOP + 75.0)));
    drive(&mut app, |ui| drop(ui.click("Any other sound\u{2026}").unwrap()));
    let l = app.set.layers(drums).next().unwrap();
    let h = l.hears.unwrap();
    assert!(h.instead && h.low == h.high && h.low as i32 + h.transpose as i32 == 60);
    let id = l.id;
    // asked for again, it's the same one
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::PadSound(h.low));
    assert!(app.track == Some(id) && app.set.layers(drums).count() == 1);
    let _ = app.update(Message::OpenClip(clip));
    shot(&app, "pad-sound");
    let _ = app.update(Message::Hears(id, None));
    assert_eq!(app.set.layers(drums).count(), 0);
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

#[test]
fn effect_settings_and_a_looper() {
    use prismo_daw::effects::{Ask, At, Doing};
    use prismo_daw::ui::FxOf;
    let dir = std::env::temp_dir().join(format!("prismo-ui-fx-{}", std::process::id()));
    prismo_daw::presets::keep_in(dir.join("effects"));
    let mut app = App::new(Set::demo(), Some(dir.join("song.json")), false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let had = app.set.track(bass).unwrap().devices.len();
    // a whole set, and another in its place
    let _ = app.update(Message::UseFx(FxOf::All(bass), "Electric guitar".into()));
    let kinds =
        |app: &App| app.set.track(bass).unwrap().devices[had..].iter().map(|d| d.kind.clone()).collect::<Vec<_>>();
    assert_eq!(kinds(&app), ["gate", "amp", "tape", "reverb"]);
    let _ = app.update(Message::UseFx(FxOf::All(bass), "Old telephone".into()));
    assert_eq!(kinds(&app), ["eq4", "distortion"]);
    shot(&app, "fx-set");
    // one effect's settings, kept by a name and used again
    let id = app.set.track(bass).unwrap().devices[had + 1].id;
    let of = FxOf::One(id);
    let _ = app.update(Message::UseFx(of, "Fuzz".into()));
    let fuzz = app.set.device(id).unwrap().1.params.clone();
    let _ = app.update(Message::KeepFx(Some(of)));
    let _ = app.update(Message::KeepFxName("My fuzz".into()));
    shot(&app, "fx-naming");
    let _ = app.update(Message::KeepFxAs);
    let _ = app.update(Message::UseFx(of, "A little warmth".into()));
    assert_ne!(app.set.device(id).unwrap().1.params, fuzz);
    let _ = app.update(Message::UseFx(of, "My fuzz".into()));
    assert_eq!(app.set.device(id).unwrap().1.params, fuzz);
    // the track's own set, on another track
    let _ = app.update(Message::KeepFx(Some(FxOf::All(bass))));
    let _ = app.update(Message::KeepFxName("Bass line".into()));
    let _ = app.update(Message::KeepFxAs);
    let drums = app.set.tracks[0].id;
    let was = app.set.track(drums).unwrap().devices.len();
    let _ = app.update(Message::UseFx(FxOf::All(drums), "Bass line".into()));
    assert_eq!(app.set.track(drums).unwrap().devices.len(), was + had + 2);
    let mut ids: Vec<u64> = app.set.all_tracks().flat_map(|t| &t.devices).map(|d| d.id).collect();
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), n, "every effect is its own");

    // a looper: what it's doing, and its loop as a clip
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
    let t = app.track.unwrap();
    let _ = app.update(Message::AddDevice(t, "looper".into()));
    let d = app.set.track(t).unwrap().devices[0].clone();
    let (mut run, _) = prismo_daw::devices::Running::for_device(&d, 48000.0).unwrap();
    let mut go = |from: f64, beats: f64| {
        let frames = (beats * 24000.0) as usize;
        for i in 0..frames / 480 {
            let mut io = [0.25; 960];
            run.process(&mut io, &d.params, None, At::playing(120.0, 48000.0, from + i as f64 * 0.02));
        }
    };
    shot(&app, "looper-empty");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Record").unwrap();
    });
    go(4.0, 6.0);
    shot(&app, "looper-recording");
    go(10.0, 3.0);
    assert_eq!(prismo_daw::effects::looper(d.id).unwrap().doing(), Doing::Playing);
    shot(&app, "looper-playing");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Add more").unwrap();
    });
    go(13.0, 1.0);
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Done adding").unwrap();
    });
    let before = app.set.tracks.len();
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Keep as a clip").unwrap();
    });
    assert_eq!(app.set.tracks.len(), before + 1);
    let new = app.set.tracks.iter().find(|t| t.name.starts_with("Loop")).unwrap();
    let c = &new.clips[0];
    assert_eq!((c.start, c.length), (4.0, 8.0), "where it was played");
    assert!((c.audio.as_ref().unwrap().warp.unwrap() - 120.0).abs() < 0.01);
    assert_eq!(app.track, Some(t), "still on the looper");
    go(14.0, 1.0);
    assert_eq!(prismo_daw::effects::looper(d.id).unwrap().doing(), Doing::Empty);
    prismo_daw::effects::looper(d.id).unwrap().ask(Ask::Nothing);
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_knob_of_ones_own() {
    let dir = std::env::temp_dir().join(format!("prismo-ui-knob-{}", std::process::id()));
    prismo_daw::mine::keep_in(dir.join("sounds"));
    let mut app = App::new(Set::demo(), Some(dir.join("song.json")), false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let inst = |id: &str| Target::Instrument { id: id.into() };
    // from a knob's menu: a new one, then another thing for it to turn
    let _ = app.update(Message::KnobMenu(bass, inst("f1_cutoff"), "Brightness".into(), 1000.0));
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Turn it and others with one knob").unwrap();
    });
    let _ = app.update(Message::KnobMenu(bass, inst("f1_reso"), "Resonance".into(), 0.2));
    shot(&app, "ownknob-menu");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Turn it with Knob 1").unwrap();
    });
    let m = app.set.track(bass).unwrap().mods.last().unwrap().clone();
    assert_eq!((m.routes.len(), m.turned()), (2, Some(0.0)));
    let _ = app.update(Message::ModName(bass, m.id, "Bite".into()));
    let _ = app.update(Message::ModSet(bass, m.id, 7, 0.6));
    let _ = app.update(Message::Released);
    shot(&app, "ownknob-made");
    let turned = |app: &App, t: u64| app.set.track(t).unwrap().mods.last().and_then(|m| m.turned());
    assert_eq!(turned(&app, bass), Some(0.6));
    let _ = app.update(Message::Undo);
    assert_eq!(turned(&app, bass), Some(0.0));
    let _ = app.update(Message::Redo);
    // a controller's knob turns it
    let _ = app.update(Message::Learn);
    let _ = app.update(Message::ModSet(bass, m.id, 7, 0.5));
    let _ = app.update(Message::MidiIn([0xb0, 20, 10]));
    let _ = app.update(Message::MidiIn([0xb0, 20, 127]));
    assert_eq!(turned(&app, bass), Some(1.0));
    // it's kept with the sound
    let _ = app.update(Message::KeepSound(Some(bass)));
    let _ = app.update(Message::KeepName("Biter".into()));
    let _ = app.update(Message::KeepSoundAs);
    let _ = app.update(Message::UseInstrument("Mine · Biter".into(), true));
    let new = app.set.tracks.iter().find(|t| t.name == "Biter").unwrap();
    let k = new.mods.last().unwrap();
    assert_eq!((k.name.as_str(), k.routes.len()), ("Bite", 2));
    assert_ne!(k.id, m.id);
    // a copy of the track has its own
    let _ = app.update(Message::Automate(bass, Target::Knob { knob: m.id }));
    let _ = app.update(Message::DuplicateTrack(bass));
    let copy = app.set.tracks.iter().find(|t| t.name == "Bass 2").unwrap();
    let id = copy.mods.last().unwrap().id;
    assert_ne!(id, m.id);
    assert!(copy.automation.iter().all(|l| l.target != Target::Knob { knob: m.id }));
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn effects_side_by_side() {
    use prismo_daw::ui::FxOf;
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let had = app.set.track(bass).unwrap().devices.len();
    let _ = app.update(Message::AddDevice(bass, "split".into()));
    let split = app.set.track(bass).unwrap().devices[had].id;
    shot(&app, "split-new");
    let _ = app.update(Message::DeviceParam(split, 0, 3.0));
    let _ = app.update(Message::Released);
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Highs").unwrap();
    });
    let _ = app.update(Message::AddTo(split, 1, "chorus".into()));
    let _ = app.update(Message::AddTo(split, 0, "compressor".into()));
    // the part last added to is the one that shows
    drive(&mut app, |ui| {
        assert!(ui.find("Lows · Compressor").is_ok() && ui.find("Highs · Chorus").is_err());
    });
    shot(&app, "split-lows");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Highs").unwrap();
    });
    drive(&mut app, |ui| {
        assert!(ui.find("Highs · Chorus").is_ok());
    });
    let _ = app.update(Message::RemoveDevice(split));
    assert_eq!(app.set.track(bass).unwrap().devices.len(), had);
    // one that's ready made
    let _ = app.update(Message::UseFx(FxOf::All(bass), "Thick bass".into()));
    let parts: Vec<Option<u8>> = app.set.track(bass).unwrap().devices[had..].iter().map(|d| d.part).collect();
    assert_eq!(parts, [None, Some(0), Some(1), Some(1)]);
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn an_instrument_of_several_recordings() {
    use prismo_daw::mine::Edge;
    use prismo_daw::studio::{Page, zones};
    use prismo_daw::ui::studio::ZoneDo;
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("prismo-ui-zones-{}", std::process::id()));
    let mut app = App::new(Set::demo(), Some(dir.join("song.json")), false);
    let hum = |hz: f32, level: f32| {
        let v: Vec<f32> =
            (0..48000).flat_map(|i| [(i as f32 / 48000.0 * hz * std::f32::consts::TAU).sin() * level; 2]).collect();
        Ok(std::sync::Arc::new(prismo_daw::pool::Audio::new(v)))
    };
    // one recording: the page says what to do
    let _ = app.update(Message::KeysFromRead("Hum".into(), hum(220.0, 0.4)));
    let _ = app.update(Message::SetView(View::Studio));
    let _ = app.update(Message::StudioPage(Page::Keys));
    shot(&app, "zones-one");
    let of = |app: &App| zones(&app.set.track(app.track.unwrap()).unwrap().instrument).to_vec();
    let more = vec![
        ("Hum C4".to_string(), hum(261.63, 0.05)),
        ("Hum C4 loud".into(), hum(261.63, 0.8)),
        ("Hum A4".into(), hum(440.0, 0.4)),
        ("Nothing".into(), Err("it isn't a sound file".into())),
    ];
    let _ = app.update(Message::ZonesFromRead(more, false));
    let z = of(&app);
    let at: Vec<_> = z.iter().map(|z| (z.name.as_str(), z.note.round() as u8, z.lo, z.hi, z.soft)).collect();
    let want =
        [("Hum", 57, 0, 58, 0), ("Hum C4", 60, 59, 64, 0), ("Hum C4 loud", 60, 59, 64, 64), ("Hum A4", 69, 65, 127, 0)];
    assert_eq!(at, want);
    assert!(app.status.contains("Nothing"), "{}", app.status);
    let _ = app.update(Message::Zone(ZoneDo::Choose(2)));
    shot(&app, "zones-four");
    // a side dragged is one step to undo
    let _ = app.update(Message::Zone(ZoneDo::Edge(0, Edge::High, 50)));
    let _ = app.update(Message::Zone(ZoneDo::Edge(0, Edge::High, 45)));
    let _ = app.update(Message::Released);
    assert_eq!((of(&app)[0].hi, of(&app)[1].lo), (45, 46));
    let _ = app.update(Message::Undo);
    assert_eq!(of(&app), z);
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Take turns").unwrap();
    });
    assert_eq!(of(&app)[2].soft, 0);
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Remove").unwrap();
    });
    assert_eq!(of(&app).len(), 3);
    // the song written as code has it all
    let inst = app.set.track(app.track.unwrap()).unwrap().instrument.clone();
    let again = prismo_daw::ui::instrument_from(&prismo_daw::ui::written(&inst)).unwrap();
    assert!(zones(&again) == zones(&inst));
    // several files at once make an instrument of their own, called what they share
    let files = vec![("Piano_C3".to_string(), hum(130.81, 0.4)), ("Piano_C4".into(), hum(261.63, 0.4))];
    let _ = app.update(Message::ZonesFromRead(files, true));
    let t = app.set.track(app.track.unwrap()).unwrap();
    assert_eq!((t.name.as_str(), zones(&t.instrument).len()), ("Piano", 2));
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
    let _ = app.update(Message::SetView(View::Arrange));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_daws_own_synths() {
    use prismo_daw::studio::Page;
    let _turn = PIANO.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = App::new(Set::demo(), None, false);
    for (label, shown) in [("Keys · Church bell", "own-bell"), ("Lead · Wire lead", "own-tones")] {
        assert!(app.choices.iter().any(|c| c == label), "{label} is listed");
        let _ = app.update(Message::UseInstrument(label.into(), true));
        let t = app.track.unwrap();
        assert_eq!(app.set.track(t).unwrap().sound(), label);
        let _ = app.update(Message::SetView(View::Arrange));
        let _ = app.update(Message::SetTab(Tab::Devices));
        shot(&app, &format!("{shown}-panel"));
        // every page of its controls can be shown
        for p in prismo_daw::params::instrument(&app.set.track(t).unwrap().instrument) {
            let _ = app.update(Message::InstGroup(p.group.clone()));
            drive(&mut app, |_| {});
        }
        let _ = app.update(Message::SetView(View::Studio));
        let page = if label.contains("bell") { Page::Body } else { Page::Tones };
        let _ = app.update(Message::StudioPage(page));
        shot(&app, &format!("{shown}-studio"));
        // dragging the picture turns two of its dials, as one step
        let was = app.set.track(t).unwrap().instrument.clone();
        let _ = drive(&mut app, |ui| {
            ui.point_at(Point::new(600.0, 300.0));
            ui.simulate([
                iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ]);
        });
        assert_ne!(app.set.track(t).unwrap().instrument, was);
        let _ = app.update(Message::Undo);
        assert_eq!(app.set.track(t).unwrap().instrument, was);
        let _ = app.update(Message::Surprise(t));
        assert_ne!(app.set.track(t).unwrap().instrument, was);
        // saved and opened, it's the same
        let again = Set::from_json(&app.set.to_json()).unwrap();
        assert_eq!(again.track(t).unwrap().instrument, app.set.track(t).unwrap().instrument);
        let _ = app.update(Message::SetView(View::Arrange));
    }
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn gear_outside_the_computer() {
    use prismo_daw::model::From;
    use prismo_daw::ui::GearDo;
    let _port = prismo_daw::gear::pretend("Little Synth");
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Setup));
    shot(&app, "gear-none");
    let _ = app.update(Message::MidiRefresh);
    assert_eq!(app.wires.gear, ["Little Synth"]);
    shot(&app, "gear-setup");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Play it from a track").unwrap();
    });
    let t = app.track.unwrap();
    assert_eq!(app.set.track(t).unwrap().sound(), "My gear · Little Synth");
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "gear-track");
    let _ = app.update(Message::Gear(t, GearDo::Channel(9)));
    let _ = app.update(Message::Gear(t, GearDo::Program(Some(4))));
    let _ = app.update(Message::Gear(t, GearDo::Hear(Some(From::Main))));
    assert!(app.status.contains("Line it up"), "{}", app.status);
    shot(&app, "gear-back");
    let inst = app.set.track(t).unwrap().instrument.clone();
    assert!(matches!(inst, Instrument::Gear { channel: 9, program: Some(4), hear: Some(From::Main), .. }));
    let again = prismo_daw::ui::instrument_from(&prismo_daw::ui::written(&inst)).unwrap();
    assert_eq!(again, inst);
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Record it").unwrap();
    });
    let r = app.set.track(app.track.unwrap()).unwrap();
    assert_eq!((r.kind, r.from, r.arm), (Kind::Audio, From::Track(t), true));
    // the export says it isn't in it, once it has something to play
    let _ = app.update(Message::CreateClip { track: t, start: 0.0 });
    let _ = app.update(Message::ExportOpen);
    drive(&mut app, |ui| {
        assert!(ui.find("Cancel").is_ok());
    });
    shot(&app, "gear-export");
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn a_box_outside() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(bass));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let _ = app.update(Message::AddDevice(bass, "outside".into()));
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Line it up").unwrap();
    });
    assert!(app.status.contains("Setup"), "there's no sound card to line it up with: {}", app.status);
    shot(&app, "box-outside");
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn in_time_with_others() {
    use prismo_daw::ui::With;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Setup));
    shot(&app, "together-alone");
    let _ = app.update(Message::KeepTime(With::Beat("Drum box".into())));
    assert!(app.status.contains("Drum box"), "{}", app.status);
    let c = prismo_daw::together::hear;
    // it starts: so does the song, at its pace
    let each = std::time::Duration::from_secs_f64(60.0 / 140.0 / 24.0);
    c("Drum box", &[0xfa]);
    let began = std::time::Instant::now();
    for k in 0..30u32 {
        std::thread::sleep((began + each * k).saturating_duration_since(std::time::Instant::now()));
        c("Drum box", &[0xf8]);
    }
    let _ = app.update(Message::Tick);
    assert!((app.set.tempo - 140.0).abs() < 4.0, "{}", app.set.tempo);
    shot(&app, "together-beat");
    let _ = app.update(Message::KeepTime(With::Link));
    if app.with == With::Link {
        shot(&app, "together-link");
        let _ = drive(&mut app, |ui| {
            let _ = ui.click("Link").unwrap();
        });
        assert_eq!(app.with, With::Alone);
    }
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

mod plugins;

#[test]
fn a_plugins_outputs_and_notes() {
    use prismo_daw::model::From;
    let Some(path) = plugins::parts() else { return };
    let mut set = Set::default();
    let inst = Instrument::Plugin {
        path: path.to_string_lossy().into_owned(),
        id: "test.parts".into(),
        name: "Parts".into(),
        state: None,
        values: vec![],
    };
    let drums = set.add_track("Drums", inst);
    let mut app = App::new(set, None, false);
    let _ = app.update(Message::SelectTrack(drums));
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "outputs-before");
    // one, then the rest
    let _ = app.update(Message::SplitOut(drums, Some(1)));
    assert!(app.status.contains("Output 3"), "{}", app.status);
    let _ = app.update(Message::SplitOut(drums, None));
    let from: Vec<From> = app.set.tracks.iter().map(|t| t.from).collect();
    assert_eq!(from[1..], [From::Out(drums, 1), From::Out(drums, 0), From::Out(drums, 2)]);
    let _ = app.update(Message::SelectTrack(drums));
    shot(&app, "outputs-after");
    let _ = drive(&mut app, |ui| {
        let _ = ui.click("Play its notes").unwrap();
    });
    let made = app.set.track(app.track.unwrap()).unwrap();
    assert!(made.hears.unwrap().made && app.set.tracks[1].id == made.id);
    shot(&app, "outputs-notes");
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn a_controller_just_works() {
    use prismo_daw::surface::{Kind, place};
    // a Launchpad, pressed and watched
    let lights = prismo_daw::gear::pretend("Launchpad X LPX MIDI In");
    let (press, from) = std::sync::mpsc::channel();
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::GridFromSong);
    let _ = app.update(Message::SetView(View::Clips));
    app.wires.ports = vec!["Launchpad X LPX MIDI Out".into(), "Some box".into()];
    app.decks.plug("Launchpad X LPX MIDI Out", Kind::Launchpad(0x0c), from, None);
    let _ = app.update(Message::Tick);
    let sent: Vec<Vec<u8>> = lights.try_iter().map(|x| x.1).collect();
    assert_eq!(sent[0], [0xf0, 0, 0x20, 0x29, 2, 0x0c, 0x0e, 1, 0xf7], "told a program's here");
    // the first track's first clip is lit in its colour, and an empty square isn't
    let led = |n: u8| sent.iter().rev().find(|m| m.len() == 13 && m[8] == n).map(|m| [m[9], m[10], m[11]]).unwrap();
    assert!(led(81).iter().any(|x| *x > 10) && led(11) == [0, 0, 0], "{:?}", led(81));
    // its arrows move what it shows
    press.send([0xb0, 94, 127]).unwrap();
    let _ = app.update(Message::Tick);
    shot(&app, "controller-grid");
    let _ = app.update(Message::SetTab(Tab::Setup));
    shot(&app, "controller-setup");

    // a fader box: a hand on it moves the track, and the track moves it
    let motors = prismo_daw::gear::pretend("X-Touch INT");
    let (hand, from) = std::sync::mpsc::channel();
    app.decks.plug("X-Touch INT", Kind::Mackie, from, None);
    let first = app.set.tracks[0].id;
    hand.send([0x90, 104, 127]).unwrap();
    hand.send([0xe0, 0, 0x40]).unwrap();
    hand.send([0x90, 16, 127]).unwrap();
    let _ = app.update(Message::Tick);
    let t = app.set.track(first).unwrap();
    assert!((place(t.volume) - 0.5).abs() < 0.01 && t.mute, "{}", t.volume);
    motors.try_iter().for_each(drop);
    hand.send([0x90, 104, 0]).unwrap();
    let _ = app.update(Message::Volume(first, 0.0));
    std::thread::sleep(std::time::Duration::from_millis(50));
    let _ = app.update(Message::Tick);
    let sent: Vec<Vec<u8>> = motors.try_iter().map(|x| x.1).collect();
    let v = (place(0.0) * 16383.0).round() as u16;
    assert!(sent.contains(&vec![0xe0, (v & 127) as u8, (v >> 7) as u8]), "{sent:?}");

    // a keyboard's knobs turn the sound's main controls, from where they are
    let (turn, from) = std::sync::mpsc::channel();
    let Some(Kind::Knobs(at)) = prismo_daw::surface::known("MPK mini 3") else { panic!() };
    app.decks.plug("MPK mini 3", Kind::Knobs(at), from, None);
    let _ = app.update(Message::SelectTrack(first));
    let was = app.set.track(first).unwrap().instrument.clone();
    turn.send([0xb0, at[0], 0]).unwrap();
    let _ = app.update(Message::Tick);
    turn.send([0xb0, at[0], 127]).unwrap();
    let _ = app.update(Message::Tick);
    let now = &app.set.track(first).unwrap().instrument;
    let spec = prismo_daw::params::main(now).iter().find(|p| p.choices.is_empty()).unwrap();
    assert_ne!(&was, now);
    assert_eq!(now.value(&spec.id), Some(spec.max));
    // let go of, the Launchpad's itself again
    lights.try_iter().for_each(drop);
    app.decks.open.clear();
    assert_eq!(lights.try_iter().last().unwrap().1, [0xf0, 0, 0x20, 0x29, 2, 0x0c, 0x0e, 0, 0xf7]);
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn setup_shows_what_matters() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Setup));
    let there = |app: &mut App, s: &'static str| {
        let mut yes = false;
        drive(app, |ui| yes = ui.find(s).is_ok());
        yes
    };
    for s in ["Buffer", "Sample rate", "Computer", "Knobs", "Keep time with", "If one crashes"] {
        assert!(!there(&mut app, s), "{s}");
    }
    drive(&mut app, |ui| {
        ui.click("More settings").unwrap();
    });
    shot(&app, "setup-more");
    for s in ["Buffer", "Sample rate", "Computer", "Knobs", "Keep time with", "If one crashes"] {
        assert!(there(&mut app, s), "{s}");
    }
    // one that's been changed stays in sight
    let _ = app.update(Message::MoreSetup(false));
    app.audio_setup.buffer = Some(512);
    assert!(there(&mut app, "Buffer") && !there(&mut app, "Sample rate"));
}

#[test]
fn main_screens() {
    use prismo_daw::ui::View;
    let mut app = App::new(Set::demo(), None, false);
    let first = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(first));
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "main-sound");
    let clip = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::SetTab(Tab::Editor));
    shot(&app, "main-clip");
    let _ = app.update(Message::SetTab(Tab::Song));
    shot(&app, "main-song");
    let _ = app.update(Message::SetView(View::Mixer));
    shot(&app, "main-mixer");
}

#[test]
fn effects_start_with_a_few() {
    let mut app = App::new(Set::demo(), None, false);
    let first = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(first));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let there = |app: &mut App, s: &'static str| {
        let mut yes = false;
        drive(app, |ui| yes = ui.find(s).is_ok());
        yes
    };
    for (s, few) in [("Reverb", true), ("Echoes", true), ("Vocoder", false), ("+ In time", false)] {
        assert_eq!(there(&mut app, s), few, "{s}");
    }
    drive(&mut app, |ui| {
        ui.click("All effects").unwrap();
    });
    assert!(there(&mut app, "Vocoder") && there(&mut app, "+ In time"));
    // a knob made to move shows what's moving it, wherever that was asked for
    let _ = app.update(Message::AllFx(false));
    let _ = app.update(Message::AddMod(first, false));
    assert!(there(&mut app, "+ In time"));
}

#[test]
fn the_clip_toolbar_is_short() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::SetTab(Tab::Editor));
    drive(&mut app, |ui| {
        ui.click("Tidy timing").unwrap();
    });
    let _ = app.update(Message::ScaleKind(prismo_daw::ui::roll::SCALES[0].0.into()));
    assert!(app.scale.is_some());
    shot(&app, "clip-scale");
    let _ = app.update(Message::ScaleKind("Any notes".into()));
    assert!(app.scale.is_none());
}

/// Echo's put on a track, turned down and taken off again, all by asking for it.
#[test]
fn echo_on_and_off_by_asking() {
    use prismo_daw::ui::palette::matches;
    let mut app = App::new(Set::demo(), None, false);
    app.track = Some(app.set.tracks[0].id);
    let had = app.set.tracks[0].devices.clone();
    let ask = |app: &mut App, what: &str, want: &str| {
        let (name, _, does) = matches(app, what).remove(0);
        assert!(name.starts_with(want), "{what}: {name}");
        let _ = app.update(does);
    };
    let mix = |app: &App| {
        let d = app.set.tracks[0].devices.last().unwrap();
        let spec = prismo_daw::devices::spec(&d.kind).unwrap();
        d.params[spec.params.iter().position(|p| p.label == "Mix").unwrap()]
    };
    ask(&mut app, "put some echo on it", "Add Delay");
    assert_eq!(app.status, "Delay is on Pad now. Turn Mix for more of it, or less");
    let was = mix(&app);
    ask(&mut app, "too much echo", "Less Delay");
    assert!(mix(&app) < was);
    assert_eq!(app.status, "Less Delay: Mix is 18% now, and was 30%. Do it again for less still, or Undo");
    let _ = app.update(Message::Undo);
    assert_eq!(mix(&app), was);
    ask(&mut app, "remove echo", "Take off Delay");
    assert_eq!(app.set.tracks[0].devices, had);
    // and a track that's too loud says what was done about it
    let _ = app.update(Message::Volume(app.set.tracks[2].id, -6.0));
    let _ = app.update(Message::Released);
    let name = app.set.tracks[2].name.to_lowercase();
    ask(&mut app, &format!("{name} too loud"), "Quieter");
    assert!(app.status.ends_with("went from -6 to -9 dB. Do it again to go quieter still, or Undo"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks[2].volume, -6.0);
}

/// Not that beat? There's another, and another, till it's changed by hand.
#[test]
fn another_beat_or_tune() {
    use prismo_daw::model::Instrument;
    use prismo_daw::ui::View;
    for view in [View::Arrange, View::Clips] {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::SetView(view));
        let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::kit()));
        let id = app.track.unwrap();
        let _ = app.update(Message::ReadyMade(id));
        let clip = |a: &App| {
            let t = &a.set.tracks[0];
            t.clips.first().or(t.slots.first().map(|s| &s.clip)).unwrap().clone()
        };
        let first = clip(&app);
        let mut been = vec![first.name.clone()];
        for _ in 0..7 {
            drive(&mut app, |ui| {
                ui.click("Another one").unwrap();
            });
            let c = clip(&app);
            assert!(!been.contains(&c.name) && c.id == first.id && c.length >= first.length, "{}", c.name);
            been.push(c.name);
        }
        if view == View::Arrange {
            shot(&app, "another-one");
        }
        // round to the first again, and Undo goes back one
        let _ = app.update(Message::AnotherOne);
        assert_eq!((clip(&app).name, clip(&app).notes), (first.name.clone(), first.notes.clone()));
        let _ = app.update(Message::Undo);
        assert_eq!(clip(&app).name, been[7]);
        drive(&mut app, |ui| assert!(ui.find("Another one").is_ok()));
        // once it's theirs, it isn't offered to be thrown away
        let mut mine = app.set.clone();
        mine.clip_mut(first.id).unwrap().notes.pop();
        app.set = mine;
        drive(&mut app, |ui| assert!(ui.find("Another one").is_err()));
    }
}

/// A sound that's just been picked can be gone on from, one after another, without the menu.
#[test]
fn the_next_sound() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("beat".into()));
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::ReadyMade(bass));
    drive(&mut app, |ui| assert!(ui.find("Next sound").is_err() && ui.find("Another one").is_ok()));
    let _ = app.update(Message::SetInstrument(bass, "Bass · Round bass".into()));
    assert!(app.status.starts_with("Round bass"), "{}", app.status);
    let label = |a: &App| a.set.tracks[1].instrument.label();
    let mut been = vec![label(&app)];
    for _ in 0..5 {
        drive(&mut app, |ui| {
            assert!(ui.find("Another one").is_err(), "one thing at a time");
            ui.click("Next sound").unwrap();
        });
        assert!(label(&app).starts_with("Bass · ") && !been.contains(&label(&app)), "{}", label(&app));
        been.push(label(&app));
    }
    shot(&app, "next-sound");
    let _ = app.update(Message::Undo);
    assert_eq!(label(&app), been[4]);
    // and from there it's on to one that's not been turned down
    drive(&mut app, |ui| drop(ui.click("Next sound").unwrap()));
    assert!(!been.contains(&label(&app)), "{}", label(&app));
    // it's the sound that's being tried only till something else is done
    let _ = app.update(Message::Mute(bass));
    drive(&mut app, |ui| assert!(ui.find("Next sound").is_err() && ui.find("Another one").is_ok()));
    // asked for, it goes on from whatever there is
    let now = label(&app);
    let _ = app.update(Message::NextSound);
    assert!(label(&app) != now && !been.contains(&label(&app)));
}

/// With a note chosen, what's said at the bottom is about that note.
#[test]
fn a_note_in_hand() {
    use prismo_daw::model::Instrument;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::sampler("Grand piano")));
    let _ = app.update(Message::ReadyMade(app.track.unwrap()));
    let says = |app: &mut App, what: &str| {
        app.status.clear();
        let mut there = false;
        drive(app, |ui| there = ui.find(what).is_ok());
        there
    };
    let one = |note: &str, chord: &str| {
        format!(
            "This note's {note}, in the chord {chord}. Drag it to move it, and Delete takes it out. “Change the notes…” has other chords that fit."
        )
    };
    let _ = app.update(Message::SelectNotes(vec![0]));
    let key = |app: &App| prismo_daw::ui::roll::key_name(app.set.tracks[0].clips[0].notes[0].key);
    let was = key(&app);
    assert_eq!(app.status, "", "what was said before isn't in the way");
    let chord = app.chord_in_hand().unwrap().1.unwrap();
    assert!(says(&mut app, &one(&was, &chord)));
    shot(&app, "note-in-hand");
    // and it's true: up goes up, and Delete's for the note, not the clip
    let _ = app.update(Message::MoveNotes { keys: 1, beats: 0.0, copy: false });
    let _ = app.update(Message::SelectNotes(vec![0, 1]));
    let many = "2 notes picked. Drag one to move them all. The arrow keys move them too, and Delete takes them out.";
    assert!(says(&mut app, many));
    let had = app.set.tracks[0].clips[0].notes.len();
    let _ = app.update(Message::DeleteSelected);
    assert_eq!(app.set.tracks[0].clips[0].notes.len(), had - 2);
    assert!(!says(&mut app, many));
}

/// The first steps, doing only what they say: what each speaks of is there to be seen.
#[test]
fn the_first_steps_as_they_say() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("first".into()));
    let now = |app: &App| app.steps.as_ref().unwrap().now();
    let drums = app.set.tracks[0].clips[0].id;
    assert_eq!(app.open, Some(drums));
    for beat in [0.0, 1.0, 2.0] {
        let _ = app.update(Message::GridPaint { key: 36, from: beat, to: beat, step: 0.25, on: true });
    }
    assert_eq!(now(&app), Some(1));
    // (as if there were something to play through)
    app.playing = true;
    let _ = app.update(Message::Noop);
    assert_eq!(now(&app), Some(2));
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::ReadyMade(bass));
    assert_eq!(now(&app), Some(3));
    drive(&mut app, |ui| assert!(ui.find("Add an effect").is_err()));
    // the menu under its name, on the timeline
    let _ = app.update(Message::SetInstrument(bass, "Bass · Wobble bass".into()));
    assert_eq!(now(&app), Some(4));
    shot(&app, "steps-effect-there");
    drive(&mut app, |ui| {
        ui.click("Delay").unwrap();
    });
    assert_eq!((now(&app), app.set.tracks[1].devices.len()), (Some(5), 1));
    // it says to do it for each track, and waits till it's been done for each
    for (track, then) in [(1, 5), (0, 6)] {
        let _ = app.update(Message::SelectClip(Some(app.set.tracks[track].clips[0].id)));
        let _ = app.update(Message::Duplicate);
        assert_eq!(now(&app), Some(then));
    }
}

/// After the first steps, a tune goes on the piano that's been waiting for one, and what's there goes on under
/// all of it.
#[test]
fn a_tune_after_the_first_steps() {
    use prismo_daw::ui::guide::Next;
    // (done, or with only the saving left)
    for (browse, saved) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::Template("first".into()));
        for _ in 0..12 {
            app.playing = true;
            let _ = app.update(Message::ShowMe);
        }
        assert_eq!(app.steps.as_ref().unwrap().now(), Some(6));
        app.steps.as_mut().unwrap().done[6] = saved;
        assert_eq!((app.set.tracks.len(), app.set.loop_end), (3, 8.0));
        // (it's going round, and part-way through)
        app.playhead = 5.0;
        let was = app.set.clone();
        if browse {
            let _ = app.update(Message::NextStep(Next::Tune));
            drive(&mut app, |ui| {
                assert!(ui.find("Add a chord track").is_err());
                ui.click("Add to Piano").unwrap();
            });
            assert!(app.status.ends_with("the rest goes round again to match"), "{}", app.status);
        } else {
            let _ = app.update(Message::ReadyMade(app.set.tracks[2].id));
        }
        shot(&app, "tune-after-steps");
        let ends = |t: &prismo_daw::model::Track| t.clips.iter().map(|c| c.start + c.length).fold(0.0, f64::max);
        let all: Vec<f64> = app.set.tracks.iter().map(ends).collect();
        assert_eq!((all, app.set.loop_end), (vec![16.0; 3], 16.0));
        let _ = app.update(Message::Undo);
        assert_eq!(app.set, was, "one Undo has it all back");
    }
}

/// The tour's pages turn with the arrow keys, and its buttons don't move about.
#[test]
fn turning_the_tours_pages() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Help(Some(0)));
    let n = prismo_daw::ui::help::TOUR.len();
    let mut at = vec![];
    for page in 0..n {
        assert_eq!(app.help, Some(page));
        let button = if page + 1 < n { "Next" } else { "Done" };
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        at.push(ui.find(button).unwrap().bounds());
        drop(ui);
        let _ = app.update(Message::Key("Right".into()));
    }
    assert_eq!(app.help, Some(n - 1), "it stops at the last");
    assert!(at.windows(2).all(|w| w[0].y == w[1].y && (w[0].x - w[1].x).abs() < 6.0), "{at:?}");
    let _ = app.update(Message::Key("Left".into()));
    assert_eq!(app.help, Some(n - 2));
    shot(&app, "tour-turned");
}

/// The ready-made parts are found by what they are and what they're called.
#[test]
fn ready_made_by_asking() {
    let mut app = App::new(Set::default(), None, false);
    for (asked, want) in [("held chords", "Held chords"), ("reggaeton", "Reggaeton"), ("rock beat", "Classic rock")] {
        let found = prismo_daw::ui::palette::matches(&app, asked);
        assert!(found[0].0.contains(want), "{asked}: {:?}", found[0].0);
        let _ = app.update(found[0].2.clone());
        assert!(app.set.tracks.iter().any(|t| t.clips.iter().any(|c| c.name == want)));
    }
}

/// A sound that's been changed says so, says it's kept, and can be put back.
#[test]
fn a_changed_sound() {
    use prismo_daw::model::Instrument;
    use prismo_daw::ui::View;
    let kept = "Your changes are kept with this song. Save this sound to use it in others.";
    let own = Instrument::prism(Some("Pluck"));
    for (inst, knob) in
        [(own, "f1_cutoff"), (Instrument::sampler("Grand piano"), "cutoff"), (Instrument::kit(), "level")]
    {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::AddTrack(Kind::Instrument, inst));
        let id = app.track.unwrap();
        let _ = app.update(Message::SetView(View::Studio));
        let was = app.set.tracks[0].instrument.clone();
        app.status.clear();
        drive(&mut app, |ui| assert!(ui.find("Put it back").is_err() && ui.find(kept).is_err(), "{knob}"));
        let p = prismo_daw::params::instrument(&was).iter().find(|p| p.id.contains(knob)).expect(knob);
        let _ = app.update(Message::InstParam(id, p.id.to_string(), p.min + (p.max - p.min) * 0.37));
        let _ = app.update(Message::Released);
        app.status.clear();
        drive(&mut app, |ui| assert!(ui.find(kept).is_ok()));
        shot(&app, "studio-changed");
        drive(&mut app, |ui| {
            ui.click("Put it back").unwrap();
        });
        assert_eq!(app.set.tracks[0].instrument, was);
        let _ = app.update(Message::Undo);
        assert_ne!(app.set.tracks[0].instrument, was);
    }
}

/// A click on a track's name that's over at once: the button's up before the name could be let go of. The track
/// isn't carried off by wherever the mouse goes next.
#[test]
fn a_quick_click_carries_nothing() {
    let mut app = App::new(Set::demo(), None, false);
    let order = |app: &App| app.set.tracks.iter().map(|t| t.id).collect::<Vec<_>>();
    let was = order(&app);
    let _ = app.update(Message::TrackHold(was[0]));
    let _ = app.update(Message::ButtonUp);
    let _ = app.update(Message::TrackOver(was[2]));
    assert_eq!(order(&app), was);
    // held on to, it's carried, and one Undo has it back
    let _ = app.update(Message::TrackHold(was[0]));
    let _ = app.update(Message::TrackOver(was[2]));
    let _ = app.update(Message::ButtonUp);
    assert_ne!(order(&app), was);
    let now = order(&app);
    let _ = app.update(Message::TrackOver(was[3]));
    assert_eq!(order(&app), now);
    let _ = app.update(Message::Undo);
    assert_eq!(order(&app), was);
}

/// On Clips too there's something ready-made to begin with, one click away, and only till there's something there.
#[test]
fn something_ready_made_in_the_grid() {
    use prismo_daw::model::Instrument;
    let second = Point::new(222.0, 187.0);
    for (inst, name) in [(Instrument::kit(), "Four on the floor"), (Instrument::sampler("Grand piano"), "Held chords")]
    {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::SetView(View::Clips));
        let _ = app.update(Message::AddTrack(Kind::Instrument, inst));
        shot(&app, "grid-ready-made");
        drive(&mut app, |ui| click(ui, second));
        let slots = |app: &App| app.set.tracks[0].slots.iter().map(|s| s.clip.name.clone()).collect::<Vec<_>>();
        assert_eq!(slots(&app), [name]);
        drive(&mut app, |ui| assert!(ui.find("Another one").is_ok()));
        // the same square after is only a square
        drive(&mut app, |ui| click(ui, second));
        assert_eq!((slots(&app).len(), app.set.tracks[0].slots[1].clip.notes.len()), (2, 0));
    }
}

/// Music that's only in the grid is one press from being a song, and a file that isn't silent.
#[test]
fn a_song_from_the_grid() {
    use prismo_daw::model::Instrument;
    let start = |tracks: &[Instrument]| {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::SetView(View::Clips));
        for i in tracks {
            let _ = app.update(Message::AddTrack(Kind::Instrument, i.clone()));
            let _ = app.update(Message::ReadyMade(app.track.unwrap()));
        }
        app
    };
    let ends = |app: &App| {
        let end = |t: &prismo_daw::model::Track| t.clips.iter().map(|c| c.start + c.length).fold(0.0, f64::max);
        app.set.tracks.iter().map(end).collect::<Vec<_>>()
    };
    let two = [Instrument::kit(), Instrument::sampler("Grand piano")];
    let mut app = start(&two);
    let was = app.set.clone();
    // (wherever else a loop's offered to be made into one)
    for go in [Message::SetView(View::Stage), Message::SetTab(prismo_daw::ui::Tab::Song)] {
        let _ = app.update(go);
        drive(&mut app, |ui| assert!(ui.find("Make it a song").is_ok()));
    }
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Devices));
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::ExportOpen);
    shot(&app, "export-from-grid");
    drive(&mut app, |ui| {
        ui.click("Make it a song").unwrap();
    });
    drive(&mut app, |ui| assert!(ui.find("Export your song").is_ok() && ui.find("Make it a song").is_err()));
    assert!(app.set.markers.iter().any(|m| m.name == "Main") && app.set.length() > 100.0);
    assert_eq!(app.set.tracks[0].slots, was.tracks[0].slots, "the grid's as it was");
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
    // two rows are two parts, one after another, and nothing stops part-way
    for t in &was.tracks {
        let _ = app.update(Message::GridMove { clip: t.slots[0].clip.id, track: t.id, row: 1, copy: true });
    }
    assert_eq!(app.set.tracks[0].slots.len(), 2);
    let _ = app.update(Message::MakeSong);
    assert_eq!((ends(&app), app.set.markers.len(), app.set.looping), (vec![64.0; 2], 2, false), "{}", app.status);
    assert!(app.set.tracks.iter().all(|t| t.clips.len() == 2 && t.clips[1].start == 32.0));
    shot(&app, "song-from-rows");
    // one part by itself goes on the timeline, and it says what it wants
    let mut app = start(&two[..1]);
    let _ = app.update(Message::MakeSong);
    assert!(ends(&app)[0] > 0.0 && app.status.contains("Add another track"), "{}", app.status);
    // asked for by its name, it's the first thing found
    let app = start(&two);
    for name in ["make it a song", "Add a drum track", "save as"] {
        let first = prismo_daw::ui::palette::matches(&app, name)[0].0.to_lowercase();
        assert!(first.starts_with(&name.to_lowercase()), "{name}: {first}");
    }
}

/// A song that's begun from "Beat" has one, to be heard at once, or changed for another.
#[test]
fn the_beat_card_has_a_beat() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("beat".into()));
    let beat = |app: &App| app.set.tracks[0].clips[0].clone();
    let first = beat(&app);
    assert!(!first.notes.is_empty() && first.length == app.set.loop_end, "it goes all the way round");
    assert!(app.set.tracks[1..].iter().all(|t| t.clips.is_empty()));
    shot(&app, "beat-card");
    drive(&mut app, |ui| {
        ui.click("Another one").unwrap();
    });
    assert_ne!(beat(&app).name, first.name);
    assert_eq!(beat(&app).length, first.length);
}

/// A track's sent to a shared effect by asking, and what's shared says who goes through it.
#[test]
fn sent_by_asking() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Return, prismo_daw::model::Instrument::kit()));
    let shared = app.track.unwrap();
    let name = app.set.track(shared).unwrap().name.clone();
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let asked = format!("send to {}", name.to_lowercase());
    let found = prismo_daw::ui::palette::matches(&app, &asked);
    assert!(found[0].0.starts_with(&format!("Send Pad to {name}")), "{}", found[0].0);
    let _ = app.update(found[0].2.clone());
    assert!(app.set.tracks[0].sends.iter().any(|s| s.to == shared));
    assert!(app.status.starts_with(&format!("Pad goes through {name} too now")), "{}", app.status);
    assert!(!prismo_daw::ui::palette::matches(&app, &asked)[0].0.starts_with("Send Pad"), "it's done");
    shot(&app, "shared-effect");
}

/// What's been done says what to, so that one step can be told from another.
#[test]
fn history_says_what_to() {
    use prismo_daw::model::Instrument;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("beat".into()));
    let (drums, bass) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let _ = app.update(Message::ReadyMade(bass));
    let line = app.set.track(bass).unwrap().clips[0].name.clone();
    let _ = app.update(Message::Louder(drums, -3.0));
    let _ = app.update(Message::AddDevice(bass, "delay".into()));
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::sampler("Harp")));
    let _ = app.update(Message::Nudge(-1.0));
    let _ = app.update(Message::SetTab(Tab::History));
    shot(&app, "history-to");
    drive(&mut app, |ui| {
        for what in ["Drums", "Bass", "Harp", &format!("{line} on Bass")] {
            assert!(ui.find(what).is_ok(), "{what}");
        }
    });
    let mut said = vec![];
    for _ in 0..5 {
        let _ = app.update(Message::Undo);
        said.push(app.status.split(". Redo").next().unwrap().to_string());
    }
    let line = format!("Undone: add a ready-made part ({line} on Bass)");
    let want = [
        "Undone: change the speed",
        "Undone: add a track (Harp)",
        "Undone: add an effect (Bass)",
        "Undone: change the volume (Drums)",
        &line,
    ];
    assert_eq!(said, want);
    let _ = app.update(Message::Redo);
    assert_eq!(app.status, line.replace("Undone", "Done again"));
}

/// The start page: its words can be made bigger there, and Find opens over it, to be seen.
#[test]
fn finding_from_the_start_page() {
    let mut app = App::new(Set::demo(), None, false);
    app.home = true;
    for (press, big) in [("Bigger words", 1.2), ("Bigger still", 1.45), ("Normal size words", 1.0)] {
        drive(&mut app, |ui| {
            ui.click(press).unwrap();
        });
        assert_eq!((app.big, app.home), (big, true));
    }
    key(&mut app, "Cmd+K");
    let _ = app.update(Message::PaletteQuery("bigger words".into()));
    shot(&app, "home-find");
    drive(&mut app, |ui| {
        ui.click("Bigger words and buttons").unwrap();
    });
    assert!(app.home && app.big == 1.2 && app.palette.is_none());
    let _ = app.update(Message::Size(1.0));
    // anything else is for a new song, and goes to it
    key(&mut app, "Cmd+K");
    let _ = app.update(Message::PaletteQuery("add a drum track".into()));
    let _ = app.update(Message::PaletteRun(0));
    assert!(!app.home && app.set.tracks.len() == 1, "{:?}", app.set.tracks.len());
    // but with one under way, for that
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Mute(app.set.tracks[0].id));
    app.home = true;
    key(&mut app, "Cmd+K");
    let _ = app.update(Message::PaletteQuery("add a drum track".into()));
    let _ = app.update(Message::PaletteRun(0));
    assert_eq!(app.set.tracks.len(), 5);
}

/// In a short window the Stage has room to play in: the panel's put away there, and is back after.
#[test]
fn room_on_the_stage() {
    for (high, stays) in [(620.0, false), (940.0, true)] {
        let mut app = App::new(Set::demo(), None, false);
        app.size = (1100.0, high);
        app.panel = true;
        let _ = app.update(Message::SetView(View::Stage));
        assert_eq!(app.panel, stays, "{high}");
        if !stays {
            shot(&app, "stage-short");
        }
        // it can be had all the same
        let _ = app.update(Message::SetTab(Tab::Devices));
        assert!(app.panel);
        let _ = app.update(Message::TogglePanel);
        for next in [View::Studio, View::Stage, View::Arrange] {
            let _ = app.update(Message::SetView(next));
        }
        assert_eq!(app.panel, !stays, "as it was before");
    }
}

/// Delete, with a track just clicked: an empty one goes; one with music on it doesn't, and it says what to do.
#[test]
fn delete_for_a_track() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, prismo_daw::model::Instrument::sampler("Grand piano")));
    let (full, bare) = (app.set.tracks[0].id, app.track.unwrap());
    let has = |app: &App, id| app.set.track(id).is_some();
    let _ = app.update(Message::SelectTrack(full));
    key(&mut app, "Delete");
    assert!(has(&app, full) && app.status.contains("has music on it"), "{}", app.status);
    let _ = app.update(Message::SelectTrack(bare));
    key(&mut app, "Delete");
    assert!(!has(&app, bare) && app.status.starts_with("Deleted Grand piano"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert!(has(&app, bare));
    // the last clip on a track, and pressed once too often: the track stays
    let _ = app.update(Message::AddMarker(0.0));
    let made = app.set.tracks.iter().find(|t| t.id == full).unwrap().clips.iter().map(|c| c.id).collect::<Vec<_>>();
    let _ = app.update(Message::SelectTrack(full));
    let _ = app.update(Message::SelectClips(made));
    key(&mut app, "Delete");
    assert!(app.set.track(full).unwrap().clips.is_empty());
    key(&mut app, "Delete");
    assert!(has(&app, full) && app.status.starts_with("Nothing's chosen"), "{}", app.status);
}

#[test]
fn a_crossfader_when_its_wanted() {
    use prismo_daw::ui::View;
    let mut app = App::new(Set::demo(), None, false);
    let (a, b) = (app.set.tracks[0].id, app.set.tracks[1].id);
    // in the menu where there's a crossfader to be seen, and not where there's none
    for (view, there) in [(View::Arrange, false), (View::Clips, true), (View::Mixer, true)] {
        let _ = app.update(Message::SetView(view));
        let _ = app.update(Message::TrackMenu(a));
        assert_eq!(Simulator::with_size(settings(), SIZE, app.view()).find("Crossfader").is_ok(), there);
    }
    let _ = app.update(Message::CloseMenu);
    let _ = app.update(Message::Side(a, -1));
    let _ = app.update(Message::Side(b, 1));
    let _ = app.update(Message::Crossfade(-1.0));
    let _ = app.update(Message::Released);
    let _ = app.update(Message::SetView(View::Mixer));
    shot(&app, "cross-mixer");
    let _ = app.update(Message::SetView(View::Clips));
    shot(&app, "cross-clips");
    let _ = app.update(Message::TrackMenu(a));
    shot(&app, "cross-menu");
    assert_eq!(Set::from_json(&app.set.to_json()).unwrap(), app.set);
    // off it again, nothing's left turned down
    let _ = app.update(Message::Side(a, 0));
    let _ = app.update(Message::Side(b, 0));
    assert_eq!(app.set.crossfade, 0.0);
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn sounds_that_moved() {
    use prismo_daw::model::{AudioPart, Sound};
    let dir = std::env::temp_dir().join(format!("prismo-moved-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("packs/909")).unwrap();
    let file = dir.join("packs/909/kick.wav");
    prismo_daw::pool::write_wav(&file, &vec![0.5; 2 * 4800], 48000).unwrap();
    let mut set = Set::demo();
    let t = set.add_track_of("Kick", prismo_daw::model::Kind::Audio, Instrument::kit());
    let c = set.add_clip(t, 0.0, 4.0).unwrap();
    let id = set.new_id();
    set.sounds.push(Sound { id, name: "kick".into(), path: "/old/disk/909/kick.wav".into() });
    set.clip_mut(c).unwrap().audio = Some(AudioPart { sound: id, ..Default::default() });
    let mut app = App::new(set, None, false);
    let _ = app.update(Message::SoundsLoaded(vec![(id, Err("gone".into()))]));
    assert_eq!(app.lost, ["/old/disk/909/kick.wav"]);
    shot(&app, "lost");
    // it can be put off; and found
    drive(&mut app, |ui| {
        ui.click("Not now").unwrap();
    });
    let nowhere = |app: &mut App| {
        let mut gone = false;
        drive(app, |ui| gone = ui.find("kick.wav is missing").is_err());
        gone
    };
    assert!(nowhere(&mut app));
    let found = prismo_daw::lost::look(&dir, &app.lost).into_iter().collect();
    let _ = app.update(Message::LostFound(found, true));
    assert_eq!(app.set.sound(id).unwrap().path, file.to_string_lossy());
    assert!(app.status.contains("Found 1 sound"), "{}", app.status);
    let a = prismo_daw::pool::load(&file, 48000.0).unwrap();
    let _ = app.update(Message::SoundsLoaded(vec![(id, Ok(std::sync::Arc::new(a)))]));
    assert!(app.lost.is_empty() && nowhere(&mut app));
    let _ = std::fs::remove_dir_all(&dir);
    // a new song has nothing to do with it
    let _ = app.update(Message::SoundsLoaded(vec![]));
    app.pool.sounds.clear();
    let _ = app.update(Message::SoundsLoaded(vec![]));
    assert!(!nowhere(&mut app));
    app.set = Set::default();
    assert!(nowhere(&mut app));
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
    // a folder dropped on the window, or picked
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
    // stars, on things of any sort, and words for them
    let kick = Hear::File(dir.join("0/Kick 006.wav")).key();
    let _ = app.update(Message::Star(kick.clone()));
    let _ = app.update(Message::Star(Hear::Pattern(0).key()));
    let _ = app.update(Message::BrowseShelf("Starred".into()));
    let _ = app.update(Message::StarTags(kick.clone(), "Dusty, drop".into()));
    assert_eq!(app.can_hear().len(), 2);
    shot(&app, "shelf-starred");
    let _ = app.update(Message::StarTag(Some("dusty".into())));
    assert_eq!(app.can_hear().len(), 1);
    // the words find it anywhere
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
fn a_live_set_says_what_it_left_behind() {
    // (ALS=a real one, to see how it looks)
    let real = std::env::var_os("ALS").map(std::path::PathBuf::from);
    let made = std::env::temp_dir().join(format!("prismo-ui-{}.als", std::process::id()));
    std::fs::write(
        &made,
        "<Ableton><LiveSet><Tracks><MidiTrack Id=\"1\"><Name><UserName Value=\"Low end\"/></Name><DeviceChain><DeviceChain><Devices><Operator/></Devices></DeviceChain></DeviceChain></MidiTrack></Tracks></LiveSet></Ableton>",
    )
    .unwrap();
    let read = prismo_daw::als::open(real.as_ref().unwrap_or(&made));
    let _ = std::fs::remove_file(&made);
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ImportedProject(Some(read)));
    shot(&app, "live-opened");
    if real.is_some() {
        return;
    }
    assert_eq!(app.set.tracks[0].name, "Low end");
    drive(&mut app, |ui| {
        assert!(ui.find("Couldn't bring over: Operator on Low end").is_ok());
        ui.click("Got it").unwrap();
    });
    drive(&mut app, |ui| assert!(ui.find("Couldn't bring over: Operator on Low end").is_err()));
    // and undo has the last song back
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks.len(), Set::demo().tracks.len());
}

#[test]
fn projects_and_scripts_have_files_of_their_own() {
    let dir = std::env::temp_dir().join(format!("prismo-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new(Set::demo(), None, false);
    // a name without its ending is given one; an old project keeps its own
    let _ = app.update(Message::Saved(Some(dir.join("Tune no. 2"))));
    let made = dir.join("Tune no. 2.prismo");
    assert_eq!(app.path.as_ref(), Some(&made));
    let _ = app.update(Message::Saved(Some(dir.join("old.json"))));
    let _ = app.update(Message::Saved(Some(dir.join("old.json"))));
    let mut names: Vec<_> =
        std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["Tune no. 2.prismo", "Tune no. 2.prismo.versions", "old.json", "old.json.versions"]);
    // both open, however they come
    for p in [made, dir.join("old.json")] {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::FileDropped(p.clone()));
        assert_eq!((app.set.tracks.len(), app.path), (Set::demo().tracks.len(), Some(p)));
    }
    // a script goes to the Wish tab, and isn't run till it's asked to be
    let wish = dir.join("Beat.wish");
    std::fs::write(&wish, "tempo(99)\n").unwrap();
    go_on(&mut app, Message::OpenPath(wish.clone()));
    assert_eq!((app.set.script.as_str(), app.set.tempo, app.tab), ("tempo(99)\n", 112.0, Tab::Script));
    shot(&app, "wish-opened");
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.script, Set::demo().script);
    // and from the start screen it has a project to itself
    app.home = true;
    go_on(&mut app, Message::OpenPath(wish));
    assert_eq!((app.set.name.as_str(), app.set.tracks.len(), app.path.clone()), ("Beat", 0, None));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_opened_song_is_in_sight() {
    let mut app = App::new(Set::default(), None, false);
    // one that starts far along the timeline
    let mut far = Set::demo();
    far.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| c.start += 185.0);
    go_on(&mut app, Message::ImportedProject(Some(Ok((far, vec![])))));
    assert_eq!((app.playhead, app.scroll), (184.0, 180.0));
    assert_eq!(app.track, Some(app.set.tracks[0].id));
    shot(&app, "far-opened");
    // one that's only in the grid
    let mut grid = Set::demo();
    let scene = grid.add_scene();
    let t = grid.tracks[0].id;
    let clip = grid.tracks[0].clips[0].clone();
    grid.tracks.iter_mut().for_each(|t| t.clips.clear());
    grid.put_in_slot(t, scene, clip);
    go_on(&mut app, Message::ImportedProject(Some(Ok((grid, vec![])))));
    assert!(app.view == View::Clips);
    // an ordinary one, from its start
    go_on(&mut app, Message::ImportedProject(Some(Ok((Set::demo(), vec![])))));
    assert_eq!((app.view == View::Arrange, app.playhead, app.scroll), (true, 0.0, 0.0));
    // and one that's a script says so, and runs with one click
    app.home = true;
    let dir = std::env::temp_dir().join(format!("prismo-script-{}.wish", std::process::id()));
    std::fs::write(&dir, "host.add(\"Drums\", \"Kit\")\n").unwrap();
    go_on(&mut app, Message::OpenPath(dir.clone()));
    let _ = std::fs::remove_file(&dir);
    shot(&app, "script-opened");
    drive(&mut app, |ui| {
        ui.click("Run it").unwrap();
    });
    assert_eq!(app.set.tracks.len(), 1);
}

#[test]
fn prismo_makes_sounds_of_its_own() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::BrowseShelf("Samples".into()));
    app.library = None;
    app.library_wants = 644;
    shot(&app, "library-offer");
    drive(&mut app, |ui| assert!(ui.find("Make 644 sounds").is_ok()));
    // while they're made: how far it's got, and a way to stop
    let going = std::sync::Arc::new(prismo_daw::library::Going::default());
    going.of.store(644, std::sync::atomic::Ordering::Relaxed);
    going.done.store(200, std::sync::atomic::Ordering::Relaxed);
    app.library = Some(going.clone());
    let list = std::env::var("LIBRARY").map(|d| prismo_daw::shelf::find(&[(d.into(), 9)])).unwrap_or_default();
    let _ = app.update(Message::BrowseFound(list));
    shot(&app, "library-making");
    drive(&mut app, |ui| {
        assert!(ui.find("Making sounds: 200 of 644").is_ok());
        ui.click("Stop").unwrap();
    });
    assert!(going.stop.load(std::sync::atomic::Ordering::Relaxed));
    let _ = app.update(Message::LibraryMade(Err("no room left".into())));
    assert!(app.library.is_none() && app.status.contains("no room left"));
}

#[test]
fn going_round_shows_where() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Devices));
    app.round.on = true;
    let at = prismo_daw::ui::say::Node {
        key: 5,
        role: prismo_daw::ui::say::Role::Slider,
        name: "Volume".into(),
        about: String::new(),
        value: "-7.0 decibels".into(),
        on: None,
        off: false,
        range: Some((-60.0, 6.0, -7.0)),
        bounds: iced::Rectangle::new(Point::new(10.0, 226.0), iced::Size::new(160.0, 18.0)),
        scrolls: vec![],
        group: None,
        typing: false,
    };
    let _ = app.update(Message::Seen(vec![at]));
    app.round.at = Some(5);
    shot(&app, "round");
}

#[test]
fn a_recording_comes_apart() {
    let dir = std::env::temp_dir().join(format!("prismo-parts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new(Set::default(), Some(dir.join("song.prismo")), false);
    let mut x = prismo_daw::audio::bounce(&Set::demo(), &Default::default(), 48000.0, 0.0);
    // (louder than a file holds, it'd be cut there)
    x.iter_mut().for_each(|v| *v *= 0.5);
    let path = dir.join("song.wav");
    prismo_daw::pool::write_wav(&path, &x, 48000).unwrap();
    let a = prismo_daw::pool::load(&path, 48000.0).map(std::sync::Arc::new);
    let _ = app.update(Message::AudioLoaded(vec![(path, a)]));
    let (track, clip) = (app.set.tracks[0].id, app.set.tracks[0].clips[0].id);
    app.set.track_mut(track).unwrap().volume = -3.0;
    // (as it was recorded: stretched, each part is stretched its own way)
    app.set.clip_mut(clip).unwrap().audio.as_mut().unwrap().warp = None;
    let was = app.set.clone();
    app.apart = Some(std::sync::Arc::new(400.into()));
    shot(&app, "parts-being-made");
    drive(&mut app, |ui| assert!(ui.find("Taking it apart: 40%").is_ok()));
    // as it's done when it's been asked for
    let parts = prismo_daw::parts::split(&x, 48000.0, |_| true).unwrap();
    let files = parts.into_iter().zip(prismo_daw::parts::NAMES).map(|(x, n)| {
        let p = dir.join(format!("{n}.wav"));
        prismo_daw::pool::write_wav24(&p, &x, 48000).unwrap();
        (p, std::sync::Arc::new(prismo_daw::pool::Audio::new(x)))
    });
    let _ = app.update(Message::PartsMade(clip, Ok(files.collect())));
    let names: Vec<_> = app.set.tracks.iter().map(|t| t.name.clone()).collect();
    assert_eq!(names[1..], ["song parts", "Drums", "Bass", "Voice", "Rest"]);
    let c = &app.set.tracks[2].clips[0];
    let whole = app.set.clip(clip).unwrap().1;
    assert_eq!((c.start, c.length, whole.mute, c.mute), (whole.start, whole.length, true, false));
    assert_eq!(app.set.tracks[2].output, Some(app.set.tracks[1].id));
    // the four together are what was there
    let play = |s: &Set| prismo_daw::audio::bounce(s, &app.pool, 48000.0, 0.0);
    let (a, b) = (play(&was), play(&app.set));
    let off = a.iter().zip(&b).fold(0f32, |m, (a, b)| m.max((a - b).abs()));
    let at = a.iter().zip(&b).position(|(a, b)| (a - b).abs() == off).unwrap();
    let many = a.iter().zip(&b).filter(|(a, b)| (**a - **b).abs() > 2e-3).count();
    assert!(off < 2e-3, "{off} at {} of {}, {many} of them, {} {}", at / 2, a.len() / 2, a[at], b[at]);
    shot(&app, "parts-made");
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_film_beside_the_timeline() {
    if !prismo_daw::film::has_ffmpeg() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("prismo-screen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("Scene.mp4");
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "gradients=s=1280x720:d=6:speed=0.05:c0=0x201040:c1=0x20c0d0"])
        .args(["-f", "lavfi", "-i", "sine=330:duration=6", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .arg(&p)
        .status();
    assert!(ok.unwrap().success());
    let mut app = App::new(Set::demo(), Some(dir.join("song.prismo")), false);
    app.playhead = 4.0;
    let _ = app.update(Message::FileDropped(p.clone()));
    let f = app.set.film.clone().unwrap();
    assert_eq!((f.path.as_str(), f.start), ("Scene.mp4", 4.0));
    // (as it's done on a thread of its own)
    let film = prismo_daw::film::Film::open(&p).unwrap();
    let _ = app.update(Message::FilmOpened(p.clone(), Ok(prismo_daw::ui::screen::Opened::new(film))));
    app.playhead = 8.0;
    let from = std::time::Instant::now();
    while !app.screen.has_picture() {
        let _ = app.update(Message::FilmLook);
        assert!(from.elapsed().as_secs() < 5);
    }
    shot(&app, "film");
    // two seconds and a bit in, at 112 beats a minute
    drive(&mut app, |ui| {
        assert!(ui.find("00:00:02:03").is_ok());
        ui.click("Start it at the playhead").unwrap();
    });
    assert_eq!(app.set.film.as_ref().unwrap().start, 8.0);
    // its own sound, where it begins and at its own pace
    let a = prismo_daw::pool::load(&p, 48000.0).map(std::sync::Arc::new);
    let _ = app.update(Message::FilmSound(8.0, p.clone(), a));
    let c = app.set.tracks.iter().flat_map(|t| &t.clips).find(|c| c.audio.is_some()).unwrap();
    assert_eq!((c.start, c.audio.as_ref().unwrap().warp), (8.0, None));
    // it's in the file, and not in one that has none
    let again = Set::from_json(&app.set.to_json()).unwrap();
    assert_eq!(again.film, app.set.film);
    assert!(!Set::demo().to_json().contains("\"film\""));
    drive(&mut app, |ui| {
        ui.click("Take it away").unwrap();
    });
    assert!(app.set.film.is_none());
    let _ = app.update(Message::Undo);
    assert!(app.set.film.is_some());
    // one that's gone says so
    app.set.film.as_mut().unwrap().path = "Gone.mp4".into();
    let _ = app.update(Message::FilmLook);
    let _ = app.update(Message::FilmOpened(dir.join("Gone.mp4"), Err("no".into())));
    drive(&mut app, |ui| assert!(ui.find("Choose a film…").is_ok()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_modular_is_played_by_voltage() {
    let mut app = App::new(Set::demo(), None, false);
    let port = prismo_daw::volts::PORTS[0];
    app.wires.gear = vec![port.into()];
    let _ = app.update(Message::AddTrack(Kind::Instrument, prismo_daw::model::Instrument::gear(port)));
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "modular");
    drive(&mut app, |ui| {
        assert!(ui.find("Channel").is_err(), "it has no channels");
        assert!(ui.find("It has no controls to show here. Its window has them all").is_err());
        assert!(ui.find("Main controls").is_err(), "nor kinds of control to pick from");
        assert!(ui.find("Heard from").is_ok());
    });
    // it goes with the song, and it's written out without it
    let again = Set::from_json(&app.set.to_json()).unwrap();
    assert_eq!(again.tracks.last().unwrap().instrument, app.set.tracks.last().unwrap().instrument);
    assert_eq!(prismo_daw::volts::ports(2).count(), 0);
    assert_eq!(prismo_daw::volts::ports(6).last(), Some(prismo_daw::volts::PORTS[1]));
}

#[test]
fn others_sounds_are_recorded() {
    use prismo_daw::model::{From, Instrument};
    use prismo_daw::ui::{Shares, With};
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.add_track_of("Guest", Kind::Audio, Instrument::kit());
    let _ = app.update(Message::SetTab(Tab::Setup));
    let _ = app.update(Message::KeepTime(With::Link));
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
    // it's still what it was among the choices, and in the file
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

#[test]
fn real_instruments_are_among_the_sounds() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SetInstrument(t, "Real · Grand piano".into()));
    assert_eq!(app.set.track(t).unwrap().instrument, prismo_daw::model::Instrument::sampler("Grand piano"));
    let _ = app.update(Message::SelectTrack(t));
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "real-piano");
    app.panel = true;
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::BrowseShelf("Instruments".into()));
    let _ = app.update(Message::BrowseGroup("Real".into()));
    shot(&app, "real-browse");
    shot(&App::new(Set::default(), None, false), "start-with");
}

#[test]
fn a_piano_from_nothing() {
    let mut app = App::new(Set::default(), None, false);
    drive(&mut app, |ui| {
        ui.click("Or sax, harp, organ").unwrap();
    });
    assert_eq!(app.set.tracks[0].name, "Grand piano");
    shot(&app, "path-one");
    // the Clip page has ways on, and a ready-made part is one press from being heard
    let _ = app.update(Message::SetTab(Tab::Editor));
    shot(&app, "path-two");
    drive(&mut app, |ui| {
        assert!(ui.find("Play it yourself").is_ok() && ui.find("+ Add a clip").is_ok());
        ui.click("Start with chords").unwrap();
    });
    let c = &app.set.tracks[0].clips[0];
    assert!(!c.notes.is_empty() && app.set.tracks.len() == 1);
    assert!(app.status.contains("Press Play"));
    shot(&app, "path-three");
    // each kind of track gets its own kind of part
    use prismo_daw::model::Instrument;
    for (inst, part) in [(Instrument::kit(), 36), (Instrument::prism(Some("Reese")), 0)] {
        let _ = app.update(Message::AddTrack(Kind::Instrument, inst));
        let id = app.track.unwrap();
        let _ = app.update(Message::ReadyMade(id));
        let notes = &app.set.track(id).unwrap().clips[0].notes;
        assert!(notes.iter().any(|n| part == 0 && n.key < 55 || n.key == part));
    }
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn a_voice_from_nothing() {
    let mut app = App::new(Set::default(), None, false);
    drive(&mut app, |ui| {
        ui.click("A voice or an instrument").unwrap();
    });
    shot(&app, "voice-one");
    let _ = app.update(Message::SetTab(Tab::Editor));
    shot(&app, "voice-two");
    drive(&mut app, |ui| {
        assert!(ui.find("Record now").is_ok() && ui.find("Bring in a recording you have").is_ok());
    });
    let _ = app.update(Message::ExportOpen);
    shot(&app, "voice-three");
    let silent = "There's nothing on the timeline yet, so the file would be silent.";
    drive(&mut app, |ui| assert!(ui.find(silent).is_ok()));
    let mut full = App::new(Set::demo(), None, false);
    let _ = full.update(Message::ExportOpen);
    drive(&mut full, |ui| assert!(ui.find(silent).is_err()));
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn no_page_is_a_dead_end() {
    use prismo_daw::ui::View;
    for (v, n) in [(View::Clips, "clips"), (View::Mixer, "mixer"), (View::Stage, "stage")] {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::SetView(v));
        shot(&app, &format!("empty-{n}"));
        drive(&mut app, |ui| {
            ui.click("Or sax, harp, organ").unwrap();
        });
        // what was asked for is there, on the page it was asked for on
        assert_eq!((app.set.tracks.len(), app.view), (1, v), "{n}");
        drive(&mut app, |ui| assert!(ui.find("What would you like to start with?").is_err()));
        shot(&app, &format!("begun-{n}"));
    }
    // on the page of squares, what's added goes into one, and its page knows it's there
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::AddTrack(Kind::Instrument, prismo_daw::model::Instrument::sampler("Harp")));
    let _ = app.update(Message::SetTab(Tab::Editor));
    drive(&mut app, |ui| {
        ui.click("Start with chords").unwrap();
    });
    let t = &app.set.tracks[0];
    assert_eq!((t.slots.len(), t.clips.len()), (1, 0));
    assert!(!t.slots[0].clip.notes.is_empty());
    shot(&app, "squares-filled");
    // the code there is to try is heard, in a song with nothing in it
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::SetTab(Tab::Script));
    let _ = app.update(Message::ScriptRun);
    let names = |a: &App| a.set.tracks.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&app), ["Drums", "Bass"]);
    let _ = app.update(Message::ScriptRun);
    assert_eq!(app.set.tracks.len(), 2, "once");
    let _ = app.update(Message::Undo);
    assert!(app.set.tracks.is_empty());
}

#[test]
fn mistakes_are_taken_back() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Undo);
    assert_eq!(app.status, "Nothing to undo");
    // nothing chosen: it says what to do
    app.selected.clear();
    let _ = app.update(Message::DeleteSelected);
    assert!(app.status.contains("Click a clip first"), "{}", app.status);
    let was = app.set.clone();
    let id = app.set.tracks[1].id;
    let _ = app.update(Message::RemoveTrack(id));
    assert!(app.status.starts_with("Deleted Bass. Undo"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
    // it no longer offers to bring back what's back
    assert!(app.status.starts_with("Undone: delete a track (") && !app.status.contains("brings"), "{}", app.status);
    let _ = app.update(Message::Redo);
    assert!(app.status.starts_with("Done again: ") && app.set.track(id).is_none());
    let _ = app.update(Message::Undo);
    // several at once, and back
    app.selected = app.set.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).take(2).collect();
    let _ = app.update(Message::DeleteSelected);
    assert!(app.status.contains("2 clips") && app.status.contains("brings them back"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
}

#[test]
fn takes_are_chosen_between() {
    use prismo_daw::model::{Instrument, Take};
    let mut app = App::new(Set { loop_end: 8.0, ..Set::default() }, None, false);
    let t = app.set.add_track("Piano", Instrument::sampler("Grand piano"));
    let c = app.set.add_clip(t, 0.0, 8.0).unwrap();
    let n =
        |key: u8, start: f64| prismo_daw::model::Note { key, start, length: 1.0, velocity: 0.8, ..Default::default() };
    let take = |k: u8| Take {
        name: format!("Take {k}"),
        notes: (0..8).map(|i| n(55 + k + i, i as f64)).collect(),
        audio: None,
    };
    let clip = app.set.clip_mut(c).unwrap();
    clip.takes = (1..=3).map(take).collect();
    clip.notes = clip.takes[2].notes.clone();
    app.track = Some(t);
    let _ = app.update(Message::OpenClip(c));
    shot(&app, "takes-three");
    drive(&mut app, |ui| {
        // with the loop round all of it, there's only one choice to make
        assert!(ui.find("Which take plays").is_ok());
        ui.click("Take 1").unwrap();
    });
    assert_eq!(app.set.clip(c).unwrap().1.notes, app.set.clip(c).unwrap().1.takes[0].notes);
    // over one bar of it, that bar can come from another
    (app.set.loop_start, app.set.loop_end) = (4.0, 8.0);
    shot(&app, "takes-part");
    drive(&mut app, |ui| assert!(ui.find("Only in bar 2, use").is_ok()));
    let _ = app.update(Message::CompTake(1));
    assert_eq!(app.status, "Take 2 plays in bar 2");
    let keys: Vec<u8> = app.set.tracks[0].clips.iter().flat_map(|c| c.notes.iter().map(|n| n.key)).collect();
    assert_eq!(keys, [56, 57, 58, 59, 61, 62, 63, 64]);
}

#[test]
fn mixing_a_song() {
    use prismo_daw::ui::View;
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SetView(View::Mixer));
    let _ = app.update(Message::SelectTrack(t));
    let _ = app.update(Message::AddDevice(t, "delay".into()));
    let _ = app.update(Message::AddDevice(t, "eq".into()));
    for x in &mut app.set.tracks {
        x.volume = -6.0;
    }
    shot(&app, "mixing-one");
    // nowhere else to go: it isn't asked
    drive(&mut app, |ui| {
        assert!(ui.find("Goes to").is_err());
        ui.click("x").unwrap();
    });
    assert_eq!(app.set.tracks[0].devices.len(), 1);
    assert!(app.status.contains("Undo brings it back"), "{}", app.status);
    let _ = app.update(Message::AddTrack(Kind::Group, prismo_daw::model::Instrument::kit()));
    drive(&mut app, |ui| assert!(ui.find("Goes to").is_ok()));
    for _ in 0..12 {
        let _ = app.update(Message::AddDevice(t, "delay".into()));
    }
    shot(&app, "mixing-many");
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn closing_never_loses_work_unasked() {
    use prismo_daw::ui::Close;
    let dir = std::env::temp_dir().join(format!("prismo-closing-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("Song.prismo");
    let mut app = App::new(Set::demo(), None, false);
    app.set.name = "Song".into();
    let _ = app.update(Message::Saved(Some(path.clone())));
    // nothing to lose: nothing to ask
    let _ = app.update(Message::Close(Close::Ask));
    assert!(app.closing.is_none());
    let _ = app.update(Message::RemoveTrack(app.set.tracks[0].id));
    let _ = app.update(Message::Close(Close::Ask));
    shot(&app, "closing");
    drive(&mut app, |ui| {
        assert!(ui.find("Save Song before closing?").is_ok());
        ui.click("Cancel").unwrap();
    });
    assert!(app.closing.is_none());
    // Escape is Cancel, and nothing else typed gets through to the song behind
    let _ = app.update(Message::Close(Close::Ask));
    let _ = app.update(Message::KeyAsked("Cmd+Z".into()));
    assert_eq!((app.closing, app.set.tracks.len()), (Some(false), 3));
    let _ = app.update(Message::KeyAsked("Escape".into()));
    assert!(app.closing.is_none());
    let on_disk = || Set::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap().tracks.len();
    assert_eq!(on_disk(), 4);
    // the computer stops here, a backup later than the file: opened again, it's offered
    std::thread::sleep(std::time::Duration::from_millis(30));
    let _ = app.update(Message::Autosave);
    let mut next = App::new(Set::default(), None, false);
    let _ = next.update(Message::OpenPath(path.clone()));
    assert_eq!(next.set.tracks.len(), 4);
    shot(&next, "later-version");
    drive(&mut next, |ui| {
        ui.click("Open the later one").unwrap();
    });
    assert_eq!((next.set.tracks.len(), next.newer.is_none()), (3, true));
    // saved and closed: it's in the file, and there's no backup left to be asked about
    let _ = next.update(Message::Close(Close::Ask));
    drive(&mut next, |ui| {
        ui.click("Save and close").unwrap();
    });
    assert_eq!(on_disk(), 3);
    let mut last = App::new(Set::default(), None, false);
    let _ = last.update(Message::OpenPath(path.clone()));
    assert!(last.newer.is_none());
    // somewhere it can't be saved: it stays open, and says why
    let _ = last.update(Message::RemoveTrack(last.set.tracks[0].id));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = last.update(Message::Close(Close::Ask));
    let _ = last.update(Message::Close(Close::Save));
    assert!(last.closing.is_none() && last.status.starts_with("Couldn't save"), "{}", last.status);
    #[cfg(debug_assertions)]
    assert!(prismo_daw::ui::tips::missing().is_empty(), "{:?}", prismo_daw::ui::tips::missing());
}

#[test]
fn effects_explain_themselves() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    for k in ["distortion", "filter"] {
        let _ = app.update(Message::AddDevice(t, k.into()));
    }
    let _ = app.update(Message::SelectTrack(t));
    let _ = app.update(Message::SetTab(Tab::Devices));
    shot(&app, "words-effects");
}

#[test]
fn everything_fits_a_small_window() {
    use prismo_daw::ui::View;
    let small = Size::new(1100.0, 700.0);
    let look = |app: &App, name: &str| {
        let mut ui = Simulator::with_size(settings(), small, app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/little-{name}.png"));
        let _ = std::fs::remove_file(f.with_file_name(format!("little-{name}-tiny-skia.png")));
        assert!(snap.matches_image(f).unwrap());
    };
    let fresh = || {
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::Resized(small));
        let t = app.set.tracks[0].id;
        let _ = app.update(Message::SelectTrack(t));
        app
    };
    let mut app = fresh();
    look(&app, "arrange");
    let c = app.set.tracks[0].clips[0].id;
    let _ = app.update(Message::OpenClip(c));
    look(&app, "notes");
    let _ = app.update(Message::SetTab(Tab::Setup));
    look(&app, "setup");
    let _ = app.update(Message::SetTab(Tab::Song));
    look(&app, "song");
    let mut app = fresh();
    let _ = app.update(Message::SetView(View::Mixer));
    look(&app, "mixer");
    let t = app.set.tracks[0].id;
    for k in ["distortion", "eq4"] {
        let _ = app.update(Message::AddDevice(t, k.into()));
    }
    look(&app, "mixer-effects");
    // each effect's card can be drawn there, whatever it has on it
    for d in prismo_daw::devices::all() {
        let mut app = fresh();
        let _ = app.update(Message::SetView(View::Mixer));
        let _ = app.update(Message::AddDevice(t, d.kind.into()));
        let mut ui = Simulator::with_size(settings(), small, app.view());
        assert!(ui.find("Remove").is_ok(), "{}", d.name);
    }
    let mut app = fresh();
    let _ = app.update(Message::SetView(View::Clips));
    look(&app, "clips");
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Resized(small));
    look(&app, "begin");
    app.home = true;
    look(&app, "home");
}

#[test]
fn the_first_steps_with_a_ready_made_line() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ShowHome);
    drive(&mut app, |ui| {
        ui.click("Make your first beat").unwrap();
    });
    let _ = drive(&mut app, |ui| {
        ui.click("Show me").unwrap();
    });
    app.playing = true;
    let _ = app.update(Message::Noop);
    shot(&app, "steps-line-before");
    let bass = app.set.tracks.iter().find(|t| t.name == "Bass").unwrap().id;
    let _ = app.update(Message::ReadyMade(bass));
    shot(&app, "steps-line-after");
    let s = app.steps.as_ref().unwrap();
    assert_eq!((s.now(), app.set.length(), app.set.loop_end), (Some(3), 4.0, 4.0));
    assert!(!s.done[5], "it isn't any longer yet");
    assert!(!app.status.contains("Press Play"), "it's playing");
    let line = &app.set.tracks.iter().find(|t| t.name == "Bass").unwrap().clips[0];
    assert!(line.notes.len() >= 2 && line.notes.iter().all(|n| n.start + n.length <= 4.0 + 1e-6));
}

/// What somebody new would type, and a word that has to be in the first few things found.
#[test]
fn find_knows_everyday_words() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(t));
    let mut lost = vec![];
    for (asked, want) in [
        ("mp3", "xport"),
        ("share", "xport"),
        ("echo", "Delay"),
        ("slow down", "Slower"),
        ("faster", "Faster"),
        ("speed", "empo"),
        ("click", "etronome"),
        ("record", "ecord"),
        ("microphone", "udio track"),
        ("sing", "udio track"),
        ("piano", "piano"),
        ("drums", "drum"),
        ("delete track", "Delete the track"),
        ("remove", "Delete"),
        ("louder", "turn Pad up"),
        ("quieter", "turn Pad down"),
        ("volume", "turn Pad"),
        ("repeat", "oop"),
        ("copy", "Copy"),
        ("undo", "Undo"),
        ("oops", "Undo"),
        ("help", "Help"),
        ("tutorial", "First steps"),
        ("dark mode", "Dark"),
        ("light mode", "Light"),
        ("headphones", "Setup"),
        ("no sound", "Setup"),
        ("speakers", "Setup"),
        ("settings", "Setup"),
        ("save", "Save"),
        ("open", "Open"),
        ("ableton", "Live"),
        ("midi keyboard", "eyboard"),
        ("cut", "Split"),
        ("room", "Reverb"),
        ("reverb", "Reverb"),
        ("mute", "Mute Pad"),
        ("start over", "New"),
        ("shortcuts", "Keyboard shortcuts"),
        ("video", "film"),
        ("autotune", "In tune"),
        ("vocals", "udio track"),
        ("zoom", "whole song"),
        ("how do i record my voice", "udio track"),
        ("equalizer", "EQ"),
        ("crackle", "Buffer"),
        ("solo", "Hear only"),
        ("stems", "separately"),
    ] {
        let found = prismo_daw::ui::palette::matches(&app, asked);
        let top: Vec<String> = found.iter().take(5).map(|f| f.0.clone()).collect();
        if !top.iter().any(|n| n.contains(want)) {
            lost.push(format!("{asked:?} wants {want:?}: {top:?}"));
        }
    }
    assert!(lost.is_empty(), "{} not found:\n{}", lost.len(), lost.join("\n"));
}

/// The commands Find gained do what they say.
#[test]
fn find_turns_things_up_and_faster() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(t));
    let (vol, tempo) = (app.set.tracks[0].volume, app.set.tempo);
    for asked in ["quieter", "faster", "mute pad"] {
        let m = prismo_daw::ui::palette::matches(&app, asked)[0].2.clone();
        let _ = app.update(m);
    }
    assert!((app.set.tracks[0].volume - (vol - 3.0)).abs() < 0.01);
    assert!((app.set.tempo - (tempo + 5.0)).abs() < 0.01);
    assert!(app.set.tracks[0].mute);
    let quiet = app.set.tracks[0].volume;
    let m = prismo_daw::ui::palette::matches(&app, "louder")[0].2.clone();
    let _ = app.update(m);
    assert!(app.set.tracks[0].volume > quiet);
    let m = prismo_daw::ui::palette::matches(&app, "slow down")[0].2.clone();
    let _ = app.update(m);
    assert!((app.set.tempo - tempo).abs() < 0.01);
}

/// Slips of the fingers are forgiven, and Find never comes up empty.
#[test]
fn find_forgives_and_never_gives_up() {
    use prismo_daw::ui::palette::{How, find};
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(t));
    for (asked, want) in [
        ("revreb", "Reverb"),
        ("expotr", "Export"),
        ("metranome", "Metronome"),
        ("compresser", "Compressor"),
        ("recrod", "Record"),
    ] {
        let (of, how) = find(&app, asked);
        assert!(how == How::Near && of.iter().any(|f| f.0.contains(want)), "{asked}: {of:?}");
    }
    // what's called that comes before what only mentions it
    for asked in ["compresser", "compressor"] {
        assert!(find(&app, asked).0[0].0.starts_with("Add Compressor"), "{asked}");
    }
    // most of what was asked
    let (of, how) = find(&app, "reverb zzzz");
    assert!(how == How::Near && of[0].0.contains("Reverb"), "{of:?}");
    // a right spelling isn't guessed at
    assert_eq!(find(&app, "reverb").1, How::Found);
    let (of, how) = find(&app, "qqqq");
    assert!(how == How::Lost && of[0].0.contains("in Browse") && of[1].0.starts_with("First steps"), "{of:?}");
    let _ = app.update(Message::OpenPalette);
    let _ = app.update(Message::PaletteQuery("compresser".into()));
    shot(&app, "find-near");
    let _ = app.update(Message::PaletteQuery("qqqq".into()));
    shot(&app, "find-lost");
}

/// What goes wrong with files is said in plain words, and a damaged song isn't lost.
#[test]
fn trouble_with_files_is_plain() {
    let d = std::env::temp_dir().join(format!("prismo-trouble-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let whole = Set::demo().to_json();
    for (name, holds) in [
        ("cut.prismo", &whole[..3000]),
        ("words.prismo", "hello"),
        ("empty.prismo", ""),
        ("other.prismo", "{\"tracks\": 4}"),
        ("newer.prismo", "{\"version\": 900}"),
    ] {
        std::fs::write(d.join(name), holds).unwrap();
    }
    std::fs::write(d.join("binary.prismo"), [0xffu8, 0xfe, 0x00, 0x90]).unwrap();
    std::fs::write(d.join("words.wav"), "hello").unwrap();
    let plain = |s: &str| {
        for w in ["os error", "EOF", " line ", "column", "expected", "invalid", "UTF", "core (", "format", "/tmp"] {
            assert!(!s.contains(w), "{s}");
        }
    };
    let mut app = App::new(Set::demo(), None, false);
    let had = app.set.to_json();
    for (name, says) in [
        ("cut", "damaged"),
        ("words", "damaged"),
        ("empty", "damaged"),
        ("other", "damaged"),
        ("newer", "newer Prismo"),
        ("binary", "isn't a Prismo song"),
        ("gone", "isn't there any more"),
    ] {
        let _ = app.update(Message::OpenPath(d.join(format!("{name}.prismo"))));
        println!("## {name}: {}", app.status);
        assert!(app.status.starts_with("Couldn't open") && app.status.contains(says), "{name}: {}", app.status);
        plain(&app.status);
        assert_eq!(app.set.to_json(), had, "{name}: what was open stays");
    }
    // a sound that isn't one, and several
    let bad = |n: &str| (d.join(n), prismo_daw::pool::load(&d.join(n), 48000.0).map(std::sync::Arc::new));
    let _ = app.update(Message::AudioLoaded(vec![bad("words.wav")]));
    println!("## {}", app.status);
    assert!(app.status.starts_with("Couldn't bring in words.wav: it isn't a sound"), "{}", app.status);
    let _ = app.update(Message::AudioLoaded(vec![bad("words.wav"), bad("gone.wav"), bad("gone.mp3")]));
    assert!(app.status.ends_with("2 more had trouble too"), "{}", app.status);
    plain(&app.status);
    // a damaged song with earlier saves opens as the last that can be read
    let kept = d.join("cut.prismo.versions");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("1000.prismo"), &whole).unwrap();
    std::fs::write(kept.join("2000.prismo"), "hello").unwrap();
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::OpenPath(d.join("cut.prismo")));
    println!("## {}", app.status);
    assert!(app.status.starts_with("The file was damaged") && app.set.tracks.len() == 4, "{}", app.status);
    assert_eq!(app.path.as_deref(), Some(d.join("cut.prismo").as_path()));
    // (the damaged file is as it was until it's saved)
    assert_eq!(std::fs::read_to_string(d.join("cut.prismo")).unwrap().len(), 3000);
    shot(&app, "trouble");
    // and closing asks, for it isn't saved yet
    let _ = app.update(Message::Close(prismo_daw::ui::Close::Ask));
    assert!(app.closing.is_some());
    let _ = std::fs::remove_dir_all(&d);
}

/// Everything can be bigger, but never so big that the page doesn't fit its window.
#[test]
fn everything_can_be_bigger() {
    let mut app = App::new(Set::demo(), None, false);
    app.big = 1.45;
    let _ = app.update(Message::Resized(Size::new(1480.0, 940.0)));
    // (this window has room for a third more, not for half)
    let by = app.scale_window(None);
    assert!((by - 940.0f32 / 700.0).abs() < 0.01, "{by}");
    assert!(app.size.0 >= 1099.0 && app.size.1 >= 699.0, "{:?}", app.size);
    let _ = app.update(Message::Resized(Size::new(2560.0, 1400.0)));
    assert!((app.scale_window(None) - 1.45).abs() < 0.01);
    let _ = app.update(Message::Resized(Size::new(1100.0, 700.0)));
    assert_eq!((app.scale_window(None), app.size), (1.0, (1100.0, 700.0)));
}

/// Enter's the end of writing: what's pressed next is for the song, not the box.
#[test]
fn enter_finishes_with_a_box() {
    use iced::keyboard::key::Named;
    let mut app = App::new(Set::demo(), None, false);
    let went = drive(&mut app, |ui| {
        ui.click("First light").expect("the song's name");
        let _ = ui.tap_key(Named::Enter);
        let _ = ui.typewrite(" x");
    });
    assert!(!went.iter().any(|m| matches!(m, Message::SetName(_))), "{went:?}");
    // the tempo's the same
    let went = drive(&mut app, |ui| {
        ui.click("112.0").expect("the tempo");
        let _ = ui.typewrite("9");
        let _ = ui.tap_key(Named::Enter);
        let _ = ui.typewrite(" 7");
    });
    assert_eq!(went.iter().filter(|m| matches!(m, Message::TempoInput(_))).count(), 1, "{went:?}");
}

/// So is a click anywhere else.
#[test]
fn a_click_away_finishes_with_a_box() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let clip = app.set.tracks[0].clips[0].id;
    for (tab, view) in [(Tab::Devices, View::Arrange), (Tab::Editor, View::Arrange), (Tab::Browse, View::Mixer)] {
        let _ = app.update(Message::OpenTrack(pad));
        let _ = app.update(Message::OpenClip(clip));
        let _ = app.update(Message::SetView(view));
        let _ = app.update(Message::SetTab(tab));
        for y in [90.0, 130.0, 200.0, 400.0, 480.0, 620.0, 660.0, 800.0, 921.0] {
            for x in [30.0, 140.0, 330.0, 700.0, 1200.0] {
                let name = app.set.name.clone();
                let mut ui = Simulator::with_size(settings(), SIZE, app.view());
                ui.click(name.as_str()).expect("the song's name");
                click(&mut ui, Point::new(x, y));
                let _ = ui.typewrite("z");
                let went: Vec<Message> = ui.into_messages().collect();
                assert!(!went.iter().any(|m| matches!(m, Message::SetName(_))), "{tab:?} {view:?} {x} {y}: {went:?}");
            }
        }
    }
}

/// Scrolling scrolls: no knob turns under it, and a wheel moves a row that goes on sideways.
#[test]
fn a_wheel_only_scrolls() {
    let wheel = |y| {
        iced::Event::Mouse(iced::mouse::Event::WheelScrolled { delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y } })
    };
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::OpenTrack(pad));
    for kind in ["reverb", "delay", "chorus", "compressor"] {
        let _ = app.update(Message::AddDevice(pad, kind.into()));
    }
    // over every part of the panel, each time afresh: once a row's moving, nothing in it hears the wheel
    for x in (110..1480).step_by(89) {
        for y in [600, 650, 700, 760, 820] {
            let mut ui = Simulator::with_size(settings(), SIZE, app.view());
            ui.point_at(Point::new(x as f32, y as f32));
            let _ = ui.simulate([wheel(-1.0)]);
            let turned: Vec<_> = ui.into_messages().filter(|m| !matches!(m, Message::LanesScrolled(_))).collect();
            assert!(turned.is_empty(), "{x} {y}: {turned:?}");
        }
    }
    // the row goes along: what's drawn isn't what was
    let mut ui = Simulator::with_size(settings(), SIZE, app.view());
    let before = ui.find("Reverb").map(|b| b.bounds());
    ui.point_at(Point::new(700.0, 780.0));
    let was = ui.snapshot(&app.theme()).unwrap();
    let _ = ui.simulate([wheel(-6.0)]);
    let is = ui.snapshot(&app.theme()).unwrap();
    let dir = std::env::temp_dir().join(format!("prismo-wheel-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert!(was.matches_image(dir.join("row.png")).unwrap());
    assert!(!is.matches_image(dir.join("row.png")).unwrap(), "it stayed where it was: {before:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a Mac, a click with Ctrl held is a right click: on a track, a clip, a knob and a note alike.
#[test]
fn ctrl_clicks_open_menus() {
    use iced::keyboard::{Event as Key, Modifiers};
    use iced::mouse::{Button, Event as Mouse};
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::OpenTrack(pad));
    let go = |app: &App, p: Point, by: &[iced::Event]| {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.point_at(p);
        let _ = ui.simulate(by.to_vec());
        ui.into_messages().map(|m| format!("{m:?}")).collect::<Vec<_>>()
    };
    let mouse = iced::Event::Mouse;
    let keys = |m| iced::Event::Keyboard(Key::ModifiersChanged(m));
    let right = [mouse(Mouse::ButtonPressed(Button::Right)), mouse(Mouse::ButtonReleased(Button::Right))];
    let left = [mouse(Mouse::ButtonPressed(Button::Left)), mouse(Mouse::ButtonReleased(Button::Left))];
    let ctrl = [keys(Modifiers::CTRL), left[0].clone(), keys(Modifiers::empty()), left[1].clone()];
    let mut menus = 0;
    for p in [(40.0, row_y(0) - 20.0), (400.0, row_y(0)), (1000.0, row_y(1)), (110.0, 650.0)] {
        let p = Point::new(p.0, p.1);
        prismo_daw::ui::say::CTRL_CLICKS.set(true);
        let (a, b, c) = (go(&app, p, &right), go(&app, p, &ctrl), go(&app, p, &left));
        assert_eq!(a, b, "{p:?}");
        assert_ne!(b, c, "{p:?}: an ordinary click stays one");
        menus += a.iter().any(|m| m.contains("Menu")) as usize;
        // elsewhere, Ctrl's for choosing several
        prismo_daw::ui::say::CTRL_CLICKS.set(false);
        assert_ne!(go(&app, p, &ctrl), a, "{p:?}");
    }
    assert!(menus >= 3, "{menus}");
}

/// A number's typed as anyone would: rubbed out, written again, and taken when it's done.
#[test]
fn numbers_can_be_typed() {
    use iced::keyboard::key::Named;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Seek(8.0));
    let _ = app.update(Message::AddTempo);
    let _ = app.update(Message::AddMeter);
    let _ = app.update(Message::SetTab(Tab::Song));
    // the page is made anew after each key, as it is in the window
    let box_at = |app: &App, name: &str| {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        let b = ui.find(name).unwrap_or_else(|_| panic!("no {name}")).bounds();
        Point::new(b.x - 50.0, b.y + 8.0)
    };
    let keys = |app: &mut App, at: Point, ks: &str, end: Option<Named>| {
        for k in ks.chars() {
            drive(app, |ui| {
                click(ui, at);
                let _ = ui.tap_key(Named::End);
                if k == '<' {
                    let _ = ui.tap_key(Named::Backspace);
                } else {
                    let _ = ui.typewrite(&k.to_string());
                }
            });
        }
        drive(app, |ui| {
            click(ui, at);
            match end {
                Some(k) => drop(ui.tap_key(k)),
                None => click(ui, Point::new(1000.0, 480.0)),
            }
        });
    };
    let at = box_at(&app, "Gradually");
    keys(&mut app, at, "<<<<<90", Some(Named::Enter));
    assert_eq!(app.set.tempo_changes[0].bpm, 90.0);
    keys(&mut app, at, "<<<<87,5", None);
    assert_eq!(app.set.tempo_changes[0].bpm, 87.5, "a click elsewhere takes it too");
    keys(&mut app, at, "<<<<60", Some(Named::Escape));
    assert_eq!(app.set.tempo_changes[0].bpm, 87.5, "Escape leaves it");
    keys(&mut app, at, "<<<<fast", Some(Named::Enter));
    assert!(app.set.tempo_changes[0].bpm == 87.5 && app.status.contains("from 20 to 400"), "{}", app.status);
    // the song's own, at the top
    let top = {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.find("112.0").expect("the tempo").bounds().center()
    };
    keys(&mut app, top, "<<<<<95", None);
    assert_eq!((app.set.tempo, app.tempo_text()), (95.0, "95.0"));
    keys(&mut app, top, "<<<<9999", None);
    assert_eq!((app.set.tempo, app.tempo_text()), (95.0, "95.0"));
    keys(&mut app, top, "<<<<70", Some(Named::Escape));
    assert_eq!((app.set.tempo, app.tempo_text()), (95.0, "95.0"));
    // a waltz from here on
    let four = {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        let slash = ui.find("/").expect("the time signature").bounds();
        Point::new(slash.x - 20.0, slash.y + 8.0)
    };
    keys(&mut app, four, "<3", Some(Named::Enter));
    assert_eq!((app.set.meters[0].num, app.set.meters[0].den), (3, 4), "{}", app.status);
}

/// Hold something, take it to a place, and have a picture taken there before it's let go of.
fn drag_seen(app: &mut App, from: Point, to: Point, name: &str) {
    let pic = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/ui/{name}-tiny-skia.png"));
    let _ = std::fs::create_dir_all(pic.parent().unwrap());
    let _ = std::fs::remove_file(&pic);
    let theme = app.theme();
    drive(app, |ui| {
        press(ui, from);
        for p in [Point::new((from.x + to.x) / 2.0, to.y), to] {
            ui.point_at(p);
            ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
        }
        let snap = ui.snapshot(&theme).unwrap();
        assert!(snap.matches_image(pic.with_file_name(format!("{name}.png"))).unwrap());
        release(ui, to);
    });
}

/// While a clip's dragged, where it would start is said; and if that's out of step, so is what to do.
#[test]
fn a_dragged_clip_says_where() {
    let mut app = App::new(Set::demo(), None, false);
    let keys = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::SelectClip(Some(keys)));
    let start = app.set.clip(keys).unwrap().1.start;
    assert_eq!(start % 4.0, 0.0);
    let at = |app: &App, b: f64| Point::new(beat_x(app, b), row_y(3));
    let (from, to) = (at(&app, start + 2.0), at(&app, start + 11.0));
    drag_seen(&mut app, from, to, "dragged-off");
    assert_eq!(app.set.clip(keys).unwrap().1.start, start + 9.0);
    assert!(app.status.starts_with("It starts at beat 2 of bar"), "{}", app.status);
    // back in step there's nothing to say
    let (a, b) = (at(&app, start + 11.0), at(&app, start + 10.0));
    app.status.clear();
    drag_seen(&mut app, a, b, "dragged-on");
    assert_eq!((app.set.clip(keys).unwrap().1.start, app.status.as_str()), (start + 8.0, ""));
    // stretched, it's how long it is
    let edge = Point::new(beat_x(&app, start + 16.0) - 3.0, row_y(3));
    let to = at(&app, start + 18.0);
    drag_seen(&mut app, edge, to, "stretched");
    let c = app.set.clip(keys).unwrap().1;
    assert_eq!((c.start, c.length), (start + 8.0, 10.0));
    let long = |a, b| timeline::how_long(&app.set, a, b);
    assert_eq!(long(16.0, 10.0), "2 bars and 2 beats long");
    assert_eq!(
        (long(0.0, 4.0), long(0.0, 1.0), long(0.0, 5.5)),
        ("1 bar long".into(), "1 beat long".into(), "1 bar and 1.5 beats long".into())
    );
}

/// A clip made longer is filled by Repeat with what was in it, not with that and the silence after.
#[test]
fn repeat_fills_whats_stretched() {
    let mut app = App::new(Set::demo(), None, false);
    let c = app.set.tracks[2].clips[0].clone();
    let _ = app.update(Message::OpenClip(c.id));
    let heard = |app: &App| app.set.clip(c.id).unwrap().1.written_out().notes.len();
    // a little, a little more, and by a button
    for length in [c.length + 4.0, c.length * 2.0 - 4.0] {
        let _ = app.update(Message::TrimClip { clip: c.id, left: false, start: c.start, length });
        assert!(app.status.starts_with("The new part's empty"), "{}", app.status);
    }
    let _ = app.update(Message::ClipBars(1));
    assert_eq!((app.set.clip(c.id).unwrap().1.length, heard(&app)), (c.length * 2.0, c.notes.len()));
    let long = app.set.clone();
    drive(&mut app, |ui| drop(ui.click("Repeat").unwrap()));
    assert_eq!(heard(&app), c.notes.len() * 2);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, long);
    // cut back to what it was, or shorter, there's nothing to fill
    app.status.clear();
    let _ = app.update(Message::TrimClip { clip: c.id, left: false, start: c.start, length: c.length });
    assert_eq!(app.status, "");
    let _ = app.update(Message::ClipLoop);
    assert_eq!(app.set.clip(c.id).unwrap().1.looped.unwrap().end, c.length);
}

/// A drum's "Change" has the same drum from every other kit, to try one after another.
#[test]
fn another_kick() {
    use prismo_daw::ui::guide::MenuOf;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("beat".into()));
    let t = app.set.tracks[0].id;
    let was = app.set.clone();
    let _ = app.update(Message::OpenClip(app.set.tracks[0].clips[0].id));
    let _ = app.update(Message::DrumMenu(36));
    assert_eq!(app.menu.as_ref().unwrap().of, MenuOf::Drum(t, 36));
    assert_eq!(app.drum_from(t, 36), Some(None), "it's the kit's own");
    for kit in ["Deep", "Tight"] {
        drive(&mut app, |ui| drop(ui.click(kit).unwrap()));
        assert_eq!((app.drum_from(t, 36), app.drum_from(t, 38)), (Some(Some(kit)), Some(None)));
        assert!(app.menu.is_some() && app.set.tracks.len() == was.tracks.len());
    }
    shot(&app, "another-kick");
    // a recorded one's played beside the kit, and goes when another's picked
    drive(&mut app, |ui| drop(ui.click("Real drums").unwrap()));
    assert_eq!((app.drum_from(t, 36), app.set.layers(t).count()), (Some(Some("Real drums")), 1));
    drive(&mut app, |ui| drop(ui.click("Real hand drums").unwrap()));
    assert_eq!((app.drum_from(t, 36), app.set.layers(t).count()), (Some(Some("Real hand drums")), 1));
    drive(&mut app, |ui| drop(ui.click("The plain kit").unwrap()));
    assert_eq!(app.set.tracks[0].instrument, was.tracks[0].instrument);
    assert_eq!(app.set.layers(t).count(), 0);
    // found by asking for it
    let _ = app.update(Message::CloseMenu);
    for q in ["different kick", "change the kick", "another kick"] {
        assert!(prismo_daw::ui::palette::matches(&app, q)[0].0.starts_with("Change the kick"), "{q}");
    }
}

/// A song goes over to three beats in a bar: what's come ready-made with it, and what's added after is
/// a waltz. What's been changed by hand is left alone, and that's said.
#[test]
fn a_waltz() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("beat".into()));
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::ReadyMade(bass));
    let four = app.set.clone();
    drive(&mut app, |ui| drop(ui.click("4/4").unwrap()));
    assert_eq!(app.tab, Tab::Song);
    let _ = app.update(Message::BeatsPerBar(3));
    assert!(app.status.contains("made to fit"), "{}", app.status);
    assert_eq!((app.set.loop_end, app.set.length()), (12.0, 12.0));
    for t in &app.set.tracks[..2] {
        assert_eq!((t.clips[0].start, t.clips[0].length), (0.0, 12.0));
    }
    // the bass changes with the bar
    let line = &app.set.tracks[1].clips[0].notes;
    assert!(line[..6].iter().all(|n| n.key == line[0].key) && line[6].start == 3.0 && line[6].key != line[0].key);
    let _ = app.update(Message::ReadyMade(app.set.tracks[2].id));
    let c = &app.set.tracks[2].clips[0];
    assert_eq!((c.name.as_str(), c.length), ("Waltz chords", 12.0));
    let _ = app.update(Message::AnotherOne);
    assert_eq!(app.set.tracks[2].clips[0].name, "Held chords");
    // and back
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::BeatsPerBar(4));
    assert_eq!(app.set, four);
    // one of its notes moved: it's as they made it now
    let c = app.set.tracks[1].clips[0].id;
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::SelectNotes(vec![0]));
    let _ = app.update(Message::Transpose(1));
    let _ = app.update(Message::BeatsPerBar(3));
    assert!(app.status.contains("may not line up"), "{}", app.status);
    assert_eq!(app.set.tracks[1].clips[0].length, 16.0);
}

/// What's found is done, or says what it needs: nothing that's picked just does nothing. What's for notes
/// opens the chosen track's.
#[test]
fn whats_found_does_something() {
    let ask = |q: &str, open: bool| {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::Template("beat".into()));
        let _ = app.update(Message::ReadyMade(app.set.tracks[1].id));
        if !open {
            let _ = app.update(Message::SelectClip(None));
            let _ = app.update(Message::CloseEditor);
        }
        app.status.clear();
        let was = app.set.clone();
        let _ = app.update(Message::OpenPalette);
        let _ = app.update(Message::PaletteQuery(q.into()));
        let _ = app.update(Message::PaletteRun(0));
        (app.status.clone(), app.set != was, app.open)
    };
    for open in [true, false] {
        for q in ["sounds robotic", "legato", "transpose", "quantize"] {
            let (said, changed, clip) = ask(q, open);
            assert!(!said.is_empty() && changed && clip.is_some(), "{q} {open}: {said}");
        }
        for (q, says) in [
            ("note louder", "Each line at the bottom"),
            ("volume slowly up", "Click the volume line under Bass"),
            ("play backwards", "There are no recordings"),
            ("step input", "Play a key"),
            ("notes into the scale", ""),
        ] {
            let (said, _, _) = ask(q, open);
            assert!(!said.is_empty() && said.starts_with(says), "{q} {open}: {said}");
        }
    }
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

/// A recording made longer than it is can be filled by Repeat, as notes can.
#[test]
fn repeat_fills_a_recording() {
    use prismo_daw::pool::Audio;
    let mut app = App::new(Set::default(), None, false);
    // two seconds: four beats
    let x: Vec<f32> = (0..96000 * 2).map(|i| (i as f32 * 0.02).sin() * 0.3).collect();
    let _ = app.update(Message::AudioLoaded(vec![("a.wav".into(), Ok(std::sync::Arc::new(Audio::new(x))))]));
    let c = app.set.tracks[0].clips[0].clone();
    assert!((c.length - 4.0).abs() < 0.01, "{}", c.length);
    // cut short, and drawn out to where it was, there's nothing empty about it
    for length in [2.0, 4.0] {
        app.status.clear();
        let _ = app.update(Message::TrimClip { clip: c.id, left: false, start: 0.0, length });
        assert_eq!(app.status, "", "{length}");
    }
    let _ = app.update(Message::TrimClip { clip: c.id, left: false, start: 0.0, length: 12.0 });
    assert!(app.status.starts_with("The new part's empty"), "{}", app.status);
    let _ = app.update(Message::SelectClip(Some(c.id)));
    let _ = app.update(Message::ClipLoop);
    let now = app.set.clip(c.id).unwrap().1;
    assert_eq!((now.length, now.looped.unwrap().end), (12.0, 4.0));
}

/// A MIDI file's track is in hand once it's in, and all of it goes round.
#[test]
fn a_midi_file_comes_in() {
    for beats in [6, 24] {
        let mut s = Set::default();
        let t = s.add_track("Tune", Instrument::prism(None));
        let c = s.add_clip(t, 0.0, beats as f64).unwrap();
        let note = |i: i32| prismo_daw::model::Note {
            key: 60,
            start: i as f64,
            length: 1.0,
            velocity: 0.8,
            ..Default::default()
        };
        s.clip_mut(c).unwrap().notes = (0..beats).map(note).collect();
        let bytes = prismo_daw::midi::export(&s);
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::MidiFile(Some(bytes)));
        assert_eq!((app.set.tracks.len(), app.track), (1, Some(app.set.tracks[0].id)));
        assert_eq!(app.set.loop_end, if beats == 6 { 8.0 } else { 24.0 }, "whole bars of it, and no more");
        assert!(app.status.starts_with("Its notes are on a track"), "{}", app.status);
    }
}

/// The Clip page is the chosen clip's: it needn't be opened as well.
#[test]
fn a_chosen_clip_is_on_its_page() {
    let mut app = App::new(Set::demo(), None, false);
    let c = app.set.tracks[1].clips[0].id;
    let _ = app.update(Message::SelectClip(Some(c)));
    assert_eq!(app.open, None);
    drive(&mut app, |ui| drop(ui.click("Clip").unwrap()));
    assert_eq!((app.open, app.tab, app.panel), (Some(c), Tab::Editor, true));
    // with none chosen, it says how
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetTab(Tab::Editor));
    drive(&mut app, |ui| assert!(ui.find("No clip open").is_ok()));
}

/// A clumsy hand does no harm: a shake isn't a drag, a drag can be called off, and what can't be is explained.
#[test]
fn dragging_forgives() {
    use iced::keyboard::key::Named;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let keys = app.set.tracks[3].clips[0].id;
    let start = |app: &App| app.set.clip(keys).unwrap().1.start;
    let _ = app.update(Message::SelectClip(Some(keys)));
    let _ = app.update(Message::MoveClips { by: 0.13, rows: 0, copy: false });
    let was = start(&app);
    let p = Point::new(beat_x(&app, 10.0), row_y(3));
    // a click that shakes, on the clip and on its edge
    drive(&mut app, |ui| drag(ui, p, Point::new(p.x + 2.0, p.y + 1.0)));
    assert_eq!(start(&app), was);
    let edge = Point::new(beat_x(&app, was + 8.0) - 3.0, p.y);
    let long = app.set.clip(keys).unwrap().1.length;
    drive(&mut app, |ui| drag(ui, edge, Point::new(edge.x - 2.0, p.y)));
    assert_eq!(app.set.clip(keys).unwrap().1.length, long);
    // called off
    let far = Point::new(p.x + 200.0, p.y);
    drive(&mut app, |ui| {
        press(ui, p);
        ui.point_at(far);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: far })]);
        let _ = ui.tap_key(Named::Escape);
        release(ui, far);
    });
    assert_eq!(start(&app), was);
    // and one that's meant goes, even let go of outside the tracks
    drive(&mut app, |ui| drag(ui, p, far));
    assert!(start(&app) > was + 1.0);
    drive(&mut app, |ui| drag(ui, far, Point::new(HEADER - 60.0, p.y)));
    assert_eq!(start(&app), 0.0);
    // where it can't go, and where another is already
    let at = Point::new(beat_x(&app, 2.0), row_y(3));
    drive(&mut app, |ui| drag(ui, at, Point::new(at.x, row_y(4))));
    assert!(app.status.contains("notes go on a synth"), "{}", app.status);
    drive(&mut app, |ui| drag(ui, at, Point::new(at.x, row_y(2))));
    assert!(app.status.contains("on top of another"), "{}", app.status);
}

/// Held at the edge, a clip takes the view along, and goes on being where the pointer is.
#[test]
fn dragging_goes_past_the_edge() {
    let mut app = App::new(Set::demo(), None, false);
    let keys = app.set.tracks[3].clips[0].id;
    let p = Point::new(beat_x(&app, 9.0), row_y(3));
    let edge = Point::new(SIZE.width - 6.0, p.y);
    let went = drive(&mut app, |ui| {
        press(ui, p);
        ui.point_at(edge);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: edge })]);
        ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(std::time::Instant::now()))]);
    });
    assert!(app.scroll > 0.0, "{went:?}");
    assert_eq!(app.set.clip(keys).unwrap().1.start, 8.0, "not till it's let go of");
}

/// In the notes too: a click that shakes doesn't put what was played on the grid.
#[test]
fn a_shaky_click_leaves_a_note() {
    let mut app = App::new(Set::demo(), None, false);
    let clip = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::OpenClip(clip));
    let _ = app.update(Message::SelectNotes(vec![0]));
    let _ = app.update(Message::MoveNotes { keys: 0, beats: 0.07, copy: false });
    let notes = |app: &App| app.set.clip(clip).unwrap().1.notes.clone();
    let was = notes(&app);
    let (mut picked, mut moved) = (0, 0);
    for x in (300..900).step_by(12) {
        for y in (640..880).step_by(7) {
            let p = Point::new(x as f32, y as f32);
            let mut ui = Simulator::with_size(settings(), SIZE, app.view());
            drag(&mut ui, p, Point::new(p.x + 2.0, p.y));
            let ms: Vec<Message> = ui.into_messages().collect();
            picked += ms.iter().any(|m| matches!(m, Message::SelectNotes(v) if v.len() == 1)) as usize;
            moved += ms.iter().any(|m| matches!(m, Message::MoveNotes { .. } | Message::ResizeNotes { .. })) as usize;
        }
    }
    assert!(picked > 5 && moved == 0, "{picked} picked, {moved} moved");
    assert_eq!(notes(&app), was);
}

/// Who's silenced is on show for as long as they are, in a small window too.
#[test]
fn silenced_tracks_are_on_show() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::Solo(app.set.tracks[1].id));
    shot(&app, "hushed");
    let _ = app.update(Message::Resized(Size::new(1100.0, 700.0)));
    {
        let mut ui = Simulator::with_size(settings(), Size::new(1100.0, 700.0), app.view());
        let snap = ui.snapshot(&app.theme()).unwrap();
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ui/little-hushed-tiny-skia.png");
        let _ = std::fs::remove_file(&file);
        assert!(snap.matches_image(file.with_file_name("little-hushed.png")).unwrap());
        let _ = ui.click("Only Bass is heard. Hear all").expect("the notice");
        assert!(ui.into_messages().any(|m| matches!(m, Message::HearAll)));
    }
}

/// Exporting to its end: called off, to where it can't go, and to where it can.
#[test]
fn exporting_all_the_way() {
    use iced_test::futures::futures::StreamExt;
    let dir = std::env::temp_dir().join(format!("prismo-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let to = |app: &mut App, p: std::path::PathBuf| {
        let task = app.update(Message::ExportTo(Some(p)));
        assert_eq!(app.status, "Exporting…");
        let all = rt.block_on(iced_test::runtime::task::into_stream(task).expect("work").collect::<Vec<_>>());
        for a in all {
            if let iced_test::runtime::Action::Output(m) = a {
                let _ = app.update(m);
            }
        }
    };
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ExportOpen);
    let _ = app.update(Message::ExportFor(0));
    // called off, the choices are still there and nothing says it's at work
    let _ = app.update(Message::ExportTo(None));
    assert!(app.export.is_some() && !app.status.contains("Exporting"), "{}", app.status);
    to(&mut app, dir.join("not there").join("song"));
    assert!(app.status.starts_with("Couldn't export it: it isn't there"), "{}", app.status);
    assert!(!app.just_made());
    let _ = app.update(Message::ExportOpen);
    let _ = app.update(Message::ExportFor(0));
    to(&mut app, dir.join("My song"));
    assert!(app.just_made() && app.status.starts_with("Exported: My song.mp3, in prismo-export"), "{}", app.status);
    assert!(std::fs::metadata(dir.join("My song.mp3")).unwrap().len() > 10_000);
    shot(&app, "exported");
    // the way to it goes when there's something else to say
    let _ = app.update(Message::ToggleLoop);
    assert!(!app.just_made());
    let _ = std::fs::remove_dir_all(&dir);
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
    // as the window has them: all the drops, and then whatever comes of them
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
    // onto a chosen track that has room, and then hasn't
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    go(&mut app, vec![drops[0].clone()]);
    assert_eq!((app.set.tracks.len(), app.set.tracks[4].clips.len()), (5, 1));
    let _ = app.update(Message::SelectTrack(app.set.tracks[4].id));
    go(&mut app, vec![drops[1].clone()]);
    assert_eq!((app.set.tracks.len(), app.set.tracks[4].clips.len()), (6, 1), "not on top of the other");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A track that's made where it can't be seen is brought into sight, and one that can be leaves the view be.
#[test]
fn a_new_track_is_shown() {
    use iced_test::futures::futures::{FutureExt, StreamExt};
    // (a scroll's asked of the widgets themselves)
    let moves = |app: &mut App, m: Message| {
        let Some(mut s) = iced_test::runtime::task::into_stream(app.update(m)) else { return false };
        let mut any = false;
        while let Some(Some(a)) = s.next().now_or_never() {
            any |= matches!(a, iced_test::runtime::Action::Widget(_));
        }
        any
    };
    let piano = || Message::AddTrack(Kind::Instrument, Instrument::sampler("Grand piano"));
    let mut app = App::new(Set::demo(), None, false);
    assert!(!moves(&mut app, piano()), "there's room for a fifth");
    for _ in 0..6 {
        let _ = app.update(piano());
    }
    assert!(moves(&mut app, piano()), "a twelfth is below");
    let last = app.track.unwrap();
    assert!(moves(&mut app, Message::DuplicateTrack(last)));
    let first = app.set.tracks[0].id;
    let _ = app.update(Message::LanesScrolled(600.0));
    assert!(moves(&mut app, Message::SelectTrack(first)));
}

/// Find opens on what people come for most, and a copy's called by the next number.
#[test]
fn first_things_first() {
    let mut app = App::new(Set::demo(), None, false);
    let list = prismo_daw::ui::palette::matches(&app, "");
    assert!(
        list[0].0.starts_with("Add a drum") && list[7].0 == "Save" && list[8].0.starts_with("Export the song"),
        "{:?}",
        list[7].0
    );
    assert!(list.iter().take(9).all(|x| !x.0.contains("utomation") && !x.0.contains("Punch")));
    for _ in 0..3 {
        let _ = app.update(Message::DuplicateTrack(app.track.unwrap_or(app.set.tracks[0].id)));
    }
    let names: Vec<&str> = app.set.tracks.iter().map(|t| t.name.as_str()).filter(|n| n.starts_with("Pad")).collect();
    assert_eq!(names, ["Pad", "Pad 2", "Pad 3", "Pad 4"]);
}

/// What can be done to a clip can be found by looking: a chosen one has a "…", as tracks do.
#[test]
fn a_chosen_clip_has_a_menu() {
    use prismo_daw::ui::guide::{Menu, MenuOf};
    let mut app = App::new(Set::demo(), None, false);
    let c = app.set.tracks[0].clips[0].clone();
    // (at the right of it, clear of the edge)
    let right = 280.0 + c.length as f32 * app.zoom;
    let dots = Point::new(right - 21.0, TOP + 12.0);
    drive(&mut app, |ui| drag(ui, dots, dots));
    assert!(app.menu.is_none() && app.selected == [c.id], "the first click chooses it");
    drive(&mut app, |ui| drag(ui, dots, dots));
    let Some(Menu { of: MenuOf::Clip(id, None), at }) = app.menu.clone() else { panic!("no menu") };
    assert!(id == c.id && (at.x - dots.x).abs() < 30.0 && at.y > dots.y && at.y < dots.y + 24.0, "{at:?}");
    assert_eq!(app.set, Set::demo());
    shot(&app, "clip-dots");
    app.menu = None;
    // one that goes on past what's in sight has it where it can be seen
    app.zoom = 200.0;
    let edge = Point::new(SIZE.width - 21.0, TOP + 12.0);
    drive(&mut app, |ui| drag(ui, edge, edge));
    assert!(app.menu.is_some());
}

/// Where a clip's pointed at, it can be cut there, or the bar there left empty.
#[test]
fn a_bar_is_left_empty() {
    use prismo_daw::ui::guide::MenuOf;
    let mut app = App::new(Set::demo(), None, false);
    let track = app.set.tracks[0].id;
    let c = app.set.tracks[0].clips[0].clone();
    assert!(c.start == 0.0 && c.length >= 12.0);
    let spot = Point::new(280.0 + 5.4 * app.zoom, TOP + 30.0);
    let menu = |app: &mut App, does: &str| {
        drive(app, |ui| {
            ui.point_at(spot);
            for e in
                [mouse::Event::ButtonPressed(mouse::Button::Right), mouse::Event::ButtonReleased(mouse::Button::Right)]
            {
                let _ = ui.simulate([iced::Event::Mouse(e)]);
            }
        });
        assert!(matches!(app.menu.as_ref().unwrap().of, MenuOf::Clip(_, Some(b)) if (b - 5.4).abs() < 0.1));
        drive(app, |ui| drop(ui.click(does).unwrap()));
    };
    let spans = |app: &App| {
        let mut all: Vec<_> = app.set.track(track).unwrap().clips.iter().map(|c| (c.start, c.length)).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all
    };
    menu(&mut app, "Leave bar 2 empty");
    assert_eq!(spans(&app), [(0.0, 4.0), (8.0, c.length - 8.0)], "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, Set::demo());
    menu(&mut app, "Split here");
    assert_eq!(spans(&app), [(0.0, 5.0), (5.0, c.length - 5.0)]);
    // Delete straight after takes the later part, not both
    let _ = app.update(Message::DeleteSelected);
    assert_eq!(spans(&app), [(0.0, 5.0)]);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::SelectClip(Some(c.id)));
    // with nothing chosen, or nothing there, it says so
    let _ = app.update(Message::EmptyBar(400.0));
    assert!(app.status.contains("nothing of it in bar 101"), "{}", app.status);
    let _ = app.update(Message::SelectClip(None));
    let _ = app.update(Message::EmptyBar(0.0));
    assert!(app.status.starts_with("Choose a clip first"), "{}", app.status);
}

/// Escape while a name's being written gives back the one there was, with nothing to undo.
#[test]
fn escape_gives_the_name_back() {
    let mut app = App::new(Set::demo(), None, false);
    let (t, c) = (app.set.tracks[1].id, app.set.tracks[1].clips[0].id);
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::Rename(Some(t)));
    let boxes = [("Track name", Some("rename")), ("Project name", None), ("Clip name", None)];
    for (what, id) in boxes {
        let mut spot = None;
        drive(&mut app, |ui| {
            spot = match (id, what) {
                (Some(id), _) => ui.find(iced_test::selector::id(id)).ok().map(|b| b.bounds().center()),
                (_, "Project name") => Some(Point::new(120.0, 23.0)),
                _ => Some(Point::new(80.0, ui.find("Loop it").unwrap().bounds().center_y())),
            };
        });
        let spot = spot.unwrap();
        drive(&mut app, |ui| {
            click(ui, spot);
            ui.typewrite("zz");
        });
        assert_ne!(app.set, Set::demo(), "{what} was written in");
        drive(&mut app, |ui| {
            click(ui, spot);
            ui.tap_key(iced::keyboard::key::Named::Escape);
        });
        assert_eq!(app.set, Set::demo(), "{what}");
        assert!(app.renaming.is_none() && app.open == Some(c));
        let _ = app.update(Message::Undo);
        assert_eq!(app.set, Set::demo());
    }
    // Enter keeps it
    let _ = app.update(Message::Rename(Some(t)));
    let _ = app.update(Message::RenameTrack(t, "Low".into()));
    let _ = app.update(Message::Rename(None));
    let _ = app.update(Message::NameBack);
    assert_eq!(app.set.track(t).unwrap().name, "Low");
}

/// One press of Escape puts Find away, though it's being written in.
#[test]
fn one_escape_is_enough() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::OpenPalette);
    drive(&mut app, |ui| {
        ui.click(iced_test::selector::id("palette")).unwrap();
        ui.typewrite("sil");
    });
    assert_eq!(app.palette.as_ref().unwrap().0, "sil");
    drive(&mut app, |ui| {
        ui.click(iced_test::selector::id("palette")).unwrap();
        ui.tap_key(iced::keyboard::key::Named::Escape);
    });
    assert!(app.palette.is_none());
}

/// Notes that are out of sight say so, and one press goes to them; and the view follows notes
/// that are moved, there and back.
#[test]
fn notes_out_of_sight_say_so() {
    let mut app = App::new(Set::demo(), None, false);
    let (t, c) = (app.set.tracks[3].id, app.set.tracks[3].clips[0].id);
    let _ = app.update(Message::OpenClip(c));
    let keys = |app: &App| app.set.track(t).unwrap().clips[0].notes.iter().map(|n| n.key).collect::<Vec<_>>();
    let seen = |app: &App| keys(app).iter().filter(|k| **k <= app.top && **k + 16 > app.top).count();
    let all = keys(&app).len();
    assert_eq!(seen(&app), all, "all of them, to begin with");
    let _ = app.update(Message::Transpose(12));
    assert_eq!(seen(&app), all);
    let _ = app.update(Message::Undo);
    assert_eq!(seen(&app), all);
    // somewhere else on the keyboard, the way back is there to be pressed
    for by in [40, -40] {
        let _ = app.update(Message::RollScroll(by));
        assert_eq!(seen(&app), 0);
        shot(&app, if by > 0 { "notes-lower" } else { "notes-higher" });
        let was = keys(&app);
        for _ in 0..12 {
            let y = if by > 0 { SIZE.height - 28.0 - 64.0 - 16.0 } else { PANEL_TOP + 52.0 };
            let p = Point::new(SIZE.width - 76.0, y);
            if seen(&app) < all {
                drive(&mut app, |ui| drag(ui, p, p));
            }
        }
        assert_eq!((seen(&app), keys(&app)), (all, was), "{by}");
    }
}

/// In the grid, too, what can be done to a clip, a scene or a track is there to be seen.
#[test]
fn the_grid_has_menus() {
    use prismo_daw::ui::guide::MenuOf;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(View::Clips));
    drive(&mut app, |ui| {
        ui.click("Fill it from the timeline").unwrap();
    });
    let bass = app.set.tracks[1].id;
    drive(&mut app, |ui| click(ui, square(1, 0, false)));
    let start = square(1, 0, true);
    let corner = square(1, 0, false);
    // (a square's left end to its right one, and its top)
    let clip = Point::new(start.x - 13.0 + 136.0 - 14.0, start.y - 14.0);
    let scene = Point::new(130.0, corner.y);
    let track = Point::new(start.x - 13.0 - 3.0 + 142.0 - 54.0, start.y - 23.0 - 19.0);
    for (p, want) in [(clip, MenuOf::Square(bass, 0)), (scene, MenuOf::Scene(0)), (track, MenuOf::Track(bass))] {
        app.menu = None;
        shot(&app, "grid-dots");
        drive(&mut app, |ui| click(ui, p));
        assert_eq!(app.menu.as_ref().map(|m| format!("{:?}", m.of)), Some(format!("{want:?}")), "{p:?}");
    }
    shot(&app, "grid-dots-menu");
}

/// A knob turns whichever way it's pulled, says how when it's only clicked, and has its menu there
/// to be seen.
#[test]
fn a_knob_explains_itself() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::OpenTrack(app.set.tracks[0].id));
    let was = app.set.clone();
    let knob = Point::new(130.0, 657.0);
    let m = drive(&mut app, |ui| drag(ui, knob, knob));
    assert!(matches!(m[..], [Message::KnobStill]), "{m:?}");
    assert!(app.set == was && app.status.contains("drag"), "{}", app.status);
    let at = |app: &App| app.set.tracks[0].instrument.at("f1_cutoff", 0.0);
    let start = at(&app);
    assert!(start > 0.0);
    for (x, y, more) in [(20.0, 0.0, true), (-20.0, 0.0, false), (0.0, -20.0, true), (0.0, 20.0, false)] {
        drive(&mut app, |ui| drag(ui, knob, Point::new(knob.x + x, knob.y + y)));
        assert!(app.set != was, "{x},{y}");
        assert_eq!(at(&app) > start, more, "{x},{y}");
        let _ = app.update(Message::Undo);
        assert_eq!(app.set.tracks, was.tracks, "one step");
    }
    let dots = Point::new(knob.x + 24.0, knob.y - 16.0);
    let m = drive(&mut app, |ui| {
        ui.point_at(dots);
        click(ui, dots)
    });
    assert!(m.iter().any(|m| matches!(m, Message::KnobMenu(..))), "{m:?}");
    shot(&app, "knob-dots");
}

/// Drums are painted by dragging along a row, as one step; and what else a click can make is there
/// to be pressed.
#[test]
fn drums_are_painted() {
    let mut app = App::new(Set::demo(), None, false);
    app.all_drums = true;
    let beat = app.set.tracks[2].clips[0].id;
    let _ = app.update(Message::OpenClip(beat));
    let was = app.set.clone();
    let rims = |app: &App| {
        let c = app.set.clip(beat).unwrap().1;
        let mut v: Vec<f64> = c.notes.iter().filter(|n| n.key == 37).map(|n| n.start).collect();
        v.sort_by(f64::total_cmp);
        v
    };
    assert!(rims(&app).is_empty());
    // the grid: names 110 across, then 64 squares; the rim's the second row
    let wide = (SIZE.width - 20.0 - 110.0) / 64.0;
    let at = |s: f32, y: f32| Point::new(10.0 + 110.0 + wide * (s + 0.5), 582.0 + 35.0 + 16.0 + y);
    let rim = 24.0;
    drive(&mut app, |ui| drag(ui, at(2.0, rim), at(9.0, rim + 40.0)));
    assert_eq!(rims(&app), (2..=9).map(|s| s as f64 * 0.25).collect::<Vec<_>>(), "all along the row, and only it");
    shot(&app, "drums-painted");
    // back over some, they go; and each drag's one step
    drive(&mut app, |ui| drag(ui, at(9.0, rim), at(6.0, rim)));
    assert_eq!(rims(&app).len(), 4);
    let _ = app.update(Message::Undo);
    assert_eq!(rims(&app).len(), 8);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
    // a loud one, by its button
    drive(&mut app, |ui| {
        ui.click("A loud one").unwrap();
    });
    drive(&mut app, |ui| drag(ui, at(4.0, rim), at(4.0, rim)));
    assert!(app.set.clip(beat).unwrap().1.notes.iter().any(|n| n.key == 37 && n.velocity > 0.95));
    assert!(app.status.contains("loud"), "{}", app.status);
    // and another sound for a drum
    let name = Point::new(10.0 + 85.0, at(0.0, rim).y);
    drive(&mut app, |ui| drag(ui, name, name));
    let of = app.menu.as_ref().map(|m| m.of.clone());
    assert!(matches!(of, Some(prismo_daw::ui::guide::MenuOf::Drum(_, 37))), "{of:?}");
}

/// What a track sends to a shared effect says where it goes, and can be stopped.
#[test]
fn sends_in_plain_words() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::AddTrack(Kind::Return, prismo_daw::model::Instrument::kit()));
    let _ = app.update(Message::AddSend(pad, "Reverb".into()));
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::SetView(View::Mixer));
    shot(&app, "mixer-sends");
    assert_eq!(app.set.tracks[0].sends.len(), 1);
    drive(&mut app, |ui| {
        ui.click("Own level").unwrap();
    });
    assert!(app.set.tracks[0].sends[0].pre);
    drive(&mut app, |ui| {
        ui.click("x").unwrap();
    });
    assert!(app.set.tracks[0].sends.is_empty());
}

/// However wide the window, the bar along the top has its last button on it.
#[test]
fn the_top_bar_fits() {
    for (w, more) in (1100..=1700).step_by(10).flat_map(|w| [(w, false), (w, true)]) {
        let size = iced::Size::new(w as f32, 800.0);
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::Resized(size));
        // (with the two that are there only while they're on)
        if more {
            let _ = app.update(Message::PunchSet(true));
            let _ = app.update(Message::AutoSet(prismo_daw::ui::AutoMode::Touch));
        }
        let mut ui = Simulator::with_size(settings(), size, app.view());
        let help = ui.find("?").unwrap_or_else(|_| panic!("no ? at {w} {more}")).bounds();
        assert!(help.x + help.width <= size.width, "{w}: {help:?}");
        ui.click("?").unwrap_or_else(|_| panic!("? is off the edge at {w} {more}"));
        assert!(ui.into_messages().any(|m| matches!(m, Message::Help(_))), "{w}");
    }
}

/// A knob on a sound's first page is heard when it's turned: what it needs comes on with it, and
/// goes again with it.
#[test]
fn no_knob_is_silent() {
    for (sound, id, to, with, on) in [
        (prismo_daw::model::Instrument::sampler("Marimba"), "cutoff", 900.0, "filter", 1.0),
        (prismo_daw::model::Instrument::prism(None), "a_detune", 40.0, "a_unison", 2.0),
    ] {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::AddTrack(Kind::Instrument, sound));
        let was = app.set.clone();
        let t = app.set.tracks[0].id;
        let at = |app: &App, id: &str| app.set.track(t).unwrap().instrument.at(id, 0.0);
        let rest = if id == "cutoff" { 20000.0 } else { 15.0 };
        // (put where it is, nothing's asked for)
        let _ = app.update(Message::InstParam(t, id.into(), rest));
        let _ = app.update(Message::Released);
        assert!(at(&app, with) < 1.5 && at(&app, with) == was.track(t).unwrap().instrument.at(with, 0.0));
        let _ = app.update(Message::InstParam(t, id.into(), to));
        let _ = app.update(Message::Released);
        assert_eq!((at(&app, id), at(&app, with)), (to, on));
        assert!(app.status.contains("now"), "{}", app.status);
        let _ = app.update(Message::Undo);
        assert_eq!(at(&app, with), was.track(t).unwrap().instrument.at(with, 0.0), "one step");
    }
}

/// A blank synth's knobs say what they're waiting for.
#[test]
fn a_blank_synth_says_where_to_start() {
    let mut app = App::new(Set::default(), None, false);
    let blank = prismo_daw::model::Instrument::own("Four tones, to build on").unwrap();
    let _ = app.update(Message::AddTrack(Kind::Instrument, blank));
    let t = app.set.tracks[0].id;
    for (id, v, word) in [("bright", 1.5, "Metal"), ("t2_ratio", 3.0, "Metal"), ("env_decay", 90.0, "Hold")] {
        app.status.clear();
        let _ = app.update(Message::InstParam(t, id.into(), v));
        assert!(app.status.contains(word), "{id}: {}", app.status);
    }
    // (heard for itself, the second tone's pitch is)
    let _ = app.update(Message::InstParam(t, "t2_heard".into(), 0.5));
    app.status.clear();
    let _ = app.update(Message::InstParam(t, "t2_ratio".into(), 4.0));
    assert_eq!(app.status, "");
    let _ = app.update(Message::InstParam(t, "t2_heard".into(), 0.0));
    let _ = app.update(Message::InstParam(t, "2>1".into(), 0.5));
    let _ = app.update(Message::InstParam(t, "env_sustain".into(), 0.3));
    app.status.clear();
    for (id, v) in [("bright", 1.2), ("t2_ratio", 2.0), ("env_decay", 120.0)] {
        let _ = app.update(Message::InstParam(t, id.into(), v));
        assert_eq!(app.status, "", "{id}");
    }
}

/// An effect's knob that couldn't be heard says why, or is made to be.
#[test]
fn effects_say_why_theyre_quiet() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    for (kind, freq, gain) in [("eq4", 6, 7), ("eq", 4, 5)] {
        let d = app.set.add_device(t, kind).unwrap();
        let spec = prismo_daw::devices::spec(kind).unwrap();
        assert!(spec.params[freq].label.starts_with("Freq") && spec.params[gain].label.starts_with("Gain"));
        let _ = app.update(Message::DeviceParam(d, freq, spec.params[freq].from_norm(0.4)));
        assert!(app.status.contains("Gain"), "{kind}: {}", app.status);
        app.status.clear();
        let _ = app.update(Message::DeviceParam(d, gain, spec.params[gain].from_norm(0.8)));
        let _ = app.update(Message::DeviceParam(d, freq, spec.params[freq].from_norm(0.5)));
        assert_eq!(app.status, "", "{kind}");
    }
    let _ = app.update(Message::Released);
    let d = app.set.add_device(t, "delay").unwrap();
    let was = app.set.clone();
    assert!(prismo_daw::devices::instead(app.set.device(d).unwrap().1, 1).is_some(), "it's added in time");
    let _ = app.update(Message::DeviceParam(d, 1, 0.7));
    let _ = app.update(Message::Released);
    assert!(prismo_daw::devices::instead(app.set.device(d).unwrap().1, 1).is_none());
    assert!(app.status.contains("In time"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was, "one step");
}

/// What someone new would type comes to what they'd want.
#[test]
fn find_knows_what_people_ask() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let mut lost = vec![];
    for (asked, want) in [
        ("make it faster", "Faster"),
        ("slow down song", "Slower"),
        ("double speed", "Faster"),
        ("make drums louder", "Louder: turn Drums up"),
        ("turn down bass", "Quieter: turn Bass down"),
        ("change pitch of voice", "Add In tune"),
        ("fade out", "Change a recording"),
        ("crossfade", "Change a recording"),
        ("play backwards", "Change a recording"),
        ("reverse", "Change a recording"),
        ("trim", "Change a recording"),
        ("rename", "Rename the track"),
        ("change color", "Colour the track"),
        ("move track", "Move the track"),
        ("count in", "Swing, count-in"),
        ("chord", "Add Chord"),
        ("arpeggiator", "Add Arpeggiator"),
        ("sidechain", "Add Compressor"),
        ("automate volume", "Draw changes to the track's volume"),
        ("stereo", "Add Utility"),
        ("3/4", "Add a time signature"),
        ("waltz", "Add a time signature"),
        ("violin", "New track: Lead · Violin"),
        ("808", "New track: Drum kit"),
        ("kick", "New track: Drum kit"),
        ("record my voice", "Add an audio track"),
        ("install plugin", "Look for plugins"),
        ("vst", "Look for plugins"),
        ("midi learn", "Tie a knob"),
        ("connect keyboard", "Setup"),
        ("save as mp3", "Export the song"),
        ("spotify", "Export the song"),
        ("verse", "Name a part"),
        ("quit", "Close Prismo"),
        ("make my own sound", "Studio"),
        ("crash recover", "History"),
        // (said the way it's said, where the words alone would mislead)
        ("too quiet", "Louder"),
        ("it's too loud", "Quieter"),
        ("no sound", "Setup"),
        ("i can't hear anything", "Setup"),
        ("it crackles", "Buffer"),
        ("delay when i play", "Buffer"),
        ("make it longer", "Make it a song"),
        ("make a beat", "Ready-made"),
        ("chord progression", "Ready-made"),
        ("fade out ending", "Fade out the end"),
        ("fade in", "Draw changes"),
        ("add intro", "Make room"),
        ("move everything later", "Make room"),
        ("stop looping", "Loop on or off"),
        ("loop a clip", "Loop this clip"),
        ("where is my song saved", "Show where"),
        ("mute everything else", "Hear only"),
        ("microphone", "Add an audio track"),
        ("midi keyboard not working", "Setup"),
        ("use my own sample", "Import audio"),
        ("make it sound like a church", "Add Reverb"),
        ("zoom in", "Zoom in"),
        ("muddy", "Add Parametric EQ"),
        ("remove the first bar", "Take out the first bar"),
        ("too much echo", "Sound and effects"),
        ("cut out a mistake", "Change a recording"),
        ("add bass", "New track: Bass"),
        ("add hi hats", "Add a drum track"),
        ("what key is this", "Tempo, key"),
        ("change instrument", "Find a sound"),
        ("tune my guitar", "Add Tuner"),
        ("slow down without changing pitch", "Slower"),
        ("make it professional", "Make the whole song sound finished"),
        ("master", "Make the whole song sound finished"),
        ("cpu", "Freeze"),
        ("how do i start", "First steps"),
        ("bass is too quiet", "Louder: turn Bass"),
    ] {
        let found = prismo_daw::ui::palette::matches(&app, asked);
        let top: Vec<String> = found.iter().take(3).map(|f| f.0.clone()).collect();
        if !top.iter().any(|n| n.starts_with(want)) {
            lost.push(format!("{asked:?} wants {want:?}: {top:?}"));
        }
    }
    assert!(lost.is_empty(), "{} not found:\n{}", lost.len(), lost.join("\n"));
    // and what isn't there to do may be the name of a sound
    let m = prismo_daw::ui::palette::matches(&app, "zither").iter().find(|m| m.0.contains("Browse")).unwrap().2.clone();
    let _ = app.update(m);
    assert_eq!((app.tab, app.browse_query.as_str()), (prismo_daw::ui::Tab::Browse, "zither"));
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

/// Having a knob move by itself says so, shows it on the knob, and is in plain words.
#[test]
fn a_knob_that_moves_by_itself_says_so() {
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::OpenTrack(t));
    let cut = prismo_daw::model::Target::Instrument { id: "f1_cutoff".into() };
    let _ = app.update(Message::ModRoute(t, cut));
    assert!(app.status.starts_with("Brightness moves by itself"), "{}", app.status);
    shot(&app, "moves-itself");
    drive(&mut app, |ui| {
        for w in ["Motion", "Motion 1", "What it moves, and how far"] {
            ui.find(w).unwrap_or_else(|_| panic!("no {w}"));
        }
        for w in ["LFO 1", "Sine", "Phase"] {
            assert!(ui.find(w).is_err(), "{w}");
        }
    });
}

/// A control that follows a line says so when it's turned by hand, and the line can be seen.
#[test]
fn a_drawn_control_says_why_it_wont_turn() {
    use prismo_daw::model::Target;
    let mut app = App::new(Set::demo(), None, false);
    let last = app.set.tracks.iter().rposition(|t| t.kind == Kind::Instrument).unwrap();
    let t = app.set.tracks[last].id;
    let _ = app.update(Message::Volume(t, -8.0));
    let _ = app.update(Message::Released);
    assert!(!app.status.contains("line"), "{}", app.status);
    let _ = app.update(Message::Automate(t, Target::Volume));
    assert!(app.status.contains("draw a line"), "{}", app.status);
    let _ = app.update(Message::AddPoint { track: t, target: Target::Volume, beat: 1.0, value: -20.0 });
    let _ = app.update(Message::Volume(t, -3.0));
    let _ = app.update(Message::Released);
    assert!(app.status.starts_with("Volume follows its line"), "{}", app.status);
    shot(&app, "follows-line");
    // let go of, it turns
    drive(&mut app, |ui| {
        ui.click("On").unwrap();
    });
    app.status.clear();
    let _ = app.update(Message::Volume(t, -5.0));
    assert_eq!(app.status, "");
}

/// Playing a track that can't be heard says why.
#[test]
fn playing_a_muted_track_says_so() {
    use prismo_daw::ui::piano::Press;
    let mut app = App::new(Set::demo(), None, false);
    let (pad, bass) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::TogglePiano);
    let play = |app: &mut App| {
        app.status.clear();
        let _ = app.update(Message::Piano(Press::Note(0, true)));
        let _ = app.update(Message::Piano(Press::Note(0, false)));
        app.status.clone()
    };
    assert_eq!(play(&mut app), "");
    let _ = app.update(Message::Mute(pad));
    assert_eq!(play(&mut app), "Pad is muted, so what you play is silent");
    let _ = app.update(Message::Mute(pad));
    let _ = app.update(Message::Solo(bass));
    assert_eq!(play(&mut app), "Only Bass is heard, so what you play is silent");
    let _ = app.update(Message::HearAll);
    assert_eq!(play(&mut app), "");
    // and on a keyboard that's plugged in
    let keyboard = |app: &mut App| {
        app.status.clear();
        let _ = app.update(Message::MidiIn([0x90, 60, 100]));
        app.status.clone()
    };
    assert_eq!(keyboard(&mut app), "");
    let _ = app.update(Message::Mute(pad));
    assert_eq!(keyboard(&mut app), "Pad is muted, so what you play is silent");
    // (it goes to the one with Rec lit, whichever's chosen)
    let _ = app.update(Message::Arm(bass));
    assert_eq!(keyboard(&mut app), "");
    let _ = app.update(Message::Mute(bass));
    assert_eq!(keyboard(&mut app), "Bass is muted, so what you play is silent");
    let _ = app.update(Message::Arm(bass));
    let _ = app.update(Message::AddTrack(Kind::Audio, prismo_daw::model::Instrument::kit()));
    assert!(keyboard(&mut app).contains("nowhere to go"), "{}", app.status);
}

/// The export box says what wouldn't be in the file, while there's time to do something about it.
#[test]
fn exporting_says_what_is_left_out() {
    let mut app = App::new(Set::demo(), None, false);
    let (bass, drums) = (app.set.tracks[1].id, app.set.tracks[2].id);
    let _ = app.update(Message::Mute(drums));
    let _ = app.update(Message::ExportOpen);
    drive(&mut app, |ui| {
        ui.find("Left out, being muted: Drums").unwrap();
    });
    let _ = app.update(Message::Solo(bass));
    shot(&app, "exporting-solo");
    drive(&mut app, |ui| {
        ui.find("Only Bass is heard, and it'd be the same in the file.").unwrap();
        ui.click("Hear all").unwrap();
    });
    assert!(app.export.is_some() && app.hushed().is_none());
    // one that's too loud to fit says so
    let _ = app.update(Message::Bounced(Ok(("/tmp/song.wav".into(), true))));
    assert!(app.status.contains("too loud") && app.just_made(), "{}", app.status);
}

/// Every track to a file of its own, from choosing the folder on.
#[test]
fn tracks_to_files() {
    let dir = std::env::temp_dir().join(format!("prismo-stems-{}", std::process::id()));
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::ExportOpen);
    let _ = app.update(Message::StemsTo(None));
    assert!(app.export.is_some() && app.status.is_empty(), "called off, nothing's changed");
    let _ = app.update(Message::StemsTo(Some(dir.clone())));
    assert!(app.export.is_none() && app.status.ends_with('\u{2026}'));
    let drums = app.set.tracks[2].id;
    let _ = app.update(Message::Mute(drums));
    let _ = app.update(Message::StemsDone(Ok((dir, 3, Some(4.2)))));
    assert!(app.status.starts_with("Exported 3 tracks") && app.just_made(), "{}", app.status);
    assert!(app.status.contains("4.2 dB quieter") && app.status.contains("left out"), "{}", app.status);
    for t in app.set.tracks.iter().map(|t| t.id).collect::<Vec<_>>() {
        if t != drums {
            let _ = app.update(Message::Mute(t));
        }
    }
    let _ = app.update(Message::ExportStems);
    assert!(app.status.contains("every track is muted"), "{}", app.status);
}

/// However much there is to say, the buttons along the bottom are all there.
#[test]
fn the_bottom_bar_fits() {
    for w in [1100.0, 1280.0, 1440.0, 1512.0, 1728.0] {
        let size = iced::Size::new(w, 800.0);
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::Resized(size));
        let _ = app.update(Message::Solo(app.set.tracks[1].id));
        let _ = app.update(Message::PunchSet(true));
        let _ = app.update(Message::AutoSet(prismo_daw::ui::AutoMode::Touch));
        app.status =
            "Something long to say about what's just been done, and what to do about it if it wasn't what you \
                      meant to do, which goes on for longer than anyone would want it to"
                .into();
        // the message can be read, too
        {
            let mut ui = Simulator::with_size(settings(), size, app.view());
            let said = ui.find(app.status.as_str()).unwrap().bounds();
            assert!(said.width > 150.0, "{w}: {said:?}");
            ui.click("Only Bass is heard. Hear all").unwrap();
            assert!(ui.into_messages().any(|m| matches!(m, Message::HearAll)));
        }
        app.status.clear();
        for (b, want) in [
            ("Only Bass is heard. Hear all", "HearAll"),
            ("Records in the loop", "TogglePunch"),
            ("Records knobs", "AutoSet(Read)"),
            ("No sound. Fix it", ""),
            ("Hide", "TogglePanel"),
        ] {
            let mut ui = Simulator::with_size(settings(), size, app.view());
            let at = ui.find(b).unwrap_or_else(|_| panic!("no {b} at {w}")).bounds();
            assert!(at.x + at.width <= w, "{b} at {w}: {at:?}");
            ui.click(b).unwrap_or_else(|_| panic!("{b} can't be pressed at {w}"));
            let m: Vec<String> = ui.into_messages().map(|m| format!("{m:?}")).collect();
            assert!(m.iter().any(|m| m.starts_with(want)), "{b} at {w}: {m:?}");
        }
    }
}

/// A double click may be a slow one. And what's just been made isn't deleted by taking hold of it.
#[test]
fn slow_double_clicks_count() {
    let twice = |app: &mut App, p: Point, wait: u64| {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        click(&mut ui, p);
        std::thread::sleep(std::time::Duration::from_millis(wait));
        click(&mut ui, p);
        for m in ui.into_messages().collect::<Vec<_>>() {
            let _ = app.update(m);
        }
    };
    let clip = Point::new(500.0, row_y(1));
    for (wait, opens) in [(380, true), (650, false)] {
        let mut app = App::new(Set::demo(), None, false);
        twice(&mut app, clip, wait);
        assert_eq!(app.open.is_some(), opens, "{wait} ms apart");
    }
    // a name
    let mut app = App::new(Set::demo(), None, false);
    twice(&mut app, Point::new(40.0, row_y(1) - 22.0), 380);
    assert_eq!(app.renaming, Some(app.set.tracks[1].id));
    // a note that's made and pressed again is still there
    let mut app = App::new(Set::demo(), None, false);
    let keys = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::OpenClip(keys));
    let n = app.set.clip(keys).unwrap().1.notes.len();
    let empty = Point::new(1300.0, PANEL_TOP + 60.0);
    drive(&mut app, |ui| click(ui, empty));
    assert_eq!(app.set.clip(keys).unwrap().1.notes.len(), n + 1);
    drive(&mut app, |ui| click(ui, empty));
    assert_eq!(app.set.clip(keys).unwrap().1.notes.len(), n + 1);
}

/// However short a note or a clip is, there's some of it to move it by, and some to stretch it by.
#[test]
fn short_things_can_be_moved() {
    let mut app = App::new(Set::demo(), None, false);
    let keys = app.set.tracks[3].clips[0].id;
    let key = app.set.clip(keys).unwrap().1.notes[0].key;
    // one short note in a long clip: a few points wide
    {
        let c = app.set.clip_mut(keys).unwrap();
        c.length = 64.0;
        c.notes.truncate(1);
        (c.notes[0].start, c.notes[0].length) = (8.0, 0.25);
    }
    let _ = app.update(Message::OpenClip(keys));
    let px = (SIZE.width - 72.0) / 64.0;
    let y = PANEL_TOP + 33.0 + (app.top as f32 - key as f32 + 0.5) * 14.0;
    let at = |b: f32| Point::new(72.0 + b * px, y);
    assert!(0.25 * px < 7.0, "narrower than an edge used to be");
    drive(&mut app, |ui| drag(ui, at(8.05), at(12.05)));
    let n = app.set.clip(keys).unwrap().1.notes[0].clone();
    assert_eq!((n.start, n.length), (12.0, 0.25), "it's moved, not stretched");
    drive(&mut app, |ui| drag(ui, at(12.23), at(14.23)));
    let n = app.set.clip(keys).unwrap().1.notes[0].clone();
    assert!(n.start == 12.0 && n.length > 1.5, "and by its end, it's stretched: {n:?}");
}

/// A track's dragged up or down by its header, as one step; and a click only picks it.
#[test]
fn tracks_are_dragged_into_place() {
    let mut app = App::new(Set::demo(), None, false);
    let was = app.set.clone();
    let names = |app: &App| app.set.tracks.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    let head = |lane: usize| Point::new(60.0, row_y(lane) - 22.0);
    let press_at = |app: &mut App, p: Point| drive(app, |ui| press(ui, p));
    let over = |app: &mut App, p: Point| {
        drive(app, |ui| {
            ui.point_at(p);
            ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: p })]);
        })
    };
    // a click
    press_at(&mut app, head(1));
    drive(&mut app, |ui| release(ui, head(1)));
    assert!(app.set == was && app.carry.is_none() && app.track == Some(was.tracks[1].id));
    // the first, down to the third
    press_at(&mut app, head(0));
    over(&mut app, head(1));
    over(&mut app, head(2));
    shot(&app, "track-carried");
    drive(&mut app, |ui| release(ui, head(2)));
    assert_eq!(names(&app), ["Bass", "Drums", "Pad", "Keys"]);
    assert!(app.carry.is_none() && app.status.starts_with("Moved"), "{}", app.status);
    // over the master, it's the last of the tracks
    press_at(&mut app, head(0));
    over(&mut app, head(4));
    drive(&mut app, |ui| release(ui, head(4)));
    assert_eq!(names(&app), ["Drums", "Pad", "Keys", "Bass"]);
    let _ = app.update(Message::Undo);
    assert_eq!(names(&app), ["Bass", "Drums", "Pad", "Keys"]);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was, "one step");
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
    // taken hold of by its name
    let _ = app.update(Message::BrowseQuery("trap".into()));
    let i = prismo_daw::patterns::ALL.iter().position(|p| p.name == "Trap").unwrap();
    drive(&mut app, |ui| {
        let p = ui.find("Trap").unwrap().bounds();
        press(ui, Point::new(p.x + 10.0, p.center_y()));
    });
    assert_eq!(app.holding, Some(Hear::Pattern(i)));
    // a beat, on the drums, further on
    let p = at(2, 33.0, &app);
    let_go(&mut app, p);
    let drums = &app.set.tracks[2];
    assert!(
        drums.clips.len() == 2 && drums.clips[1].start == 32.0,
        "{:?}",
        drums.clips.iter().map(|c| c.start).collect::<Vec<_>>()
    );
    // a sound, on a track: it plays that now; under them all, it has a track of its own
    let _ = app.update(Message::PickUp(Hear::Sound("Keys · Church organ".into())));
    let p = at(0, 2.0, &app);
    let_go(&mut app, p);
    assert_eq!(app.set.tracks[0].instrument.label(), "Keys · Church organ");
    let _ = app.update(Message::PickUp(Hear::Sound("Real · Marimba".into())));
    let n = app.set.tracks.len();
    let p = Point::new(700.0, row_y(4) + 60.0);
    let_go(&mut app, p);
    assert_eq!((app.set.tracks.len(), app.set.tracks[n].instrument.label().as_str()), (n + 1, "Real · Marimba"));
    // a bass line on nothing gets a track, though there's a bass already
    let line = prismo_daw::patterns::ALL.iter().position(|p| p.name == "Walking").unwrap();
    let _ = app.update(Message::PickUp(Hear::Pattern(line)));
    let _ = app.update(Message::DropOn(None, 4.0));
    assert_eq!(app.set.tracks.len(), n + 2);
    // a beat isn't for a pad: it gets its own drums, where it was let go
    let pad = app.set.tracks[0].clone();
    let _ = app.update(Message::PickUp(Hear::Pattern(i)));
    let p = at(0, 17.0, &app);
    let_go(&mut app, p);
    assert_eq!(app.set.tracks[0], pad);
    assert_eq!((app.set.tracks.len(), app.set.tracks[n + 2].clips[0].start), (n + 3, 16.0));
    // a recording goes where it was let go, whatever's clicked while it loads; one that can't be
    // read doesn't leave its place to the next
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
    // let go of nowhere, it says how
    let _ = app.update(Message::PickUp(Hear::Pattern(i)));
    let was = app.set.clone();
    let _ = app.update(Message::TrackDrop);
    assert!(app.holding.is_none() && app.set == was && app.status.contains("drag it up"), "{}", app.status);
}

/// And onto the squares of the grid.
#[test]
fn sounds_are_dragged_into_the_grid() {
    use prismo_daw::{preview::Hear, ui::View};
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Browse));
    let beat = |name: &str| Hear::Pattern(prismo_daw::patterns::ALL.iter().position(|p| p.name == name).unwrap());
    let put = |app: &mut App, what: Hear, p: Point| {
        let _ = app.update(Message::PickUp(what));
        drive(app, |ui| release(ui, p));
        assert!(app.holding.is_none());
    };
    let row_of = |app: &App, t: usize, name: &str| {
        let slot = app.set.tracks[t].slots.iter().find(|s| s.clip.name == name)?;
        app.set.scenes.iter().position(|x| x.id == slot.scene)
    };
    let song = app.set.tracks[2].clips.clone();
    put(&mut app, beat("Trap"), square(2, 3, false));
    assert_eq!(row_of(&app, 2, "Trap"), Some(3));
    assert!(app.tab == prismo_daw::ui::Tab::Browse, "still there to drag the next from");
    assert_eq!(app.set.tracks[2].clips, song, "the song itself is as it was");
    // a full square keeps what it has
    put(&mut app, beat("Funk"), square(2, 3, false));
    assert_eq!((row_of(&app, 2, "Trap"), row_of(&app, 2, "Funk")), (Some(3), Some(0)));
    // over a track that can't play it, or none: a new track, in that row
    put(&mut app, beat("Reggaeton"), square(0, 2, false));
    assert_eq!((app.set.tracks.len(), row_of(&app, 4, "Reggaeton")), (5, Some(2)));
    put(&mut app, beat("Trap"), Point::new(1150.0, square(0, 1, false).y));
    assert_eq!((app.set.tracks.len(), row_of(&app, 5, "Trap")), (6, Some(1)));
    // a sound changes what the track plays
    let _ = app.update(Message::Undo);
    put(&mut app, Hear::Sound("Keys · Church organ".into()), square(0, 4, false));
    assert_eq!(app.set.tracks[0].instrument.label(), "Keys · Church organ");
    // the next thing added isn't sent to that row
    let _ = app.update(Message::PickUp(beat("Half-time")));
    let _ = app.update(Message::TrackDrop);
    assert!(app.status.contains("drag it up"), "{}", app.status);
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
    // onto the grid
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

/// A sound and the effects to add to it are both in sight, however small the window is.
#[test]
fn effects_to_add_are_in_sight() {
    for w in [1100.0, 1120.0, 1150.0, 1200.0, 1480.0] {
        let size = iced::Size::new(w, 700.0);
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::Resized(size));
        let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Devices));
        let mut ui = Simulator::with_size(settings(), size, app.view());
        let b = ui.find("All effects").unwrap().bounds();
        assert!(b.x + b.width + 30.0 <= w, "{w}: {b:?}");
        // and with an effect, where there's nearly the room for it
        drop(ui);
        if w == 1480.0 {
            let _ = app.update(Message::AddDevice(app.set.tracks[0].id, "delay".into()));
            let mut ui = Simulator::with_size(settings(), size, app.view());
            let b = ui.find("Save this set").unwrap().bounds();
            assert!(b.x + b.width + 30.0 <= w, "with one: {b:?}");
        }
    }
}

/// In the mixer too, by their names; and a name that's only clicked opens its track.
#[test]
fn tracks_are_dragged_along_the_mixer() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(prismo_daw::ui::View::Mixer));
    app.panel = false;
    let was = app.set.clone();
    let names = |app: &App| app.set.tracks.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    let mut at = std::collections::HashMap::new();
    drive(&mut app, |ui| {
        for n in ["Pad", "Bass", "Drums", "Keys"] {
            at.insert(n, ui.find(n).unwrap().bounds().center());
        }
    });
    let m = drive(&mut app, |ui| click(ui, at["Drums"]));
    assert!(matches!(m[..], [Message::TrackHold(_), Message::OpenTrack(_)]), "{m:?}");
    assert!(app.set == was && app.panel && app.track == Some(was.tracks[2].id) && app.carry.is_none());
    drive(&mut app, |ui| press(ui, at["Pad"]));
    for n in ["Bass", "Drums"] {
        drive(&mut app, |ui| {
            ui.point_at(at[n]);
            ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: at[n] })]);
        });
    }
    shot(&app, "strip-carried");
    drive(&mut app, |ui| release(ui, at["Drums"]));
    assert_eq!(names(&app), ["Bass", "Drums", "Pad", "Keys"]);
    assert!(app.carry.is_none() && app.status.starts_with("Moved"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was, "one step");
}

/// Whatever's let go of from Browse, one Undo has it all back.
#[test]
fn a_drop_is_one_step() {
    use prismo_daw::{preview::Hear, ui::View};
    let sound = std::sync::Arc::new(prismo_daw::pool::Audio::new(vec![0.1; 96000]));
    for view in [View::Arrange, View::Clips] {
        for what in [Hear::Sound("Real · Marimba".into()), Hear::Pattern(0), Hear::File("words.wav".into())] {
            for on in [Some(0), Some(2), None] {
                let mut app = App::new(Set::demo(), None, false);
                let _ = app.update(Message::SetView(view));
                let was = app.set.clone();
                let on = on.map(|i: usize| app.set.tracks[i].id);
                let _ = app.update(Message::PickUp(what.clone()));
                let _ =
                    app.update(if view == View::Clips { Message::DropIn(on, 3) } else { Message::DropOn(on, 20.0) });
                if matches!(what, Hear::File(_)) {
                    let _ = app.update(Message::AudioLoaded(vec![("words.wav".into(), Ok(sound.clone()))]));
                }
                assert_ne!(app.set, was, "{view:?} {what:?} {on:?}");
                let _ = app.update(Message::Undo);
                assert!(app.set == was, "{view:?} {what:?} {on:?}: more than one step");
            }
        }
    }
}

/// Groups are like folders: tracks are dragged in and out, and one takes its own along.
#[test]
fn tracks_are_dragged_into_a_group() {
    let mut app = App::new(Set::demo(), None, false);
    let list = |app: &App| {
        let one =
            |t: &prismo_daw::model::Track| if t.output.is_some() { format!("({})", t.name) } else { t.name.clone() };
        app.set.tracks.iter().map(one).collect::<Vec<_>>().join(" ")
    };
    let carry = |app: &mut App, from: usize, to: &[usize]| {
        // (by the name: the buttons are to its right)
        let head = |lane: usize| Point::new(70.0, row_y(lane) - 22.0);
        drive(app, |ui| press(ui, head(from)));
        for l in to {
            drive(app, |ui| {
                ui.point_at(head(*l));
                ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position: head(*l) })]);
            });
        }
        let last = head(*to.last().unwrap());
        drive(app, |ui| release(ui, last));
    };
    // a new group's where the chosen track was, with it inside
    let _ = app.update(Message::SelectTrack(app.set.tracks[1].id));
    let _ = app.update(Message::AddTrack(Kind::Group, Instrument::kit()));
    assert_eq!(list(&app), "Pad Group (Bass) Drums Keys");
    let was = app.set.clone();
    carry(&mut app, 3, &[2]);
    assert_eq!(list(&app), "Pad Group (Drums) (Bass) Keys");
    assert!(app.status.starts_with("Moved into Group"), "{}", app.status);
    shot(&app, "grouped");
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was, "one step");
    // the group itself, with what's in it, to the top
    carry(&mut app, 1, &[0]);
    assert_eq!(list(&app), "Group (Bass) Pad Drums Keys");
    // the first in it, out over the top
    carry(&mut app, 1, &[0]);
    assert_eq!(list(&app), "Bass Group Pad Drums Keys");
    // in by the list of where it goes, and the group deleted from round it
    let (bass, group) = (app.set.tracks[0].id, app.set.tracks[1].id);
    let _ = app.update(Message::Output(app.set.tracks[4].id, "Group".into()));
    let _ = app.update(Message::Output(bass, "Group".into()));
    assert_eq!(list(&app), "Group (Keys) (Bass) Pad Drums");
    let _ = app.update(Message::MoveTrack(bass, 1));
    assert_eq!(list(&app), "Group (Keys) Pad Bass Drums");
    let _ = app.update(Message::RemoveTrack(group));
    assert_eq!(list(&app), "Keys Pad Bass Drums");
    assert!(app.status.contains("not the tracks in it"), "{}", app.status);
}

/// A group that's silent is why what's in it is, and one that's folded away isn't holding what's chosen.
#[test]
fn a_silent_group_is_the_reason() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let _ = app.update(Message::AddTrack(Kind::Group, Instrument::kit()));
    let g = app.set.tracks[0].id;
    for t in app.set.tracks.iter().skip(2).map(|t| t.id).collect::<Vec<_>>() {
        let _ = app.update(Message::Output(t, "Group".into()));
    }
    assert_eq!(app.hushed(), None);
    let _ = app.update(Message::Mute(g));
    assert_eq!(app.hushed().as_deref(), Some("Every track is muted"));
    let _ = app.update(Message::HearAll);
    assert!(app.hushed().is_none() && !app.set.track(g).unwrap().mute);
    let _ = app.update(Message::Volume(g, -60.0));
    assert_eq!(app.hushed().as_deref(), Some("Every track is turned all the way down"));
    let _ = app.update(Message::HearAll);
    assert_eq!(app.hushed(), None);
    let pad = app.set.tracks[1].id;
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::Fold(g));
    assert_eq!(app.track, Some(g));
}

/// A track frozen sounds as it did, is beside what it was made from, and is one step to undo.
#[test]
fn freezing_keeps_the_sound() {
    use iced_test::futures::futures::StreamExt;
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SelectTrack(app.set.tracks[1].id));
    let _ = app.update(Message::AddTrack(Kind::Group, Instrument::kit()));
    let bass = app.set.tracks[2].id;
    let loud = |app: &App| -> Vec<f32> {
        let mut s = app.set.clone();
        s.looping = false;
        prismo_daw::audio::bounce(&s, &app.pool, app.rate, 0.0)
    };
    let before = loud(&app);
    // (an audio track that's chosen has nothing to do with it)
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let audio = app.set.tracks.last().unwrap().clone();
    let was = app.set.clone();
    let mut next = vec![Message::Freeze(bass)];
    while let Some(m) = next.pop() {
        let task = app.update(m);
        if let Some(s) = iced_test::runtime::task::into_stream(task) {
            let all: Vec<_> = iced_test::futures::futures::executor::block_on(s.collect());
            for a in all.into_iter().rev() {
                if let iced_test::runtime::Action::Output(m) = a {
                    next.push(m);
                }
            }
        }
    }
    let names: Vec<_> = app.set.tracks.iter().map(|t| (t.name.as_str(), t.mute, t.output.is_some())).collect();
    assert_eq!(
        names[..4],
        [("Pad", false, false), ("Group", false, false), ("Bass", true, true), ("Bass (frozen)", false, false)]
    );
    assert!(app.status.starts_with("Bass is a recording now"), "{}", app.status);
    let after = loud(&app);
    let n = before.len().min(after.len());
    let far = before[..n].iter().zip(&after[..n]).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    let peak = before.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert_eq!(app.set.track(audio.id), Some(&audio));
    assert!(far < peak * 0.05, "{far} of {peak}");
    let mut steps = 0;
    while app.set != was && steps < 5 {
        let _ = app.update(Message::Undo);
        steps += 1;
    }
    assert_eq!(steps, 1);
}

/// A track's deleted with its layers, which would be silent without it.
#[test]
fn layers_go_with_their_track() {
    let mut app = App::new(Set::demo(), None, false);
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::AddLayer(bass));
    let layer = app.set.tracks[2].id;
    let was = app.set.clone();
    let _ = app.update(Message::Mute(bass));
    assert!(app.set.muted(layer));
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::TrackHold(layer));
    let _ = app.update(Message::TrackOver(app.set.tracks[0].id));
    assert!(app.status.contains("stays under it") && app.set == was, "{}", app.status);
    let _ = app.update(Message::TrackDrop);
    let _ = app.update(Message::RemoveTrack(bass));
    assert!(app.set.tracks.len() == 3 && app.status.starts_with("Deleted Bass and its layer"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
    let _ = app.update(Message::RemoveTrack(layer));
    assert!(app.set.tracks.len() == 4 && app.set.track(bass).is_some());
}

/// A synth's effects have knobs called what they are, and what moves what is a line each.
#[test]
fn a_synths_insides_are_named() {
    use prismo_daw::ui::Tab;
    let mut app = App::new(Set::demo(), None, false);
    let t = app.set.tracks[0].id;
    let _ = app.update(Message::SelectTrack(t));
    let _ = app.update(Message::SetTab(Tab::Devices));
    let at = |app: &App, id: &str| app.set.tracks[0].instrument.at(id, -1.0);
    // an effect that's off shows only what it could be
    let free = (1..=12).find(|n| at(&app, &format!("fx{n}_type")) <= 0.0).unwrap();
    let _ = app.update(Message::InstGroup(format!("Effect {free}")));
    let said = |app: &App| prismo_daw::ui::tips::plain_group(&app.set.tracks[0].instrument, &format!("Effect {free}"));
    assert_eq!(said(&app), format!("Effect {free} (off)"));
    let was = app.set.clone();
    let _ = app.update(Message::Once(Box::new(Message::InstParam(t, format!("fx{free}_type"), 2.0))));
    assert_eq!(said(&app), format!("Effect {free}: Delay"));
    shot(&app, "inside-effect");
    let first = |app: &App| prismo_daw::devices::instead_inside(&app.set.tracks[0].instrument, &format!("fx{free}_a"));
    assert_eq!(first(&app).as_deref(), Some("1/8D"));
    // it starts where a delay does, and is one step to undo
    assert!(
        (at(&app, &format!("fx{free}_d")) - 0.35).abs() < 0.01
            || (at(&app, &format!("fx{free}_c")) - 0.35).abs() < 0.01
    );
    let to = prismo_daw::model::Target::Instrument { id: format!("fx{free}_a") };
    assert_eq!(timeline::target_name(&app.set, t, &to), "Delay · Time left");
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
    // moved by something: some, rather than none; and gone, it's all gone
    let _ = app.update(Message::InstGroup("Modulation".into()));
    let n = (1..=64).find(|n| at(&app, &format!("mod{n}_source")) <= 0.0).unwrap();
    let once = |id: String, v: f32| Message::Once(Box::new(Message::InstParam(t, id, v)));
    let _ = app.update(once(format!("mod{n}_source"), 4.0));
    let _ = app.update(once(format!("mod{n}_dest"), 17.0));
    assert!(at(&app, &format!("mod{n}_amount")) > 0.2);
    shot(&app, "what-moves-what");
    let _ = app.update(once(format!("mod{n}_source"), 0.0));
    assert!(at(&app, &format!("mod{n}_amount")) == 0.0 && at(&app, &format!("mod{n}_dest")) == 0.0);
}

/// The effects inside a synth are numbered as the ones a track can have are: the names are the right ones.
#[test]
fn effects_inside_are_the_same_ones() {
    let mut i = Instrument::prism(None);
    let kinds = prismo_daw::params::instrument(&i).iter().find(|p| p.id == "fx1_type").unwrap().choices.clone();
    let mut pairs = vec![];
    for (n, name) in kinds.iter().enumerate().skip(1) {
        i.set_value("fx1_type", n as f32);
        let d = prismo_daw::devices::inside(&i, 1).unwrap_or_else(|| panic!("no {name}"));
        // (one's shorter than the other, here and there)
        let start = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphabetic()).take(2).collect::<String>();
        let same =
            start(name) == start(d.name) || matches!((name.as_str(), d.name), ("Comp", "Glue") | ("EQ", "Two-band EQ"));
        pairs.push(format!("{name} = {}", d.name));
        assert!(same, "{pairs:?}");
    }
    assert_eq!(pairs.len(), 15, "{pairs:?}");
}

/// The drum grid has the main drums, at a size to click; the rest come when asked for, or once used.
#[test]
fn the_main_drums_first() {
    let mut app = App::new(Set::demo(), None, false);
    let drums = app.set.tracks[2].clips[0].id;
    let _ = app.update(Message::OpenClip(drums));
    shot(&app, "main-drums");
    // the second row's the snare's, and nowhere near as thin as with all sixteen
    let at = |app: &App, row: usize, of: usize| {
        let _ = app;
        let tall = ((SIZE.height - 28.0 - 32.0 - (PANEL_TOP + 35.0 + 16.0)) / of as f32).min(32.0);
        assert!(tall > 15.0 || of == 16, "{tall}");
        Point::new(10.0 + 110.0 + 20.0, PANEL_TOP + 35.0 + 16.0 + tall * (row as f32 + 0.5))
    };
    let key = |m: &[Message]| match m {
        [Message::GridPaint { key, .. }, ..] => *key,
        m => panic!("{m:?}"),
    };
    let m = drive(&mut app, |ui| click(ui, at(&App::new(Set::demo(), None, false), 1, 8)));
    assert_eq!(key(&m), 38, "the snare");
    drive(&mut app, |ui| {
        ui.click("All 16 drums").unwrap();
    });
    assert!(app.all_drums);
    shot(&app, "all-drums");
    // one that's been used stays, with the others put away, and while it's being taken out again
    let rim = 37;
    let _ = app.update(Message::GridPaint { key: rim, from: 0.0, to: 0.0, step: 0.25, on: true });
    let _ = app.update(Message::AllDrums(false));
    drive(&mut app, |ui| assert!(ui.find("All 16 drums").is_ok()));
    let m = drive(&mut app, |ui| click(ui, at(&App::new(Set::demo(), None, false), 1, 9)));
    assert_eq!(key(&m), rim);
    let m = drive(&mut app, |ui| click(ui, at(&App::new(Set::demo(), None, false), 1, 9)));
    assert_eq!(key(&m), rim, "still there");
}

/// Once the first steps are done there's somewhere to go from there, each a press away.
#[test]
fn what_to_do_next() {
    use prismo_daw::ui::{Tab, View};
    let done = || {
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::FirstSteps(true));
        app.steps.as_mut().unwrap().done.fill(true);
        app
    };
    let press = |name: &str| {
        let mut app = done();
        drive(&mut app, |ui| {
            ui.click(name).unwrap();
        });
        app
    };
    shot(&done(), "what-next");
    let app = press("Add a tune");
    assert!(app.panel && app.tab == Tab::Browse && app.browse_shelf == "Beats & tunes");
    let app = press("Sing over it");
    let t = app.set.track(app.track.unwrap()).unwrap();
    assert!(t.kind == Kind::Audio && app.status.contains("red button"), "{}", app.status);
    assert!(press("Balance it").view == View::Mixer && press("Share it").export.is_some());
}

/// A recording's takes are in sight as it's opened, and what's been done to one goes for the next.
#[test]
fn takes_of_a_recording() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let t = app.track.unwrap();
    let id = app.set.new_id();
    app.set.sounds.push(prismo_daw::model::Sound { id, name: "Voice".into(), path: "v.wav".into() });
    let x: Vec<f32> = (0..48000 * 2 * 22).map(|i| (i as f32 * 0.01).sin() * 0.3).collect();
    app.pool.sounds.insert(id, std::sync::Arc::new(prismo_daw::pool::Audio::new(x)));
    let c = prismo_daw::edit::lay_recording(&mut app.set, t, id, 0.0, 21.0, 0.0).unwrap();
    let _ = app.update(Message::OpenClip(c));
    shot(&app, "voice-all");
    for size in [SIZE, iced::Size::new(1100.0, 700.0)] {
        let _ = app.update(Message::Resized(size));
        let mut ui = Simulator::with_size(settings(), size, app.view());
        let b = ui.find("Take 1").unwrap().bounds();
        assert!(b.y + b.height < size.height - 60.0, "{size:?}: {b:?}");
    }
    let part = |app: &App| app.set.clip(c).unwrap().1.audio.clone().unwrap();
    let was = part(&app);
    let _ = app.update(Message::ClipGain(-6.0));
    let _ = app.update(Message::Released);
    drive(&mut app, |ui| {
        ui.click("Take 1").unwrap();
    });
    assert!(part(&app).offset != was.offset && part(&app).gain == -6.0);
    assert!(app.status.starts_with("Take 1 plays now"), "{}", app.status);
    // dragged across the wave, one bar of it is another's, and that's the piece that's chosen
    let y = {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.find("Which take plays").unwrap().bounds().y + 80.0
    };
    let (from, to) = (iced::Point::new(12.0 + 364.0, y), iced::Point::new(12.0 + 728.0, y));
    drive(&mut app, |ui| {
        use iced::mouse::{Button, Event as M};
        ui.point_at(from);
        ui.simulate([iced::Event::Mouse(M::ButtonPressed(Button::Left))]);
        ui.point_at(to);
        ui.simulate([
            iced::Event::Mouse(M::CursorMoved { position: to }),
            iced::Event::Mouse(M::ButtonReleased(Button::Left)),
        ]);
    });
    let over = (app.set.loop_start, app.set.loop_end);
    shot(&app, "voice-part");
    drive(&mut app, |ui| assert!(ui.find("Only in bar 2, use").is_ok()));
    let _ = app.update(Message::CompTake(1));
    assert_eq!((app.set.loop_start, app.set.loop_end), over, "the loop's left alone");
    shot(&app, "voice-pieces");
    let clips = &app.set.track(t).unwrap().clips;
    let mut plays: Vec<_> = clips.iter().map(|c| (c.start, c.playing())).collect();
    plays.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(plays, [(0.0, Some(0)), (4.0, Some(1)), (8.0, Some(0))]);
    let _ = app.update(Message::DeleteSelected);
    let left: Vec<_> = app.set.track(t).unwrap().clips.iter().map(|c| c.start).collect();
    assert_eq!(left, [0.0, 8.0], "Delete is for the piece that's open");
}

/// A song from before, with something backwards in it, is brought up to date as its sounds come
/// in; and the Backwards button turns round what's in the clip.
#[test]
fn backwards() {
    let mut set = Set::demo();
    let t = set.add_track_of("Voice", Kind::Audio, Instrument::kit());
    let id = set.new_id();
    set.sounds.push(prismo_daw::model::Sound { id, name: "Voice".into(), path: "v.wav".into() });
    let c = set.add_clip(t, 0.0, 4.0).unwrap();
    let old = prismo_daw::model::AudioPart { sound: id, offset: 1.0, from_end: true, ..Default::default() };
    set.clip_mut(c).unwrap().audio = Some(old);
    let set = Set::from_json(&set.to_json()).unwrap();
    let mut app = App::new(set, None, false);
    let x = (0..48000 * 2 * 10).map(|i| (i as f32 * 0.01).sin() * i as f32 / 960000.0).collect();
    let _ = app.update(Message::SoundsLoaded(vec![(id, Ok(std::sync::Arc::new(prismo_daw::pool::Audio::new(x))))]));
    let part = |app: &App| app.set.clip(c).unwrap().1.audio.clone().unwrap();
    assert!(part(&app).reverse && !part(&app).from_end && (part(&app).offset - 9.0).abs() < 0.01, "{:?}", part(&app));
    let _ = app.update(Message::OpenClip(c));
    shot(&app, "backwards");
    let secs = 4.0 * 60.0 / app.set.tempo;
    let _ = app.update(Message::ClipReverse);
    assert!(!part(&app).reverse && (part(&app).offset - (9.0 - secs)).abs() < 0.01, "{:?}", part(&app));
}

/// A voice's ready-made effects are there to be tried, one after another, and taken off again.
#[test]
fn a_voice_made_to_sound_better() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let t = app.track.unwrap();
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Devices));
    shot(&app, "ready-made");
    let kinds = |app: &App| app.set.track(t).unwrap().devices.iter().map(|d| d.kind.clone()).collect::<Vec<_>>();
    for (press, has) in [
        ("Clear voice", vec!["eq4", "compressor", "reverb"]),
        ("Voice in a hall", vec!["eq4", "compressor", "hall"]),
        ("None", vec![]),
        ("Voice with echo", vec!["eq4", "compressor", "delay"]),
    ] {
        drive(&mut app, |ui| {
            ui.click(press).unwrap();
        });
        assert_eq!(kinds(&app), has, "{press}");
    }
    shot(&app, "ready-trying");
    // with one more of one's own, it's theirs, and they're out of the way
    let _ = app.update(Message::AddDevice(t, "filter".into()));
    drive(&mut app, |ui| assert!(ui.find("Clear voice").is_err()));
    // the master has its own; instruments have them in a list
    let _ = app.update(Message::SelectTrack(prismo_daw::model::MASTER));
    shot(&app, "ready-master");
    drive(&mut app, |ui| assert!(ui.find("Finished song").is_ok() && ui.find("Clear voice").is_err()));
}

/// Between two others, with all its buttons, an effect's name still has its room.
#[test]
fn effects_names_have_room() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let t = app.track.unwrap();
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Devices));
    let mut bad = vec![];
    for d in prismo_daw::devices::all().iter().filter(|d| !["split", "outside", "looper"].contains(&d.kind)) {
        app.set.track_mut(t).unwrap().devices.clear();
        for kind in ["utility", d.kind, "utility"] {
            app.set.add_device(t, kind);
        }
        let mut ui = Simulator::with_size(settings(), iced::Size::new(3000.0, 940.0), app.view());
        // (where it's cut or wrapped it's taller than a line, or it's hard against the button)
        let long = d.name.chars().count() as f32 * 6.6;
        let b = ui.find(d.name).unwrap().bounds();
        if b.height > 20.0 || b.width < long {
            bad.push(format!("{}: {b:?}", d.name));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A song that's too loud says so while it plays, and one press makes it fit.
#[test]
fn too_loud_is_said_and_put_right() {
    let mut app = App::new(Set::demo(), None, false);
    app.peaked(1.3);
    drive(&mut app, |ui| assert!(ui.find("Too loud, so it crackles. Turn it down").is_err(), "once isn't heard"));
    for peak in [1.2, 0.4, 1.5, 1.1] {
        app.peaked(peak);
    }
    shot(&app, "too-loud");
    let was = app.set.master.volume;
    drive(&mut app, |ui| {
        ui.click("Too loud, so it crackles. Turn it down").unwrap();
    });
    // 1.5 is 3.5 dB over
    let by = was - app.set.master.volume;
    assert!((3.6..=4.6).contains(&by), "{by}");
    assert!(1.5 * 10f32.powf(-by / 20.0) < 1.0);
    drive(&mut app, |ui| assert!(ui.find("Too loud, so it crackles. Turn it down").is_err()));
    // turned down by hand, it's settled as well
    (0..5).for_each(|_| app.peaked(1.4));
    assert!(app.too_loud().is_some());
    let _ = app.update(Message::Volume(prismo_daw::model::MASTER, -20.0));
    assert!(app.too_loud().is_none());
}

/// Tracks added one after another leave room for each other.
#[test]
fn new_tracks_leave_room() {
    let mut app = App::new(prismo_daw::ui::template("beat"), None, false);
    let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(Some("Warm pad"))));
    for t in app.set.tracks.iter().filter(|t| t.kind == Kind::Instrument) {
        assert_eq!(t.volume, prismo_daw::model::ROOM, "{}", t.name);
    }
}

/// From a loop to a song in one press, and back with one Undo.
#[test]
fn a_loop_made_a_song() {
    let mut app = App::new(Set::demo(), None, false);
    let was = app.set.clone();
    let _ = app.update(Message::SetTab(prismo_daw::ui::Tab::Song));
    shot(&app, "loop-song-before");
    drive(&mut app, |ui| {
        ui.click("Make it a song").unwrap();
    });
    assert_eq!(app.set.markers.len(), 6);
    assert!(app.status.starts_with("Your song has 6 parts and lasts 2:17"), "{}", app.status);
    shot(&app, "loop-song-after");
    // it's not a loop any more, so it isn't offered
    drive(&mut app, |ui| assert!(ui.find("Make it a song").is_err()));
    let now = app.set.clone();
    let _ = app.update(Message::MakeSong);
    assert!(app.set == now && app.status.contains("already"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set, was);
}

/// Changing a clip that's there several times offers to change the rest, and only then.
#[test]
fn copies_can_follow() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::MakeSong);
    let beats: Vec<u64> = app.set.tracks[2].clips.iter().map(|c| c.id).collect();
    let _ = app.update(Message::OpenClip(beats[1]));
    drive(&mut app, |ui| assert!(ui.find("Change the other 2 to match").is_err(), "nothing's been changed"));
    let _ = app.update(Message::DeleteNote(0));
    shot(&app, "copies-changed");
    let n = app.set.clip(beats[1]).unwrap().1.notes.len();
    assert_eq!(app.set.clip(beats[0]).unwrap().1.notes.len(), n + 1);
    drive(&mut app, |ui| {
        ui.click("Change the other 2 to match").unwrap();
    });
    assert!(beats.iter().all(|c| app.set.clip(*c).unwrap().1.notes.len() == n));
    assert_eq!(app.status, "The other 2 are the same now");
    drive(&mut app, |ui| assert!(ui.find("Change the other 2 to match").is_err()));
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.clip(beats[0]).unwrap().1.notes.len(), n + 1);
    // off to another clip and back, it's still offered; there, where nothing's changed, it isn't
    let _ = app.update(Message::OpenClip(beats[0]));
    assert!(app.behind_it().is_empty());
    let _ = app.update(Message::OpenClip(beats[1]));
    assert_eq!(app.behind_it(), [beats[0], beats[2]]);
    // one that's been made different since is meant to be
    let _ = app.update(Message::OpenClip(beats[2]));
    (0..3).for_each(|_| drop(app.update(Message::DeleteNote(0))));
    let _ = app.update(Message::OpenClip(beats[1]));
    assert_eq!(app.behind_it(), [beats[0]]);
    drive(&mut app, |ui| {
        ui.click("Change the other one to match").unwrap();
    });
    // and changed once more, the one that followed can follow again
    let _ = app.update(Message::DeleteNote(0));
    assert_eq!(app.behind_it(), [beats[0]]);
}

/// What's offered after the first steps: a song's made of a loop, so not of what is one already.
#[test]
fn what_comes_next() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::FirstSteps(true));
    app.steps.as_mut().unwrap().done.fill(true);
    let at = |app: &App, words: &str| {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.find(words).ok().map(|t| t.bounds().x)
    };
    assert!(at(&app, "Add a tune") < at(&app, "Make it a song"));
    assert!(at(&app, "Make it a song") < at(&app, "Share it"));
    drive(&mut app, |ui| {
        ui.click("Make it a song").unwrap();
    });
    shot(&app, "what-next-song");
    assert!(at(&app, "Make it a song").is_none() && at(&app, "Share it").is_some());
}

/// A tune added to a song that has parts plays all through one, where there's room for it.
#[test]
fn a_tune_fills_a_part() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::MakeSong);
    let tune = prismo_daw::patterns::ALL.iter().position(|p| p.part == prismo_daw::patterns::Part::Melody).unwrap();
    let main = app.set.markers[2].beat;
    let _ = app.update(Message::Seek(main + 5.0));
    let _ = app.update(Message::UsePattern(tune));
    assert!(app.status.contains("over your chords, all through Main"), "{}", app.status);
    shot(&app, "tune-in-part");
    let made = |app: &App| {
        let t = app.set.track(app.track.unwrap()).unwrap();
        t.clips.iter().map(|c| (c.start, c.length)).collect::<Vec<_>>()
    };
    let first = made(&app);
    assert!(first.contains(&(main, 64.0)), "{first:?}");
    // once more, and it's in the next that's free
    let _ = app.update(Message::UsePattern(tune));
    assert!(made(&app).len() == first.len() + 1 && !app.status.contains("through Main."), "{}", app.status);
    // each bar of it's over the chord that's there: A minor, F, G, E minor
    let c = &app.set.track(app.track.unwrap()).unwrap().clips[0];
    for (bar, chord) in [[9, 0, 4], [5, 9, 0], [7, 11, 2], [4, 7, 11]].iter().enumerate() {
        let on = |n: &&prismo_daw::model::Note| (n.start / 4.0) as usize == bar;
        let fit = c.notes.iter().filter(on).filter(|n| chord.contains(&(n.key % 12))).count();
        assert_eq!(fit, c.notes.iter().filter(on).count(), "bar {bar}");
    }
    // a plain loop has no parts: it goes where it did
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::UsePattern(tune));
    assert!(app.status.contains("Double-click it"), "{}", app.status);
}

/// The notes that go with the rest of the song are lit without having to know its key.
#[test]
fn the_songs_key_is_known() {
    let mut app = App::new(Set::demo(), None, false);
    let tune = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::OpenClip(tune));
    assert_eq!(app.key_now(), Some((9, 1)), "A minor");
    shot(&app, "songs-key");
    let hint = "Click to add a note: the coloured rows go with your song. Double-click one to delete it. Drag a box to pick several.";
    drive(&mut app, |ui| assert!(ui.find(hint).is_ok()));
    // up two, all but the tune: that's what it's to go with
    for t in 0..2 {
        app.set.tracks[t].clips[0].notes.iter_mut().for_each(|n| n.key += 2);
    }
    assert_eq!(app.key_now(), Some((11, 1)));
    let _ = app.update(Message::Idea(prismo_daw::edit::Idea::Tune));
    let b_minor = [11, 1, 2, 4, 6, 7, 9];
    assert!(app.set.clip(tune).unwrap().1.notes.iter().all(|n| b_minor.contains(&(n.key % 12))));
    // a scale of one's own starts where the song does; any notes is any notes
    let _ = app.update(Message::ScaleKind("Dorian".into()));
    assert_eq!(app.key_now(), Some((11, 2)));
    let _ = app.update(Message::ScaleKind("Any notes".into()));
    assert_eq!(app.key_now(), None);
    let _ = app.update(Message::ScaleKind("In B minor".into()));
    assert_eq!(app.key_now(), Some((11, 1)));
    // nothing else to go by: nothing's lit
    app.set.tracks.retain(|t| t.clips.iter().any(|c| c.id == tune));
    assert_eq!(app.key_now(), None);
}

/// The keys that go with the song are marked, and said to be; not on drums, nor with no song.
#[test]
fn keys_that_suit_are_marked() {
    let words = "Press the letters. The marked ones suit your song. R records.";
    let said = |app: &App| {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.find(words).is_ok()
    };
    let mut app = App::new(Set::demo(), None, false);
    let (pad, drums) = (app.set.tracks[0].id, app.set.tracks[2].id);
    let _ = app.update(Message::SelectTrack(pad));
    let _ = app.update(Message::TogglePiano);
    // (another key than C's, or they'd be the white ones)
    for t in &mut app.set.tracks {
        t.clips.iter_mut().flat_map(|c| &mut c.notes).for_each(|n| n.key += 2);
    }
    assert!(said(&app));
    shot(&app, "keys-marked");
    let tall = {
        let mut ui = Simulator::with_size(settings(), SIZE, app.view());
        ui.find(words).unwrap().bounds().height
    };
    assert!(tall < 18.0, "on one line: {tall}");
    let _ = app.update(Message::SelectTrack(drums));
    assert!(!said(&app));
    let _ = app.update(Message::SelectTrack(pad));
    app.set.tracks.iter_mut().for_each(|t| t.clips.clear());
    assert!(!said(&app));
    let _ = app.update(Message::TogglePiano);
}

/// Notes recorded with nothing to keep time to get a click, and not otherwise.
#[test]
fn a_click_when_theres_nothing_else() {
    let mut app = App::new(prismo_daw::ui::template("beat"), None, false);
    app.set.tracks[0].clips.clear();
    let (drums, bass) = (app.set.tracks[0].id, app.set.tracks[1].id);
    assert!(!app.needs_click(0.0), "nothing's to be recorded");
    app.set.track_mut(bass).unwrap().arm = true;
    assert!(app.needs_click(0.0));
    // a beat to play to is enough; but not one that's muted, or over by then
    let c = app.set.add_clip(drums, 0.0, 4.0).unwrap();
    assert!(app.needs_click(0.0), "it's empty");
    app.set.clip_mut(c).unwrap().notes.push(Default::default());
    assert!(!app.needs_click(0.0));
    app.set.track_mut(drums).unwrap().mute = true;
    assert!(app.needs_click(0.0));
    app.set.track_mut(drums).unwrap().mute = false;
    app.set.looping = false;
    assert!(app.needs_click(8.0));
    // the song's own click will do; and a microphone would hear one
    app.set.metronome = true;
    assert!(!app.needs_click(8.0));
    app.set.metronome = false;
    let voice = app.set.add_track_of("Voice", Kind::Audio, Instrument::kit());
    app.set.track_mut(voice).unwrap().arm = true;
    assert!(!app.needs_click(8.0));
}

/// A layer that's frozen goes beside the sound it's a layer of, not in among its other layers.
#[test]
fn freezing_a_layer() {
    let mut app = App::new(Set::demo(), None, false);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::AddLayer(pad));
    let _ = app.update(Message::AddLayer(pad));
    let layers: Vec<u64> = app.set.layers(pad).map(|t| t.id).collect();
    // (one that has something of its own to freeze)
    let c = app.set.add_clip(layers[0], 0.0, 4.0).unwrap();
    app.set.clip_mut(c).unwrap().notes.push(prismo_daw::model::Note { key: 60, length: 1.0, ..Default::default() });
    let _ = app.update(Message::Freeze(layers[0]));
    let order: Vec<u64> = app.set.tracks.iter().map(|t| t.id).collect();
    assert_eq!(order[..3], [pad, layers[0], layers[1]]);
    assert!(app.set.tracks[3].name.ends_with("(frozen)"), "{}", app.set.tracks[3].name);
}

/// The faders are set for what each track's for, in one step, once they've been listened to.
#[test]
fn balanced_in_one_press() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::SetView(View::Mixer));
    let was: Vec<f32> = app.set.tracks.iter().map(|t| t.volume).collect();
    drive(&mut app, |ui| {
        ui.click("Balance it").unwrap();
    });
    assert!(app.status.starts_with("Listening"), "{}", app.status);
    // in the smallest window it's in sight as well, with the faders
    let small = iced::Size::new(1100.0, 700.0);
    let _ = app.update(Message::Resized(small));
    {
        let mut ui = Simulator::with_size(settings(), small, app.view());
        let (b, mute) = (ui.find("Balance it").unwrap().bounds(), ui.find("Mute").unwrap().bounds());
        assert!(b.y > mute.y && b.y < 450.0, "{b:?} {mute:?}");
        let _ = ui.snapshot(&app.theme()).unwrap().matches_image("target/ui/balance-small");
    }
    let _ = app.update(Message::Resized(SIZE));
    let to = prismo_daw::balance::balance(&app.set, &app.pool, 48000);
    let _ = app.update(Message::Balanced(to.clone()));
    assert!(to.iter().all(|(id, v)| app.set.track(*id).unwrap().volume == *v));
    assert!(app.status.contains("in front"), "{}", app.status);
    shot(&app, "balanced");
    let _ = app.update(Message::Balanced(to));
    assert!(app.status.contains("well balanced"), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks.iter().map(|t| t.volume).collect::<Vec<_>>(), was);
    let _ = app.update(Message::Balanced(vec![]));
    assert!(app.status.contains("nothing on the timeline"));
}

/// What the song hasn't got is listed first; the tunes, if a tune's what was asked for. It stays so
/// while things are added.
#[test]
fn whats_missing_is_first() {
    use prismo_daw::patterns::Part;
    let mut set = Set::demo();
    set.tracks.truncate(3);
    let mut app = App::new(set, None, false);
    let _ = app.update(Message::BrowseShelf("Beats & tunes".into()));
    let _ = app.update(Message::SetTab(Tab::Browse));
    let first = |app: &App| match app.can_hear()[0] {
        prismo_daw::preview::Hear::Pattern(i) => prismo_daw::patterns::ALL[i].part,
        ref h => panic!("{h:?}"),
    };
    assert_eq!(first(&app), Part::Melody, "there are drums, a bass and chords");
    let tune = prismo_daw::patterns::ALL.iter().position(|p| p.part == Part::Melody).unwrap();
    let _ = app.update(Message::UsePattern(tune));
    assert_eq!(first(&app), Part::Melody, "it doesn't move about");
    let _ = app.update(Message::BrowseShelf("Instruments".into()));
    let _ = app.update(Message::BrowseShelf("Beats & tunes".into()));
    assert_eq!(first(&app), Part::Drums, "there's one of each");
    // an empty song starts with a beat; but a tune asked for is a tune
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::BrowseShelf("Beats & tunes".into()));
    assert_eq!(first(&app), Part::Drums);
    let _ = app.update(Message::NextStep(prismo_daw::ui::guide::Next::Tune));
    assert_eq!(first(&app), Part::Chords);
}

/// A part of the song is called a part wherever it's met, and is there to be named once it's made.
#[test]
fn parts_are_named_when_theyre_made() {
    let mut app = App::new(Set::demo(), None, false);
    let _ = app.update(Message::AddMarker(16.0));
    assert!(app.status.contains("Type what to call it"), "{}", app.status);
    let named = |app: &App| app.set.markers.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    assert!(named(&app).iter().any(|n| n == "Part 1"), "{:?}", named(&app));
    shot(&app, "naming-a-part");
    let i = named(&app).iter().position(|n| n == "Part 1").unwrap();
    let _ = app.update(Message::RenameMarker(i, "Verse".into()));
    let _ = app.update(Message::Released);
    let _ = app.update(Message::AddMarker(32.0));
    let _ = app.update(Message::AddMarker(48.0));
    let all = named(&app);
    let one_each: std::collections::HashSet<_> = all.iter().collect();
    assert_eq!(one_each.len(), all.len(), "{all:?}");
    // where there's one already, that's the one to name
    let _ = app.update(Message::AddMarker(16.0));
    assert_eq!(named(&app), all);
    assert!(app.status.starts_with("Verse starts here"), "{}", app.status);
    // and pointing somewhere near the start of a bar means the bar
    assert_eq!([0.4, 5.9, 6.1].map(|b| prismo_daw::time::nearest_bar(&app.set, b)), [0.0, 4.0, 8.0]);
    // stopped, it starts there and then; playing, it waits for the bar
    let _ = app.update(Message::Launch(i));
    assert_eq!(app.status, "Playing from Verse");
    let _ = app.update(Message::Launch(i));
    assert_eq!(app.status, "Going to “Verse” when this bar's done");
    // and the keys aren't taken away from playing
    let _ = app.update(Message::AddMarker(64.0));
    assert!(app.status.contains("Name it in Song"), "{}", app.status);
    // nobody's shown the old words
    let odd = |n: &str| ["marker", "snapshot", "launch"].iter().any(|w| n.to_lowercase().contains(w));
    let found: Vec<_> =
        prismo_daw::ui::palette::matches(&app, "").into_iter().filter(|f| odd(&f.0)).map(|f| f.0).collect();
    assert!(found.is_empty(), "{found:?}");
}

/// The song in the grid is a row for each part of it, each with all that's played there.
#[test]
fn a_song_fills_the_grid_part_by_part() {
    use prismo_daw::ui::View;
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let song = app.set.clone();
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::GridFromSong);
    let rows: Vec<&str> = app.set.scenes.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(rows, ["Start", "Build", "Main", "Break", "Main again", "End"]);
    shot(&app, "grid-of-the-demo");
    // started and left to go round, a row plays the very notes the song does there
    for (from, to, name) in prismo_daw::edit::parts(&song) {
        let scene = app.set.scenes.iter().find(|s| s.name == name).unwrap().id;
        for t in &song.tracks {
            let when = |x: f64| (x * 1000.0).round() as i64;
            let mut wanted: Vec<_> = t
                .clips
                .iter()
                .flat_map(|c| {
                    let c = c.written_out();
                    c.notes.iter().map(|n| (c.start + n.start, n.key)).collect::<Vec<_>>()
                })
                .filter(|(at, _)| *at >= from - 1e-6 && *at < to - 1e-6)
                .map(|(at, key)| (when(at - from), key))
                .collect();
            let slot = app.set.track(t.id).unwrap().slots.iter().find(|s| s.scene == scene);
            let mut got: Vec<_> = slot
                .map(|s| prismo_daw::model::Clip { length: to - from, ..s.clip.clone() }.written_out())
                .iter()
                .flat_map(|c| c.notes.iter().map(|n| (when(n.start), n.key)))
                .collect();
            wanted.sort();
            got.sort();
            assert_eq!(got, wanted, "{} in {name}", t.name);
            // what repeats is there once
            if t.name == "Keys" && name == "Main" {
                assert_eq!(slot.unwrap().clip.looped.unwrap().end, 16.0);
            }
        }
    }
}

/// Singing over the song comes along: each part has the piece of the recording that's sung there.
#[test]
fn recordings_fill_the_grid_too() {
    use prismo_daw::model::{AudioPart, Clip};
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::prism(None)));
    let voice = app.track.unwrap();
    let mut s = app.set.clone();
    let sung = |s: &mut Set, start: f64, length: f64, sound: u64| Clip {
        id: s.new_id(),
        name: "Voice".into(),
        start,
        length,
        audio: Some(AudioPart { sound, ..AudioPart::default() }),
        ..s.tracks[0].clips[0].clone()
    };
    // one take right through Build and Main, two lines in Main again
    let clips = [sung(&mut s, 16.0, 96.0, 7001), sung(&mut s, 144.0, 32.0, 7002), sung(&mut s, 176.0, 32.0, 7003)];
    s.track_mut(voice).unwrap().clips.extend(clips.map(|c| Clip { notes: vec![], looped: None, ..c }));
    app.set = s;
    let _ = app.update(Message::GridFromSong);
    let rows: Vec<&str> = app.set.scenes.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(rows, ["Start", "Build", "Main", "Break", "Main again", "Main again 2", "End"]);
    let at = |track: u64, row: usize| {
        let scene = app.set.scenes[row].id;
        app.set.track(track).unwrap().slots.iter().find(|x| x.scene == scene).map(|x| x.clip.clone())
    };
    let heard = |row: usize| at(voice, row).and_then(|c| c.audio).map(|a| (a.sound, a.offset));
    assert_eq!((heard(0), heard(3), heard(6)), (None, None, None));
    assert_eq!(heard(1), Some((7001, 0.0)));
    // Main has it from where Main begins: eight bars in
    let (sound, from) = heard(2).unwrap();
    let secs = 32.0 * 60.0 / app.set.tempo;
    assert!(sound == 7001 && (from - secs).abs() < 0.01, "{from} and not {secs}");
    assert_eq!((heard(4).unwrap().0, heard(5).unwrap().0), (7002, 7003));
    assert!(app.status.ends_with("to play it"), "{}", app.status);
    // and the second line has the band behind it
    for t in app.set.tracks.iter().filter(|t| t.id != voice) {
        assert_eq!(at(t.id, 4).map(|c| c.notes), at(t.id, 5).map(|c| c.notes), "{}", t.name);
    }
    // one that comes in partway can't wait here, and that's said
    let first = app.set.track(voice).unwrap().clips[1].id;
    app.set.clip_mut(first).unwrap().start = 148.0;
    app.set.clip_mut(first).unwrap().length = 28.0;
    let _ = app.update(Message::GridFromSong);
    assert!(app.status.contains("starts with its row"), "{}", app.status);
}

/// Rows played while recording are the parts of the song they make.
#[test]
fn rows_that_are_played_become_a_song() {
    use prismo_daw::audio::{On, Turned};
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::GridFromSong);
    let row = |app: &App, name: &str, beat: f64| -> Vec<Turned> {
        let scene = app.set.scenes.iter().find(|s| s.name == name).unwrap().id;
        let tracks = app.set.tracks.iter().filter(|t| matches!(t.kind, Kind::Instrument | Kind::Audio));
        let on = |t: &prismo_daw::model::Track| match t.slots.iter().find(|s| s.scene == scene) {
            Some(s) => On::Clip { clip: s.clip.id, since: beat },
            None => On::Nothing,
        };
        tracks.map(|t| Turned { beat, track: t.id, on: on(t), into: 0.0 }).collect()
    };
    let named = |app: &App| app.set.markers.iter().map(|m| (m.beat, m.name.clone())).collect::<Vec<_>>();
    let was = app.set.clone();
    app.launcher.turned = [row(&app, "Break", 0.0), row(&app, "Main", 16.0), row(&app, "Main", 32.0)].concat();
    app.lay_down(56.0);
    let now = named(&app);
    let begins: Vec<(f64, &str)> = now.iter().map(|(b, n)| (*b, n.as_str())).collect();
    // (the old Main began at 48 and went on past where the playing stopped)
    assert_eq!(begins[..3], [(0.0, "Break"), (16.0, "Main"), (56.0, "Main")], "{begins:?}");
    assert_eq!(begins[3], (112.0, "Break"));
    assert!(app.status.contains("in place of what was there"), "{}", app.status);
    // once it's stopped, it's there to be seen and heard from where it begins
    (app.playing, app.playhead, app.scroll) = (true, 56.0, 40.0);
    let _ = app.update(Message::Stop);
    assert!(app.playhead == 0.0 && app.scroll == 0.0);
    let _ = app.update(Message::Undo);
    assert_eq!((&app.set.markers, &app.set.tracks), (&was.markers, &was.tracks), "one step back");
    // one track from the grid, with the song going on under it, leaves the parts as they are
    app.launcher.turned = row(&app, "Break", 16.0).into_iter().take(1).collect();
    app.lay_down(32.0);
    assert_eq!(app.set.markers, was.markers);
}

/// How much to export is only asked when there's more than one answer.
#[test]
fn exporting_asks_only_what_matters() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::ExportOpen);
    drive(&mut app, |ui| {
        assert!(ui.find("Send it to someone").is_ok() && ui.find("How much").is_err());
    });
    let _ = app.update(Message::SetLoop(48.0, 112.0));
    drive(&mut app, |ui| {
        assert!(ui.find("Only the loop (bars 13 to 28)").is_ok());
    });
    shot(&app, "export-a-loop");
}

/// Too high to sing? The whole song goes lower, in one press.
#[test]
fn a_song_goes_down_to_suit_a_voice() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    for asked in ["too high", "change key", "transpose"] {
        let found = prismo_daw::ui::palette::matches(&app, asked);
        assert!(found.iter().take(4).any(|f| f.0 == "Change the song's key: lower"), "{asked}: {:?}", found.first());
    }
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::GridFromSong);
    let _ = app.update(Message::SetView(View::Arrange));
    let _ = app.update(Message::SetTab(Tab::Song));
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::AddNoteFx(pad, prismo_daw::notefx::Does::Scale { root: 0, scale: 1 }));
    let _ = app.update(Message::SetTab(Tab::Song));
    let was = app.set.clone();
    let key = app.song_key_name().unwrap();
    shot(&app, "song-key");
    drive(&mut app, |ui| {
        ui.click("Lower").unwrap();
    });
    drive(&mut app, |ui| {
        ui.click("Lower").unwrap();
    });
    assert_ne!(app.song_key_name().unwrap(), key);
    assert!(app.status.contains(&app.song_key_name().unwrap()), "{}", app.status);
    for (t, w) in app.set.tracks.iter().zip(&was.tracks) {
        let by = if matches!(t.instrument, Instrument::Kit { .. }) { 0 } else { 2 };
        let keys = |t: &prismo_daw::model::Track| -> Vec<u8> {
            let clips = t.clips.iter().chain(t.slots.iter().map(|s| &s.clip));
            clips.flat_map(|c| c.notes.iter().map(|n| n.key)).collect()
        };
        assert_eq!(keys(t), keys(w).iter().map(|k| k - by).collect::<Vec<_>>(), "{}", t.name);
    }
    let scale = |a: &App| a.set.tracks[0].note_fx[0].does.clone();
    assert_eq!(scale(&app), prismo_daw::notefx::Does::Scale { root: 10, scale: 1 });
    // up again is where it was; and it stops where there are no more keys, all of it together
    let _ = app.update(Message::ShiftSong(2));
    assert_eq!(app.set.tracks, was.tracks);
    for _ in 0..20 {
        let _ = app.update(Message::ShiftSong(-12));
    }
    assert!(app.status.contains("as low as"), "{}", app.status);
    let _ = app.update(Message::ShiftSong(100));
    assert!(app.status.contains("as high as"), "{}", app.status);
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

/// A song that's to fade away does, and does so once however often it's asked.
#[test]
fn the_end_fades_out() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::FadeOut);
    assert!(app.status.contains("no song"), "{}", app.status);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::FadeOut);
    let line = |a: &App| a.set.master.automation[0].points.clone();
    let first = line(&app);
    assert_eq!((first[0].beat, first.last().unwrap().beat), (208.0, 240.0));
    assert!(app.status.contains("last 8 bars"), "{}", app.status);
    shot(&app, "fades-out");
    let _ = app.update(Message::FadeOut);
    assert_eq!(line(&app), first);
    // longer, and asked again: the fade's at the new end, and only there
    let last = app.set.tracks[0].clips.iter().max_by(|a, b| a.start.total_cmp(&b.start)).unwrap().id;
    app.set.clip_mut(last).unwrap().length += 16.0;
    let _ = app.update(Message::FadeOut);
    let now = line(&app);
    assert_eq!((now.len(), now[0].beat, now.last().unwrap().beat), (3, 224.0, 256.0));
    // and it's heard
    let mut s = app.set.clone();
    s.looping = false;
    let mut pool = prismo_daw::pool::Pool::default();
    pool.rate = 48000.0;
    let out = prismo_daw::audio::bounce(&s, &pool, 48000.0, 0.0);
    let loud = |beat: f64| {
        let i = (s.seconds(beat) * 48000.0) as usize * 2;
        out[i..(i + 48000).min(out.len())].iter().fold(0.0f32, |m, x| m.max(x.abs()))
    };
    assert!(loud(222.0) > 0.02 && loud(254.0) < loud(222.0) * 0.1, "{} {}", loud(222.0), loud(254.0));
}

/// With more tracks than fit, the one that's chosen is in sight on whichever screen's gone to, and
/// nothing's under a scrollbar.
#[test]
fn many_tracks_stay_in_reach() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let first = app.track.unwrap();
    for _ in 0..11 {
        let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(Some("Pluck"))));
    }
    for v in [View::Mixer, View::Clips] {
        let _ = app.update(Message::SetView(v));
        assert!(app.chosen_at().unwrap() > 300.0, "{v:?}: {:?}", app.chosen_at());
    }
    let last = app.track;
    app.track = Some(first);
    for v in [View::Mixer, View::Clips] {
        let _ = app.update(Message::SetView(v));
        assert_eq!(app.chosen_at(), Some(0.0), "{v:?}");
    }
    app.track = last;
    let _ = app.update(Message::SetView(View::Stage));
    shot(&app, "stage-of-many");
    let _ = app.update(Message::SetView(View::Mixer));
    shot(&app, "mixer-of-many");
}

/// What's been sung can go along when the song changes key: as far, and no faster.
#[test]
fn singing_goes_along_to_a_new_key() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::ShiftSong(-1));
    assert!(!prismo_daw::edit::left_behind_key(&app.set), "nothing's been sung");
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let (voice, id) = (app.track.unwrap(), 9001);
    let c = prismo_daw::edit::lay_recording(&mut app.set, voice, id, 0.0, 20.0, 0.0).unwrap();
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let loops = app.track.unwrap();
    let d = prismo_daw::edit::lay_recording(&mut app.set, loops, 9002, 0.0, 20.0, 0.0).unwrap();
    app.set.track_mut(loops).unwrap().name = "Drum loop".into();
    app.set.clip_mut(c).unwrap().audio.as_mut().unwrap().warp = None;
    let _ = app.update(Message::ShiftSong(-1));
    let _ = app.update(Message::ShiftSong(-1));
    assert!(app.tab == Tab::Song && app.panel && app.status.contains("Recordings too"), "{}", app.status);
    shot(&app, "key-and-recordings");
    drive(&mut app, |ui| {
        ui.click("Recordings too").unwrap();
    });
    let part = |a: &App, c: u64| a.set.clip(c).unwrap().1.audio.clone().unwrap();
    assert_eq!((part(&app, c).transpose, part(&app, c).warp), (-2.0, Some(app.set.tempo)));
    assert_eq!(part(&app, d).transpose, 0.0);
    drive(&mut app, |ui| assert!(ui.find("Recordings too").is_err()));
    let _ = app.update(Message::Undo);
    assert_eq!((part(&app, c).transpose, part(&app, c).behind), (0.0, -2));
    // one of the two taken back, and it's still one out; and so it is when it's opened again
    let _ = app.update(Message::Undo);
    assert_eq!(part(&app, c).behind, -1);
    assert_eq!(Set::from_json(&app.set.to_json()).unwrap(), app.set);
    // what's sung in the new key is right as it is: only the old goes along
    let e = prismo_daw::edit::lay_recording(&mut app.set, voice, 9003, 100.0, 5.0, 0.0).unwrap();
    let _ = app.update(Message::ShiftSung);
    assert_eq!((part(&app, c).transpose, part(&app, e).transpose), (-1.0, 0.0));
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    // there and back again leaves nothing to bring along
    let _ = app.update(Message::ShiftSong(1));
    let _ = app.update(Message::ShiftSong(-1));
    assert!(!prismo_daw::edit::left_behind_key(&app.set));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

/// A part's flag can be pressed, to go there, or dragged to where the part should begin.
#[test]
fn a_parts_flag_moves() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let at = |app: &App, beat: f64| Point::new(HEADER + ((beat - app.scroll) * app.zoom as f64) as f32 + 4.0, 53.0);
    let begins = |app: &App, name: &str| app.set.markers.iter().find(|m| m.name == name).unwrap().beat;
    let main = begins(&app, "Main");
    let (from, to) = (at(&app, main), at(&app, main + 16.0));
    drive(&mut app, |ui| click(ui, from));
    assert_eq!((app.playhead, begins(&app, "Main")), (main, main));
    drive(&mut app, |ui| drag(ui, from, to));
    assert_eq!(begins(&app, "Main"), main + 16.0);
    assert!(app.status.contains("begins at bar 17"), "{}", app.status);
    let clips: Vec<f64> = app.set.tracks[1].clips.iter().map(|c| c.start).collect();
    assert!(clips.contains(&main), "the music stays: {clips:?}");
    // not on top of another; past another, they stay in order
    let _ = app.update(Message::MoveMarker(2, begins(&app, "Break")));
    assert!(app.status.contains("Break begins there already"), "{}", app.status);
    let _ = app.update(Message::MoveMarker(2, 124.0));
    let names: Vec<&str> = app.set.markers.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names[..4], ["Start", "Build", "Break", "Main"]);
}

/// Parts of the song are played again, moved and taken out whole: what's heard is those parts, in
/// their new order, and nothing else.
#[test]
fn parts_are_moved_music_and_all() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    // what's heard in each part of the song, by the names of the parts as they come
    type Heard = Vec<(usize, i64, u8, i64)>;
    let heard = |s: &Set| -> Vec<(String, i64, Heard)> {
        let mut all = vec![];
        for (from, to, name) in prismo_daw::edit::parts(s) {
            let mut notes: Heard = vec![];
            for (i, t) in s.tracks.iter().enumerate() {
                for c in &t.clips {
                    for n in c.written_out().notes {
                        let at = c.start + n.start;
                        if at >= from - 1e-6 && at < to - 1e-6 {
                            let long = n.length.min(to - at);
                            notes.push((i, ((at - from) * 1e3).round() as i64, n.key, (long * 1e3).round() as i64));
                        }
                    }
                }
            }
            notes.sort();
            all.push((name, (to - from).round() as i64, notes));
        }
        all
    };
    let was = heard(&app.set);
    let in_order = |is: &[usize]| is.iter().map(|i| was[*i].clone()).collect::<Vec<_>>();
    // Start, Build, Main, Break, Main again, End
    let _ = app.update(Message::PartTwice(2));
    assert_eq!(heard(&app.set), in_order(&[0, 1, 2, 2, 3, 4, 5]));
    assert!(app.status.contains("Main plays twice"), "{}", app.status);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::PartLater(2, 2));
    assert_eq!(heard(&app.set), in_order(&[0, 1, 3, 2, 4, 5]));
    assert_eq!(app.status, "Main comes after Break now");
    let _ = app.update(Message::PartLater(4, 5));
    assert_eq!(heard(&app.set), in_order(&[0, 1, 3, 2, 5, 4]));
    assert_eq!(app.status, "End comes before Main again now");
    let _ = app.update(Message::PartOut(0));
    assert_eq!(heard(&app.set), in_order(&[1, 3, 2, 5, 4]));
    let _ = app.update(Message::PartOut(4));
    assert_eq!(heard(&app.set), in_order(&[1, 3, 2, 5]));
    for _ in 0..4 {
        let _ = app.update(Message::Undo);
    }
    assert_eq!(heard(&app.set), was);
    // the menu says so by name
    let at = app.set.markers[2].beat;
    let menu = prismo_daw::ui::guide::Menu { at: Point::new(620.0, 52.0), of: prismo_daw::ui::guide::MenuOf::Time(at) };
    let _ = app.update(Message::OpenMenu(menu));
    shot(&app, "menu-of-a-part");
    drive(&mut app, |ui| {
        for said in ["Rename Main", "Play Main twice", "Move Main earlier", "Take out Main"] {
            assert!(ui.find(said).is_ok(), "{said}");
        }
        ui.click("Move Main later").unwrap();
    });
    assert_eq!(app.status, "Main comes after Break now");
}

/// A new song says the last can be brought back only if there was one.
#[test]
fn a_new_song_promises_only_what_it_can() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::New);
    assert_eq!(app.status, "A new song. Choose what to start with");
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::New);
    assert!(app.status.contains("brings the last one back") && app.set.tracks.is_empty(), "{}", app.status);
    let _ = app.update(Message::Undo);
    assert_eq!(app.set.tracks.len(), 5);
}

/// What's wrong with a voice, or a song that isn't finished, is put right from Find.
#[test]
fn find_puts_a_voice_right() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let voice = app.track.unwrap();
    app.set.track_mut(voice).unwrap().name = "Vocals".into();
    let first = |app: &App, q: &str| prismo_daw::ui::palette::matches(app, q)[0].clone();
    assert_eq!(first(&app, "vocals too quiet").0, "Louder: turn Vocals up");
    let _ = app.update(Message::SelectTrack(app.set.tracks[0].id));
    let f = first(&app, "my voice sounds bad");
    assert_eq!(f.0, "Clear voice: ready-made effects for Vocals");
    let _ = app.update(f.2);
    assert!(app.track == Some(voice) && app.set.track(voice).unwrap().devices.len() == 3);
    app.panel = false;
    let _ = app.update(first(&app, "make it sound professional").2);
    assert!(app.set.master.devices.len() == 2 && app.panel && app.tab == Tab::Devices);
    assert!(app.status.starts_with("Finished song is on Master") && app.status.contains("None"), "{}", app.status);
    drive(&mut app, |ui| {
        ui.click("None").unwrap();
    });
    assert!(app.set.master.devices.is_empty() && app.status.contains("The song sounds as it was"), "{}", app.status);
    let f = first(&app, "delete a section");
    assert!(f.0.starts_with("Take out"), "{}", f.0);
}

/// A mistake in a recording is dragged across and taken out, with the rest where it was, or moved up.
#[test]
fn a_mistake_is_taken_out_of_a_recording() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let t = app.track.unwrap();
    (app.set.tempo, app.set.looping) = (120.0, false);
    let c = prismo_daw::edit::lay_recording(&mut app.set, t, 7001, 0.0, 20.0, 0.0).unwrap();
    let _ = app.update(Message::OpenClip(c));
    shot(&app, "recording-to-cut");
    let y = PANEL_TOP + 110.0;
    drive(&mut app, |ui| drag(ui, Point::new(400.0, y), Point::new(560.0, y)));
    let (_, (a, b)) = app.part.expect("something's marked");
    assert!(a > 5.0 && b > a + 2.0 && b < 25.0, "{a} {b}");
    shot(&app, "recording-marked");
    // where each piece is, and from what moment in the recording it plays
    let pieces = |app: &App| -> Vec<(f64, f64, f64)> {
        let mut v: Vec<_> = app.set.track(t).unwrap().clips.iter().collect();
        v.sort_by(|a, b| a.start.total_cmp(&b.start));
        v.iter().map(|c| (c.start, c.length, c.audio.as_ref().unwrap().offset)).collect()
    };
    let near = |a: &[(f64, f64, f64)], b: &[(f64, f64, f64)]| {
        a.len() == b.len()
            && a.iter().zip(b).all(|(x, y)| (x.0 - y.0).abs() + (x.1 - y.1).abs() + (x.2 - y.2).abs() < 1e-6)
    };
    // Delete takes out what's marked, and only that
    let _ = app.update(Message::DeleteSelected);
    let want = [(0.0, a, 0.0), (b, 40.0 - b, b / 2.0)];
    assert!(near(&pieces(&app), &want), "{:?} and not {want:?}", pieces(&app));
    assert!(app.status.contains("the rest stays in time"), "{}", app.status);
    assert!((app.open_clip().unwrap().1.start - b).abs() < 1e-6, "on to what's after");
    assert!((app.playhead - (a - 4.0)).abs() < 1e-6, "two seconds before it: {}", app.playhead);
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::MarkPart(Some((a, b))));
    drive(&mut app, |ui| {
        ui.click("Take it out and close the gap").unwrap();
    });
    let want = [(0.0, a, 0.0), (a, 40.0 - b, b / 2.0)];
    assert!(near(&pieces(&app), &want), "{:?} and not {want:?}", pieces(&app));
    // another, earlier: what's been cut already comes along too
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::MarkPart(Some((1.0, 2.0))));
    let _ = app.update(Message::CutMarked(true));
    let now = pieces(&app);
    let end = now.last().map(|p| p.0 + p.1).unwrap();
    assert!(now.len() == 3 && (end - (40.0 - (b - a) - 1.0)).abs() < 1e-6, "{now:?}");
    assert!(now.windows(2).all(|w| (w[0].0 + w[0].1 - w[1].0).abs() < 1e-6), "no gaps: {now:?}");
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

/// A double click puts a fader back, as it does a knob; a single one still moves it.
#[test]
fn a_double_click_puts_a_fader_back() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let pad = |a: &App| (a.set.tracks[0].volume, a.set.tracks[0].pan);
    let (fader, pan) = (Point::new(60.0, 155.0), Point::new(232.0, 155.0));
    drive(&mut app, |ui| click(ui, fader));
    let one = pad(&app).0;
    assert!(one < -20.0, "{one}");
    drive(&mut app, |ui| {
        click(ui, fader);
        click(ui, fader);
    });
    assert_eq!(pad(&app).0, prismo_daw::model::ROOM);
    drive(&mut app, |ui| click(ui, pan));
    assert!(pad(&app).1 < -0.2);
    drive(&mut app, |ui| {
        click(ui, pan);
        click(ui, pan);
    });
    assert_eq!(pad(&app).1, 0.0);
    // (and it's let go of: what's undone is that, not a drag that never ended)
    let _ = app.update(Message::Undo);
    assert!(pad(&app).1 != 0.0);
}

/// A clip that's dragged to another track takes what's shown below along with it.
#[test]
fn the_track_follows_a_clip_thats_moved() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let id = |a: &App, name: &str| a.set.tracks.iter().find(|t| t.name == name).unwrap().id;
    let (keys, music_box) = (id(&app, "Keys"), id(&app, "Music box"));
    let tune = app.set.track(music_box).unwrap().clips[0].id;
    let _ = app.update(Message::SelectClip(Some(tune)));
    assert_eq!(app.track, Some(music_box));
    let _ = app.update(Message::MoveClips { by: 0.0, rows: -1, copy: false });
    assert_eq!((app.track, app.set.clip(tune).unwrap().0.id), (Some(keys), keys));
    // along its own track, or where it can't go, it's as it was
    let _ = app.update(Message::MoveClips { by: 4.0, rows: 0, copy: false });
    assert_eq!(app.track, Some(keys));
    let _ = app.update(Message::MoveClips { by: 0.0, rows: -1, copy: true });
    assert_eq!(app.track, Some(app.set.clip(app.selected[0]).unwrap().0.id));
}

/// Dragging sideways in the notes draws a long one; dragging over several rows is a box round what's
/// there.
#[test]
fn a_box_round_notes_picks_them() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let tune = app.set.tracks[4].clips[0].id;
    let _ = app.update(Message::OpenClip(tune));
    let notes = |a: &App| a.set.clip(tune).unwrap().1.notes.len();
    let had = notes(&app);
    let (from, to) = (Point::new(420.0, 700.0), Point::new(760.0, 830.0));
    drive(&mut app, |ui| drag(ui, from, to));
    assert_eq!(notes(&app), had, "nothing's drawn");
    assert!(app.notes.len() >= 2, "{:?}", app.notes);
    let picked = app.notes.clone();
    shot(&app, "notes-boxed");
    // (from the bottom up, it's the same ones)
    drive(&mut app, |ui| drag(ui, to, from));
    assert_eq!((notes(&app), &app.notes), (had, &picked));
    // sideways, with a hand that isn't quite steady, it's a note
    drive(&mut app, |ui| drag(ui, from, Point::new(700.0, 712.0)));
    assert_eq!(notes(&app), had + 1);
    assert!(app.set.clip(tune).unwrap().1.notes[had].length > 2.0);
}

/// A right-click on a note says what can be done to it, and takes nothing away by itself.
#[test]
fn a_right_click_on_a_note_is_a_menu() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let tune = app.set.tracks[4].clips[0].id;
    let _ = app.update(Message::OpenClip(tune));
    let notes = |a: &App| a.set.clip(tune).unwrap().1.notes.len();
    let had = notes(&app);
    let right = |ui: &mut Simulator<Message>, at: Point| {
        ui.point_at(at);
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))]);
    };
    drive(&mut app, |ui| right(ui, Point::new(330.0, 808.0)));
    assert_eq!((notes(&app), app.notes.len()), (had, 1), "it's chosen, and still there");
    shot(&app, "note-menu");
    drive(&mut app, |ui| {
        ui.click("Delete").unwrap();
    });
    assert_eq!(notes(&app), had - 1);
    let _ = app.update(Message::Undo);
    // one of several is all of them
    let _ = app.update(Message::SelectNotes(vec![3, 4, 5]));
    let _ = app.update(Message::NoteMenu(Some(4)));
    assert_eq!(app.notes, [3, 4, 5]);
    // and where there's no note, it's about them all
    let _ = app.update(Message::CloseMenu);
    drive(&mut app, |ui| right(ui, Point::new(700.0, 700.0)));
    assert!(app.notes.is_empty());
    drive(&mut app, |ui| assert!(ui.find("All the notes").is_ok()));
}

/// A right-click on a drum hit says what can be done to it, and changes nothing by itself.
#[test]
fn a_right_click_on_a_drum_hit_is_a_menu() {
    let mut app = App::new(Set::demo(), None, false);
    let beat = app.set.tracks[2].clips[0].id;
    let _ = app.update(Message::OpenClip(beat));
    let was = app.set.clone();
    let kick = was.clip(beat).unwrap().1.notes.iter().find(|n| n.key == 36).unwrap().clone();
    let now = |a: &App| {
        let notes = &a.set.clip(beat).unwrap().1.notes;
        notes.iter().find(|n| n.key == 36 && n.start == kick.start).cloned()
    };
    // (the first square of the first row)
    drive(&mut app, |ui| {
        ui.point_at(Point::new(12.0 + 110.0 + 8.0, PANEL_TOP + 70.0));
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))]);
    });
    assert_eq!(app.set, was, "nothing's changed yet");
    let _ = app.update(Message::HitMenu(Some((36, kick.start))));
    shot(&app, "drum-hit-menu");
    drive(&mut app, |ui| {
        assert!(ui.find("Plays every time  \u{2713}").is_ok());
        ui.click("Half the time").unwrap();
    });
    assert_eq!(now(&app).unwrap().chance, 0.5);
    assert!(app.status.contains("half the time"), "{}", app.status);
    let _ = app.update(Message::HitMenu(Some((36, kick.start))));
    drive(&mut app, |ui| {
        ui.click("Take it out").unwrap();
    });
    assert!(now(&app).is_none());
    assert_eq!(app.set.clip(beat).unwrap().1.notes.len(), was.clip(beat).unwrap().1.notes.len() - 1);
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
    // a third is a first again
    click(&mut app, "Harpsichord");
    assert_eq!(app.set.tracks.len(), had + 1);
    let _ = app.update(Message::BrowseShelf("Beats & tunes".into()));
    let clips = |a: &App| a.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let was = clips(&app);
    click(&mut app, "Trap");
    click(&mut app, "Trap");
    assert!(clips(&app) > was, "{}", app.status);
}

/// What was said about something earlier doesn't stay as if it were about what's just been done.
#[test]
fn old_words_go_when_the_song_changes() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let first = app.status.clone();
    assert!(first.contains("Press Play"), "{first}");
    // looking about changes nothing, so it's still so
    let _ = app.update(Message::SetTab(Tab::Browse));
    let _ = app.update(Message::Tick);
    assert_eq!(app.status, first);
    let _ = app.update(Message::UseInstrument("Real · Grand piano".into(), true));
    assert!(app.status.starts_with("Grand piano is on a new track"), "{}", app.status);
    let pad = app.set.tracks[0].id;
    let _ = app.update(Message::Mute(pad));
    assert!(!app.status.contains("Grand piano"), "{}", app.status);
    // the same thing done twice is said twice
    let clip = |a: &App| a.set.tracks[3].clips[0].id;
    for _ in 0..2 {
        let c = clip(&app);
        let _ = app.update(Message::SelectClip(Some(c)));
        let _ = app.update(Message::DeleteSelected);
        assert!(app.status.starts_with("Deleted the clip"), "{}", app.status);
    }
}

/// A track's renamed from wherever it's seen: in the mixer on its strip, by its menu or a double click.
#[test]
fn a_track_is_renamed_in_the_mixer() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let bass = app.set.tracks[1].id;
    let _ = app.update(Message::SetView(View::Mixer));
    let name = Point::new(180.0, 78.0);
    drive(&mut app, |ui| click(ui, name));
    assert_eq!((app.track, app.renaming), (Some(bass), None), "once shows it");
    // (a while after, so that it isn't the second of two)
    std::thread::sleep(std::time::Duration::from_millis(600));
    drive(&mut app, |ui| click(ui, name));
    assert_eq!(app.renaming, None);
    drive(&mut app, |ui| click(ui, name));
    assert_eq!((app.renaming, app.view), (Some(bass), View::Mixer));
    shot(&app, "mixer-rename");
    let _ = app.update(Message::RenameTrack(bass, "Low end".into()));
    let _ = app.update(Message::Rename(None));
    assert_eq!(app.set.track(bass).unwrap().name, "Low end");
    // the menu's words go the way the tracks do
    let _ = app.update(Message::TrackMenu(bass));
    drive(&mut app, |ui| {
        assert!(ui.find("Left").is_ok() && ui.find("Up").is_err());
        ui.click("Rename").unwrap();
    });
    assert_eq!((app.renaming, app.view), (Some(bass), View::Mixer));
    // from the grid, it's where there's somewhere to write it
    let _ = app.update(Message::Rename(None));
    let _ = app.update(Message::SetView(View::Clips));
    let _ = app.update(Message::Rename(Some(bass)));
    assert_eq!((app.renaming, app.view), (Some(bass), View::Arrange));
}

/// A clip chosen on the timeline isn't changed from where it can't be seen.
#[test]
fn a_clip_out_of_sight_is_left_alone() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let c = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::SelectClip(Some(c)));
    let was = app.set.clone();
    for v in [View::Mixer, View::Studio, View::Stage, View::Score, View::Clips] {
        let _ = app.update(Message::SetView(v));
        for m in [Message::DeleteSelected, Message::Cut, Message::Duplicate, Message::ClipMute] {
            let _ = app.update(m.clone());
            assert_eq!(app.set, was, "{v:?} {m:?}");
            assert!(app.status.contains("is in Arrange"), "{v:?} {m:?}: {}", app.status);
        }
    }
    // it's still the one that's chosen, back where it is
    let _ = app.update(Message::SetView(View::Arrange));
    let _ = app.update(Message::DeleteSelected);
    assert!(app.set.clip(c).is_none());
    let _ = app.update(Message::Undo);
    // and open below, it can be seen, and changed
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::SetView(View::Mixer));
    let _ = app.update(Message::ClipMute);
    assert!(app.set.clip(c).unwrap().1.mute);
}

/// The clip that's open goes round while it's worked on, by itself if that's wanted, and the song's
/// own loop is as it was after.
#[test]
fn a_clip_loops_while_its_worked_on() {
    let mut app = App::new(Set::default(), None, false);
    let _ = app.update(Message::Template("demo".into()));
    let _ = app.update(Message::SetLoop(48.0, 112.0));
    let _ = app.update(Message::ToggleLoop);
    let own = |a: &App| (a.set.loop_start, a.set.loop_end, a.set.looping);
    let was = own(&app);
    assert_eq!(was, (48.0, 112.0, false));
    let (keys, tune) = (app.set.tracks[3].clips[0].clone(), app.set.tracks[4].clips[0].clone());
    let _ = app.update(Message::OpenClip(tune.id));
    drive(&mut app, |ui| {
        ui.click("Loop it").unwrap();
    });
    // (with no sound here, that's shown how to put right)
    let _ = app.update(Message::SetTab(Tab::Editor));
    // (it repeats every four bars: once round is what's worked on)
    assert_eq!(own(&app), (tune.start, tune.start + 16.0, true));
    assert_eq!(app.playhead, tune.start);
    shot(&app, "clip-looping");
    // what's changed is undone, and the loop isn't
    let _ = app.update(Message::AddNote { key: 70, start: 1.0, length: 0.5 });
    let notes = |a: &App| a.set.clip(tune.id).unwrap().1.notes.len();
    let had = notes(&app);
    let _ = app.update(Message::Undo);
    assert_eq!((notes(&app), own(&app)), (had - 1, (tune.start, tune.start + 16.0, true)));
    // longer, and it goes round all of it
    let _ = app.update(Message::ClipBars(1));
    assert!(app.set.loop_end > tune.start + 16.0, "{:?}", own(&app));
    // by itself, and then another's opened: it's that one, by itself
    drive(&mut app, |ui| {
        ui.click("Alone").unwrap();
    });
    let solo = |a: &App| a.set.tracks.iter().map(|t| t.solo).collect::<Vec<_>>();
    assert_eq!(solo(&app), [false, false, false, false, true]);
    let _ = app.update(Message::OpenClip(keys.id));
    assert_eq!(own(&app), (keys.start, keys.start + keys.length, true));
    assert_eq!(solo(&app), [false, false, false, true, false]);
    // what's saved is the song as it is without this
    let dir = std::env::temp_dir().join(format!("prismo-loop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("song.prismo");
    let _ = app.update(Message::Saved(Some(file.clone())));
    let saved = Set::from_json(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!((saved.loop_start, saved.loop_end, saved.looping), was);
    assert!(saved.tracks.iter().all(|t| !t.solo));
    let _ = std::fs::remove_dir_all(&dir);
    // stopped, all's as it was; and so it is when what's open is closed
    drive(&mut app, |ui| {
        ui.click("Stop looping").unwrap();
    });
    assert_eq!((own(&app), solo(&app)), (was, vec![false; 5]));
    let _ = app.update(Message::LoopClip);
    assert_ne!(own(&app), was);
    let _ = app.update(Message::CloseEditor);
    assert_eq!((own(&app), app.clip_loops()), (was, None));
    // choosing a loop on the ruler is choosing that instead
    let _ = app.update(Message::OpenClip(keys.id));
    let _ = app.update(Message::LoopClip);
    let _ = app.update(Message::SetLoop(0.0, 16.0));
    assert_eq!((own(&app), app.clip_loops()), ((0.0, 16.0, true), None));
    // and from a chosen clip, with nothing open
    let _ = app.update(Message::CloseEditor);
    let _ = app.update(Message::SelectClip(Some(keys.id)));
    let _ = app.update(Message::LoopClip);
    assert_eq!((app.open, app.clip_loops()), (Some(keys.id), Some((keys.id, false))));
    assert_eq!(prismo_daw::ui::tips::missing(), Vec::<String>::new());
}

/// Keys say what they did: what's cut isn't gone, and a track that's made may not be in sight.
#[test]
fn keys_say_what_they_did() {
    use prismo_daw::ui::View;
    let mut app = App::new(Set::demo(), None, false);
    let key = |app: &mut App, k: &str| drop(app.update(Message::Key(k.into())));
    let (t, c) = (app.set.tracks[3].id, app.set.tracks[3].clips[0].id);
    let _ = app.update(Message::SelectTrack(t));
    let _ = app.update(Message::SelectClip(Some(c)));
    key(&mut app, "Cmd+X");
    assert!(app.status.starts_with("Cut the clip. ") && app.set.clip(c).is_none(), "{}", app.status);
    key(&mut app, "Cmd+V");
    assert_eq!(app.set.tracks[3].clips.len(), 1);
    // notes, too
    let c = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::OpenClip(c));
    let n = app.set.clip(c).unwrap().1.notes.len();
    key(&mut app, "Cmd+A");
    key(&mut app, "Cmd+X");
    assert!(app.status.starts_with(&format!("Cut {n} notes. ")), "{}", app.status);
    key(&mut app, "Cmd+V");
    assert_eq!(app.set.clip(c).unwrap().1.notes.len(), n);
    // near the end, some don't fit, and that's said
    let (start, long) = app.set.clip(c).map(|(_, c)| (c.start, c.length)).unwrap();
    key(&mut app, "Cmd+A");
    key(&mut app, "Cmd+C");
    let _ = app.update(Message::Seek(start + long - 1.0));
    key(&mut app, "Cmd+V");
    assert!(app.status.starts_with("Only ") && app.status.contains(&format!("of {n} notes fit")), "{}", app.status);
    let name = app.set.tracks[3].name.clone();
    key(&mut app, "Shift+Cmd+D");
    assert!(app.status.starts_with(&format!("{name} 2 is a copy of {name}. ")), "{}", app.status);
    // where tracks are listed, one more is seen; elsewhere it's said
    for (view, says) in [(View::Arrange, false), (View::Mixer, false), (View::Studio, true), (View::Stage, true)] {
        let _ = app.update(Message::SetView(view));
        key(&mut app, "Cmd+T");
        assert_eq!(app.status.contains("is a new track. It's in Arrange"), says, "{view:?}: {}", app.status);
    }
}

/// With a clip just opened, everything is its notes; the song's clips are what's chosen from the
/// timeline.
#[test]
fn everything_is_what_is_in_front_of_you() {
    let mut app = App::new(Set::demo(), None, false);
    let key = |app: &mut App, k: &str| drop(app.update(Message::Key(k.into())));
    let clips = |app: &App| app.set.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let (c, all) = (app.set.tracks[0].clips[0].id, clips(&app));
    let _ = app.update(Message::OpenClip(c));
    key(&mut app, "Cmd+A");
    assert!(app.status.starts_with("All ") && app.status.contains("notes are chosen"), "{}", app.status);
    key(&mut app, "Delete");
    assert_eq!(clips(&app), all);
    assert!(app.set.clip(c).unwrap().1.notes.is_empty());
    key(&mut app, "Cmd+A");
    assert_eq!(app.status, "There are no notes in this clip yet");
    key(&mut app, "Cmd+Z");
    // just opened, Delete's for the clip still
    let _ = app.update(Message::OpenClip(c));
    key(&mut app, "Delete");
    assert_eq!(clips(&app), all - 1);
    key(&mut app, "Cmd+Z");
    // from the timeline, it's all the clips
    let _ = app.update(Message::OpenClip(c));
    let _ = app.update(Message::SelectClip(None));
    key(&mut app, "Cmd+A");
    assert_eq!((app.selected.len(), app.status.as_str()), (all, &*format!("All {all} clips in the song are chosen")));
    // a recording that's open is all of what's in front of you, too
    let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
    let t = app.track.unwrap();
    app.set.looping = false;
    let sung = prismo_daw::edit::lay_recording(&mut app.set, t, 7001, 0.0, 20.0, 0.0).unwrap();
    for k in ["Delete", "Cmd+X"] {
        let _ = app.update(Message::OpenClip(sung));
        key(&mut app, "Cmd+A");
        assert!(app.status.starts_with("All of the recording is chosen") && app.part.is_some(), "{}", app.status);
        shot(&app, "recording-all-chosen");
        key(&mut app, k);
        assert_eq!((clips(&app), app.set.clip(sung).is_none()), (all, true), "only that goes");
        let says = if k == "Delete" { "Deleted the clip. " } else { "Cut the clip. " };
        assert!(app.status.starts_with(says), "{}", app.status);
        key(&mut app, "Cmd+Z");
    }
}

/// With another track chosen, by its name or the arrows, Delete isn't for the clip that was chosen
/// before it.
#[test]
fn another_track_lets_go_of_the_clip() {
    let mut app = App::new(Set::demo(), None, false);
    let key = |app: &mut App, k: &str| drop(app.update(Message::Key(k.into())));
    let (keys, pad) = (app.set.tracks[3].id, app.set.tracks[0].id);
    let c = app.set.tracks[3].clips[0].id;
    for by_name in [true, false] {
        let _ = app.update(Message::SelectTrack(keys));
        let _ = app.update(Message::SelectClip(Some(c)));
        // its own track's name changes nothing
        let _ = app.update(Message::TrackHold(keys));
        assert_eq!(app.selected, [c]);
        if by_name {
            let _ = app.update(Message::TrackHold(pad));
        } else {
            key(&mut app, "Up");
        }
        key(&mut app, "Delete");
        assert!(app.set.clip(c).is_some() && app.status.contains(" has music on it"), "{}", app.status);
        // but what's been copied can be pasted there
        let _ = app.update(Message::SelectClip(Some(c)));
        key(&mut app, "Cmd+C");
        let _ = app.update(Message::TrackHold(pad));
        let n = app.set.tracks[0].clips.len();
        key(&mut app, "Cmd+V");
        assert_eq!(app.set.tracks[0].clips.len(), n + 1);
    }
    // several, on different tracks, are still dragged together by any of them
    let mut app = App::new(Set::demo(), None, false);
    app.set.looping = false;
    let two: Vec<u64> = [0, 1].map(|i| app.set.tracks[i].clips[0].id).to_vec();
    let at = |app: &App| two.iter().map(|c| app.set.clip(*c).unwrap().1.start).collect::<Vec<_>>();
    let was = at(&app);
    let _ = app.update(Message::SelectClip(Some(two[0])));
    let _ = app.update(Message::ToggleClip(two[1]));
    let (from, to) = (Point::new(beat_x(&app, 2.0), row_y(0)), Point::new(beat_x(&app, 6.0), row_y(0)));
    drive(&mut app, |ui| drag(ui, from, to));
    assert_eq!(at(&app), was.iter().map(|b| b + 4.0).collect::<Vec<_>>(), "both");
}

/// With a clip going round, choosing somewhere else to play from is leaving it; somewhere in it
/// isn't.
#[test]
fn playing_from_elsewhere_leaves_the_loop() {
    let mut app = App::new(Set::demo(), None, false);
    let id = app.set.tracks[3].clips[0].id;
    let _ = app.update(Message::SelectClip(Some(id)));
    let _ = app.update(Message::ClipLoop);
    app.set.clip_mut(id).unwrap().length *= 3.0;
    let c = app.set.clip(id).unwrap().1.clone();
    let own = (app.set.loop_start, app.set.loop_end, app.set.looping);
    let now = |a: &App| (a.set.loop_start, a.set.loop_end, a.set.looping);
    let _ = app.update(Message::OpenClip(c.id));
    app.playing = true;
    let _ = app.update(Message::LoopClip);
    let round = app.set.loop_end - app.set.loop_start;
    assert!(c.length > round, "it repeats");
    // the same moment of another time round
    let _ = app.update(Message::Seek(c.start + round * 2.0 + 3.0));
    assert_eq!((app.playhead, app.clip_loops().is_some()), (c.start + 3.0, true));
    // the start of what goes round, by its button
    let _ = app.update(Message::ToStart);
    assert_eq!((app.playhead, app.clip_loops().is_some()), (c.start, true));
    for by_key in [false, true] {
        if by_key {
            let _ = app.update(Message::LoopClip);
            let _ = app.update(Message::Key("Cmd+Right".into()));
        } else {
            let _ = app.update(Message::Seek(2.0));
            assert_eq!(app.playhead, 2.0);
        }
        assert_eq!((now(&app), app.clip_loops()), (own, None));
        assert!(app.status.contains("stopped looping"), "{}", app.status);
    }
}

/// Dragged along the numbers over the drums, those beats go round; clicked, it's that number's bar.
#[test]
fn drums_loop_by_their_numbers() {
    let mut app = App::new(Set::demo(), None, false);
    let c = app.set.tracks[2].clips[0].clone();
    let _ = app.update(Message::OpenClip(c.id));
    app.playing = true;
    let around = |a: &App| (a.set.loop_start - c.start, a.set.loop_end - c.start);
    // (sixteen beats across the grid)
    let at = |beat: f32| Point::new(116.0 + (SIZE.width - 116.0) / 16.0 * (beat + 0.5), PANEL_TOP + 46.0);
    let was = app.set.clip(c.id).unwrap().1.notes.len();
    drive(&mut app, |ui| drag(ui, at(5.0), at(6.0)));
    assert_eq!(around(&app), (5.0, 7.0), "{}", app.status);
    drive(&mut app, |ui| drag(ui, at(3.0), at(1.0)));
    assert_eq!(around(&app), (1.0, 4.0));
    drive(&mut app, |ui| click(ui, at(9.0)));
    assert_eq!(around(&app), (8.0, 12.0), "its bar");
    assert_eq!(app.set.clip(c.id).unwrap().1.notes.len(), was, "and no drum's hit");
}
