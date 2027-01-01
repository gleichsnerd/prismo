// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What an agent may do of what's in Find: whatever Undo can take back, and playing. Saving the song is a request of
//! its own, which looks after what was in the file (`save_for_agent`). Opening, closing, exporting, recording and Setup
//! are left to whoever's song it is, and so is anything that waits for an answer in the window, since there may be
//! nobody there to give one.
//!
//! A command has to be put on one side or the other here: a test fails for one that isn't, and until it is, agents
//! can't use it. The same is said in `docs/agents.md`.

use super::{Message, Tab};

/// Whether an agent may: if not, why, and what to do instead. None: nobody's said.
pub(super) fn may(message: &Message) -> Option<Result<(), &'static str>> {
    use Message as M;
    Some(match message {
        // Several at once are only as free as the least of them.
        M::MenuDo(all) => return all.iter().map(may).find(|m| *m != Some(Ok(()))).unwrap_or(Some(Ok(()))),
        M::Once(m) => return may(m),
        M::TogglePlay
        | M::Stop
        | M::ToStart
        | M::ToggleLoop
        | M::ToggleMetronome
        | M::SetLoop(..)
        | M::Launch(..)
        | M::ScriptStop => Ok(()),
        // To clips and notes
        M::NextSound
        | M::Split
        | M::EmptyBar(..)
        | M::Join
        | M::Duplicate
        | M::Paste
        | M::DeleteSelected
        | M::ClipMute
        | M::ClipLoop
        | M::Quantize
        | M::Legato
        | M::Humanize
        | M::FitScale
        | M::SelectAll
        | M::Transpose(..)
        | M::ScriptBake
        | M::GiveBack(..) => Ok(()),
        // To the song
        M::MakeSong
        | M::Balance
        | M::InsertBars(..)
        | M::RemoveBars(..)
        | M::FadeOut
        | M::AddMarker(..)
        | M::AddTempo
        | M::AddMeter
        | M::Nudge(..)
        | M::ShiftSong(..)
        | M::TurnSong(..)
        | M::SnapshotTake
        | M::SnapshotRecall(..)
        | M::SnapshotLaunch(..)
        | M::PartTwice(..)
        | M::PartOut(..) => Ok(()),
        // To its tracks
        M::AddTrack(..)
        | M::DuplicateTrack(..)
        | M::RemoveTrack(..)
        | M::MoveTrack(..)
        | M::SelectTrack(..)
        | M::Side(..)
        | M::Louder(..)
        | M::Mute(..)
        | M::Solo(..)
        | M::HearAll
        | M::ComeInLater(..)
        | M::EndEarlier(..)
        | M::AddPlugin(..)
        | M::Surprise(..)
        | M::UsePattern(..)
        | M::UseInstrument(..)
        | M::AddNoteFx(..)
        | M::AddMod(..)
        | M::AddSend(..)
        | M::AddDevice(..)
        | M::RemoveDevice(..)
        | M::LessOf(..)
        | M::Compare(..)
        | M::UseFx(..) => Ok(()),
        // Setup and what's kept between songs come before looking about.
        M::SetTab(Tab::Setup)
        | M::MoreSetup(..)
        | M::TestSound
        | M::BluetoothLook(..)
        | M::ScanPlugins
        | M::Size(..)
        | M::Paper(..)
        | M::FullScreen => Err("Setup is left to whoever's at the window"),
        // What's to be seen, which is changed back as easily.
        M::SetView(..)
        | M::SetTab(..)
        | M::Zoom { .. }
        | M::ZoomAll
        | M::TogglePanel
        | M::OpenClip(..)
        | M::OpenLoops(..)
        | M::HowHard
        | M::ShowLane(..)
        | M::ShowShift(..)
        | M::GoBack
        | M::BrowseShelf(..)
        | M::FindSound
        | M::FindRecording => Ok(()),
        M::Undo | M::Redo => Err("Undo and redo are requests of their own, and not for a script"),
        M::AskCompress(..) | M::Compress(..) => {
            Err("Letting go of a song's history is left to whoever's song it is, since Undo can't bring it back")
        }
        M::Save | M::SaveAs | M::SaveBare | M::Collect | M::SaveWish(..) | M::KeepSound(..) => {
            Err("Saving is a request of its own, save, and not for a script")
        }
        M::New | M::Open | M::WishOpen | M::ShowHome | M::Close(..) => {
            Err("Opening and closing songs is left to whoever's song it is")
        }
        M::ExportOpen | M::ExportStems | M::ExportMidi | M::ExportProject | M::MakeLibrary => {
            Err("Exporting is left to whoever's song it is")
        }
        M::Freeze(..) | M::SplitChosen => Err("This writes sound files, which Undo can't take back"),
        M::ImportAudio
        | M::ImportMidi
        | M::ImportProject
        | M::BringFind
        | M::FilmPick
        | M::ShowSong
        | M::Room(..)
        | M::Font(..) => Err("This opens a window to choose a file in, and there may be nobody there to choose"),
        M::Record | M::TogglePunch | M::AutoWrite | M::KeepPlayed => Err("Recording is left to whoever's song it is"),
        M::ScriptRun => Err("Running what's in the Wish tab is a request of its own, run_script"),
        M::Copy | M::Cut => {
            Err("What's been copied is left as it is. Duplicate makes another, and Delete takes one out")
        }
        M::OtherChords
        | M::DrumMenu(..)
        | M::Alike(..)
        | M::StepInput
        | M::LoopClip
        | M::TogglePiano
        | M::Tap
        | M::Rename(..)
        | M::NameSong
        | M::TrackMenu(..)
        | M::Help(..)
        | M::FirstSteps(..) => {
            Err("This is for somebody at the window to go on with. Write what it's to come to as Wish")
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    /// Songs with something of everything that brings commands with it.
    fn all_there_is() -> Vec<(String, Message)> {
        let mut app = App::new(Set::demo(), None, false);
        app.early = early::Flags::all();
        for kind in [Kind::Audio, Kind::Group, Kind::Return] {
            let _ = app.update(Message::AddTrack(kind, Instrument::kit()));
        }
        let _ = app.update(Message::SnapshotTake);
        let _ = app.update(Message::AddMarker(0.0));
        let _ = app.update(Message::AddMarker(8.0));
        let solo = app.set.tracks[0].id;
        let _ = app.update(Message::Solo(solo));
        app.big = 1.45;
        let plugin = |name: &str, instrument| crate::clap_host::Info {
            path: "a.clap".into(),
            id: name.into(),
            name: name.into(),
            vendor: "Me".into(),
            instrument,
        };
        app.found = vec![plugin("One", true), plugin("Two", false)];
        let mut all = vec![];
        let ids: Vec<u64> = app.set.tracks.iter().map(|t| t.id).chain([app.set.master.id]).collect();
        for id in ids {
            for d in crate::devices::all() {
                app.set.add_device(id, d.kind);
            }
            app.track = Some(id);
            let clip = app.set.track(id).and_then(|t| t.clips.first()).map(|c| c.id);
            app.selected = clip.into_iter().collect();
            all.extend(palette::every(&app));
        }
        all
    }

    /// Whatever's in Find is on one side or the other.
    #[test]
    fn every_command_is_allowed_or_isnt() {
        let all = all_there_is();
        assert!(all.len() > 500, "{}", all.len());
        let unsaid: std::collections::BTreeSet<_> =
            all.iter().filter(|c| may(&c.1).is_none()).map(|c| format!("{}: {:?}", c.0, c.1)).collect();
        assert!(unsaid.is_empty(), "say in limits.rs whether an agent may:\n{unsaid:#?}");
    }

    /// None that's allowed would have the window ask for something, or write a file.
    #[test]
    fn whats_allowed_can_be_undone() {
        let names = |ok: bool| -> std::collections::HashSet<String> {
            all_there_is().into_iter().filter(|c| may(&c.1).is_some_and(|m| m.is_ok() == ok)).map(|c| c.0).collect()
        };
        let no = names(false);
        for name in [
            "Save",
            "Save as",
            "New project",
            "Open a project",
            "Close Prismo",
            "Record",
            "Export the song as audio",
            "Export a MIDI file",
            "Import audio",
            "Setup: audio and MIDI input",
            "Run the script",
            "Collect and save",
            "Freeze the selected track to audio",
            "Start screen (new, recent, templates)",
            "Rename the track",
        ] {
            assert!(no.contains(name), "{name}");
        }
        let yes = names(true);
        for name in ["Play or pause", "Mute Bass", "Add a drum track", "Delete the track", "Mixer"] {
            assert!(yes.contains(name), "{name}");
        }
    }
}
