// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! How things that have been done are said, in the history and by Undo.

use super::*;

/// What's wrong with how loud a recording is, if anything is.
pub(super) fn loud_or_quiet(a: &Audio) -> Option<&'static str> {
    let top = |p: &(f32, f32)| p.0.abs().max(p.1.abs());
    // As loud as can be, more than once: it was louder than that, and its tops are cut off.
    if a.peaks.iter().filter(|p| top(p) >= 0.999).count() >= 3 {
        return Some("Recorded, but too loud: it may crackle. Turn the input down, or move back a little");
    }
    let most = a.peaks.iter().map(top).fold(0f32, f32::max);
    (most < 0.03).then_some("Recorded, but very quietly. Turn the input up, or move closer")
}

/// What to look at when a microphone gives silence.
pub(super) fn mic_help() -> &'static str {
    if cfg!(target_os = "macos") {
        "Is the microphone on, and allowed in System Settings, Privacy, Microphone?"
    } else {
        "Is the microphone on, and the right one chosen in Setup?"
    }
}

/// A plain chord, as it's said.
pub(crate) fn chord_name(root: u8, minor: bool) -> String {
    format!("{} {}", roll::NAMES[root as usize % 12], if minor { "minor" } else { "major" })
}

pub(super) fn step_name(m: &Message) -> String {
    if let Message::Once(m) = m {
        return step_name(m);
    }
    let d = format!("{m:?}");
    let head: String = d.chars().take_while(|c| c.is_alphanumeric()).collect();
    // As somebody would say it.
    let nicer = match head.as_str() {
        "AddMod" | "AddModOf" => "Add something that moves a knob",
        "ModExpr" => "Change a shape written in Wish",
        "ModRoute" | "KnobRoute" => "Make a knob move",
        "ModUnroute" | "ModRemove" => "Stop a knob moving",
        "ModWave" | "ModStep" | "ModStepCount" => "Change how a knob moves",
        "ModSet" | "ModDepth" | "ModFollow" | "ModOn" => "Change how a knob moves",
        "MidiIn" => "Tie a controller to a knob",
        "RemoveMapping" => "Untie a controller",
        "InstParam" | "DeviceParam" => "Turn a knob",
        "SetInstrument" | "NextSound" => "Change a track's sound",
        "ScriptBake" => "Turn code into clips",
        "GiveBack" => "Give a track back to Wish",
        "ScriptRun" => "Run the code",
        "TurnNumber" | "LookedOver" => "Turn a number in the code",
        "DeleteSelected" => "Delete what was chosen",
        "RemoveTrack" => "Delete a track",
        "AddTrack" => "Add a track",
        "MoveTrack" | "TrackOver" => "Move a track",
        "DuplicateTrack" => "Copy a track",
        "RenameTrack" => "Rename a track",
        "TrackColor" | "ClipColor" => "Change a colour",
        "CreateClip" | "GridAdd" => "Add a clip",
        "ReadyMade" | "UsePattern" => "Add a ready-made part",
        "MoveClips" => "Move clips",
        "TrimClip" => "Change a clip's length",
        "RenameClip" => "Rename a clip",
        "ClipMute" => "Silence a clip",
        "HearAll" => "Hear every track",
        "TurnDown" => "Turn the song down",
        "Split" | "SplitAt" => "Split a clip",
        "EmptyBar" => "Leave a bar empty",
        "ComeInLater" => "Bring a track in later",
        "EndEarlier" => "End a track sooner",
        "Join" => "Join clips",
        "Duplicate" => "Copy what was chosen",
        "Paste" => "Paste",
        "AddNote" => "Add a note",
        "DeleteNote" => "Delete a note",
        "MoveNotes" => "Move notes",
        "ResizeNotes" => "Change how long notes are",
        "SetVelocity" => "Change how hard notes are",
        "Nudge" | "Tap" | "TempoSubmit" => "Change the speed",
        "AddTempo" => "Change speed part-way",
        "RemoveTempo" => "Take out a change of speed",
        "Volume" => "Change a volume",
        "Pan" => "Move a sound left or right",
        "Shift" => "Play a track earlier or later",
        "Mute" => "Mute or unmute",
        "Solo" => "Solo or unsolo",
        "Arm" => "Pick a track to record",
        "AddDevice" => "Add an effect",
        "RemoveDevice" => "Take off an effect",
        "MoveDevice" => "Move an effect",
        "DeviceOn" => "Switch an effect on or off",
        "Compare" => "Compare an effect's settings",
        "CompareCopy" => "Copy an effect's settings to its others",
        "CompareKeep" => "Keep one of an effect's settings",
        "AddSend" | "SendLevel" => "Change what a shared effect gets",
        "RemoveSend" => "Stop sending to a shared effect",
        "AddPoint" | "MovePoint" | "BendPoint" | "LaneShape" => "Draw how a knob moves",
        "RemovePoint" | "ClearLane" => "Rub out how a knob moves",
        "ToggleLoop" | "SetLoop" | "LoopPart" => "Change the loop",
        "ToggleMetronome" => "Switch the click on or off",
        "HitPlays" => "Change how often a hit plays",
        "GridPaint" => "Change a drum step",
        "Record" | "Stop" => "Record",
        "UseTake" | "CompTake" => "Choose a take",
        "New" => "Start a new project",
        "Template" => "Start from a template",
        "SetName" => "Rename the project",
        "InsertBars" => "Add bars",
        "RemoveBars" => "Take out bars",
        "RepeatBars" => "Repeat bars",
        "MakeSong" => "Make it a song",
        "Balanced" => "Balance the tracks",
        "InTime" => "Tidy what was played",
        "OnlyNew" => "Keep only what was just played",
        "PutBack" => "Put a sound back as it came",
        "Louder" => "Change the volume",
        "LessOf" => "Turn down an effect",
        "AnotherOne" => "Try another beat or tune",
        "FillPart" => "Repeat a clip through its part",
        "MatchTwins" => "Change copies to match",
        "ImportAudio" | "SoundsLoaded" => "Bring in a sound",
        "AddScene" => "Add a scene",
        "SceneDelete" => "Delete a scene",
        "SceneName" | "SceneRename" => "Rename a scene",
        "AddMarker" => "Name a part",
        "RemoveMarker" => "Take off a part's name",
        "AddLayer" => "Add a layer",
        "Hears" => "Change what a layer plays",
        "PlayMade" => "Add a track for a plugin's notes",
        "AddMeter" | "MeterAt" | "BeatsPerBar" => "Change the beats in a bar",
        "RemoveMeter" => "Take out a change of beats",
        "TempoAt" | "TempoSmooth" | "WarpBpm" => "Change the speed",
        "AddNoteFx" | "NoteFx" => "Change what's done to the notes",
        "RemoveNoteFx" => "Take off a note effect",
        "AddTo" | "ImportMidi" | "MidiFile" => "Bring in notes",
        "BeatsFound" | "PinIn" | "PinTo" => "Line a recording up with the beat",
        "PinOut" => "Take out a pin",
        "FollowClip" => "Have the song follow a recording",
        "Carry" => "Have a clip move a knob",
        "ClipBars" => "Change a clip's length",
        "ClipLoop" => "Repeat a clip",
        "ClipFadeIn" | "ClipFadeOut" => "Fade a clip",
        "ClipGain" | "Normalize" => "Change how loud a clip is",
        "ClipReverse" => "Turn a clip backwards",
        "ClipRun" | "ClipCode" | "ClipWish" => "Write notes with code",
        "ClipStretch" | "ClipWarp" => "Stretch a clip",
        "ClipTranspose" => "Move a clip higher or lower",
        "Collect" => "Copy the sounds beside the song",
        "CountIn" => "Change the count-in",
        "Crossfade" | "Side" => "Change the crossfader",
        "Cue" => "Hear a track in the headphones",
        "DrawUnder" | "WipeUnder" => "Draw under the notes",
        "Feel" | "TakeFeel" | "Swing" => "Change the feel",
        "FilmGone" => "Take the film away",
        "FilmHere" | "FilmBring" | "FilmOpened" => "Bring in a film",
        "FilmSound" => "Bring in the film's sound",
        "FitScale" => "Fit notes to the scale",
        "Fold" => "Fold or unfold a group",
        "FreezeDone" | "Freeze" => "Freeze a track",
        "ToAudio" => "Turn a track into a recording",
        "GridAccent" | "GridFlam" | "GridChance" => "Change a drum step",
        "GridWait" | "Launching" => "Change when clips start",
        "GridFromSong" => "Fill the grid from the song",
        "GridToSong" => "Put the grid in the song",
        "GridTake" | "GridMove" | "ClipToGrid" => "Move a clip in the grid",
        "Humanize" => "Loosen the timing",
        "Quantize" => "Tidy the timing",
        "Legato" => "Join the notes up",
        "Transpose" => "Move notes higher or lower",
        "FadeOut" => "Fade out the end",
        "ShiftSung" => "Move the recordings to the song's key",
        "TurnSong" => "Turn the song minor or major",
        "ShiftSong" => "Move the whole song higher or lower",
        "Arpeggio" | "Chop" | "Ornament" | "Strum" | "Chord" => "Rework the notes",
        "SwapChord" => "Change a chord",
        "Idea" => "Try an idea",
        "BringIn" => "Bring in tracks",
        "ImportedProject" | "Opened" | "OpenPath" => "Open a project",
        "Newer" | "RestoreAutosave" => "Go to a later version",
        "KeepSoundAs" | "KeepSound" => "Save a sound",
        "Keyboard" => "Choose what plays a track",
        "LaneOn" | "Automate" | "ShowLane" | "HideLane" => "Change what moves a knob",
        "ModName" => "Name a knob",
        "NotesHeard" => "Turn a recording into notes",
        "Output" => "Choose where a track goes",
        "DrumFrom" => "Change a drum",
        "Alike" => "Try a sound like it",
        "PadSound" | "Zone" | "ZonesFromRead" | "KeysFromRead" | "SampleNote" | "SampleHold" | "StudioSample" => {
            "Change a track's recordings"
        }
        "Drone" => "Change a drone's recordings",
        "Room" => "Change the room",
        "KeysFromClip" => "Make a recording playable",
        "RecordFrom" => "Choose what a track records",
        "RenameMarker" => "Rename a part",
        "CutMarked" => "Take out part of a recording",
        "PartTwice" => "Play a part twice",
        "PartOut" => "Take out a part",
        "PartLater" => "Move a part",
        "MoveMarker" => "Move where a part begins",
        "SendPre" => "Change what a shared effect gets",
        "Sidechain" => "Choose what an effect listens to",
        "SpeaksWith" => "Choose what a vocoder speaks with",
        "SliceEvery" | "SliceTransients" => "Slice a recording",
        "Snap" | "Grid" => "Change what clips snap to",
        "SnapshotRecall" | "SnapshotLaunch" => "Go to a saved mix",
        "SnapshotRemove" => "Delete a saved mix",
        "SnapshotRename" => "Rename a saved mix",
        "SnapshotTake" => "Save a mix",
        "SplitOut" => "Give a drum its own track",
        "PartsMade" => "Take a recording apart",
        "Surprise" => "Make a surprise sound",
        "Together" => "Edit a group as one",
        "TogglePunch" | "PunchSet" => "Change where recording happens",
        "Tuning" | "TuningRead" | "TuningRoot" => "Change the tuning",
        "UseScript" | "UseWish" | "Lesson" | "WishFile" | "ReplRun" => "Bring in some code",
        "BackToVersion" => "Go back to a version",
        "Undo" | "UndoTo" => "Undo",
        "UseFx" | "PresetLoad" => "Use a saved effect",
        "UseInstrument" => "Change a track's sound",
        "AddPlugin" => "Add a plugin",
        "AddSample" | "AudioLoaded" => "Bring in a sound",
        "XyMove" | "XyTarget" => "Change the Stage's box",
        "StudioSet" | "StudioMover" | "StudioTurn" | "StudioWave" | "StudioShape" | "StudioFilter" | "StudioEffect"
        | "StudioWaveOf" | "StudioChop" | "StudioCorner" | "StudioBlend" | "StudioMood" | "StudioDot" | "StudioToy"
        | "StudioTune" | "StudioPiece" => "Change the sound in the Studio",
        "StudioKeep" | "StudioTape" | "LoopKeep" => "Put it in the song",
        "Gear" => "Change the gear on a track",
        "LostFound" => "Find lost sounds",
        "KeepPlayed" => "Keep what was played",
        "Cut" => "Cut",
        "SplitParts" | "SplitChosen" => "Take a recording apart",
        "ModSelect" => "Change how a knob moves",
        // A button that comes to this wants a name of its own: a test says so.
        _ => NAMELESS,
    };
    nicer.into()
}

/// What went wrong with some files: the first of them, and how many more.
pub(super) fn few(failed: &[String]) -> String {
    match failed {
        [] => String::new(),
        [one] => one.clone(),
        [one, rest @ ..] => format!("{one}. {} more had trouble too", rest.len()),
    }
}

/// What a step did, and in brackets what to: "change the volume (Drums)".
pub(super) fn with(did: Option<&str>, to: Option<&str>) -> Option<String> {
    let did = did?.to_lowercase();
    Some(match to {
        Some(to) if !did.is_empty() && !to.is_empty() => format!("{did} ({to})"),
        _ => did,
    })
}

impl App {
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// What there is to undo, the last thing first.
    pub fn history_names(&self) -> Vec<String> {
        self.history.names().map(String::from).collect()
    }
}
