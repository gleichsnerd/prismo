// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Every command there is, by name, for Find to look through. What suits the song as it is now comes
//! too: its tracks, its parts, the plugins that were found.

use super::big;
use crate::model::{Instrument, Kind, Track};
use crate::ui::alike::{AlikeDo, Of};
use crate::ui::early::Early;
use crate::ui::{self, App, Message, Tab, View};

/// What it's called, and what it does.
pub(super) type Command = (String, Message);

/// All of them, the likelier first where two are as good an answer. The sounds themselves are only
/// there if something's been asked for.
pub(super) fn all(app: &App, asked: bool) -> Vec<Command> {
    let mut list = List(vec![]);
    playing(&mut list);
    changing(app, &mut list);
    looking(app, &mut list);
    song(&mut list);
    last_bar(app, &mut list);
    pages(&mut list);
    scripts(app, &mut list);
    project(app, &mut list);
    new_tracks(&mut list);
    drums(app, &mut list);
    plugins(app, &mut list);
    help(&mut list);
    chosen_track(app, &mut list);
    recordings(app, &mut list);
    each_track(app, &mut list);
    finished(app, &mut list);
    key_and_speed(app, &mut list);
    mixes_and_parts(app, &mut list);
    looks(app, &mut list);
    if let Some(track) = app.track.and_then(|t| app.set.track(t)) {
        effects(app, track, &mut list);
    }
    if asked {
        sounds(app, &mut list);
    }
    list.0
}

struct List(Vec<Command>);

impl List {
    fn add(&mut self, name: impl Into<String>, does: Message) {
        self.0.push((name.into(), does));
    }

    fn add_all<const N: usize>(&mut self, all: [(&str, Message); N]) {
        self.0.extend(all.map(|(name, does)| (name.to_string(), does)));
    }
}

fn playing(list: &mut List) {
    list.add_all([
        ("Play or pause", Message::TogglePlay),
        ("Stop", Message::Stop),
        ("Record", Message::Record),
        ("Go to the start", Message::ToStart),
        ("Loop on or off", Message::ToggleLoop),
        ("Loop this clip while you work on it", Message::LoopClip),
        ("Record only inside the loop, or until you stop (punch in)", Message::TogglePunch),
        ("Metronome on or off", Message::ToggleMetronome),
        ("Record knob moves as the song plays, or not (automation)", Message::AutoWrite),
        ("Play a test sound: is anything coming out?", Message::TestSound),
    ]);
}

/// What's done to clips and notes.
fn changing(app: &App, list: &mut List) {
    list.add_all([
        ("Undo", Message::Undo),
        ("Next sound: try another on this track", Message::NextSound),
        ("Redo", Message::Redo),
        ("Split clips at the playhead", Message::Split),
        ("Leave a bar empty: the one at the playhead, in what's chosen", Message::EmptyBar(app.playhead)),
        ("Join clips", Message::Join),
        ("Duplicate", Message::Duplicate),
        ("Copy", Message::Copy),
        ("Cut", Message::Cut),
        ("Paste at the playhead", Message::Paste),
        ("Delete", Message::DeleteSelected),
        ("Mute clips", Message::ClipMute),
        ("Repeat clips (loop them)", Message::ClipLoop),
        ("Tidy the timing of the notes (quantize)", Message::Quantize),
        ("Legato notes", Message::Legato),
        ("Change a chord to another that fits", Message::OtherChords),
        ("Humanize notes", Message::Humanize),
        ("Notes into the scale", Message::FitScale),
        ("Select everything", Message::SelectAll),
        ("Transpose up an octave", Message::Transpose(12)),
        ("Transpose down an octave", Message::Transpose(-12)),
        ("Step input", Message::StepInput),
    ]);
}

fn looking(app: &App, list: &mut List) {
    list.add_all([
        ("Arrangement", Message::SetView(View::Arrange)),
        ("Studio: make a sound", Message::SetView(View::Studio)),
        ("Mixer", Message::SetView(View::Mixer)),
        ("Clips: a grid to play from", Message::SetView(View::Clips)),
        ("Keep what I just played", Message::KeepPlayed),
        ("Stage: play live", Message::SetView(View::Stage)),
        ("Code: the song as Wish", Message::SetView(View::Score)),
        ("Make it a song: lay the loop out from start to end", Message::MakeSong),
        ("Balance the tracks: how loud each is", Message::Balance),
        ("See the whole song", Message::ZoomAll),
        ("Full screen, or back to a window", Message::FullScreen),
        ("Zoom in", Message::Zoom { factor: 1.6, anchor: app.playhead.max(app.scroll) }),
        ("Zoom out", Message::Zoom { factor: 0.625, anchor: app.playhead.max(app.scroll) }),
    ]);
}

fn song(list: &mut List) {
    list.add_all([
        ("Ready-made beats, bass lines, chords and tunes", Message::BrowseShelf("Beats & tunes".into())),
        ("Make room at the start: four empty bars, for an intro", Message::InsertBars(0.0, 4)),
        ("Take out the first bar, on every track", Message::RemoveBars(0.0, 1)),
        ("Fade out the end of the song", Message::FadeOut),
        ("Show where this song is saved", Message::ShowSong),
    ]);
}

/// The panel's pages, and what's on them.
fn pages(list: &mut List) {
    list.add_all([
        ("Find a sound", Message::FindSound),
        ("Play notes with the computer keyboard", Message::TogglePiano),
        ("Tap the tempo", Message::Tap),
        ("Go back to where you were before Find took you somewhere", Message::GoBack),
        ("Keyboard shortcuts", Message::Help(Some(ui::help::SHEET))),
        ("Sound and effects of the track", Message::SetTab(Tab::Devices)),
        ("Clip editor", Message::SetTab(Tab::Editor)),
        ("How hard each note's played: louder or softer", Message::HowHard),
        ("Tempo, key, time signatures and parts of the song", Message::SetTab(Tab::Song)),
        ("Setup: audio and MIDI input", Message::SetTab(Tab::Setup)),
        ("Buffer, sample rate and computer cores", Message::MoreSetup(true)),
        ("Headphones apart from the song", Message::MoreSetup(true)),
        ("Play in time with others: Ableton Link, MIDI clock", Message::MoreSetup(true)),
        ("Tie a knob on a controller to a control", Message::MoreSetup(true)),
    ]);
}

fn scripts(app: &App, list: &mut List) {
    list.add_all([
        ("Wish: the project's script", Message::SetTab(Tab::Script)),
        ("Make the library's sounds: drums, loops, chords", Message::MakeLibrary),
        ("Open a Wish script (.wish)", Message::WishOpen),
        ("Save the script as a file (.wish)", Message::SaveWish(app.editor.text())),
        ("Run the script", Message::ScriptRun),
        ("Stop the script's loops", Message::ScriptStop),
        ("Turn the script into clips", Message::ScriptBake),
        ("Show or hide the panel", Message::TogglePanel),
        ("Early features: switch on what's still being tried", Message::MoreSetup(true)),
    ]);
    if app.early.has(Early::Parts) {
        list.add("Take a recording apart: drums, bass, vocals, rest", Message::SplitChosen);
    }
    if app.early.has(Early::Film) {
        list.add("Bring in a film to make music to", Message::FilmPick);
    }
}

fn project(app: &App, list: &mut List) {
    list.add_all([
        ("Name a part at the playhead", Message::AddMarker(app.playhead)),
        ("Add a tempo change at the playhead", Message::AddTempo),
        ("Add a time signature change", Message::AddMeter),
        ("New project", Message::New),
        ("Open a project", Message::Open),
        ("Save", Message::Save),
        ("Rename the song", Message::NameSong),
        ("Save as", Message::SaveAs),
        ("Make the song's history smaller", Message::AskCompress(true)),
        ("Save a copy without its history", Message::SaveBare),
        ("Close Prismo", Message::Close(ui::Close::Ask)),
        ("Swing, count-in and tuning", Message::SetTab(Tab::Song)),
        ("Collect and save", Message::Collect),
        ("Import audio", Message::ImportAudio),
        ("Import a MIDI file", Message::ImportMidi),
        ("Export a MIDI file", Message::ExportMidi),
        ("Export a DAWproject (for other DAWs)", Message::ExportProject),
        ("Open a project from another DAW (Ableton Live set, DAWproject)", Message::ImportProject),
        ("Bring in tracks from another song", Message::BringFind),
        ("Export the song as audio", Message::ExportOpen),
        ("Export each track separately (stems)", Message::ExportStems),
    ]);
}

fn new_tracks(list: &mut List) {
    list.add_all([
        ("Add a synth track", Message::AddTrack(Kind::Instrument, Instrument::prism(Some("Pluck")))),
        ("Add a drum track", Message::AddTrack(Kind::Instrument, Instrument::kit())),
        (
            "Add a piano, or another real instrument",
            Message::AddTrack(Kind::Instrument, Instrument::sampler("Grand piano")),
        ),
        ("Add a sampler track", Message::AddTrack(Kind::Instrument, Instrument::sampler("Keys"))),
        ("Add an audio track: record a voice or an instrument", Message::AddTrack(Kind::Audio, Instrument::kit())),
        ("Add a group (takes the selected track)", Message::AddTrack(Kind::Group, Instrument::kit())),
        ("Add a shared effect (return) track", Message::AddTrack(Kind::Return, Instrument::kit())),
    ]);
}

fn drums(app: &App, list: &mut List) {
    if app.set.tracks.iter().any(|t| matches!(t.instrument, Instrument::Kit { .. })) {
        for (key, name) in crate::instrument::kit_pads() {
            list.add(format!("Change the {}: have another kit's", name.to_lowercase()), Message::DrumMenu(*key));
        }
    }
    if let Some((_, clip)) = app.selected.first().and_then(|c| app.set.clip(*c)) {
        let round = Message::SetLoop(clip.start, clip.start + clip.length);
        list.add("Set the song's loop round the chosen clip", round);
        if clip.audio.is_some() {
            let alike = Message::Alike(AlikeDo::To(Of::Clip(clip.id)));
            list.add(format!("Find sounds like {}, to try instead", clip.name), alike);
        }
    }
}

fn plugins(app: &App, list: &mut List) {
    list.add("Find a Bluetooth keyboard", Message::BluetoothLook(true));
    list.add("Look for plugins", Message::ScanPlugins);
    list.add("Bring in a SoundFont or SFZ instrument", Message::Font(super::super::fonts::FontDo::Pick));
    for (i, p) in app.found.iter().enumerate() {
        if p.instrument {
            list.add(format!("New track with {} ({})", p.name, p.vendor), Message::AddPlugin(i, true));
        }
        list.add(format!("Add {} ({}) to the track", p.name, p.vendor), Message::AddPlugin(i, false));
    }
}

fn help(list: &mut List) {
    list.add_all([
        ("Save this mix, to come back to", Message::SnapshotTake),
        ("Help: the tour and Wish lessons", Message::Help(Some(0))),
        ("Wish reference: everything you can write", Message::Help(Some(ui::help::REFERENCE))),
        ("First steps: a guided start", Message::FirstSteps(true)),
        ("Browse sounds, instruments and plugins", Message::SetTab(Tab::Browse)),
    ]);
}

fn chosen_track(app: &App, list: &mut List) {
    let Some(track) = app.track else { return };
    // Some of it's only to be seen in Arrange.
    let there = |m: Message| Message::MenuDo(vec![Message::SetView(View::Arrange), m]);
    list.add_all([
        ("Duplicate the track", Message::DuplicateTrack(track)),
        ("Crossfader: put this track on its left", Message::Side(track, -1)),
        ("Crossfader: put this track on its right", Message::Side(track, 1)),
        ("Delete the track", Message::RemoveTrack(track)),
        ("Rename the track", there(Message::Rename(Some(track)))),
        ("Move the track up", Message::MoveTrack(track, -1)),
        ("Move the track down", Message::MoveTrack(track, 1)),
        ("Colour the track", there(Message::TrackMenu(track))),
        ("Draw changes to the track's volume over the song", there(Message::ShowLane(track, "Volume".into()))),
        ("Draw changes to the track's pan over the song", there(Message::ShowLane(track, "Pan".into()))),
    ]);
    if app.set.track(track).is_some_and(|t| t.can_shift()) {
        list.add("Play the track a little earlier or later (track delay)", Message::ShowShift(track));
    }
    if app.set.track(track).is_some_and(|t| t.kind == Kind::Instrument) {
        for effect in crate::notefx::Does::all() {
            let name = format!("Add {}: {}", effect.name(), effect.words().to_lowercase());
            list.add(name, Message::AddNoteFx(track, effect));
        }
    }
}

/// A recording that's open, or chosen, has all this in its editor.
fn recordings(app: &App, list: &mut List) {
    let clip = app.selected.first().copied().or(app.open).and_then(|c| app.set.clip(c));
    match clip.filter(|(_, c)| c.audio.is_some()) {
        Some((_, clip)) => list.add(
            "Change a recording: fades, speed, pitch, loudness, backwards",
            Message::MenuDo(vec![Message::OpenClip(clip.id)]),
        ),
        None => list.add(
            "Change a recording (choose one first): fades, speed, pitch, loudness, backwards",
            Message::FindRecording,
        ),
    }
}

/// For a song that goes on a bar too long.
fn last_bar(app: &App, list: &mut List) {
    let (bar, start, _) = crate::time::bar_of(&app.set, app.set.length() - 1e-5);
    if bar > 0 {
        list.add("Take out the last bar, on every track", Message::RemoveBars(start, 1));
    }
}

/// The chosen track first, then the others by name.
fn each_track(app: &App, list: &mut List) {
    let others = app.set.tracks.iter().filter(|t| Some(t.id) != app.track && t.kind != Kind::Master);
    for t in app.track.and_then(|t| app.set.track(t)).into_iter().chain(others) {
        list.add(format!("Louder: turn {} up", t.name), Message::Louder(t.id, 3.0));
        list.add(format!("Quieter: turn {} down", t.name), Message::Louder(t.id, -3.0));
        list.add(format!("{} {}", if t.mute { "Unmute" } else { "Mute" }, t.name), Message::Mute(t.id));
        list.add(format!("Hear only {} (solo)", t.name), Message::Solo(t.id));
        if let Some((bar, _)) = app.next_entrance(t.id) {
            let name = format!("Bring in {} later: start at bar {bar}, silent till then", t.name);
            list.add(name, Message::ComeInLater(t.id));
        }
        if let Some((bar, _)) = app.next_exit(t.id) {
            list.add(format!("End {} sooner: stop at bar {bar}, silent from then", t.name), Message::EndEarlier(t.id));
        }
    }
    if app.hushed().is_some() {
        list.add("Hear every track again", Message::HearAll);
    }
    list.add("Faster: a higher tempo", Message::Nudge(5.0));
}

/// The sets of effects made ready for a voice, and for the whole song.
fn finished(app: &App, list: &mut List) {
    let use_set = |track: u64, set: &str| {
        Message::MenuDo(vec![
            Message::SetTab(Tab::Devices),
            Message::SelectTrack(track),
            Message::UseFx(ui::FxOf::All(track), set.into()),
        ])
    };
    let sung = |t: &&Track| t.kind == Kind::Audio;
    let chosen = app.track.and_then(|t| app.set.track(t)).filter(sung);
    if let Some(voice) = chosen.or(app.set.tracks.iter().find(sung)) {
        for set in App::ready_for(voice) {
            list.add(format!("{set}: ready-made effects for {}", voice.name), use_set(voice.id, set));
        }
    }
    let whole = "Make the whole song sound finished: held together, and loud";
    list.add(whole, use_set(app.set.master.id, "Finished song"));
}

fn key_and_speed(app: &App, list: &mut List) {
    if app.song_key().is_some() {
        list.add("Change the song's key: lower", Message::ShiftSong(-1));
        list.add("Change the song's key: higher", Message::ShiftSong(1));
    }
    match app.song_mood() {
        Some((_, true)) => list.add("Make the song major: happier and brighter", Message::TurnSong(false)),
        Some((_, false)) => list.add("Make the song minor: sadder and darker", Message::TurnSong(true)),
        None => {}
    }
    list.add("Slower: a lower tempo", Message::Nudge(-5.0));
    list.add("Start screen (new, recent, templates)", Message::ShowHome);
    list.add("History: undo steps and saved versions", Message::SetTab(Tab::History));
}

fn mixes_and_parts(app: &App, list: &mut List) {
    for (i, mix) in app.set.snapshots.iter().enumerate() {
        list.add(format!("Go to {}", mix.name), Message::SnapshotRecall(i));
        list.add(format!("Go to {} on the next bar", mix.name), Message::SnapshotLaunch(i));
    }
    for (i, part) in app.set.markers.iter().enumerate() {
        if crate::edit::part_bars(&app.set, i).is_some() {
            list.add(format!("Play {} twice", part.name), Message::PartTwice(i));
            list.add(format!("Take out {}, music and all", part.name), Message::PartOut(i));
        }
        list.add(format!("Go to {} on the next bar", part.name), Message::Launch(i));
    }
}

fn looks(app: &App, list: &mut List) {
    list.add("Bigger words and buttons", Message::Size(if big(app) { 1.45 } else { 1.2 }));
    if big(app) {
        list.add("Normal size words and buttons", Message::Size(1.0));
    }
    list.add("Light colours", Message::Paper(true));
    list.add("Dark colours", Message::Paper(false));
}

/// The chosen track's sound, and the effects it has or could have.
fn effects(app: &App, track: &Track, list: &mut List) {
    let id = track.id;
    if track.kind == Kind::Instrument && !matches!(track.instrument, Instrument::Plugin { .. }) {
        list.add("Save this sound", Message::KeepSound(Some(id)));
        list.add("Surprise me: a sound like this one", Message::Surprise(id));
    }
    list.add("Freeze the selected track to audio", Message::Freeze(id));
    list.add("Add motion: moves a knob over and over, in time", Message::AddMod(id, false));
    list.add("Add motion on each note: moves a knob when one plays", Message::AddMod(id, true));
    // The effects tracks share, that this one doesn't go through yet.
    if matches!(track.kind, Kind::Instrument | Kind::Audio | Kind::Group) {
        let shared = app.set.tracks.iter().filter(|r| r.kind == Kind::Return);
        for to in shared.filter(|r| track.sends.iter().all(|s| s.to != r.id)) {
            let name = format!("Send {} to {}: a shared effect", track.name, to.name);
            list.add(name, Message::AddSend(id, to.name.clone()));
        }
    }
    if let Some(d) = app.convolution() {
        list.add("Choose a room for Convolution: a recording of one", Message::Room(d, ui::room::RoomDo::Pick));
    }
    less_of(track, list);
    for d in crate::devices::all() {
        let words = ui::tips::EFFECTS.iter().flat_map(|e| e.1).find(|e| e.0 == d.kind).map_or(d.family, |e| e.1);
        list.add(format!("Add {}: {}", d.name, words.to_lowercase()), Message::AddDevice(id, d.kind.to_string()));
    }
}

/// What's on a track already: less of it, or none. Of two alike, the later.
fn less_of(track: &Track, list: &mut List) {
    for (i, device) in track.devices.iter().enumerate() {
        let another = track.devices[i + 1..].iter().any(|x| x.kind == device.kind);
        let Some(spec) = crate::devices::spec(&device.kind).filter(|_| !another) else { continue };
        let mix = spec.params.iter().position(|p| p.label == "Mix");
        if let Some((param, now)) = mix.and_then(|p| Some((p, *device.params.get(p)?)))
            && now > 0.02
        {
            let less = Message::LessOf(device.id, param, now * 0.6);
            list.add(format!("Less {}: turn it down, on this track", spec.name), less);
        }
        if ui::panel::effects::comparable(device) {
            let what = if device.other.is_some() {
                "hear its other settings"
            } else {
                "try other settings, and go back and forth"
            };
            list.add(format!("Compare {} (A/B): {what}", spec.name), Message::Compare(device.id));
        }
        let off = format!("Take off {}: remove the effect from this track", spec.name);
        list.add(off, Message::RemoveDevice(device.id));
    }
}

fn sounds(app: &App, list: &mut List) {
    use crate::patterns::Part;
    let bar = app.bar_here();
    for (i, pattern) in crate::patterns::ALL.iter().enumerate().filter(|p| p.1.suits(bar)) {
        let kind = match pattern.part {
            Part::Drums => "beat",
            Part::Bass => "bass line",
            Part::Chords => "chords",
            Part::Melody => "tune",
        };
        // What its name doesn't say.
        let kind = if pattern.name.contains(kind) { String::new() } else { format!(" ({kind})") };
        list.add(format!("Ready-made: {}{kind}", pattern.name), Message::UsePattern(i));
    }
    for sound in app.choices.iter().filter(|c| !c.starts_with(crate::model::GEAR)) {
        list.add(format!("New track: {sound}"), Message::UseInstrument(sound.clone(), true));
    }
}
