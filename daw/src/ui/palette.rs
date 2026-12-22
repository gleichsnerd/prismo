// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The command palette (Cmd/Ctrl+K): every command by name, with its keys, filtered as you
//! type. Adding a device or a track, opening a view, any edit.

use super::{App, Message, Tab, View};
use crate::model::{Instrument, Kind};

/// The commands matching a query: name, keys, and what it does.
pub fn matches(app: &App, query: &str) -> Vec<(String, String, Message)> {
    let mut all: Vec<(String, String, Message)> = vec![
        ("Play or pause".into(), "Space".into(), Message::TogglePlay),
        ("Stop".into(), "".into(), Message::Stop),
        ("Record".into(), "R".into(), Message::Record),
        ("Go to the start".into(), "Home".into(), Message::ToStart),
        ("Loop on or off".into(), "L".into(), Message::ToggleLoop),
        ("Punch in on or off".into(), "".into(), Message::TogglePunch),
        ("Metronome on or off".into(), "".into(), Message::ToggleMetronome),
        ("Write automation while playing".into(), "".into(), Message::AutoWrite),
        ("Undo".into(), "Cmd+Z".into(), Message::Undo),
        ("Redo".into(), "Shift+Cmd+Z".into(), Message::Redo),
        ("Split clips at the playhead".into(), "Cmd+E".into(), Message::Split),
        ("Join clips".into(), "Cmd+J".into(), Message::Join),
        ("Duplicate".into(), "Cmd+D".into(), Message::Duplicate),
        ("Copy".into(), "Cmd+C".into(), Message::Copy),
        ("Cut".into(), "Cmd+X".into(), Message::Cut),
        ("Paste at the playhead".into(), "Cmd+V".into(), Message::Paste),
        ("Delete".into(), "Delete".into(), Message::DeleteSelected),
        ("Mute clips".into(), "M".into(), Message::ClipMute),
        ("Quantize notes".into(), "Q".into(), Message::Quantize),
        ("Legato notes".into(), "".into(), Message::Legato),
        ("Humanize notes".into(), "".into(), Message::Humanize),
        ("Notes into the scale".into(), "".into(), Message::FitScale),
        ("Select all notes".into(), "Cmd+A".into(), Message::SelectAllNotes),
        ("Transpose up an octave".into(), "Shift+Up".into(), Message::Transpose(12)),
        ("Transpose down an octave".into(), "Shift+Down".into(), Message::Transpose(-12)),
        ("Step input".into(), "".into(), Message::StepInput),
        ("Arrangement".into(), "Cmd+1".into(), Message::SetView(View::Arrange)),
        ("Mixer".into(), "Cmd+2".into(), Message::SetView(View::Mixer)),
        ("Sound and effects of the track".into(), "".into(), Message::SetTab(Tab::Devices)),
        ("Clip editor".into(), "".into(), Message::SetTab(Tab::Editor)),
        ("Tempo, time signatures and markers".into(), "".into(), Message::SetTab(Tab::Song)),
        ("Setup: audio and MIDI input".into(), "".into(), Message::SetTab(Tab::Setup)),
        ("Wish: the project's script".into(), "".into(), Message::SetTab(Tab::Script)),
        ("Run the script".into(), "Cmd+Enter".into(), Message::ScriptRun),
        ("Stop the script's loops".into(), "".into(), Message::ScriptStop),
        ("Bake the script into clips".into(), "".into(), Message::ScriptBake),
        ("Show or hide the panel".into(), "Tab".into(), Message::TogglePanel),
        ("Add a marker at the playhead".into(), "".into(), Message::AddMarker(app.playhead)),
        ("Add a tempo change at the playhead".into(), "".into(), Message::AddTempo),
        ("Add a time signature change".into(), "".into(), Message::AddMeter),
        ("New project".into(), "".into(), Message::New),
        ("Open a project".into(), "Cmd+O".into(), Message::Open),
        ("Save".into(), "Cmd+S".into(), Message::Save),
        ("Save as".into(), "Shift+Cmd+S".into(), Message::SaveAs),
        ("Collect and save".into(), "".into(), Message::Collect),
        ("Import audio".into(), "Cmd+I".into(), Message::ImportAudio),
        ("Import a MIDI file".into(), "".into(), Message::ImportMidi),
        ("Export a MIDI file".into(), "".into(), Message::ExportMidi),
        ("Export a DAWproject (for other DAWs)".into(), "".into(), Message::ExportProject),
        ("Open a project from another DAW (DAWproject)".into(), "".into(), Message::ImportProject),
        ("Export the song as audio".into(), "".into(), Message::Bounce),
        ("Export each track separately (stems)".into(), "".into(), Message::ExportStems),
        ("Add a synth track".into(), "".into(), Message::AddTrack(Kind::Instrument, Instrument::prism(Some("Pluck")))),
        ("Add a drum track".into(), "".into(), Message::AddTrack(Kind::Instrument, Instrument::kit())),
        ("Add a sampler track".into(), "".into(), Message::AddTrack(Kind::Instrument, Instrument::sampler("Keys"))),
        ("Add an audio track".into(), "".into(), Message::AddTrack(Kind::Audio, Instrument::kit())),
        ("Add a group (takes the selected track)".into(), "".into(), Message::AddTrack(Kind::Group, Instrument::kit())),
        ("Add a shared effect (return) track".into(), "".into(), Message::AddTrack(Kind::Return, Instrument::kit())),
    ];
    all.push(("Look for plugins".into(), "".into(), Message::ScanPlugins));
    for (i, p) in app.found.iter().enumerate() {
        if p.instrument {
            all.push((format!("New track with {} ({})", p.name, p.vendor), "".into(), Message::AddPlugin(i, true)));
        }
        all.push((format!("Add {} ({}) to the track", p.name, p.vendor), "".into(), Message::AddPlugin(i, false)));
    }
    all.push(("Take a mix snapshot".into(), "".into(), Message::SnapshotTake));
    all.push(("Help: the tour, Wish lessons, keys".into(), "F1".into(), Message::Help(Some(0))));
    all.push(("First steps: a guided start".into(), "".into(), Message::FirstSteps(true)));
    all.push(("Browse sounds, instruments and plugins".into(), "".into(), Message::SetTab(super::Tab::Browse)));
    if let Some(t) = app.track {
        all.push(("Duplicate the track".into(), "".into(), Message::DuplicateTrack(t)));
        all.push(("Delete the track".into(), "".into(), Message::RemoveTrack(t)));
    }
    all.push(("Start screen (new, recent, templates)".into(), "".into(), Message::ShowHome));
    all.push(("History: undo steps and saved versions".into(), "".into(), Message::SetTab(super::Tab::History)));
    all.push(("Export audio…".into(), "".into(), Message::ExportOpen));
    for (i, m) in app.set.snapshots.iter().enumerate() {
        all.push((format!("Recall {}", m.name), "".into(), Message::SnapshotRecall(i)));
        all.push((format!("Launch {} on the next bar", m.name), "".into(), Message::SnapshotLaunch(i)));
    }
    for (i, m) in app.set.markers.iter().enumerate() {
        all.push((format!("Launch {} on the next bar", m.name), "".into(), Message::Launch(i)));
    }
    all.push(("Light colours".into(), "".into(), Message::Paper(true)));
    all.push(("Dark colours".into(), "".into(), Message::Paper(false)));
    if let Some(t) = app.track {
        all.push(("Freeze the selected track to audio".into(), "".into(), Message::Freeze(t)));
        all.push(("Add an LFO to the selected track".into(), "".into(), Message::AddMod(t, false)));
        all.push(("Add an envelope to the selected track".into(), "".into(), Message::AddMod(t, true)));
        for d in crate::devices::all() {
            let what = super::tips::EFFECTS.iter().flat_map(|e| e.1).find(|e| e.0 == d.kind).map(|e| e.1);
            all.push((
                format!("Add {}: {}", d.name, what.unwrap_or(d.family).to_lowercase()),
                "".into(),
                Message::AddDevice(t, d.kind.to_string()),
            ));
        }
    }
    let q = query.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    // every word must appear; those that start a word in the name rank first
    let mut scored: Vec<(usize, (String, String, Message))> = all
        .into_iter()
        .filter_map(|c| {
            let n = c.0.to_lowercase();
            if !words.iter().all(|w| n.contains(w)) {
                return None;
            }
            let starts =
                words.iter().filter(|w| n.split(|ch: char| !ch.is_alphanumeric()).any(|x| x.starts_with(*w))).count();
            Some((words.len() - starts, c))
        })
        .collect();
    scored.sort_by_key(|(miss, _)| *miss);
    scored.into_iter().map(|(_, (n, k, m))| (n, super::tips::keys(&k), m)).collect()
}
