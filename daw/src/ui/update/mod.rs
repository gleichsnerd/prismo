// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What each message does. There are hundreds, so each belongs to an area, and each area has a file:
//! to find what a button does, look its message up in [`area`].
//!
//! A new message has to be given an area before this compiles, and then a place in that area's file.

use super::*;

mod asking;
mod browsing;
mod clips;
mod effects;
mod files;
mod films;
mod moving;
mod notes;
mod playing;
mod recording;
mod recordings;
pub(super) mod scripts;
mod setup;
mod song;
mod sounds;
mod squares;
mod tracks;
mod windows;

/// What a message is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Area {
    Asking,
    Windows,
    Playing,
    Recording,
    Song,
    Tracks,
    Sounds,
    Effects,
    Moving,
    Clips,
    Recordings,
    Notes,
    Squares,
    Browsing,
    Films,
    Files,
    Setup,
    Scripts,
}

fn area(message: &Message) -> Area {
    use Message as M;
    match message {
        M::Noop
        | M::OpenMenu(..)
        | M::MenuPage(..)
        | M::HitMenu(..)
        | M::NoteMenu(..)
        | M::NotesMenu
        | M::TrackMenu(..)
        | M::KnobMenu(..)
        | M::MenuDo(..)
        | M::CloseMenu
        | M::Dismiss
        | M::DrumMenu(..)
        | M::KnobStill
        | M::OpenPalette
        | M::PaletteQuery(..)
        | M::PaletteRun(..)
        | M::ClosePalette
        | M::PaletteWhere
        | M::GoTo(..)
        | M::GoBack
        | M::Spotted(..)
        | M::SpotLook
        | M::Help(..)
        | M::Lesson(..)
        | M::FirstSteps(..)
        | M::ShowMe
        | M::NextStep(..)
        | M::KeyAsked(..)
        | M::Key(..)
        | M::Seen(..)
        | M::Look
        | M::RoundTo(..)
        | M::Answered(..)
        | M::Reader(..)
        | M::Front(..)
        | M::SplashNext(..)
        | M::SplashSkip
        | M::ReaderReady => Area::Asking,
        M::Resizing(..)
        | M::Resized(..)
        | M::Size(..)
        | M::Paper(..)
        | M::Scale(..)
        | M::LanesScrolled(..)
        | M::FullScreen
        | M::SetView(..)
        | M::SetTab(..)
        | M::TogglePanel
        | M::Zoom { .. }
        | M::Scroll(..)
        | M::ZoomAll
        | M::AllFx(..)
        | M::InstGroup(..)
        | M::ParamFilter(..)
        | M::WindowClosed(..)
        | M::HomeClose
        | M::ShowHome
        | M::Close(..)
        | M::Newer(..)
        | M::MoreSetup(..)
        | M::MoreTracks(..)
        | M::XyTarget(..)
        | M::XyMove(..)
        | M::DrumView
        | M::AllDrums(..) => Area::Windows,
        M::TogglePlay
        | M::Stop
        | M::ToStart
        | M::LoopClip
        | M::LoopAlone
        | M::LoopBeats(..)
        | M::ToggleLoop
        | M::ToggleMetronome
        | M::CountIn(..)
        | M::SetLoop(..)
        | M::Seek(..)
        | M::Tick
        | M::TempoInput(..)
        | M::Draft(..)
        | M::Drafted(..)
        | M::DraftDrop
        | M::TempoSubmit
        | M::Nudge(..)
        | M::Tap
        | M::Swing(..)
        | M::Snap(..)
        | M::TestSound
        | M::Cue(..)
        | M::TogglePiano
        | M::Piano(..)
        | M::PianoOff => Area::Playing,
        M::Record
        | M::TogglePunch
        | M::PunchSet(..)
        | M::RecordFrom(..)
        | M::UseTake(..)
        | M::CompTake(..)
        | M::KeepPlayed
        | M::Once(..)
        | M::OnlyNew
        | M::InTime
        | M::Loop(..)
        | M::LoopKeep(..) => Area::Recording,
        M::AddMarker(..)
        | M::RemoveMarker(..)
        | M::PartTwice(..)
        | M::PartOut(..)
        | M::PartLater(..)
        | M::MoveMarker(..)
        | M::RenameMarker(..)
        | M::TempoSmooth(..)
        | M::InsertBars(..)
        | M::RemoveBars(..)
        | M::RepeatBars(..)
        | M::MakeSong
        | M::AddTempo
        | M::TempoAt(..)
        | M::RemoveTempo(..)
        | M::AddMeter
        | M::MeterAt(..)
        | M::RemoveMeter(..)
        | M::BeatsPerBar(..)
        | M::NameSong
        | M::SetName(..)
        | M::ShiftSong(..)
        | M::TurnSong(..)
        | M::ShiftSung
        | M::FadeOut
        | M::SnapshotTake
        | M::SnapshotRecall(..)
        | M::SnapshotLaunch(..)
        | M::SnapshotRemove(..)
        | M::SnapshotRename(..)
        | M::Balance
        | M::Balanced(..)
        | M::Tuning(..)
        | M::TuningRead(..)
        | M::TuningRoot(..) => Area::Song,
        M::OpenTrack(..)
        | M::Rename(..)
        | M::NameBack
        | M::DuplicateTrack(..)
        | M::ComeInLater(..)
        | M::EndEarlier(..)
        | M::AddTrack(..)
        | M::RemoveTrack(..)
        | M::SelectTrack(..)
        | M::NamePress(..)
        | M::RenameTrack(..)
        | M::Mute(..)
        | M::Solo(..)
        | M::TurnDown
        | M::HearAll
        | M::Side(..)
        | M::Crossfade(..)
        | M::Arm(..)
        | M::Volume(..)
        | M::Pan(..)
        | M::Shift(..)
        | M::ShowShift(..)
        | M::Released
        | M::Output(..)
        | M::Fold(..)
        | M::TrackColor(..)
        | M::TrackHold(..)
        | M::TrackOver(..)
        | M::PickUp(..)
        | M::PutDown(..)
        | M::DropIn(..)
        | M::DropOn(..)
        | M::ButtonDown
        | M::ButtonUp
        | M::TrackDrop
        | M::MoveTrack(..)
        | M::AddSend(..)
        | M::SendLevel(..)
        | M::SendPre(..)
        | M::RemoveSend(..)
        | M::Louder(..)
        | M::LessOf(..)
        | M::Freeze(..)
        | M::FreezeDone(..)
        | M::AddLayer(..)
        | M::SplitOut(..)
        | M::PlayMade(..)
        | M::Hears(..)
        | M::Keyboard(..)
        | M::Together(..) => Area::Tracks,
        M::SetInstrument(..)
        | M::NextSound
        | M::StudioPage(..)
        | M::StudioPad(..)
        | M::StudioTurn(..)
        | M::StudioSet(..)
        | M::StudioMover(..)
        | M::StudioCorner(..)
        | M::StudioBlend(..)
        | M::StudioTune(..)
        | M::StudioToy(..)
        | M::StudioMood(..)
        | M::StudioDot(..)
        | M::StudioKeep
        | M::StudioTape(..)
        | M::StudioWave(..)
        | M::StudioMoves(..)
        | M::StudioGo(..)
        | M::StudioShape(..)
        | M::StudioFilter(..)
        | M::StudioEffect(..)
        | M::StudioWaveOf(..)
        | M::StudioChop(..)
        | M::StudioPiece(..)
        | M::StudioSample(..)
        | M::StudioKey(..)
        | M::KeepSound(..)
        | M::KeepName(..)
        | M::KeepSoundAs
        | M::ForgetSound(..)
        | M::Surprise(..)
        | M::KeysFromClip(..)
        | M::KeysPick
        | M::ZonesPick
        | M::ZonesFromFiles(..)
        | M::ZonesFromRead(..)
        | M::Zone(..)
        | M::KeysFromFile(..)
        | M::KeysFromRead(..)
        | M::SampleNote(..)
        | M::SampleHold(..)
        | M::Drone(..)
        | M::Font(..)
        | M::InstParam(..)
        | M::DrumFrom(..)
        | M::PadSound(..)
        | M::PutBack(..)
        | M::PresetSave(..)
        | M::PresetLoad(..) => Area::Sounds,
        M::UseFx(..)
        | M::KeepFx(..)
        | M::KeepFxName(..)
        | M::KeepFxAs
        | M::ForgetFx
        | M::AddDevice(..)
        | M::AddTo(..)
        | M::ShowPart(..)
        | M::RemoveDevice(..)
        | M::DeviceOn(..)
        | M::Compare(..)
        | M::CompareCopy(..)
        | M::CompareKeep(..)
        | M::MoveDevice(..)
        | M::DeviceParam(..)
        | M::Sidechain(..)
        | M::Room(..)
        | M::SpeaksWith(..)
        | M::AddNoteFx(..)
        | M::NoteFx(..)
        | M::RemoveNoteFx(..)
        | M::ScanPlugins
        | M::PluginsFound(..)
        | M::AddPlugin(..)
        | M::PluginWindow(..)
        | M::PluginWindowOpened(..)
        | M::PluginParent(..)
        | M::Sandbox(..)
        | M::LineUpBox(..) => Area::Effects,
        M::AddMod(..)
        | M::AddModOf(..)
        | M::ModSelect(..)
        | M::ModFollow(..)
        | M::ModStep(..)
        | M::ModStepCount(..)
        | M::ModExpr(..)
        | M::ModSet(..)
        | M::ModWave(..)
        | M::ModName(..)
        | M::KnobRoute(..)
        | M::ModRoute(..)
        | M::ModDepth(..)
        | M::ModUnroute(..)
        | M::ModOn(..)
        | M::ModRemove(..)
        | M::ShowLane(..)
        | M::HideLane(..)
        | M::LaneOn(..)
        | M::LaneShape(..)
        | M::ClearLane(..)
        | M::AutoWrite
        | M::AutoSet(..)
        | M::AddPoint { .. }
        | M::MovePoint { .. }
        | M::BendPoint { .. }
        | M::RemovePoint { .. }
        | M::Automate(..)
        | M::Learn
        | M::RemoveMapping(..) => Area::Moving,
        M::SelectClip(..)
        | M::HoldClips(..)
        | M::ToggleClip(..)
        | M::SelectClips(..)
        | M::OpenClip(..)
        | M::CloseEditor
        | M::CreateClip { .. }
        | M::MoveClips { .. }
        | M::TrimClip { .. }
        | M::DeleteSelected
        | M::Duplicate
        | M::Copy
        | M::Cut
        | M::EmptyBar(..)
        | M::Split
        | M::SplitAt(..)
        | M::Join
        | M::Paste
        | M::ClipMute
        | M::ClipColor(..)
        | M::RenameClip(..)
        | M::ClipBars(..)
        | M::ClipLoop
        | M::LoopPart(..)
        | M::MatchTwins
        | M::FillPart(..)
        | M::AnotherOne
        | M::ReadyMade(..)
        | M::UsePattern(..)
        | M::SelectAll
        | M::Feel(..)
        | M::TakeFeel(..) => Area::Clips,
        M::ClipGain(..)
        | M::ClipFadeIn(..)
        | M::ClipFadeOut(..)
        | M::ClipReverse
        | M::ClipTranspose(..)
        | M::ClipWarp
        | M::WarpBpm(..)
        | M::ClipStretch(..)
        | M::PinIn(..)
        | M::PinTo(..)
        | M::PinOut(..)
        | M::FindBeats
        | M::BeatsFound(..)
        | M::FollowClip
        | M::Normalize
        | M::SliceEvery(..)
        | M::SliceTransients
        | M::SplitChosen
        | M::SplitParts(..)
        | M::PartsStop
        | M::PartsMade(..)
        | M::HearNotes(..)
        | M::NotesHeard(..)
        | M::FindRecording
        | M::MarkPart(..)
        | M::CutMarked(..)
        | M::ToAudio(..)
        | M::VariantsMade(..) => Area::Recordings,
        M::HitPlays(..)
        | M::Strum
        | M::Arpeggio
        | M::Chop(..)
        | M::Ornament
        | M::Idea(..)
        | M::SelectNotes(..)
        | M::ToggleNote(..)
        | M::SelectAllNotes
        | M::AddNote { .. }
        | M::MoveNotes { .. }
        | M::ResizeNotes { .. }
        | M::DeleteNote(..)
        | M::SetVelocity { .. }
        | M::Audition { .. }
        | M::RollScroll(..)
        | M::Under(..)
        | M::Carry(..)
        | M::DrawUnder(..)
        | M::WipeUnder { .. }
        | M::Grid(..)
        | M::Quantize
        | M::Legato
        | M::FitScale
        | M::Humanize
        | M::HowHard
        | M::Transpose(..)
        | M::Chord(..)
        | M::OtherChords
        | M::SwapChord(..)
        | M::ScaleRoot(..)
        | M::ScaleKind(..)
        | M::StepInput
        | M::GridHit(..)
        | M::GridPaint { .. }
        | M::GridAccent(..)
        | M::GridFlam(..)
        | M::GridChance(..) => Area::Notes,
        M::GridPress(..)
        | M::GridRelease
        | M::GridScene(..)
        | M::GridStop(..)
        | M::GridSong
        | M::GridChoose(..)
        | M::GridAdd(..)
        | M::GridTake(..)
        | M::GridMove { .. }
        | M::GridWait(..)
        | M::Launch(..)
        | M::Launching(..)
        | M::GridFromSong
        | M::ClipToGrid(..)
        | M::GridToSong(..)
        | M::AddScene
        | M::SceneRename(..)
        | M::SceneName(..)
        | M::SceneDelete(..) => Area::Squares,
        M::BrowseQuery(..)
        | M::Alike(..)
        | M::Star(..)
        | M::StarTags(..)
        | M::StarTag(..)
        | M::AddFolder
        | M::FolderAdded(..)
        | M::MakeLibrary
        | M::LibraryLook
        | M::StopLibrary
        | M::LibraryMade(..)
        | M::DropFolder(..)
        | M::SampleFolder(..)
        | M::SampleKind(..)
        | M::BrowseShelf(..)
        | M::BrowseScan
        | M::BrowseFound(..)
        | M::BrowseGroup(..)
        | M::Hear(..)
        | M::HearLoaded(..)
        | M::AddSample(..)
        | M::UseInstrument(..)
        | M::FindSound
        | M::MoreSounds(..)
        | M::ImportAudio
        | M::AudioLoaded(..)
        | M::FileDropped(..)
        | M::DroppedAll => Area::Browsing,
        M::FilmPick
        | M::FilmFile(..)
        | M::FilmOpened(..)
        | M::FilmLook
        | M::FilmBig
        | M::FilmWindow
        | M::FilmHere
        | M::FilmBring
        | M::FilmSound(..)
        | M::FilmSave
        | M::FilmSaved(..)
        | M::FilmGone => Area::Films,
        M::UndoTo(..)
        | M::RedoTo(..)
        | M::BackToVersion(..)
        | M::NameVersion(..)
        | M::Earlier
        | M::AskCompress(..)
        | M::Compress(..)
        | M::SaveBare
        | M::SavedBare(..)
        | M::Undo
        | M::Redo
        | M::OpenPath(..)
        | M::Template(..)
        | M::RestoreAutosave
        | M::New
        | M::Open
        | M::Opened(..)
        | M::Save
        | M::SaveAs
        | M::Saved(..)
        | M::ShowSong
        | M::ExportOpen
        | M::ExportClose
        | M::ExportFormat(..)
        | M::ExportRange(..)
        | M::ExportLufs(..)
        | M::ExportRate(..)
        | M::ExportDither
        | M::ExportGo
        | M::ExportTo(..)
        | M::ExportFor(..)
        | M::ExportMore
        | M::Bounce
        | M::BounceWav
        | M::Bounced(..)
        | M::ShowMade
        | M::ExportStems
        | M::StemsTo(..)
        | M::StemsDone(..)
        | M::ExportProject
        | M::ExportedProject(..)
        | M::ImportProject
        | M::BringFind
        | M::BringFrom(..)
        | M::BringRead(..)
        | M::BringPick(..)
        | M::BringAll(..)
        | M::BringBare(..)
        | M::BringIn
        | M::BringOff
        | M::CameRead
        | M::ImportedProject(..)
        | M::ExportMidi
        | M::ImportMidi
        | M::MidiFile(..)
        | M::SoundsLoaded(..)
        | M::FindLost
        | M::LostFound(..)
        | M::LostLater
        | M::Collect
        | M::BackUp
        | M::Autosave => Area::Files,
        M::AudioLook
        | M::AudioCue(..)
        | M::AudioInput(..)
        | M::AudioDevice(..)
        | M::AudioRate(..)
        | M::AudioBuffer(..)
        | M::AudioCores(..)
        | M::Gear(..)
        | M::KeepTime(..)
        | M::ShareSound(..)
        | M::BeatTo(..)
        | M::Mpe(..)
        | M::MidiIn(..)
        | M::MidiRefresh
        | M::MidiLook
        | M::MidiPort(..)
        | M::UseDeck(..)
        | M::FaderBox(..)
        | M::BluetoothLook(..)
        | M::BluetoothJoin(..)
        | M::BluetoothLeave
        | M::BluetoothWake
        | M::Early(..)
        | M::LetAgents(..)
        | M::SendAgentsAway
        | M::CopyAgentLine => Area::Setup,
        M::ClipWish
        | M::ClipCode(..)
        | M::ClipRun(..)
        | M::SaveWish(..)
        | M::UseScript(..)
        | M::WishOpen
        | M::WishFile(..)
        | M::ScriptEdit(..)
        | M::ScriptRun
        | M::ScriptStop
        | M::ScriptBake
        | M::OpenLoops(..)
        | M::GiveBack(..)
        | M::CodeLine(..)
        | M::Suggest(..)
        | M::LookOver(..)
        | M::LookedOver(..)
        | M::TurnNumber(..)
        | M::ReplInput(..)
        | M::ReplRun => Area::Scripts,
    }
}

/// A message came to the wrong area's file: [`area`] says it's there, and it isn't.
fn elsewhere(message: &Message) {
    debug_assert!(false, "{:?} has nothing about {message:?}", area(message));
}

impl App {
    /// Do what a message asks.
    pub(super) fn carry_out(&mut self, message: Message) -> Task<Message> {
        match area(&message) {
            Area::Asking => self.asking_message(message),
            Area::Windows => self.windows_message(message),
            Area::Playing => self.playing_message(message),
            Area::Recording => self.recording_message(message),
            Area::Song => self.song_message(message),
            Area::Tracks => self.tracks_message(message),
            Area::Sounds => self.sounds_message(message),
            Area::Effects => self.effects_message(message),
            Area::Moving => self.moving_message(message),
            Area::Clips => self.clips_message(message),
            Area::Recordings => self.recordings_message(message),
            Area::Notes => self.notes_message(message),
            Area::Squares => self.squares_message(message),
            Area::Browsing => self.browsing_message(message),
            Area::Films => self.films_message(message),
            Area::Files => self.files_message(message),
            Area::Setup => self.setup_message(message),
            Area::Scripts => self.scripts_message(message),
        }
    }
}
