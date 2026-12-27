// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The window. Two views share it, the arrangement and the mixer, over a bottom panel with the
//! selected track's devices, the open clip's editor, the song's time settings and the setup.
//! Every edit goes through [`App::edit`], which keeps the undo history and sends the new set to
//! the player.

pub mod arrange;
mod bluetooth;
mod bubble;
pub mod clips;
pub mod decks;
pub mod grid;
pub mod guide;
pub mod help;
mod keyboards;
pub mod keys;
mod layers;
mod looping;
pub mod mixer;
pub mod neon;
pub mod net;
pub mod palette;
pub mod panel;
pub mod piano;
pub mod pictures;
pub mod roll;
mod round;
pub mod say;
pub mod score;
pub mod screen;
pub mod stage;
pub mod studio;
pub mod style;
pub mod timeline;
pub mod tips;
pub mod warp;
pub mod waves;
pub mod why;
pub mod widgets;

pub use bluetooth::Air;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::{column, container, opaque, stack};
use iced::{Element, Fill, Subscription, Task, Theme, keyboard};

use crate::audio::{self, Command, Handle, Output, RecNote};
use crate::devices::Loudness;
use crate::edit;
use crate::instrument::{PRISM_PATCHES, Running, SAMPLER_INSTRUMENTS};
use crate::model::{
    AudioPart, Clip, History, Instrument, Kind, Marker, MeterChange, Modulator, Note, Point, Route, Send, Set, Sound,
    Source, Target, TempoChange,
};
use crate::patterns::Harmony;
use crate::plan::{self, Plan};
use crate::pool::{self, Audio, Pool, Variant};
use crate::preview::Hear;
use crate::time;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Arrange,
    /// the grid to play from
    Clips,
    /// making sounds
    Studio,
    Mixer,
    Stage,
    Score,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Devices,
    Editor,
    Song,
    Script,
    Setup,
    History,
    Browse,
}

/// Who the song keeps time with.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum With {
    #[default]
    Alone,
    /// everything on the network with Ableton Link
    Link,
    /// the beat that comes from a MIDI port
    Beat(String),
}

impl std::fmt::Display for With {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            With::Alone => f.write_str("Nobody"),
            With::Link => f.write_str("Anything with Ableton Link"),
            With::Beat(p) => write!(f, "The beat from {p}"),
        }
    }
}

/// Closing, with something that isn't saved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Close {
    /// the window's been told to close
    Ask,
    Save,
    Lose,
    /// not after all
    Stay,
}

/// What others on the network can hear.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Shares {
    #[default]
    Nothing,
    Song,
    Tracks,
}

impl std::fmt::Display for Shares {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Shares::Nothing => "Nothing",
            Shares::Song => "The whole song",
            Shares::Tracks => "The song, and each track on its own",
        })
    }
}

/// What's asked of a track that plays gear.
#[derive(Clone, Debug, PartialEq)]
pub enum GearDo {
    Channel(u8),
    Program(Option<u8>),
    /// where its sound comes back in
    Hear(Option<crate::model::From>),
    Ms(f32),
    /// time how long it takes to come back
    LineUp,
    /// a track that records it
    Record,
}

/// What effect settings are of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FxOf {
    /// one effect
    One(u64),
    /// all of a track's
    All(u64),
}

#[derive(Debug, Clone)]
pub enum Message {
    Noop,
    /// right-click menus: open one (its place in the lanes' own coordinates), a track's, do
    /// what was chosen, close it
    OpenMenu(guide::Menu),
    TrackMenu(u64),
    /// a knob's, where the pointer is
    KnobMenu(u64, Target, String, f32),
    /// a knob was clicked, and not turned
    KnobStill,
    /// another page of the menu that's open
    MenuPage(guide::MenuOf),
    /// what can be done to the open clip's notes
    NotesMenu,
    /// where how hard each note's played is changed; and where a recording is
    HowHard,
    FindRecording,
    /// the feel the open clip plays with; one taken from a clip (the open one's, if it's none)
    Feel(Option<String>),
    /// the keyboard that plays a track
    Keyboard(u64, Option<String>),
    /// what the song's tuned to, and the key that's built up from
    Tuning(String),
    TuningRoot(u8),
    TuningRead(Result<crate::tuning::Tuning, String>),
    TakeFeel(Option<u64>),
    Strum,
    Arpeggio,
    Chop(f64),
    Ornament,
    /// make something up for the open clip
    Idea(edit::Idea),
    MenuDo(Vec<Message>),
    CloseMenu,
    /// the clip that's open goes round and round while it's worked on, or stops; and only its track's
    /// heard, or the rest with it
    LoopClip,
    LoopAlone,
    /// only from one beat of what the open clip holds to another
    LoopBeats(f64, f64),
    /// Escape: close whatever is on top
    Dismiss,
    LanesScrolled(f32),
    Resized(iced::Size),
    /// The window's being resized: how big it is, whatever size things are in it, has to be asked.
    Resizing(iced::window::Id),
    /// How big everything is: 1 is as designed.
    Size(f32),
    /// the first steps: begin them, or put them away; go to where the current one happens
    FirstSteps(bool),
    ShowMe,
    NextStep(guide::Next),
    DuplicateTrack(u64),
    /// select a track and show its sound and effects
    OpenTrack(u64),
    /// type a new name for a track, or (None) be done with it
    Rename(Option<u64>),
    /// a track's name was pressed: twice is to rename it
    NamePress(u64),
    /// set the export up for a purpose (see `export::FOR`); show its details
    ExportFor(usize),
    ExportMore,
    /// a file dragged onto the window
    FileDropped(PathBuf),
    /// Every sound that was dropped together has come.
    DroppedAll,
    // transport
    TogglePlay,
    Stop,
    ToStart,
    Record,
    ToggleLoop,
    ToggleMetronome,
    TogglePunch,
    PunchSet(bool),
    CountIn(u32),
    TempoInput(String),
    /// Something's being written in a box that's only taken when it's done: which box, and what.
    Draft(String, String),
    /// It's done, and this is what comes of it; or never mind.
    Drafted(Box<Message>),
    DraftDrop,
    TempoSubmit,
    Nudge(f64),
    Tick,
    Seek(f64),
    SetLoop(f64, f64),
    Snap(f64),
    Swing(f32),
    // song
    AddMarker(f64),
    Launch(usize),
    Freeze(u64),
    /// a track gets a modulator: an LFO (false) or an envelope (true)
    AddMod(u64, bool),
    /// plugins in a process of their own (crash-safe) or in Prismo's
    Sandbox(bool),
    /// the open clip written as Wish: shown or not, edited, run (again: the next time round)
    ClipWish,
    ClipCode(iced::widget::text_editor::Action),
    ClipRun(bool),
    /// open the help at a page (None closes it)
    Help(Option<usize>),
    /// a Wish lesson, into the Wish tab and running
    Lesson(usize),
    /// draw a shape (arrange::SHAPES) into a lane over the loop
    LaneShape(u64, Target, usize),
    /// write a Wish script to a file
    SaveWish(String),
    /// a plugin's state kept as a preset (its owner: a track or a device), or one loaded
    PresetSave(u64),
    PresetLoad(u64, String),
    AudioDevice(String),
    AudioRate(String),
    AudioBuffer(String),
    AudioCores(String),
    AudioLook,
    /// hear whether sound comes out, and where, whatever the song's doing
    TestSound,
    AudioInput(String),
    AudioCue(String),
    /// hear a track in the headphones
    Cue(u64),
    /// what an audio track records
    RecordFrom(u64, crate::model::From),
    /// the open audio clip cut where its sounds start, or every so many beats
    SliceTransients,
    SliceEvery(f64),
    BrowseQuery(String),
    BrowseShelf(String),
    /// a star for something in Browse, or off it, by its key
    Star(String),
    /// the words a starred thing's given, and which of them to show
    StarTags(String, String),
    StarTag(Option<String>),
    /// folders of sounds of the user's own
    AddFolder,
    FolderAdded(Option<PathBuf>),
    DropFolder(PathBuf),
    /// only the sounds in this folder; only those of this kind
    SampleFolder(Option<PathBuf>),
    SampleKind(Option<u8>),
    BrowseScan,
    BrowseFound(Vec<crate::shelf::Found>),
    /// hear a sound file (None: stop)
    /// play something in Browse, or stop it if it's playing (None stops whatever is)
    Hear(Option<Hear>),
    HearLoaded(Hear, Result<Arc<Audio>, String>),
    /// a sound file onto an audio track at the playhead
    AddSample(PathBuf),
    /// an instrument (by its label) on the selected track, or a new one
    UseInstrument(String, bool),
    /// a script into the Wish tab
    UseScript(String),
    /// the X/Y pad: what an axis moves (false: X), and the pad moved (0 .. 1 each)
    XyTarget(bool, String),
    XyMove(f32, f32),
    /// the drum grid: a step set or cleared (key, start, length), accented, flammed, its chance
    /// fill (or clear) a drum's squares, from one beat to another
    GridPaint {
        key: u8,
        from: f64,
        to: f64,
        step: f64,
        on: bool,
    },
    /// what a click on a square is to make
    GridHit(grid::Hit),
    /// every drum of the kit, or the ones there's most use for
    AllDrums(bool),
    GridAccent(u8, f64),
    GridFlam(u8, f64),
    GridChance(u8, f64),
    DrumView,
    /// undo this many steps
    UndoTo(usize),
    RedoTo(usize),
    /// open a set from its file (a recent one, a saved version)
    OpenPath(PathBuf),
    /// a set to start from: "demo", "beat", "band", "live"
    Template(String),
    RestoreAutosave,
    HomeClose,
    ShowHome,
    /// the export dialog: open, its settings, go
    ExportOpen,
    ExportClose,
    ExportFormat(String),
    ExportRange(bool),
    ExportLufs(String),
    ExportRate(u32),
    ExportDither,
    ExportGo,
    /// MIDI learn on or off
    Learn,
    RemoveMapping(usize),
    Mpe(bool),
    /// a controller message (from the input, or a test)
    MidiIn([u8; 3]),
    /// a track gets a follower, steps or a Wish shape
    AddModOf(u64, String),
    /// a follower listens to a track (by name; "Itself")
    ModFollow(u64, u64, String),
    ModStep(u64, u64, usize, f32),
    ModStepCount(u64, u64, i32),
    ModExpr(u64, u64, String),
    SnapshotTake,
    SnapshotRecall(usize),
    /// recall it when the playhead reaches the next bar
    SnapshotLaunch(usize),
    SnapshotRemove(usize),
    SnapshotRename(usize, String),
    /// the open clip plays take n
    UseTake(usize),
    /// the open clip plays take n between the loop points
    CompTake(usize),
    /// a clip goes round to the end of the part of the song it's in
    FillPart(u64),
    /// the open clip's copies are changed to what it is now
    MatchTwins,
    /// each track's listened to and turned to where it belongs; and where that is
    Balance,
    Balanced(Vec<(u64, f32)>),
    /// what's just been played in is put in time
    InTime,
    /// what's just been played over a clip's notes is to be instead of them
    OnlyNew,
    /// a track's sound, as it came
    PutBack(u64),
    /// a track, louder or quieter by so many decibels
    Louder(u64, f32),
    /// an effect's Mix, turned to that
    LessOf(u64, usize, f32),
    /// another ready-made beat or tune, in place of the one just begun with
    AnotherOne,
    /// the sound after the one it has, of its kind, for the chosen track
    NextSound,
    /// the part of the open recording to take from another (song beats), or none
    MarkPart(Option<(f64, f64)>),
    /// take what's marked out of a recording, closing the gap or not
    CutMarked(bool),
    /// the paper (light) theme on or off
    Paper(bool),
    ModSelect(u64),
    /// track, modulator, which setting (rate, phase, attack, decay, sustain, release), value
    ModSet(u64, u64, usize, f32),
    ModWave(u64, u64, crate::model::Wave),
    /// gear on a track, and gear that keeps time (on or off)
    Gear(u64, GearDo),
    BeatTo(String, bool),
    Close(Close),
    /// the backup that's later than the project: use it, or leave it be
    Newer(bool),
    KeepTime(With),
    /// what others on the network can hear
    ShareSound(Shares),
    /// time a box outside, by its device
    LineUpBox(u64),
    /// turn a control with a knob of one's own (None: a new one)
    KnobRoute(u64, Option<u64>, Target),
    /// track, modulator, its name
    ModName(u64, u64, String),
    /// route the selected modulator (or a new LFO) to a control
    ModRoute(u64, Target),
    ModDepth(u64, u64, usize, f32),
    ModUnroute(u64, u64, usize),
    ModOn(u64, u64),
    ModRemove(u64, u64),
    FreezeDone(u64, String),
    RemoveMarker(usize),
    RenameMarker(usize, String),
    /// a part begins somewhere else
    MoveMarker(usize, f64),
    /// a part, music and all: played again, taken out, or changing places with the next (with whose
    /// menu it was)
    PartTwice(usize),
    PartOut(usize),
    PartLater(usize, usize),
    AddTempo,
    /// whether a tempo change comes little by little
    TempoSmooth(usize),
    /// bars put in before the one at a beat, taken out from it on, or played again
    InsertBars(f64, u32),
    RemoveBars(f64, u32),
    RepeatBars(f64, u32),
    /// the loop there is, laid out as a whole song
    MakeSong,
    /// the end of the song fades to nothing
    FadeOut,
    /// the song's file, in its folder
    ShowSong,
    TempoAt(usize, String, String),
    RemoveTempo(usize),
    AddMeter,
    MeterAt(usize, String, String, String),
    RemoveMeter(usize),
    BeatsPerBar(u32),
    SetName(String),
    // tracks
    AddTrack(Kind, Instrument),
    RemoveTrack(u64),
    SelectTrack(u64),
    /// one of the clips that are chosen has been taken hold of, on this track: the rest go with it
    HoldClips(u64),
    RenameTrack(u64, String),
    /// never mind the name being written: whatever it's of has the one it had
    NameBack,
    SetInstrument(u64, String),
    Mute(u64),
    Solo(u64),
    /// No track holds the others silent any more, nor is all of it muted.
    HearAll,
    /// the song's too loud to play cleanly: Master's turned down by as much
    TurnDown,
    /// a track onto one end of the crossfader (-1 its left, 1 its right), or off it
    Side(u64, i8),
    Crossfade(f32),
    Arm(u64),
    Volume(u64, f32),
    Pan(u64, f32),
    Released,
    /// A change that's all there is to it, by a control that's pressed and not held.
    Once(Box<Message>),
    Output(u64, String),
    Fold(u64),
    TrackColor(u64, u8),
    MoveTrack(u64, i32),
    /// a track's header is taken hold of, carried over another, and let go
    TrackHold(u64),
    TrackOver(u64),
    TrackDrop,
    /// the mouse's button has come up, wherever it is
    ButtonUp,
    /// something in Browse is taken hold of, and let go of over the song: on a track (or under them
    /// all), at a beat
    PickUp(Hear),
    /// or it's only clicked: to hear it
    PutDown(Hear),
    DropOn(Option<u64>, f64),
    /// the same in the grid: on a track, or a new one, in a row
    DropIn(Option<u64>, usize),
    AddSend(u64, String),
    SendLevel(u64, usize, f32),
    SendPre(u64, usize),
    RemoveSend(u64, usize),
    // automation
    ShowLane(u64, String),
    HideLane(u64, Target),
    LaneOn(u64, Target),
    ClearLane(u64, Target),
    AutoWrite,
    AutoSet(AutoMode),
    AddPoint {
        track: u64,
        target: Target,
        beat: f64,
        value: f32,
    },
    MovePoint {
        track: u64,
        target: Target,
        index: usize,
        beat: f64,
        value: f32,
    },
    /// bend the line after a point
    BendPoint {
        track: u64,
        target: Target,
        index: usize,
        bend: f32,
    },
    RemovePoint {
        track: u64,
        target: Target,
        index: usize,
    },
    // devices
    /// another sound that plays along with a track
    AddLayer(u64),
    /// another sound for one drum (a key), on the open clip's track
    PadSound(u8),
    /// what a drum of the kit in hand could be instead, by its key; and one of them: its track, its key,
    /// and which kit's to have
    DrumMenu(u8),
    DrumFrom(u64, u8, Option<String>),
    Hears(u64, Option<crate::model::Hears>),
    /// a track for one of the other outputs of a track's plugin (from 0), or for each of them
    SplitOut(u64, Option<u8>),
    /// a track that plays the notes a track's plugins make
    PlayMade(u64),
    AddNoteFx(u64, crate::notefx::Does),
    /// what one of a track's note effects does now, or whether it's on
    NoteFx(u64, crate::notefx::NoteFx),
    RemoveNoteFx(u64, u64),
    AddDevice(u64, String),
    RemoveDevice(u64),
    DeviceOn(u64),
    MoveDevice(u64, i32),
    DeviceParam(u64, usize, f32),
    Sidechain(u64, String),
    InstParam(u64, String, f32),
    InstGroup(String),
    /// every effect to choose from, or the few that most songs use
    AllFx(bool),
    ParamFilter(String),
    Automate(u64, Target),
    // clips
    SelectClip(Option<u64>),
    ToggleClip(u64),
    SelectClips(Vec<u64>),
    OpenClip(u64),
    CloseEditor,
    CreateClip {
        track: u64,
        start: f64,
    },
    MoveClips {
        by: f64,
        rows: i32,
        copy: bool,
    },
    TrimClip {
        clip: u64,
        left: bool,
        start: f64,
        length: f64,
    },
    DeleteSelected,
    Duplicate,
    Split,
    /// split what's chosen at a beat; take out what of it is in the bar that beat's in
    SplitAt(f64),
    EmptyBar(f64),
    Join,
    Copy,
    Cut,
    Paste,
    ClipMute,
    /// the chosen clips (or the open one) go round, or stop
    ClipLoop,
    /// the part of the open clip that repeats
    LoopPart(crate::model::Looped),
    ClipColor(u8),
    RenameClip(String),
    ClipBars(i32),
    ClipGain(f32),
    ClipFadeIn(f64),
    ClipFadeOut(f64),
    ClipReverse,
    ClipWarp,
    WarpBpm(String),
    /// how the open recording is stretched
    ClipStretch(crate::model::Stretch),
    /// pin a moment of it (seconds) where it is; move a pin to a beat of its own; take one out
    PinIn(f64),
    PinTo(usize, f64),
    PinOut(usize),
    /// look for its beats, and what was found
    FindBeats,
    BeatsFound(u64, Option<crate::tempo::Beats>),
    /// make the song's tempo that of the open recording
    FollowClip,
    ClipTranspose(f32),
    Normalize,
    // notes
    SelectNotes(Vec<usize>),
    ToggleNote(usize),
    SelectAllNotes,
    AddNote {
        key: u8,
        start: f64,
        length: f64,
    },
    MoveNotes {
        keys: i32,
        beats: f64,
        copy: bool,
    },
    ResizeNotes {
        index: usize,
        length: f64,
    },
    DeleteNote(usize),
    SetVelocity {
        index: usize,
        value: f32,
    },
    Audition {
        key: u8,
        on: bool,
    },
    RollScroll(i32),
    /// what the strip under the notes shows
    Under(roll::Under),
    /// have the open clip move one of its track's controls
    Carry(Target),
    /// make edits to one of a group's tracks to all of them
    Together(u64),
    /// turn a clip into audio, where it is
    ToAudio(u64),
    /// a line drawn in it
    DrawUnder(Vec<crate::model::Point>),
    /// put a stretch of it back to rest
    WipeUnder {
        from: f64,
        to: f64,
    },
    Grid(f64),
    Quantize,
    Legato,
    Transpose(i32),
    /// the whole song higher or lower, by semitones
    ShiftSong(i32),
    /// the menu of a note, or of them all
    NoteMenu(Option<usize>),
    /// the menu of a hit in the drum squares, or of them all; and how many times in four it plays
    HitMenu(Option<(u8, f64)>),
    HitPlays(u8, f64, u8),
    /// what's been recorded, by as much as the song's been moved without it
    ShiftSung,
    FitScale,
    Chord(String),
    /// others to have in place of the chord in hand, and one of them: its root, and whether it's minor
    OtherChords,
    SwapChord(u8, bool),
    Humanize,
    ScaleRoot(String),
    ScaleKind(String),
    StepInput,
    // view
    Zoom {
        factor: f32,
        anchor: f64,
    },
    Scroll(f64),
    SetView(View),
    SetTab(Tab),
    TogglePanel,
    // history and files
    Undo,
    Redo,
    New,
    Open,
    Opened(Option<(PathBuf, String)>),
    Save,
    SaveAs,
    Saved(Option<PathBuf>),
    Bounce,
    /// where to, and whether it was too loud to fit
    Bounced(Result<(PathBuf, bool), String>),
    /// straight to a 32-bit WAV of the whole song
    BounceWav,
    /// Where to write what's being exported; none, if that was called off.
    ExportTo(Option<PathBuf>),
    /// Show what was just made, in its folder.
    ShowMade,
    ExportStems,
    StemsTo(Option<PathBuf>),
    /// where, how many, and by how much they were turned down to fit
    StemsDone(Result<(PathBuf, usize, Option<f32>), String>),
    ExportMidi,
    /// write the set as a DAWproject, for other DAWs
    ExportProject,
    ExportedProject(Result<PathBuf, String>),
    /// read a DAWproject from another DAW
    ImportProject,
    ImportedProject(Option<Result<(Set, Vec<String>), String>>),
    /// what a look round the window found; look again; go on to the next control or back
    Seen(Vec<say::Node>),
    Look,
    RoundTo(i32),
    /// what a control had to say: its name, what was asked, and what's to be done
    Answered(String, say::Ask, Vec<(String, Message)>),
    Reader(crate::reader::Heard),
    /// the window's ready for a reader; how big its dots are; it's in front or not
    ReaderReady,
    Scale(f32),
    Front(bool),
    /// a recording taken apart: that of the chosen clip, or this one; what came of it; enough of it
    SplitChosen,
    SplitParts(u64),
    PartsMade(u64, Result<Vec<(PathBuf, Arc<Audio>)>, String>),
    PartsStop,
    /// a film to make music to: choose one, and what's done with it
    FilmPick,
    FilmFile(PathBuf),
    FilmOpened(PathBuf, Result<screen::Opened, String>),
    FilmLook,
    FilmBig,
    FilmWindow,
    FilmHere,
    FilmBring,
    FilmSound(f64, PathBuf, Result<Arc<Audio>, String>),
    FilmSave,
    FilmSaved(Option<Result<PathBuf, String>>),
    FilmGone,
    /// Prismo's own sounds, made or stopped being made
    MakeLibrary,
    StopLibrary,
    /// (nothing but to show how far it's got)
    LibraryLook,
    LibraryMade(Result<usize, String>),
    /// a Wish script's file: read into the Wish tab
    WishFile(PathBuf),
    WishOpen,
    /// what didn't come over from another DAW has been read
    CameRead,
    ImportMidi,
    MidiFile(Option<Vec<u8>>),
    ImportAudio,
    AudioLoaded(Vec<(PathBuf, Result<Arc<Audio>, String>)>),
    SoundsLoaded(Vec<(u64, Result<Arc<Audio>, String>)>),
    /// look for the sounds that are missing in a folder of the user's choosing
    FindLost,
    /// where they were found, by where they were; and whether it was the user who asked
    LostFound(Vec<(String, PathBuf)>, bool),
    /// put the word about missing sounds away
    LostLater,
    VariantsMade(Vec<(Variant, Arc<Audio>)>),
    Collect,
    Autosave,
    /// a few seconds have gone by: back up what's changed, if anything has
    BackUp,
    // MIDI input
    // the clip grid: its squares are a track and a row
    GridPress(u64),
    GridRelease,
    GridScene(usize),
    /// a track, or all of them
    GridStop(Option<u64>),
    GridSong,
    GridChoose(u64, usize),
    GridAdd(u64, usize),
    GridTake(u64, usize),
    GridMove {
        clip: u64,
        track: u64,
        row: usize,
        copy: bool,
    },
    GridWait(crate::model::Wait),
    Launching(u64, crate::model::Launching),
    GridFromSong,
    ClipToGrid(u64),
    GridToSong(u64),
    AddScene,
    SceneRename(Option<u64>),
    SceneName(u64, String),
    SceneDelete(usize),
    /// make a clip of what was last played on the keyboard
    KeepPlayed,
    MidiRefresh,
    /// The same, when asked to: it says what it found.
    MidiLook,
    MidiPort(String),
    /// Setup with what few need, or without
    MoreSetup(bool),
    /// the rarer kinds of track to add
    MoreTracks(bool),
    /// put a known controller to work, or leave it a plain one
    UseDeck(String, bool),
    /// a port's a box of faders
    FaderBox(String),
    /// look for keyboards over Bluetooth, or stop
    BluetoothLook(bool),
    BluetoothJoin(crate::bluetooth::Found),
    BluetoothLeave,
    /// pick up the keyboard that was connected last time
    BluetoothWake,
    // the command palette
    /// all of the screen, or a window again
    FullScreen,
    OpenPalette,
    /// letters are notes, or shortcuts again
    TogglePiano,
    Piano(piano::Press),
    /// everything held on it let go
    PianoOff,
    /// a tap in time: enough of them set the tempo
    Tap,
    /// a beat or a tune (patterns::ALL) into the song
    UsePattern(usize),
    /// a beat or a tune that suits it, onto an empty track, and opened
    ReadyMade(u64),
    /// what kind of sound Browse lists
    BrowseGroup(String),
    /// every sound, in Browse, for this track
    MoreSounds(u64),
    /// the Studio: its page, the drum it's on, dials turned, a kind chosen, a corner's sound,
    /// where a blend's light is, and the tune that plays
    StudioPage(crate::studio::Page),
    StudioPad(usize),
    StudioTurn(Vec<(usize, f32)>),
    StudioSet(Vec<(String, f32)>),
    StudioCorner(usize, String),
    StudioBlend(f32, f32),
    StudioTune(Option<crate::studio::Tune>),
    /// the Player's toy, its mood, a dot of its grid, and what it plays into the song
    StudioToy(crate::selfplay::Toy),
    StudioMood(usize),
    StudioDot(usize, usize, bool),
    StudioKeep,
    StudioTape(studio::TapeDo),
    /// the wavetable, picked or edited
    StudioWave(waves::WaveDo),
    /// a recording chopped into pieces or put back together, and a piece to hear
    StudioChop(bool),
    StudioPiece(usize),
    /// the sample button pressed, or let go of
    StudioSample(bool),
    /// name the track's sound to keep it (None: don't), what's typed, and keep it
    KeepSound(Option<u64>),
    KeepName(String),
    KeepSoundAs,
    /// an effect's settings, or a track's whole chain: chosen by name, or kept under one
    UseFx(FxOf, String),
    KeepFx(Option<FxOf>),
    KeepFxName(String),
    KeepFxAs,
    ForgetFx,
    /// an effect into a part of a split, and which part's effects are shown
    AddTo(u64, u8, String),
    ShowPart(u64, u8),
    /// a looper's buttons, and what it's playing made a clip
    Loop(u64, crate::effects::Ask),
    LoopKeep(u64),
    /// delete a kept sound
    ForgetSound(String),
    /// the track's sound changed by chance
    Surprise(u64),
    /// an instrument from an audio clip, or from a file (and once it's read)
    KeysFromClip(u64),
    /// listen for notes in a recording, and what was heard
    HearNotes(u64, crate::hear::What),
    NotesHeard(u64, crate::hear::What, Vec<crate::hear::Heard>),
    KeysFromFile(PathBuf),
    KeysPick,
    /// recordings for the instrument in the Studio, or for a new one
    ZonesFromFiles(Vec<PathBuf>, bool),
    ZonesFromRead(Vec<(String, Result<Arc<Audio>, String>)>, bool),
    ZonesPick,
    Zone(studio::ZoneDo),
    /// a key of the Studio's picture
    StudioKey(u8),
    KeysFromRead(String, Result<Arc<Audio>, String>),
    /// the note an instrument's recording sounds, and whether it goes round while held
    SampleNote(u64, u8),
    SampleHold(u64),
    /// a shortcut pressed: what it does waits on whether a box is being typed in
    KeyAsked(String),
    /// a shortcut, by its keys
    Key(String),
    /// Browse, ready to type in
    FindSound,
    /// the whole song across the window
    ZoomAll,
    /// every note, in the editor, or every clip
    SelectAll,
    PaletteQuery(String),
    PaletteRun(usize),
    ClosePalette,
    // plugins
    ScanPlugins,
    PluginsFound(Vec<crate::clap_host::Info>),
    AddPlugin(usize, bool),
    PluginWindow(u64),
    PluginWindowOpened(u64, iced::window::Id),
    PluginParent(u64, iced::window::Id, Option<usize>),
    WindowClosed(iced::window::Id),
    // Wish
    ScriptEdit(iced::widget::text_editor::Action),
    ScriptRun,
    ScriptStop,
    ScriptBake,
    ReplInput(String),
    ReplRun,
}

/// What a song's tuned to unless it's tuned to something else, and how to bring one in.
pub const USUAL: &str = "As a piano is";
pub const SCALA: &str = "From a Scala file\u{2026}";

/// A track being recorded, and the file its sound goes to.
struct TakeFile {
    track: u64,
    file: PathBuf,
    w: Option<hound::WavWriter<std::io::BufWriter<std::fs::File>>>,
    /// how loud it's been, WAVES times a second, to be seen as it comes; and the one that's coming
    wave: Vec<f32>,
    coming: (f32, usize),
}

/// How many times a second what's being recorded is measured, for its picture.
const WAVES: usize = 50;

/// How the song's been too loud.
#[derive(Clone, Copy)]
struct Over {
    peak: f32,
    times: u32,
    last: std::time::Instant,
    /// where Master was
    volume: f32,
}

/// Where in a bar something began.
#[derive(Clone, Copy, PartialEq)]
enum Began {
    Bar,
    Beat,
    Anywhere,
}

pub struct App {
    pub set: Set,
    history: History,
    pub path: Option<PathBuf>,
    dirty: bool,
    output: Option<Output>,
    player: Option<Handle>,
    pub rate: f64,
    pub pool: Pool,
    making: HashSet<Variant>,
    /// what each track's running engine was made from, and the devices the player has
    sent: HashMap<u64, Instrument>,
    sent_devices: HashSet<u64>,
    /// where each box outside is plugged in and how long it takes, as the player has it
    boxes: std::collections::HashMap<u64, [u32; 2]>,
    pub plan: Plan,
    pub playhead: f64,
    pub playing: bool,
    pub recording: bool,
    rec_notes: Vec<RecNote>,
    /// clips that have been opened: how each was, and those that were the same as it then
    twins: std::collections::HashMap<u64, (Vec<crate::model::Clip>, Vec<u64>)>,
    /// the part marked in a recording's wave, and the clip it's in
    pub part: Option<(u64, (f64, f64))>,
    /// the take being recorded, written to its file as it comes (long takes never sit in
    /// memory): the file, its writer, the frames so far
    /// a file for each audio track being recorded
    rec_files: Vec<TakeFile>,
    rec_frames: usize,
    /// how often it's been round the loop
    rec_rounds: usize,
    /// what it's put in clips that go round, as it was played
    layers: layers::Layers,
    rec_from: Option<f64>,
    rec_audio_from: f64,
    pub meters: Vec<(f32, f32)>,
    pub lufs: (f32, f32, f32),
    /// the song's been too loud: how, since Master was last turned
    over: Option<Over>,
    pub load: f32,
    pub view: View,
    pub tab: Tab,
    pub panel: bool,
    pub track: Option<u64>,
    pub selected: Vec<u64>,
    pub open: Option<u64>,
    pub notes: Vec<usize>,
    clipboard: Vec<(i32, Clip)>,
    /// where in the song what's copied began: so its copy's as much in step
    copied_from: Began,
    /// a clip made longer than what's in it: which, how long it was, and how long it is
    stretched: Option<(u64, f64, f64)>,
    /// notes copied, from the first one's start, and where that was
    note_clipboard: (Vec<Note>, f64),
    pub zoom: f32,
    pub scroll: f64,
    pub top: u8,
    pub shown: HashMap<u64, Vec<Target>>,
    tempo: String,
    gesture: Option<Set>,
    pub status: String,
    pub choices: Vec<String>,
    pub inst_group: String,
    /// the modulator shown in the Devices tab
    pub mod_sel: Option<u64>,
    pub filter: String,
    /// how moving a control while playing writes automation
    pub auto_mode: AutoMode,
    /// latch: controls let go of but still writing, with their value
    latched: Vec<(u64, Target, f32)>,
    /// a snapshot waiting for a bar line: which, and the beat
    snap_at: Option<(usize, f64, f64)>,
    pub grid: f64,
    /// the key picked for the notes editor (none: the song's own, unless it's to be any notes)
    pub scale: Option<(u8, usize)>,
    pub any_notes: bool,
    pub step: Option<f64>,
    pub palette: Option<(String, usize)>,
    /// what the finder's to list instead of commands: a list's name, and what's in it
    pub offer: Option<(String, Vec<(String, Message)>)>,
    /// going round the window with keys, and what a screen reader's told
    pub round: round::Round,
    pub wires: keyboards::Wires,
    pub decks: decks::Decks,
    pub more_setup: bool,
    pub more_tracks: bool,
    /// where sounds were that aren't there now, and whether that's being said
    pub lost: Vec<String>,
    /// the user's folders and stars, and the sounds that have been looked for
    pub shelf: crate::shelf::Shelf,
    scanned: bool,
    /// those to list, of all there are, and how many more there'd be
    pub picked: Vec<usize>,
    pub picked_of: usize,
    pub sample_folder: Option<PathBuf>,
    pub sample_kind: Option<u8>,
    pub star_tag: Option<String>,
    lost_shown: bool,
    /// Prismo's own sounds being made; and how many there are still to make
    pub library: Option<Arc<crate::library::Going>>,
    pub library_wants: usize,
    /// the film, and where it's shown
    pub screen: screen::Screen,
    /// a recording being taken apart: how much of it is done, in thousandths (past them: stop)
    pub apart: Option<Arc<std::sync::atomic::AtomicU32>>,
    /// what didn't come over from another DAW's project, to be read
    came: Option<String>,
    pub all_fx: bool,
    /// who the song keeps time with, and what's been agreed with them
    pub with: With,
    lead: Option<crate::together::Lead>,
    told: Arc<crate::together::Told>,
    agreed: f64,
    lead_starts: u64,
    /// being closed: it's asking first, or (true) it's saving first
    pub closing: Option<bool>,
    /// a backup of this project that's later than its own file
    pub newer: Option<PathBuf>,
    /// sound over the network
    pub net: net::Net,
    lead_going: bool,
    pub air: Air,
    pub launcher: clips::State,
    /// learning: the next control moved, then the next CC, make a mapping
    pub learn_armed: bool,
    learn: Option<(u64, Target)>,
    /// MIDI input read as MPE
    pub mpe: bool,
    /// the open clip's Wish (shown, its text, which time round)
    pub clip_wish: bool,
    /// how many ideas have been asked for: each is another
    ideas: u64,
    pub clip_code: iced::widget::text_editor::Content,
    clip_round: u32,
    /// the help, and its page
    pub help: Option<usize>,
    pub menu: Option<guide::Menu>,
    pub steps: Option<guide::Steps>,
    /// the window's size, and how far the lanes are scrolled down
    pub size: (f32, f32),
    /// The window itself, and how big everything in it was asked to be.
    window: (f32, f32),
    pub big: f32,
    lanes_y: f32,
    /// the track whose name is being typed
    pub renaming: Option<u64>,
    /// a clip that goes round and round while it's worked on
    looping: Option<looping::Looping>,
    /// the track whose name was last pressed in the mixer, and when; and whether that was twice, quickly
    strip_held: Option<(u64, std::time::Instant)>,
    name_twice: bool,
    /// a note letting a sound just picked be heard: its track, its key, and when it ends
    pub studio: studio::Studio,
    /// a sound being named to keep: its track, and the name so far
    pub keeping: Option<(u64, String)>,
    /// which part of each split shows its effects (the first, if it isn't said)
    pub shown_part: std::collections::HashMap<u64, u8>,
    /// effect settings being given a name
    pub keeping_fx: Option<(FxOf, String)>,
    /// the chain last chosen, its track and its effects: another takes its place
    chain_put: Option<(u64, Vec<u64>)>,
    chain_name: String,
    /// a kept sound that was asked to be deleted once
    forgetting: Option<String>,
    taste: Vec<(u64, u8, std::time::Instant)>,
    /// a chord others are being tried for: its keys as they were, and as the last one tried left them
    swapped: Option<(Vec<u8>, Vec<u8>)>,
    /// Record was pressed, and starts once the input's open
    pub record_soon: bool,
    /// the computer's keyboard plays notes; how many octaves up; and what's held
    piano: bool,
    octave: i32,
    held: Vec<piano::Held>,
    /// when the tempo was tapped
    taps: Vec<std::time::Instant>,
    /// When - or + by the speed was last pressed, and the speed it left: a run of them is one step to undo.
    nudged: Option<(std::time::Instant, f64)>,
    /// Browse's sounds of one kind ("All" for every)
    pub browse_group: String,
    /// what's coming in is the song's own sound (frozen), at the song's tempo already
    own_sound: bool,
    /// what was last heard in Browse
    pub heard: Option<Heard>,
    /// plugins have been looked for
    pub looked: bool,
    /// the last thing touched was a note, so Delete means notes and not the clip they're in
    on_notes: bool,
    pub export_more: bool,
    /// the output, rate, buffer and cores asked for
    pub audio_setup: audio::AudioSetup,
    pub outputs: Vec<String>,
    /// how many outputs the song's sound card has
    pub out_channels: u16,
    /// the inputs there are, and how many channels each has
    pub inputs: Vec<(String, u16)>,
    /// the browser: what's searched for, which shelf, the sound files found
    pub browse_query: String,
    pub browse_shelf: String,
    /// beats and tunes in the order they're listed: what the song hasn't got first, as it was when
    /// the list was opened (so it doesn't move about as they're added)
    tunes_first: [crate::patterns::Part; 4],
    pub samples: Vec<crate::shelf::Found>,
    /// the Stage's X/Y pad: what X and Y move
    pub xy: (Option<(u64, Target)>, Option<(u64, Target)>),
    /// a Kit clip opens as the drum grid (else the piano roll)
    pub drum_grid: bool,
    /// and what a click there makes
    pub hit: grid::Hit,
    pub all_drums: bool,
    /// drums that have been touched since the clip was opened: they stay where they are
    drums_hit: (Option<u64>, Vec<u8>),
    under: roll::Under,
    /// what the message being handled does, for the history
    doing: String,
    gesture_name: String,
    /// the start screen, shown over the set
    pub home: bool,
    /// the export dialog's settings, while it's open
    pub export: Option<crate::export::Options>,
    tap: Vec<f32>,
    pub spectrum: Vec<f32>,
    pub tuner: Option<(f32, String, f32)>,
    tap_loudness: Loudness,
    pub tap_lufs: f32,
    watching: u64,
    /// the track the player last heard is the chosen one
    focus: u64,
    last_save: Instant,
    /// what's been backed up since, and whether the backup of a song that isn't saved
    /// is this one's (it's one that was lost, till then)
    backed: Option<Set>,
    kept: bool,
    pub warp_text: String,
    /// what's being written in a box, and which: it isn't so until it's done
    draft: Option<(String, String)>,
    /// a file that was just made, for as long as the status says so
    made: Option<(String, PathBuf)>,
    /// this take has a click of its own; and none's wanted, it's been turned off
    pub clicking: bool,
    no_click: bool,
    /// what's just been played in, and when
    played: Option<(Vec<u64>, std::time::Instant)>,
    /// the notes of it that went in clips there were already, each with the clip
    fresh: Vec<(u64, Note)>,
    /// when it was asked to play, till it does
    asked: Option<std::time::Instant>,
    /// whether they were laid down as a clip went round
    fresh_laid: bool,
    /// whether the panel's to come back when the Stage is left
    off_stage: Option<bool>,
    /// the track that was clicked last, if nothing's been changed since (by how many edits there'd been): it's
    /// what Delete is for
    in_hand: Option<(u64, u64)>,
    /// a sound that's just been picked: its track, what it's called in the menu, and how many edits
    /// there had been
    picked_sound: Option<(u64, String, u64)>,
    /// The last clip begun with something ready-made, and what key and chords that was fitted to.
    ready: Option<(u64, Option<crate::patterns::Harmony>)>,
    /// when what the status says was said
    said: std::time::Instant,
    /// the track whose R was lit by pressing Record, not by hand
    lit: Option<u64>,
    /// the track that's held by its header, and whether it's been moved
    pub carry: Option<(u64, bool)>,
    /// what's being dragged from Browse, and where the last such thing was let go
    pub holding: Option<Hear>,
    /// what was last clicked in Browse, and when
    put: Option<(Hear, std::time::Instant)>,
    /// how many changes have been made to the song, and how deep in one message another's being done
    edits: u64,
    within: u32,
    drop: Option<(Option<u64>, f64)>,
    /// the track whose name was last pressed, and when
    named: Option<(u64, Instant)>,
    /// what's to be done once it's settled whether this song's saved, and that it has been
    leaving: Option<Box<Message>>,
    let_go: bool,
    /// when a keyboard or a controller was last played
    touched: Option<std::time::Instant>,
    /// sounds being dropped on the window
    dropped: Vec<PathBuf>,
    /// where the hits are in the sound the open clip plays, and which that is
    pub hits: (u64, Vec<f64>),
    /// something's changed that might need stretching
    stale: bool,
    /// plugins' UI ends, by the track (instruments) or device they belong to
    pub plugins: HashMap<u64, crate::clap_host::Instance>,
    pub found: Vec<crate::clap_host::Info>,
    windows: HashMap<iced::window::Id, u64>,
    pub main: Option<iced::window::Id>,
    script: Option<crate::script::Script>,
    pub editor: iced::widget::text_editor::Content,
    pub repl: String,
    pub script_log: Vec<String>,
    pub loops: Vec<String>,
}

/// Where the pointer last was in the window, for menus that open under it.
static POINTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn pointer() -> iced::Point {
    let b = POINTER.load(std::sync::atomic::Ordering::Relaxed);
    iced::Point::new(f32::from_bits((b >> 32) as u32), f32::from_bits(b as u32))
}

/// Something played from Browse, and since when.
pub struct Heard {
    pub what: Hear,
    pub audio: Option<Arc<Audio>>,
    loading: bool,
    began: std::time::Instant,
}

/// What's wrong with how loud a recording is, if anything is.
fn loud_or_quiet(a: &Audio) -> Option<&'static str> {
    let top = |p: &(f32, f32)| p.0.abs().max(p.1.abs());
    // (as loud as can be, more than once: it was louder than that, and its tops are cut off)
    if a.peaks.iter().filter(|p| top(p) >= 0.999).count() >= 3 {
        return Some("Recorded, but too loud: it may crackle. Turn the input down, or move back a little");
    }
    let most = a.peaks.iter().map(top).fold(0f32, f32::max);
    (most < 0.03).then_some("Recorded, but very quietly. Turn the input up, or move closer")
}

/// Said while Record waits for the input.
/// What's said during a count, after how many.
const THEN_PLAY: &str = "clicks, then play";
const RUN_UP: &str = "The song comes in first. It records from where you were";

/// While it records, and what comes in is silence.
const NO_SOUND_IN: &str = "Can't hear anything yet";

/// What to look at when a microphone gives silence.
fn mic_help() -> &'static str {
    if cfg!(target_os = "macos") {
        "Is the microphone on, and allowed in System Settings, Privacy, Microphone?"
    } else {
        "Is the microphone on, and the right one chosen in Setup?"
    }
}
const OPENING: &str = "Getting the microphone. Allow it if you're asked, and recording starts";

/// The instrument choices a track's picker lists.
pub fn choices() -> Vec<String> {
    use crate::sounds;
    let mut v: Vec<String> = crate::mine::names().into_iter().map(|n| format!("{}{n}", crate::mine::MINE)).collect();
    v.extend(crate::real::INSTRUMENTS.iter().map(|n| Instrument::sampler(n).label()));
    for g in sounds::GROUPS {
        let own = PRISM_PATCHES.iter().map(|(n, _)| *n).filter(|n| sounds::group(Some(n)) == g);
        let more = sounds::SYNTH.iter().filter(|s| s.0 == g).map(|s| s.1);
        v.extend(own.chain(more).map(|n| Instrument::prism(Some(n)).label()));
        for s in crate::model::Synth::ALL.into_iter().flat_map(|s| s.sounds()).filter(|s| s.0 == g) {
            v.push(format!("{g} · {}", s.1));
        }
        if g == "Drums" {
            v.push(Instrument::kit().label());
            v.extend(sounds::KITS.iter().map(|k| Instrument::drums(k.0).label()));
        }
    }
    v.extend(SAMPLER_INSTRUMENTS.iter().map(|n| Instrument::sampler(n).label()));
    v.push(Instrument::prism(None).label());
    v.extend(crate::gear::ports().iter().map(|p| Instrument::gear(p).label()));
    v.extend(crate::model::Synth::ALL.map(|s| format!("Synth · {}", s.plain())));
    v
}

/// How the song written as code names an instrument: as it's listed, but one made from a
/// recording by all there is to it.
pub fn written(i: &Instrument) -> String {
    match i {
        // (its knobs are written as any instrument's are)
        Instrument::Gear { port, channel, program, hear, ms, .. } => {
            let i = Instrument::Gear {
                port: port.clone(),
                channel: *channel,
                program: *program,
                hear: *hear,
                ms: *ms,
                values: vec![],
            };
            format!("{OUTSIDE}{}", serde_json::to_string(&i).unwrap_or_default())
        }
        Instrument::Sampler { sample: Some(r), instrument, .. } if !r.zones.is_empty() => {
            format!("{SEVERAL}{instrument} · {}", serde_json::to_string(r).unwrap_or_default())
        }
        Instrument::Sampler { sample: Some(r), .. } => {
            let how = match (&r.chops[..], r.hold) {
                ([], true) => "held".to_string(),
                ([], false) => "once".into(),
                (c, _) => c.iter().map(|t| format!("{t}")).collect::<Vec<_>>().join(","),
            };
            format!("{RECORDED}{} · {how} · {}", r.note, r.path)
        }
        Instrument::Prism { drawn: Some(d), .. } => format!("{DRAWN}{} · {}", d.to_text(), i.label()),
        _ => i.label(),
    }
}

const OUTSIDE: &str = "Outside · ";
const RECORDED: &str = "Recording · ";
const SEVERAL: &str = "Recordings · ";
const DRAWN: &str = "Drawn · ";

pub fn instrument_from(label: &str) -> Option<Instrument> {
    if let Some(name) = label.strip_prefix(crate::mine::MINE) {
        return crate::mine::get(name);
    }
    if let Some(port) = label.strip_prefix(crate::model::GEAR) {
        return Some(Instrument::gear(port));
    }
    if let Some(i) = label.strip_prefix(OUTSIDE) {
        return serde_json::from_str(i).ok();
    }
    if let Some(r) = label.strip_prefix(SEVERAL) {
        let (name, r) = r.split_once(" · ")?;
        let sample = Some(serde_json::from_str(r).ok()?);
        return Some(Instrument::Sampler { instrument: name.into(), values: vec![], sample });
    }
    if let Some(r) = label.strip_prefix(RECORDED) {
        let mut p = r.splitn(3, " · ");
        let (note, how, path) = (p.next()?.parse().ok()?, p.next()?, p.next()?);
        let hold = how == "held";
        let chops = how.split(',').filter_map(|t| t.parse().ok()).collect();
        let name = Path::new(path).file_stem()?.to_string_lossy().into_owned();
        let sample = Some(crate::model::Recorded { path: path.into(), note, hold, chops, zones: vec![], turns: false });
        return Some(Instrument::Sampler { instrument: name, values: vec![], sample });
    }
    if let Some((wave, base)) = label.strip_prefix(DRAWN).and_then(|r| r.split_once(" · ")) {
        let mut i = instrument_from(base)?;
        if let Instrument::Prism { drawn, .. } = &mut i {
            *drawn = crate::waveform::Table::from_text(wave);
        }
        return Some(i);
    }
    // (the names before the comma are as scripts and older versions have them)
    if matches!(label, "Kit" | "Drum kit") {
        return Some(Instrument::kit());
    }
    if let Some(name) = label.strip_prefix("Sampler · ").or(label.strip_prefix("Real · ")) {
        return Some(Instrument::sampler(name));
    }
    if let Some(name) = label.strip_prefix("Drum kit · ") {
        return Some(Instrument::drums(name));
    }
    let (group, name) = label.split_once(" · ")?;
    if group != "Prism" && !crate::sounds::GROUPS.contains(&group) {
        return None;
    }
    if let Some(i) = Instrument::own(name) {
        return Some(i);
    }
    let name = crate::model::SOUNDS.iter().find(|(_, plain)| *plain == name).map_or(name, |(n, _)| *n);
    Some(Instrument::prism((name != "Init").then_some(name)))
}

/// Where a set's sounds and recordings live: beside the set, or in the data folder.
const NO_TEMPO: &str = "Can't make that out: a tempo is a number from 20 to 400, such as 120";

/// The box a part of the song's named in.
fn part_box(i: usize) -> iced::widget::Id {
    iced::widget::Id::from(format!("part-{i}"))
}

/// A tempo that's been written, if it's one.
fn a_tempo(said: &str) -> Option<f64> {
    let t = said.trim().replace(',', ".").parse::<f64>().ok()?;
    (20.0..=400.0).contains(&t).then_some(t)
}

/// The theme last chosen (paper or dark), read at start.
pub fn load_look() {
    if let Ok(s) = std::fs::read_to_string(data_dir().join("look")) {
        style::set_paper(s.trim() == "paper");
    }
}

/// How moving a control while the set plays writes automation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoMode {
    /// nothing is written; lanes play
    Read,
    /// written while a control is held
    Touch,
    /// written from a touch until the set stops
    Latch,
    /// the selected track's lanes all take its controls' values
    Write,
}

impl AutoMode {
    pub const ALL: [AutoMode; 4] = [AutoMode::Read, AutoMode::Touch, AutoMode::Latch, AutoMode::Write];
    /// Whether what's done to the knobs as the song plays is kept in it.
    pub fn words(self) -> &'static str {
        match self {
            AutoMode::Read => "Not recorded",
            AutoMode::Touch => "Recorded while held",
            AutoMode::Latch => "Recorded from a touch on",
            AutoMode::Write => "All of them recorded",
        }
    }
}

/// A message's step in the history, as a person reads it ("Add device", "Volume").
pub const NAMELESS: &str = "Change the song";

/// What else a synth's control sets as it's set to this: the knobs of an effect, where they're of use
/// to begin with; and how much one thing moves another, some rather than none.
fn goes_with(inst: &Instrument, id: &str, v: f32) -> Vec<(String, f32)> {
    let Instrument::Prism { .. } = inst else { return vec![] };
    let was = inst.at(id, 0.0);
    if let Some(n) = id.strip_prefix("fx").and_then(|r| r.strip_suffix("_type")) {
        let kind = v.round() as i32;
        let new =
            crate::devices::all().iter().find(|d| kind > 0 && kind != was.round() as i32 && d.engine == Some(kind));
        let knobs = new.into_iter().flat_map(|d| d.params[1..9].iter().enumerate()).filter(|(_, p)| !p.hidden);
        return knobs.map(|(k, p)| (format!("fx{n}_{}", (b'a' + k as u8) as char), p.def)).collect();
    }
    if let Some(n) = id.strip_prefix("mod").and_then(|r| r.strip_suffix("_source"))
        && v == 0.0
        && was != 0.0
    {
        return vec![(format!("mod{n}_dest"), 0.0), (format!("mod{n}_amount"), 0.0)];
    }
    if let Some(n) = id.strip_prefix("mod").and_then(|r| r.strip_suffix("_dest"))
        && v != 0.0
        && inst.at(&format!("mod{n}_amount"), 0.0) == 0.0
    {
        return vec![(format!("mod{n}_amount"), 0.3)];
    }
    vec![]
}

/// A plain chord, as it's said.
pub(crate) fn chord_name(root: u8, minor: bool) -> String {
    format!("{} {}", roll::NAMES[root as usize % 12], if minor { "minor" } else { "major" })
}

fn step_name(m: &Message) -> String {
    if let Message::Once(m) = m {
        return step_name(m);
    }
    let d = format!("{m:?}");
    let head: String = d.chars().take_while(|c| c.is_alphanumeric()).collect();
    // (as somebody would say it)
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
        "ScriptRun" => "Run the code",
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
        "Mute" => "Mute or unmute",
        "Solo" => "Solo or unsolo",
        "Arm" => "Pick a track to record",
        "AddDevice" => "Add an effect",
        "RemoveDevice" => "Take off an effect",
        "MoveDevice" => "Move an effect",
        "DeviceOn" => "Switch an effect on or off",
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
        "ShiftSong" => "Move the whole song higher or lower",
        "Arpeggio" | "Chop" | "Ornament" | "Strum" | "Chord" => "Rework the notes",
        "SwapChord" => "Change a chord",
        "Idea" => "Try an idea",
        "ImportedProject" | "Opened" | "OpenPath" => "Open a project",
        "Newer" | "RestoreAutosave" => "Go to a later version",
        "KeepSoundAs" | "KeepSound" => "Save a sound",
        "Keyboard" => "Choose what plays a track",
        "LaneOn" | "Automate" | "ShowLane" | "HideLane" => "Change what moves a knob",
        "ModName" => "Name a knob",
        "NotesHeard" => "Turn a recording into notes",
        "Output" => "Choose where a track goes",
        "DrumFrom" => "Change a drum",
        "PadSound" | "Zone" | "ZonesFromRead" | "KeysFromRead" | "SampleNote" | "SampleHold" | "StudioSample" => {
            "Change a track's recordings"
        }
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
        "Undo" | "UndoTo" => "Undo",
        "UseFx" | "PresetLoad" => "Use a saved effect",
        "UseInstrument" => "Change a track's sound",
        "AddPlugin" => "Add a plugin",
        "AddSample" | "AudioLoaded" => "Bring in a sound",
        "XyMove" | "XyTarget" => "Change the Stage's box",
        "StudioSet" | "StudioTurn" | "StudioWave" | "StudioChop" | "StudioCorner" | "StudioBlend" | "StudioMood"
        | "StudioDot" | "StudioToy" | "StudioTune" | "StudioPiece" => "Change the sound in the Studio",
        "StudioKeep" | "StudioTape" | "LoopKeep" => "Put it in the song",
        "Gear" => "Change the gear on a track",
        "LostFound" => "Find lost sounds",
        "KeepPlayed" => "Keep what was played",
        "Cut" => "Cut",
        "SplitParts" | "SplitChosen" => "Take a recording apart",
        "ModSelect" => "Change how a knob moves",
        // (a button that comes to this wants a name of its own: a test says so)
        _ => NAMELESS,
    };
    nicer.into()
}

/// Sets opened or saved lately, the latest first.
pub fn recent() -> Vec<PathBuf> {
    std::fs::read_to_string(data_dir().join("recent.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<PathBuf>>(&t).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.exists())
        .collect()
}

fn remember(p: &Path) {
    let p = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let mut list = recent();
    list.retain(|x| *x != p);
    list.insert(0, p);
    list.truncate(12);
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(data_dir().join("recent.json"), serde_json::to_string(&list).unwrap_or_default());
}

/// Each save also kept as a version beside the set (the last 20), in "<set>.versions/".
fn keep_version(p: &Path, json: &str) {
    let Some(dir) = versions_dir(p) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let _ = std::fs::write(dir.join(format!("{stamp}.prismo")), json);
    let mut all = versions(p);
    while all.len() > 20 {
        if let Some((old, _)) = all.pop() {
            let _ = std::fs::remove_file(old);
        }
    }
}

fn versions_dir(p: &Path) -> Option<PathBuf> {
    let name = p.file_name()?.to_string_lossy().into_owned();
    Some(p.with_file_name(format!("{name}.versions")))
}

/// A set's saved versions, the latest first, with when (seconds since 1970).
pub fn versions(p: &Path) -> Vec<(PathBuf, u64)> {
    let Some(dir) = versions_dir(p) else { return vec![] };
    let mut v: Vec<(PathBuf, u64)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    let t = p.file_stem()?.to_str()?.parse().ok()?;
                    Some((p, t))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}

/// What went wrong with some files: the first of them, and how many more.
fn few(failed: &[String]) -> String {
    match failed {
        [] => String::new(),
        [one] => one.clone(),
        [one, rest @ ..] => format!("{one}. {} more had trouble too", rest.len()),
    }
}

/// What a file's called, without where it is.
fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

/// The set a saved version belongs to.
fn version_owner(p: &Path) -> Option<PathBuf> {
    let dir = p.parent()?;
    let name = dir.file_name()?.to_str()?.strip_suffix(".versions")?;
    Some(dir.with_file_name(name))
}

/// Where a saved project is backed up as it's worked on.
fn backup_of(p: &Path) -> PathBuf {
    p.with_extension("autosave.prismo")
}

/// Where a song that hasn't been saved is backed up, and where the one before it goes: one that was lost
/// isn't written over by the next.
fn backup_of_new() -> PathBuf {
    data_dir().join("autosave.json")
}
fn backup_before() -> PathBuf {
    data_dir().join("autosave-before.json")
}

/// Held as a backup's written; and counted up when there's to be none, so that one on its way doesn't
/// come after all.
static BACKING_UP: std::sync::Mutex<u64> = std::sync::Mutex::new(0);

/// Do away with a backup, and with any that's still being written.
fn drop_backup(p: &Path) {
    let mut n = BACKING_UP.lock().unwrap_or_else(|e| e.into_inner());
    *n += 1;
    let _ = std::fs::remove_file(p);
}

/// How long ago that was written.
fn age(p: &Path) -> Option<Duration> {
    std::fs::metadata(p).ok()?.modified().ok()?.elapsed().ok()
}

/// The demo as a whole song: the four bars laid out from start to end, and a second tune that
/// comes in for the last of it.
fn demo_song() -> Set {
    use crate::patterns::ALL;
    let mut s = Set::demo();
    if edit::make_song(&mut s).is_err() {
        return s;
    }
    // (a shorter wait for the drums)
    edit::remove_bars(&mut s, 0.0, 4);
    let last = s.markers.iter().find(|m| m.name == "Main again").map(|m| m.beat);
    if let (Some(at), Some(p)) = (last, ALL.iter().find(|p| p.name == "Falling tune")) {
        let notes = p.notes(Harmony::of(&s, at));
        let t = s.add_player("Music box", Instrument::prism(Some("Music box")));
        if let Some(c) = s.add_clip(t, at, p.length()).and_then(|c| s.clip_mut(c)) {
            (c.name, c.notes) = (p.name.into(), notes);
            let c = c.id;
            edit::fill_part(&mut s, c);
        }
        if let Some(d) = crate::presets::get(Some("hall"), "Concert hall").and_then(|d| d.into_iter().next()) {
            let d = crate::model::Device { id: s.new_id(), ..d };
            s.track_mut(t).into_iter().for_each(|t| t.devices.push(d.clone()));
        }
    }
    // (as "Balance it" has them)
    s.tracks.iter_mut().zip([-7.5, -3.0, -6.0, -3.0, -3.5]).for_each(|(t, v)| t.volume = v);
    s
}

/// What a track's called, when nobody's said: after the sound it plays.
fn called_after(inst: &Instrument) -> String {
    match inst {
        Instrument::Prism { patch, .. } => crate::sounds::group(patch.as_deref()).into(),
        i @ Instrument::Own { .. } => i.label().split(" · ").next().unwrap_or("Synth").into(),
        Instrument::Kit { .. } => "Drums".into(),
        Instrument::Sampler { instrument, .. } if crate::real::INSTRUMENTS.contains(&instrument.as_str()) => {
            instrument.clone()
        }
        Instrument::Sampler { .. } => "Sampler".into(),
        Instrument::Plugin { name, .. } | Instrument::Gear { port: name, .. } => name.clone(),
    }
}

/// Whether that's a name, or that name with a number after it.
fn is_called(name: &str, base: &str) -> bool {
    let rest = name.strip_prefix(base);
    rest.is_some_and(|r| r.is_empty() || r.strip_prefix(' ').is_some_and(|n| n.parse::<u32>().is_ok()))
}

/// That name, with a number after it if another track has it.
fn free_name(set: &Set, base: &str, but: Option<u64>) -> String {
    let taken = |name: &str| set.tracks.iter().any(|t| Some(t.id) != but && t.name == name);
    let more = (2..).map(|n| format!("{base} {n}"));
    std::iter::once(base.to_string()).chain(more).find(|n| !taken(n)).unwrap_or_default()
}

/// What a track's to be called once it plays something else, if it was called after what it played: a
/// harp called "Grand piano" helps nobody. A name somebody gave it stays, and so does one a script uses.
fn renamed_with(set: &Set, id: u64, inst: &Instrument, mine: Option<&str>) -> Option<String> {
    let t = set.track(id)?;
    let was = t.mine.clone().unwrap_or_else(|| called_after(&t.instrument));
    let is = mine.map_or_else(|| called_after(inst), Into::into);
    // (a song's begun with a "Piano")
    let piano = t.name == "Piano" && was.ends_with("piano");
    let after = (is_called(&t.name, &was) || piano) && !is_called(&t.name, &is) && !set.script.contains(&t.name);
    after.then(|| free_name(set, &is, Some(id)))
}

/// Three notes going up, one after another, in both ears. Loud enough to be sure of, and no louder.
fn test_sound(rate: f32) -> Vec<f32> {
    let each = 0.35;
    let mut out = Vec::new();
    for (i, hz) in [440.0f32, 554.37, 659.26].into_iter().enumerate() {
        let long = if i == 2 { 1.0 } else { each };
        for n in 0..(long * rate) as usize {
            let t = n as f32 / rate;
            let edge = (t / 0.01).min((long - t) / 0.05).clamp(0.0, 1.0);
            let x = (t * hz * std::f32::consts::TAU).sin() * (-t * 3.0).exp() * edge * 0.3;
            out.extend([x, x]);
        }
    }
    out
}

/// What a step did, and in brackets what to: "change the volume (Drums)".
fn with(did: Option<&str>, to: Option<&str>) -> Option<String> {
    let did = did?.to_lowercase();
    Some(match to {
        Some(to) if !did.is_empty() && !to.is_empty() => format!("{did} ({to})"),
        _ => did,
    })
}

/// A set to start from.
pub fn template(name: &str) -> Set {
    match name {
        "demo" => demo_song(),
        // what the first steps start from: a drum clip waiting to be filled, looping
        "first" => {
            let mut s = Set { name: "My first song".into(), loop_end: 4.0, ..Set::default() };
            let drums = s.add_player("Drums", Instrument::kit());
            s.add_player("Bass", Instrument::prism(Some("Reese")));
            s.add_player("Piano", Instrument::sampler("Grand piano"));
            // (a bar of it: all of what's looping is there to be filled, so none of it's silent)
            s.add_clip(drums, 0.0, 4.0);
            s
        }
        "beat" => {
            let mut s = Set { name: "Beat".into(), ..Set::default() };
            let drums = s.add_player("Drums", Instrument::kit());
            s.add_player("Bass", Instrument::prism(Some("Reese")));
            s.add_player("Piano", Instrument::sampler("Grand piano"));
            // (it's called a beat, so there is one: the rest is waiting to go with it)
            if let Some(p) = crate::patterns::ALL.iter().find(|p| p.part == crate::patterns::Part::Drums)
                && let Some(c) = s.add_clip(drums, 0.0, p.length())
            {
                if let Some(c) = s.clip_mut(c) {
                    (c.name, c.notes) = (p.name.into(), p.notes(None));
                }
                edit::fill_loop(&mut s, c);
            }
            s
        }
        "band" => {
            let mut s = Set { name: "Band".into(), ..Set::default() };
            for n in ["Vocal", "Guitar", "Bass", "Drums"] {
                s.add_track_of(n, Kind::Audio, Instrument::kit());
            }
            let r = s.add_track_of("Room", Kind::Return, Instrument::kit());
            s.add_device(r, "reverb");
            s.count_in = 1;
            s.metronome = true;
            // a take goes on till it's stopped
            s.looping = false;
            s
        }
        "live" => {
            let mut s = Set { name: "Live coding".into(), ..Set::default() };
            s.add_player("Drums", Instrument::kit());
            s.add_player("Bass", Instrument::prism(Some("Reese")));
            s.script = EXAMPLE.into();
            s
        }
        _ => Set::default(),
    }
}

/// Every plugin, each file looked at in a process of its own: one that crashes or hangs is put
/// on a list and left alone from then on, and Prismo carries on.
pub fn scan_safely() -> Vec<crate::clap_host::Info> {
    let blocked_file = data_dir().join("blocked-plugins.json");
    let mut blocked: Vec<PathBuf> =
        std::fs::read_to_string(&blocked_file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let Ok(exe) = std::env::current_exe() else { return crate::clap_host::scan() };
    let mut out = Vec::new();
    for f in crate::clap_host::files() {
        if blocked.contains(&f) {
            continue;
        }
        let child = std::process::Command::new(&exe)
            .arg("--plugins")
            .arg(&f)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn();
        let Ok(mut child) = child else { continue };
        let started = Instant::now();
        let ok = loop {
            match child.try_wait() {
                Ok(Some(st)) => break st.success(),
                Ok(None) if started.elapsed() > Duration::from_secs(20) => {
                    let _ = child.kill();
                    break false;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => break false,
            }
        };
        if !ok {
            blocked.push(f);
            continue;
        }
        let mut text = String::new();
        if let Some(mut so) = child.stdout.take() {
            use std::io::Read;
            let _ = so.read_to_string(&mut text);
        }
        out.extend(crate::clap_host::parse_listing(&text));
    }
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(&blocked_file, serde_json::to_string(&blocked).unwrap_or_default());
    out
}

/// Plugins in their own processes, if that was chosen last time.
pub fn load_sandbox() {
    crate::sandbox::tidy();
    if std::fs::read_to_string(data_dir().join("sandbox")).is_ok_and(|s| s.trim() == "on") {
        crate::sandbox::set_enabled(true);
    }
}

/// Whether the tour has been seen.
pub fn toured() -> bool {
    data_dir().join("toured").exists()
}

/// Where a plugin's presets are kept.
fn presets_dir(id: &str) -> PathBuf {
    data_dir().join("presets").join(sanitize(id))
}

/// The knobs of one's own that a kept sound comes with, in place of the last sound's.
fn put_knobs(s: &mut Set, track: u64, name: &str) {
    let mut new = crate::mine::knobs(name);
    for k in &mut new {
        k.id = s.new_id();
    }
    let Some(t) = s.track_mut(track) else { return };
    let sounds =
        |m: &Modulator| m.turned().is_some() && m.routes.iter().all(|r| matches!(r.target, Target::Instrument { .. }));
    if !new.is_empty() {
        t.mods.retain(|m| !sounds(m));
    }
    t.mods.extend(new);
    t.mods.truncate(crate::audio::MAX_MODS);
}

/// A plugin's presets, by name.
pub fn presets(id: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(presets_dir(id))
        .map(|r| {
            r.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension()? == "state").then(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()))?
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Scripts to start from.
pub const SCRIPTS: &[(&str, &str)] = &[
    ("Loops to start with", EXAMPLE),
    ("Night drive (a whole song)", include_str!("../../../wish/examples/night-drive.wish")),
    (
        "A controller",
        "-- knobs 1 to 4 on a controller: the selected tracks' volumes\nlocal names = {\"Pad\", \"Bass\", \"Drums\", \"Keys\"}\nfor i, n in ipairs(names) do\n  midi.cc(20 + i, function(v) host.track(n).volume = -40 + v * 46 end)\nend\n",
    ),
];

pub(crate) fn data_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("prismo")
}

impl App {
    /// The window, with audio if there's an output (the tests make one without).
    pub fn new(set: Set, path: Option<PathBuf>, with_audio: bool) -> App {
        let audio_setup: audio::AudioSetup = std::fs::read_to_string(data_dir().join("audio.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let (output, player) = if with_audio {
            match audio::open_with(&audio_setup) {
                Ok((o, h)) => (Some(o), Some(h)),
                Err(e) => {
                    eprintln!("prismo: no audio: {e}");
                    (None, None)
                }
            }
        } else {
            (None, None)
        };
        let rate = player.as_ref().map(|h| h.rate).unwrap_or(48000.0);
        let status = if with_audio && player.is_none() { String::new() } else { String::new() };
        let mut app = App {
            tempo: format!("{:.1}", set.tempo),
            set,
            history: History::default(),
            path,
            dirty: false,
            output,
            player,
            rate,
            pool: Pool { rate, ..Pool::default() },
            making: HashSet::new(),
            sent: HashMap::new(),
            sent_devices: HashSet::new(),
            boxes: Default::default(),
            plan: Plan::default(),
            playhead: 0.0,
            playing: false,
            recording: false,
            rec_notes: Vec::new(),
            rec_files: Vec::new(),
            rec_frames: 0,
            rec_rounds: 0,
            layers: Default::default(),
            rec_from: None,
            rec_audio_from: 0.0,
            meters: vec![(0.0, 0.0); audio::MAX_SLOTS + 1],
            lufs: (-70.0, -70.0, -70.0),
            over: None,
            load: 0.0,
            view: View::Arrange,
            tab: Tab::Devices,
            part: None,
            twins: Default::default(),
            panel: true,
            track: None,
            selected: Vec::new(),
            open: None,
            notes: Vec::new(),
            clipboard: Vec::new(),
            copied_from: Began::Anywhere,
            stretched: None,
            note_clipboard: (Vec::new(), 0.0),
            menu: None,
            steps: None,
            size: (1480.0, 940.0),
            window: (1480.0, 940.0),
            big: 1.0,
            lanes_y: 0.0,
            renaming: None,
            looping: None,
            strip_held: None,
            name_twice: false,
            studio: Default::default(),
            keeping: None,
            shown_part: Default::default(),
            keeping_fx: None,
            chain_put: None,
            chain_name: String::new(),
            forgetting: None,
            taste: vec![],
            swapped: None,
            record_soon: false,
            piano: false,
            octave: 0,
            held: Vec::new(),
            taps: Vec::new(),
            nudged: None,
            browse_group: "All".into(),
            own_sound: false,
            heard: None,
            looked: false,
            on_notes: false,
            export_more: false,
            zoom: 28.0,
            scroll: 0.0,
            top: 84,
            shown: HashMap::new(),
            gesture: None,
            status,
            choices: choices(),
            inst_group: crate::params::MAIN.into(),
            mod_sel: None,
            filter: String::new(),
            auto_mode: AutoMode::Read,
            latched: Vec::new(),
            snap_at: None,
            grid: 0.25,
            drum_grid: true,
            hit: Default::default(),
            all_drums: false,
            drums_hit: Default::default(),
            under: Default::default(),
            scale: None,
            any_notes: false,
            step: None,
            palette: None,
            offer: None,
            round: Default::default(),
            wires: keyboards::Wires::load(),
            decks: decks::Decks::load(),
            more_setup: false,
            more_tracks: false,
            lost: vec![],
            shelf: crate::shelf::Shelf::read(&std::fs::read_to_string(data_dir().join("shelf")).unwrap_or_default()),
            scanned: false,
            picked: vec![],
            picked_of: 0,
            sample_folder: None,
            sample_kind: None,
            star_tag: None,
            lost_shown: false,
            library: None,
            screen: Default::default(),
            apart: None,
            library_wants: crate::library::wanting(&library_dir()),
            came: None,
            all_fx: false,
            with: With::Alone,
            lead: None,
            told: Default::default(),
            agreed: 120.0,
            lead_starts: 0,
            net: Default::default(),
            closing: None,
            newer: None,
            lead_going: false,
            air: Air::default(),
            launcher: clips::State::default(),
            learn_armed: false,
            learn: None,
            mpe: false,
            clip_wish: false,
            ideas: 0,
            clip_code: iced::widget::text_editor::Content::new(),
            clip_round: 0,
            help: None,
            audio_setup,
            outputs: Vec::new(),
            inputs: Vec::new(),
            out_channels: 2,
            browse_query: String::new(),
            browse_shelf: "All".into(),
            tunes_first: crate::patterns::Part::ALL,
            samples: Vec::new(),
            xy: (None, None),
            doing: String::new(),
            gesture_name: String::new(),
            home: false,
            export: None,
            tap: Vec::new(),
            spectrum: Vec::new(),
            tuner: None,
            tap_loudness: Loudness::new(rate as f32),
            tap_lufs: -70.0,
            watching: u64::MAX,
            focus: u64::MAX,
            last_save: Instant::now(),
            backed: None,
            kept: false,
            warp_text: String::new(),
            draft: None,
            made: None,
            clicking: false,
            no_click: false,
            played: None,
            fresh: vec![],
            asked: None,
            fresh_laid: false,
            off_stage: None,
            in_hand: None,
            picked_sound: None,
            ready: None,
            said: std::time::Instant::now(),
            lit: None,
            carry: None,
            holding: None,
            put: None,
            edits: 0,
            within: 0,
            drop: None,
            named: None,
            leaving: None,
            let_go: false,
            touched: None,
            dropped: vec![],
            hits: (0, Vec::new()),
            stale: false,
            plugins: HashMap::new(),
            found: Vec::new(),
            windows: HashMap::new(),
            main: None,
            script: None,
            editor: iced::widget::text_editor::Content::new(),
            repl: String::new(),
            script_log: Vec::new(),
            loops: Vec::new(),
        };
        app.start_script();
        app.editor = iced::widget::text_editor::Content::with_text(if app.set.script.is_empty() {
            EXAMPLE
        } else {
            &app.set.script
        });
        app.track = app.set.tracks.first().map(|t| t.id);
        app.sync();
        app
    }

    /// Where recordings go: beside the set, or in the data folder.
    fn recordings_dir(&self) -> PathBuf {
        match &self.path {
            Some(p) => p.parent().map(|d| d.join("Recordings")).unwrap_or_else(|| data_dir().join("recordings")),
            None => data_dir().join("recordings"),
        }
    }

    /// Wish's thread, feeding the player what its loops play.
    fn start_script(&mut self) {
        let (shared, ring) = match &mut self.player {
            Some(p) => {
                let (tx, rx) = rtrb::RingBuffer::new(8192);
                p.send(Command::Script(rx));
                (Some(p.shared.clone()), Some(tx))
            }
            None => (None, None),
        };
        if shared.is_some() {
            self.script = Some(crate::script::spawn(shared, ring, self.rate));
        }
    }

    /// Open the audio again, as `audio_setup` says: everything is made afresh at its rate.
    fn reopen_audio(&mut self) -> Task<Message> {
        let _ = std::fs::create_dir_all(data_dir());
        let _ =
            std::fs::write(data_dir().join("audio.json"), serde_json::to_string(&self.audio_setup).unwrap_or_default());
        self.capture_states();
        self.script = None;
        self.player = None;
        self.output = None;
        self.out_channels = audio::channels(self.audio_setup.device.as_deref());
        match audio::open_with(&self.audio_setup) {
            Ok((o, h)) => {
                self.rate = h.rate;
                self.output = Some(o);
                self.player = Some(h);
                self.status = format!("Playing through {}", self.audio_name());
            }
            Err(e) => self.status = format!("No audio: {e}"),
        }
        self.sent.clear();
        self.pool.sounds.clear();
        self.pool.variants.clear();
        self.pool.rate = self.rate;
        self.start_script();
        if let Some(p) = &mut self.player
            && self.mpe
        {
            p.send(Command::Mpe(true));
        }
        self.sync();
        if self.player.is_some() {
            // the new player hasn't been told any of this
            (self.watching, self.focus) = (u64::MAX, u64::MAX);
            self.bluetooth_again();
            let said = std::mem::take(&mut self.status);
            self.wires_again();
            self.beats_again();
            self.lead_again();
            self.net.over_again();
            self.status = said;
        }
        self.load_sounds()
    }

    /// Start-up work: read the set's sounds, find MIDI inputs.
    pub fn boot(&mut self) -> Task<Message> {
        let mut tasks = vec![self.load_sounds()];
        if let Some(id) = self.main {
            tasks.push(iced::window::scale_factor(id).map(Message::Scale));
            tasks.push(iced::window::run(id, |w| crate::reader::attach(raw_handle(w))).map(|_| Message::ReaderReady));
        }
        if self.player.is_some() {
            self.outputs = audio::outputs();
            self.out_channels = audio::channels(self.audio_setup.device.as_deref());
            self.inputs = audio::inputs();
        }
        // PRISMO_PLUGIN=path#id: start with that plugin on a track, its window open (for trying
        // a plugin out, and for checking hosting by hand)
        if let Some((path, id)) = std::env::var("PRISMO_PLUGIN")
            .ok()
            .and_then(|v| v.split_once('#').map(|(a, b)| (a.to_string(), b.to_string())))
        {
            let name = crate::clap_host::list(Path::new(&path))
                .ok()
                .and_then(|l| l.into_iter().find(|i| i.id == id))
                .map(|i| i.name)
                .unwrap_or_else(|| id.clone());
            let _ = self.update(Message::AddTrack(
                Kind::Instrument,
                Instrument::Plugin { path, id, name, state: None, values: vec![] },
            ));
            if let Some(t) = self.track {
                tasks.push(Task::done(Message::PluginWindow(t)));
            }
        }
        if self.player.is_some() {
            tasks.push(Task::done(Message::MidiRefresh));
            tasks.push(Task::done(Message::BluetoothWake));
        }
        Task::batch(tasks)
    }

    pub fn title(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned());
        // (looked at after every change)
        crate::opened::UNSAVED.store(self.dirty, std::sync::atomic::Ordering::Relaxed);
        format!("{}{} · Prismo", if self.dirty { "• " } else { "" }, name.unwrap_or_else(|| self.set.name.clone()))
    }

    pub fn audio_name(&self) -> String {
        match &self.output {
            Some(o) => format!(
                "{} · {} Hz{}",
                o.output_name,
                self.rate as u32,
                match o.input() {
                    audio::InputState::Open(i) => format!(" · input {i}"),
                    audio::InputState::Opening => " · input opening".into(),
                    audio::InputState::Failed(e) => format!(" · no input: {e}"),
                    audio::InputState::Closed => String::new(),
                }
            ),
            None => "No audio device".into(),
        }
    }

    /// Send the set to the player, with new engines for tracks whose instrument changed and
    /// devices it hasn't got.
    fn sync(&mut self) {
        self.stale = true;
        self.plan = plan::plan(&self.set);
        // an audio track armed: now there's a use for the input
        let comes_back = |t: &crate::model::Track| {
            matches!(t.instrument, Instrument::Gear { hear: Some(_), .. })
                || t.devices.iter().any(|d| d.kind == "outside")
        };
        if self.set.all_tracks().any(|t| t.arm && t.kind == Kind::Audio && t.from.of_card() || comes_back(t))
            && let Some(o) = &mut self.output
        {
            o.listen();
        }
        if self.player.is_none() {
            // no sound card: plugins still load, for their controls and windows
            let mut want: Vec<(u64, Option<Instrument>, Option<crate::model::Device>)> = Vec::new();
            for t in self.set.all_tracks() {
                if matches!(t.instrument, Instrument::Plugin { .. })
                    && t.kind == Kind::Instrument
                    && !self.plugins.contains_key(&t.id)
                {
                    want.push((t.id, Some(t.instrument.clone()), None));
                }
                for d in &t.devices {
                    if d.kind.starts_with("clap:") && !self.plugins.contains_key(&d.id) {
                        want.push((d.id, None, Some(d.clone())));
                    }
                }
            }
            for (owner, inst, dev) in want {
                let ui = match (inst, dev) {
                    (Some(i), _) => Running::new_plugin(&i, self.rate as f32).map(|(_, ui)| ui),
                    (_, Some(d)) => crate::devices::Running::for_device(&d, self.rate as f32).and_then(|(_, ui)| ui),
                    _ => None,
                };
                if let Some(ui) = ui {
                    self.plugins.insert(owner, ui);
                }
            }
            return;
        }
        let Some(player) = &mut self.player else { return };
        player.collect();
        let mut instruments = Vec::new();
        let mut values = Vec::new();
        for t in self.set.all_tracks() {
            if t.kind != Kind::Instrument {
                continue;
            }
            match self.sent.get(&t.id) {
                Some(old) if old == &t.instrument => {}
                Some(old) if old.same_base(&t.instrument) => {
                    // only values changed: set the ones that differ
                    for (id, v) in t.instrument.values() {
                        if old.value(id) != Some(*v)
                            && let Some(i) = crate::params::index_of(&t.instrument, id)
                        {
                            values.push((t.id, i, *v));
                        }
                    }
                    // values gone back to their defaults
                    for (id, _) in old.values() {
                        if t.instrument.value(id).is_none()
                            && let Some(i) = crate::params::index_of(&t.instrument, id)
                        {
                            values.push((
                                t.id,
                                i,
                                t.instrument.at(id, crate::params::instrument(&t.instrument)[i].def),
                            ));
                        }
                    }
                    self.sent.insert(t.id, t.instrument.clone());
                }
                _ => {
                    let made = if matches!(t.instrument, Instrument::Plugin { .. }) {
                        Running::new_plugin(&t.instrument, player.rate as f32).map(|(r, ui)| (r, Some(ui)))
                    } else {
                        Running::new(&t.instrument, player.rate as f32).map(|r| (r, None))
                    };
                    match made {
                        Some((r, ui)) => {
                            instruments.push((t.id, r));
                            self.sent.insert(t.id, t.instrument.clone());
                            match ui {
                                Some(ui) => {
                                    self.plugins.insert(t.id, ui);
                                }
                                None => {
                                    self.plugins.remove(&t.id);
                                }
                            }
                        }
                        None => self.status = format!("Couldn't load {}", t.instrument.label()),
                    }
                }
            }
        }
        let mut devices = Vec::new();
        let mut live = HashSet::new();
        for t in self.set.all_tracks() {
            for d in &t.devices {
                live.insert(d.id);
                // (a box outside that's plugged in elsewhere, or takes another time, is another)
                if d.kind == "outside" {
                    let now = [d.params[0].to_bits(), d.params[4].to_bits()];
                    if self.boxes.insert(d.id, now).is_some_and(|was| was != now) {
                        self.sent_devices.remove(&d.id);
                    }
                }
                if !self.sent_devices.contains(&d.id) {
                    match crate::devices::Running::for_device(d, player.rate as f32) {
                        Some((r, ui)) => {
                            devices.push((d.id, r));
                            if let Some(ui) = ui {
                                self.plugins.insert(d.id, ui);
                            }
                        }
                        None => self.status = format!("Couldn't load {}", d.kind),
                    }
                    self.sent_devices.insert(d.id);
                }
            }
        }
        self.sent_devices.retain(|d| live.contains(d));
        // a plugin whose track or device has gone (its window with it)
        let gone: Vec<u64> = self
            .plugins
            .keys()
            .copied()
            .filter(|k| {
                !live.contains(k)
                    && !self.set.track(*k).is_some_and(|t| matches!(t.instrument, Instrument::Plugin { .. }))
            })
            .collect();
        for k in gone {
            if let Some(p) = self.plugins.remove(&k) {
                p.close_gui();
            }
        }
        self.sent.retain(|id, _| self.set.track(*id).is_some_and(|t| t.kind == Kind::Instrument));
        if let Some(s) = &self.script {
            let _ = s.tx.send(crate::script::ToScript::Set(Arc::new(self.set.clone())));
        }
        let mut set = self.set.clone();
        if self.lead.is_some() {
            // (whoever's followed says how fast: the song's own changes wait till it's alone)
            set.tempo_changes.clear();
        }
        let song =
            Command::Song { set: Arc::new(set), plan: Arc::new(self.plan.clone()), instruments, devices, values };
        if !player.send(song) {
            self.status = "The audio thread is behind".into();
        }
    }

    /// Put a track's instrument controls a modulator moved back where they rest (after it stops
    /// moving them).
    fn settle(&mut self, track: u64, ids: Vec<String>) {
        let Some(t) = self.set.track(track) else { return };
        let mut out = Vec::new();
        for id in ids {
            if let Some(i) = crate::params::index_of(&t.instrument, &id) {
                let def = crate::params::instrument(&t.instrument)[i].def;
                out.push(Command::Value { track, index: i, value: t.instrument.at(&id, def) });
            }
        }
        for c in out {
            self.send(c);
        }
    }

    /// The instrument controls a modulator moves.
    fn mod_inst_ids(&self, track: u64, m: u64, only: Option<usize>) -> Vec<String> {
        let Some(x) = self.set.track(track).and_then(|t| t.mods.iter().find(|x| x.id == m)) else { return vec![] };
        x.routes
            .iter()
            .enumerate()
            .filter(|(i, _)| only.is_none_or(|o| o == *i))
            .filter_map(|(_, r)| if let Target::Instrument { id } = &r.target { Some(id.clone()) } else { None })
            .collect()
    }

    fn send(&mut self, c: Command) {
        if let Some(p) = &mut self.player {
            p.send(c);
        }
    }

    fn send_pool(&mut self) {
        // (how long a sound is was needed to bring what's backwards in an older song up to date)
        let (pool, rate) = (&self.pool, self.rate);
        let long = |id| pool.sounds.get(&id).map(|a| a.frames as f64 / rate);
        let old = |c: &crate::model::Clip| c.audio.as_ref().is_some_and(|p| p.from_end && long(p.sound).is_some());
        if self.set.tracks.iter().any(|t| t.clips.iter().any(old) || t.slots.iter().any(|s| old(&s.clip))) {
            self.set.settle(long);
            self.sync();
        }
        let p = Arc::new(self.pool.clone());
        self.send(Command::Pool(p));
    }

    /// Change the set as one undoable edit.
    fn edit(&mut self, f: impl FnOnce(&mut Set)) {
        // (what came before it goes before it)
        self.step_done();
        let before = self.set.clone();
        f(&mut self.set);
        // a loop round the whole song goes on being round the whole of it as it grows: what's
        // just been added would never be heard otherwise
        let (was, is) = (before.length(), self.set.length());
        if self.set.looping
            && is > was
            && was > 0.0
            && before.loop_start == 0.0
            && before.loop_end >= was - 1e-6
            && before.loop_end < is
            && self.set.loop_end == before.loop_end
        {
            self.set.loop_end = is;
        }
        if self.set != before {
            let to = crate::model::changed(&before, &self.set);
            self.history.push_named(self.to_keep(before), self.doing.clone(), to);
            self.dirty = true;
            self.edits += 1;
            self.sync();
        }
    }

    /// The clip begun with something ready-made, if it's still just that and it's the one in hand; and
    /// what's next to try in its place.
    fn another(&self) -> Option<(u64, &'static crate::patterns::Pattern)> {
        use crate::patterns::Part;
        let (id, with) = self.ready?;
        let (t, c) = self.set.clip(id)?;
        if self.recording || self.open != Some(id) && !self.selected.contains(&id) {
            return None;
        }
        let first = panel::part_for(t);
        // (after all the chords, the tunes, and the other way about)
        let then = match first {
            Part::Chords => Some(Part::Melody),
            Part::Melody => Some(Part::Chords),
            _ => None,
        };
        let bar = time::bar_of(&self.set, c.start + 1e-6).2;
        let of = |part| crate::patterns::of(part, bar);
        let all: Vec<_> = of(first).into_iter().chain(then.into_iter().flat_map(of)).collect();
        let at = all.iter().position(|p| p.name == c.name && p.notes_in(with, bar) == c.notes)?;
        let next = all[(at + 1) % all.len()];
        // (one that's longer mustn't go over what comes after)
        let end = c.start + c.length.max(next.length_in(bar));
        let room = !t.clips.iter().any(|x| x.id != id && x.start < end - 1e-6 && x.start + x.length > c.start + 1e-6);
        room.then_some((id, next))
    }

    /// The sound to try after one that's just been picked, if that's still the last thing done: its
    /// track, what it's called, and what the one there now is.
    fn next_sound(&self) -> Option<(u64, String, String)> {
        let (id, label, edits) = self.picked_sound.as_ref()?;
        let still = *edits == self.edits && self.track == Some(*id) && !self.recording;
        still.then(|| self.after_sound(*id, label))?
    }

    fn after_sound(&self, id: u64, label: &str) -> Option<(u64, String, String)> {
        let all: Vec<String> = self.sound_menu(self.set.track(id)?).into_iter().filter(|s| s != panel::MORE).collect();
        let at = all.iter().position(|s| s == label)?;
        let name = label.split_once(" · ").map_or(label, |x| x.1);
        (all.len() > 1).then(|| (id, all[(at + 1) % all.len()].clone(), name.to_string()))
    }

    /// Get ready for something, which will be a step for Undo itself: this isn't one.
    fn quietly(&mut self, f: impl FnOnce(&mut Set)) {
        self.step_done();
        f(&mut self.set);
        self.sync();
    }

    /// Whole rows of notes in sight in the note editor.
    fn roll_rows(&self) -> i32 {
        // (in the grid, a clip has a row more of controls)
        let tools = if self.view == View::Clips { 146.0 } else { 116.0 };
        ((self.panel_h() - tools) / roll::NOTE_ROW).floor().max(4.0) as i32
    }

    /// How many of the open clip's notes (the chosen ones, if there are any) are in sight.
    fn notes_seen(&self) -> usize {
        let (top, rows) = (self.top as i32, self.roll_rows());
        self.notes_shown().iter().filter(|k| (top - rows + 1..=top).contains(&(**k as i32))).count()
    }

    fn notes_shown(&self) -> Vec<u8> {
        let Some((_, c)) = self.open_clip() else { return vec![] };
        let of = |(i, n): (usize, &Note)| (self.notes.is_empty() || self.notes.contains(&i)).then_some(n.key);
        c.notes.iter().enumerate().filter_map(of).collect()
    }

    /// Notes have moved: if fewer are in sight than there were, go where they went.
    fn follow_notes(&mut self, seen: usize) {
        let keys = self.notes_shown();
        if !keys.is_empty() && self.notes_seen() < seen.min(keys.len()) {
            self.top = roll::best_top(&keys, self.roll_rows());
        }
    }

    /// Put another song in this one's place. Undo leads back to this one, and to its file.
    fn swap_song(&mut self, song: Set, file: Option<PathBuf>) {
        self.end_loop();
        let was = self.set.clone();
        // (what's backed up is the last one's)
        (self.kept, self.backed) = (false, None);
        self.edit(|s| *s = song);
        let from = std::mem::replace(&mut self.path, file);
        if self.set != was {
            self.history.was_in(from);
        }
    }

    /// Undo or redo led to another song: its sounds are to be loaded again, and what was said
    /// about the other's no longer so.
    fn back_in_song(&mut self) -> Task<Message> {
        self.newer = None;
        self.came = None;
        self.shown.clear();
        self.pool.sounds.clear();
        self.pool.variants.clear();
        self.load_sounds()
    }

    /// What was being turned is a step of its own by now, whether or not it was let go of.
    fn step_done(&mut self) {
        if let Some(before) = self.gesture.take()
            && before != self.set
        {
            let to = crate::model::changed(&before, &self.set);
            self.history.push_named(self.to_keep(before), self.gesture_name.clone(), to);
            self.sync();
        }
    }

    /// Change the set during a gesture (a knob, a slider): one undo when it's let go.
    fn gesture(&mut self, f: impl FnOnce(&mut Set)) {
        if self.gesture.is_some() && self.gesture_name != self.doing {
            self.step_done();
        }
        if self.gesture.is_none() {
            self.gesture = Some(self.set.clone());
            self.gesture_name = self.doing.clone();
        }
        f(&mut self.set);
        self.dirty = true;
        self.sync();
    }

    pub fn open_clip(&self) -> Option<(&crate::model::Track, &Clip)> {
        self.set.clip(self.open?)
    }

    /// The tracks in the order the arrangement shows them (for moving clips between rows).
    pub(crate) fn order(&self) -> Vec<u64> {
        self.set.tracks.iter().filter(|t| !self.set.hidden(t.id)).map(|t| t.id).collect()
    }

    fn after_history(&mut self) {
        self.selected.retain(|c| self.set.clip(*c).is_some());
        if self.open.is_some_and(|c| self.set.clip(c).is_none()) {
            self.open = None;
        }
        if let Some((_, c)) = self.open_clip() {
            let n = c.notes.len();
            self.notes.retain(|i| *i < n);
        } else {
            self.notes.clear();
        }
        if self.track.is_some_and(|t| self.set.track(t).is_none()) {
            self.track = self.set.tracks.first().map(|t| t.id);
        }
        self.tempo = format!("{:.1}", self.set.tempo);
        if !self.set.script.is_empty() && self.editor.text().trim_end() != self.set.script.trim_end() {
            self.editor = iced::widget::text_editor::Content::with_text(&self.set.script);
        }
        self.sync();
    }

    /// Have an opened song in sight, where it starts: it may be far along the timeline, or only
    /// in the grid. Play starts there, too.
    fn show_start(&mut self) {
        self.scroll = 0.0;
        self.track = self.track.or(self.set.tracks.first().map(|t| t.id));
        let _ = self.update(Message::Seek(0.0));
        let first = self.set.tracks.iter().flat_map(|t| &t.clips).map(|c| c.start).reduce(f64::min);
        let Some(first) = first else {
            let grid = self.set.tracks.iter().any(|t| !t.slots.is_empty());
            let _ = self.update(Message::SetView(if grid { View::Clips } else { View::Arrange }));
            return;
        };
        let _ = self.update(Message::SetView(View::Arrange));
        let wide = ((self.size.0 - arrange::HEADER) / self.zoom) as f64;
        if first > wide * 0.8 {
            let bar = self.set.beats_per_bar.max(1) as f64;
            let _ = self.update(Message::Seek((first / bar).floor() * bar));
            self.scroll = (self.playhead - bar).max(0.0);
        }
    }

    fn rows(&self) -> Vec<timeline::Row> {
        timeline::rows(&self.set, &self.shown)
    }

    /// Write an automation point where the playhead is, if writing automation while playing.
    fn write_auto(&mut self, track: u64, target: Target, value: f32) {
        if self.learn_armed {
            let name = timeline::target_name(&self.set, track, &target);
            self.status = format!("{name}: now move the knob on your controller that's to turn it");
            self.learn = Some((track, target.clone()));
        }
        if !(self.auto_mode != AutoMode::Read && self.playing) {
            // (it'd go back to its line as soon as the song played, and nobody'd know why)
            let drawn = |t: &crate::model::Track| {
                t.automation.iter().any(|l| l.target == target && l.on && !l.points.is_empty())
            };
            if self.set.track(track).is_some_and(drawn) {
                let name = timeline::target_name(&self.set, track, &target);
                let place = if self.view == View::Arrange { "" } else { " in Arrange" };
                self.status = format!(
                    "{name} follows its line when the song plays. To set it by hand, press On beside the line{place}"
                );
                let list = self.shown.entry(track).or_default();
                if !list.contains(&target) {
                    list.push(target);
                }
            }
            return;
        }
        if self.auto_mode == AutoMode::Latch {
            match self.latched.iter_mut().find(|(t, g, _)| *t == track && *g == target) {
                Some(l) => l.2 = value,
                None => self.latched.push((track, target.clone(), value)),
            }
        }
        self.put_point(track, target, value);
    }

    fn put_point(&mut self, track: u64, target: Target, value: f32) {
        let at = self.playhead;
        if let Some(t) = self.set.track_mut(track) {
            let lane = t.lane_mut(&target);
            // keep the lane thin: one point per sixteenth while writing
            lane.points.retain(|p| (p.beat - at).abs() >= 0.125);
            lane.points.push(Point { beat: at, value, bend: 0.0 });
            lane.sort();
        }
        let list = self.shown.entry(track).or_default();
        if !list.contains(&target) {
            list.push(target);
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let name = self
            .steps
            .is_some()
            .then(|| format!("{message:?}").chars().take_while(|c| c.is_alphanumeric()).collect::<String>());
        // (first, so that the same thing said again is new)
        if self.is_old_news(self.said.elapsed()) {
            self.status.clear();
        }
        // (what's still going on, or was made and can be shown, is so whatever else is done)
        let stays = self.recording || self.status.ends_with('…') || self.just_made();
        let before = if self.within == 0 && !stays { std::mem::take(&mut self.status) } else { self.status.clone() };
        let (edits, chosen) = (self.edits, self.track);
        // (a note's just been picked: there's what to do with that one to say)
        let picks = matches!(&message, Message::SelectNotes(n) if !n.is_empty() && *n != self.notes);
        self.within += 1;
        let mut task = self.act(message);
        self.within -= 1;
        let spoke = self.within == 0 && !stays && !self.status.is_empty();
        if self.within == 0 {
            self.keep_looping();
        }
        // what was said before stands till something else is, or till the song's been changed since
        if self.within == 0 && self.status.is_empty() && self.edits == edits && !picks {
            self.status.clone_from(&before);
        }
        // what's folded away isn't what's chosen, where it can't be seen (the mixer has them all)
        if matches!(self.view, View::Arrange | View::Clips)
            && let Some(t) = self.track.filter(|t| self.set.hidden(*t))
        {
            self.track = self.set.up_from(t).find(|t| !self.set.hidden(t.id)).map(|t| t.id);
        }
        // a track that's just been made is at the bottom, which may be far out of sight
        if self.track != chosen && self.view == View::Arrange && self.track_out_of_sight().is_some() {
            task = Task::batch([task, self.show_track()]);
        }
        if let Some(plain) = why::line(&self.status) {
            self.status = plain;
        }
        if spoke || self.status != before {
            self.said = std::time::Instant::now();
        }
        if let Some(name) = name {
            self.step_on(&name);
        }
        task
    }

    pub(crate) fn has_copied(&self) -> bool {
        !self.clipboard.is_empty()
    }

    /// Whether there's a track to record on. With only one it could be, it needn't be chosen first;
    /// with none, there's nothing to click, and what to do about that is said.
    fn somewhere_to_record(&mut self) -> bool {
        let takes = |t: &&crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
        let could: Vec<u64> = self.set.tracks.iter().filter(takes).map(|t| t.id).collect();
        let chosen = self.track.is_some_and(|t| could.contains(&t));
        match could[..] {
            [] => {
                let first = match self.view {
                    View::Arrange | View::Clips => "Choose Record",
                    _ => "In Arrange, choose Record",
                };
                self.status = format!(
                    "There's no track to record on yet. {first} for a voice, or Piano to play with the letters"
                );
                return false;
            }
            [one] if !chosen => self.track = Some(one),
            _ => {}
        }
        true
    }

    /// Nothing at all from the microphone for a few seconds is said while there's still time to do
    /// something about it, and no longer than it's so. (A live one's never quite silent.)
    fn heed_silence(&mut self) {
        let hears = |f: &&TakeFile| self.set.track(f.track).is_some_and(|t| t.from.of_card());
        let mut sung = self.rec_files.iter().filter(hears).peekable();
        if !self.recording || sung.peek().is_none() {
            return;
        }
        let long = self.rec_files.iter().filter(hears).any(|f| f.wave.len() >= WAVES * 3);
        let silent = sung.all(|f| f.wave.iter().all(|v| *v < 2e-4));
        let said = self.status.starts_with(NO_SOUND_IN);
        if long && silent && !said {
            self.status = format!("{NO_SOUND_IN}. {}", mic_help());
        } else if !silent && said {
            self.status = self.recording_line();
        }
    }

    /// To sing to something that's been brought in, there's to be a track beside it: on its own, the
    /// one would lie on top of the other. (Not if its Rec was pressed: then that's what's wanted.)
    fn beside_the_backing(&mut self) {
        let backing = |c: &Clip| {
            let brought = |id: u64| self.set.sounds.iter().any(|s| s.id == id && !s.recorded_here());
            !c.mute && c.start + c.length > self.playhead + 0.25 && c.audio.as_ref().is_some_and(|a| brought(a.sound))
        };
        let on = self.track.and_then(|t| self.set.track(t));
        if on.is_some_and(|t| t.kind == Kind::Audio && t.from.of_card() && t.clips.iter().any(backing)) {
            let _ = self.act_first(Message::AddTrack(Kind::Audio, Instrument::kit()));
        }
    }

    /// Something that has to wait till the recording's done.
    fn not_yet(&mut self, what: &str) -> Task<Message> {
        self.tempo = format!("{:.1}", self.set.tempo);
        self.status = format!("Still recording. Press the red button first, then {what}");
        Task::none()
    }

    fn act(&mut self, message: Message) -> Task<Message> {
        if self.mind_the_take(&message) {
            return Task::none();
        }
        if self.recording {
            match message {
                // a take that went wrong: it's the take that's to go, not what was done before it
                Message::Undo if self.unlay() => return Task::none(),
                Message::Undo => {
                    let before = self.set.clone();
                    let _ = self.act(Message::Stop);
                    if self.set != before {
                        let _ = self.act(Message::Undo);
                        self.status = format!(
                            "Stopped, and that take's gone. Redo ({}) brings it back",
                            tips::keys("Shift+Cmd+Z")
                        );
                    }
                    return Task::none();
                }
                // the song's about to go, or the track: what's been played so far is kept first
                Message::New
                | Message::Opened(Some(_))
                | Message::Template(_)
                | Message::ImportedProject(Some(Ok(_)))
                | Message::ExportOpen
                | Message::Bounce
                | Message::ExportStems
                | Message::RemoveTrack(_) => drop(self.act(Message::Stop)),
                Message::Redo => return Task::none(),
                // (what's recorded is one stretch from where it began: jumping about in the middle of it
                // would put the rest in the wrong place)
                Message::Seek(_) | Message::ToStart | Message::Launch(_) => return self.not_yet("go where you like"),
                // (nor can what it's played to change under it, or whether it's kept)
                Message::ToggleLoop
                | Message::SetLoop(..)
                | Message::LoopClip
                | Message::LoopBeats(..)
                | Message::PunchSet(_)
                | Message::TogglePunch => return self.not_yet("change the loop"),
                Message::Nudge(_)
                | Message::Tap
                | Message::TempoSubmit
                | Message::AddTempo
                | Message::TempoAt(..)
                | Message::TempoSmooth(_)
                | Message::RemoveTempo(_) => return self.not_yet("change the speed"),
                Message::BeatsPerBar(_) | Message::AddMeter | Message::MeterAt(..) | Message::RemoveMeter(_) => {
                    return self.not_yet("change the beats in a bar");
                }
                Message::Arm(_) => return self.not_yet("choose what records"),
                Message::DeleteSelected | Message::Cut
                    if !self.on_notes() && self.clip_loops().is_some_and(|l| self.selected.contains(&l.0)) =>
                {
                    return self.not_yet("take the clip away");
                }
                _ => {}
            }
        }
        // another song in this one's place: it's asked about first, as when Prismo's closed
        let another = match &message {
            Message::New | Message::Template(_) | Message::RestoreAutosave | Message::ImportedProject(Some(Ok(_))) => {
                true
            }
            Message::OpenPath(p) => !(has_ext(p, "wish") || for_a_song(p)) || self.home,
            _ => false,
        };
        if another && self.dirty && !self.let_go {
            self.leaving = Some(Box::new(message));
            self.closing = Some(false);
            return Task::none();
        }
        if self.grid_instead(&message) {
            return Task::none();
        }
        // what's about the song's own loop, or all of the song, isn't about a clip that's going round
        if let Some((_, alone)) = self.clip_loops() {
            match &message {
                Message::ToggleLoop => return self.loop_clip(),
                Message::HearAll if alone => {
                    self.loop_alone();
                    return Task::none();
                }
                Message::Solo(_) if alone => self.loop_alone(),
                Message::SetLoop(..)
                | Message::MakeSong
                | Message::GridFromSong
                | Message::ExportOpen
                | Message::Bounce
                | Message::ExportStems => self.end_loop(),
                _ => {}
            }
        }
        // (asked for just now, that is, and not in the course of something else)
        let message = match message {
            Message::Seek(b) if self.within == 1 => Message::Seek(self.looped_from(b)),
            m => m,
        };
        if self.out_of_sight(&message) {
            self.status = match self.view {
                View::Mixer => "The clip you chose is in Arrange. To take an effect off, press the x beside it",
                _ => "The clip you chose is in Arrange. Go there to change it",
            }
            .into();
            return Task::none();
        }
        match &message {
            Message::SelectNotes(_)
            | Message::ToggleNote(_)
            | Message::AddNote { .. }
            | Message::MoveNotes { .. }
            | Message::DeleteNote(_)
            | Message::SelectAllNotes => self.on_notes = true,
            Message::OpenMenu(_)
            | Message::SelectClip(_)
            | Message::ToggleClip(_)
            | Message::SelectTrack(_)
            | Message::HoldClips(_)
            | Message::OpenClip(_) => self.on_notes = false,
            _ => {}
        }
        let picks = matches!(
            message,
            Message::SelectClip(_) | Message::ToggleClip(_) | Message::SelectClips(_) | Message::OpenMenu(_)
        );
        let toggled = matches!(message, Message::ToggleClip(_));
        let had = if picks { self.selected.clone() } else { vec![] };
        // a note held on one track isn't left sounding when another's chosen
        let was = self.track;
        let task = self.act_first(message);
        if picks && self.set.tracks.iter().any(|t| t.together) {
            // those edited as one are picked as one, and let go of as one
            let gone: Vec<u64> = had.iter().copied().filter(|c| !self.selected.contains(c)).collect();
            let gone: Vec<u64> = gone.iter().flat_map(|c| edit::alongside(&self.set, *c)).collect();
            if toggled {
                self.selected.retain(|c| !gone.contains(c));
            }
            for c in self.selected.clone() {
                for other in edit::alongside(&self.set, c) {
                    if !self.selected.contains(&other) {
                        self.selected.push(other);
                    }
                }
            }
        }
        if self.track != was && !self.held.is_empty() {
            self.let_go();
        }
        // (a slider's still being dragged: once it's let go)
        if self.stale && self.gesture.is_none() {
            self.stale = false;
            return Task::batch([task, self.make_variants()]);
        }
        task
    }

    fn act_first(&mut self, message: Message) -> Task<Message> {
        // going elsewhere ends the typing of a name
        if self.renaming.is_some() && matches!(message, Message::SelectTrack(_) | Message::OpenClip(_)) {
            self.renaming = None;
            let _ = self.act(Message::Released);
        }
        if !matches!(message, Message::Tick | Message::Released | Message::Noop | Message::BackUp | Message::ButtonUp) {
            self.doing = step_name(&message);
        }
        // a slider or knob let go of ends its gesture whatever comes next
        match message {
            Message::Noop => {}
            Message::OpenMenu(mut m) => {
                // out of the lanes' coordinates, into the window's
                if !matches!(m.of, guide::MenuOf::Time(_)) {
                    m.at.y -= self.lanes_y;
                }
                match m.of {
                    guide::MenuOf::ClipInto(..) => {}
                    guide::MenuOf::Clip(c, _) => {
                        if !self.selected.contains(&c) {
                            self.selected = vec![c];
                        }
                        self.track = self.set.clip(c).map(|(t, _)| t.id).or(self.track);
                    }
                    guide::MenuOf::Square(t, r) => {
                        m.at = pointer();
                        self.grid_choose(t, r);
                    }
                    guide::MenuOf::Scene(_) => m.at = pointer(),
                    guide::MenuOf::Time(_)
                    | guide::MenuOf::Notes(_)
                    | guide::MenuOf::Hit(..)
                    | guide::MenuOf::Drum(..) => {}
                    guide::MenuOf::Track(t) if self.view == View::Clips => {
                        m.at = pointer();
                        self.track = Some(t);
                    }
                    guide::MenuOf::Track(t) | guide::MenuOf::Lane(t, _) | guide::MenuOf::Knob(t, ..) => {
                        self.track = Some(t)
                    }
                }
                // the clip's commands are for clips, not for notes picked in the editor
                self.notes.clear();
                self.menu = Some(m);
            }
            Message::MenuPage(of) => {
                if let Some(m) = &mut self.menu {
                    m.of = of;
                }
            }
            Message::HitMenu(at) => {
                self.notes.clear();
                let of = at.map_or(guide::MenuOf::Notes(None), |(key, start)| guide::MenuOf::Hit(key, start));
                self.menu = Some(guide::Menu { at: pointer(), of });
            }
            Message::HitPlays(key, start, of4) => {
                let Some(c) = self.open else { return Task::none() };
                self.edit(|s| {
                    let notes = s.clip_mut(c).map(|c| c.notes.iter_mut()).into_iter().flatten();
                    for n in notes.filter(|n| n.key == key && (n.start - start).abs() < 1e-6) {
                        n.chance = of4 as f32 / 4.0;
                    }
                });
                self.status = match of4 {
                    4 => "That one plays every time".into(),
                    2 => "That one plays about half the time, by chance".into(),
                    1 => "That one plays about 1 time in 4, by chance".into(),
                    n => format!("That one plays about {n} times in 4, by chance"),
                };
            }
            Message::NoteMenu(at) => {
                match at {
                    Some(i) if !self.notes.contains(&i) => self.notes = vec![i],
                    None => self.notes.clear(),
                    _ => {}
                }
                self.on_notes = true;
                self.menu = Some(guide::Menu { at: pointer(), of: guide::MenuOf::Notes(None) });
            }
            Message::NotesMenu => {
                self.menu = Some(guide::Menu { at: pointer(), of: guide::MenuOf::Notes(None) });
            }
            Message::Feel(name) => {
                let Some(id) = self.open else { return Task::none() };
                self.status = match &name {
                    Some(n) => format!("It plays with this feel: {n}. The notes stay where they're written"),
                    None => "It plays with the song's own swing".into(),
                };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        c.groove = name;
                    }
                });
            }
            Message::TakeFeel(clip) => {
                let Some((_, c)) = clip.or(self.open).and_then(|c| self.set.clip(c)) else { return Task::none() };
                let mut name = format!("{} feel", c.name);
                for n in 2.. {
                    if crate::groove::find(&self.set, &name).is_none() {
                        break;
                    }
                    name = format!("{} feel {n}", c.name);
                }
                let sound = c.audio.as_ref().and_then(|p| Some((p, self.pool.sounds.get(&p.sound)?)));
                let made = match sound {
                    Some((p, a)) => {
                        // where its hits are, and how loud each is
                        let hits: Vec<(f64, f32)> = crate::stretch::starts(&a.data, self.rate)
                            .into_iter()
                            .map(|t| (crate::stretch::content_of(&self.set, c, p, t), t))
                            .filter(|(b, _)| *b > -0.05 && *b < c.extent())
                            .map(|(b, t)| {
                                let at = (t * self.rate) as usize;
                                let end = (at + (0.05 * self.rate) as usize).min(a.frames);
                                (b, a.data[at * 2..end * 2].iter().fold(0f32, |m, v| m.max(v.abs())))
                            })
                            .collect();
                        crate::groove::Groove::of(&name, &hits, c.extent())
                    }
                    None => crate::groove::Groove::of_notes(&name, &c.notes, c.extent()),
                };
                match made {
                    Some(g) => {
                        self.edit(|s| s.grooves.push(g));
                        self.status = format!("Kept as \u{201c}{name}\u{201d}. It's under Change the notes, Feel");
                    }
                    None => self.status = "There's too little in it to tell its feel".into(),
                }
            }
            Message::Keyboard(id, name) => {
                self.status = match &name {
                    Some(n) => format!("{n} plays this track now, and only this one"),
                    None => "It's played by any keyboard, when it's the chosen track".into(),
                };
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.keyboard = name;
                    }
                });
            }
            Message::Tuning(name) if name == SCALA => {
                return Task::perform(
                    async {
                        let f = rfd::AsyncFileDialog::new().add_filter("Scala tuning", &["scl"]).pick_file().await?;
                        let name = f.path().file_stem().map_or("Tuning".into(), |n| n.to_string_lossy().into_owned());
                        // (old ones aren't always written in Unicode)
                        let text = String::from_utf8_lossy(&f.read().await).into_owned();
                        Some(crate::tuning::Tuning::from_scala(&name, &text))
                    },
                    |t| t.map_or(Message::Noop, Message::TuningRead),
                );
            }
            Message::Tuning(name) => {
                let root = self.set.tuning.as_ref().map(|t| t.root).or(self.key_now().map(|s| s.0)).unwrap_or(0);
                let kept = self.set.tuning.clone().filter(|t| t.name == name);
                let new = kept.or(crate::tuning::Tuning::built_in(&name)).map(|t| crate::tuning::Tuning { root, ..t });
                self.edit(|s| s.tuning = new);
            }
            Message::TuningRead(Ok(t)) => {
                self.status = format!("Tuned to {}: {} steps", t.name, t.cents.len());
                self.edit(|s| s.tuning = Some(t));
            }
            Message::TuningRead(Err(e)) => self.status = format!("Couldn't read that tuning: {e}"),
            Message::TuningRoot(k) => self.edit(|s| {
                if let Some(t) = &mut s.tuning {
                    t.root = k;
                }
            }),
            Message::Strum => self.notes_made(|n, _| edit::strum(n, 0.05)),
            Message::Arpeggio => self.notes_made(edit::arpeggio),
            Message::Chop(step) => self.notes_made(|n, _| edit::chop(n, step)),
            Message::Ornament => {
                let scale = self.key_now().map(|(r, i)| (r, &roll::SCALES[i].1));
                self.notes_made(|n, _| edit::ornament(n, scale));
            }
            Message::Idea(what) => {
                let Some((_, c)) = self.open_clip() else { return Task::none() };
                let (id, long) = (c.id, c.extent());
                // the song's key if it has one, and A minor if it hasn't
                let (root, kind) = self.scale.or(self.song_key()).unwrap_or((9, 1));
                self.ideas += 1;
                let notes = edit::idea(what, long, root, &roll::SCALES[kind].1, self.ideas);
                if what != edit::Idea::Beat && self.song_key().is_none() {
                    self.scale = Some((root, kind));
                }
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        c.notes = notes;
                    }
                });
                self.notes.clear();
                // where they can be seen
                let keys = self.notes_shown();
                if !keys.is_empty() {
                    self.top = roll::best_top(&keys, self.roll_rows());
                }
                self.status = "Not this one? Ask again, or Undo to have back what was there".into();
            }
            Message::KnobStill => {
                self.status = "To turn a knob, hold it and drag up or down. Double-click puts it back".into();
            }
            Message::KnobMenu(track, target, name, def) => {
                self.menu = Some(guide::Menu { at: pointer(), of: guide::MenuOf::Knob(track, target, name, def) });
            }
            Message::TrackMenu(id) => {
                self.track = Some(id);
                if self.view != View::Arrange {
                    self.menu = Some(guide::Menu { at: pointer(), of: guide::MenuOf::Track(id) });
                    return Task::none();
                }
                let top = 46.0 + timeline::RULER + if self.steps.is_some() { guide::STRIP_H } else { 0.0 };
                let y = self.rows().iter().find(|r| r.track == id && r.lane.is_none()).map(|r| r.y).unwrap_or(0.0);
                self.menu = Some(guide::Menu {
                    at: iced::Point::new(arrange::HEADER - 8.0, top + y - self.lanes_y + 34.0),
                    of: guide::MenuOf::Track(id),
                });
            }
            Message::MenuDo(what) => {
                let was = self.menu.take();
                // (one chord after another's tried, so they stay to pick from)
                let stays = matches!(what[..], [Message::SwapChord(..)] | [Message::DrumFrom(..)]);
                let tasks = what.into_iter().map(|m| self.update(m)).collect::<Vec<_>>();
                if stays {
                    self.menu = was;
                }
                return Task::batch(tasks);
            }
            Message::CloseMenu => self.menu = None,
            Message::Dismiss => {
                if self.renaming.is_some() {
                    return self.update(Message::Rename(None));
                }
                if self.keeping.take().is_some()
                    || self.keeping_fx.take().is_some()
                    || self.menu.take().is_some()
                    || self.palette.take().is_some()
                    || self.export.take().is_some()
                    || self.closing.take().is_some()
                {
                    self.leaving = None;
                } else if self.help.take().is_some() {
                } else if self.home {
                    self.home = false;
                } else if self.heard_so_far().is_some() {
                    return self.update(Message::Hear(None));
                } else if !self.notes.is_empty() {
                    self.notes.clear();
                } else {
                    self.selected.clear();
                }
            }
            Message::OpenTrack(id) => {
                self.carry = None;
                self.track = Some(id);
                self.tab = Tab::Devices;
                self.panel = true;
                if std::mem::take(&mut self.name_twice) {
                    return self.update(Message::Rename(Some(id)));
                }
            }
            Message::Rename(id) => {
                self.renaming = None;
                let _ = self.act(Message::Released);
                if let Some(id) = id {
                    // (where there's a place to write it)
                    let mut there = Task::none();
                    if !matches!(self.view, View::Arrange | View::Mixer) {
                        self.track = Some(id);
                        there = self.update(Message::SetView(View::Arrange));
                    }
                    self.track = Some(id);
                    self.renaming = Some(id);
                    return Task::batch([
                        there,
                        iced::widget::operation::focus("rename"),
                        iced::widget::operation::select_all("rename"),
                    ]);
                }
            }
            Message::ExportFor(i) => {
                if let Some(o) = crate::export::FOR.get(i).map(|f| f.options()) {
                    self.export = Some(crate::export::Options { range: self.export.unwrap_or_default().range, ..o });
                }
            }
            Message::ExportMore => self.export_more = !self.export_more,
            Message::LanesScrolled(y) => self.lanes_y = y,
            Message::Resizing(id) => return iced::window::size(id).map(Message::Resized),
            Message::Resized(s) => {
                self.window = (s.width, s.height);
                self.fit_size();
            }
            Message::Size(x) => {
                self.big = x;
                self.fit_size();
                let _ = std::fs::create_dir_all(data_dir());
                let _ = std::fs::write(data_dir().join("size"), x.to_string());
                if self.scale_window(self.main) + 0.01 < x {
                    self.status = "That's as big as fits. Make the window bigger for more".into();
                }
            }
            Message::FirstSteps(on) => {
                self.steps = on.then(|| guide::Steps::new(&self.set));
                if on {
                    self.help = None;
                    self.home = false;
                    let _ = self.update(Message::SetView(View::Arrange));
                }
            }
            Message::ShowMe => return self.show_me(),
            Message::NextStep(n) => return self.next_step(n),
            Message::DuplicateTrack(id) => {
                let mut made = None;
                self.edit(|s| made = edit::duplicate_track(s, id));
                self.track = made.or(self.track);
                let called =
                    |t: Option<u64>| t.and_then(|t| self.set.track(t)).map(|t| t.name.clone()).unwrap_or_default();
                if made.is_some() {
                    self.status = format!(
                        "{} is a copy of {}. Undo ({}) takes it away",
                        called(made),
                        called(Some(id)),
                        tips::keys("Cmd+Z")
                    );
                }
            }
            Message::FileDropped(p) => {
                if p.is_dir() {
                    return self.update(Message::FolderAdded(Some(p)));
                }
                let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                self.home = false;
                match ext.as_str() {
                    "wav" | "aif" | "aiff" | "flac" | "mp3" | "ogg" | "m4a" if self.on_keys_page() => {
                        return self.update(Message::ZonesFromFiles(vec![p], false));
                    }
                    "wav" | "aif" | "aiff" | "flac" | "mp3" | "ogg" | "m4a" => {
                        // (several let go of together come one after another: they're to be taken together)
                        self.dropped.push(p);
                        if self.dropped.len() > 1 {
                            return Task::none();
                        }
                        let soon = async { tokio::time::sleep(Duration::from_millis(80)).await };
                        return Task::perform(soon, |_| Message::DroppedAll);
                    }
                    "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi" => return self.update(Message::FilmFile(p)),
                    "mid" | "midi" => return self.update(Message::MidiFile(std::fs::read(&p).ok())),
                    "prismo" | "json" | "als" | "dawproject" | "wish" => return self.update(Message::OpenPath(p)),
                    _ => self.status =
                        "Prismo can take sound files, folders of them, films, MIDI files, Live sets, DAWprojects and its own"
                            .into(),
                }
            }
            Message::TogglePlay => {
                if self.recording {
                    return self.update(Message::Stop);
                }
                if !self.playing && self.output.is_none() {
                    // silence would look like a fault of the song's
                    self.tab = Tab::Setup;
                    self.panel = true;
                    self.status = "No sound. Choose where to play above".into();
                    return Task::none();
                }
                if let Some(row) = self.row_to_play() {
                    self.grid_scene(row);
                    let name = self.set.scenes.get(row).map(|s| s.name.clone()).unwrap_or_default();
                    self.status = if self.view == View::Clips {
                        format!("Playing {name}. The arrows start another row, or a clip by itself")
                    } else {
                        format!("Playing {name}, from Clips: there's nothing on the timeline yet")
                    };
                    return Task::none();
                }
                if !self.playing
                    && let Some(from) = self.nothing_after()
                {
                    let _ = self.update(Message::Seek(from));
                    self.status = "From the start: there was nothing left to play".into();
                }
                if !self.playing && self.nothing_at_all() {
                    self.status = if self.set.tracks.is_empty() {
                        "There's nothing to play yet. Add a track to begin".into()
                    } else if self.panel && self.tab == Tab::Script {
                        "There's nothing to play yet. Press Run first, and the code plays".into()
                    } else if self.set.tracks.iter().any(|t| !t.clips.is_empty() || !t.slots.is_empty()) {
                        "There's nothing to play yet: the clips are empty. Open one and click to add notes".into()
                    } else {
                        "There's nothing to play yet. Add a clip to a track, or press Start with… on one".into()
                    };
                }
                if !self.playing
                    && let Some(why) = self.nothing_here()
                {
                    self.status = why.into();
                }
                self.playing = !self.playing;
                if !self.playing {
                    // (what it said was playing isn't)
                    self.status = "Paused".into();
                }
                self.asked = self.playing.then(std::time::Instant::now);
                // (what was played before this isn't playing along with it)
                self.touched = None;
                self.send(if self.playing { Command::Play } else { Command::Stop });
            }
            Message::Stop => {
                self.call_off();
                self.latched.clear();
                let mut took = None;
                if self.recording {
                    let began = self.rec_from;
                    self.finish_recording();
                    // back to where it starts, or if it was played over something, where that was
                    // begun (a layer's heard as it goes round)
                    let new = self.played.iter().flat_map(|p| &p.0).filter_map(|c| self.set.clip(*c));
                    took = match (self.fresh_laid, self.fresh.is_empty()) {
                        (true, _) => None,
                        (_, true) => new.map(|(_, c)| c.start).reduce(f64::min),
                        _ => began,
                    };
                }
                if !self.playing {
                    self.playhead = if self.set.looping { self.set.loop_start } else { 0.0 };
                    self.follow_playhead();
                    self.send(Command::Seek(self.playhead));
                }
                self.playing = false;
                self.asked = None;
                self.recording = false;
                self.clicking = false;
                self.send(Command::Stop);
                if self.view != View::Clips
                    && let Some(b) = took
                {
                    // (Play is for hearing what's just been recorded)
                    self.playhead = b;
                    self.follow_playhead();
                    self.send(Command::Seek(b));
                }
                if let Some(b) = self.launcher.began.take() {
                    let _ = self.update(Message::Seek(b));
                    self.scroll = (b - 4.0).max(0.0);
                }
            }
            Message::LoopClip => return self.loop_clip(),
            Message::LoopAlone => self.loop_alone(),
            Message::LoopBeats(a, b) => self.loop_part(a, b),
            Message::ToStart if self.looping.is_some() => {
                self.playhead = self.set.loop_start;
                self.send(Command::Seek(self.playhead));
            }
            Message::ToStart => {
                self.playhead = 0.0;
                self.scroll = 0.0;
                self.send(Command::Seek(0.0));
            }
            Message::Record => {
                if self.recording {
                    return self.update(Message::Stop);
                }
                if self.record_soon {
                    // pressed again while it waits: never mind, then
                    self.call_off();
                    return Task::none();
                }
                if self.output.is_none() {
                    self.tab = Tab::Setup;
                    self.panel = true;
                    self.status = "No sound. Choose where to play above".into();
                    return Task::none();
                }
                self.status.clear();
                self.relight();
                if !self.somewhere_to_record() || self.record_in_square() {
                    return Task::none();
                }
                self.letters_to_play();
                self.arm_for_piano();
                self.launcher.turned.clear();
                if self.view == View::Clips && self.set.looping && !self.set.punch {
                    // what's played goes on for as long as it does
                    self.quietly(|s| s.looping = false);
                }
                // (in the grid, what's launched is worth recording by itself)
                if !self.set.tracks.iter().any(|t| t.arm) && self.view != View::Clips {
                    self.beside_the_backing();
                    // arm the selected track, as most DAWs do
                    if let Some(id) = self.track
                        && self.set.track(id).is_some_and(|t| matches!(t.kind, Kind::Instrument | Kind::Audio))
                    {
                        self.quietly(|s| s.track_mut(id).unwrap().arm = true);
                        self.lit = Some(id);
                    } else {
                        self.status = "Click the track you want to record on, then press Record".into();
                        return Task::none();
                    }
                }
                if self.set.tracks.iter().any(|t| t.arm && t.kind == Kind::Audio && t.from.of_card())
                    && let Some(o) = &mut self.output
                {
                    // a take of silence helps nobody
                    o.listen();
                    match o.input() {
                        audio::InputState::Open(_) => {}
                        audio::InputState::Failed(e) => {
                            self.status = format!("Can't record audio: {e}");
                            return Task::none();
                        }
                        _ => {
                            self.record_soon = true;
                            self.status = OPENING.into();
                            return Task::none();
                        }
                    }
                }
                // the loop a new project comes with would cut a first take short
                let new = Set::default();
                if !self.set.punch
                    && self.set.looping
                    && (self.set.loop_start, self.set.loop_end) == (new.loop_start, new.loop_end)
                    && self.set.all_tracks().all(|t| t.clips.is_empty())
                {
                    self.quietly(|s| s.looping = false);
                }
                let from = if self.set.punch { self.set.loop_start.min(self.playhead) } else { self.playhead };
                // with nothing to keep time to, there's a bar's count, and a click
                let click = self.needs_click(from);
                let bars = if click { self.set.count_in.max(1) } else { self.set.count_in };
                let count = bars as f64 * time::bar_of(&self.set, from.max(0.0)).2;
                // (to sing, there's some of the song to come in on, if there's any)
                let lead = if count == 0.0 { self.run_up(from) } else { 0.0 };
                self.rec_notes.clear();
                self.rec_files.clear();
                self.rec_frames = 0;
                self.rec_rounds = 0;
                self.layers = Default::default();
                let tracks = audio::Recorded::of(&self.set);
                if !tracks.ids().is_empty() {
                    let dir = self.recordings_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    let stamp = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    let spec = hound::WavSpec {
                        channels: 2,
                        sample_rate: self.rate as u32,
                        bits_per_sample: 32,
                        sample_format: hound::SampleFormat::Float,
                    };
                    for (i, id) in tracks.ids().iter().enumerate() {
                        let name = self.set.track(*id).map(|t| t.name.clone()).unwrap_or_default();
                        let more = if i == 0 { String::new() } else { format!("-{}", i + 1) };
                        let file =
                            dir.join(format!("{}-{}-{stamp}{more}.wav", sanitize(&self.set.name), sanitize(&name)));
                        match hound::WavWriter::create(&file, spec) {
                            Ok(w) => self.rec_files.push(TakeFile {
                                track: *id,
                                file,
                                w: Some(w),
                                wave: vec![],
                                coming: (0.0, 0),
                            }),
                            Err(e) => {
                                self.rec_files.clear();
                                self.status = format!("Can't record to disk: {e}");
                                return Task::none();
                            }
                        }
                    }
                }
                self.rec_from = Some(from);
                self.recording = true;
                self.playing = true;
                self.send(Command::Record { from, count_in: count + lead, clicks: lead == 0.0, tracks });
                self.clicking = click;
                if click {
                    self.send(Command::Click(true));
                }
                self.status = match click {
                    true => format!("{} {THEN_PLAY}", count.round()),
                    false if lead > 0.0 => RUN_UP.into(),
                    false => self.recording_line(),
                };
            }
            Message::ToggleLoop => {
                self.edit(|s| s.looping = !s.looping);
                self.status = if self.set.looping {
                    "Repeating the part under the bar on the ruler. Drag on the ruler to choose another".into()
                } else {
                    "Not repeating: it plays on to the end".into()
                };
            }
            Message::ToggleMetronome if self.clicking => {
                // (and it isn't to come back by itself)
                (self.clicking, self.no_click) = (false, true);
                self.send(Command::Click(false));
                self.status = "The click is off".into();
            }
            Message::ToggleMetronome => {
                self.edit(|s| s.metronome = !s.metronome);
                self.status = format!("The click is {}", if self.set.metronome { "on" } else { "off" });
            }
            Message::TogglePunch => return self.update(Message::PunchSet(!self.set.punch)),
            Message::PunchSet(on) => self.edit(|s| s.punch = on),
            Message::CountIn(n) => self.edit(|s| s.count_in = n),
            Message::TempoInput(t) => self.tempo = t,
            Message::Draft(k, t) => self.draft = Some((k, t)),
            Message::Drafted(m) => {
                self.draft = None;
                return self.update(*m);
            }
            Message::DraftDrop => {
                self.draft = None;
                self.tempo = format!("{:.1}", self.set.tempo);
            }
            Message::TempoSubmit => {
                match a_tempo(&self.tempo) {
                    // (looked at and left, a tempo keeps what's too fine to show)
                    _ if self.tempo == format!("{:.1}", self.set.tempo) => {}
                    Some(t) if t != self.set.tempo => self.edit(|s| s.tempo = t),
                    Some(_) => {}
                    None => self.status = NO_TEMPO.into(),
                }
                self.tempo = format!("{:.1}", self.set.tempo);
            }
            Message::Nudge(d) => {
                let was = self.set.tempo;
                let t = (was + d).clamp(20.0, 400.0);
                let soon = |(at, left): (std::time::Instant, f64)| at.elapsed().as_secs_f64() < 1.5 && left == was;
                let same = self.history.names().next().is_some_and(|n| *n == self.doing);
                if same && self.nudged.is_some_and(soon) {
                    self.quietly(|s| s.tempo = t);
                    self.dirty = true;
                    self.edits += 1;
                } else {
                    self.edit(|s| s.tempo = t);
                }
                self.nudged = Some((std::time::Instant::now(), t));
                self.tempo = format!("{:.1}", self.set.tempo);
                self.status = format!("{} beats a minute. You can type the number, too", self.set.tempo);
            }
            Message::Tick => {
                if let Some(from) = self.over() {
                    let _ = self.act(Message::Stop);
                    let _ = self.act(Message::Seek(from));
                    self.status = "That's the end of the song".into();
                }
                // done tapping: the tempo's one step to undo
                if self.taps.last().is_some_and(|t| t.elapsed().as_secs_f64() > 2.0) {
                    self.taps.clear();
                    let _ = self.act(Message::Released);
                }
                let now = std::time::Instant::now();
                for (track, key, _) in self.taste.extract_if(.., |t| now >= t.2).collect::<Vec<_>>() {
                    self.send(Command::NoteOff { track, key });
                }
                if self.record_soon
                    && let Some(o) = &self.output
                    && matches!(o.input(), audio::InputState::Open(_) | audio::InputState::Failed(_))
                {
                    let square = self.launcher.soon.take();
                    self.call_off();
                    // (unless what it was for has been let go of)
                    if let Some((t, row, ready)) = square {
                        self.take_into(t, row, ready);
                    } else if self.set.tracks.iter().any(|t| t.arm && t.kind == Kind::Audio) {
                        let _ = self.update(Message::Record);
                    }
                }
                if self.view == View::Studio {
                    self.studio_tick();
                }
                return self.tick();
            }
            Message::Seek(b) => {
                self.playhead = b;
                self.follow_playhead();
                if self.step.is_some() {
                    if let Some((_, c)) = self.open_clip() {
                        self.step = Some(c.content_at((b - c.start).clamp(0.0, c.length)));
                    }
                }
                self.send(Command::Seek(b));
            }
            Message::SetLoop(a, b) => self.edit(|s| {
                s.loop_start = a;
                s.loop_end = b;
                s.looping = true;
            }),
            Message::Snap(g) => self.edit(|s| s.snap = g),
            Message::Swing(v) => self.gesture(|s| s.swing = v),
            Message::AddMarker(b) => {
                // (one that's here already is there to be renamed, not to have another put on top of it)
                if let Some(i) = self.set.markers.iter().position(|m| (m.beat - b).abs() < 1e-3) {
                    return self.name_part(i);
                }
                let taken = |n: &str| self.set.markers.iter().any(|m| m.name == n);
                let name = (1..).map(|n| format!("Part {n}")).find(|n| !taken(n)).unwrap_or_default();
                let called = name.clone();
                self.edit(|s| {
                    s.markers.push(Marker { beat: b, name });
                    s.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                });
                if self.playing {
                    // (keys are for playing with then, not for typing names)
                    self.status = format!("{called} starts here. Name it in Song, below");
                } else if let Some(i) = self.set.markers.iter().position(|m| m.name == called) {
                    return self.name_part(i);
                }
            }
            Message::AddMod(track, env) => {
                return self.update(Message::AddModOf(track, if env { "Envelope" } else { "LFO" }.into()));
            }
            Message::AddModOf(track, kind) => {
                let mut made = 0;
                self.edit(|s| {
                    let id = s.new_id();
                    if let Some(t) = s.track_mut(track) {
                        let mut m = match kind.as_str() {
                            "Envelope" => Modulator::envelope(id),
                            "Follower" => Modulator::follower(id),
                            "Steps" => Modulator::steps(id),
                            "Knob" => Modulator::knob(id),
                            "Wish" => {
                                let mut m = Modulator::wish(id);
                                if let Source::Wish { text, table, .. } = &mut m.source {
                                    *table = wish::Runtime::new().table(text, 256).unwrap_or_default();
                                }
                                m
                            }
                            _ => Modulator::lfo(id),
                        };
                        let n = t
                            .mods
                            .iter()
                            .filter(|x| std::mem::discriminant(&x.source) == std::mem::discriminant(&m.source))
                            .count();
                        m.name = format!("{} {}", m.name, n + 1);
                        if t.mods.len() < crate::audio::MAX_MODS {
                            t.mods.push(m);
                            made = id;
                        }
                    }
                });
                if made != 0 {
                    self.mod_sel = Some(made);
                    return self.show_motion();
                }
            }
            Message::ModSelect(m) => self.mod_sel = Some(m),
            Message::Sandbox(on) => {
                crate::sandbox::set_enabled(on);
                let _ = std::fs::create_dir_all(data_dir());
                let _ = std::fs::write(data_dir().join("sandbox"), if on { "on" } else { "off" });
                // the plugins load again, the new way, with their states
                self.capture_states();
                self.plugins.clear();
                self.sent.retain(|_, i| !matches!(i, Instrument::Plugin { .. }));
                let plugin_devices: Vec<u64> = self
                    .set
                    .all_tracks()
                    .flat_map(|t| t.devices.iter())
                    .filter(|d| d.kind.starts_with("clap:"))
                    .map(|d| d.id)
                    .collect();
                self.sent_devices.retain(|d| !plugin_devices.contains(d));
                self.sync();
                self.status = if on {
                    "Plugins run in a process of their own: one that crashes starts again".into()
                } else {
                    "Plugins run inside Prismo".into()
                };
            }
            Message::ClipWish => {
                self.clip_wish = !self.clip_wish;
                let drums = self.open_clip().is_some_and(|(t, _)| matches!(t.instrument, Instrument::Kit { .. }));
                let code = self.open_clip().and_then(|(_, c)| c.script.clone()).unwrap_or_else(|| {
                    if drums {
                        "-- `here` is this clip's track; t its cursor\nt:euclid(here, \"c1\", 5, 16)\nt:steps(here, \"~ d1 ~ d1\")\nt:steps(here, \"f#1 f#1 f#1 f#1 f#1 f#1 f#1 f#1\", {vel = 0.4})".into()
                    } else {
                        "-- `here` is this clip's track; t its cursor\nt:steps(here, \"c3 ~ e3 g3 ~ c4 ~ g3\")\nif t:chance(0.5) then t:at(3):play(here, \"b3\", {len = 0.5}) end".into()
                    }
                });
                self.clip_code = iced::widget::text_editor::Content::with_text(&code);
            }
            Message::ClipCode(a) => self.clip_code.perform(a),
            Message::ClipRun(again) => {
                let Some((t, c)) = self.open_clip().map(|(t, c)| (t.id, c.clone())) else { return Task::none() };
                self.clip_round = if again { self.clip_round + 1 } else { 0 };
                let code = self.clip_code.text();
                match crate::script::clip_notes(&self.set, t, &code, c.extent(), self.clip_round) {
                    Ok(notes) => {
                        let n = notes.len();
                        self.edit(|s| {
                            if let Some(cl) = s.clip_mut(c.id) {
                                cl.notes = notes;
                                cl.script = Some(code);
                            }
                        });
                        self.notes.clear();
                        self.status = format!("Wish wrote {n} notes");
                    }
                    Err(e) => self.status = format!("Wish: {e}"),
                }
            }
            Message::Help(p) => {
                self.help = p;
                if let Some(v) = p.and_then(|i| help::TOUR.get(i)).and_then(|t| t.2) {
                    let _ = self.update(Message::SetView(v));
                }
                let _ = std::fs::create_dir_all(data_dir());
                let _ = std::fs::write(data_dir().join("toured"), "");
            }
            Message::Lesson(i) => {
                if let Some((_, _, code)) = help::LESSONS.get(i) {
                    let src = format!("{}\n{}", self.set.script.trim_end(), code);
                    self.help = None;
                    let _ = self.update(Message::UseScript(src));
                    self.panel = true;
                    return self.update(Message::ScriptRun);
                }
            }
            Message::LaneShape(track, target, i) => {
                let Some(&(_, wave, beats)) = arrange::SHAPES.get(i) else { return Task::none() };
                let Some((_, range, base)) = self.set.track(track).and_then(|t| plan::range_of(t, &target)) else {
                    return Task::none();
                };
                let (a, b) = if self.set.loop_end > self.set.loop_start {
                    (self.set.loop_start, self.set.loop_end)
                } else {
                    (0.0, self.set.length().max(4.0))
                };
                let cycle = if beats > 0.0 { beats } else { b - a };
                let per = match wave {
                    crate::model::Wave::Square => 2,
                    crate::model::Wave::Random => 1,
                    crate::model::Wave::Saw => 8,
                    _ => 16,
                };
                let mut pts = Vec::new();
                let n = ((b - a) / cycle * per as f64).ceil() as usize;
                for k in 0..=n {
                    let at = (a + k as f64 * cycle / per as f64).min(b);
                    let phase = (at - a) / cycle;
                    // a saw rises; just after its wrap it starts low again
                    let v = match wave {
                        crate::model::Wave::Square => {
                            if (phase.fract() * 2.0).floor() == 0.0 {
                                1.0
                            } else {
                                -1.0
                            }
                        }
                        crate::model::Wave::Saw if beats == 0.0 => (phase * 2.0 - 1.0) as f32,
                        w => w.at(phase),
                    };
                    let value = range.moved(base, v * 0.25);
                    // steps hold: a point at the end of each step too
                    if matches!(wave, crate::model::Wave::Square | crate::model::Wave::Random)
                        && let Some(last) = pts.last().copied()
                    {
                        let last: Point = last;
                        pts.push(Point { beat: (at - 1e-4).max(last.beat), value: last.value, bend: 0.0 });
                    }
                    pts.push(Point { beat: at, value, bend: 0.0 });
                }
                self.edit(|s| {
                    if let Some(t) = s.track_mut(track) {
                        let lane = t.lane_mut(&target);
                        lane.points.retain(|p| p.beat < a || p.beat > b);
                        lane.points.extend(pts);
                        lane.sort();
                        lane.on = true;
                    }
                });
            }
            Message::SaveWish(src) => {
                let name = format!("{}.wish", file_safe(&self.set.name));
                return Task::perform(
                    async move {
                        let f = rfd::AsyncFileDialog::new()
                            .set_file_name(name)
                            .add_filter("Wish", &["wish"])
                            .save_file()
                            .await;
                        let Some(f) = f else { return Err(String::new()) };
                        std::fs::write(f.path(), src).map(|_| f.path().to_path_buf()).map_err(|e| e.to_string())
                    },
                    Message::ExportedProject,
                );
            }
            Message::PresetSave(owner) => {
                let Some(p) = self.plugins.get(&owner) else { return Task::none() };
                let Some(state) = p.save() else {
                    self.status = "It has no state to keep".into();
                    return Task::none();
                };
                let dir = presets_dir(&p.info.id);
                let _ = std::fs::create_dir_all(&dir);
                let n = std::fs::read_dir(&dir).map(|r| r.count()).unwrap_or(0) + 1;
                let name = format!("{} {n}", p.info.name);
                match std::fs::write(dir.join(format!("{name}.state")), state) {
                    Ok(()) => self.status = format!("Kept as the preset \"{name}\""),
                    Err(e) => self.status = format!("Couldn't keep it: {e}"),
                }
            }
            Message::PresetLoad(owner, name) => {
                let Some(p) = self.plugins.get(&owner) else { return Task::none() };
                let file = presets_dir(&p.info.id).join(format!("{name}.state"));
                match std::fs::read(&file) {
                    Ok(b) if p.load_state(&b) => {
                        self.status = format!("{name} loaded");
                        self.dirty = true;
                        self.capture_states();
                    }
                    _ => self.status = format!("Couldn't load {name}"),
                }
            }
            Message::TestSound => {
                let Some(name) = self.output.as_ref().map(|o| o.output_name.clone()) else {
                    (self.tab, self.panel) = (Tab::Setup, true);
                    self.status =
                        "There's nothing to play it through yet. Plug something in, and press Look again".into();
                    return Task::none();
                };
                self.heard = None;
                self.send(Command::Preview(Some(Arc::new(pool::Audio::new(test_sound(self.rate as f32))))));
                self.status = format!(
                    "Three notes are playing through {name}. Can't hear them? Turn the computer up, or pick another under Play through"
                );
            }
            Message::AudioLook => {
                self.outputs = audio::outputs();
                self.out_channels = audio::channels(self.audio_setup.device.as_deref());
                self.inputs = audio::inputs();
                if self.output.is_none() && !self.outputs.is_empty() {
                    // (something's been plugged in: that's what it was for)
                    return self.reopen_audio();
                }
                self.status = match self.outputs.len() {
                    0 => {
                        "Couldn't find anything to play through. Plug in headphones or speakers, and look again".into()
                    }
                    1 => "Found one thing to play through".into(),
                    n => format!("Found {n} things to play through. Choose one beside Play through"),
                };
            }
            Message::AudioCue(d) => {
                self.audio_setup.cue = (d != panel::SAME).then_some(d);
                let task = self.reopen_audio();
                if self.audio_setup.cue.is_some() && !self.can_cue() {
                    self.status = "Couldn't use that one. Is it plugged in, and not the song's own?".into();
                }
                return task;
            }
            Message::Cue(id) => self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.cue = !t.cue;
                }
            }),
            Message::AudioInput(d) => {
                self.audio_setup.input = (d != "Automatic").then_some(d);
                return self.reopen_audio();
            }
            Message::RecordFrom(track, from) if self.net.offered(from).is_some() => self.record_net(track, from),
            Message::RecordFrom(track, from) => self.edit(|s| {
                if let Some(t) = s.track_mut(track) {
                    t.from = from;
                }
            }),
            Message::AudioDevice(d) => {
                self.audio_setup.device = (d != "Automatic").then_some(d);
                return self.reopen_audio();
            }
            Message::AudioRate(r) => {
                self.audio_setup.rate = r.split_whitespace().next().and_then(|x| x.parse().ok());
                return self.reopen_audio();
            }
            Message::AudioBuffer(b) => {
                self.audio_setup.buffer = b.split_whitespace().next().and_then(|x| x.parse().ok());
                return self.reopen_audio();
            }
            Message::AudioCores(c) => {
                self.audio_setup.cores = c.split_whitespace().next().and_then(|x| x.parse().ok());
                return self.reopen_audio();
            }
            Message::SliceEvery(step) => {
                let Some((_, c)) = self.open_clip() else { return Task::none() };
                let (id, start, end) = (c.id, c.start, c.start + c.length);
                let cuts: Vec<f64> = (1..).map(|k| start + k as f64 * step).take_while(|b| *b < end - 1e-6).collect();
                let mut n = 0;
                self.edit(|s| {
                    for c in edit::alongside(s, id) {
                        n = edit::slice(s, c, &cuts).len();
                    }
                });
                self.status = format!("Cut into {n} clips");
            }
            Message::SliceTransients => {
                let Some((_, c)) = self.open_clip() else { return Task::none() };
                let Some(part) = c.audio.clone() else { return Task::none() };
                let Some(sound) = self.pool.sounds.get(&part.sound).cloned() else { return Task::none() };
                let (id, start, length) = (c.id, c.start, c.length);
                // the stretch of the sound the clip plays
                let to_beat = |t: f64| start + crate::stretch::content_of(&self.set, c, &part, t);
                let ends = crate::stretch::sound_at(&self.set, c, &part, c.extent());
                let from = part.offset.min(ends).max(0.0);
                let a = (from * self.rate) as usize;
                let b = (part.offset.max(ends) * self.rate) as usize;
                let lo = (a * 2).min(sound.data.len());
                let hi = (b * 2).min(sound.data.len());
                let cuts: Vec<f64> = edit::onsets(&sound.data[lo..hi], self.rate)
                    .into_iter()
                    .map(|t| to_beat(from + t))
                    .filter(|b| *b > start + 1e-3 && *b < start + length - 1e-3)
                    .collect();
                let mut n = 0;
                self.edit(|s| {
                    for c in edit::alongside(s, id) {
                        n = edit::slice(s, c, &cuts).len();
                    }
                });
                self.status = format!("Cut into {n} clips where its sounds start");
            }
            Message::BrowseQuery(q) => {
                self.browse_query = q;
                self.pick_samples();
                // (a search is of everything, so what there is has to be known)
                if self.browse_shelf == "All" && !self.scanned {
                    return self.update(Message::BrowseScan);
                }
            }
            Message::Star(key) => {
                self.shelf.star(&key);
                self.keep_shelf();
                if self.shelf.stars.is_empty() && self.browse_shelf == "Starred" {
                    self.browse_shelf = "All".into();
                }
                self.pick_samples();
            }
            Message::StarTags(key, tags) => {
                self.shelf.tag(&key, &tags);
                self.keep_shelf();
            }
            Message::StarTag(tag) => {
                self.star_tag = tag;
                self.pick_samples();
            }
            Message::AddFolder => {
                return Task::perform(
                    async { rfd::AsyncFileDialog::new().pick_folder().await.map(|f| f.path().to_path_buf()) },
                    Message::FolderAdded,
                );
            }
            Message::FolderAdded(None) => {}
            Message::FolderAdded(Some(dir)) => {
                if !self.shelf.folders.contains(&dir) {
                    self.shelf.folders.push(dir.clone());
                    self.keep_shelf();
                }
                (self.panel, self.tab, self.home) = (true, Tab::Browse, false);
                self.browse_shelf = "Samples".into();
                self.browse_query.clear();
                (self.sample_folder, self.sample_kind) = (Some(dir), None);
                return self.update(Message::BrowseScan);
            }
            Message::FilmPick => return self.film_pick(),
            Message::FilmFile(p) => {
                self.film_put(p);
                return self.film_look();
            }
            Message::FilmOpened(of, r) => self.film_opened(of, r),
            Message::FilmLook => return self.film_look(),
            Message::FilmBig => self.screen.big = !self.screen.big,
            Message::FilmWindow => return self.film_window(),
            Message::FilmHere => {
                let at = self.playhead;
                self.edit(|s| {
                    if let Some(f) = &mut s.film {
                        f.start = at;
                    }
                });
            }
            Message::FilmBring => return self.film_sound(),
            Message::FilmSound(start, p, a) => {
                // (as it is, at the film's own pace)
                let was = std::mem::replace(&mut self.playhead, start);
                self.own_sound = true;
                self.add_audio_files(vec![(p, a)]);
                self.own_sound = false;
                self.playhead = was;
                return self.make_variants();
            }
            Message::FilmSave if self.screen.writing => {}
            Message::FilmSave => return self.film_save(),
            Message::FilmSaved(done) => {
                self.screen.writing = false;
                match done {
                    Some(Ok(p)) => self.made_file("Saved the film", p),
                    Some(Err(e)) => self.status = format!("Couldn't save the film: {e}"),
                    None => {}
                }
            }
            Message::FilmGone => {
                self.edit(|s| s.film = None);
                if let Some(w) = self.screen.window.take() {
                    return Task::batch([iced::window::close(w), self.film_look()]);
                }
                return self.film_look();
            }
            Message::MakeLibrary => {
                if self.library.is_some() {
                    return Task::none();
                }
                let going = Arc::new(crate::library::Going::default());
                self.library = Some(going.clone());
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || crate::library::make(&library_dir(), &going))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::LibraryMade,
                );
            }
            Message::LibraryLook => {}
            Message::StopLibrary => {
                if let Some(g) = &self.library {
                    g.stop.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            Message::LibraryMade(how) => {
                self.library = None;
                self.library_wants = crate::library::wanting(&library_dir());
                let words = match how {
                    Ok(_) if self.library_wants > 0 => {
                        "Stopped. What was made is here, and the rest can be made later".into()
                    }
                    Ok(n) => format!("{n} sounds made. Press Hear to try one"),
                    Err(e) => format!("Couldn't make the sounds: {e}"),
                };
                let dir = library_dir();
                if !dir.is_dir() {
                    self.status = words;
                    return Task::none();
                }
                // (it's shown, unless something else is being done by now)
                if !self.shelf.folders.contains(&dir) {
                    self.shelf.folders.insert(0, dir.clone());
                    self.keep_shelf();
                }
                if self.panel && self.tab == Tab::Browse && self.browse_shelf == "Samples" {
                    (self.sample_folder, self.sample_kind) = (Some(dir), None);
                }
                let task = self.update(Message::BrowseScan);
                self.status = words;
                return task;
            }
            Message::DropFolder(dir) => {
                self.shelf.folders.retain(|d| *d != dir);
                self.keep_shelf();
                self.sample_folder = None;
                return self.update(Message::BrowseScan);
            }
            Message::SampleFolder(dir) => {
                self.sample_folder = dir;
                self.pick_samples();
            }
            Message::SampleKind(k) => {
                self.sample_kind = k;
                self.pick_samples();
            }
            Message::BrowseShelf(s) => {
                let scan = (s == "Samples" || s == "Starred") && !self.scanned;
                self.browse_shelf = s;
                self.sort_tunes(false);
                self.pick_samples();
                if scan {
                    return self.update(Message::BrowseScan);
                }
            }
            Message::BrowseScan => {
                self.scanned = true;
                self.status = "Looking for sounds…".into();
                // (what's usually there isn't gone all through; a folder that was asked for is)
                let mut dirs = vec![(data_dir().join("samples"), 3)];
                if let Some(p) = self.path.as_ref().and_then(|p| p.parent()) {
                    dirs.push((p.to_path_buf(), 3));
                }
                dirs.extend(self.shelf.folders.iter().map(|d| (d.clone(), 24)));
                if let Some(h) = std::env::var_os("HOME").map(PathBuf::from) {
                    dirs.push((h.join("Music"), 3));
                    dirs.push((h.join("Samples"), 3));
                }
                return Task::perform(
                    async move { tokio::task::spawn_blocking(move || crate::shelf::find(&dirs)).await.unwrap_or_default() },
                    Message::BrowseFound,
                );
            }
            Message::BrowseFound(mut list) => {
                // (what's starred is there whatever folder it's in)
                for p in self.shelf.stars.keys().filter_map(|k| k.strip_prefix("file:")).map(PathBuf::from) {
                    if p.is_file() && list.binary_search_by(|f| f.path.cmp(&p)).is_err() {
                        list.push(crate::shelf::Found::new(p));
                    }
                }
                list.sort_by(|a, b| a.path.cmp(&b.path));
                self.status = match list.len() {
                    0 => "No sound files of yours found yet. Add a folder, or make Prismo's own".into(),
                    1 => "Found one sound".into(),
                    n => format!("Found {n} sounds"),
                };
                self.samples = list;
                self.pick_samples();
            }
            Message::Hear(None) => {
                self.heard = None;
                self.send(Command::Preview(None));
            }
            Message::Hear(Some(what)) => {
                // pressed again while it sounds: enough
                if self.hearing(&what) {
                    self.send(Command::Preview(None));
                    if let Some(h) = &mut self.heard {
                        h.audio = None;
                        h.loading = false;
                    }
                    return Task::none();
                }
                if self.output.is_none() {
                    self.status = "No sound to hear it with. Choose where to play in Setup".into();
                }
                self.send(Command::Preview(None));
                self.heard =
                    Some(Heard { what: what.clone(), audio: None, loading: true, began: std::time::Instant::now() });
                let (rate, tempo, bar) = (self.rate, self.set.tempo, self.bar_here());
                let make = what.clone();
                // a tune is heard on what it'd go on, over the chords it'd go with
                let with = Harmony::of(&self.set, time::bar_of(&self.set, self.playhead.max(0.0)).1);
                let on = match what {
                    Hear::Pattern(i) => {
                        let part = crate::patterns::ALL[i.min(crate::patterns::ALL.len() - 1)].part;
                        let home =
                            self.pattern_home(part).and_then(|t| self.set.track(t)).map(|t| t.instrument.clone());
                        home.filter(|i| !matches!(i, Instrument::Plugin { .. }))
                            .or_else(|| instrument_from(part.sound()))
                    }
                    _ => None,
                }
                .unwrap_or(Instrument::kit());
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || match make {
                            Hear::File(p) => pool::load(&p, rate).map_err(|e| e.to_string()).map(Arc::new),
                            Hear::Pattern(i) => crate::patterns::ALL
                                .get(i)
                                .map(|p| Arc::new(crate::preview::pattern(p, on, with, bar, tempo, rate)))
                                .ok_or_else(|| "it isn't there".into()),
                            Hear::Plugin { .. } => Err("put it on a track to hear it".into()),
                            Hear::Sound(label) => instrument_from(&label)
                                .map(|i| Arc::new(crate::preview::sound(i, tempo, rate)))
                                .ok_or_else(|| "it isn't a sound".into()),
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |a| Message::HearLoaded(what.clone(), a),
                );
            }
            Message::HearLoaded(what, a) => {
                // (something else may have been picked since, or this one stopped)
                let Some(h) = self.heard.as_mut().filter(|h| h.what == what && h.loading) else { return Task::none() };
                h.loading = false;
                match a {
                    Ok(a) => {
                        h.audio = Some(a.clone());
                        h.began = std::time::Instant::now();
                        self.send(Command::Preview(Some(a)));
                    }
                    Err(e) => self.status = format!("Couldn't play it: {e}"),
                }
            }
            Message::DroppedAll => {
                let (files, rate) = (std::mem::take(&mut self.dropped), self.rate);
                if files.len() > 1 {
                    self.status = format!("Bringing in {} sounds…", files.len());
                }
                let read = move || files.into_iter().map(|p| (p.clone(), pool::load(&p, rate).map(Arc::new))).collect();
                return Task::perform(
                    async move { tokio::task::spawn_blocking(read).await.unwrap_or_default() },
                    Message::AudioLoaded,
                );
            }
            Message::AddSample(p) => {
                let rate = self.rate;
                return Task::perform(
                    async move {
                        let a = tokio::task::spawn_blocking({
                            let p = p.clone();
                            move || pool::load(&p, rate).map(Arc::new)
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                        vec![(p, a)]
                    },
                    Message::AudioLoaded,
                );
            }
            Message::UseInstrument(label, new) => {
                self.drop = None;
                self.heard = None;
                self.send(Command::Preview(None));
                if new || self.track.and_then(|t| self.set.track(t)).is_none_or(|t| t.kind != Kind::Instrument) {
                    if let Some(i) = instrument_from(&label) {
                        let task = self.update(Message::AddTrack(Kind::Instrument, i));
                        let called = self.track.and_then(|t| self.set.track(t)).map(|t| t.name.clone());
                        self.status = format!(
                            "{} is on a new track. To play it, press “Keys” at the top",
                            called.unwrap_or_default()
                        );
                        if let Some(n) = label.strip_prefix(crate::mine::MINE)
                            && let Some(t) = self.track.and_then(|t| self.set.track_mut(t))
                        {
                            (t.name, t.mine) = (n.into(), Some(n.into()));
                            let id = t.id;
                            put_knobs(&mut self.set, id, n);
                            self.sync();
                        }
                        return task;
                    }
                } else if let Some(t) = self.track {
                    return self.update(Message::SetInstrument(t, label));
                }
            }
            Message::UseScript(src) => {
                self.edit(|s| s.script = src.clone());
                self.editor = iced::widget::text_editor::Content::with_text(&src);
                self.tab = Tab::Script;
            }
            Message::XyTarget(y, name) => {
                if let Some(id) = self.track
                    && let Some(t) = self.set.track(id)
                    && let Some((_, g)) = arrange::lane_targets(&self.set, t).into_iter().find(|(n, _)| *n == name)
                {
                    if y {
                        self.xy.1 = Some((id, g));
                    } else {
                        self.xy.0 = Some((id, g));
                    }
                }
            }
            Message::XyMove(x, y) => {
                if self.gesture.is_none() {
                    self.gesture = Some(self.set.clone());
                    self.gesture_name = "X/Y pad".into();
                }
                for (axis, v) in [(self.xy.0.clone(), x), (self.xy.1.clone(), y)] {
                    let Some((track, target)) = axis else { continue };
                    let Some((_, range, _)) = self.set.track(track).and_then(|t| plan::range_of(t, &target)) else {
                        continue;
                    };
                    let value = range.moved(range.min, v);
                    self.set_control(track, &target, value);
                    self.write_auto(track, target, value);
                }
                self.dirty = true;
                self.sync();
            }
            Message::DrumView => self.drum_grid = !self.drum_grid,
            Message::GridHit(h) => self.hit = h,
            Message::AllDrums(on) => self.all_drums = on,
            Message::GridPaint { key, from, to, step, on } => {
                if self.drums_hit.0 != self.open {
                    self.drums_hit = (self.open, vec![]);
                }
                self.drums_hit.1.push(key);
                let Some(c) = self.open else { return Task::none() };
                let n = ((to - from) / step).round().max(0.0) as usize;
                let is = |n: &Note, at: f64| n.key == key && (n.start - at).abs() < step * 0.5;
                let Some((_, cl)) = self.set.clip(c) else { return Task::none() };
                let there = |at: f64| cl.notes.iter().any(|n| is(n, at));
                let todo: Vec<f64> = (0..=n).map(|i| from + i as f64 * step).filter(|at| there(*at) != on).collect();
                if todo.is_empty() {
                    return Task::none();
                }
                self.gesture(|s| {
                    let Some(cl) = s.clip_mut(c) else { return };
                    for at in todo {
                        if on {
                            cl.notes.push(Note { key, start: at, length: step, velocity: 0.75, ..Default::default() });
                        } else {
                            cl.notes.retain(|n| !is(n, at));
                        }
                    }
                });
                if on {
                    self.send_note(key, true);
                }
            }
            Message::GridAccent(key, start) | Message::GridFlam(key, start) | Message::GridChance(key, start) => {
                let Some(c) = self.open else { return Task::none() };
                let what = message.clone();
                let step = self.grid;
                self.edit(|s| {
                    let Some(cl) = s.clip_mut(c) else { return };
                    let i = match cl.notes.iter().position(|n| n.key == key && (n.start - start).abs() < step * 0.5) {
                        Some(i) => i,
                        None => {
                            cl.notes.push(Note { key, start, length: step, velocity: 0.75, ..Default::default() });
                            cl.notes.len() - 1
                        }
                    };
                    let n = &mut cl.notes[i];
                    match what {
                        Message::GridAccent(..) => n.velocity = if n.velocity > 0.95 { 0.75 } else { 1.0 },
                        Message::GridFlam(..) => n.flam = !n.flam,
                        _ => n.chance = if n.chance <= 0.26 { 1.0 } else { n.chance - 0.25 },
                    }
                });
                let hit = self
                    .set
                    .clip(c)
                    .and_then(|(_, cl)| cl.notes.iter().find(|n| n.key == key && (n.start - start).abs() < step * 0.5));
                if let Some(n) = hit {
                    let words = match message {
                        Message::GridAccent(..) if n.velocity > 0.95 => "That one's loud".into(),
                        Message::GridAccent(..) => "That one's as loud as the rest".into(),
                        Message::GridFlam(..) if n.flam => "That one's a quick double hit".into(),
                        Message::GridFlam(..) => "That one's a single hit".into(),
                        _ if n.chance > 0.99 => "That one plays every time".into(),
                        _ => format!("That one plays about {} times in 4", (n.chance * 4.0).round())
                            .replace("1 times", "1 time"),
                    };
                    self.status = words;
                }
            }
            Message::UndoTo(n) => {
                for _ in 0..n {
                    let _ = self.update(Message::Undo);
                }
            }
            Message::RedoTo(n) => {
                for _ in 0..n {
                    let _ = self.update(Message::Redo);
                }
            }
            Message::OpenPath(p) if has_ext(&p, "wish") => return self.update(Message::WishFile(p)),
            // a sound, a film or some notes: they go in the song that's open, or in one of their own
            Message::OpenPath(p) if for_a_song(&p) => {
                if self.home {
                    let _ = self.act(Message::New);
                    self.status.clear();
                }
                return self.update(Message::FileDropped(p));
            }
            Message::OpenPath(p) if foreign(&p) => {
                self.status = "Opening…".into();
                return Task::perform(async move { Some(bring_in(&p)) }, Message::ImportedProject);
            }
            Message::OpenPath(p) => {
                self.home = false;
                let text = match std::fs::read_to_string(&p) {
                    Ok(t) => t,
                    Err(e) => {
                        self.status = format!("Couldn't open {}: {e}", file_name(&p));
                        return Task::none();
                    }
                };
                // a saved version opens as the set it belongs to
                if let Some(of) = version_owner(&p) {
                    return self.update(Message::Opened(Some((of, text))));
                }
                // a damaged song opens as it was at the last save that can be read
                if Set::from_json(&text).is_err_and(|e| !e.contains("newer than")) {
                    let good = versions(&p).into_iter().find_map(|(v, at)| {
                        std::fs::read_to_string(v).ok().filter(|t| Set::from_json(t).is_ok()).map(|t| (t, at))
                    });
                    if let Some((t, at)) = good {
                        let task = self.update(Message::Opened(Some((p, t))));
                        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
                        let ago = panel::ago(now.map(|d| d.as_secs()).unwrap_or(at).saturating_sub(at));
                        self.status =
                            format!("The file was damaged, so this is the last good save ({ago}). Save to keep it");
                        self.dirty = true;
                        return task;
                    }
                }
                return self.update(Message::Opened(Some((p, text))));
            }
            Message::Template(name) => {
                self.home = false;
                self.steps = None;
                let s = template(&name);
                let unsaved = self.dirty;
                self.swap_song(s, None);
                // undo leads back to unsaved work, but not to a demo nobody touched
                if !unsaved {
                    self.history = History::default();
                }
                self.dirty = false;
                self.shown.clear();
                self.pool.sounds.clear();
                self.after_history();
                let _ = self.update(Message::SetView(View::Arrange));
                self.open = None;
                self.playhead = 0.0;
                self.track = self.set.tracks.first().map(|t| t.id);
                if name == "first" {
                    self.steps = Some(guide::Steps::new(&self.set));
                    if let Some(c) = self.set.tracks[0].clips.first().map(|c| c.id) {
                        return self.update(Message::OpenClip(c));
                    }
                }
                if name == "beat"
                    && let Some(c) = self.set.tracks[0].clips.first().map(|c| c.id)
                {
                    self.ready = Some((c, None));
                    let task = self.update(Message::OpenClip(c));
                    self.status = "Press Play to hear it, or Another one for a different beat".into();
                    return task;
                }
                if name == "demo" {
                    let _ = self.update(Message::ZoomAll);
                    self.status = "Press Play. The parts of the song are named along the top".into();
                }
                if name == "live" {
                    // the code's what it was chosen for: in sight, and ready to be heard
                    (self.tab, self.panel) = (Tab::Script, true);
                    let task = self.update(Message::ScriptRun);
                    self.status =
                        "Press Play to hear this code. Change it, and press Run to hear what you changed".into();
                    return task;
                }
            }
            Message::RestoreAutosave => {
                self.home = false;
                let Some((p, _, _)) = self.lost() else { return Task::none() };
                if let Ok(t) = std::fs::read_to_string(&p)
                    && let Ok(s) = Set::from_json(&t)
                {
                    self.swap_song(s, None);
                    // it's this one that's backed up now, and any other that's the one before
                    if p == backup_before() {
                        let aside = p.with_extension("aside");
                        let _ = std::fs::rename(&p, &aside);
                        let _ = std::fs::rename(backup_of_new(), &p);
                        let _ = std::fs::rename(&aside, backup_of_new());
                    }
                    self.kept = true;
                    self.dirty = true;
                    self.after_history();
                    self.status = "Here it is, as it was. Press Save to keep it".into();
                    return self.load_sounds();
                }
                self.home = true;
                self.status = "Couldn't open it: the backup is damaged".into();
            }
            Message::HomeClose => self.home = false,
            Message::ShowHome => self.home = true,
            Message::ExportOpen => {
                // what most people want first is a file to send to someone
                self.export = Some(self.export.unwrap_or(crate::export::FOR[0].options()));
                self.export_more = false;
            }
            Message::ExportClose => self.export = None,
            Message::ExportFormat(n) => {
                if let Some(o) = &mut self.export
                    && let Some(f) = crate::export::Format::ALL.into_iter().find(|f| f.name() == n)
                {
                    o.format = f;
                }
            }
            Message::ExportRange(looped) => {
                if let Some(o) = &mut self.export {
                    o.range = if looped { crate::export::Range::Loop } else { crate::export::Range::Song };
                }
            }
            Message::ExportLufs(n) => {
                if let Some(o) = &mut self.export {
                    o.lufs = n.split_whitespace().next().and_then(|x| x.parse().ok());
                }
            }
            Message::ExportRate(r) => {
                if let Some(o) = &mut self.export {
                    o.rate = r;
                }
            }
            Message::ExportDither => {
                if let Some(o) = &mut self.export {
                    o.dither = !o.dither;
                }
            }
            Message::ExportGo => {
                let Some(o) = &self.export else { return Task::none() };
                let (kind, ext) = (o.format.name(), o.format.extension());
                let name = format!("{}.{ext}", file_safe(&self.set.name));
                return Task::perform(
                    async move {
                        let f = rfd::AsyncFileDialog::new().set_file_name(name).add_filter(kind, &[ext]).save_file();
                        f.await.map(|f| f.path().to_path_buf())
                    },
                    Message::ExportTo,
                );
            }
            // (no file was chosen: it's all still there to choose again)
            Message::ExportTo(None) => {}
            Message::ExportTo(Some(p)) => {
                let Some(o) = self.export.take() else { return Task::none() };
                let path = of_kind(p, o.format.extension());
                self.capture_states();
                let set = self.set.clone();
                let pool = self.pool.clone();
                self.status = "Exporting…".into();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let (a, _) = crate::export::render(&set, &pool, &o);
                            let bytes = crate::export::encode(&a, &o)?;
                            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
                            Ok((path, crate::export::too_loud(&a, &o)))
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    Message::Bounced,
                );
            }
            Message::Learn => {
                self.learn_armed = !self.learn_armed;
                self.learn = None;
                self.status = if self.learn_armed {
                    "Turn a knob here on the screen, then the one on your controller that's to turn it".into()
                } else {
                    "Nothing's being tied together any more".into()
                };
            }
            Message::RemoveMapping(i) => self.edit(|s| {
                if i < s.mappings.len() {
                    s.mappings.remove(i);
                }
            }),
            Message::Mpe(on) => {
                self.mpe = on;
                self.send(Command::Mpe(on));
            }
            Message::MidiIn(m) => {
                self.midi_in(m);
                self.sync();
            }
            Message::ModFollow(track, m, name) => {
                let src = self.set.tracks.iter().find(|t| t.name == name && t.id != track).map(|t| t.id);
                self.edit(|s| {
                    if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                        && let Source::Follower { track, .. } = &mut x.source
                    {
                        *track = src;
                    }
                });
            }
            Message::ModStep(track, m, i, v) => self.gesture(|s| {
                if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                    && let Source::Steps { values, .. } = &mut x.source
                    && let Some(st) = values.get_mut(i)
                {
                    *st = v;
                }
            }),
            Message::ModStepCount(track, m, by) => self.edit(|s| {
                if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                    && let Source::Steps { values, .. } = &mut x.source
                {
                    let n = (values.len() as i32 + by).clamp(1, 32) as usize;
                    values.resize(n, 0.0);
                }
            }),
            Message::ModExpr(track, m, text) => {
                let table = wish::Runtime::new().table(&text, 256);
                if let Err(e) = &table {
                    self.status = format!("Wish: {e}");
                }
                self.gesture(|s| {
                    if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                        && let Source::Wish { text: t, table: tb, .. } = &mut x.source
                    {
                        *t = text;
                        if let Ok(v) = table {
                            *tb = v;
                        }
                    }
                });
            }
            Message::SnapshotTake => {
                let n = self.set.snapshots.len() + 1;
                self.edit(|s| {
                    let snap = s.snapshot(&format!("Mix {n}"));
                    s.snapshots.push(snap);
                });
            }
            Message::SnapshotRecall(i) => {
                if let Some(snap) = self.set.snapshots.get(i).cloned() {
                    self.edit(|s| s.recall(&snap));
                    self.status = format!("Back to {}", snap.name);
                }
            }
            Message::SnapshotLaunch(i) => {
                if !self.playing {
                    return self.update(Message::SnapshotRecall(i));
                }
                let (_, start, len) = time::bar_of(&self.set, self.playhead.max(0.0));
                self.snap_at = Some((i, start + len, self.playhead));
                if let Some(s) = self.set.snapshots.get(i) {
                    self.status = format!("Changing to “{}” when this bar's done", s.name);
                }
            }
            Message::SnapshotRemove(i) => self.edit(|s| {
                if i < s.snapshots.len() {
                    s.snapshots.remove(i);
                }
            }),
            Message::SnapshotRename(i, name) => self.gesture(|s| {
                if let Some(x) = s.snapshots.get_mut(i) {
                    x.name = name;
                }
            }),
            Message::UseTake(i) => {
                if let Some(c) = self.open {
                    self.edit(|s| {
                        for c in edit::alongside(s, c) {
                            edit::use_take(s, c, i);
                        }
                    });
                    let name = self.set.clip(c).and_then(|(_, c)| c.takes.get(i)).map(|t| t.name.clone());
                    let hear = if self.playing { "" } else { ". Press Play to hear it" };
                    self.status = name.map_or(String::new(), |n| format!("{n} plays now{hear}"));
                }
            }
            Message::FillPart(c) => {
                let mut part = None;
                self.edit(|s| part = edit::fill_part(s, c));
                if let Some(p) = part {
                    self.status = format!("It plays to the end of {p}. Drag its right edge for less or more");
                }
            }
            Message::AnotherOne => {
                let Some((c, p)) = self.another() else { return Task::none() };
                let Some((_, with)) = self.ready else { return Task::none() };
                let beats = self.set.clip(c).map_or(4.0, |(_, c)| time::bar_of(&self.set, c.start + 1e-6).2);
                self.edit(|s| {
                    let Some(total) = s.clip(c).map(|(_, c)| c.length) else { return };
                    edit::set_looping(s, c, false);
                    if let Some(c) = s.clip_mut(c) {
                        (c.name, c.notes, c.length) = (p.name.into(), p.notes_in(with, beats), p.length_in(beats));
                    }
                    // (as long as the last was)
                    if total > p.length_in(beats) + 1e-6 {
                        edit::set_looping(s, c, true);
                        if let Some(c) = s.clip_mut(c) {
                            c.length = total;
                        }
                    }
                });
                self.notes.clear();
                let go = if self.open == Some(c) { self.act(Message::OpenClip(c)) } else { Task::none() };
                let hear = if self.playing { "" } else { "Press Play to hear it. " };
                self.status = format!("{}. {hear}Undo goes back to the one before", p.name);
                return go;
            }
            Message::Louder(id, by) => {
                let Some(t) = self.set.track(id) else { return Task::none() };
                let (name, was) = (t.name.clone(), t.volume);
                let to = (was + by).clamp(-60.0, 6.0);
                let how = if by > 0.0 { "louder" } else { "quieter" };
                if to == was {
                    self.status = format!("{name} can't go any {how} than this");
                    return Task::none();
                }
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.volume = to;
                    }
                });
                self.status =
                    format!("{name} went from {was:.0} to {to:.0} dB. Do it again to go {how} still, or Undo");
            }
            Message::LessOf(id, p, to) => {
                let Some((_, d)) = self.set.device(id) else { return Task::none() };
                let name = crate::devices::spec(&d.kind).map_or("The effect", |s| s.name);
                let was = d.params.get(p).copied().unwrap_or_default();
                let _ = self.update(Message::DeviceParam(id, p, to));
                self.step_done();
                self.status = format!(
                    "Less {name}: Mix is {:.0}% now, and was {:.0}%. Do it again for less still, or Undo",
                    to * 100.0,
                    was * 100.0
                );
            }
            Message::PutBack(id) => {
                let Some(label) = self.set.track(id).and_then(studio::as_it_came) else { return Task::none() };
                let task = self.act(Message::SetInstrument(id, label));
                self.status = "That's how it came. Undo has what you made of it".into();
                return task;
            }
            Message::OnlyNew => {
                let over = self.played_over();
                self.edit(|s| over.iter().for_each(|(c, new)| edit::instead(s, *c, new)));
                self.status = "Only what you just played now. The clip has what was there as another take".into();
            }
            Message::InTime => {
                let loose: Vec<_> = self.loose().into_iter().filter_map(|c| Some((c, self.tidied(c)?))).collect();
                // (which were just played is known still, where they are now)
                let mut fresh = vec![];
                for (c, new) in &loose {
                    let Some((_, was)) = self.set.clip(*c) else { continue };
                    let mut left: Vec<&Note> = self.fresh.iter().filter(|f| f.0 == *c).map(|f| &f.1).collect();
                    for (a, b) in was.notes.iter().zip(new) {
                        if let Some(k) = left.iter().position(|n| *n == a) {
                            left.swap_remove(k);
                            fresh.push((*c, b.clone()));
                        }
                    }
                }
                self.edit(|s| {
                    for (c, new) in loose {
                        let Some(c) = s.clip_mut(c) else { continue };
                        // (the take it is, as well, or none would seem to be playing)
                        let was = std::mem::replace(&mut c.notes, new);
                        let now = &c.notes;
                        c.takes.iter_mut().filter(|t| t.notes == was).for_each(|t| t.notes = now.clone());
                    }
                });
                if fresh.is_empty() {
                    self.played = None;
                }
                self.fresh = fresh;
                self.status =
                    format!("It's on the beat now. Undo ({}) puts it back as you played it", tips::keys("Cmd+Z"));
            }
            Message::Balance => {
                self.capture_states();
                let (set, pool, rate) = (self.set.clone(), self.pool.clone(), self.rate as u32);
                self.status = "Listening to each track…".into();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || crate::balance::balance(&set, &pool, rate))
                            .await
                            .unwrap_or_default()
                    },
                    Message::Balanced,
                );
            }
            Message::Balanced(to) => {
                if to.is_empty() {
                    self.status = "There's nothing on the timeline to balance yet".into();
                    return Task::none();
                }
                let far = |(id, v): &(u64, f32)| self.set.track(*id).is_some_and(|t| (t.volume - v).abs() > 0.6);
                if !to.iter().any(far) {
                    self.status = "It's well balanced as it is".into();
                    return Task::none();
                }
                self.edit(|s| {
                    for (id, v) in &to {
                        if let Some(t) = s.track_mut(*id) {
                            t.volume = *v;
                        }
                    }
                });
                self.over = None;
                self.status = format!(
                    "Drums and tune in front, chords underneath. Drag a fader to change it, or Undo ({})",
                    tips::keys("Cmd+Z")
                );
            }
            Message::MatchTwins => {
                let (Some(c), others) = (self.open, self.behind_it()) else { return Task::none() };
                let n = others.len();
                self.edit(|s| edit::match_to(s, c, &others));
                self.know_twins(c);
                self.status = match n {
                    1 => "The other one's the same now".into(),
                    n => format!("The other {n} are the same now"),
                };
            }
            Message::MarkPart(part) => self.part = self.open.zip(part),
            Message::CutMarked(close) => {
                let Some((id, (a, b))) = self.part.take().filter(|p| self.open == Some(p.0)) else {
                    return Task::none();
                };
                let mut next = None;
                self.edit(|s| {
                    // (what's edited with it, too: the one that's open last)
                    for c in edit::alongside(s, id).into_iter().rev() {
                        next = edit::cut_out(s, c, a, b, close);
                    }
                });
                self.open = next;
                self.selected = next.into_iter().collect();
                self.after_history();
                if next.is_none() {
                    // (that was all of it)
                    self.status = format!("Deleted the clip. Undo ({}) brings it back", tips::keys("Cmd+Z"));
                    return Task::none();
                }
                self.status = format!(
                    "Took it out{}. Undo ({}) puts it back",
                    if close { " and closed the gap" } else { ", and the rest stays in time" },
                    tips::keys("Cmd+Z")
                );
                // (a moment before it, so that Play lets how it sounds now be heard)
                if !self.playing {
                    let from = time::beat_at(&self.set, (self.set.seconds(a) - 2.0).max(0.0));
                    let _ = self.update(Message::Seek(from));
                }
            }
            Message::CompTake(i) => {
                if let Some(c) = self.open {
                    let (a, b) = match self.set.clip(c) {
                        Some((_, c)) => self.part_of(c),
                        None => return Task::none(),
                    };
                    let mut part = None;
                    let mut parts = vec![];
                    self.edit(|s| {
                        for c in edit::alongside(s, c).into_iter().rev() {
                            part = edit::comp(s, c, i, a, b);
                            parts.extend(part);
                        }
                    });
                    match part {
                        Some(p) => {
                            // (what's chosen is what's open: Delete is for that)
                            self.open = Some(p);
                            self.selected = parts;
                            self.part = None;
                            let to = self.set.clip(p).map_or(b, |(_, c)| c.start + c.length);
                            let from = self.set.clip(p).map_or(a, |(_, c)| c.start);
                            self.status = format!("Take {} plays in {}", i + 1, panel::stretch(&self.set, from, to));
                        }
                        None => self.status = "Drag across the part of the clip to change first".into(),
                    }
                }
            }
            Message::Paper(on) => {
                style::set_paper(on);
                let _ = std::fs::create_dir_all(data_dir());
                let _ = std::fs::write(data_dir().join("look"), if on { "paper" } else { "dark" });
            }
            Message::ModSet(track, m, 7, v) => {
                self.gesture(|s| {
                    if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m)) {
                        x.source = Source::Knob { value: v };
                    }
                });
                self.write_auto(track, Target::Knob { knob: m }, v);
            }
            Message::ModSet(track, m, field, v) => self.gesture(|s| {
                if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m)) {
                    match (&mut x.source, field) {
                        (Source::Lfo { beats, .. }, 0) => *beats = v,
                        (Source::Lfo { phase, .. }, 1) => *phase = v,
                        (Source::Envelope { attack, .. }, 2) => *attack = v,
                        (Source::Envelope { decay, .. }, 3) => *decay = v,
                        (Source::Envelope { sustain, .. }, 4) => *sustain = v,
                        (Source::Envelope { release, .. }, 5) => *release = v,
                        (Source::Steps { beats, .. } | Source::Wish { beats, .. }, 0) => *beats = v,
                        (Source::Follower { attack, .. }, 2) => *attack = v,
                        (Source::Follower { release, .. }, 5) => *release = v,
                        (Source::Follower { gain, .. }, 6) => *gain = v,
                        _ => {}
                    }
                }
            }),
            Message::ModWave(track, m, w) => self.edit(|s| {
                if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                    && let Source::Lfo { wave, .. } = &mut x.source
                {
                    *wave = w;
                }
            }),
            Message::Gear(track, what) => self.gear(track, what),
            Message::LineUpBox(id) => match crate::effects::trip(id) {
                Some(t) => {
                    t.ask();
                    self.status = "Listening for the click…".into();
                }
                None => self.status = "There's no sound yet. Choose where to play in Setup".into(),
            },
            Message::KeepTime(w) => self.keep_time(w),
            Message::ShareSound(s) => {
                self.net.shares = s;
                self.net_tick(true);
            }
            Message::BeatTo(port, on) => self.beat_to(port, on),
            Message::ModName(track, m, name) => self.gesture(|s| {
                if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m)) {
                    x.name = name;
                }
            }),
            Message::KnobRoute(track, knob, target) => {
                let Some(t) = self.set.track(track) else { return Task::none() };
                // whichever way there's more room to turn it
                let (_, range, now) = match plan::range_of(t, &target) {
                    Some(x) => x,
                    None => return Task::none(),
                };
                let up = range.place(now) <= 0.5;
                let known = knob.is_some();
                if !known && t.mods.len() >= crate::audio::MAX_MODS {
                    self.status = "This track has all the moving parts it can. Remove one under Motion first".into();
                    return Task::none();
                }
                let mut chosen = (0, String::new());
                self.edit(|s| {
                    let new = s.new_id();
                    let Some(t) = s.track_mut(track) else { return };
                    let id = knob.unwrap_or_else(|| {
                        let n = t.mods.iter().filter(|m| m.turned().is_some()).count() + 1;
                        t.mods.push(Modulator { name: format!("Knob {n}"), ..Modulator::knob(new) });
                        new
                    });
                    let Some(m) = t.mods.iter_mut().find(|m| m.id == id) else { return };
                    if !m.routes.iter().any(|r| r.target == target) {
                        m.routes.push(Route { target: target.clone(), depth: if up { 0.5 } else { -0.5 } });
                    }
                    chosen = (id, m.name.clone());
                });
                self.mod_sel = Some(chosen.0);
                self.tab = Tab::Devices;
                self.panel = true;
                let what = timeline::target_name(&self.set, track, &target);
                self.status = if known {
                    format!("{} turns {what} too", chosen.1)
                } else {
                    format!("{} turns {what}. Press the \u{2026} on another knob to add it, too", chosen.1)
                };
            }
            Message::ModRoute(track, target) => {
                let what = target.clone();
                let sel = self.mod_sel;
                let mut chosen = 0;
                self.edit(|s| {
                    let fresh = s.next_id;
                    let Some(t) = s.track_mut(track) else { return };
                    // (a knob of one's own moves nothing by itself: it's chosen another way)
                    let moves = |m: &Modulator| m.turned().is_none();
                    let sel = sel.and_then(|m| t.mods.iter().position(|x| x.id == m && moves(x)));
                    let i = match sel.or_else(|| t.mods.iter().position(moves)) {
                        Some(i) => i,
                        None => {
                            let mut m = Modulator::lfo(fresh);
                            m.name = "Motion 1".into();
                            t.mods.push(m);
                            t.mods.len() - 1
                        }
                    };
                    let m = &mut t.mods[i];
                    chosen = m.id;
                    if !m.routes.iter().any(|r| r.target == target) {
                        m.routes.push(Route { target, depth: 0.25 });
                    }
                    if m.id == fresh {
                        s.next_id += 1;
                    }
                });
                if chosen != 0 {
                    self.mod_sel = Some(chosen);
                    self.tab = Tab::Devices;
                    self.panel = true;
                    self.track = Some(track);
                    let what = timeline::target_name(&self.set, track, &what);
                    self.status =
                        format!("{what} moves by itself now. How fast and how far are under Motion, on the right");
                    return self.show_motion();
                }
            }
            Message::ModDepth(track, m, i, v) => self.gesture(|s| {
                if let Some(r) = s
                    .track_mut(track)
                    .and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                    .and_then(|x| x.routes.get_mut(i))
                {
                    r.depth = v;
                }
            }),
            Message::ModUnroute(track, m, i) => {
                let ids = self.mod_inst_ids(track, m, Some(i));
                self.edit(|s| {
                    if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m))
                        && i < x.routes.len()
                    {
                        x.routes.remove(i);
                    }
                });
                self.settle(track, ids);
            }
            Message::ModOn(track, m) => {
                let ids = self.mod_inst_ids(track, m, None);
                self.edit(|s| {
                    if let Some(x) = s.track_mut(track).and_then(|t| t.mods.iter_mut().find(|x| x.id == m)) {
                        x.on = !x.on;
                    }
                });
                self.settle(track, ids);
            }
            Message::ModRemove(track, m) => {
                let ids = self.mod_inst_ids(track, m, None);
                self.edit(|s| {
                    if let Some(t) = s.track_mut(track) {
                        t.mods.retain(|x| x.id != m);
                        t.automation.retain(|l| l.target != Target::Knob { knob: m });
                    }
                });
                self.settle(track, ids);
            }
            Message::Launch(i) => {
                if let Some(m) = self.set.markers.get(i).cloned() {
                    let b = m.beat;
                    let going = self.playing;
                    if !going {
                        self.playing = true;
                        self.playhead = b;
                    }
                    self.send(Command::Launch(b));
                    self.status = if going {
                        format!("Going to “{}” when this bar's done", m.name)
                    } else {
                        format!("Playing from {}", m.name)
                    };
                }
            }
            Message::Freeze(id) => {
                // the track's sound (through its chain and fader) as an audio clip on a new track;
                // the original muted
                let Some(t) = self.set.track(id).filter(|t| matches!(t.kind, Kind::Instrument | Kind::Audio)) else {
                    return Task::none();
                };
                if t.clips.is_empty() {
                    self.status = format!("{} has nothing on the timeline to freeze", t.name);
                    return Task::none();
                }
                let name = format!("{} (frozen)", t.name);
                let mut solo = self.set.clone();
                for x in &mut solo.tracks {
                    x.solo = x.id == id;
                    x.sends.clear();
                }
                solo.master.devices.clear();
                solo.master.volume = 0.0;
                let mut audio = audio::bounce(&solo, &self.pool, self.rate, crate::export::RINGS);
                crate::export::end(&mut [&mut audio], self.rate, crate::export::RINGS);
                let dir = match &self.path {
                    Some(p) => p.parent().map(|d| d.join("Frozen")).unwrap_or_else(|| data_dir().join("frozen")),
                    None => data_dir().join("frozen"),
                };
                let _ = std::fs::create_dir_all(&dir);
                let file = dir.join(format!("{}-{}.wav", sanitize(&name), self.set.next_id));
                if let Err(e) = pool::write_wav(&file, &audio, self.rate as u32) {
                    self.status = format!("Couldn't freeze it: {e}");
                    return Task::none();
                }
                // (on a track of its own, whichever's chosen, and on the timeline, whichever page this is)
                self.drop = Some((None, 0.0));
                let view = std::mem::replace(&mut self.view, View::Arrange);
                let task = self.own_audio(vec![(file, Ok(Arc::new(Audio::new(audio))))]);
                self.view = view;
                let done = self.update(Message::FreezeDone(id, name));
                return Task::batch([task, done]);
            }
            Message::FreezeDone(id, name) => {
                let new = self.track;
                let was = self.set.track(id).map(|t| t.name.clone()).unwrap_or_default();
                // (one step to undo, with the adding of it)
                let s = &mut self.set;
                {
                    let mut sound = None;
                    if let Some(n) = new.and_then(|n| s.track_mut(n)) {
                        n.name = name.clone();
                        if let Some(c) = n.clips.first_mut() {
                            c.start = 0.0;
                            // (its file's called something safer for a file)
                            c.name = name.clone();
                            sound = c.audio.as_ref().map(|a| a.sound);
                        }
                    }
                    if let Some(x) = s.sounds.iter_mut().find(|x| Some(x.id) == sound) {
                        x.name = name;
                    }
                    if let Some(t) = s.track_mut(id) {
                        t.mute = true;
                    }
                    // beside it; or its group, whose effects it has in it already
                    // (a layer's is beside what it plays along with, not in among its other layers)
                    let of = s.source(id).map_or(id, |t| t.id);
                    let top = s.up_from(of).last().map(|t| t.id);
                    if let (Some(new), Some(top)) = (new, top) {
                        edit::move_past(s, new, top);
                    }
                }
                self.sync();
                self.status = format!(
                    "{was} is a recording now, and the track itself is muted. To change it, delete this one and unmute that"
                );
            }
            Message::RemoveMarker(i) => self.edit(|s| {
                if i < s.markers.len() {
                    s.markers.remove(i);
                }
            }),
            Message::PartTwice(i) => {
                let Some(name) = self.set.markers.get(i).map(|m| m.name.clone()) else { return Task::none() };
                self.edit(|s| edit::part_twice(s, i));
                self.after_history();
                self.status = format!("{name} plays twice now, and all after it is later");
            }
            Message::PartOut(i) => {
                let Some(name) = self.set.markers.get(i).map(|m| m.name.clone()) else { return Task::none() };
                if let Some((from, n)) = edit::part_bars(&self.set, i) {
                    self.edit(|s| edit::remove_bars(s, from, n));
                    self.after_history();
                    self.status = format!("Took out {name}. Undo ({}) puts it back", tips::keys("Cmd+Z"));
                }
            }
            Message::PartLater(i, of) => {
                let name = |k: usize| self.set.markers.get(k).map(|m| m.name.clone());
                let (Some(a), Some(b)) = (name(of), name(if of == i { i + 1 } else { i })) else {
                    return Task::none();
                };
                self.edit(|s| edit::part_later(s, i));
                self.after_history();
                self.status = format!("{a} comes {} {b} now", if of == i { "after" } else { "before" });
            }
            Message::MoveMarker(i, b) => {
                let Some(m) = self.set.markers.get(i).cloned() else { return Task::none() };
                if (m.beat - b).abs() < 1e-6 {
                    return Task::none();
                }
                if let Some(o) = self.set.markers.iter().find(|o| (o.beat - b).abs() < 1e-3) {
                    self.status = format!("{} begins there already", o.name);
                    return Task::none();
                }
                self.edit(|s| {
                    s.markers[i].beat = b;
                    s.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                });
                let bar = time::bar_of(&self.set, b).0 + 1;
                self.status = format!("{} begins at bar {bar} now. The music stays where it is", m.name);
            }
            Message::RenameMarker(i, name) => self.gesture(|s| {
                if let Some(m) = s.markers.get_mut(i) {
                    m.name = name;
                }
            }),
            Message::TempoSmooth(i) => self.edit(|s| {
                if let Some(c) = s.tempo_changes.get_mut(i) {
                    c.smooth = !c.smooth;
                }
            }),
            Message::InsertBars(at, n) => {
                self.edit(|s| edit::insert_bars(s, at, n));
                self.after_history();
                self.status = "Made room on every track".into();
            }
            Message::RemoveBars(at, n) => {
                self.edit(|s| edit::remove_bars(s, at, n));
                self.after_history();
                self.status = format!("Took out {n} bar{} on every track", if n == 1 { "" } else { "s" });
            }
            Message::RepeatBars(at, n) => {
                self.edit(|s| edit::repeat_bars(s, at, n));
                // (the open clip may have been cut, with fewer notes left in it)
                self.after_history();
                self.status = "Those bars play twice now".into();
            }
            Message::MakeSong => {
                let mut s = self.set.clone();
                // (what's only in the grid is put on the timeline first; several rows of it are a song already)
                let rows = if edit::only_in_grid(&s) { edit::lay_out(&mut s) } else { 0 };
                let made = match rows {
                    2.. => Ok(s.markers.iter().map(|m| m.name.clone()).collect()),
                    // one part by itself is still something to be going on with
                    1 => edit::make_song(&mut s).or(Ok(vec![])),
                    0 => edit::make_song(&mut s),
                };
                match made {
                    Ok(parts) if parts.is_empty() => {
                        self.edit(|x| *x = s);
                        let _ = self.update(Message::SetView(View::Arrange));
                        self.status =
                            "It's on the timeline now. Add another track, and it can be made a whole song".into();
                    }
                    Ok(parts) => {
                        self.edit(|x| *x = s);
                        self.selected.clear();
                        (self.open, self.part) = (None, None);
                        // (asked for on the Stage, it's for the parts to jump between there)
                        let stage = self.view == View::Stage;
                        if !stage {
                            let _ = self.update(Message::SetView(View::Arrange));
                        }
                        let _ = self.update(Message::ToStart);
                        let _ = self.update(Message::ZoomAll);
                        let next = if stage {
                            "Press one to play from there"
                        } else {
                            "Press Play, then move things about, or Undo"
                        };
                        let long = self.set.seconds(self.set.length()).round() as u64;
                        self.status = format!(
                            "Your song has {} parts and lasts {}:{:02}. {next}",
                            parts.len(),
                            long / 60,
                            long % 60
                        );
                    }
                    Err(why) => self.status = why.into(),
                }
            }
            Message::AddTempo => {
                // on the beat: it's where changes are said to be
                let at = self.playhead.round().max(1.0);
                let bpm = time::tempo_at(&self.set, at);
                self.edit(|s| {
                    s.tempo_changes.retain(|c| (c.beat - at).abs() > 1e-6);
                    s.tempo_changes.push(TempoChange { beat: at, bpm, smooth: false });
                    s.tempo_changes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                });
            }
            Message::TempoAt(i, beat, bpm) => {
                let Some(b) = time::beat_of(&self.set, &beat) else {
                    self.status = "Can't make that out: a place is a bar, such as 5, or a bar and a beat: 5.3".into();
                    return Task::none();
                };
                let Some(t) = a_tempo(&bpm) else {
                    self.status = NO_TEMPO.into();
                    return Task::none();
                };
                self.edit(|s| {
                    if let Some(c) = s.tempo_changes.get_mut(i) {
                        c.beat = b.max(0.0);
                        c.bpm = t;
                    }
                    s.tempo_changes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                });
            }
            Message::RemoveTempo(i) => self.edit(|s| {
                if i < s.tempo_changes.len() {
                    s.tempo_changes.remove(i);
                }
            }),
            Message::AddMeter => {
                let (bar, ..) = time::bar_of(&self.set, self.playhead);
                self.edit(|s| {
                    s.meters.retain(|m| m.bar != bar.max(1));
                    s.meters.push(MeterChange { bar: bar.max(1), num: 3, den: 4 });
                    s.meters.sort_by_key(|m| m.bar);
                });
            }
            Message::MeterAt(i, bar, num, den) => {
                let (Ok(bar), Ok(num), Ok(den)) =
                    (bar.trim().parse::<u32>(), num.trim().parse::<u32>(), den.trim().parse::<u32>())
                else {
                    self.status = "Can't make that out: these are whole numbers, such as bar 5, and 3 / 4".into();
                    return Task::none();
                };
                if bar == 0 || !(1..=32).contains(&num) {
                    self.status = "Can't do that: bars begin at 1, and have from 1 to 32 beats".into();
                    return Task::none();
                }
                if ![1, 2, 4, 8, 16].contains(&den) {
                    self.status = "Can't do that: the second number is 1, 2, 4, 8 or 16".into();
                    return Task::none();
                }
                self.edit(|s| {
                    if let Some(m) = s.meters.get_mut(i) {
                        *m = MeterChange { bar: bar - 1, num, den };
                    }
                    s.meters.sort_by_key(|m| m.bar);
                });
            }
            Message::RemoveMeter(i) => self.edit(|s| {
                if i < s.meters.len() {
                    s.meters.remove(i);
                }
            }),
            Message::BeatsPerBar(n) => {
                let (was, now) = (self.set.beats_per_bar.max(1), n.clamp(1, 16));
                if was == now {
                    return Task::none();
                }
                let any = self.set.tracks.iter().any(|t| !t.clips.is_empty() || !t.slots.is_empty());
                let mut fits = false;
                self.edit(|s| {
                    // (what's come ready-made, and is as it came, goes over to the new bars with them)
                    fits = crate::patterns::refit(s, was as f64, now as f64);
                    s.beats_per_bar = now;
                });
                let kept = "What was there was made for";
                self.status = match (any, fits) {
                    (false, _) => format!("There are {now} beats in a bar now"),
                    (_, true) if now == 3 => {
                        "Three beats in a bar now, and what was there has been made to fit. Ready-made parts have waltzes, too".into()
                    }
                    (_, true) => format!("{now} beats in a bar now, and what was there has been made to fit"),
                    _ => format!("{now} beats in a bar now. {kept} {was}, so it may not line up with the bars"),
                };
            }
            Message::SetName(n) => self.gesture(|s| s.name = n),

            // tracks
            Message::AddTrack(kind, inst) => {
                let base = match kind {
                    Kind::Audio => "Audio".into(),
                    Kind::Group => "Group".into(),
                    // (it comes with one on it)
                    Kind::Return => "Reverb".into(),
                    _ => called_after(&inst),
                };
                let name = free_name(&self.set, &base, None);
                let mut made = 0;
                let selected = self.track;
                self.edit(|s| {
                    made = match kind {
                        Kind::Instrument => s.add_player(&name, inst),
                        _ => s.add_track_of(&name, kind, inst),
                    };
                    // a new group takes the selected track in
                    if kind == Kind::Group
                        && let Some(sel) = selected
                        && let Some(k) = s.track(sel).map(|t| t.kind)
                        && matches!(k, Kind::Instrument | Kind::Audio | Kind::Group)
                    {
                        // (in the place that had, whatever that was in)
                        edit::move_track(s, made, sel);
                        edit::put_in_group(s, sel, Some(made));
                    }
                    if kind == Kind::Return {
                        s.add_device(made, "reverb");
                        if let Some(d) = s.track_mut(made).and_then(|t| t.devices.last_mut()) {
                            d.params[0] = 1.0;
                        }
                    }
                });
                self.track = Some(made);
                if !matches!(self.view, View::Arrange | View::Mixer | View::Clips) {
                    self.status = format!("{name} is a new track. It's in Arrange, with the others");
                }
            }
            Message::RemoveTrack(id) => {
                let name = self.set.track(id).map(|t| t.name.clone()).unwrap_or_default();
                self.status = format!("Deleted {name}. Undo ({}) brings it back", tips::keys("Cmd+Z"));
                let of = self.set.track(id).and_then(|t| t.output);
                if self.set.children(id).next().is_some() {
                    self.status = format!(
                        "Deleted {name}, but not the tracks in it. Undo ({}) brings it back",
                        tips::keys("Cmd+Z")
                    );
                }
                // (with nothing to play along with, its layers would be silent)
                let layers: Vec<u64> = self.set.layers(id).map(|t| t.id).collect();
                if !layers.is_empty() {
                    let its =
                        if layers.len() == 1 { "its layer".into() } else { format!("its {} layers", layers.len()) };
                    self.status = format!("Deleted {name} and {its}. Undo ({}) brings them back", tips::keys("Cmd+Z"));
                }
                self.edit(|s| {
                    s.tracks.retain(|t| t.id != id && !layers.contains(&t.id));
                    for t in &mut s.tracks {
                        if t.output == Some(id) {
                            t.output = of;
                        }
                        t.sends.retain(|x| x.to != id);
                        for d in &mut t.devices {
                            if d.sidechain == Some(id) {
                                d.sidechain = None;
                            }
                        }
                    }
                });
                self.after_history();
            }
            Message::HoldClips(id) => self.track = Some(id),
            Message::SelectTrack(id) => {
                self.track = Some(id);
                self.in_hand = Some((id, self.edits));
                // (clips on others are let go of: with this one lit, Delete would take away something
                // that isn't what's being looked at)
                let set = &self.set;
                self.selected.retain(|c| set.clip(*c).is_some_and(|(t, _)| t.id == id));
            }
            Message::NamePress(id) => {
                let now = Instant::now();
                let twice = self.named.take().is_some_and(|(t, at)| t == id && widgets::soon(at, now));
                if twice {
                    return self.update(Message::Rename(Some(id)));
                }
                self.named = Some((id, now));
                return self.update(Message::TrackHold(id));
            }
            Message::NameBack => {
                (self.renaming, self.launcher.naming) = (None, None);
                if self.gesture_name.starts_with("Rename")
                    && let Some(was) = self.gesture.take()
                {
                    self.set = was;
                    self.after_history();
                }
            }
            Message::RenameTrack(id, name) => self.gesture(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.name = name;
                }
            }),
            Message::SetInstrument(id, label) => {
                if let Some(inst) = instrument_from(&label) {
                    // what's done next, an effect say, is meant for this track
                    self.track = Some(id);
                    let mine = label.strip_prefix(crate::mine::MINE);
                    let name = renamed_with(&self.set, id, &inst, mine);
                    self.edit(|s| {
                        if let Some(t) = s.track_mut(id) {
                            t.instrument = inst;
                            t.mine = mine.map(Into::into);
                            if let Some(name) = name {
                                t.name = name;
                            }
                        }
                        if let Some(name) = label.strip_prefix(crate::mine::MINE) {
                            put_knobs(s, id, name);
                        }
                    });
                    self.keeping = None;
                    self.picked_sound = Some((id, label, self.edits));
                    if let Some((_, _, now)) = self.next_sound() {
                        self.status = format!("{now}. To try another, press Next sound");
                    }
                    self.try_sound(id);
                }
            }
            Message::NextSound => {
                let asked = self.track.and_then(|t| self.set.track(t)).map(|t| (t.id, t.sound()));
                let next = self.next_sound().or_else(|| asked.and_then(|(id, l)| self.after_sound(id, &l)));
                match next {
                    Some((id, label, _)) => return self.update(Message::SetInstrument(id, label)),
                    None => self.status = "Choose a track with a synth, piano or drums on it first".into(),
                }
            }
            Message::StudioPage(p) => self.studio_page(p),
            Message::StudioPad(n) => self.studio_pad(n),
            Message::StudioTurn(t) => self.studio_turn(t),
            Message::StudioSet(v) => self.studio_set(v),
            Message::StudioCorner(i, n) => self.blend_corner(i, n),
            Message::StudioBlend(x, y) => self.blend_drag(x, y),
            Message::StudioTune(t) => self.set_tune(t),
            Message::StudioToy(t) => self.studio_toy(t),
            Message::StudioMood(m) => self.studio_mood(m),
            Message::StudioDot(step, row, on) => self.studio_dot(step, row, on),
            Message::StudioKeep => self.keep_player(),
            Message::StudioTape(d) => self.tape_do(d),
            Message::StudioWave(waves::WaveDo::Pick) => {
                let rate = self.rate;
                return Task::perform(
                    async move {
                        let f = rfd::AsyncFileDialog::new()
                            .add_filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg"])
                            .pick_file()
                            .await?;
                        let p = f.path().to_path_buf();
                        let read = tokio::task::spawn_blocking(move || waves::read(&p, rate)).await;
                        Some(read.unwrap_or_else(|e| Err(e.to_string())))
                    },
                    |t| t.map_or(Message::Noop, |t| Message::StudioWave(waves::WaveDo::Read(t))),
                );
            }
            Message::StudioWave(w) => self.studio_wave(w),
            Message::StudioChop(on) => self.studio_chop(on),
            Message::StudioPiece(i) => self.studio_piece(i),
            Message::StudioSample(down) => self.sample(down),
            Message::KeepSound(None) => self.keeping = None,
            Message::KeepSound(Some(id)) => {
                let Some(t) = self.set.track(id) else { return Task::none() };
                // one of theirs changed is most often to be kept again
                let name = t.mine.clone().or_else(|| match &t.instrument {
                    Instrument::Sampler { instrument, sample: Some(_), .. } => Some(instrument.clone()),
                    _ => None,
                });
                self.keeping = Some((id, name.unwrap_or_default()));
                self.track = Some(id);
                // (the Studio has a place for it itself)
                if self.view != View::Studio {
                    self.tab = Tab::Devices;
                    self.panel = true;
                }
                self.palette = None;
                return iced::widget::operation::focus("keep-sound");
            }
            Message::KeepName(n) => {
                if let Some(k) = &mut self.keeping {
                    k.1 = n;
                }
            }
            Message::KeepSoundAs => {
                let Some((id, name)) = self.keeping.clone() else { return Task::none() };
                let name = name.trim().to_string();
                let Some(t) = self.set.track(id) else { return Task::none() };
                if name.is_empty() {
                    self.status = "Give it a name first".into();
                    return iced::widget::operation::focus("keep-sound");
                }
                match crate::mine::keep(&name, &t.instrument, &t.mods) {
                    Ok(()) => {
                        self.keeping = None;
                        self.choices = choices();
                        self.status = format!("Saved {name}. It's under Mine wherever you pick a sound");
                        self.edit(|s| {
                            if let Some(t) = s.track_mut(id) {
                                t.mine = Some(name);
                            }
                        });
                    }
                    Err(e) => self.status = format!("Couldn't save it: {e}"),
                }
            }
            Message::UseFx(of, name) => return self.use_fx(of, &name),
            Message::KeepFx(None) => self.keeping_fx = None,
            Message::KeepFx(Some(of)) => {
                self.keeping_fx = Some((of, String::new()));
                return iced::widget::operation::focus("keep-fx");
            }
            Message::KeepFxName(n) => {
                if let Some(k) = &mut self.keeping_fx {
                    k.1 = n;
                }
            }
            Message::KeepFxAs => {
                let Some((of, name)) = self.keeping_fx.clone() else { return Task::none() };
                if name.trim().is_empty() {
                    self.status = "Give it a name first".into();
                    return iced::widget::operation::focus("keep-fx");
                }
                self.capture_states();
                let (kind, devices) = match of {
                    FxOf::One(id) => {
                        let Some((_, d)) = self.set.device(id) else { return Task::none() };
                        (Some(d.kind.clone()), vec![d.clone()])
                    }
                    FxOf::All(t) => (None, self.set.track(t).map(|t| t.devices.clone()).unwrap_or_default()),
                };
                self.status = match crate::presets::keep(kind.as_deref(), &name, &devices) {
                    Ok(()) => {
                        self.keeping_fx = None;
                        format!("Saved {}. It's in the same list from now on", name.trim())
                    }
                    Err(e) => format!("Couldn't save it: {e}"),
                };
            }
            Message::ForgetFx => {
                let Some((of, name)) = self.keeping_fx.take() else { return Task::none() };
                let kind = match of {
                    FxOf::One(id) => self.set.device(id).map(|(_, d)| d.kind.clone()),
                    FxOf::All(_) => None,
                };
                self.status = match crate::presets::forget(kind.as_deref(), &name) {
                    Ok(()) => format!("Deleted {name}. Songs that use it keep it"),
                    Err(e) => format!("Couldn't delete it: {e}"),
                };
            }
            Message::Loop(id, ask) => match crate::effects::looper(id) {
                Some(f) => {
                    if ask == crate::effects::Ask::Record {
                        self.status = "It begins on the next beat, with what's played on this track".into();
                    }
                    f.ask(ask);
                }
                None => self.status = "No sound, so there's nothing to record. Choose where to play in Setup".into(),
            },
            Message::LoopKeep(id) => self.loop_to_song(id),
            Message::ForgetSound(name) => {
                let label = format!("{}{name}", crate::mine::MINE);
                if self.heard.as_ref().is_some_and(|h| h.what == Hear::Sound(label.clone())) {
                    let _ = self.update(Message::Hear(None));
                }
                // asked twice: there's no undoing it
                if self.forgetting.as_ref() != Some(&name) {
                    self.status = format!("Press Delete again to delete {name} for good. Songs that use it keep it");
                    self.forgetting = Some(name);
                    return Task::none();
                }
                self.forgetting = None;
                self.status = match crate::mine::forget(&name) {
                    Ok(()) => format!("Deleted {name}"),
                    Err(e) => format!("Couldn't delete it: {e}"),
                };
                self.choices = choices();
            }
            Message::Surprise(id) => {
                let Some(t) = self.set.track(id) else { return Task::none() };
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(1);
                let new = crate::mine::surprise(&t.instrument, seed);
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.instrument = new;
                    }
                });
                self.status = format!("Not this one? Press again, or go back with Undo ({})", tips::keys("Cmd+Z"));
                self.try_sound(id);
            }
            Message::HearNotes(id, what) => {
                let Some((_, c)) = self.set.clip(id) else { return Task::none() };
                let Some(part) = &c.audio else { return Task::none() };
                let Some(a) = self.pool.sounds.get(&part.sound).cloned() else {
                    self.status = "That recording isn't loaded".into();
                    return Task::none();
                };
                // the part of it the clip plays, a little over
                let to = crate::stretch::sound_at(&self.set, c, part, c.extent());
                let (from, to) = (part.offset.min(to).max(0.0), part.offset.max(to) + 0.05);
                let rate = self.rate;
                self.status = "Listening…".into();
                return Task::perform(
                    async move {
                        let heard = tokio::task::spawn_blocking(move || {
                            let at = |t: f64| ((t * rate) as usize).min(a.frames) * 2;
                            let mut v = crate::hear::notes(&a.data[at(from)..at(to)], rate, what);
                            v.iter_mut().for_each(|h| h.at += from);
                            v
                        });
                        heard.await.unwrap_or_default()
                    },
                    move |v| Message::NotesHeard(id, what, v),
                );
            }
            Message::NotesHeard(id, what, heard) => {
                let mut made = None;
                self.edit(|s| made = edit::heard_track(s, id, what, &heard));
                match made {
                    Some((track, clip)) => {
                        self.track = Some(track);
                        self.status = format!("Heard {} notes. They're on a track of their own", heard.len());
                        return self.update(Message::OpenClip(clip));
                    }
                    None => self.status = "Couldn't make out any notes in it".into(),
                }
            }
            Message::KeysFromClip(id) => {
                let Some((_, c)) = self.set.clip(id) else { return Task::none() };
                let Some(part) = &c.audio else { return Task::none() };
                let Some(a) = self.pool.sounds.get(&part.sound) else {
                    self.status = "That recording isn't loaded".into();
                    return Task::none();
                };
                // what the clip plays of it
                let ends = crate::stretch::sound_at(&self.set, c, part, c.length);
                let from = ((part.offset.min(ends).max(0.0) * self.rate) as usize).min(a.frames);
                let to = ((part.offset.max(ends) * self.rate) as usize).min(a.frames);
                let mut cut = a.data[from * 2..to * 2].to_vec();
                if part.reverse {
                    cut = cut.chunks_exact(2).rev().flatten().copied().collect();
                }
                let name = c.name.clone();
                self.make_keys(&name, &cut);
            }
            Message::KeysPick => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .add_filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg"])
                        .pick_files(),
                    |f| match f.unwrap_or_default().as_slice() {
                        [] => Message::Noop,
                        [f] => Message::KeysFromFile(f.path().to_path_buf()),
                        f => Message::ZonesFromFiles(f.iter().map(|f| f.path().to_path_buf()).collect(), true),
                    },
                );
            }
            Message::ZonesPick => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .add_filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg"])
                        .pick_files(),
                    |f| match f.unwrap_or_default().as_slice() {
                        [] => Message::Noop,
                        f => Message::ZonesFromFiles(f.iter().map(|f| f.path().to_path_buf()).collect(), false),
                    },
                );
            }
            Message::ZonesFromFiles(files, new) => {
                let rate = self.rate;
                self.status = "Listening for each one's note…".into();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let name =
                                |p: &Path| p.file_stem().map_or("Sound".into(), |n| n.to_string_lossy().into_owned());
                            files.iter().map(|p| (name(p), pool::load(p, rate).map(Arc::new))).collect()
                        })
                        .await
                        .unwrap_or_default()
                    },
                    move |v| Message::ZonesFromRead(v, new),
                );
            }
            Message::ZonesFromRead(v, new) => self.add_zones(v, new),
            Message::Zone(z) => self.zone(z),
            Message::StudioKey(k) => {
                if let Some(id) = self.track {
                    self.sound_note(id, k);
                }
            }
            Message::KeysFromFile(p) => {
                let rate = self.rate;
                let name = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Sound".into());
                self.heard = None;
                self.send(Command::Preview(None));
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || pool::load(&p, rate).map(Arc::new))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |a| Message::KeysFromRead(name.clone(), a),
                );
            }
            Message::KeysFromRead(name, a) => match a {
                Ok(a) => self.make_keys(&name, &a.data),
                Err(e) => self.status = format!("Couldn't read {name}: {e}"),
            },
            Message::SampleNote(id, k) => {
                self.edit(|s| {
                    if let Some(Instrument::Sampler { sample: Some(r), .. }) =
                        s.track_mut(id).map(|t| &mut t.instrument)
                    {
                        // (how far it is from a note is still so)
                        r.note = k as f32 + (r.note - r.note.round());
                    }
                });
                self.try_sound(id);
            }
            Message::SampleHold(id) => {
                self.edit(|s| {
                    if let Some(Instrument::Sampler { sample: Some(r), .. }) =
                        s.track_mut(id).map(|t| &mut t.instrument)
                    {
                        r.hold = !r.hold;
                    }
                });
                self.try_sound(id);
            }
            Message::Mute(id) => {
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.mute = !t.mute;
                    }
                });
                if let Some(t) = self.set.track(id) {
                    self.status = format!("{} is {}", t.name, if t.mute { "muted" } else { "heard again" });
                }
            }
            Message::Solo(id) => {
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.solo = !t.solo;
                    }
                });
                // (who's heard is said for as long as it's so, by `hushed`)
                self.status = match self.set.track(id) {
                    Some(t) if !t.solo && self.hushed().is_none() => "Every track is heard again".into(),
                    _ => String::new(),
                };
            }
            Message::TurnDown => {
                let Some(by) = self.too_loud() else { return Task::none() };
                self.edit(|s| s.master.volume = (s.master.volume - by).max(-60.0));
                self.over = None;
                self.status =
                    format!("Master is {by} dB lower, so it fits. If it's too quiet now, turn your speakers up");
            }
            Message::HearAll => {
                let plays = |t: &&crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
                let all = self.set.tracks.iter().filter(plays).all(|t| self.set.muted(t.id));
                let down = |v: f32| v <= -59.5;
                let low =
                    self.set.tracks.iter().filter(plays).all(|t| self.set.muted(t.id) || self.set.turned_down(t.id));
                self.edit(|s| {
                    s.master.mute = false;
                    if down(s.master.volume) {
                        s.master.volume = 0.0;
                    }
                    for t in &mut s.tracks {
                        t.solo = false;
                        // (one or two muted were meant to be)
                        t.mute &= !all;
                        if low && down(t.volume) {
                            t.volume = 0.0;
                        }
                    }
                });
                self.status = if self.set.tracks.iter().any(|t| t.mute) {
                    "Heard again, but for the tracks that are muted themselves".into()
                } else {
                    "Every track is heard again".into()
                };
            }
            Message::Side(id, side) => {
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.side = side;
                    }
                    if s.tracks.iter().all(|t| t.side == 0) {
                        s.crossfade = 0.0;
                    }
                });
                if side != 0 {
                    self.status = "The crossfader's in Clips and in the Mixer, at the top".into();
                }
            }
            Message::Crossfade(v) => self.gesture(|s| s.crossfade = if v.abs() < 0.04 { 0.0 } else { v }),
            Message::Arm(id) => {
                self.lit = None;
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.arm = !t.arm;
                    }
                });
                if let Some(t) = self.set.track(id) {
                    self.status = if t.arm {
                        format!("{} will record. Press the red button to begin", t.name)
                    } else {
                        format!("{} won't record", t.name)
                    };
                }
            }
            Message::Volume(id, v) => {
                self.gesture(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.volume = v;
                    }
                });
                self.write_auto(id, Target::Volume, v);
            }
            Message::Pan(id, v) => {
                let v = if v.abs() < 0.04 { 0.0 } else { v };
                self.gesture(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.pan = v;
                    }
                });
                self.write_auto(id, Target::Pan, v);
            }
            Message::Once(m) => {
                let task = self.update(*m);
                self.step_done();
                return task;
            }
            Message::Released => self.step_done(),
            Message::Output(id, label) => {
                let to = self.set.tracks.iter().find(|t| t.kind == Kind::Group && t.name == label).map(|t| t.id);
                if let Some(s) = self.set.source(id) {
                    self.status = format!("It's a layer of {}, and goes where that goes", s.name);
                    return Task::none();
                }
                self.edit(|s| {
                    edit::put_in_group(s, id, to);
                });
            }
            Message::Fold(id) => {
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.folded = !t.folded;
                    }
                });
                self.selected.retain(|c| self.set.clip(*c).is_none_or(|(t, _)| !self.set.hidden(t.id)));
            }
            Message::TrackColor(id, c) => self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.color = c;
                }
            }),
            Message::TrackHold(id) => {
                let now = std::time::Instant::now();
                let twice = self.view == View::Mixer
                    && self.strip_held.take().is_some_and(|(t, at)| t == id && widgets::soon(at, now));
                (self.name_twice, self.strip_held) = (twice, (!twice).then_some((id, now)));
                if self.set.track(id).is_some_and(|t| t.kind != Kind::Master) {
                    self.carry = Some((id, false));
                }
                return self.update(Message::SelectTrack(id));
            }
            Message::TrackOver(over) => {
                let Some((id, _)) = self.carry.filter(|c| c.0 != over) else { return Task::none() };
                if !edit::move_track(&mut self.set.clone(), id, over) {
                    if let Some(s) = self.set.source(id).filter(|s| s.id != over) {
                        self.status =
                            format!("It's a layer of {}, and stays under it. Move that, and this goes too", s.name);
                    }
                    return Task::none();
                }
                self.carry = Some((id, true));
                self.gesture(|s| {
                    edit::move_track(s, id, over);
                });
                self.status = match self.set.track(id).and_then(|t| t.output).and_then(|g| self.set.track(g)) {
                    Some(g) => format!("In {}", g.name),
                    None => String::new(),
                };
            }
            Message::PickUp(h) => {
                self.holding = Some(h);
            }
            Message::PutDown(h) => {
                // (it wasn't dragged anywhere)
                self.holding = None;
                // twice, quickly, and it's to be used: as its first button would
                let now = std::time::Instant::now();
                let twice = self.put.take().is_some_and(|(w, at)| w == h && widgets::soon(at, now));
                if twice {
                    let _ = self.update(Message::Hear(None));
                    return self.update(match h {
                        Hear::Sound(s) => Message::UseInstrument(s, true),
                        Hear::Pattern(i) => Message::UsePattern(i),
                        Hear::File(p) => Message::AddSample(p),
                        Hear::Plugin { at, plays, .. } => Message::AddPlugin(at, plays),
                    });
                }
                self.put = Some((h.clone(), now));
                return match h {
                    Hear::Plugin { name, .. } => {
                        self.status = format!("To hear {name}, put it on a track and play");
                        Task::none()
                    }
                    Hear::Sound(s) if s.starts_with(crate::model::GEAR) => {
                        self.status = "To hear your own gear, put it on a track and play".into();
                        Task::none()
                    }
                    h => self.update(Message::Hear(Some(h))),
                };
            }
            Message::DropIn(track, row) => {
                // (a sound is for the whole track, so it's in no row)
                self.launcher.into = self.holding.as_ref().filter(|h| !h.whole()).map(|_| row);
                return self.update(Message::DropOn(track, self.playhead.max(0.0)));
            }
            Message::DropOn(track, beat) => {
                let Some(h) = self.holding.take() else { return Task::none() };
                self.track = track.filter(|t| self.set.track(*t).is_some_and(|t| h.suits(t)));
                if h.effect() && self.track.is_none() {
                    self.status = format!("{} is an effect. Let go of it over a track", h.name());
                    return Task::none();
                }
                self.drop = (!h.whole()).then_some((self.track, beat));
                return self.update(match h {
                    Hear::Plugin { at, plays, .. } => Message::AddPlugin(at, plays && self.track.is_none()),
                    Hear::Sound(s) => Message::UseInstrument(s, false),
                    Hear::Pattern(i) => Message::UsePattern(i),
                    Hear::File(p) => Message::AddSample(p),
                });
            }
            Message::ButtonUp if self.carry.is_some() || self.holding.is_some() => {
                return self.update(Message::TrackDrop);
            }
            Message::ButtonUp => {}
            Message::TrackDrop => {
                if self.holding.take().is_some() {
                    self.status = if matches!(self.view, View::Arrange | View::Clips) {
                        "To put it in the song, drag it up onto a track, or press its button"
                    } else {
                        "To put it in the song, press its button. In Arrange and Clips, you can drag it there"
                    }
                    .into();
                }
                if self.carry.take().is_some_and(|c| c.1) {
                    self.step_done();
                    let to = self.track.and_then(|t| self.set.track(t)?.output).and_then(|g| self.set.track(g));
                    let to = to.map_or(String::new(), |g| format!(" into {}", g.name));
                    self.status = format!("Moved{to}. Undo ({}) puts it back", tips::keys("Cmd+Z"));
                }
            }
            Message::MoveTrack(id, by) => {
                // the one above it, or below all that's in it
                let own = edit::family(&self.set, id);
                let others: Vec<u64> = self.order().into_iter().filter(|t| *t == id || !own.contains(t)).collect();
                let i = others.iter().position(|t| *t == id).map_or(-1, |i| i as i32 + by);
                let over = usize::try_from(i).ok().and_then(|i| others.get(i)).copied();
                let over = over.or((by > 0).then_some(self.set.master.id));
                if let Some(over) = over.filter(|o| edit::move_track(&mut self.set.clone(), id, *o)) {
                    self.edit(|s| {
                        edit::move_track(s, id, over);
                    });
                } else {
                    self.status = if by < 0 { "It's at the top already" } else { "It's at the bottom already" }.into();
                }
            }
            Message::AddSend(id, label) => {
                let to = self.set.tracks.iter().find(|t| t.kind == Kind::Return && t.name == label).map(|t| t.id);
                if let Some(to) = to {
                    self.edit(|s| {
                        if let Some(t) = s.track_mut(id)
                            && !t.sends.iter().any(|x| x.to == to)
                        {
                            t.sends.push(Send { to, level: -12.0, pre: false });
                        }
                    });
                    let name = self.set.track(id).map_or("It", |t| t.name.as_str());
                    self.status =
                        format!("{name} goes through {label} too now. How much is set under its name in the Mixer");
                }
            }
            Message::SendLevel(id, k, v) => {
                let mut to = None;
                self.gesture(|s| {
                    if let Some(x) = s.track_mut(id).and_then(|t| t.sends.get_mut(k)) {
                        x.level = v;
                        to = Some(x.to);
                    }
                });
                if let Some(to) = to {
                    self.write_auto(id, Target::Send { to }, v);
                }
            }
            Message::SendPre(id, k) => self.edit(|s| {
                if let Some(x) = s.track_mut(id).and_then(|t| t.sends.get_mut(k)) {
                    x.pre = !x.pre;
                }
            }),
            Message::RemoveSend(id, k) => self.edit(|s| {
                if let Some(t) = s.track_mut(id)
                    && k < t.sends.len()
                {
                    t.sends.remove(k);
                }
            }),

            // automation
            Message::ShowLane(id, label) => {
                let Some(t) = self.set.track(id) else { return Task::none() };
                let target = arrange::lane_targets(&self.set, t).into_iter().find(|(n, _)| *n == label).map(|(_, t)| t);
                if let Some(target) = target {
                    let list = self.shown.entry(id).or_default();
                    if !list.contains(&target) {
                        list.push(target);
                    }
                    if let Some(t) = self.set.track(id) {
                        self.status = format!(
                            "Click the {} line under {} to add a point, then drag it up or down",
                            label.to_lowercase(),
                            t.name
                        );
                    }
                    // (under the last track, it may be out of sight)
                    if self.track == Some(id) {
                        return self.show_track();
                    }
                }
            }
            Message::HideLane(id, target) => {
                if let Some(l) = self.shown.get_mut(&id) {
                    l.retain(|t| *t != target);
                }
            }
            Message::LaneOn(id, target) => self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    let l = t.lane_mut(&target);
                    l.on = !l.on;
                }
            }),
            Message::ClearLane(id, target) => self.edit(|s| {
                if let Some(t) = s.track_mut(id) {
                    t.automation.retain(|l| l.target != target);
                }
            }),
            Message::AutoWrite => {
                let next = if self.auto_mode == AutoMode::Read { AutoMode::Touch } else { AutoMode::Read };
                return self.update(Message::AutoSet(next));
            }
            Message::AutoSet(to) => {
                self.auto_mode = to;
                self.latched.clear();
                self.status = match self.auto_mode {
                    AutoMode::Read => "Knob moves aren't recorded. What's already in the song still plays",
                    AutoMode::Touch => "Knob moves are recorded while you hold one",
                    AutoMode::Latch => "Knob moves are recorded from when you touch one until you stop",
                    AutoMode::Write => "All of this track's knobs are recorded as the song plays, moved or not",
                }
                .into();
            }
            Message::AddPoint { track, target, beat, value } => self.edit(|s| {
                if let Some(t) = s.track_mut(track) {
                    let l = t.lane_mut(&target);
                    l.points.push(Point { beat, value, bend: 0.0 });
                    l.sort();
                }
            }),
            Message::MovePoint { track, target, index, beat, value } => self.edit(|s| {
                if let Some(t) = s.track_mut(track) {
                    let l = t.lane_mut(&target);
                    if let Some(p) = l.points.get_mut(index) {
                        *p = Point { beat, value, ..*p };
                    }
                    l.sort();
                }
            }),
            Message::BendPoint { track, target, index, bend } => self.edit(|s| {
                if let Some(p) = s.track_mut(track).and_then(|t| t.lane_mut(&target).points.get_mut(index)) {
                    p.bend = bend;
                }
            }),
            Message::RemovePoint { track, target, index } => self.edit(|s| {
                if let Some(t) = s.track_mut(track) {
                    let l = t.lane_mut(&target);
                    if index < l.points.len() {
                        l.points.remove(index);
                    }
                }
            }),

            // devices
            Message::AddDevice(track, label) => {
                let kind = crate::devices::all().iter().find(|d| d.name == label || d.kind == label).map(|d| d.kind);
                // (a plugin isn't one of ours, but says what it is itself)
                let kind = kind.or_else(|| crate::devices::spec(&label).map(|d| d.kind));
                if let Some(kind) = kind {
                    self.edit(|s| {
                        s.add_device(track, kind);
                    });
                    self.tab = Tab::Devices;
                    self.panel = true;
                    self.track = Some(track);
                    if let Some(spec) = crate::devices::spec(kind) {
                        let to = self.set.track(track).map_or("the track", |t| t.name.as_str());
                        let more = if spec.params.iter().any(|p| p.label == "Mix") {
                            "Turn Mix for more of it, or less"
                        } else {
                            "Press its On to hear the track without it"
                        };
                        self.status = format!("{} is on {to} now. {more}", spec.name);
                    }
                    return self.show_newest(track);
                }
            }
            Message::AddTo(split, part, kind) => {
                self.edit(|s| {
                    s.add_device_to(split, part, &kind);
                });
                self.shown_part.insert(split, part);
            }
            Message::ShowPart(split, part) => {
                self.shown_part.insert(split, part);
            }
            Message::RemoveDevice(id) => {
                let mut gone = vec![];
                self.edit(|s| {
                    for t in s.tracks.iter_mut().chain(std::iter::once(&mut s.master)) {
                        gone.extend(edit::remove_effect(&mut t.devices, id));
                        t.automation
                            .retain(|l| !matches!(l.target, Target::Device { device, .. } if gone.contains(&device)));
                    }
                });
                self.status = if gone.len() > 1 {
                    "Removed it and the effects in it. Undo brings them back".into()
                } else {
                    "Removed the effect. Undo brings it back".into()
                };
                for l in self.shown.values_mut() {
                    l.retain(|t| !matches!(t, Target::Device { device, .. } if gone.contains(device)));
                }
            }
            Message::DeviceOn(id) => self.edit(|s| {
                if let Some(d) = s.device_mut(id) {
                    d.on = !d.on;
                }
            }),
            Message::MoveDevice(id, by) => self.edit(|s| {
                for t in s.tracks.iter_mut().chain(std::iter::once(&mut s.master)) {
                    edit::move_effect(&mut t.devices, id, by);
                }
            }),
            Message::DeviceParam(id, p, v) => {
                let Some((_, d)) = self.set.device(id) else { return Task::none() };
                let turned = d.params.get(p).is_some_and(|x| *x != v);
                // a delay that's in time with the song has a time of its own once that's turned
                let own = turned && d.kind == "delay" && p == 1 && crate::devices::instead(d, p).is_some();
                if own {
                    self.status = "The delay's time is its own now. “In time” puts it back with the song".into();
                } else if turned && let Some(why) = crate::devices::idle(d, p) {
                    self.status = why;
                }
                self.gesture(|s| {
                    if let Some(d) = s.device_mut(id)
                        && p < d.params.len()
                    {
                        d.params[p] = v;
                        if own {
                            (d.params[2], d.params[6]) = (v, 0.0);
                        }
                    }
                });
                if let Some((t, _)) = self.set.device(id) {
                    let tid = t.id;
                    self.write_auto(tid, Target::Device { device: id, param: p }, v);
                }
            }
            Message::Sidechain(id, label) => {
                let to = self.set.tracks.iter().find(|t| t.name == label).map(|t| t.id);
                self.edit(|s| {
                    if let Some(d) = s.device_mut(id) {
                        d.sidechain = to;
                    }
                });
            }
            Message::InstParam(track, id, v) => {
                let Some(t) = self.set.track(track) else { return Task::none() };
                // an effect that's been chosen starts out heard, and what moves something moves it
                for (id, v) in goes_with(&t.instrument, &id, v) {
                    let _ = self.update(Message::InstParam(track, id, v));
                }
                let Some(t) = self.set.track(track) else { return Task::none() };
                // turned, it's to be heard: what it needs to be is seen to first, in the same step
                let def = crate::params::index_of(&t.instrument, &id)
                    .map_or(0.0, |i| crate::params::instrument(&t.instrument)[i].def);
                if let Some((with, on, why)) = crate::params::needs(&t.instrument, &id)
                    && t.instrument.at(&id, def) != v
                {
                    let _ = self.update(Message::InstParam(track, with.into(), on));
                    self.status = why.into();
                } else if let Some(why) = crate::params::quiet(&t.instrument, &id)
                    && t.instrument.at(&id, def) != v
                {
                    self.status = why.into();
                }
                let Some(t) = self.set.track(track) else { return Task::none() };
                let index = crate::params::index_of(&t.instrument, &id);
                // the engine hears it now; the set takes it as one edit per gesture
                if let (Some(i), Some(p)) = (index, &mut self.player) {
                    p.send(Command::Value { track, index: i, value: v });
                }
                if self.gesture.is_none() {
                    self.gesture = Some(self.set.clone());
                }
                if let Some(t) = self.set.track_mut(track) {
                    t.instrument.set_value(&id, v);
                }
                // keep sync from remaking the engine: it already has the value
                if let Some(s) = self.sent.get_mut(&track) {
                    s.set_value(&id, v);
                }
                self.dirty = true;
                self.write_auto(track, Target::Instrument { id }, v);
            }
            Message::AllFx(on) => self.all_fx = on,
            Message::InstGroup(g) => self.inst_group = g,
            Message::ParamFilter(f) => self.filter = f,
            Message::Automate(track, target) => {
                let list = self.shown.entry(track).or_default();
                if !list.contains(&target) {
                    list.push(target.clone());
                }
                let _ = self.update(Message::SetView(View::Arrange));
                self.track = Some(track);
                let name = timeline::target_name(&self.set, track, &target);
                self.status =
                    format!("Click in the row under the track to draw a line: {name} follows it as the song plays");
                // under a track that's at the bottom, it'd be out of sight
                if let Some(y) = self.row_out_of_sight(|r| r.track == track && r.lane.as_ref() == Some(&target)) {
                    self.lanes_y = y;
                    return iced::widget::operation::scroll_to(
                        "lanes",
                        iced::widget::scrollable::AbsoluteOffset { x: 0.0, y },
                    );
                }
            }

            // clips
            Message::SelectClip(c) => {
                self.in_hand = None;
                self.selected = c.into_iter().collect();
                if let Some(c) = c
                    && let Some((t, _)) = self.set.clip(c)
                {
                    self.track = Some(t.id);
                    // what's open below is the one that's chosen: Loop it, and the rest there, would be
                    // for another clip than the one lit up
                    let below = self.panel && self.tab == Tab::Editor && self.open != Some(c);
                    // (one that's going round to be built up goes on: this one may only want muting)
                    if let Some(l) = self.clip_loops().map(|l| l.0).filter(|l| below && *l != c) {
                        let name = self.set.clip(l).map(|(_, c)| c.name.clone()).unwrap_or_default();
                        self.status = format!("{name} keeps going round. To work on this one, double-click it");
                    } else if below && !self.recording && !self.taking_square() {
                        return self.act(Message::OpenClip(c));
                    }
                }
            }
            Message::ToggleClip(c) => {
                if let Some(i) = self.selected.iter().position(|x| *x == c) {
                    self.selected.remove(i);
                } else {
                    self.selected.push(c);
                }
            }
            Message::SelectClips(ids) => self.selected = ids,
            Message::OpenClip(c) => {
                // (one of several chosen is opened with the rest behind it)
                if !self.selected.contains(&c) {
                    self.selected = vec![c];
                }
                self.know_twins(c);
                self.open = Some(c);
                self.notes.clear();
                self.tab = Tab::Editor;
                self.panel = true;
                if let Some((t, clip)) = self.set.clip(c) {
                    self.track = Some(t.id);
                    let low = t.name.to_lowercase().contains("bass") || t.instrument.label().starts_with("Bass");
                    let mut keys: Vec<u8> = clip.notes.iter().map(|n| n.key).collect();
                    if keys.is_empty() {
                        keys.extend(match t.instrument {
                            Instrument::Kit { .. } => [42, 42],
                            // (where a first line's shown, to be filled in)
                            _ if low => [36, 48],
                            _ => [62, 62],
                        });
                    }
                    self.top = roll::best_top(&keys, self.roll_rows());
                    self.warp_said();
                }
            }
            Message::CloseEditor => {
                self.open = None;
                self.notes.clear();
                self.step = None;
                self.tab = Tab::Devices;
            }
            Message::CreateClip { track, start } => {
                let (_, _, len) = time::bar_of(&self.set, start);
                let mut made = None;
                // two bars, or as long as what's going round, if that's shorter
                let (a, b) = (self.set.loop_start, self.set.loop_end);
                let round = (self.set.looping && (a - start).abs() < 1e-6).then_some(b - a);
                let long = round.filter(|r| *r >= 1.0).map_or(len * 2.0, |r| r.min(len * 2.0));
                // (the first thing in a song is what goes round, and not silence after it)
                let new = Set::default();
                let first = self.set.all_tracks().all(|t| t.clips.is_empty())
                    && round.is_some()
                    && (a, b) == (new.loop_start, new.loop_end);
                self.edit(|s| {
                    made = s.add_clip(track, start, long);
                    if first {
                        s.loop_end = start + long;
                    }
                });
                if let Some(c) = made {
                    return self.update(Message::OpenClip(c));
                }
            }
            Message::MoveClips { by, rows, copy } => {
                let order = self.order();
                let sel = self.selected.clone();
                let mut ids = vec![];
                let home = |s: &Set, id: u64| s.clip(id).map(|(t, c)| (t.id, c.audio.is_some()));
                let from: Vec<_> = sel.iter().filter_map(|id| home(&self.set, *id)).collect();
                let first =
                    |s: &Set, of: &[u64]| of.iter().filter_map(|c| s.clip(*c)).map(|(_, c)| c.start).reduce(f64::min);
                let was = first(&self.set, &sel);
                self.edit(|s| ids = edit::move_clips(s, &sel, by, rows, &order, copy));
                self.selected = ids;
                let to: Vec<_> = self.selected.iter().filter_map(|id| home(&self.set, *id)).collect();
                // (what's below is about the track the clip's on now)
                let gone = from.iter().zip(&to).find(|(a, _)| Some(a.0) == self.track).or(from.iter().zip(&to).next());
                if let Some((_, (t, _))) = gone.filter(|_| rows != 0) {
                    self.track = Some(*t);
                }
                let stayed = from.iter().zip(&to).find(|(a, b)| rows != 0 && a.0 == b.0);
                if let Some((_, (_, audio))) = stayed {
                    self.status = if *audio {
                        "Couldn't put it there: a recording goes on an audio track".into()
                    } else {
                        "Couldn't put it there: notes go on a synth, drum or piano track".into()
                    };
                } else {
                    // (what was in step with the bars, and isn't now, may not be meant to be)
                    let on = |b: f64| timeline::place(&self.set, b).1;
                    if let (Some(a), Some(b)) = (was, first(&self.set, &self.selected))
                        && on(a)
                        && !on(b)
                    {
                        let (said, _) = timeline::place(&self.set, b);
                        self.status =
                            format!("It starts at {said} now. To have it in step, drag it to the start of a bar");
                    }
                    self.say_if_stacked();
                }
                if self.open.is_some_and(|o| !self.selected.contains(&o) && self.set.clip(o).is_none()) {
                    self.open = None;
                }
            }
            Message::TrimClip { clip, start, length, left } => {
                let was = self.set.clip(clip).map(|(_, c)| c.length);
                self.edit(|s| {
                    for c in edit::alongside(s, clip) {
                        edit::trim(s, c, start, length);
                    }
                });
                if let Some(was) = was.filter(|_| !left) {
                    self.was_stretched(clip, was);
                }
            }
            // (what's marked in a recording is what's meant, not all of it)
            Message::DeleteSelected
                if self.tab == Tab::Editor
                    && self.panel
                    && self.open_clip().is_some_and(|(_, c)| self.marked_in(c).is_some()) =>
            {
                return self.update(Message::CutMarked(false));
            }
            Message::DeleteSelected => {
                if self.tab == Tab::Editor && self.panel && self.open.is_some() && !self.notes.is_empty() {
                    let (id, mut del) = (self.open.unwrap(), self.notes.clone());
                    del.sort();
                    self.edit(|s| {
                        if let Some(c) = s.clip_mut(id) {
                            for i in del.iter().rev() {
                                if *i < c.notes.len() {
                                    c.notes.remove(*i);
                                }
                            }
                        }
                    });
                    self.notes.clear();
                    return Task::none();
                }
                if self.in_notes() {
                    // pressed once more than there were notes: the clip isn't what was meant
                    self.status = "No note is chosen. To delete the clip, click it above first".into();
                    return Task::none();
                }
                let sel = self.selected.clone();
                if !sel.is_empty() {
                    let what = if sel.len() == 1 { "the clip".into() } else { format!("{} clips", sel.len()) };
                    let them = if sel.len() == 1 { "it" } else { "them" };
                    self.status = format!("Deleted {what}. Undo ({}) brings {them} back", tips::keys("Cmd+Z"));
                    self.edit(|s| {
                        for t in &mut s.tracks {
                            t.clips.retain(|c| !sel.contains(&c.id));
                        }
                    });
                    self.after_history();
                } else if let Some((id, _)) =
                    self.in_hand.filter(|(id, edits)| *edits == self.edits && self.track == Some(*id))
                {
                    let Some(t) = self.set.track(id) else { return Task::none() };
                    let bare = t.clips.is_empty()
                        && t.slots.is_empty()
                        && matches!(t.kind, Kind::Instrument | Kind::Audio | Kind::Group)
                        && self.set.children(id).next().is_none()
                        && self.set.layers(id).next().is_none();
                    if bare {
                        return self.act(Message::RemoveTrack(id));
                    }
                    // (a key pressed by mistake mustn't take away all that's on it)
                    self.status = match t.kind {
                        Kind::Master => "The master stays: the whole song goes through it".into(),
                        Kind::Instrument | Kind::Audio => {
                            format!(
                                "{} has music on it, so it's still here. To delete it, right-click its name",
                                t.name
                            )
                        }
                        _ => format!("Other tracks use {}. To delete it, right-click its name", t.name),
                    };
                } else {
                    self.status =
                        "Nothing's chosen. Click a clip first, or right-click a track's name to delete it".into();
                }
            }
            Message::Duplicate if self.on_notes() => {
                let (_, end) = self.notes_span();
                let from = self.notes_span().0;
                // after them, a whole number of beats on
                self.put_notes(self.picked_notes(from), from + (end - from - 1e-6).ceil().max(1.0));
            }
            Message::Copy | Message::Cut if self.on_notes() => {
                let from = self.notes_span().0;
                self.note_clipboard = (self.picked_notes(from), from);
                let cut = matches!(message, Message::Cut);
                let task = if cut { self.update(Message::DeleteSelected) } else { Task::none() };
                self.copied(self.note_clipboard.0.len(), "note", cut);
                return task;
            }
            Message::Copy | Message::Cut | Message::Duplicate if self.in_notes() => {
                self.status = format!("No notes are chosen. {} chooses them all", tips::keys("Cmd+A"));
            }
            Message::Copy | Message::Cut | Message::Duplicate | Message::Split | Message::ClipMute
                if self.selected.is_empty() =>
            {
                self.status = "No clip is chosen. Click one first".into();
            }
            Message::Duplicate => {
                let sel = self.selected.clone();
                let mut ids = vec![];
                self.edit(|s| ids = edit::duplicate(s, &sel));
                if !ids.is_empty() {
                    if self.open.is_some() && ids.len() == 1 {
                        self.open = Some(ids[0]);
                    }
                    self.selected = ids;
                    self.see_chosen();
                }
            }
            Message::EmptyBar(beat) => {
                let (bar, from, long) = crate::time::bar_of(&self.set, beat);
                let sel = self.selected.clone();
                if sel.is_empty() {
                    self.status = "Choose a clip first: that's what goes quiet for a bar".into();
                    return Task::none();
                }
                let mut left = vec![];
                let was = self.set.clone();
                self.edit(|s| left = sel.iter().flat_map(|c| edit::empty(s, *c, from, from + long)).collect());
                if self.set == was {
                    self.status = format!("There's nothing of it in bar {} to take out", bar + 1);
                    return Task::none();
                }
                self.selected = left;
                self.after_history();
                self.status = format!("Bar {} is empty there now, and what's after it stays where it was", bar + 1);
            }
            Message::Split | Message::SplitAt(_) => {
                let at = if let Message::SplitAt(b) = message { b } else { self.playhead };
                let sel = self.selected.clone();
                let mut made = vec![];
                self.edit(|s| {
                    for c in sel {
                        if let Some(id) = edit::split(s, c, at) {
                            made.push(id);
                        }
                    }
                });
                if made.is_empty() {
                    self.status =
                        "The playhead isn't over it. Click the ruler where you want the cut, then split".into();
                } else {
                    // (only what's after the cut: Delete straight away's for that, not for all of it)
                    self.selected = made;
                    self.status = "Cut in two. The part after the cut is chosen: drag it, or press Delete".into();
                }
            }
            Message::Join => {
                let sel = self.selected.clone();
                let mut kept = None;
                self.edit(|s| kept = edit::join(s, &sel));
                if let Some(k) = kept {
                    self.selected = vec![k];
                    self.after_history();
                } else {
                    let sound = |c: &u64| self.set.clip(*c).is_some_and(|(_, c)| c.audio.is_some());
                    self.status = if self.selected.iter().any(sound) {
                        "Only clips with notes in them can be joined, not recordings"
                    } else {
                        "To join clips, choose two or more on one track first: click one, then Shift-click the rest"
                    }
                    .into();
                }
            }
            Message::Copy | Message::Cut => {
                self.note_clipboard.0.clear();
                let order = self.order();
                let lo = self
                    .selected
                    .iter()
                    .filter_map(|c| self.set.clip(*c).map(|(_, c)| c.start))
                    .fold(f64::MAX, f64::min);
                let first_row = self
                    .selected
                    .iter()
                    .filter_map(|c| self.set.clip(*c).and_then(|(t, _)| order.iter().position(|x| *x == t.id)))
                    .min()
                    .unwrap_or(0);
                self.copied_from = match crate::time::bar_of(&self.set, lo + 1e-6).1 {
                    from if (from - lo).abs() < 1e-5 => Began::Bar,
                    _ if (lo - lo.round()).abs() < 1e-5 => Began::Beat,
                    _ => Began::Anywhere,
                };
                self.clipboard = self
                    .selected
                    .iter()
                    .filter_map(|c| self.set.clip(*c))
                    .map(|(t, c)| {
                        let row = order.iter().position(|x| *x == t.id).unwrap_or(0) as i32 - first_row as i32;
                        (row, Clip { start: c.start - lo, ..c.clone() })
                    })
                    .collect();
                let (cut, whole) = (matches!(message, Message::Cut), self.selected.clone());
                let task = if cut { self.update(Message::DeleteSelected) } else { Task::none() };
                // (a stretch marked in a recording is what goes, and that says so itself)
                if !cut || whole.iter().all(|c| self.set.clip(*c).is_none()) {
                    self.copied(self.clipboard.len(), "clip", cut);
                }
                return task;
            }
            Message::Paste if self.in_notes() && !self.note_clipboard.0.is_empty() => {
                let (notes, from) = self.note_clipboard.clone();
                let Some((_, c)) = self.open_clip() else { return Task::none() };
                let long = notes.iter().map(|n| n.start + n.length).fold(0.0, f64::max);
                let on_top = |at: f64| {
                    notes
                        .iter()
                        .any(|x| c.notes.iter().any(|n| x.key == n.key && (x.start + at - n.start).abs() < 1e-6))
                };
                // at the playhead (in whichever repeat that is); from anywhere else, back where they came
                // from; but never right on top of the ones that are there
                let over = (0.0..c.length).contains(&(self.playhead - c.start));
                let at = if over { c.content_at(self.playhead - c.start) } else { from };
                let at = if on_top(at) { from + (long - 1e-6).ceil().max(1.0) } else { at };
                self.put_notes(notes, at);
            }
            Message::Paste => {
                if self.clipboard.is_empty() {
                    self.status = "Nothing to paste. Copy a clip or some notes first".into();
                    return Task::none();
                }
                let order = self.order();
                if order.is_empty() {
                    self.status = "Couldn't paste it there: there are no tracks. Add one first".into();
                    return Task::none();
                }
                let base = self.track.and_then(|t| order.iter().position(|x| *x == t)).unwrap_or(0) as i32;
                let clips = self.clipboard.clone();
                let onto: Vec<u64> = clips
                    .iter()
                    .filter_map(|(row, _)| order.get((base + row).clamp(0, order.len() as i32 - 1) as usize).copied())
                    .collect();
                let at = self.in_step(&onto);
                let audio = clips.iter().any(|(_, c)| c.audio.is_some());
                let mut made = vec![];
                self.edit(|s| {
                    for (row, mut c) in clips {
                        let i = (base + row).clamp(0, order.len() as i32 - 1) as usize;
                        let Some(&tid) = order.get(i) else { continue };
                        c.start += at;
                        let fits = s.track(tid).is_some_and(|t| {
                            if c.audio.is_some() { t.kind == Kind::Audio } else { t.kind == Kind::Instrument }
                        });
                        if fits {
                            c.id = s.new_id();
                            made.push(c.id);
                            s.track_mut(tid).unwrap().clips.push(c);
                        }
                    }
                });
                if made.is_empty() {
                    self.status = if audio {
                        "Couldn't paste it there: a recording goes on an audio track. Click one first".into()
                    } else {
                        "Couldn't paste it there: notes go on a synth, drum or piano track. Click one first".into()
                    };
                    return Task::none();
                }
                self.selected = made;
                if (at - self.playhead).abs() > 1e-5 {
                    let bar = crate::time::bar_of(&self.set, at + 1e-6).0 + 1;
                    self.status = match self.copied_from {
                        Began::Bar => {
                            format!("It's at the start of bar {bar}, to be in step. Drag it to have it elsewhere")
                        }
                        _ => format!("It's on the beat, in bar {bar}. Drag it to have it elsewhere"),
                    };
                }
                self.say_if_stacked();
                // the next goes after it, not on top
                let ends = self.selected.iter().filter_map(|c| self.set.clip(*c)).map(|(_, c)| c.start + c.length);
                let end = ends.fold(at, f64::max);
                self.see_chosen();
                if !self.playing {
                    return self.update(Message::Seek(end));
                }
            }
            Message::ClipMute => {
                let sel = self.selected.clone();
                self.edit(|s| {
                    for id in sel {
                        if let Some(c) = s.clip_mut(id) {
                            c.mute = !c.mute;
                        }
                    }
                });
                let now: Vec<bool> = self.selected.iter().filter_map(|c| Some(self.set.clip(*c)?.1.mute)).collect();
                self.status = match (now.len(), now.iter().all(|m| *m)) {
                    (0, _) => "No clip is chosen. Click one first".into(),
                    (1, true) => "The clip is silent. The same again brings it back".into(),
                    (1, false) => "The clip is heard again".into(),
                    (n, true) => format!("{n} clips are silent. The same again brings them back"),
                    _ => "Those clips are changed over: silent or heard".into(),
                };
            }
            Message::ClipColor(col) => {
                let sel = self.selected.clone();
                self.edit(|s| {
                    for id in sel {
                        if let Some(c) = s.clip_mut(id) {
                            c.color = Some(col);
                        }
                    }
                });
            }
            Message::RenameClip(name) => {
                let Some(id) = self.open else { return Task::none() };
                self.gesture(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        c.name = name;
                    }
                });
            }
            Message::ClipBars(d) => {
                let Some(id) = self.open else { return Task::none() };
                let (_, _, bar) = time::bar_of(&self.set, self.set.clip(id).map(|(_, c)| c.start).unwrap_or(0.0));
                let was = self.set.clip(id).map_or(0.0, |(_, c)| c.length);
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        let by = d as f64 * bar;
                        match &mut c.looped {
                            // once round, longer; and on the timeline too if once round was all of it
                            Some(l) => {
                                let once = (c.length - (l.end - l.start)).abs() < 1e-6;
                                l.end = (l.end + by).max(l.start + bar);
                                if once {
                                    c.length = l.end - l.start;
                                }
                            }
                            None => c.length = (c.length + by).max(bar),
                        }
                    }
                });
                self.was_stretched(id, was);
            }
            Message::ClipLoop => {
                let clips =
                    if self.selected.is_empty() { self.open.into_iter().collect() } else { self.selected.clone() };
                let on = clips.iter().any(|c| self.set.clip(*c).is_some_and(|(_, c)| c.looped.is_none()));
                if clips.is_empty() {
                    self.status = "Choose a clip first".into();
                    return Task::none();
                }
                // (one that's been made longer goes round what there was, or it'd be round silence too)
                let long = |(c, _, now): &(u64, f64, f64)| {
                    self.set.clip(*c).is_some_and(|(_, x)| (x.length - now).abs() < 1e-6 && x.looped.is_none())
                };
                let fill = self.stretched.take().filter(|x| on && clips.contains(&x.0) && long(x));
                self.edit(|s| {
                    for c in &clips {
                        edit::set_looping(s, *c, on);
                    }
                    if let Some((c, once, _)) = fill
                        && let Some(l) = s.clip_mut(c).and_then(|c| c.looped.as_mut())
                    {
                        l.end = once;
                    }
                });
                if fill.is_some() {
                    self.status = "It repeats, to fill the new part. Drag its right edge to go on for longer".into();
                } else if on {
                    self.status = "It repeats: drag its right edge to go on for longer".into();
                }
            }
            Message::LoopPart(l) => {
                let Some(id) = self.open else { return Task::none() };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        let once = c.looped.is_some_and(|o| (c.length - (o.end - o.start)).abs() < 1e-6);
                        c.looped = Some(l);
                        if once {
                            c.length = l.end - l.start;
                        }
                    }
                });
            }
            Message::ClipGain(g) => self.audio_part(|p| p.gain = g, true),
            Message::ClipFadeIn(v) => self.audio_part(|p| p.fade_in = v, true),
            Message::ClipFadeOut(v) => self.audio_part(|p| p.fade_out = v, true),
            Message::ClipReverse => {
                if let Some(c) = self.open {
                    self.edit(|s| edit::turn(s, c));
                }
            }
            Message::ClipTranspose(t) => self.audio_part(|p| p.transpose = t, true),
            Message::ClipWarp => {
                let tempo = self.set.tempo;
                let Some((_, c)) = self.open_clip() else { return Task::none() };
                let Some(p) = &c.audio else { return Task::none() };
                let warp = if p.warp.is_some() { None } else { Some(tempo) };
                self.audio_part(|p| p.warp = warp, false);
                self.warp_said();
            }
            Message::WarpBpm(t) => match a_tempo(&t) {
                Some(b) => {
                    self.warp_text = format!("{b:.1}");
                    self.audio_part(|p| p.warp = Some(b), false);
                }
                None => self.status = NO_TEMPO.into(),
            },
            Message::ClipStretch(how) => self.audio_part(|p| p.stretch = how, false),
            Message::PinIn(at) => {
                let Some((_, c)) = self.open_clip() else { return Task::none() };
                let tempo = time::tempo_at(&self.set, c.start);
                self.audio_part(|p| edit::pin(p, at, tempo), false);
                self.warp_said();
                self.status = "Pinned. Drag it to the beat it belongs on".into();
            }
            Message::PinTo(i, beat) => self.audio_part(|p| edit::move_pin(p, i, beat), false),
            Message::PinOut(i) => self.audio_part(
                |p| {
                    if i < p.pins.len() {
                        p.pins.remove(i);
                    }
                    if p.pins.len() < 2 {
                        p.pins.clear();
                    }
                },
                false,
            ),
            Message::FindBeats => {
                let Some((_, c)) = self.open_clip() else { return Task::none() };
                let (id, bar) = (c.id, time::bar_of(&self.set, c.start).2.round() as usize);
                let sound = c.audio.as_ref().and_then(|p| self.pool.sounds.get(&p.sound)).cloned();
                let Some(sound) = sound else { return Task::none() };
                self.status = "Listening for its beats…".into();
                let rate = self.rate;
                return Task::perform(
                    async move {
                        let found = tokio::task::spawn_blocking(move || crate::tempo::follow(&sound.data, rate, bar));
                        found.await.unwrap_or_default()
                    },
                    move |b| Message::BeatsFound(id, b),
                );
            }
            Message::BeatsFound(id, found) => {
                let mut done = false;
                if let Some(b) = &found {
                    self.edit(|s| done = edit::pin_beats(s, id, b));
                }
                self.warp_said();
                self.status = if done {
                    "Found its beats, and put them on the song's. Drag a pin if one's off".into()
                } else {
                    "Couldn't hear a steady beat in it. Double-click its wave to pin moments yourself".into()
                };
            }
            Message::FollowClip => {
                let Some(id) = self.open else { return Task::none() };
                let mut done = false;
                self.edit(|s| done = edit::follow_clip(s, id));
                if done {
                    self.tempo = format!("{:.1}", self.set.tempo);
                    self.status = "The song's tempo follows the recording now".into();
                }
            }
            Message::Normalize => {
                let Some((_, c)) = self.open_clip() else { return Task::none() };
                let Some(p) = &c.audio else { return Task::none() };
                let Some(a) = self.pool.sounds.get(&p.sound) else { return Task::none() };
                let peak = a.data.iter().fold(0f32, |m, x| m.max(x.abs()));
                if peak > 1e-6 {
                    let g = -20.0 * peak.log10() - 0.3;
                    self.audio_part(|p| p.gain = g, false);
                }
            }

            // notes
            Message::SelectNotes(n) => self.notes = n,
            Message::ToggleNote(i) => {
                if let Some(k) = self.notes.iter().position(|x| *x == i) {
                    self.notes.remove(k);
                } else {
                    self.notes.push(i);
                }
            }
            Message::SelectAllNotes => {
                if let Some((_, c)) = self.open_clip() {
                    self.notes = (0..c.notes.len()).collect();
                }
            }
            Message::AddNote { key, start, length } => {
                let Some(id) = self.open else { return Task::none() };
                self.send_note(key, false);
                let mut index = None;
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        c.notes.push(Note { key, start, length, velocity: 0.8, ..Default::default() });
                        index = Some(c.notes.len() - 1);
                    }
                });
                self.notes = index.into_iter().collect();
            }
            Message::MoveNotes { keys, beats, copy } => {
                let Some(id) = self.open else { return Task::none() };
                let sel = self.notes.clone();
                let mut new = vec![];
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        let len = c.extent();
                        for &i in &sel {
                            let Some(n) = c.notes.get(i).cloned() else { continue };
                            let moved = Note {
                                key: (n.key as i32 + keys).clamp(0, 127) as u8,
                                start: (n.start + beats).clamp(0.0, (len - 0.01).max(0.0)),
                                ..n
                            };
                            if copy {
                                c.notes.push(moved);
                                new.push(c.notes.len() - 1);
                            } else {
                                c.notes[i] = moved;
                            }
                        }
                    }
                });
                if copy {
                    self.notes = new;
                }
                let hides = self.open_clip().is_some_and(|(_, c)| {
                    self.notes
                        .iter()
                        .filter_map(|i| Some((*i, c.notes.get(*i)?)))
                        .any(|(i, m)| c.notes.iter().enumerate().any(|(k, n)| k != i && same_place(n, m.key, m.start)))
                });
                if hides {
                    self.status =
                        format!("It's right on top of another note. Undo ({}) puts it back", tips::keys("Cmd+Z"));
                }
            }
            Message::ResizeNotes { index, length } => {
                let Some(id) = self.open else { return Task::none() };
                let sel = if self.notes.contains(&index) { self.notes.clone() } else { vec![index] };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        let d = length - c.notes.get(index).map(|n| n.length).unwrap_or(length);
                        for i in sel {
                            if let Some(n) = c.notes.get_mut(i) {
                                n.length = (n.length + d).max(1.0 / 128.0);
                            }
                        }
                    }
                });
            }
            Message::DeleteNote(index) => {
                let Some(id) = self.open else { return Task::none() };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id)
                        && index < c.notes.len()
                    {
                        c.notes.remove(index);
                    }
                });
                self.notes.clear();
            }
            Message::SetVelocity { index, value } => {
                let Some(id) = self.open else { return Task::none() };
                let sel = if self.notes.contains(&index) { self.notes.clone() } else { vec![index] };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        let d = value - c.notes.get(index).map(|n| n.velocity).unwrap_or(value);
                        for i in sel {
                            if let Some(n) = c.notes.get_mut(i) {
                                n.velocity = if i == index { value } else { (n.velocity + d).clamp(0.0, 1.0) };
                            }
                        }
                    }
                });
            }
            Message::Audition { key, on } => {
                self.send_note(key, on);
                if on && let Some(step) = self.step {
                    // step input: a note at the cursor, the cursor on a step
                    let g = self.grid.max(1.0 / 16.0);
                    let id = self.open;
                    self.edit(|s| {
                        if let Some(c) = id.and_then(|i| s.clip_mut(i))
                            && step < c.extent()
                        {
                            c.notes.push(Note { key, start: step, length: g, velocity: 0.8, ..Default::default() });
                        }
                    });
                    self.step = Some(step + g);
                }
            }
            Message::RollScroll(rows) => self.top = (self.top as i32 + rows).clamp(12, 127) as u8,
            Message::Under(u) => self.under = u,
            Message::Carry(target) => {
                let Some((t, c)) = self.open_clip() else { return Task::none() };
                let (id, i) = (c.id, c.carries.len());
                let (lo, hi, def) = timeline::range(&self.set, t.id, &target);
                let now = self.static_value(t.id, &target).unwrap_or(def);
                let rest = if hi > lo { ((now - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.0 };
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        // (ones nobody drew are only in the way)
                        c.carries.retain(|x| !x.points.is_empty());
                        c.carries.push(crate::model::Carried { target, rest, points: vec![] });
                    }
                });
                let n = self.open_clip().map_or(i, |(_, c)| c.carries.len() - 1);
                self.under = roll::Under::Carried(n);
            }
            Message::Together(id) => {
                let mut on = false;
                self.edit(|s| {
                    if let Some(t) = s.track_mut(id) {
                        t.together = !t.together;
                        on = t.together;
                    }
                });
                self.status = if on {
                    "Move, trim or cut one of its clips, and the ones alongside go with it".into()
                } else {
                    "Its tracks are edited one by one again".into()
                };
            }
            Message::ToAudio(id) => self.to_audio(id),
            Message::SplitChosen => {
                let sound = |id: &u64| self.set.clip(*id).is_some_and(|(_, c)| c.audio.is_some());
                match self.selected.iter().chain(&self.open).copied().find(sound) {
                    Some(id) => return self.update(Message::SplitParts(id)),
                    None => self.status = "Choose a clip of a recording first".into(),
                }
            }
            Message::SplitParts(id) => {
                let part = self.set.clip(id).and_then(|(_, c)| Some((c.name.clone(), c.audio.as_ref()?.sound)));
                let Some((name, sound)) = part.filter(|_| self.apart.is_none()) else { return Task::none() };
                let Some(a) = self.pool.sounds.get(&sound).cloned() else {
                    self.status = "That recording isn't loaded".into();
                    return Task::none();
                };
                let far = Arc::new(std::sync::atomic::AtomicU32::new(0));
                self.apart = Some(far.clone());
                self.status = "Taking it apart…".into();
                let (dir, rate) = (self.recordings_dir(), self.rate);
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            use std::sync::atomic::Ordering::Relaxed;
                            // (a word to stop is never written over)
                            let on = |x: f32| far.fetch_max((x * 1000.0) as u32, Relaxed) <= 1000;
                            let parts = crate::parts::split(&a.data, rate, on).ok_or("Stopped")?;
                            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                            let mut out = vec![];
                            for (x, part) in parts.into_iter().zip(crate::parts::NAMES) {
                                let path = crate::mine::free_path(&dir, &format!("{name} {}", part.to_lowercase()));
                                pool::write_wav24(&path, &x, rate as u32)?;
                                out.push((path, Arc::new(Audio::new(x))));
                            }
                            Ok(out)
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |r| Message::PartsMade(id, r),
                );
            }
            Message::PartsStop => {
                if let Some(a) = &self.apart {
                    a.store(u32::MAX, std::sync::atomic::Ordering::Relaxed);
                }
            }
            Message::PartsMade(id, made) => {
                self.apart = None;
                match made {
                    Ok(files) => self.lay_parts(id, files),
                    Err(e) if e == "Stopped" => self.status = e,
                    Err(e) => self.status = format!("Couldn't take it apart: {e}"),
                }
                return self.make_variants();
            }
            Message::DrawUnder(line) => {
                let Some(id) = self.open else { return Task::none() };
                let under = self.open_clip().map(|(_, c)| self.under_now(c)).unwrap_or_default();
                let sel = self.notes.clone();
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        edit::draw_under(c, under, &line, &sel);
                    }
                });
            }
            Message::WipeUnder { from, to } => {
                let Some(id) = self.open else { return Task::none() };
                let under = self.open_clip().map(|(_, c)| self.under_now(c)).unwrap_or_default();
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(id) {
                        edit::wipe_under(c, under, from, to);
                    }
                });
            }
            Message::Grid(g) => self.grid = g,
            Message::Quantize => {
                let all = |app: &App| app.open_clip().map(|(_, c)| c.notes.clone()).unwrap_or_default();
                let was = all(self);
                self.notes_op(|n, app| edit::quantize(n, app.0, 1.0, false));
                let now = all(self);
                let moved = now.iter().filter(|n| !was.contains(n)).count();
                self.status = match moved {
                    _ if was.is_empty() => "Open a clip with notes in it first".into(),
                    0 => "Those notes are on the grid already".into(),
                    1 => format!("Moved a note onto the grid. Undo ({}) puts it back", tips::keys("Cmd+Z")),
                    n => format!("Moved {n} notes onto the grid. Undo ({}) puts them back", tips::keys("Cmd+Z")),
                };
            }
            Message::Legato | Message::FitScale | Message::Humanize if !self.has_notes() => {
                self.status = "Open a clip with notes in it first".into();
            }
            Message::HowHard => {
                if !self.has_notes() {
                    self.status = "Open a clip with notes in it first".into();
                    return Task::none();
                }
                (self.tab, self.panel, self.under) = (Tab::Editor, true, roll::Under::Velocity);
                self.status = if self.on_drum_grid() {
                    "Pick “A loud one” below, then click a hit. Again, and it's as it was".into()
                } else {
                    "Each line at the bottom is how hard a note's played. Drag one up for louder, down for softer"
                        .into()
                };
            }
            Message::FindRecording => {
                let of = |t: &crate::model::Track| t.clips.iter().find(|c| c.audio.is_some()).map(|c| c.id);
                let mine = self.track.and_then(|t| self.set.track(t)).and_then(of);
                match mine.or_else(|| self.set.tracks.iter().find_map(of)) {
                    Some(c) => {
                        let task = self.update(Message::OpenClip(c));
                        self.status = "This is the recording: its fades, speed, pitch and more are below".into();
                        return task;
                    }
                    None => {
                        self.status =
                            "There are no recordings in this song yet. Record one, or drop a sound file here".into();
                    }
                }
            }
            Message::Legato => {
                let len = self.open_clip().map(|(_, c)| c.extent()).unwrap_or(4.0);
                self.notes_op(|n, _| edit::legato(n, len));
                self.status =
                    self.notes_said("lasts till the next now, with no gaps", "last till the next now, with no gaps");
            }
            Message::Transpose(_) if self.open_clip().is_none_or(|(_, c)| c.notes.is_empty()) => {
                self.status = "Open a clip with notes in it first".into();
            }
            Message::Transpose(k) => {
                let whole = self.notes.is_empty();
                let seen = self.notes_seen();
                self.notes_op(|n, _| {
                    for x in n {
                        x.key = (x.key as i32 + k).clamp(0, 127) as u8;
                    }
                });
                self.follow_notes(seen);
                if whole && self.open_clip().is_some_and(|(_, c)| !c.notes.is_empty()) {
                    let far = match k.abs() {
                        12 => "an octave".into(),
                        1 => "a semitone".into(),
                        n => format!("{n} semitones"),
                    };
                    let way = if k > 0 { "up" } else { "down" };
                    self.status = format!(
                        "Every note in the clip went {way} {far}. Undo ({}) puts them back",
                        tips::keys("Cmd+Z")
                    );
                }
            }
            Message::FadeOut => {
                if self.set.tracks.iter().all(|t| t.clips.is_empty()) {
                    self.status = "There's no song on the timeline to fade yet".into();
                    return Task::none();
                }
                let bars = edit::fade_out(&mut self.set.clone());
                self.edit(|s| {
                    edit::fade_out(s);
                });
                let said = format!(
                    "The last {bars} bars fade out: that's the line under Master. If the song gets longer, do this again"
                );
                let master = self.set.master.id;
                self.view = View::Arrange;
                self.track = Some(master);
                let task = self.update(Message::ShowLane(master, "Volume".into()));
                self.status = said;
                return task;
            }
            Message::ShowSong => match self.path.clone() {
                None => self.status = "This song hasn't been saved yet. Save asks you where to put it".into(),
                Some(p) => {
                    self.status = match show_file(&p) {
                        Ok(()) => format!("It's {}", p.display()),
                        Err(e) => format!("Couldn't open its folder: {e}"),
                    }
                }
            },
            Message::ShiftSong(by) => {
                let seen = self.notes_seen();
                let mut song = self.set.clone();
                if self.song_key().is_none() {
                    self.status = "There are no notes in the song to move yet".into();
                } else if !edit::shift_song(&mut song, by) {
                    let end = if by > 0 { "high" } else { "low" };
                    self.status = format!("Some of the song's as {end} as notes go");
                } else {
                    self.edit(|s| *s = song);
                    if let Some((root, _)) = &mut self.scale {
                        *root = (*root as i32 + by).rem_euclid(12) as u8;
                    }
                    self.follow_notes(seen);
                    let way = if by > 0 { "higher" } else { "lower" };
                    let key = self.song_key_name().map(|k| format!(", in {k}")).unwrap_or_default();
                    let but = if edit::left_behind_key(&self.set) {
                        (self.tab, self.panel) = (Tab::Song, true);
                        ". “Recordings too” moves your singing with it"
                    } else {
                        ""
                    };
                    self.status = format!("The whole song's a little {way} now{key}{but}");
                }
            }
            Message::ShiftSung => {
                self.edit(edit::shift_sung);
                self.status = "The recordings are in the song's key now, at the same speed".into();
            }
            Message::FitScale => {
                if let Some((root, i)) = self.key_now() {
                    let mask = roll::SCALES[i].1;
                    let was = self.set.clone();
                    self.notes_op(|n, _| edit::fit_scale(n, root, &mask));
                    let key = format!("{} {}", roll::NAMES[root as usize], roll::SCALES[i].0.to_lowercase());
                    self.status = if self.set == was {
                        format!("They're all in {key} already")
                    } else {
                        format!("What wasn't in {key} is now. Undo ({}) puts it back", tips::keys("Cmd+Z"))
                    };
                } else {
                    self.status = "Choose a key first: where it says Any notes, above them".into();
                }
            }
            Message::Humanize => {
                self.notes_op(|n, _| edit::humanize(n, 0.02, 0.08));
                self.status = self.notes_said(
                    "is a touch looser now, as if played by hand",
                    "are a touch looser now, as if played by hand",
                );
            }
            Message::Chord(name) => {
                let Some(iv) = roll::CHORDS.iter().find(|(n, _)| *n == name).map(|(_, i)| *i) else {
                    return Task::none();
                };
                self.notes_made(|n, _| edit::chordify(n, iv));
            }
            Message::OtherChords => {
                if self.chord_in_hand().is_none() {
                    self.status = "Click a note of the chord in its clip first, then ask for this again".into();
                    return Task::none();
                }
                let of = guide::MenuOf::Notes(Some(guide::Tool::Swap));
                self.menu = Some(guide::Menu { at: pointer(), of });
            }
            Message::SwapChord(root, minor) => {
                let Some((of, _)) = self.chord_in_hand() else { return Task::none() };
                let Some((t, c)) = self.open_clip() else { return Task::none() };
                let (track, clip) = (t.id, c.id);
                let keys: Vec<u8> = of.iter().map(|i| c.notes[*i].key).collect();
                // (each is tried in place of what was there first, so they don't wander off)
                let first = self.swapped.take().filter(|s| s.1 == keys).map_or(keys, |s| s.0);
                let to = crate::chords::instead(&first, root, minor);
                self.swapped = Some((first, to.clone()));
                let seen = self.notes_seen();
                self.edit(|s| {
                    if let Some(c) = s.clip_mut(clip) {
                        of.iter().zip(&to).for_each(|(i, k)| c.notes[*i].key = *k);
                    }
                });
                self.notes = of;
                self.follow_notes(seen);
                self.sound_chord(track, &to);
                self.status = format!("It's {} now", chord_name(root, minor));
            }
            Message::ScaleRoot(r) => {
                if let Some(i) =
                    ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"].iter().position(|n| *n == r)
                {
                    self.scale = Some((i as u8, self.scale.map(|s| s.1).unwrap_or(0)));
                }
            }
            Message::ScaleKind(k) => {
                // (one like the song's starts on the note the song's does)
                let song = self.song_key();
                let kind = roll::SCALES.iter().position(|(n, _)| *n == k);
                self.scale = kind.map(|i| {
                    let relative = song.map(|(root, own)| match (own, i) {
                        (0, 1) => (root + 9) % 12,
                        (1, 0) => (root + 3) % 12,
                        _ => root,
                    });
                    (self.scale.map(|s| s.0).or(relative).unwrap_or(0), i)
                });
                self.any_notes = k == "Any notes";
            }
            Message::StepInput => {
                if self.step.is_none() && self.open_clip().is_none() {
                    self.status = "Open a clip first: that's where the notes go".into();
                    return Task::none();
                }
                self.step = if self.step.is_some() { None } else { Some(0.0) };
                self.status = if self.step.is_some() {
                    "Play a key and its note goes in, then the line moves on for the next. The same again stops".into()
                } else {
                    "Keys only play again now".into()
                };
            }

            // view
            Message::Zoom { factor, anchor } => {
                let z = (self.zoom * factor).clamp(2.0, 400.0);
                let x = (anchor - self.scroll) * self.zoom as f64;
                self.zoom = z;
                self.scroll = (anchor - x / z as f64).max(0.0);
            }
            Message::Scroll(d) => self.scroll = (self.scroll + d).max(0.0),
            Message::SetView(v) => {
                let new = self.view != v;
                if new && self.off_stage.take() == Some(true) {
                    self.panel = true;
                }
                match (self.view == View::Studio, v == View::Studio) {
                    (true, false) => self.leave_studio(),
                    (false, true) => self.enter_studio(),
                    _ => {}
                }
                self.view = v;
                // (in a short window there isn't room for the panel as well as something to play with)
                if new && v == View::Stage && self.size.1 < 800.0 {
                    self.off_stage = Some(self.panel);
                    self.panel = false;
                }
                if v == View::Stage && self.xy == (None, None) {
                    self.xy = self.pad_to_start();
                }
                if new {
                    return self.show_chosen();
                }
            }
            Message::SetTab(t) => {
                if (t, self.tab, self.panel) == (Tab::Setup, Tab::Setup, true) && self.output.is_none() {
                    // (that's what "No sound. Fix it" comes to, and it's here that it's fixed)
                    return self.update(Message::AudioLook);
                }
                if t == Tab::Browse && !(self.tab == t && self.panel) {
                    self.sort_tunes(false);
                }
                self.tab = t;
                self.panel = true;
                // (one that's chosen is the one that's meant)
                if t == Tab::Editor && self.open_clip().is_none() && !self.recording {
                    let chosen = self.selected.iter().copied().find(|c| self.set.clip(*c).is_some());
                    if let Some(c) = chosen {
                        return self.update(Message::OpenClip(c));
                    }
                }
            }
            Message::TogglePanel => self.panel = !self.panel,

            // history and files
            Message::Undo => {
                self.step_done();
                let what = with(self.history.names().next(), self.history.done_to().next());
                self.status = match what.as_deref() {
                    None => "Nothing to undo".into(),
                    Some("") => format!("Undone. Redo ({}) does it again", tips::keys("Shift+Cmd+Z")),
                    Some(w) => format!("Undone: {w}. Redo ({}) does it again", tips::keys("Shift+Cmd+Z")),
                };
                if let Some(s) = self.history.undo(&self.to_keep(self.set.clone())) {
                    let seen = self.notes_seen();
                    self.set = s;
                    self.dirty = true;
                    self.after_history();
                    self.follow_notes(seen);
                    if self.history.undid_to(&mut self.path) {
                        return self.back_in_song();
                    }
                }
            }
            Message::Redo => {
                self.step_done();
                let what = with(self.history.redo_names().next(), self.history.redo_to().next());
                self.status = match what.as_deref() {
                    None => "Nothing to redo".into(),
                    Some("") => "Done again".into(),
                    Some(w) => format!("Done again: {w}"),
                };
                if let Some(s) = self.history.redo(&self.to_keep(self.set.clone())) {
                    let seen = self.notes_seen();
                    self.set = s;
                    self.dirty = true;
                    self.after_history();
                    self.follow_notes(seen);
                    if self.history.redid_to(&mut self.path) {
                        return self.back_in_song();
                    }
                }
            }
            Message::New => {
                // (there's nothing to bring back if the last had nothing in it)
                let had = self.set != Set::default();
                self.swap_song(Set::default(), None);
                self.home = false;
                self.status = if had {
                    format!("A new song. Undo ({}) brings the last one back", tips::keys("Cmd+Z"))
                } else {
                    "A new song. Choose what to start with".into()
                };
                self.dirty = false;
                self.shown.clear();
                self.after_history();
            }
            Message::Open => {
                return Task::perform(
                    async {
                        let all = ["prismo", "json", "wish", "als", "dawproject"];
                        let f =
                            rfd::AsyncFileDialog::new().add_filter("Projects and scripts", &all).pick_file().await?;
                        Some(f.path().to_path_buf())
                    },
                    |p| p.map_or(Message::Opened(None), Message::OpenPath),
                );
            }
            Message::Opened(Some((path, text))) => match Set::from_json(&text) {
                Ok(s) => {
                    remember(&path);
                    let had = self.dirty;
                    let when = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
                    let backup = backup_of(&path);
                    self.newer = (when(&backup) > when(&path)).then_some(backup);
                    self.home = false;
                    self.swap_song(s, Some(path));
                    self.dirty = false;
                    self.shown.clear();
                    self.pool.sounds.clear();
                    self.pool.variants.clear();
                    self.after_history();
                    self.show_start();
                    self.status = if had {
                        format!("Opened. Undo ({}) brings back what you had", tips::keys("Cmd+Z"))
                    } else {
                        "Opened".into()
                    };
                    return self.load_sounds();
                }
                Err(e) => self.status = format!("Couldn't open it: {e}"),
            },
            Message::Opened(None) => {}
            Message::WishOpen => {
                return Task::perform(
                    async {
                        let f = rfd::AsyncFileDialog::new().add_filter("Wish", &["wish"]).pick_file().await?;
                        Some(f.path().to_path_buf())
                    },
                    |p| p.map_or(Message::Opened(None), Message::WishFile),
                );
            }
            Message::WishFile(p) => match std::fs::read_to_string(&p) {
                Ok(src) => {
                    let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    // from the start screen, it's a project of its own
                    if self.home {
                        self.home = false;
                        let name = name.clone();
                        self.swap_song(Set { name, script: src.clone(), ..Set::default() }, None);
                        self.shown.clear();
                        self.after_history();
                    }
                    let _ = self.update(Message::UseScript(src));
                    self.panel = true;
                    self.dirty = true;
                    self.status = format!("{name} is in the Wish tab: Run plays it");
                }
                Err(e) => self.status = format!("Couldn't open it: {e}"),
            },
            Message::Save => match self.path.clone() {
                Some(p) => self.write(p),
                None => return self.update(Message::SaveAs),
            },
            Message::SaveAs => {
                let name = format!("{}.prismo", file_safe(&self.set.name));
                return Task::perform(
                    async move {
                        rfd::AsyncFileDialog::new()
                            .set_file_name(name)
                            .add_filter("Prismo project", &["prismo"])
                            .save_file()
                            .await
                            .map(|f| f.path().to_path_buf())
                    },
                    Message::Saved,
                );
            }
            Message::Saved(Some(p)) => {
                self.write(project_path(p));
                return self.close_if_saved();
            }
            // (no file was chosen: whatever it was for is off)
            Message::Saved(None) => (self.closing, self.leaving) = (None, None),
            Message::Close(Close::Ask) => {
                self.leaving = None;
                if self.recording {
                    self.finish_recording();
                    self.recording = false;
                    self.launcher.began = None;
                }
                if !self.dirty {
                    return self.close_now();
                }
                self.closing = Some(false);
            }
            Message::Close(Close::Stay) => (self.closing, self.leaving) = (None, None),
            Message::Close(Close::Save) => {
                self.closing = Some(true);
                let save = self.update(Message::Save);
                return Task::batch([save, self.close_if_saved()]);
            }
            Message::Close(Close::Lose) => {
                // (one that was never saved is kept aside even so, in case that was a slip)
                match self.path.clone() {
                    Some(p) => drop_backup(&backup_of(&p)),
                    None => {
                        let _ = self.update(Message::Autosave);
                        // (set aside: it wasn't lost, so it isn't what's shown first next time)
                        if self.kept && !matches!(self.leaving.as_deref(), Some(Message::RestoreAutosave)) {
                            let _ = std::fs::rename(backup_of_new(), backup_before());
                            self.kept = false;
                        }
                    }
                }
                return self.close_now();
            }
            Message::Newer(false) => self.newer = None,
            Message::Newer(true) => {
                let Some(p) = self.newer.take() else { return Task::none() };
                match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| Set::from_json(&t)) {
                    Ok(s) => {
                        self.edit(|x| *x = s);
                        self.dirty = true;
                        self.after_history();
                        self.status = "That's how it was last. Save to keep it, or Undo to go back".into();
                        return self.load_sounds();
                    }
                    Err(e) => self.status = format!("Couldn't open the backup: {e}"),
                }
            }
            Message::Bounce => {
                return self.update(Message::ExportOpen);
            }
            Message::BounceWav => {
                self.capture_states();
                let set = self.set.clone();
                let pool = self.pool.clone();
                let name = format!("{}.wav", file_safe(&self.set.name));
                return Task::perform(
                    async move {
                        let f = rfd::AsyncFileDialog::new()
                            .set_file_name(name)
                            .add_filter("WAV", &["wav"])
                            .save_file()
                            .await;
                        let Some(f) = f else { return Err(String::new()) };
                        let path = f.path().to_path_buf();
                        tokio::task::spawn_blocking(move || {
                            let mut a = audio::bounce(&set, &pool, 48000.0, crate::export::RINGS);
                            crate::export::end(&mut [&mut a], 48000.0, crate::export::RINGS);
                            pool::write_wav(&path, &a, 48000)?;
                            Ok((path, false))
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    Message::Bounced,
                );
            }
            Message::Bounced(Ok((p, loud))) => {
                self.made_file("Exported", p);
                if loud && let Some(m) = &mut self.made {
                    m.0 += ". It's too loud, and may crackle: turn Master down, and export it again";
                    self.status = m.0.clone();
                }
            }
            Message::ShowMade => {
                if let Some((_, p)) = &self.made
                    && let Err(e) = show_file(p)
                {
                    self.status = format!("Couldn't open its folder: {e}");
                }
            }
            Message::Bounced(Err(e)) => {
                if !e.is_empty() {
                    self.status = format!("Couldn't export it: {e}");
                }
            }
            Message::ExportStems => {
                let plays = |t: &&crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
                if self.set.tracks.iter().filter(plays).all(|t| t.mute) {
                    self.status = "There's nothing to export: every track is muted".into();
                    return Task::none();
                }
                return Task::perform(
                    async move { rfd::AsyncFileDialog::new().pick_folder().await.map(|d| d.path().to_path_buf()) },
                    Message::StemsTo,
                );
            }
            Message::StemsTo(None) => {}
            Message::StemsTo(Some(dir)) => {
                self.export = None;
                self.capture_states();
                let set = self.set.clone();
                let pool = self.pool.clone();
                self.status = "Exporting each track…".into();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let mut stems = audio::stems(&set, &pool, 48000.0, crate::export::RINGS);
                            let mut all: Vec<_> = stems.iter_mut().map(|s| &mut s.1).collect();
                            crate::export::end(&mut all, 48000.0, crate::export::RINGS);
                            let down = audio::fit(&mut stems);
                            let ids: Vec<u64> = stems.iter().map(|s| s.0).collect();
                            for ((_, a), name) in stems.iter().zip(stem_names(&set, &ids)) {
                                pool::write_wav24(&dir.join(name), a, 48000)?;
                            }
                            Ok((dir, stems.len(), down))
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    Message::StemsDone,
                );
            }
            Message::StemsDone(Ok((dir, n, down))) => {
                let what = if n == 1 { "Exported a track".into() } else { format!("Exported {n} tracks") };
                self.made_file(&what, dir);
                let mut more = String::new();
                if let Some(by) = down {
                    more += &format!(". One was too loud, so they're all {by:.1} dB quieter, and still fit together");
                }
                if self.set.master.devices.iter().any(|d| d.on) {
                    more += ". They're without the effects on Master";
                }
                if self.set.tracks.iter().any(|t| t.mute && !t.clips.is_empty()) {
                    more += ". Muted tracks were left out";
                }
                if let Some(m) = &mut self.made {
                    m.0 += &more;
                    self.status = m.0.clone();
                }
            }
            Message::StemsDone(Err(e)) => {
                if !e.is_empty() {
                    self.status = format!("Couldn't export the tracks: {e}");
                }
            }
            Message::ExportProject => {
                self.capture_states();
                let set = self.set.clone();
                let base = self.path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf));
                let name = format!("{}.dawproject", file_safe(&self.set.name));
                return Task::perform(
                    async move {
                        let f = rfd::AsyncFileDialog::new()
                            .set_file_name(name)
                            .add_filter("DAWproject", &["dawproject"])
                            .save_file()
                            .await
                            .ok_or_else(String::new)?;
                        let bytes = crate::dawproject::export(&set, base.as_deref())?;
                        std::fs::write(f.path(), bytes).map_err(|e| e.to_string())?;
                        Ok(f.path().to_path_buf())
                    },
                    Message::ExportedProject,
                );
            }
            Message::ExportedProject(Ok(p)) => self.made_file("Saved a copy", p),
            Message::ExportedProject(Err(e)) => {
                if !e.is_empty() {
                    self.status = format!("Couldn't save it: {e}");
                }
            }
            Message::ImportProject => {
                return Task::perform(
                    async {
                        let f = rfd::AsyncFileDialog::new()
                            .add_filter("Ableton Live set or DAWproject", &["als", "dawproject"])
                            .pick_file()
                            .await?;
                        Some(bring_in(f.path()))
                    },
                    Message::ImportedProject,
                );
            }
            Message::CameRead => self.came = None,
            Message::ImportedProject(Some(Ok((mut s, left)))) => {
                edit::tidy(&mut s);
                self.home = false;
                self.came = crate::als::left_words(&left);
                self.swap_song(s, None);
                self.dirty = true;
                self.shown.clear();
                self.pool.sounds.clear();
                self.pool.variants.clear();
                self.after_history();
                self.show_start();
                self.status = "Opened. Save keeps it as a Prismo project; the original stays as it was".into();
                return self.load_sounds();
            }
            Message::ImportedProject(Some(Err(e))) => self.status = format!("Couldn't open it: {e}"),
            Message::ImportedProject(None) => {}
            Message::ExportMidi => {
                let bytes = crate::midi::export(&self.set);
                let name = format!("{}.mid", file_safe(&self.set.name));
                return Task::perform(
                    async move {
                        let f = rfd::AsyncFileDialog::new()
                            .set_file_name(name)
                            .add_filter("MIDI", &["mid"])
                            .save_file()
                            .await;
                        match f {
                            Some(f) => std::fs::write(f.path(), bytes)
                                .map(|_| (f.path().to_path_buf(), false))
                                .map_err(|e| e.to_string()),
                            None => Err(String::new()),
                        }
                    },
                    Message::Bounced,
                );
            }
            Message::ImportMidi => {
                return Task::perform(
                    async {
                        let f = rfd::AsyncFileDialog::new().add_filter("MIDI", &["mid", "midi"]).pick_file().await?;
                        std::fs::read(f.path()).ok()
                    },
                    Message::MidiFile,
                );
            }
            Message::MidiFile(Some(bytes)) => match crate::midi::import(&bytes) {
                Ok(imp) => {
                    let at = self.playhead;
                    let mut made = vec![];
                    let bare = self.set.tracks.iter().all(|t| t.clips.is_empty());
                    self.edit(|s| {
                        made = crate::midi::add_to(s, &imp, at);
                        // (all there is goes round, and not some silence after it, or only its start)
                        let bar = time::bar_of(s, 0.0).2;
                        let end =
                            s.tracks.iter().flat_map(|t| &t.clips).map(|c| c.start + c.length).fold(0.0, f64::max);
                        if bare && s.looping && end > 0.0 {
                            (s.loop_start, s.loop_end) = (0.0, (end / bar - 1e-6).ceil() * bar);
                        }
                    });
                    self.after_history();
                    self.track = made.first().copied().or(self.track);
                    self.status = match made.len() {
                        0 => "There are no notes in that file".into(),
                        1 => "Its notes are on a track of their own. Press Play to hear them, or pick another sound for it".into(),
                        n => format!("Its notes are on {n} tracks. Press Play to hear them, or pick other sounds for them"),
                    };
                }
                Err(e) => self.status = format!("Couldn't read it: {e}"),
            },
            Message::MidiFile(None) => {}
            Message::ImportAudio => {
                let rate = self.rate;
                return Task::perform(
                    async move {
                        let files = rfd::AsyncFileDialog::new()
                            .add_filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg"])
                            .pick_files()
                            .await
                            .unwrap_or_default();
                        let paths: Vec<PathBuf> = files.iter().map(|f| f.path().to_path_buf()).collect();
                        tokio::task::spawn_blocking(move || {
                            paths
                                .into_iter()
                                .map(|p| {
                                    let a = pool::load(&p, rate).map(Arc::new);
                                    (p, a)
                                })
                                .collect()
                        })
                        .await
                        .unwrap_or_default()
                    },
                    Message::AudioLoaded,
                );
            }
            Message::AudioLoaded(files) => {
                self.add_audio_files(files);
                return self.make_variants();
            }
            Message::SoundsLoaded(list) => {
                for (id, a) in list {
                    if let Ok(a) = a {
                        self.pool.sounds.insert(id, a);
                    }
                }
                self.send_pool();
                return Task::batch([self.make_variants(), self.see_whats_lost()]);
            }
            Message::FindLost => {
                let want = self.lost.clone();
                return Task::perform(
                    async move {
                        let dir = rfd::AsyncFileDialog::new().pick_folder().await?.path().to_path_buf();
                        tokio::task::spawn_blocking(move || crate::lost::look(&dir, &want).into_iter().collect())
                            .await
                            .ok()
                    },
                    |found| found.map_or(Message::CloseMenu, |f| Message::LostFound(f, true)),
                );
            }
            Message::LostFound(found, asked) => return self.found_lost(found, asked),
            Message::LostLater => self.lost_shown = false,
            Message::VariantsMade(list) => {
                for (v, a) in list {
                    self.making.remove(&v);
                    self.pool.variants.insert(v, a);
                }
                self.send_pool();
            }
            Message::Collect => {
                let Some(path) = self.path.clone() else {
                    self.status = "Save the project first, then collect".into();
                    return Task::none();
                };
                let dir = path.parent().map(|p| p.join("Samples")).unwrap_or_else(|| PathBuf::from("Samples"));
                let _ = std::fs::create_dir_all(&dir);
                let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
                let (mut moved, mut left) = (0, 0);
                let sounds = self.set.sounds.clone();
                let mut new_paths = vec![];
                for s in &sounds {
                    let src = resolve(&base, &s.path);
                    // (one that can't be read stays where it's said to be: it may turn up)
                    match crate::lost::bring(&src, &dir) {
                        Ok((to, copied)) => {
                            moved += copied as usize;
                            let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
                            new_paths.push((s.id, format!("Samples/{name}")));
                        }
                        Err(_) => left += 1,
                    }
                }
                let mut keys = vec![];
                for t in &self.set.tracks {
                    if let Instrument::Sampler { sample: Some(r), .. } = &t.instrument {
                        for (i, src) in r.files().into_iter().map(PathBuf::from).enumerate() {
                            if src.parent() == Some(dir.as_path()) {
                                continue;
                            }
                            let stem = src.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            let dst = crate::mine::free_path(&dir, &stem);
                            if std::fs::copy(&src, &dst).is_ok() {
                                moved += 1;
                                keys.push((t.id, i, dst.to_string_lossy().into_owned()));
                            }
                        }
                    }
                }
                self.edit(|x| {
                    for (id, i, p) in keys {
                        if let Some(Instrument::Sampler { sample: Some(r), .. }) =
                            x.track_mut(id).map(|t| &mut t.instrument)
                        {
                            if let Some(f) = r.files_mut().into_iter().nth(i) {
                                *f = p;
                            }
                        }
                    }
                    for (id, p) in new_paths {
                        if let Some(s) = x.sounds.iter_mut().find(|s| s.id == id) {
                            s.path = p;
                        }
                    }
                });
                self.write(path);
                self.status = match left {
                    0 => format!("Saved, with {moved} sounds copied into Samples beside it"),
                    n => format!("Saved, but {n} of its sounds couldn't be found to copy"),
                };
            }
            Message::BackUp if self.last_save.elapsed() > Duration::from_secs(60) => {
                self.last_save = Instant::now();
                return self.act(Message::Autosave);
            }
            Message::BackUp => self.back_up(),
            Message::Autosave => {
                // (never over the one that's about to be brought back)
                if self.dirty && !matches!(self.leaving.as_deref(), Some(Message::RestoreAutosave)) {
                    self.capture_states();
                    let p = self.backup();
                    let _busy = BACKING_UP.lock().unwrap_or_else(|e| e.into_inner());
                    if write_whole(&p, &self.to_keep(self.set.clone()).to_json()).is_ok() {
                        self.last_save = Instant::now();
                        self.backed = Some(self.set.clone());
                    }
                }
            }

            // MIDI input
            Message::GridPress(c) => self.grid_press(c),
            Message::GridRelease => self.grid_release(),
            Message::GridScene(r) => self.grid_scene(r),
            Message::GridStop(t) => self.grid_stop(t),
            Message::GridSong => {
                self.send(Command::Grid(audio::Grid::Song));
                self.status = "Every track plays the song again".into();
            }
            Message::GridChoose(t, r) => self.grid_choose(t, r),
            Message::GridAdd(t, r) => self.grid_add(t, r),
            Message::GridTake(t, r) => self.take_into(t, r, false),
            Message::GridMove { clip, track, row, copy } => self.grid_move(clip, track, row, copy),
            Message::GridWait(w) => self.edit(|s| s.wait = w),
            Message::Launching(c, l) => self.edit(|s| {
                if let Some(x) = s.slot_mut(c) {
                    x.launch = l;
                }
            }),
            Message::GridFromSong => self.grid_from_song(),
            Message::ClipToGrid(c) => self.clip_to_grid(c),
            Message::GridToSong(c) => self.grid_to_song(c),
            Message::AddScene => self.edit(|s| {
                s.add_scene();
            }),
            Message::SceneRename(s) => return self.grid_rename(s),
            Message::SceneName(id, n) => self.gesture(|s| {
                if let Some(x) = s.scenes.iter_mut().find(|x| x.id == id) {
                    x.name = n;
                }
            }),
            Message::SceneDelete(r) => self.edit(|s| {
                if r < s.scenes.len() {
                    let id = s.scenes.remove(r).id;
                    for t in &mut s.tracks {
                        t.slots.retain(|x| x.scene != id);
                    }
                }
            }),
            Message::KeepPlayed => self.keep_played(),
            Message::AddLayer(of) => {
                // (a layer's button adds beside it, not onto it)
                let of = self.set.source(of).map_or(of, |s| s.id);
                let Some(t) = self.set.track(of) else { return Task::none() };
                if t.kind != Kind::Instrument {
                    self.status =
                        "A layer plays the same notes as another track, so it goes on a synth, drum or piano".into();
                    return Task::none();
                }
                let name = format!("{} layer {}", t.name, self.set.layers(of).count() + 1);
                let mut made = None;
                let hears = crate::model::Hears::all_of(of);
                self.edit(|s| made = s.add_layer(of, &name, Instrument::prism(Some("Pluck")), hears));
                self.track = made.or(self.track);
                self.status = "It plays whatever the track above plays. Pick its sound here".into();
                self.panel = true;
                self.tab = Tab::Devices;
            }
            Message::DrumMenu(key) => {
                let kit =
                    |t: &&crate::model::Track| matches!(t.instrument, Instrument::Kit { .. }) && t.hears.is_none();
                let open = self.open_clip().map(|(t, _)| t).filter(kit);
                let here = open.or_else(|| self.track.and_then(|t| self.set.track(t)).filter(kit));
                let Some(t) = here.or_else(|| self.set.tracks.iter().find(|t| kit(t) && t.kind == Kind::Instrument))
                else {
                    self.status = "There's no drum kit in this song yet. Add Drums first".into();
                    return Task::none();
                };
                self.menu = Some(guide::Menu { at: pointer(), of: guide::MenuOf::Drum(t.id, key) });
            }
            Message::DrumFrom(track, key, from) => {
                use crate::drums;
                let Some(t) = self.set.track(track) else { return Task::none() };
                let (from, own) = (from.as_deref(), drums::kit_name(&t.instrument).map(str::to_string));
                let (Some(pre), Some(name)) = (drums::prefix(key), drums::name(key)) else { return Task::none() };
                let layer = self.drum_layer(track, key);
                // (one that's settings takes on others; a recording can't be, so it's played beside the kit)
                let beside = from != own.as_deref() && (drums::recorded(from) || drums::recorded(own.as_deref()));
                let new = if from == own.as_deref() { vec![] } else { drums::as_in(&t.instrument, key, from) };
                self.edit(|s| {
                    if beside {
                        let hears = crate::model::Hears {
                            low: key,
                            high: key,
                            instead: true,
                            ..crate::model::Hears::all_of(track)
                        };
                        let id = layer.or_else(|| s.add_layer(track, name, drums::kit(from), hears));
                        if let Some(l) = id.and_then(|l| s.track_mut(l)) {
                            (l.instrument, l.hears, l.mine) = (drums::kit(from), Some(hears), None);
                            l.name = name.into();
                        }
                        return;
                    }
                    s.tracks.retain(|x| Some(x.id) != layer);
                    if let Some(t) = s.track_mut(track) {
                        t.instrument.values_mut().retain(|v| !v.0.starts_with(&pre));
                        new.iter().for_each(|(id, v)| t.instrument.set_value(id, *v));
                    }
                });
                self.after_history();
                self.sound_note(track, key);
                self.status = match from {
                    _ if from == own.as_deref() => format!("{name} is the kit's own again"),
                    Some(k) => format!("{name} is from the kit {k} now. The other drums are as they were"),
                    None => format!("{name} is from the plain kit now. The other drums are as they were"),
                };
            }
            Message::PadSound(key) => {
                let Some(t) = self.open_clip().map(|(t, _)| t.id).or(self.track) else { return Task::none() };
                if let Some(l) = self.set.layers(t).find(|l| l.hears.is_some_and(|h| h.instead && h.low == key)) {
                    // it has one already: go to that
                    self.track = Some(l.id);
                } else {
                    let pad = crate::instrument::kit_pads().iter().find(|p| p.0 == key).map(|p| p.1.clone());
                    let name = pad.unwrap_or_else(|| roll::key_name(key));
                    let transpose = 60 - key as i8;
                    let hears = crate::model::Hears {
                        low: key,
                        high: key,
                        transpose,
                        instead: true,
                        ..crate::model::Hears::all_of(t)
                    };
                    let mut made = None;
                    self.edit(|s| made = s.add_layer(t, &name, Instrument::prism(Some("Pluck")), hears));
                    self.track = made.or(self.track);
                }
                self.status =
                    "This plays instead of that drum now. Pick any sound for it, or a recording from Browse".into();
                self.panel = true;
                self.tab = Tab::Devices;
            }
            Message::SplitOut(of, k) => {
                let Some(p) = self.plugins.get(&of) else { return Task::none() };
                let outs: Vec<(u8, String)> =
                    p.offers.outs.iter().enumerate().map(|(i, n)| (i as u8, n.clone())).collect();
                let mut made = vec![];
                self.edit(|s| {
                    for (i, name) in outs.iter().filter(|(i, _)| k.is_none_or(|k| k == *i)) {
                        made.extend(s.add_out(of, *i, name).map(|id| (id, name.clone())));
                    }
                });
                self.status = match &made[..] {
                    [] => "Those have tracks already".into(),
                    [(_, name)] => format!("{name} has a track. In the plugin, send a sound to that output"),
                    _ => "Each output has a track. In the plugin, choose which sounds go to which".into(),
                };
                if let [(id, _)] = made[..] {
                    self.track = Some(id);
                }
            }
            Message::PlayMade(of) => {
                let Some(t) = self.set.track(of) else { return Task::none() };
                let name = format!("{} notes", t.name);
                let hears = crate::model::Hears { made: true, ..crate::model::Hears::all_of(of) };
                let mut made = None;
                self.edit(|s| made = s.add_layer(of, &name, Instrument::prism(Some("Pluck")), hears));
                self.track = made.or(self.track);
                self.status = "It plays the notes that plugin makes. Pick its sound here".into();
                self.panel = true;
                self.tab = Tab::Devices;
            }
            Message::Hears(track, None) => {
                self.edit(|s| edit::free_layer(s, track));
                let name = self.set.track(track).map(|t| t.name.clone()).unwrap_or_default();
                self.status = format!("{name} is a track of its own now. It needs notes of its own to play");
            }
            Message::Hears(track, h) => self.gesture(|s| {
                if let Some(t) = s.track_mut(track) {
                    t.hears = h;
                }
            }),
            Message::AddNoteFx(track, does) => {
                if self.set.track(track).is_some_and(|t| t.note_fx.len() >= crate::notefx::MOST) {
                    self.status = "That's as many note effects as a track has room for".into();
                    return Task::none();
                }
                self.status = format!("{}: {}", does.name(), does.words());
                self.edit(|s| {
                    let id = s.new_id();
                    if let Some(t) = s.track_mut(track) {
                        t.note_fx.push(crate::notefx::NoteFx { id, on: true, does });
                    }
                });
            }
            Message::NoteFx(track, new) => self.gesture(|s| {
                if let Some(f) = s.track_mut(track).and_then(|t| t.note_fx.iter_mut().find(|f| f.id == new.id)) {
                    *f = new;
                }
            }),
            Message::RemoveNoteFx(track, id) => self.edit(|s| {
                if let Some(t) = s.track_mut(track) {
                    t.note_fx.retain(|f| f.id != id);
                }
            }),
            Message::MidiRefresh => self.look_for_wires(),
            Message::MidiLook => {
                self.look_for_wires();
                let there: Vec<&String> = self.wires.ports.iter().filter(|p| !p.contains("Through")).collect();
                self.status = match there[..] {
                    [] => "Couldn't find a keyboard. Is it plugged in, and switched on?".into(),
                    [one] => format!("Found {one}"),
                    _ => format!("Found {} keyboards and controllers", there.len()),
                };
            }
            Message::MidiPort(name) => return self.pick_wire(name),
            Message::MoreTracks(on) => self.more_tracks = on,
            Message::MoreSetup(on) => {
                self.more_setup = on;
                self.panel = true;
                self.tab = Tab::Setup;
            }
            Message::UseDeck(port, on) => self.use_deck(port, on),
            Message::FaderBox(port) => self.fader_box(port),
            Message::BluetoothLook(on) => self.look_for_bluetooth(on),
            Message::BluetoothJoin(device) => self.join_bluetooth(device, false),
            Message::BluetoothLeave => {
                let _ = std::fs::remove_file(bluetooth::remembered_in());
                if let Some(r) = &self.air.radio {
                    r.ask(crate::bluetooth::Ask::Leave);
                }
            }
            Message::BluetoothWake => {
                if let Some(d) = bluetooth::remembered() {
                    self.join_bluetooth(d, true);
                }
            }

            // the command palette
            Message::FullScreen => {
                self.status = format!("{} goes between full screen and a window", tips::keys("F11"));
                let Some(id) = self.main else { return Task::none() };
                // (the system has ways of its own in and out of it, so the window's asked how it is)
                return iced::window::mode(id).then(move |now| {
                    use iced::window::Mode;
                    let to = if now == Mode::Fullscreen { Mode::Windowed } else { Mode::Fullscreen };
                    iced::window::set_mode(id, to)
                });
            }
            Message::OpenPalette => {
                self.offer = None;
                // (from the start page, with no song under way: what's asked for is for a new one, and not for the
                // demo that's there to be seen behind the tour)
                if self.home && !self.under_way() {
                    self.swap_song(Set::default(), None);
                    self.history = History::default();
                    (self.dirty, self.track, self.open) = (false, None, None);
                    self.after_history();
                }
                self.palette = Some((String::new(), 0));
                self.menu = None;
                self.help = None;
                // without this, what's typed next would be taken for shortcuts
                return iced::widget::operation::focus("palette");
            }
            Message::TogglePiano => self.set_piano(!self.piano),
            Message::Piano(p) => return self.piano_press(p),
            Message::PianoOff => {
                self.let_go();
                crate::reader::front(false);
            }
            Message::MoreSounds(id) => {
                self.track = Some(id);
                self.tab = Tab::Browse;
                self.panel = true;
                self.browse_shelf = "Instruments".into();
                self.browse_group = "All".into();
                self.browse_query.clear();
                self.status = "Press Hear to listen, then Use to put it on the track".into();
            }
            Message::BrowseGroup(g) => {
                self.browse_group = g;
                return iced::widget::operation::scroll_to(
                    "browse-list",
                    iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
                );
            }
            Message::Tap => {
                let now = std::time::Instant::now();
                // a pause starts it over
                if self.taps.last().is_some_and(|t| now.duration_since(*t).as_secs_f64() > 2.0) {
                    self.taps.clear();
                }
                self.taps.push(now);
                if self.taps.len() > 16 {
                    self.taps.remove(0);
                }
                let at: Vec<f64> = self.taps.iter().map(|t| t.duration_since(self.taps[0]).as_secs_f64()).collect();
                match crate::tempo::of_taps(&at).filter(|_| at.len() >= 3) {
                    Some(bpm) => {
                        self.gesture(|s| s.tempo = bpm);
                        self.tempo = format!("{bpm:.1}");
                        self.status = format!("{bpm} beats a minute. Keep tapping to get it closer");
                    }
                    None => self.status = "Tap along with the music: four or more, on the beat".into(),
                }
            }
            Message::ReadyMade(id) => {
                let Some(t) = self.set.track(id) else { return Task::none() };
                let part = panel::part_for(t);
                let (_, bar, beats) = time::bar_of(&self.set, self.put_at());
                let Some(p) = crate::patterns::of(part, beats).into_iter().next() else { return Task::none() };
                let whole = p.length_in(beats);
                let mut made = None;
                let with = Harmony::of(&self.set, bar);
                // in the first steps it's as long as the beat it goes with: making the song longer
                // is a step of its own
                let most = if self.guided() { self.set.loop_end - bar } else { f64::MAX };
                let long = if most >= 1.0 { whole.min(most) } else { whole };
                let fill = !self.guided() && self.view != View::Clips;
                self.edit(|s| {
                    made = s.add_clip(id, bar, long);
                    if let Some(c) = made.and_then(|c| s.clip_mut(c)) {
                        (c.name, c.notes) = (p.name.into(), p.notes_in(with, beats));
                        c.notes.retain(|n| n.start < long - 1e-6);
                        c.notes.iter_mut().for_each(|n| n.length = n.length.min(long - n.start));
                    }
                    if let Some(c) = made.filter(|_| fill) {
                        edit::fill_loop(s, c);
                        edit::keep_up(s, c);
                    }
                });
                self.ready = made.map(|c| (c, with)).filter(|_| !self.guided());
                if let Some(c) = made
                    && self.view == View::Clips
                {
                    self.track = Some(id);
                    self.into_square(c);
                    self.status = "Press its arrow to hear it. Double-click it to change its notes".into();
                } else if let Some(c) = made {
                    let go = self.update(Message::OpenClip(c));
                    self.status = if self.playing {
                        "Its notes are above, to change as you like".into()
                    } else {
                        "Press Play to hear it. Its notes are above, to change as you like".into()
                    };
                    return go;
                }
            }
            Message::UsePattern(i) => {
                let Some(p) = crate::patterns::ALL.get(i) else { return Task::none() };
                self.heard = None;
                self.send(Command::Preview(None));
                let placed = self.drop.is_some();
                let (home, from) = match self.drop.take() {
                    // (let go of on a track that can play it, it's for that one)
                    Some(drop) => drop,
                    None => (self.pattern_home(p.part), self.put_at()),
                };
                let inst = instrument_from(p.part.sound()).unwrap_or(Instrument::kit());
                // on the bar the playhead's in, or after what's there
                let (_, bar, beats) = time::bar_of(&self.set, from.max(0.0));
                // a song with parts has it all through one: the playhead's, or the next with room
                let parts = if placed || self.view == View::Clips { vec![] } else { edit::parts(&self.set) };
                let free = |a: f64, b: f64| {
                    let t = home.and_then(|t| self.set.track(t));
                    t.is_none_or(|t| !t.clips.iter().any(|c| c.start < b - 1e-6 && c.start + c.length > a + 1e-6))
                };
                let part = parts.into_iter().find(|p| p.1 > from + 1e-6 && free(p.0, p.1));
                let bar = part.as_ref().map_or(bar, |p| p.0);
                let (mut follows, mut kept_up) = (false, false);
                let mut made = None;
                let fill = !self.guided() && self.view != View::Clips;
                self.edit(|s| {
                    let track = home.unwrap_or_else(|| {
                        let t = s.add_track(p.part.name(), inst);
                        if let Some(t) = s.track_mut(t) {
                            // leaving room for the rest of the band
                            t.volume = p.part.level();
                        }
                        t
                    });
                    let mut at = bar;
                    if let Some(t) = s.track(track) {
                        let (len, clips) = (p.length_in(beats), &t.clips);
                        if clips.iter().any(|c| c.start < at + len - 1e-6 && c.start + c.length > at + 1e-6) {
                            at = clips.iter().map(|c| c.start + c.length).fold(at, f64::max);
                        }
                    }
                    let with = Harmony::of(s, at);
                    follows = with.is_some() && p.part != crate::patterns::Part::Drums;
                    if let Some(c) = s.add_clip(track, at, p.length_in(beats)).and_then(|c| s.clip_mut(c)) {
                        c.name = p.name.into();
                        c.notes = p.notes_in(with, beats);
                        made = Some((track, c.id));
                    }
                    match (made, &part) {
                        (Some((_, c)), Some(_)) => drop(edit::fill_part(s, c)),
                        (Some((_, c)), None) if fill => {
                            edit::fill_loop(s, c);
                            kept_up = edit::keep_up(s, c);
                        }
                        _ => {}
                    }
                });
                if let Some((t, c)) = made
                    && self.view == View::Clips
                {
                    self.track = Some(t);
                    self.into_square(c);
                } else if let Some((t, c)) = made {
                    self.track = Some(t);
                    self.selected = std::iter::once(c).collect();
                    let name = self.set.track(t).map(|t| t.name.clone()).unwrap_or_default();
                    // (what's good to know, or it'd seem luck that it fits)
                    let over = if follows { ", over your chords" } else { "" };
                    self.status = match part {
                        Some((.., part)) => {
                            format!("{} is on {name}{over}, all through {part}. Drag its right edge for less", p.name)
                        }
                        None if kept_up => {
                            format!("{} is on {name}{over}. It's longer, so the rest goes round again to match", p.name)
                        }
                        None => format!("{} is on {name}{over}. Double-click it to change its notes", p.name),
                    };
                }
            }
            Message::KeyAsked(k) => {
                // the command finder's own box is always being typed in, and wants its arrows
                if self.palette.is_some() || self.round_key(&k) {
                    return self.update(Message::Key(k));
                }
                // with Cmd it's never typing; without, a box may be waiting for just that key
                if k.contains("Cmd+") || k == "Escape" {
                    return self.update(Message::Key(k));
                }
                use iced::advanced::widget::{operate, operation::focusable::count};
                return operate(count()).map(move |c| match c.focused {
                    Some(_) => Message::Noop,
                    None => Message::Key(k.clone()),
                });
            }
            Message::Key(k) => return self.key(&k),
            Message::Seen(nodes) => self.seen(nodes),
            Message::Look => return self.look(),
            Message::RoundTo(by) => return self.round_to(by),
            Message::Answered(name, a, v) => return self.answered(name, a, v),
            Message::Reader(h) => return self.heard_from_reader(h),
            Message::Front(is) => crate::reader::front(is),
            Message::Scale(s) => self.round.scale = s,
            Message::ReaderReady => {
                // (a window that waited to be seen until this was done)
                if cfg!(windows)
                    && let Some(id) = self.main
                {
                    return iced::window::set_mode(id, iced::window::Mode::Windowed);
                }
            }
            Message::FindSound => {
                self.tab = Tab::Browse;
                self.panel = true;
                return iced::widget::operation::focus("browse");
            }
            Message::ZoomAll => {
                let wide = (self.size.0 - arrange::HEADER - 40.0).max(100.0);
                self.zoom = (wide / self.set.length().max(4.0) as f32).clamp(2.0, 400.0);
                self.scroll = 0.0;
            }
            Message::SelectAll => {
                // a clip that's just been opened is what's in front of you: all of it is its notes, and
                // not all of the song (which would be gone with the next key, if that's Delete)
                let shown = self.panel && self.tab == Tab::Editor;
                let just = self.open.is_some_and(|o| self.selected[..] == [o]);
                let notes = self.open_clip().filter(|(_, c)| c.audio.is_none()).map(|(_, c)| c.notes.len());
                if let Some(n) = notes.filter(|_| self.in_notes() || shown && just) {
                    let task = self.update(Message::SelectAllNotes);
                    self.status = match n {
                        0 => "There are no notes in this clip yet".into(),
                        1 => "The clip's one note is chosen".into(),
                        n => format!("All {n} notes are chosen. For every clip, click an empty place above first"),
                    };
                    return task;
                }
                // (a recording that's open is marked from end to end)
                let sung = self.open_clip().filter(|(_, c)| c.audio.is_some() && shown && just);
                if let Some((from, to)) = sung.map(|(_, c)| (c.start, c.start + c.length)) {
                    let task = self.update(Message::MarkPart(Some((from, to))));
                    self.status =
                        "All of the recording is chosen. For every clip, click an empty place above first".into();
                    return task;
                }
                self.selected = self.set.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
                self.status = match self.selected.len() {
                    0 => "There are no clips to choose yet".into(),
                    1 => "The song's one clip is chosen".into(),
                    n => format!("All {n} clips in the song are chosen"),
                };
            }
            Message::PaletteQuery(q) => self.palette = Some((q, 0)),
            Message::PaletteRun(i) => {
                let q = self.palette.take().map(|p| p.0).unwrap_or_default();
                let list = palette::matches(self, &q);
                match list.into_iter().nth(i) {
                    Some((_, _, m)) => {
                        // (what's about how things look can be done where you are)
                        // (what's for notes finds some, where it's plain whose: nobody'd guess to open them first)
                        let for_notes = matches!(
                            m,
                            Message::Quantize
                                | Message::Humanize
                                | Message::Legato
                                | Message::FitScale
                                | Message::Transpose(_)
                                | Message::HowHard
                                | Message::StepInput
                        );
                        if for_notes && !self.has_notes() && !self.home {
                            self.open_some_notes();
                        }
                        self.home &= matches!(m, Message::Size(_) | Message::Paper(_) | Message::FullScreen);
                        return self.update(m);
                    }
                    // nothing to do: what was typed stays, to be changed
                    None => self.palette = Some((q, 0)),
                }
            }
            Message::ClosePalette => self.palette = None,

            // plugins
            Message::ScanPlugins => {
                self.status = "Looking for plugins…".into();
                return Task::perform(
                    async { tokio::task::spawn_blocking(scan_safely).await.unwrap_or_default() },
                    Message::PluginsFound,
                );
            }
            Message::PluginsFound(list) => {
                self.looked = true;
                self.status = match list.len() {
                    0 => "No plugins found. Prismo looks in the folders listed in Setup".into(),
                    1 => "Found one plugin".into(),
                    n => format!("Found {n} plugins"),
                };
                self.found = list;
            }
            Message::AddPlugin(i, as_instrument) => {
                let Some(info) = self.found.get(i).cloned() else { return Task::none() };
                let path = info.path.to_string_lossy().into_owned();
                if info.instrument || as_instrument {
                    let inst = Instrument::Plugin {
                        path,
                        id: info.id.clone(),
                        name: info.name.clone(),
                        state: None,
                        values: vec![],
                    };
                    // on the chosen track, it's what that plays now
                    let on = self.track.and_then(|t| self.set.track(t)).filter(|t| t.kind == Kind::Instrument);
                    let Some(on) = on.filter(|_| !as_instrument).map(|t| t.id) else {
                        return self.update(Message::AddTrack(Kind::Instrument, inst));
                    };
                    self.edit(|s| {
                        if let Some(t) = s.track_mut(on) {
                            (t.instrument, t.mine) = (inst, None);
                        }
                    });
                    self.keeping = None;
                    self.try_sound(on);
                    return Task::none();
                }
                let Some(t) = self.track else {
                    self.status = "Select a track to put it on".into();
                    return Task::none();
                };
                let kind = crate::devices::plugin_kind_of(&path, &info.id);
                return self.update(Message::AddDevice(t, kind));
            }
            Message::PluginWindow(owner) => return self.open_plugin_window(owner),
            Message::PluginWindowOpened(owner, id) => {
                self.windows.insert(id, owner);
                return iced::window::run(id, move |w| raw_handle(w)).map(move |h| Message::PluginParent(owner, id, h));
            }
            Message::PluginParent(owner, id, handle) => {
                let Some(p) = self.plugins.get(&owner) else { return iced::window::close(id) };
                match p.open_gui(handle) {
                    Ok((w, h)) if w > 0 && h > 0 => {
                        return iced::window::resize(id, iced::Size::new(w as f32, h as f32));
                    }
                    Ok(_) => {}
                    Err(e) => {
                        self.status = format!("{}: {e}", p.info.name);
                        self.windows.remove(&id);
                        return iced::window::close(id);
                    }
                }
            }
            Message::ScriptEdit(action) => {
                let edit = action.is_edit();
                self.editor.perform(action);
                if edit {
                    self.set.script = self.editor.text();
                    self.dirty = true;
                }
            }
            Message::ScriptRun => {
                self.set.script = self.editor.text();
                // the one there is to try has tracks to play on, or it'd be silent
                let has = |s: &Set, n: &str| s.tracks.iter().any(|t| t.name == n);
                let bare = !(has(&self.set, "Drums") && has(&self.set, "Bass"));
                if self.set.script.trim() == EXAMPLE.trim() && bare {
                    self.edit(|s| {
                        if !has(s, "Drums") {
                            s.add_player("Drums", Instrument::kit());
                        }
                        if !has(s, "Bass") {
                            s.add_player("Bass", Instrument::prism(Some("Reese")));
                        }
                    });
                    self.status = "It plays Drums and Bass, so they've been added. Press Play".into();
                }
                let src = self.set.script.clone();
                match &self.script {
                    Some(s) => {
                        let _ = s.tx.send(crate::script::ToScript::Set(Arc::new(self.set.clone())));
                        let _ = s.tx.send(crate::script::ToScript::Run(src));
                    }
                    None => {
                        // no audio: run it here for what it does to the set
                        let mut w = crate::script::runtime();
                        w.set_tracks(crate::script::tracks(&self.set));
                        match w.run(&src, "script") {
                            Ok(()) => {
                                let calls = w.take_calls();
                                self.apply_calls(calls);
                                self.script_log.extend(w.take_log());
                                self.loops = w.loops();
                            }
                            Err(e) => self.script_log.push(e),
                        }
                    }
                }
            }
            Message::ScriptStop => {
                if let Some(s) = &self.script {
                    let _ = s.tx.send(crate::script::ToScript::Stop);
                }
                self.status =
                    if self.loops.is_empty() { "No loops are playing" } else { "The loops have stopped" }.into();
                self.loops.clear();
            }
            Message::ScriptBake => {
                let src = self.editor.text();
                let (from, to) = if self.set.looping {
                    (self.set.loop_start, self.set.loop_end)
                } else {
                    (self.playhead, self.playhead + 16.0)
                };
                let mut log = vec![];
                let mut failed = None;
                self.edit(|s| match crate::script::bake(s, &src, from, to) {
                    Ok(l) => log = l,
                    Err(e) => failed = Some(e),
                });
                match failed {
                    Some(e) => self.script_log.push(e),
                    None => {
                        self.script_log.extend(log);
                        self.script_log.push(format!("What it played is in clips now, from beat {from} to {to}"));
                    }
                }
            }
            Message::ReplInput(s) => self.repl = s,
            Message::ReplRun => {
                let line = std::mem::take(&mut self.repl);
                if line.trim().is_empty() {
                    return Task::none();
                }
                match &self.script {
                    Some(s) => {
                        let _ = s.tx.send(crate::script::ToScript::Eval(line));
                    }
                    None => {
                        let mut w = crate::script::runtime();
                        w.set_tracks(crate::script::tracks(&self.set));
                        let r = w.eval(&line).unwrap_or_else(|e| e);
                        self.script_log.push(format!("> {line}"));
                        self.script_log.push(r);
                        let calls = w.take_calls();
                        self.apply_calls(calls);
                    }
                }
            }
            Message::WindowClosed(id) => {
                if Some(id) == self.main {
                    return iced::exit();
                }
                if Some(id) == self.screen.window {
                    self.screen.window = None;
                }
                if let Some(owner) = self.windows.remove(&id)
                    && let Some(p) = self.plugins.get(&owner)
                {
                    p.close_gui();
                }
            }
        }
        Task::none()
    }

    fn audio_part(&mut self, f: impl FnOnce(&mut AudioPart), gesture: bool) {
        let Some(id) = self.open else { return };
        let g = |s: &mut Set| {
            if let Some(p) = s.clip_mut(id).and_then(|c| c.audio.as_mut()) {
                f(p);
            }
        };
        if gesture { self.gesture(g) } else { self.edit(g) }
    }

    /// Where the picked notes begin and end in their clip.
    fn notes_span(&self) -> (f64, f64) {
        let Some((_, c)) = self.open_clip() else { return (0.0, 0.0) };
        let picked = self.notes.iter().filter_map(|i| c.notes.get(*i));
        picked.fold((f64::MAX, 0.0), |(a, b), n| (a.min(n.start), b.max(n.start + n.length)))
    }

    /// The picked notes, counted from a beat.
    fn picked_notes(&self, from: f64) -> Vec<Note> {
        let Some((_, c)) = self.open_clip() else { return vec![] };
        let picked = self.notes.iter().filter_map(|i| c.notes.get(*i));
        picked.map(|n| Note { start: n.start - from, ..n.clone() }).collect()
    }

    /// Puts notes into the open clip from a beat, those that fit, and picks them.
    fn put_notes(&mut self, notes: Vec<Note>, at: f64) {
        let Some(id) = self.open else { return };
        let Some((_, c)) = self.open_clip() else { return };
        let length = c.extent();
        // where they are already, they go after those instead: two alike in one place look like one, and
        // are only louder
        let far = (notes.iter().map(|n| n.start + n.length).fold(0.0, f64::max) - 1e-6).ceil().max(1.0);
        let there = |at: f64| notes.iter().any(|x| c.notes.iter().any(|n| same_place(n, x.key, x.start + at)));
        let mut at = at;
        while at < length && there(at) {
            at += far;
        }
        let all = notes.len();
        let fit: Vec<Note> = notes
            .into_iter()
            .map(|n| Note { start: n.start + at, ..n })
            .filter(|n| n.start < length - 1e-6)
            .map(|n| Note { length: n.length.min(length - n.start), ..n })
            .collect();
        if fit.is_empty() {
            self.status = "No room left in the clip. Drag its right edge to make it longer".into();
            return;
        }
        let mut picked = vec![];
        self.edit(|s| {
            if let Some(c) = s.clip_mut(id) {
                picked = (c.notes.len()..c.notes.len() + fit.len()).collect();
                c.notes.extend(fit);
            }
        });
        self.notes = picked;
        if self.notes.len() < all {
            let n = self.notes.len();
            self.status = format!("Only {n} of {all} notes fit before the clip ends. Make it longer, then paste again");
        }
    }

    fn notes_op(&mut self, f: impl Fn(&mut [Note], (f64,))) {
        let Some(id) = self.open else { return };
        let all = self.edited();
        let sel = self.notes.clone();
        let grid = self.grid;
        self.edit(|s| {
            if sel.is_empty() {
                for id in all {
                    if let Some(c) = s.clip_mut(id) {
                        f(&mut c.notes, (grid,));
                    }
                }
            } else if let Some(c) = s.clip_mut(id) {
                let mut picked: Vec<Note> = sel.iter().filter_map(|i| c.notes.get(*i).cloned()).collect();
                f(&mut picked, (grid,));
                for (k, i) in sel.iter().enumerate() {
                    if let (Some(n), Some(p)) = (c.notes.get_mut(*i), picked.get(k)) {
                        *n = p.clone();
                    }
                }
            }
        });
    }

    /// Other notes in place of the chosen ones, or all of them, made from those and the grid.
    fn notes_made(&mut self, f: impl Fn(&[Note], f64) -> Vec<Note>) {
        let Some(id) = self.open else { return };
        let sel = std::mem::take(&mut self.notes);
        let all = if sel.is_empty() { self.edited() } else { vec![id] };
        let grid = self.grid;
        self.edit(|s| {
            for id in all {
                let Some(c) = s.clip_mut(id) else { continue };
                let notes = std::mem::take(&mut c.notes).into_iter().enumerate();
                let (picked, keep): (Vec<_>, Vec<_>) = notes.partition(|(i, _)| sel.is_empty() || sel.contains(i));
                let picked: Vec<Note> = picked.into_iter().map(|p| p.1).collect();
                c.notes = keep.into_iter().map(|p| p.1).collect();
                c.notes.extend(f(&picked, grid));
            }
        });
    }

    /// Lists what the song hasn't got before what it has, the tunes at the very top if it's one of
    /// those that's wanted.
    pub(crate) fn sort_tunes(&mut self, tune: bool) {
        use crate::edit::Role;
        use crate::patterns::Part;
        let has: Vec<Role> = self
            .set
            .tracks
            .iter()
            .filter(|t| t.clips.iter().chain(t.slots.iter().map(|s| &s.clip)).any(|c| !c.notes.is_empty()))
            .map(edit::role)
            .collect();
        let place = |p: &Part| {
            let (role, tuneful) = match p {
                Part::Drums => (Role::Drums, false),
                Part::Bass => (Role::Bass, false),
                Part::Chords => (Role::Bed, true),
                Part::Melody => (Role::Tune, true),
            };
            (tune && !tuneful, has.contains(&role))
        };
        self.tunes_first = Part::ALL;
        self.tunes_first.sort_by_key(place);
    }

    /// The key of what the open clip plays along with, if there's anything to tell by.
    pub fn song_key(&self) -> Option<(u8, usize)> {
        // (named for where the song sets off from, wherever in it this is)
        let h = Harmony::of_all_but(&self.set, 0.0, self.open)?;
        Some((h.first(), h.minor() as usize))
    }

    /// The same, as it's said.
    pub fn song_key_name(&self) -> Option<String> {
        let (root, scale) = Harmony::of(&self.set, 0.0).map(|h| (h.first(), h.minor() as usize))?;
        Some(format!("{} {}", roll::NAMES[root as usize % 12], roll::SCALES[scale].0.to_lowercase()))
    }

    /// The key whose notes are lit: the one picked, or the song's.
    pub fn key_now(&self) -> Option<(u8, usize)> {
        self.scale.or_else(|| self.song_key().filter(|_| !self.any_notes))
    }

    /// The clips being edited together: those chosen, if the open one's among them, that have
    /// notes to edit.
    pub fn edited(&self) -> Vec<u64> {
        let Some(open) = self.open else { return vec![] };
        let notes = |c: &u64| {
            self.set.clip(*c).is_some_and(|(t, c)| c.audio.is_none() && !matches!(t.instrument, Instrument::Kit { .. }))
        };
        if !self.selected.contains(&open) || !notes(&open) {
            return vec![open];
        }
        self.selected.iter().copied().filter(notes).collect()
    }

    /// What a script asked of the set, as one edit.
    fn apply_calls(&mut self, calls: Vec<wish::Call>) {
        if calls.is_empty() {
            return;
        }
        let mut problems = vec![];
        for c in &calls {
            match c {
                wish::Call::Play if !self.playing => {
                    let _ = self.update(Message::TogglePlay);
                }
                wish::Call::Stop if self.playing => {
                    let _ = self.update(Message::Stop);
                }
                wish::Call::Command(name) => {
                    let list = palette::matches(self, name);
                    match list.into_iter().find(|(n, ..)| n.eq_ignore_ascii_case(name)) {
                        Some((_, _, m)) => {
                            let _ = self.update(m);
                        }
                        None => problems.push(format!("no command {name}")),
                    }
                }
                _ => {}
            }
        }
        self.edit(|s| problems.extend(crate::script::apply(s, &calls)));
        self.script_log.extend(problems);
        self.after_history();
    }

    /// Every plugin's state into the set (as saved, not as an edit).
    fn capture_states(&mut self) {
        use base64::Engine as _;
        let b64 = |v: Vec<u8>| base64::engine::general_purpose::STANDARD.encode(v);
        for (owner, p) in &self.plugins {
            let Some(state) = p.save().map(b64) else { continue };
            if let Some(t) = self.set.track_mut(*owner)
                && let Instrument::Plugin { state: s, .. } = &mut t.instrument
            {
                *s = Some(state.clone());
                // the engine has it already: don't make a new one for it
                if let Some(sent) = self.sent.get_mut(owner)
                    && let Instrument::Plugin { state: s, .. } = sent
                {
                    *s = Some(state);
                }
                continue;
            }
            if let Some(d) = self.set.device_mut(*owner) {
                d.state = Some(state);
            }
        }
    }

    /// A plugin's window: its own if it floats, else one of ours it lives in.
    fn open_plugin_window(&mut self, owner: u64) -> Task<Message> {
        let Some(p) = self.plugins.get(&owner) else {
            self.status = "That plugin isn't loaded".into();
            return Task::none();
        };
        if let Some(id) = self.windows.iter().find(|(_, o)| **o == owner).map(|(id, _)| *id) {
            return iced::window::gain_focus(id);
        }
        match p.gui() {
            None => {
                self.status = format!("{} has no window of its own: its controls are here", p.info.name);
                Task::none()
            }
            Some((_, true)) => {
                if let Err(e) = p.open_gui(None) {
                    self.status = format!("{}: {e}", p.info.name);
                }
                Task::none()
            }
            Some((_, false)) => {
                let (_, open) = iced::window::open(iced::window::Settings {
                    size: iced::Size::new(640.0, 480.0),
                    resizable: false,
                    ..Default::default()
                });
                open.map(move |id| Message::PluginWindowOpened(owner, id))
            }
        }
    }

    fn close_now(&mut self) -> Task<Message> {
        // it was to make way for another song, not to go
        if let Some(m) = self.leaving.take() {
            self.closing = None;
            self.let_go = true;
            let task = self.update(*m);
            self.let_go = false;
            return task;
        }
        self.main.map_or_else(iced::exit, iced::window::close)
    }

    /// Closing waits for it to be saved. If it couldn't be, it stays, and the status says why.
    fn close_if_saved(&mut self) -> Task<Message> {
        if self.closing == Some(true) && !self.dirty {
            return self.close_now();
        }
        // (with no file yet, there's one being chosen)
        if self.path.is_some() {
            (self.closing, self.leaving) = (None, None);
        }
        Task::none()
    }

    /// The question, when there's something to lose.
    fn close_view(&self) -> Element<'_, Message> {
        use iced::widget::{row, text};
        use style::{DIM, MINT, ROSE, SANS, TEXT, VIOLET};
        let b = |w: &'static str, on, c, m| arrange::small(w, on, c, Message::Close(m));
        let (ask, lose, save) = match self.leaving {
            Some(_) => (format!("Save {} first?", self.set.name), "Go on without saving", "Save and go on"),
            None => (format!("Save {} before closing?", self.set.name), "Close without saving", "Save and close"),
        };
        container(
            column![
                text(ask).size(18).font(SANS).color(TEXT()),
                text("What you've changed since the last save would be lost.").size(12).font(SANS).color(DIM()),
                row![
                    b(lose, false, ROSE(), Close::Lose),
                    iced::widget::Space::new().width(Fill),
                    b("Cancel", false, VIOLET(), Close::Stay),
                    b(save, true, MINT(), Close::Save),
                ]
                .spacing(8),
            ]
            .spacing(14),
        )
        .padding(20)
        .width(460)
        .style(panel::before)
        .into()
    }

    /// A backup that's later than the project: Prismo or the computer stopped before it was saved.
    fn newer_view(&self) -> Option<Element<'_, Message>> {
        use iced::widget::{row, text};
        use style::{AMBER, DIM, MINT, SANS, VIOLET};
        self.newer.as_ref()?;
        let line = row![
            text("There's a later version of this song").size(13).font(SANS).color(AMBER()),
            text("Prismo closed last time before it was saved").size(12).font(SANS).color(DIM()),
            iced::widget::Space::new().width(Fill),
            arrange::small("Open the later one", true, MINT(), Message::Newer(true)),
            arrange::small("Keep this one", false, VIOLET(), Message::Newer(false)),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        Some(container(line).padding([6, 12]).width(Fill).style(style::panel).into())
    }

    /// Where this song's backed up. A lost one that's there is set aside first.
    fn backup(&mut self) -> PathBuf {
        let p = match &self.path {
            Some(p) => return backup_of(p),
            None => backup_of_new(),
        };
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if !self.kept && p.exists() {
            let _ = std::fs::rename(&p, backup_before());
        }
        self.kept = true;
        p
    }

    /// Back up what's changed in the last few seconds, out of the way. (What plugins are set to is asked of
    /// them only once a minute, by `Autosave`: that can take a while.)
    fn back_up(&mut self) {
        if !self.dirty || self.gesture.is_some() || self.leaving.is_some() || self.backed.as_ref() == Some(&self.set) {
            return;
        }
        let (p, set) = (self.backup(), self.set.clone());
        self.backed = Some(set.clone());
        let song = self.to_keep(set);
        let n = *BACKING_UP.lock().unwrap_or_else(|e| e.into_inner());
        std::thread::spawn(move || {
            let song = song.to_json();
            let now = BACKING_UP.lock().unwrap_or_else(|e| e.into_inner());
            if *now == n {
                let _ = write_whole(&p, &song);
            }
        });
    }

    /// A song that never was saved: its backup, how long ago that was, and whether it was lost (Prismo
    /// stopped without a word) and not left.
    pub(crate) fn lost(&self) -> Option<(PathBuf, Duration, bool)> {
        let last = Some(backup_of_new()).filter(|_| !self.kept).and_then(|p| Some((age(&p)?, p)));
        if let Some((age, p)) = last {
            return Some((p, age, true));
        }
        let p = backup_before();
        Some((p.clone(), age(&p)?, false))
    }

    fn write(&mut self, p: PathBuf) {
        self.capture_states();
        let song = self.to_keep(self.set.clone()).to_json();
        match write_whole(&p, &song) {
            Ok(()) => {
                remember(&p);
                keep_version(&p, &song);
                self.status = format!("Saved {}", file_name(&p));
                // (saved, a backup's only something to be confused by)
                // (and one that's of another song, that was lost, is let be)
                match self.path {
                    Some(_) => drop_backup(&backup_of(&p)),
                    None if self.kept => drop_backup(&backup_of_new()),
                    None => {}
                }
                self.kept = false;
                self.newer = None;
                self.path = Some(p);
                self.dirty = false;
            }
            Err(e) => self.status = format!("Couldn't save: {e}"),
        }
    }

    /// What the Stage's pad moves before anyone says: how bright the chosen track is and how much
    /// it rings, or where it sits and how loud it is.
    fn pad_to_start(&self) -> (Option<(u64, Target)>, Option<(u64, Target)>) {
        let track = self.track.and_then(|id| self.set.track(id)).or(self.set.tracks.first());
        let Some(t) = track else { return (None, None) };
        let find = |label: &str| {
            let on = t.kind == Kind::Instrument;
            let p = crate::params::main(&t.instrument).iter().find(|p| on && p.label == label)?;
            Some((t.id, Target::Instrument { id: p.id.clone() }))
        };
        match (find("Brightness"), find("Resonance")) {
            (Some(x), Some(y)) => (Some(x), Some(y)),
            _ => (Some((t.id, Target::Pan)), Some((t.id, Target::Volume))),
        }
    }

    /// Whether nobody's tapping a tempo.
    pub fn taps_empty(&self) -> bool {
        self.taps.is_empty()
    }

    /// How far through what's playing from Browse is (0 to 1), while it is.
    pub fn heard_so_far(&self) -> Option<f32> {
        let h = self.heard.as_ref()?;
        let secs = h.audio.as_ref()?.frames as f32 / self.rate as f32;
        Some(h.began.elapsed().as_secs_f32() / secs.max(1e-3)).filter(|x| *x < 1.0)
    }

    /// Whether this is on its way, or playing.
    pub fn hearing(&self, what: &Hear) -> bool {
        self.heard.as_ref().is_some_and(|h| h.what == *what && (h.loading || self.heard_so_far().is_some()))
    }

    /// The track a beat or a tune would go on: the chosen one if it suits, or the first that's
    /// for just that. None makes one. (There's always one chosen, so it's not to be made much of: a
    /// tune's to be heard along with what that plays, not after it.)
    /// Whether the first steps are being gone through, and haven't got past making it longer.
    fn guided(&self) -> bool {
        self.steps.as_ref().is_some_and(|s| s.now().is_some_and(|n| n <= 5))
    }

    /// Where something ready-made goes: at the playhead; but while a loop goes round, where that happens to be
    /// means nothing, and it's for the loop, from its start.
    fn put_at(&self) -> f64 {
        let (a, b) = (self.set.loop_start, self.set.loop_end);
        let round = self.playing && self.set.looping && (a..b).contains(&self.playhead);
        if round { a } else { self.playhead.max(0.0) }
    }

    /// How many beats the bar has that something would be put in now.
    pub fn bar_here(&self) -> f64 {
        time::bar_of(&self.set, self.put_at() + 1e-6).2
    }

    pub fn pattern_home(&self, part: crate::patterns::Part) -> Option<u64> {
        use crate::patterns::Part;
        let bar = time::bar_of(&self.set, self.put_at()).1;
        let busy = |t: &crate::model::Track| t.clips.iter().any(|c| c.start + c.length > bar + 1e-6);
        let suits = |t: &&crate::model::Track, chosen: bool| {
            let label = t.instrument.label();
            let (kit, bass) = (matches!(t.instrument, Instrument::Kit { .. }), label.starts_with("Bass"));
            t.kind == Kind::Instrument
                && match part {
                    Part::Drums => kit,
                    Part::Bass => bass,
                    // a tune over the chords wants a track of its own, unless one's been chosen
                    Part::Chords | Part::Melody => {
                        let other = if part == Part::Chords { Part::Melody } else { Part::Chords };
                        let taken = t.name.starts_with(other.name());
                        !kit && !bass && !taken && (chosen && !busy(t) || t.name.starts_with(part.name()))
                    }
                }
        };
        let chosen = self.track.and_then(|t| self.set.track(t)).filter(|t| suits(t, true));
        // (one with nothing on it yet is waiting for something, before there's need of another)
        let empty = |t: &&crate::model::Track| {
            let (kit, bass) =
                (matches!(t.instrument, Instrument::Kit { .. }), t.instrument.label().starts_with("Bass"));
            matches!(part, Part::Chords | Part::Melody)
                && t.kind == Kind::Instrument
                && !kit
                && !bass
                && Part::ALL.iter().all(|p| *p == part || !t.name.starts_with(p.name()))
                && t.clips.is_empty()
                && t.slots.is_empty()
                && t.hears.is_none()
        };
        let named = || self.set.tracks.iter().find(|t| suits(t, false));
        chosen.or_else(named).or_else(|| self.set.tracks.iter().find(empty)).map(|t| t.id)
    }

    /// Whether it's the open clip's notes that were touched last, and they're on screen.
    pub fn in_notes(&self) -> bool {
        self.on_notes && self.tab == Tab::Editor && self.panel && self.open.is_some()
    }

    /// Whether this is for the clips that are chosen on the timeline, and they can't be seen from here:
    /// whoever presses Delete in the mixer has something else in mind.
    fn out_of_sight(&self, m: &Message) -> bool {
        use Message::*;
        let for_clips =
            matches!(m, DeleteSelected | Cut | Duplicate | ClipMute | ClipLoop | Split | Join | MoveClips { .. });
        // (one that's open is there to be seen below)
        let below = self.panel && self.tab == Tab::Editor && self.open.is_some_and(|o| self.selected.contains(&o));
        for_clips && self.view != View::Arrange && !self.selected.is_empty() && !below && !self.on_notes()
    }

    /// Does what some keys are for, if that makes sense with what's on screen.
    fn key(&mut self, keys: &str) -> Task<Message> {
        if let Some(t) = self.go_round(keys) {
            return t;
        }
        let Some(s) = keys::find(keys) else { return Task::none() };
        if let Some((q, i)) = self.palette.clone() {
            let last = palette::matches(self, &q).len().min(palette::SHOWN).saturating_sub(1);
            self.palette = match keys {
                "Up" => Some((q, i.saturating_sub(1))),
                "Down" => Some((q, (i + 1).min(last))),
                "Escape" | "Cmd+K" => None,
                _ => Some((q, i)),
            };
            return Task::none();
        }
        // the tour's pages
        if let Some(p) = self.help.filter(|p| *p < help::TOUR.len() && self.closing.is_none()) {
            let to = match keys {
                "Left" => p.saturating_sub(1),
                "Right" => (p + 1).min(help::TOUR.len() - 1),
                _ => p,
            };
            if to != p {
                return self.update(Message::Help(Some(to)));
            }
        }
        // something's in front: only what closes it, or replaces it, gets through
        let front = self.export.is_some() || self.help.is_some() || self.home || self.closing.is_some();
        let through = ["Escape", "?", "F1", "F11", "Cmd+K", "Cmd+N", "Cmd+O", "Cmd+Q"];
        if self.closing.is_some() && keys != "Escape" {
            return Task::none();
        }
        if front && !through.contains(&keys) {
            return Task::none();
        }
        // the same key puts the sheet away
        if keys == "?" && self.help == Some(help::SHEET) {
            self.help = None;
            return Task::none();
        }
        if keys != "Escape" {
            self.menu = None;
        }
        // the Studio's own pages come first there
        if self.view == View::Studio
            && let Ok(n) = keys.parse::<usize>()
        {
            self.studio_nth(n.saturating_sub(1));
            return Task::none();
        }
        let m = match s.act {
            keys::Act::Do(m) => m(),
            keys::Act::Fit(m) => match m(self) {
                Some(m) => m,
                None => {
                    // (Enter and Shift+Tab aren't about tracks)
                    if self.track.is_none() && !matches!(keys, "Enter" | "Shift+Tab") {
                        self.status = if self.set.tracks.is_empty() {
                            "There are no tracks yet. Add one first".into()
                        } else {
                            "No track is chosen. Click one, or press Down".into()
                        };
                    }
                    return Task::none();
                }
            },
        };
        let (seeks, picks) = (matches!(m, Message::Seek(_)), matches!(m, Message::SelectTrack(_)));
        let hears = matches!(m, Message::Hear(Some(_)));
        let m = match m {
            Message::Seek(b) => Message::Seek(self.looped_from(b)),
            m => m,
        };
        let task = self.update(m);
        if seeks {
            // keep the playhead in sight
            let wide = ((self.size.0 - arrange::HEADER) / self.zoom) as f64;
            if self.playhead < self.scroll || self.playhead > self.scroll + wide * 0.95 {
                self.scroll = (self.playhead - wide * 0.25).max(0.0);
            }
        }
        if hears {
            return Task::batch([task, self.show_heard()]);
        }
        if picks && self.view == View::Arrange {
            return Task::batch([task, self.show_track()]);
        }
        task
    }

    /// Say what's been copied, and what to do with it.
    fn copied(&mut self, n: usize, what: &str, cut: bool) {
        // (notes go in the clip that's open, wherever the playhead is)
        let outside = |c: &Clip| !(0.0..c.length).contains(&(self.playhead - c.start));
        let back = cut && what == "note" && self.open_clip().is_some_and(|(_, c)| outside(c));
        let to = if back { "back" } else { "at the playhead" };
        let (what, them) = if n == 1 { (format!("the {what}"), "it") } else { (format!("{n} {what}s"), "them") };
        self.status =
            format!("{} {what}. {} puts {them} {to}", if cut { "Cut" } else { "Copied" }, tips::keys("Cmd+V"));
    }

    /// Has a part of the song ready to be named.
    fn name_part(&mut self, i: usize) -> Task<Message> {
        (self.tab, self.panel) = (Tab::Song, true);
        let called = self.set.markers.get(i).map(|m| m.name.as_str()).unwrap_or_default();
        self.status = format!("{called} starts here. Type what to call it, such as Verse");
        Task::batch([iced::widget::operation::focus(part_box(i)), iced::widget::operation::select_all(part_box(i))])
    }

    /// How far along (or down) a screen that's just been gone to has to be, for the track that's chosen
    /// to be in sight: what's in the panel below is about that one.
    pub fn chosen_at(&self) -> Option<f32> {
        let id = self.track?;
        let (left, wide, room) = match self.view {
            View::Mixer => {
                let i = self.set.tracks.iter().position(|t| t.id == id)?;
                let each = mixer::STRIP + 2.0;
                (i as f32 * each, mixer::STRIP, self.size.0 - each - 22.0)
            }
            View::Clips => {
                let i = clips::columns(&self.set).iter().position(|t| t.id == id)?;
                (clips::SCENES + i as f32 * clips::COL, clips::COL, self.size.0)
            }
            View::Arrange => return Some(self.track_out_of_sight().unwrap_or(self.lanes_y)),
            _ => return None,
        };
        Some((left + wide - room).max(0.0))
    }

    fn show_chosen(&self) -> Task<Message> {
        use iced::widget::{operation::scroll_to, scrollable::AbsoluteOffset};
        match (self.view, self.chosen_at()) {
            (View::Mixer, Some(x)) => scroll_to("strips", AbsoluteOffset { x, y: 0.0 }),
            (View::Clips, Some(x)) => scroll_to("squares", AbsoluteOffset { x, y: 0.0 }),
            (View::Arrange, Some(y)) => scroll_to("lanes", AbsoluteOffset { x: 0.0, y }),
            _ => Task::none(),
        }
    }

    /// Scrolls the tracks so the chosen one's in sight.
    fn show_track(&self) -> Task<Message> {
        self.track_out_of_sight().map_or(Task::none(), |y| {
            iced::widget::operation::scroll_to("lanes", iced::widget::scrollable::AbsoluteOffset { x: 0.0, y })
        })
    }

    /// Where the tracks are to be scrolled to for the chosen one to be seen, if it can't be.
    fn track_out_of_sight(&self) -> Option<f32> {
        let rows = self.rows();
        let mut of = rows.iter().filter(|r| Some(r.track) == self.track);
        let first = of.next()?;
        // (with the lines under it, if there's room for them all)
        let tall = self.lanes_h().max(first.h);
        let end = of.map(|r| r.y + r.h).filter(|end| end - first.y <= tall).fold(first.y + first.h, f32::max);
        if first.y < self.lanes_y { Some(first.y) } else { (end > self.lanes_y + tall).then(|| end - tall) }
    }

    /// And for any row.
    fn row_out_of_sight(&self, which: impl Fn(&timeline::Row) -> bool) -> Option<f32> {
        let rows = self.rows();
        let r = rows.iter().find(|r| which(r))?;
        let tall = self.lanes_h().max(r.h);
        if r.y < self.lanes_y { Some(r.y) } else { (r.y + r.h > self.lanes_y + tall).then(|| r.y + r.h - tall) }
    }

    /// The drums there are rows for: the ones most beats are made of, and whatever else this track uses.
    fn drums_shown(&self, t: &crate::model::Track) -> Vec<(u8, String)> {
        let clips = t.clips.iter().chain(t.slots.iter().map(|s| &s.clip));
        let used: HashSet<u8> = clips.flat_map(|c| c.notes.iter().map(|n| n.key)).collect();
        let own = |key: u8| {
            self.set.layers(t.id).any(|l| l.hears.is_some_and(|h| h.instead && (h.low..=h.high).contains(&key)))
        };
        let touched = |key: &u8| self.drums_hit.0 == self.open && self.drums_hit.1.contains(key);
        let shows = |(key, name): &&(u8, String)| {
            self.all_drums || grid::MAIN.contains(&name.as_str()) || used.contains(key) || own(*key) || touched(key)
        };
        crate::instrument::kit_pads().iter().filter(shows).cloned().collect()
    }

    /// How much of the window the tracks have, down.
    pub(super) fn lanes_h(&self) -> f32 {
        let above = 46.0 + timeline::RULER + if self.steps.is_some() { guide::STRIP_H } else { 0.0 };
        let below = 30.0 + if self.panel { self.panel_h() } else { 0.0 };
        self.size.1 - above - below
    }

    /// Stop waiting to record.
    fn call_off(&mut self) {
        self.launcher.soon = None;
        if std::mem::take(&mut self.record_soon) && self.status == OPENING {
            self.status.clear();
        }
    }

    fn send_note(&mut self, key: u8, on: bool) {
        let Some(track) = self.open_clip().map(|(t, _)| t.id).or(self.track) else { return };
        self.send(if on { Command::NoteOn { track, key, velocity: 0.8 } } else { Command::NoteOff { track, key } });
    }

    /// Play a track a note, to hear what its sound is now, unless the song's already playing it.
    fn try_sound(&mut self, id: u64) {
        if let Some(t) = self.set.track(id) {
            let low = t.name.to_lowercase().contains("bass") || t.instrument.label().starts_with("Bass");
            let key = if low || matches!(t.instrument, Instrument::Kit { .. }) { 36 } else { 60 };
            self.sound_note(id, key);
        }
    }

    fn has_notes(&self) -> bool {
        self.open_clip().is_some_and(|(_, c)| c.audio.is_none() && !c.notes.is_empty())
    }

    /// Open the clip of notes on the chosen track: the one the playhead's in, or else its first.
    fn open_some_notes(&mut self) {
        let Some(t) = self.track.and_then(|t| self.set.track(t)) else { return };
        let with = |c: &&Clip| c.audio.is_none() && !c.notes.is_empty();
        let here = |c: &&Clip| (c.start..c.start + c.length).contains(&self.playhead);
        let c = t.clips.iter().filter(with).find(here).or(t.clips.iter().find(with)).map(|c| c.id);
        if let Some(c) = c {
            let _ = self.act(Message::OpenClip(c));
        }
    }

    /// What's been done to the notes chosen, or to them all if none are.
    fn notes_said(&self, one: &str, many: &str) -> String {
        let which = match self.notes.len() {
            0 => format!("Every note in the clip {one}"),
            1 => format!("The note {one}"),
            n => format!("Those {n} notes {many}"),
        };
        format!("{which}. Undo ({}) puts it back", tips::keys("Cmd+Z"))
    }

    /// The layer that plays instead of one of a kit's drums, if there is one.
    pub(super) fn drum_layer(&self, track: u64, key: u8) -> Option<u64> {
        let its = |l: &&crate::model::Track| l.hears.is_some_and(|h| h.instead && h.low == key && h.high == key);
        self.set.layers(track).find(its).map(|l| l.id)
    }

    /// Which kit one of a kit's drums is from, if it's as one of them has it.
    pub fn drum_from(&self, track: u64, key: u8) -> Option<Option<&'static str>> {
        match self.drum_layer(track, key).and_then(|l| self.set.track(l)) {
            Some(l) => {
                let as_is = l.hears.is_some_and(|h| h.transpose == 0) && matches!(l.instrument, Instrument::Kit { .. });
                crate::drums::whose(&l.instrument, key).filter(|_| as_is)
            }
            None => crate::drums::whose(&self.set.track(track)?.instrument, key),
        }
    }

    /// Play a track this note, unless the song's playing.
    fn sound_note(&mut self, id: u64, key: u8) {
        self.sound_at(id, key, 0.8);
    }

    fn sound_at(&mut self, id: u64, key: u8, velocity: f32) {
        if self.playing {
            return;
        }
        for (track, key, _) in std::mem::take(&mut self.taste) {
            self.send(Command::NoteOff { track, key });
        }
        self.send(Command::NoteOn { track: id, key, velocity });
        self.taste = vec![(id, key, std::time::Instant::now() + Duration::from_millis(600))];
    }

    /// Play a track this chord, unless the song's playing.
    fn sound_chord(&mut self, id: u64, keys: &[u8]) {
        if self.playing {
            return;
        }
        for (track, key, _) in std::mem::take(&mut self.taste) {
            self.send(Command::NoteOff { track, key });
        }
        let end = std::time::Instant::now() + Duration::from_millis(1200);
        for key in keys {
            self.send(Command::NoteOn { track: id, key: *key, velocity: 0.7 });
            self.taste.push((id, *key, end));
        }
    }

    /// The chord the chosen notes are of, or are part of: its notes, and its name if it has one.
    pub fn chord_in_hand(&self) -> Option<(Vec<usize>, Option<String>)> {
        let (_, c) = self.open_clip()?;
        let of = crate::chords::around(&c.notes, &self.notes)?;
        let name = crate::chords::name(&of.iter().map(|i| c.notes[*i].key).collect::<Vec<_>>());
        Some((of, name))
    }

    /// The key a chord's to go with: the one that's lit, or else what the notes there are make.
    pub(super) fn chord_key(&self) -> (u8, usize) {
        let all = || Harmony::of(&self.set, 0.0).map(|h| (h.first(), h.minor() as usize));
        self.key_now().or_else(all).unwrap_or((9, 1))
    }

    /// A track that plays a recording on the keys, ready to be played.
    fn make_keys(&mut self, name: &str, audio: &[f32]) {
        let long = audio.len() as f64 / 2.0 / self.rate > crate::mine::LONGEST;
        let Some((audio, note)) = crate::mine::prepare(audio, self.rate) else {
            self.status = "There's nothing to hear in it".into();
            return;
        };
        let dir = self.recordings_dir();
        let path = crate::mine::free_path(&dir, &format!("{name} on the keys"));
        if let Err(e) = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| pool::write_wav(&path, &audio, self.rate as u32))
        {
            self.status = format!("Couldn't write its recording: {e}");
            return;
        }
        let inst = crate::mine::from_recording(name, &path, note);
        let title = format!("{name} keys");
        let mut made = 0;
        self.edit(|s| made = s.add_player(&title, inst));
        self.track = Some(made);
        if self.view != View::Studio {
            self.tab = Tab::Devices;
            self.panel = true;
        }
        self.set_piano(true);
        let cut = if long { format!(" (its first {:.0} seconds)", crate::mine::LONGEST) } else { String::new() };
        self.status = match note {
            Some(n) => {
                format!(
                    "Play {name}{cut} with your computer's keys. It sounds like {}",
                    roll::key_name(n.round() as u8)
                )
            }
            None => format!("Play {name}{cut} with your computer's keys. Out of tune? Set Its note"),
        };
        self.try_sound(made);
    }

    fn keep_shelf(&mut self) {
        let _ = std::fs::create_dir_all(data_dir());
        if let Err(e) = std::fs::write(data_dir().join("shelf"), self.shelf.write()) {
            self.status = format!("Couldn't keep that: {e}");
        }
    }

    /// Which of the sound files to list: worked out when something about it changes, as there
    /// can be hundreds of thousands.
    fn pick_samples(&mut self) {
        let words = crate::shelf::asked(&self.browse_query);
        let own = self.browse_shelf == "Samples";
        let mut n = 0;
        let mut picked = vec![];
        for (i, f) in self.samples.iter().enumerate() {
            let here = !own
                || self.sample_folder.as_ref().is_none_or(|d| f.path.starts_with(d))
                    && self.sample_kind.is_none_or(|k| f.kind == Some(k));
            if !here
                || !f.has(&words)
                    && (self.shelf.stars.is_empty() || !self.shelf.tagged(&Hear::File(f.path.clone()).key(), &words))
            {
                continue;
            }
            if self.browse_shelf == "Starred" && !self.shows_star(&Hear::File(f.path.clone()).key()) {
                continue;
            }
            n += 1;
            if picked.len() < 300 {
                picked.push(i);
            }
        }
        (self.picked, self.picked_of) = (picked, n);
    }

    /// Whether something's starred, with the word that's been picked if one has.
    pub(crate) fn shows_star(&self, key: &str) -> bool {
        self.shelf.starred(key)
            && self.star_tag.as_ref().is_none_or(|t| self.shelf.tags(key).any(|x| x.eq_ignore_ascii_case(t)))
    }

    /// Which sounds aren't where the song says. If any are, they may have moved along with it:
    /// that's looked at first, without a word.
    fn see_whats_lost(&mut self) -> Task<Message> {
        let mut lost: Vec<String> =
            self.set.sounds.iter().filter(|s| !self.pool.sounds.contains_key(&s.id)).map(|s| s.path.clone()).collect();
        for t in self.set.tracks.iter().filter(|t| t.kind == Kind::Instrument) {
            if let Instrument::Sampler { sample: Some(r), .. } = &t.instrument {
                lost.extend(r.files().into_iter().filter(|p| !Path::new(p).exists()).map(String::from));
            }
        }
        lost.sort();
        lost.dedup();
        let new = lost != self.lost;
        self.lost = lost;
        self.lost_shown |= new;
        let Some(dir) = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf) else { return Task::none() };
        if self.lost.is_empty() || !new {
            return Task::none();
        }
        let want = self.lost.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || crate::lost::look(&dir, &want).into_iter().collect())
                    .await
                    .unwrap_or_default()
            },
            |f| Message::LostFound(f, false),
        )
    }

    fn found_lost(&mut self, found: Vec<(String, PathBuf)>, asked: bool) -> Task<Message> {
        if found.is_empty() {
            if asked {
                self.status = "None of them are in there. Try the folder your samples are in".into();
            }
            return Task::none();
        }
        let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        for (was, now) in &found {
            // (beside the song, it's said from there: they can move together)
            let near = base.as_ref().and_then(|b| now.strip_prefix(b).ok()).unwrap_or(now);
            for s in self.set.sounds.iter_mut().filter(|s| s.path == *was) {
                s.path = near.to_string_lossy().into_owned();
            }
            for t in &mut self.set.tracks {
                if let Instrument::Sampler { sample: Some(r), .. } = &mut t.instrument {
                    for f in r.files_mut().into_iter().filter(|f| *f == was) {
                        *f = now.to_string_lossy().into_owned();
                    }
                }
            }
        }
        self.dirty = true;
        let (n, left) = (found.len(), self.lost.len().saturating_sub(found.len()));
        let s = |n: usize| if n == 1 { "" } else { "s" };
        self.status = match left {
            0 => format!("Found {n} sound{} that had moved. Save to keep them", s(n)),
            _ => format!("Found {n} sound{}. {left} still missing", s(n)),
        };
        self.load_sounds()
    }

    /// The word about missing sounds, till they're found or it's put away.
    /// How far a recording's been taken apart.
    fn apart_view(&self) -> Option<Element<'_, Message>> {
        let done = self.apart.as_ref()?.load(std::sync::atomic::Ordering::Relaxed).min(1000);
        let line = iced::widget::row![
            iced::widget::text(format!("Taking it apart: {}%", done / 10)).size(13).font(style::SANS).width(170),
            iced::widget::progress_bar(0.0..=1000.0, done as f32).length(260).girth(4),
            arrange::small("Stop", false, style::ROSE(), Message::PartsStop),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        Some(container(line).padding([6, 12]).width(Fill).style(style::panel).into())
    }

    /// What didn't come over from another DAW, until it's been read.
    fn came_view(&self) -> Option<Element<'_, Message>> {
        use iced::widget::text;
        let line = iced::widget::row![
            text(self.came.as_deref()?).size(13).font(style::SANS).color(style::AMBER()),
            iced::widget::Space::new().width(Fill),
            arrange::small("Got it", false, style::VIOLET(), Message::CameRead),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        Some(container(line).padding([6, 12]).width(Fill).style(style::panel).into())
    }

    fn lost_view(&self) -> Option<Element<'_, Message>> {
        use arrange::small;
        use iced::widget::text;
        use style::{AMBER, DIM, MINT, SANS, VIOLET};
        if self.lost.is_empty() || !self.lost_shown {
            return None;
        }
        // (only what this song still has a use for: it may be another by now)
        let plays = |t: &crate::model::Track, p: &str| match &t.instrument {
            Instrument::Sampler { sample: Some(r), .. } => r.files().iter().any(|f| *f == p),
            _ => false,
        };
        let used =
            |p: &&String| self.set.sounds.iter().any(|s| s.path == **p) || self.set.tracks.iter().any(|t| plays(t, p));
        let names: Vec<&str> = self.lost.iter().filter(used).map(|p| crate::lost::name(p)).collect();
        let what = match &names[..] {
            [one] => format!("{one} is missing"),
            [a, b] => format!("{a} and {b} are missing"),
            [a, b, rest @ ..] => format!("{a}, {b} and {} more sounds are missing", rest.len()),
            [] => return None,
        };
        let line = iced::widget::row![
            text(what).size(13).font(SANS).color(AMBER()),
            text("Moved? Choose a folder, and Prismo looks all through it").size(12).font(SANS).color(DIM()),
            iced::widget::Space::new().width(Fill),
            small("Look in a folder…", true, MINT(), Message::FindLost),
            small("Not now", false, VIOLET(), Message::LostLater),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        Some(container(line).padding([6, 12]).width(Fill).style(style::panel).into())
    }

    /// Read the set's sounds into the pool (on a worker).
    fn load_sounds(&mut self) -> Task<Message> {
        let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_default();
        crate::mine::locate(&mut self.set, &base);
        self.sync();
        let want: Vec<(u64, PathBuf)> = self
            .set
            .sounds
            .iter()
            .filter(|s| !self.pool.sounds.contains_key(&s.id))
            .map(|s| (s.id, resolve(&base, &s.path)))
            .collect();
        if want.is_empty() {
            return self.see_whats_lost();
        }
        let rate = self.rate;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    want.into_iter().map(|(id, p)| (id, pool::load(&p, rate).map(Arc::new))).collect()
                })
                .await
                .unwrap_or_default()
            },
            Message::SoundsLoaded,
        )
    }

    /// Turn a clip into audio where it is. A recording keeps its place, with its fades, pitch and
    /// stretching made part of it. Notes, played by the track with its effects, go on a track of
    /// their own beneath, and the clip they came from is muted.
    /// A recording's parts, on tracks of their own in a group under it, which is quiet from now on.
    fn lay_parts(&mut self, id: u64, files: Vec<(PathBuf, Arc<Audio>)>) {
        let Some((track, clip)) = self.set.clip(id).map(|(t, c)| (t.clone(), c.clone())) else { return };
        let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let mut sounds = vec![];
        let mut first = None;
        self.edit(|s| {
            let group = s.add_track_of(&format!("{} parts", clip.name), Kind::Group, Instrument::kit());
            let mut made = vec![group];
            for ((path, _), name) in files.iter().zip(crate::parts::NAMES) {
                let stored = base.as_ref().and_then(|b| path.strip_prefix(b).ok()).unwrap_or(path);
                let sound = s.new_id();
                s.sounds.push(Sound { id: sound, name: name.into(), path: stored.to_string_lossy().into_owned() });
                sounds.push(sound);
                let t = s.add_track_of(name, Kind::Audio, Instrument::kit());
                made.push(t);
                let new = s.add_clip(t, clip.start, clip.length);
                if let Some(c) = new.and_then(|n| s.clip_mut(n)) {
                    let audio = clip.audio.clone().map(|a| AudioPart { sound, ..a });
                    *c = crate::model::Clip { id: c.id, name: name.into(), audio, takes: vec![], ..clip.clone() };
                }
                if let Some(t) = s.track_mut(t) {
                    t.output = Some(group);
                }
            }
            // they go on through what the track had, at its level
            if let Some(g) = s.track_mut(group) {
                (g.volume, g.pan, g.output) = (track.volume, track.pan, track.output);
            }
            if let Some(c) = s.clip_mut(id) {
                c.mute = true;
            }
            // beside where it was
            let mut moved: Vec<_> = s.tracks.iter().filter(|t| made.contains(&t.id)).cloned().collect();
            s.tracks.retain(|t| !made.contains(&t.id));
            moved.sort_by_key(|t| made.iter().position(|m| *m == t.id));
            let at = s.tracks.iter().position(|t| t.id == track.id).map_or(s.tracks.len(), |i| i + 1);
            s.tracks.splice(at..at, moved);
            first = made.get(1).copied();
        });
        for (sound, (_, a)) in sounds.into_iter().zip(files) {
            self.pool.sounds.insert(sound, a);
        }
        self.track = first;
        self.send_pool();
        self.status = "In four parts, on tracks of their own. The whole recording is muted".into();
    }

    fn to_audio(&mut self, id: u64) {
        let Some((t, c)) = self.set.clip(id) else { return };
        let (track, clip) = (t.clone(), c.clone());
        let notes = clip.audio.is_none();
        let mut alone = self.set.clone();
        alone.tracks.retain(|x| x.id == track.id);
        alone.master.devices.clear();
        alone.master.mods.clear();
        alone.master.automation.clear();
        (alone.master.volume, alone.master.pan, alone.master.mute) = (0.0, 0.0, false);
        let Some(x) = alone.tracks.first_mut() else { return };
        x.clips.retain(|c| c.id == id);
        x.clips.iter_mut().for_each(|c| c.mute = false);
        x.slots.clear();
        x.sends.clear();
        (x.volume, x.pan, x.mute, x.solo, x.output) = (0.0, 0.0, false, false, None);
        // (its fader and pan go on being the track's)
        let fader = |g: &Target| matches!(g, Target::Volume | Target::Pan | Target::Send { .. });
        x.automation.retain(|l| !fader(&l.target));
        x.mods.iter_mut().for_each(|m| m.routes.retain(|r| !fader(&r.target)));
        if !notes {
            x.devices.clear();
            x.automation.clear();
            x.mods.clear();
        }
        let mut pool = self.pool.clone();
        audio::fill_variants(&alone, &mut pool);
        let all = audio::bounce(&alone, &pool, self.rate, if notes { 6.0 } else { 0.0 });
        let at = |b: f64| ((time::seconds(&self.set, b) * self.rate).round() as usize * 2).min(all.len());
        let (from, to) = (at(clip.start), at(clip.start + clip.length));
        // what rings on after its end, till it can't be heard
        let rings = all[to..].iter().rposition(|v| v.abs() > 5e-4).map_or(to, |i| to + i / 2 * 2 + 2);
        let mut sound = all[from..if notes { rings.max(to) } else { to }].to_vec();
        if sound.is_empty() {
            self.status = "There's nothing to hear in it".into();
            return;
        }
        let long = sound.len() / 2;
        let end = (0.005 * self.rate) as usize;
        for (i, f) in sound.chunks_exact_mut(2).enumerate().skip(long.saturating_sub(end)) {
            let g = (long - i) as f32 / end as f32;
            f[0] *= g;
            f[1] *= g;
        }
        let dir = self.recordings_dir();
        let path = crate::mine::free_path(&dir, &format!("{} audio", clip.name));
        if let Err(e) = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| pool::write_wav(&path, &sound, self.rate as u32))
        {
            self.status = format!("Couldn't write it: {e}");
            return;
        }
        let base = self.path.as_ref().and_then(|p| p.parent());
        let stored = base.and_then(|b| path.strip_prefix(b).ok()).unwrap_or(&path).to_string_lossy().into_owned();
        let steady = time::steady(&self.set, clip.start, clip.start + clip.length);
        let tempo = steady.then(|| time::tempo_at(&self.set, clip.start));
        let last = time::beat_at(&self.set, time::seconds(&self.set, clip.start) + long as f64 / self.rate);
        let (mut new, mut made) = (0, id);
        self.edit(|s| {
            new = s.new_id();
            s.sounds.push(Sound { id: new, name: clip.name.clone(), path: stored });
            let part = AudioPart { sound: new, warp: tempo, ..Default::default() };
            if !notes {
                if let Some(c) = s.clip_mut(id) {
                    c.audio = Some(part);
                    c.looped = None;
                    c.takes.clear();
                }
                return;
            }
            let (tid, cid) = (s.new_id(), s.new_id());
            let mut t = crate::model::Track {
                id: tid,
                name: format!("{} audio", track.name),
                kind: Kind::Audio,
                instrument: Instrument::kit(),
                arm: false,
                ..track.clone()
            };
            t.slots.clear();
            t.devices.clear();
            t.mods.clear();
            t.note_fx.clear();
            t.hears = None;
            t.mine = None;
            t.automation.retain(|l| fader(&l.target));
            // (a fader the clip moved is in the sound already)
            for x in clip.carries.iter().filter(|x| !x.points.is_empty()) {
                match x.target {
                    Target::Volume => t.volume = 0.0,
                    Target::Pan => t.pan = 0.0,
                    _ => continue,
                }
                t.automation.retain(|l| l.target != x.target);
            }
            t.clips = vec![Clip {
                id: cid,
                length: (last - clip.start).max(0.25),
                notes: vec![],
                moved: vec![],
                carries: vec![],
                takes: vec![],
                looped: None,
                script: None,
                audio: Some(part),
                ..clip.clone()
            }];
            let i = s.tracks.iter().position(|x| x.id == track.id).map_or(s.tracks.len(), |i| i + 1);
            s.tracks.insert(i, t);
            if let Some(c) = s.clip_mut(id) {
                c.mute = true;
            }
            made = cid;
        });
        self.pool.sounds.insert(new, Arc::new(Audio::new(sound)));
        self.send_pool();
        self.selected = vec![made];
        self.status = if notes {
            "It's audio now, on a track beneath. The notes are still there, muted".into()
        } else {
            "It's one piece of audio now".into()
        };
    }

    /// Whether there's somewhere to listen privately.
    pub(crate) fn can_cue(&self) -> bool {
        self.output.as_ref().is_some_and(|o| o.cue)
    }

    /// The open recording's tempo, for its field.
    fn warp_said(&mut self) {
        let part = self.open_clip().and_then(|(_, c)| c.audio.as_ref()).map(|p| (p.sound, p.warp));
        let Some((sound, warp)) = part else { return };
        self.warp_text = warp.map(|b| format!("{b:.1}")).unwrap_or_default();
        if self.hits.0 != sound
            && let Some(a) = self.pool.sounds.get(&sound)
        {
            self.hits = (sound, crate::stretch::starts(&a.data, self.rate));
        }
    }

    /// Stretch what warped clips need (on a worker).
    fn make_variants(&mut self) -> Task<Message> {
        let mut want = audio::wanted_variants(&self.set, &self.pool);
        want.retain(|j| !self.making.contains(&j.key));
        if want.is_empty() {
            return Task::none();
        }
        for j in &want {
            self.making.insert(j.key);
        }
        let jobs: Vec<(pool::Job, Arc<Audio>)> =
            want.into_iter().filter_map(|j| self.pool.sounds.get(&j.key.sound).cloned().map(|a| (j, a))).collect();
        let rate = self.rate;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    jobs.into_iter().map(|(v, a)| (v.key, Arc::new(pool::make_variant(&a, &v, rate)))).collect()
                })
                .await
                .unwrap_or_default()
            },
            Message::VariantsMade,
        )
    }

    /// Audio files into the set: a sound each, a clip each at the playhead, on the selected
    /// audio track (or new ones).
    /// Audio made from the song itself: it's in time already.
    /// An effect's settings, or a whole chain, by name.
    fn use_fx(&mut self, of: FxOf, name: &str) -> Task<Message> {
        match of {
            FxOf::One(id) => {
                let Some(kind) = self.set.device(id).map(|(_, d)| d.kind.clone()) else { return Task::none() };
                let Some(from) = crate::presets::get(Some(&kind), name).and_then(|v| v.into_iter().next()) else {
                    self.status = format!("Couldn't find {name}");
                    return Task::none();
                };
                self.edit(|s| {
                    if let Some(d) = s.device_mut(id) {
                        d.params = from.params;
                    }
                });
                self.status = name.into();
                Task::none()
            }
            FxOf::All(track) => {
                let none = (name == "None").then(Vec::new);
                let Some(new) = none.or_else(|| crate::presets::get(None, name)) else {
                    self.status = format!("Couldn't find {name}");
                    return Task::none();
                };
                // trying one after another: each takes the last one's place
                let old = self.chain_put.take().filter(|p| p.0 == track).map(|p| p.1).unwrap_or_default();
                let mut ids = vec![];
                self.edit(|s| {
                    let new: Vec<_> = new.into_iter().map(|d| crate::model::Device { id: s.new_id(), ..d }).collect();
                    ids = new.iter().map(|d| d.id).collect();
                    let Some(t) = s.track_mut(track) else { return };
                    let at = t.devices.iter().position(|d| old.contains(&d.id)).unwrap_or(t.devices.len());
                    t.devices.retain(|d| !old.contains(&d.id));
                    let at = at.min(t.devices.len());
                    t.devices.splice(at..at, new);
                    t.automation
                        .retain(|l| !matches!(l.target, Target::Device { device, .. } if old.contains(&device)));
                });
                self.chain_put = Some((track, ids));
                self.chain_name = name.into();
                if name == "None" {
                    let whole = track == self.set.master.id;
                    let was = if whole { "The song sounds as it was" } else { "It sounds as it was recorded" };
                    self.status = format!("Those effects are gone. {was}");
                    return Task::none();
                }
                let on = self.set.track(track).map(|t| t.name.clone()).unwrap_or_default();
                let shown = self.set.track(track).is_some_and(|t| self.ready_shown(t));
                self.status = if shown {
                    format!("{name} is on {on}. Press Play to hear it, and “None” to take it off")
                } else {
                    format!("{name} is on {on}. Undo ({}) takes it off", tips::keys("Cmd+Z"))
                };
                // (the others stay in sight, to be tried)
                if shown {
                    return Task::none();
                }
                self.show_newest(track)
            }
        }
    }

    /// What a looper's playing, as a clip on a track of its own, where it was played.
    fn loop_to_song(&mut self, device: u64) {
        let Some((sound, beats, from)) = crate::effects::looper(device).and_then(|f| f.take()) else {
            self.status = "There's no loop yet. Press Record first".into();
            return;
        };
        let dir = self.recordings_dir();
        let path = crate::mine::free_path(&dir, "Loop");
        if let Err(e) = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| pool::write_wav(&path, &sound, self.rate as u32))
        {
            self.status = format!("Couldn't write it: {e}");
            return;
        }
        let (here, playhead) = (self.track, self.playhead);
        let bpm = beats as f64 * 60.0 * self.rate / (sound.len() / 2) as f64;
        self.track = None;
        self.playhead = from.max(0.0);
        let _ = self.own_audio(vec![(path, Ok(Arc::new(Audio::new(sound))))]);
        self.playhead = playhead;
        let new = self.track;
        self.track = here;
        if let Some(c) = new.and_then(|t| self.set.track(t)).and_then(|t| t.clips.first()).map(|c| c.id) {
            let beats = (beats as f64 * 1000.0).round() / 1000.0;
            // (as one step with adding it)
            self.gesture(|s| {
                if let Some(c) = s.clip_mut(c) {
                    c.length = beats;
                    c.looped = Some(crate::model::Looped { start: 0.0, end: beats, from: 0.0 });
                    if let Some(a) = &mut c.audio {
                        a.warp = Some(bpm);
                    }
                }
            });
            let _ = self.act(Message::Released);
        }
        if let Some(f) = crate::effects::looper(device) {
            f.ask(crate::effects::Ask::Clear);
        }
        let bar = time::position(&self.set, from.max(0.0)).0;
        self.status =
            format!("It's in your song on a track of its own, from bar {bar}. Drag its end to play it longer");
    }

    fn own_audio(&mut self, files: Vec<(PathBuf, Result<Arc<Audio>, String>)>) -> Task<Message> {
        self.own_sound = true;
        let task = self.update(Message::AudioLoaded(files));
        self.own_sound = false;
        task
    }

    fn add_audio_files(&mut self, files: Vec<(PathBuf, Result<Arc<Audio>, String>)>) {
        let (on, at) = self.drop.take().unwrap_or((self.track, self.playhead));
        let mut target = on.filter(|t| self.set.track(*t).is_some_and(|x| x.kind == Kind::Audio));
        let mut failed = vec![];
        let mut added = Vec::new();
        for (path, a) in files {
            match a {
                Ok(a) => added.push((path, a)),
                Err(e) => failed.push(format!("Couldn't bring in {}: {}", file_name(&path), why::why(&e))),
            }
        }
        if added.is_empty() {
            if !failed.is_empty() {
                self.status = few(&failed);
            }
            self.launcher.into = None;
            return;
        }
        let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let rate = self.rate;
        let mut new_sounds = vec![];
        // a loop comes in keeping time with the song, or sets the pace of an empty one
        let loops: Vec<Option<(f64, f64)>> = added
            .iter()
            .map(|(p, a)| {
                let name = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                (!self.own_sound).then(|| crate::tempo::of_loop(&name, &a.data, rate)).flatten()
            })
            .collect();
        let empty = self.set.all_tracks().all(|t| t.clips.is_empty()) && self.set.tempo_changes.is_empty();
        let mut said = None;
        let mut made = vec![];
        let mut own = 0;
        let in_grid = self.view == View::Clips;
        self.edit(|s| {
            if empty && let Some((bpm, _)) = loops.iter().flatten().next() {
                s.tempo = (bpm * 10.0).round() / 10.0;
            }
            for ((path, a), found) in added.iter().zip(&loops) {
                let id = s.new_id();
                let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Sound".into());
                let stored = match &base {
                    Some(b) => path
                        .strip_prefix(b)
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_else(|_| path.to_string_lossy().into_owned()),
                    None => path.to_string_lossy().into_owned(),
                };
                s.sounds.push(Sound { id, name: name.clone(), path: stored });
                let secs = a.frames as f64 / rate;
                let end = match found {
                    Some((_, beats)) => at + beats,
                    None => time::beat_at(s, time::seconds(s, at) + secs),
                };
                // on the chosen track if there's room there, and if not on one of its own: two at once
                // on a track hide each other
                let room = |t: &u64| {
                    let over = |c: &Clip| c.start < end - 1e-6 && at < c.start + c.length - 1e-6;
                    s.track(*t).is_some_and(|t| !t.clips.iter().any(over))
                };
                let track = match target.filter(room) {
                    Some(t) => t,
                    None => {
                        let t = s.add_track_of(&name, Kind::Audio, Instrument::kit());
                        own += 1;
                        t
                    }
                };
                target = Some(track);
                if let Some((bpm, _)) = found {
                    said = Some(match (empty, (bpm - s.tempo).abs() < 0.06) {
                        (true, _) => format!("{name} is a loop at {bpm:.0} BPM, so your song is now too"),
                        (_, true) => format!("{name} is a loop at {bpm:.0} BPM, the same as your song"),
                        _ => format!("{name} is a loop at {bpm:.0} BPM, stretched to your {:.0}", s.tempo),
                    });
                }
                if let Some(c) = s.add_clip(track, at, (end - at).max(0.25)) {
                    made.push(c);
                    let clip = s.clip_mut(c).unwrap();
                    clip.name = name;
                    clip.audio = Some(AudioPart {
                        sound: id,
                        offset: 0.0,
                        gain: 0.0,
                        fade_in: 0.0,
                        fade_out: 0.0,
                        reverse: false,
                        warp: found.map(|f| f.0),
                        transpose: 0.0,
                        ..Default::default()
                    });
                    // (a loop that a song begins with goes on as long as that goes round)
                    if empty && found.is_some() && !in_grid {
                        edit::fill_loop(s, c);
                    }
                }
                new_sounds.push((id, a.clone()));
            }
        });
        for (id, a) in new_sounds {
            self.pool.sounds.insert(id, a);
        }
        self.track = target;
        for c in made {
            self.into_square(c);
        }
        self.send_pool();
        self.tempo = format!("{:.1}", self.set.tempo);
        self.status = match (failed.is_empty(), said, added.len()) {
            (false, ..) => few(&failed),
            (_, _, n) if n > 1 && own + 1 >= n => format!("Added {n} sounds, each on a track of its own"),
            (_, Some(s), _) => s,
            (_, _, 1) => "Added the sound. It isn't a loop, so it plays at its own speed".into(),
            (_, _, n) => format!("Added {n} sounds"),
        };
    }

    /// The playhead, meters, recordings and analyzers, every frame.
    /// A control's value as set (not as automation plays it).
    fn static_value(&self, track: u64, target: &Target) -> Option<f32> {
        let t = self.set.track(track)?;
        match target {
            Target::Volume => Some(t.volume),
            Target::Pan => Some(t.pan),
            Target::Send { to } => t.sends.iter().find(|s| s.to == *to).map(|s| s.level),
            Target::Device { device, param } => t.devices.iter().find(|d| d.id == *device)?.params.get(*param).copied(),
            Target::Instrument { id } => {
                let i = crate::params::index_of(&t.instrument, id)?;
                Some(t.instrument.at(id, crate::params::instrument(&t.instrument)[i].def))
            }
            Target::Knob { knob } => t.mods.iter().find(|m| m.id == *knob)?.turned(),
        }
    }

    /// Latch and write: keep writing while it plays.
    fn keep_writing(&mut self) {
        if !self.playing {
            return;
        }
        match self.auto_mode {
            AutoMode::Latch => {
                if self.latched.is_empty() {
                    return;
                }
                for (t, g, v) in self.latched.clone() {
                    self.put_point(t, g, v);
                }
                self.dirty = true;
                self.sync();
            }
            AutoMode::Write => {
                let Some(id) = self.track else { return };
                let targets: Vec<Target> = self
                    .set
                    .track(id)
                    .map(|t| t.automation.iter().filter(|l| l.on).map(|l| l.target.clone()).collect())
                    .unwrap_or_default();
                if targets.is_empty() {
                    return;
                }
                for g in targets {
                    if let Some(v) = self.static_value(id, &g) {
                        self.put_point(id, g, v);
                    }
                }
                self.dirty = true;
                self.sync();
            }
            _ => {}
        }
    }

    /// What the strip under this clip's notes shows (what was chosen, if it's there to show).
    pub fn under_now(&self, c: &Clip) -> roll::Under {
        if roll::Under::all(c, self.mpe).contains(&self.under) { self.under } else { roll::Under::Velocity }
    }

    /// A controller message: learning, mappings, and the script's handlers.
    fn midi_in(&mut self, m: [u8; 3]) {
        // (a clock ticking isn't somebody playing)
        if m[0] < 0xf0 {
            self.touched = Some(std::time::Instant::now());
        }
        if let Some(s) = &self.script {
            let _ = s.tx.send(crate::script::ToScript::Midi(m));
        }
        if m[0] & 0xf0 == 0x90
            && m[2] > 0
            && let Some(why) = self.keys_unheard()
        {
            self.status = why;
        }
        if m[0] & 0xf0 != 0xb0 {
            return;
        }
        let (ch, cc, v) = ((m[0] & 0x0f) + 1, m[1], m[2] as f32 / 127.0);
        if let Some((track, target)) = self.learn.take() {
            let name = timeline::target_name(&self.set, track, &target);
            self.edit(|s| {
                s.mappings.retain(|x| !(x.channel == ch && x.cc == cc));
                s.mappings.push(crate::model::Mapping { channel: ch, cc, track, target });
            });
            self.learn_armed = false;
            self.status = format!("That knob turns {name} from now on. Setup lists it, to undo");
            return;
        }
        let maps: Vec<(u64, Target)> = self
            .set
            .mappings
            .iter()
            .filter(|x| x.channel == ch && x.cc == cc)
            .map(|x| (x.track, x.target.clone()))
            .collect();
        for (track, target) in maps {
            let Some((_, range, _)) = self.set.track(track).and_then(|t| plan::range_of(t, &target)) else { continue };
            let value = range.moved(range.min, v);
            self.set_control(track, &target, value);
            self.write_auto(track, target, value);
            self.dirty = true;
        }
    }

    /// Set a control where it rests (as a knob would).
    fn set_control(&mut self, track: u64, target: &Target, value: f32) {
        let Some(t) = self.set.track_mut(track) else { return };
        match target {
            Target::Volume => t.volume = value,
            Target::Pan => t.pan = value,
            Target::Send { to } => {
                if let Some(s) = t.sends.iter_mut().find(|s| s.to == *to) {
                    s.level = value;
                }
            }
            Target::Device { device, param } => {
                if let Some(p) = t.devices.iter_mut().find(|d| d.id == *device).and_then(|d| d.params.get_mut(*param)) {
                    *p = value;
                }
            }
            Target::Instrument { id } => t.instrument.set_value(id, value),
            Target::Knob { knob } => {
                if let Some(m) = t.mods.iter_mut().find(|m| m.id == *knob) {
                    m.source = Source::Knob { value };
                }
            }
        }
    }

    fn tick(&mut self) -> Task<Message> {
        let led = self.lead_tick();
        self.net_tick(false);
        self.keep_writing();
        let mut incoming = Vec::new();
        self.hear_wires(&mut incoming);
        self.decks_tick();
        self.trips();
        self.hear_bluetooth(&mut incoming);
        self.grid_tick();
        if !incoming.is_empty() {
            for m in incoming {
                self.midi_in(m);
            }
            self.sync();
        }
        if let Some((i, at, last)) = self.snap_at {
            // reached the bar, or went round the loop (which ends on one)
            if self.playhead >= at - 1e-3 || self.playhead < last - 1e-3 {
                self.snap_at = None;
                return self.update(Message::SnapshotRecall(i));
            }
            self.snap_at = Some((i, at, self.playhead));
        }
        // plugins' main-thread chores, and what their windows ask
        let mut tasks = Vec::new();
        let mut restarted = vec![];
        for (owner, p) in &self.plugins {
            p.idle();
            if p.take_restarts() > 0 {
                restarted.push(p.info.name.clone());
            }
            if p.take_dirty() {
                self.dirty = true;
            }
            let (resize, closed) = p.gui_requests();
            if let Some(id) = self.windows.iter().find(|(_, o)| *o == owner).map(|(id, _)| *id) {
                if let Some((w, h)) = resize {
                    tasks.push(iced::window::resize(id, iced::Size::new(w as f32, h as f32)));
                }
                if closed {
                    tasks.push(iced::window::close(id));
                }
            }
        }
        if !restarted.is_empty() {
            self.status = format!("{} crashed and was started again", restarted.join(", "));
        }
        self.tick_audio();
        self.lay_played(false);
        self.heed_silence();
        tasks.push(led);
        Task::batch(tasks)
    }

    fn tick_audio(&mut self) {
        let watch = self.watched();
        let focus = self.playable().map_or(u64::MAX, |t| t.id);
        let Some(p) = &mut self.player else { return };
        p.collect();
        let was = std::mem::replace(&mut self.playhead, p.shared.beat());
        if self.recording && self.playhead < was - 0.01 {
            self.rec_rounds += 1;
        }
        if !self.recording {
            // (just asked to play, it may not have begun: that's not to be taken for having stopped)
            let now = p.shared.playing();
            let begun = now || self.asked.is_none_or(|t| t.elapsed() > Duration::from_millis(400));
            if begun {
                self.asked = None;
                self.playing = now;
            }
        }
        let mut loudest = 0.0f32;
        for i in 0..self.plan.slots.len().min(self.meters.len()) {
            let (l, r) = p.shared.take_meter(i);
            if i + 1 == self.plan.slots.len() {
                loudest = l.max(r);
            }
            let m = &mut self.meters[i];
            *m = (l.max(m.0 * 0.85), r.max(m.1 * 0.85));
        }
        self.lufs = p.shared.lufs();
        self.load = self.load * 0.9 + p.shared.load() * 0.1;
        while let Ok(n) = p.notes.pop() {
            self.rec_notes.push(n);
        }
        if self.recording {
            self.rec_audio_from = p.shared.rec_from();
        }
        while let Ok(x) = p.audio.pop() {
            // a frame of each track in turn, left and right
            if !self.rec_files.is_empty() {
                let i = self.rec_frames / 2 % self.rec_files.len();
                if let Some(w) = &mut self.rec_files[i].w {
                    let _ = w.write_sample(x);
                }
                let (f, each) = (&mut self.rec_files[i], self.rate as usize * 2 / WAVES);
                f.coming = (f.coming.0.max(x.abs()), f.coming.1 + 1);
                if f.coming.1 >= each {
                    f.wave.push(std::mem::take(&mut f.coming).0);
                }
                self.rec_frames += 1;
            }
        }
        if self.playing {
            self.peaked(loudest);
        }
        // the count's over
        if self.recording
            && self.rec_from.is_some_and(|f| self.playhead >= f)
            && (self.status.ends_with(THEN_PLAY) || self.status == RUN_UP)
        {
            self.status = self.recording_line();
        }
        // what the script thread says
        let mut calls = vec![];
        if let Some(s) = &self.script {
            while let Ok(m) = s.rx.try_recv() {
                match m {
                    crate::script::FromScript::Calls(c) => calls.extend(c),
                    crate::script::FromScript::Log(l) => self.script_log.extend(l),
                    crate::script::FromScript::Loops(l) => self.loops = l,
                }
            }
        }
        if self.script_log.len() > 400 {
            self.script_log.drain(..self.script_log.len() - 400);
        }
        if !calls.is_empty() {
            self.apply_calls(calls);
        }
        let Some(p) = &mut self.player else { return };
        // follow the playhead
        let visible = 1100.0 / self.zoom as f64;
        if self.playing && (self.playhead < self.scroll || self.playhead > self.scroll + visible) {
            self.scroll = (self.playhead - visible * 0.1).max(0.0);
        }
        // what the watched device hears
        if focus != self.focus {
            self.focus = focus;
            p.send(Command::Focus(focus));
        }
        if watch != self.watching {
            self.watching = watch;
            p.send(Command::Watch(watch));
            self.tap.clear();
            self.tap_loudness.reset();
        }
        let mut fresh = Vec::new();
        while let Ok(x) = p.tap.pop() {
            fresh.push(x);
        }
        if !fresh.is_empty() {
            let st: Vec<f32> = fresh.iter().flat_map(|x| [*x, *x]).collect();
            self.tap_loudness.feed(&st);
            self.tap_lufs = self.tap_loudness.short;
            self.tap.extend(fresh);
            let keep = 4096;
            if self.tap.len() > keep {
                self.tap.drain(..self.tap.len() - keep);
            }
            self.analyze();
        }
    }

    /// The device (or track) the panel shows an analyzer for.
    fn watched(&self) -> u64 {
        let Some(t) = self.track.and_then(|t| self.set.track(t)) else { return u64::MAX };
        if self.view == View::Studio {
            return t.id;
        }
        if !(self.panel && self.tab == Tab::Devices) {
            return u64::MAX;
        }
        t.devices
            .iter()
            .find(|d| crate::devices::spec(&d.kind).is_some_and(|s| s.analyzer || s.sidechain || s.kind == "limiter"))
            .map(|d| d.id)
            .unwrap_or(u64::MAX)
    }

    fn analyze(&mut self) {
        let n = 2048;
        if self.tap.len() < n {
            return;
        }
        let x = &self.tap[self.tap.len() - n..];
        // spectrum: a Hann window and an FFT, in dB, on a log scale of 96 bands
        let mut planner = rustfft::FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(n);
        let mut buf: Vec<rustfft::num_complex::Complex<f32>> = x
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos();
                rustfft::num_complex::Complex::new(v * w, 0.0)
            })
            .collect();
        fft.process(&mut buf);
        let rate = self.rate as f32;
        let bands = 96;
        let mut spec = vec![-90f32; bands];
        for (b, s) in spec.iter_mut().enumerate() {
            let lo = 20.0 * (1000f32).powf(b as f32 / bands as f32);
            let hi = 20.0 * (1000f32).powf((b + 1) as f32 / bands as f32);
            let (i0, i1) = (
                (lo / rate * n as f32) as usize,
                ((hi / rate * n as f32) as usize).max((lo / rate * n as f32) as usize + 1),
            );
            let mut m = 0f32;
            for k in i0..i1.min(n / 2) {
                m = m.max(buf[k].norm());
            }
            *s = 20.0 * (m * 4.0 / n as f32).max(1e-6).log10();
        }
        for (old, new) in self.spectrum.iter_mut().zip(spec.iter()) {
            *old = new.max(*old - 3.0);
        }
        if self.spectrum.len() != bands {
            self.spectrum = spec;
        }
        // the tuner: YIN on the latest window
        self.tuner = yin(x, rate).map(|hz| {
            let a4 = self
                .track
                .and_then(|t| self.set.track(t))
                .and_then(|t| t.devices.iter().find(|d| d.kind == "tuner"))
                .and_then(|d| d.params.first().copied())
                .unwrap_or(440.0);
            let midi = 69.0 + 12.0 * (hz / a4).log2();
            let near = midi.round();
            (hz, roll::key_name(near.clamp(0.0, 127.0) as u8), (midi - near) * 100.0)
        });
    }

    /// End a recording: notes into clips on armed instrument tracks, audio into a file and clips
    /// on armed audio tracks, all as one edit.
    fn finish_recording(&mut self) {
        self.clicking = false;
        self.tick_audio();
        self.lay_played(true);
        let laid = self.laid();
        self.status.clear();
        let end = self.playhead;
        let (ls, le) = (self.set.loop_start, self.set.loop_end);
        let rounds = self.rec_rounds;
        let cut = |passes: usize| passes > 1 && passes == rounds + 1 && end < le - (le - ls) * 0.03;
        type Played = (u64, Vec<(f64, Note)>, Option<Vec<Vec<(f64, Note)>>>, Vec<crate::model::Moved>);
        // each armed track has what was played on the keyboard that plays it
        let played: Vec<Played> = self
            .set
            .tracks
            .iter()
            .filter(|t| t.arm && t.kind == Kind::Instrument)
            .map(|t| {
                let own = |n: &&RecNote| audio::takes_from(&self.set, t, n.who);
                let all: Vec<RecNote> = self.rec_notes.iter().filter(own).cloned().collect();
                // going round the loop: each time round is a take
                let passes = all.iter().map(|n| n.pass).max().unwrap_or(0) as usize + 1;
                let of = |p: usize| all.iter().filter(|n| n.pass as usize == p).cloned().collect::<Vec<_>>();
                let takes = (self.set.looping && passes > 1)
                    .then(|| (0..passes).map(|p| edit::pair_notes(&of(p), le)).collect::<Vec<_>>());
                // (stopped part-way round, there's only part of the last)
                let notes_in =
                    |p: &usize| all.iter().any(|n| n.pass as usize == *p && n.what == audio::Played::Note && n.on);
                let before = (0..passes - 1).rev().find(notes_in);
                let heard = before.filter(|_| cut(passes)).unwrap_or(passes - 1);
                let moves = edit::recorded_moves(&if takes.is_some() { of(heard) } else { all.clone() });
                (t.id, edit::pair_notes(&all, end), takes, moves)
            })
            .collect();
        let taken = std::mem::take(&mut self.rec_files);
        let frames = std::mem::take(&mut self.rec_frames) / 2 / taken.len().max(1);
        let from = self.rec_audio_from;
        let mut sounds = vec![];
        for TakeFile { track, file, w, .. } in taken {
            let Some(mut w) = w else { continue };
            // whole frames only, or the file can't be finished
            if w.len() % 2 == 1 {
                let _ = w.write_sample(0.0f32);
            }
            let done = w.finalize();
            if let (Err(e), true) = (&done, frames > 0) {
                // what there is of it is kept: it may still be saved by hand
                self.status = format!("Couldn't finish the recording ({e}). What there is: {}", file.display());
            } else if frames > 0 && self.set.track(track).is_none() {
                self.status = format!("Its track is gone. The recording is in {}", file.display());
            } else if frames > 0 {
                // read back: a long take streams from disk
                match pool::load(&file, self.rate) {
                    Ok(a) => sounds.push((track, file, Arc::new(a))),
                    Err(e) => self.status = format!("Couldn't read the recording back: {e}"),
                }
            } else {
                self.status = "Nothing was recorded: it was stopped before it began".into();
                let _ = std::fs::remove_file(&file);
            }
        }
        // (a Mac that hasn't let Prismo hear hands it silence, and says nothing)
        let mute = |a: &Audio| a.peaks.iter().all(|(lo, hi)| lo.abs().max(hi.abs()) < 2e-4);
        let silent = !sounds.is_empty() && sounds.iter().all(|(_, _, a)| mute(a));
        let how_loud = sounds.iter().find_map(|(_, _, a)| loud_or_quiet(a));
        let unplayed = laid.is_none()
            && !played.is_empty()
            && sounds.is_empty()
            && played.iter().all(|(_, notes, _, moves)| notes.is_empty() && moves.is_empty());
        let rate = self.rate;
        let shared = self.player.as_ref().map(|p| p.shared.clone());
        let late = |f: crate::model::From| shared.as_ref().map_or(0.0, |s| s.late(f));
        let base = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let mut new_sounds = vec![];
        let mut added = None;
        let mut made: Vec<u64> = vec![];
        let mut fresh = std::mem::take(&mut self.fresh);
        let mut over = (0, 0);
        self.edit(|s| {
            for (t, notes, note_takes, _) in &played {
                if notes.is_empty() {
                    continue;
                }
                // over what's there already, every time round adds to it (a beat built up a drum
                // at a time); on an empty stretch, each time round is a take to choose from
                let there = s.track(*t).is_some_and(|t| {
                    let over = |c: &Clip| notes.iter().any(|(at, _)| *at >= c.start - 0.06 && *at < c.start + c.length);
                    t.clips.iter().filter(|c| c.audio.is_none()).any(over)
                });
                if there {
                    let had: Vec<(u64, usize)> =
                        s.track(*t).map_or(vec![], |t| t.clips.iter().map(|c| (c.id, c.notes.len())).collect());
                    let into = edit::overdub(s, *t, &notes);
                    for c in &into {
                        // (what's played is put after what was there)
                        let from = had.iter().find(|h| h.0 == *c).map_or(0, |h| h.1);
                        let its = s.clip(*c).map_or(&[][..], |(_, c)| &c.notes[from..]);
                        fresh.extend(its.iter().map(|n| (*c, n.clone())));
                    }
                    let name = into.first().and_then(|c| s.clip(*c)).map(|(_, c)| c.name.clone()).unwrap_or_default();
                    let n = notes.len();
                    added = Some(format!("Added {n} note{} to {name}", if n == 1 { "" } else { "s" }));
                    continue;
                }
                match &note_takes {
                    Some(p) => {
                        made.extend(edit::add_takes(s, *t, p, ls, le, cut(p.len())));
                    }
                    None => {
                        made.extend(edit::add_recorded(s, *t, &notes));
                    }
                }
            }
            for (t, _, _, moves) in &played {
                edit::add_moves(s, *t, moves);
            }
            for (track, file, a) in &sounds {
                let id = s.new_id();
                let stored = base
                    .as_ref()
                    .and_then(|b| file.strip_prefix(b).ok())
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| file.to_string_lossy().into_owned());
                let name = s.track(*track).map_or("Recording".into(), |t| format!("{} take", t.name));
                s.sounds.push(Sound { id, name, path: stored });
                let late = late(s.track(*track).map(|t| t.from).unwrap_or_default());
                let mut new = edit::lay_recording(s, *track, id, from, a.frames as f64 / rate, late);
                if let Some(c) = new.filter(|_| !mute(a)) {
                    let sounds = s.sounds.clone();
                    let ours = |id: u64| sounds.iter().any(|x| x.id == id && x.recorded_here());
                    let (gone, kept) = edit::record_over(s, c, ours);
                    over = (over.0 + gone, over.1 + kept);
                } else if let Some(c) = new
                    && let Some((a, b)) = s.clip(c).map(|(_, c)| (c.start, c.start + c.length))
                    && let Some(t) = s.track_mut(*track)
                    && t.clips.iter().any(|x| x.id != c && x.start < b && x.start + x.length > a)
                {
                    // (silence would only hide what's there)
                    t.clips.retain(|x| x.id != c);
                    new = None;
                }
                made.extend(new);
                new_sounds.push((id, a.clone()));
            }
        });
        let mut lately = made.clone();
        for (c, _) in &fresh {
            if !lately.contains(c) {
                lately.push(*c);
            }
        }
        self.played = Some((lately, std::time::Instant::now()));
        self.fresh = fresh;
        // (with a clip looped to be built up, adding is what's meant; if it's only that the song goes
        // round, it may be another try)
        self.fresh_laid = laid.is_some() && self.looping.is_some();
        if let Some(a) = laid.clone().or(added) {
            self.status = a;
        } else if let Some(n) = made.iter().filter_map(|c| self.set.clip(*c)).map(|(_, c)| c.takes.len()).max() {
            let part = made
                .iter()
                .filter_map(|c| self.set.clip(*c))
                .any(|(_, c)| c.takes.last().is_some_and(|t| t.name.ends_with("(part)")));
            self.status = if over.1 > 0 {
                "This one plays now. Double-click the clip to go back to the one before".into()
            } else if over.0 > 0 {
                format!("Recorded in place of what was there. Undo ({}) brings that back", tips::keys("Cmd+Z"))
            } else if n > 1 && part {
                format!("Recorded {n} takes. The last whole one plays: double-click the clip to choose another")
            } else if n > 1 {
                format!("Recorded {n} takes, and the last one plays. Double-click the clip to choose another")
            } else {
                {
                    // (where it can't be seen, that's said)
                    let on = made.iter().find_map(|c| self.set.clip(*c)).map(|(t, _)| t.name.clone());
                    let there = match on.filter(|_| self.view != View::Arrange) {
                        Some(on) => format!("Recorded onto {on}, in Arrange"),
                        None => "Recorded".into(),
                    };
                    format!("{there}. Press Play to hear it, or Undo ({}) to try again", tips::keys("Cmd+Z"))
                }
            };
        }
        if let (false, Some(how)) = (silent, how_loud) {
            self.status = format!("{how}. To try again, press Undo ({}) first", tips::keys("Cmd+Z"));
        }
        if silent {
            self.status = format!("Couldn't hear anything. {}", mic_help());
        } else if unplayed && self.view != View::Clips {
            self.status = if self.piano {
                "Nothing was played. Press Record, then play with the letters: A is the first note"
            } else {
                "Nothing was played. Press Record, then play your keyboard, or press Keys to play with the letters"
            }
            .into();
        }
        if !new_sounds.is_empty() {
            self.pool.sounds.extend(new_sounds);
            self.send_pool();
        }
        self.rec_notes.clear();
        self.rec_from = None;
        self.grid_tick();
        self.lay_down(end);
        if self.view == View::Clips && self.status.is_empty() {
            self.status = "Nothing was recorded: no clip was started. To play one in, click an empty square, then \
                           press the red button"
                .into();
        }
    }

    /// How big things in a window are drawn: as asked, but never so big that the page doesn't fit.
    pub fn scale_window(&self, id: Option<iced::window::Id>) -> f32 {
        if id != self.main {
            return 1.0;
        }
        self.big.min(self.window.0 / 1100.0).min(self.window.1 / 700.0).max(1.0)
    }

    fn fit_size(&mut self) {
        let by = self.scale_window(self.main);
        self.size = (self.window.0 / by, self.window.1 / by);
    }

    /// How big everything was last asked to be.
    pub fn load_size(&mut self) {
        let said = std::fs::read_to_string(data_dir().join("size")).ok().and_then(|s| s.trim().parse::<f32>().ok());
        self.big = said.filter(|x| (1.0..=2.0).contains(x)).unwrap_or(1.0);
        self.fit_size();
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let keys = keyboard::listen().filter_map(shortcut);
        let closes = Subscription::batch([
            iced::window::close_events().map(Message::WindowClosed),
            iced::event::listen_with(|e, _, _| match e {
                iced::Event::Window(iced::window::Event::FileDropped(p)) => Some(Message::FileDropped(p)),
                // (always, and it's looked at here whether it lets go of anything: a click that's over at once
                // has the button up before what it picked up is known about)
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                    Some(Message::ButtonUp)
                }
                // a key let go of somewhere else is never heard about
                iced::Event::Window(iced::window::Event::Unfocused) => Some(Message::PianoOff),
                iced::Event::Window(iced::window::Event::Focused) => Some(Message::Front(true)),
                iced::Event::Window(iced::window::Event::Rescaled(s)) => Some(Message::Scale(s)),
                // only remembered: it's no reason to draw everything again
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: p }) => {
                    let bits = (p.x.to_bits() as u64) << 32 | p.y.to_bits() as u64;
                    POINTER.store(bits, std::sync::atomic::Ordering::Relaxed);
                    None
                }
                _ => None,
            }),
            Subscription::run(crate::opened::asked).map(|a| match a {
                crate::opened::Asked::Open(p) => Message::OpenPath(p),
                crate::opened::Asked::Quit => Message::Close(Close::Ask),
            }),
            iced::window::close_requests()
                .with(self.main)
                .filter_map(|(main, id)| (Some(id) == main).then_some(Message::Close(Close::Ask))),
            Subscription::run(crate::reader::heard).map(Message::Reader),
            iced::window::resize_events()
                .map(|(id, s)| (id, s))
                .with(self.main)
                .filter_map(|(main, (id, _))| (Some(id) == main).then_some(Message::Resizing(id))),
        ]);
        let making = if self.library.is_some() || self.apart.is_some() {
            iced::time::every(Duration::from_millis(250)).map(|_| Message::LibraryLook)
        } else {
            Subscription::none()
        };
        // (what's in the window is looked over only while there's someone it's for)
        let looking = if self.going_round() {
            iced::time::every(Duration::from_millis(150)).map(|_| Message::Look)
        } else {
            Subscription::none()
        };
        // (often enough for a film while it plays, and now and then to find the playhead moved)
        let film = if self.set.film.is_some() {
            let often = if self.playing { 16 } else { 80 };
            iced::time::every(Duration::from_millis(often)).map(|_| Message::FilmLook)
        } else {
            Subscription::none()
        };
        // (whether there's sound or not)
        let backup = iced::time::every(Duration::from_secs(4)).map(|_| Message::BackUp);
        let closes = Subscription::batch([closes, making, looking, film, backup]);
        if self.player.is_some() || !self.plugins.is_empty() || self.air.radio.is_some() {
            Subscription::batch([keys, closes, iced::time::every(Duration::from_millis(30)).map(|_| Message::Tick)])
        } else {
            Subscription::batch([keys, closes])
        }
    }

    /// What a window shows: the set in the main one; a plugin's own window draws the rest.
    pub fn view_window(&self, id: iced::window::Id) -> Element<'_, Message> {
        if Some(id) == self.main || self.main.is_none() {
            return self.view();
        }
        if Some(id) == self.screen.window {
            return self.film_picture();
        }
        container(iced::widget::Space::new()).width(Fill).height(Fill).into()
    }

    pub fn title_window(&self, id: iced::window::Id) -> String {
        if Some(id) == self.screen.window {
            return format!("{}: the film", self.set.name);
        }
        match self.windows.get(&id).and_then(|o| self.plugins.get(o)) {
            Some(p) => format!("{} · Prismo", p.info.name),
            None => self.title(),
        }
    }

    pub fn theme(&self) -> Theme {
        style::theme()
    }

    /// The pictures of what's being recorded: how loud each has been, this time round, up to now.
    pub(super) fn recording_waves(&self) -> Vec<(u64, &[f32])> {
        let Some((from, to)) = self.recording_span() else { return vec![] };
        let secs = time::seconds(&self.set, to) - time::seconds(&self.set, from);
        let n = (secs.max(0.0) * WAVES as f64) as usize;
        self.rec_files.iter().map(|f| (f.track, &f.wave[f.wave.len().saturating_sub(n)..])).collect()
    }

    pub fn recording_span(&self) -> Option<(f64, f64)> {
        // (been round once, it's from the start of the loop)
        let from = if self.rec_rounds > 0 { Some(self.set.loop_start) } else { self.rec_from };
        if self.recording { from.map(|f| (f, self.playhead.max(f))) } else { None }
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }
    /// A box for something small that's only taken once it's all written: with Enter, or a click elsewhere.
    fn written<'a>(
        &self,
        which: String,
        name: &str,
        now: &str,
        done: impl Fn(String) -> Message,
    ) -> say::TextField<'a> {
        let draft = self.draft.as_ref().filter(|d| d.0 == which).map(|d| d.1.clone());
        let field = say::text_input("", draft.as_deref().unwrap_or(now)).named(name);
        let field = field.on_input(move |t| Message::Draft(which.clone(), t));
        match draft {
            Some(t) => {
                let m = Message::Drafted(Box::new(done(t)));
                field.on_submit(m.clone()).on_leave(m, Message::DraftDrop)
            }
            None => field,
        }
    }

    /// Where to play from instead, when there's nothing more to hear from where the playhead is: silence
    /// would look like a fault.
    fn nothing_after(&self) -> Option<f64> {
        // (the grid, code and a film go on by themselves)
        if self.view == View::Clips || self.grid_going() || !self.loops.is_empty() || self.set.film.is_some() {
            return None;
        }
        let clips = self.set.tracks.iter().flat_map(|t| &t.clips).filter(|c| !c.mute);
        let end = clips.map(|c| c.start + c.length).reduce(f64::max)?;
        // (in the loop, it comes round again)
        let round = self.set.looping && self.playhead < self.set.loop_end - 1e-6;
        let start = if self.set.looping && self.set.loop_start < end { self.set.loop_start } else { 0.0 };
        (self.playhead >= end - 1e-6 && !round).then_some(start)
    }

    /// What was lit for the last take goes to the track that's chosen now. (What's been lit by hand stays.)
    fn relight(&mut self) {
        let Some(was) = self.lit else { return };
        let Some(now) = self.track.filter(|t| *t != was) else { return };
        let only = self.set.tracks.iter().all(|t| !t.arm || t.id == was);
        if only && self.set.track(now).is_some_and(|t| matches!(t.kind, Kind::Instrument | Kind::Audio)) {
            self.lit = None;
            self.quietly(|s| s.tracks.iter_mut().filter(|t| t.id == was).for_each(|t| t.arm = false));
        }
    }

    /// Scrolls the timeline to the playhead, if it's been put out of sight.
    fn follow_playhead(&mut self) {
        let wide = ((self.size.0 - arrange::HEADER) / self.zoom) as f64;
        if self.playhead < self.scroll || self.playhead > self.scroll + wide {
            self.scroll = (self.playhead - wide * 0.1).max(0.0);
        }
    }

    /// Whether the song's played to its end, and has died away: then it stops, and is ready to start again
    /// from here. (Not under a click, nor with others, nor someone playing along: that may be for more.)
    fn over(&self) -> Option<f64> {
        let kept = self.recording || self.record_soon || self.set.metronome || self.lead.is_some();
        // (someone playing along, on a keyboard or with the letters, is given time to breathe)
        let along = self.touched.is_some_and(|t| t.elapsed() < Duration::from_secs(15));
        // (a light that recording left on isn't one that was put on for more)
        let ready = self.set.tracks.iter().any(|t| t.arm && Some(t.id) != self.lit);
        if !self.playing || kept || along || ready {
            return None;
        }
        let from = self.nothing_after()?;
        let clips = self.set.tracks.iter().flat_map(|t| &t.clips).filter(|c| !c.mute);
        let end = clips.map(|c| c.start + c.length).fold(0.0, f64::max);
        let master = self.plan.slots.len().saturating_sub(1);
        let quiet = self.meters.get(master).is_none_or(|m| m.0.max(m.1) < 1e-3);
        let (_, _, bar) = time::bar_of(&self.set, end);
        (quiet && self.playhead > end + bar).then_some(from)
    }

    /// How much of the song there is to come in on when singing or playing from here, in beats: the bar
    /// before, if something's heard in it. (Recording only inside the loop, there's what's before that;
    /// and with it playing already, or a clip going round, it's from there and then.)
    fn run_up(&self, from: f64) -> f64 {
        let by_hand = |t: &crate::model::Track| t.kind == Kind::Instrument || t.kind == Kind::Audio && t.from.of_card();
        let sung = self.set.tracks.iter().any(|t| t.arm && by_hand(t));
        let bar = time::bar_of(&self.set, (from - 1e-6).max(0.0)).2.min(from);
        let going = self.playing || self.looping.is_some();
        if !sung || going || self.set.punch || self.view == View::Clips || bar < 1.0 {
            return 0.0;
        }
        let plays = |c: &Clip| {
            !c.mute
                && (!c.notes.is_empty() || c.audio.is_some())
                && c.start < from - 1e-6
                && c.start + c.length > from - bar + 1e-6
        };
        let heard = self.set.tracks.iter().any(|t| !self.set.muted(t.id) && t.clips.iter().any(plays));
        if heard { bar } else { 0.0 }
    }

    /// Whether notes recorded from here would have nothing to keep time to: no click, and nothing
    /// that plays in the next few bars. (Not for a microphone, which would hear it.)
    pub fn needs_click(&self, from: f64) -> bool {
        if self.set.metronome || self.no_click || self.view == View::Clips || self.lead.is_some() {
            return false;
        }
        let armed = |k: Kind| self.set.tracks.iter().any(|t| t.arm && t.kind == k);
        let to = if self.set.looping && self.set.loop_end > from { self.set.loop_end } else { from + 16.0 };
        let plays = |c: &Clip| {
            !c.mute && (!c.notes.is_empty() || c.audio.is_some()) && c.start < to && c.start + c.length > from + 1e-6
        };
        let heard = self.set.tracks.iter().any(|t| !self.set.muted(t.id) && t.clips.iter().any(plays));
        armed(Kind::Instrument) && !armed(Kind::Audio) && !heard && self.loops.is_empty() && self.set.film.is_none()
    }

    /// Whether there's nothing in the song that could be heard, but the click.
    fn nothing_at_all(&self) -> bool {
        let bare = |c: &Clip| c.notes.is_empty() && c.audio.is_none();
        let clips = self.set.tracks.iter().all(|t| t.clips.iter().chain(t.slots.iter().map(|s| &s.clip)).all(bare));
        clips && self.loops.is_empty() && self.set.film.is_none() && !self.set.metronome
    }

    /// Why what's about to play would be silent, in a song that isn't.
    fn nothing_here(&self) -> Option<&'static str> {
        if self.view == View::Clips || self.grid_going() || !self.loops.is_empty() || self.set.film.is_some() {
            return None;
        }
        let full = |c: &&Clip| !c.notes.is_empty() || c.audio.is_some();
        let clips = || self.set.tracks.iter().flat_map(|t| &t.clips).filter(full);
        clips().next()?;
        if clips().all(|c| c.mute) {
            return Some("Every clip is muted. To hear one, click it, press its \u{2026} and choose Unmute");
        }
        let (from, to) = (self.set.loop_start, self.set.loop_end);
        let inside = |c: &Clip| !c.mute && c.start < to - 1e-6 && c.start + c.length > from + 1e-6;
        // (from before it, there's something to hear on the way)
        let heard = |c: &Clip| inside(c) || !c.mute && c.start < to && c.start + c.length > self.playhead;
        (self.set.looping && self.playhead < to && to > from && !clips().any(heard))
            .then_some("The part that goes round is empty. Press the loop button, next to the red one, to play it all")
    }

    /// The tracks being recorded, by name.
    pub fn taking(&self) -> String {
        let of: Vec<&str> = self.set.tracks.iter().filter(|t| t.arm).map(|t| t.name.as_str()).collect();
        match of[..] {
            [] => "what's played".into(),
            [one] => one.into(),
            [a, b] => format!("{a} and {b}"),
            _ => format!("{} tracks", of.len()),
        }
    }

    /// Two clips in one place look like one, and both play: it's said, if that's what's come of it.
    /// A clip's end has been moved from where it was: if there's now a part with nothing in it, say how
    /// to fill it.
    fn was_stretched(&mut self, clip: u64, was: f64) {
        let before = self.stretched.take().filter(|x| x.0 == clip && (x.2 - was).abs() < 1e-6);
        let once = before.map_or(was, |x| x.1);
        let Some((_, c)) = self.set.clip(clip) else { return };
        // (a recording may have more of itself to show, if it had been made shorter)
        let ends = c.audio.as_ref().filter(|p| !p.reverse).and_then(|p| {
            let sound = self.pool.sounds.get(&p.sound)?;
            Some(crate::stretch::content_of(&self.set, c, p, sound.frames as f64 / self.pool.rate.max(1.0)))
        });
        let once = ends.map_or(once, |e| once.max((e - 0.05).ceil()));
        let bare = ends.is_some()
            || !c.notes.is_empty() && c.audio.is_none() && !c.notes.iter().any(|n| n.start > once - 1e-6);
        if c.looped.is_none() && bare && c.length > once + 1e-6 {
            self.stretched = Some((clip, once, c.length));
            self.status =
                format!("The new part's empty. Repeat ({}) fills it with more of the same", tips::keys("Shift+L"));
        }
    }

    /// Go no further along the timeline than it takes to see the chosen clips, with some of what's
    /// around them. (While it plays, it's the playhead that's followed.)
    fn see_chosen(&mut self) {
        let all = self.selected.iter().filter_map(|c| self.set.clip(*c)).map(|(_, c)| (c.start, c.start + c.length));
        let Some((from, to)) = all.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else { return };
        if self.playing || self.view != View::Arrange {
            return;
        }
        let wide = ((self.size.0 - arrange::HEADER) / self.zoom) as f64;
        if from < self.scroll || to > self.scroll + wide * 0.95 {
            // (one that's longer than there's room for is seen from its start)
            self.scroll = (to - wide * 0.8).min(from - wide * 0.05).max(0.0);
        }
    }

    /// Where what's copied is to be pasted: at the playhead, but as much in step with the song as it was.
    /// What began a bar begins one again, and what was on the beat's on one.
    fn in_step(&self, onto: &[u64]) -> f64 {
        let at = self.playhead;
        let clips = || onto.iter().filter_map(|t| self.set.track(*t)).flat_map(|t| &t.clips);
        let (from, long) = match self.copied_from {
            Began::Anywhere => return at,
            Began::Beat => ((at + 1e-5).floor(), 1.0),
            Began::Bar => {
                let (_, from, long) = crate::time::bar_of(&self.set, at + 1e-5);
                (from, long)
            }
        };
        // (where another leaves off, it carries on from that)
        if at - from < 1e-4 || clips().any(|c| (c.start + c.length - at).abs() < 1e-4) {
            return at;
        }
        // (one that's still going at the start of the bar would be under it)
        let under = |b: f64| clips().any(|c| c.start < b + 1e-6 && c.start + c.length > b + 1e-6);
        if under(from) && !under(at) { from + long } else { from }
    }

    fn say_if_stacked(&mut self) {
        let on_another = self.selected.iter().any(|id| {
            self.set.clip(*id).is_some_and(|(t, c)| {
                let over = |x: &Clip| x.start < c.start + c.length - 1e-6 && c.start < x.start + x.length - 1e-6;
                t.clips.iter().any(|x| !self.selected.contains(&x.id) && over(x))
            })
        });
        if on_another {
            self.status =
                format!("It's on top of another clip, and both play. Undo ({}) puts it back", tips::keys("Cmd+Z"));
        }
    }

    fn made_file(&mut self, what: &str, p: PathBuf) {
        self.status = match p.parent().and_then(|d| d.file_name()) {
            Some(d) => format!("{what}: {}, in {}", file_name(&p), d.to_string_lossy()),
            None => format!("{what}: {}", file_name(&p)),
        };
        self.made = Some((self.status.clone(), p));
    }

    /// Whether what's said has been there for long enough to be read, and may not be so any more.
    fn is_old_news(&self, shown: Duration) -> bool {
        let long = match () {
            // (what's going on is so till it's done)
            _ if self.status.is_empty() || self.status.ends_with('…') || self.recording || self.record_soon => {
                return false;
            }
            // (going round without a mouse, how to is said for as long as it takes)
            _ if self.going_round() => return false,
            _ if self.just_made() => 60,
            _ if arrange::bad_news(&self.status) => 20,
            _ => 8,
        };
        shown > Duration::from_secs(long)
    }

    /// A clip's notes with what's just been played in it put in time, if it's out of it.
    fn tidied(&self, clip: u64) -> Option<Vec<Note>> {
        let (_, c) = self.set.clip(clip)?;
        let fresh: Vec<Note> = self.fresh.iter().filter(|f| f.0 == clip).map(|f| f.1.clone()).collect();
        match () {
            _ if c.audio.is_some() => None,
            _ if fresh.is_empty() => edit::in_time(c),
            _ => edit::in_time_over(c, &fresh, self.goes_round(c)),
        }
    }

    /// The clips that had notes in them already when they were just played over, with what's new: it may
    /// have been another try. (Going round and round, it's for adding to.)
    pub fn played_over(&self) -> Vec<(u64, Vec<Note>)> {
        let lately = self.played.as_ref().is_some_and(|p| !self.recording && p.1.elapsed().as_secs() < 90);
        if !lately || self.fresh_laid {
            return vec![];
        }
        let mut out: Vec<(u64, Vec<Note>)> = vec![];
        for (id, n) in &self.fresh {
            let Some((_, c)) = self.set.clip(*id) else { continue };
            // (moved or taken back since, it's no longer just been played)
            if !c.notes.contains(n) {
                continue;
            }
            match out.iter_mut().find(|o| o.0 == *id) {
                Some(o) => o.1.push(n.clone()),
                None => out.push((*id, vec![n.clone()])),
            }
        }
        out.retain(|(id, new)| self.set.clip(*id).is_some_and(|(_, c)| c.notes.len() > new.len()));
        out
    }

    /// What's just been played in, if it's out of time.
    pub fn loose(&self) -> Vec<u64> {
        let lately = self.played.as_ref().filter(|p| !self.recording && p.1.elapsed().as_secs() < 90);
        let out = |c: &&u64| self.tidied(**c).is_some();
        lately.map_or(vec![], |p| p.0.iter().filter(out).copied().collect())
    }

    /// Whether there's a file just made to show.
    pub fn just_made(&self) -> bool {
        self.made.as_ref().is_some_and(|m| m.0 == self.status)
    }

    /// Whether something's being turned, and isn't a step yet.
    pub fn turning(&self) -> bool {
        self.gesture.is_some()
    }

    /// What there is to undo, the last thing first.
    pub fn history_names(&self) -> Vec<String> {
        self.history.names().map(String::from).collect()
    }

    /// What's keeping the song, or most of it, from being heard.
    /// How loud the song's just got, coming out of Master (1 is as loud as there is).
    pub fn peaked(&mut self, peak: f32) {
        let now = std::time::Instant::now();
        // (since it was turned, or for a while, it's been all right)
        let volume = self.set.master.volume;
        if self.over.is_some_and(|o| o.volume != volume || (now - o.last).as_secs_f32() > 12.0) {
            self.over = None;
        }
        if peak > 1.0 {
            let o = self.over.get_or_insert(Over { peak, times: 0, last: now, volume });
            (o.peak, o.times, o.last) = (o.peak.max(peak), o.times + 1, now);
        }
    }

    /// How much Master has to come down for the song to fit (dB), if it's been too loud. Once or
    /// twice isn't heard.
    pub fn too_loud(&self) -> Option<f32> {
        let o = self.over.filter(|o| o.times >= 3 && o.volume == self.set.master.volume)?;
        Some((20.0 * o.peak.log10() * 2.0).ceil() / 2.0 + 0.5)
    }

    pub fn hushed(&self) -> Option<String> {
        let plays = |t: &&crate::model::Track| matches!(t.kind, Kind::Instrument | Kind::Audio);
        let solos: Vec<&str> = self.set.tracks.iter().filter(|t| t.solo).map(|t| t.name.as_str()).collect();
        if self.set.master.mute {
            return Some("Everything is muted".into());
        }
        if self.set.tracks.iter().filter(plays).count() > 0
            && self.set.tracks.iter().filter(plays).all(|t| self.set.muted(t.id))
        {
            return Some("Every track is muted".into());
        }
        const DOWN: f32 = -59.5;
        if self.set.master.volume <= DOWN {
            return Some("Master is turned all the way down".into());
        }
        let mut up = self.set.tracks.iter().filter(plays).filter(|t| !self.set.muted(t.id)).peekable();
        if up.peek().is_some() && up.all(|t| self.set.turned_down(t.id)) {
            return Some("Every track is turned all the way down".into());
        }
        // (one that's alone hushes nobody)
        if solos.is_empty() || self.set.tracks.iter().filter(plays).all(|t| t.solo) {
            return None;
        }
        // (nor is one that's alone heard, if it's muted as well)
        if self.set.tracks.iter().filter(|t| t.solo).all(|t| self.set.muted(t.id)) {
            return Some(match solos[..] {
                [a] => format!("Only {a} is on, and it's muted"),
                _ => "Only muted tracks are on".into(),
            });
        }
        Some(match solos[..] {
            [a] => format!("Only {a} is heard"),
            [a, b] => format!("Only {a} and {b} are heard"),
            _ => format!("Only {} tracks are heard", solos.len()),
        })
    }

    /// Whether there's a song to go back to from the start page.
    pub(crate) fn under_way(&self) -> bool {
        self.dirty || self.path.is_some() || self.history.can_undo()
    }

    pub fn tempo_text(&self) -> &str {
        &self.tempo
    }

    pub fn view(&self) -> Element<'_, Message> {
        say::whole(self.pages())
    }

    fn pages(&self) -> Element<'_, Message> {
        self.ringed(self.whole_page())
    }

    fn whole_page(&self) -> Element<'_, Message> {
        if self.closing.is_some() {
            return over(self.page_behind(), "Save before closing?", self.close_view(), 140.0);
        }
        self.page_behind()
    }

    fn page_behind(&self) -> Element<'_, Message> {
        if self.home && self.help.is_none() {
            return match &self.palette {
                Some(_) => over(self.home_view(), "Find a command", self.palette_view(), 90.0),
                None => self.home_view(),
            };
        }
        let main = match self.view {
            View::Arrange => self.arrange_view(),
            // (none of these has anything to show till there's a track)
            View::Mixer | View::Stage | View::Clips if self.set.tracks.is_empty() => {
                container(self.first_track()).center(Fill).into()
            }
            View::Clips => self.clips_view(),
            View::Studio => self.studio_view(),
            View::Mixer => self.mixer_view(),
            View::Stage => self.stage_view(),
            View::Score => self.score_view(),
        };
        let mut page = column![self.transport()];
        if let Some(s) = self.steps_view() {
            page = page.push(s);
        }
        page = page
            .push(self.apart_view())
            .push(self.came_view())
            .push(self.lost_view())
            .push(self.newer_view())
            .push(main)
            .push(self.piano_view());
        if self.panel {
            page = page.push(self.panel_view());
        }
        let page: Element<_> = page.push(self.footer()).into();
        if let Some(p) = self.help {
            return over(page, "Help", self.help_view(p), 70.0);
        }
        if let Some(m) = &self.menu {
            return stack![page, say::dialog("Menu", self.menu_view(m))].into();
        }
        if self.export.is_some() {
            return over(page, "Export", self.export_view(), 90.0);
        }
        match &self.palette {
            Some(_) => {
                let name = self.offer.as_ref().map_or("Find a command", |o| &o.0);
                over(page, name, self.palette_view(), 90.0)
            }
            None => page,
        }
    }
}

/// What a new set's script starts as.
/// A card over the page, which dims behind it; a press outside the card closes it.
fn over<'a>(page: Element<'a, Message>, name: &str, card: Element<'a, Message>, top: f32) -> Element<'a, Message> {
    let shade = container(iced::widget::Space::new()).width(Fill).height(Fill).style(|_: &Theme| container::Style {
        background: Some(iced::Background::Color(iced::Color { a: 0.55, ..iced::Color::BLACK })),
        ..Default::default()
    });
    stack![
        page,
        opaque(iced::widget::mouse_area(shade).on_press(Message::Dismiss)),
        container(say::dialog(name, opaque(card))).width(Fill).height(Fill).padding([top, 0.0]).center_x(Fill),
    ]
    .into()
}

pub const EXAMPLE: &str = r#"-- Press Run, then Play. These loops play along with your song,
-- and running again changes them on their next turn.

seq.loop("hats", {every = 1}, function(t)
  t:steps("Drums", "c#1 c#1 c#1 [c#1 c#1]", {vel = 0.5})
end)

seq.loop("bass", {every = 4}, function(t)
  if t:every(2) then t:steps("Bass", "a1 ~ a1 c2 ~ e2 ~ g1") end
end)
"#;

/// A window's native handle, for a plugin's window to live in.
fn raw_handle(w: &dyn iced::window::Window) -> Option<usize> {
    use iced::window::raw_window_handle::RawWindowHandle;
    let h = w.window_handle().ok()?.as_raw();
    match h {
        RawWindowHandle::Xlib(x) => Some(x.window as usize),
        RawWindowHandle::Xcb(x) => Some(x.window.get() as usize),
        RawWindowHandle::AppKit(x) => Some(x.ns_view.as_ptr() as usize),
        RawWindowHandle::Win32(x) => Some(x.hwnd.get() as usize),
        _ => None,
    }
}

/// A sound's path, relative to the set's folder unless it's absolute.
fn resolve(base: &Path, p: &str) -> PathBuf {
    let p = PathBuf::from(p);
    if p.is_absolute() { p } else { base.join(p) }
}

/// Whether a note's as good as this one: the same key from the same moment.
fn same_place(n: &Note, key: u8, start: f64) -> bool {
    n.key == key && (n.start - start).abs() < 0.02
}

/// A name for a file somebody will see: as it is, but for what no file can have in its name.
pub(crate) fn file_safe(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '-' } else { c }).collect();
    match s.trim().trim_matches('.').trim() {
        "" => "Song".into(),
        s => s.into(),
    }
}

/// The file with the ending of its kind, if it was left off.
fn of_kind(p: PathBuf, ext: &str) -> PathBuf {
    if has_ext(&p, ext) {
        return p;
    }
    let name = format!("{}.{ext}", file_name(&p));
    p.with_file_name(name)
}

/// A file for each track, no two the same though the tracks may be.
fn stem_names(set: &Set, ids: &[u64]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for id in ids {
        let name = set.track(*id).map(|t| t.name.clone()).unwrap_or_default();
        let name = format!("{} - {}", file_safe(&set.name), file_safe(&name));
        let mut file = format!("{name}.wav");
        // (to most disks, big letters and small are the same)
        for n in 2.. {
            if !out.iter().any(|o| o.to_lowercase() == file.to_lowercase()) {
                break;
            }
            file = format!("{name} {n}.wav");
        }
        out.push(file);
    }
    out
}

/// The computer's own window of files, with this one picked out if it can.
fn show_file(p: &Path) -> std::io::Result<()> {
    use std::process::Command;
    let folder = if p.is_dir() { p } else { p.parent().unwrap_or(p) };
    let mut c = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        if p.is_dir() {
            c.arg(p)
        } else {
            c.arg("-R").arg(p)
        };
        c
    } else if cfg!(windows) {
        let mut c = Command::new("explorer");
        c.arg(folder);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(folder);
        c
    };
    c.spawn().map(|_| ())
}

pub(crate) fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect()
}

/// YIN pitch detection: the fundamental of a mono window, if it has one.
pub fn yin(x: &[f32], rate: f32) -> Option<f32> {
    let n = x.len() / 2;
    let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    if rms < 0.005 {
        return None;
    }
    let mut d = vec![0f32; n];
    for tau in 1..n {
        let mut s = 0.0;
        for i in 0..n {
            let v = x[i] - x[i + tau];
            s += v * v;
        }
        d[tau] = s;
    }
    let mut cum = 0.0;
    let mut dn = vec![1f32; n];
    for tau in 1..n {
        cum += d[tau];
        dn[tau] = d[tau] * tau as f32 / cum.max(1e-12);
    }
    let min_tau = (rate / 2000.0) as usize;
    let mut tau = (min_tau.max(2)..n - 1).find(|&t| dn[t] < 0.15 && dn[t] <= dn[t + 1])?;
    while tau + 1 < n && dn[tau + 1] < dn[tau] {
        tau += 1;
    }
    // parabolic interpolation
    let (a, b, c) = (dn[tau - 1], dn[tau], dn[tau + 1]);
    let shift = 0.5 * (a - c) / (a - 2.0 * b + c).max(1e-9);
    Some(rate / (tau as f32 + shift.clamp(-1.0, 1.0)))
}

fn shortcut(event: keyboard::Event) -> Option<Message> {
    if let Some(p) = piano::press(&event) {
        return Some(Message::Piano(p));
    }
    let (keys, held) = keys::pressed(event)?;
    keys::find(&keys).filter(|s| s.repeats || !held)?;
    Some(Message::KeyAsked(keys))
}

/// Whether it's something to put in a song, and not a song.
pub fn for_a_song(p: &Path) -> bool {
    const ALL: [&str; 15] =
        ["wav", "aif", "aiff", "flac", "mp3", "ogg", "m4a", "mp4", "mov", "m4v", "mkv", "webm", "avi", "mid", "midi"];
    ALL.iter().any(|e| has_ext(p, e))
}

/// Whether it's another DAW's project.
fn foreign(p: &Path) -> bool {
    has_ext(p, "als") || has_ext(p, "dawproject")
}

fn has_ext(p: &Path, ext: &str) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Where a project's saved: a name without its ending is given one.
fn project_path(p: PathBuf) -> PathBuf {
    if has_ext(&p, "prismo") || has_ext(&p, "json") {
        return p;
    }
    let mut name = p.file_name().unwrap_or_default().to_os_string();
    name.push(".prismo");
    p.with_file_name(name)
}

/// Write a file whole or not at all: stopped half way, the one there was is still there.
fn write_whole(p: &Path, text: &str) -> std::io::Result<()> {
    // (through a link, to what it leads to)
    let p = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let mut name = std::ffi::OsString::from(".");
    name.push(p.file_name().unwrap_or_default());
    name.push(".saving");
    let part = p.with_file_name(name);
    let done = std::fs::File::create(&part)
        .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()).and_then(|_| f.sync_all()))
        .and_then(|_| std::fs::rename(&part, &p));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// Another DAW's project as a set, and what of it couldn't come.
fn bring_in(p: &Path) -> Result<(Set, Vec<String>), String> {
    if has_ext(p, "als") {
        return crate::als::open(p);
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let into = p.with_file_name(format!("{stem} audio"));
    let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
    Ok((crate::dawproject::import(&bytes, &into)?, vec![]))
}

/// Where Prismo's own sounds are kept.
pub(crate) fn library_dir() -> PathBuf {
    data_dir().join(crate::library::NAME)
}

#[cfg(test)]
mod takes {
    use super::*;

    /// As if it had been recording on a track of this song, these keys having been played.
    fn recording(track: usize, keys: &[u8]) -> App {
        let mut app = App::new(Set::demo(), None, false);
        let id = app.set.tracks[track].id;
        let _ = app.update(Message::SelectTrack(id));
        app.set.looping = false;
        app.set.tracks[track].arm = true;
        (app.recording, app.playing, app.rec_from, app.playhead) = (true, true, Some(20.0), 28.0);
        for (i, k) in keys.iter().enumerate() {
            let at = 20.0 + i as f64;
            for (beat, on) in [(at, true), (at + 0.5, false)] {
                let what = audio::Played::Note;
                app.rec_notes.push(RecNote { beat, pass: 0, key: *k, velocity: 0.8, on, what, who: 0 });
            }
        }
        app
    }

    /// Round a clip that loops, what's played is in it at once, and Undo takes off a round at a time.
    #[test]
    fn layers_over_a_clip_that_goes_round() {
        let mut app = App::new(Set::demo(), None, false);
        let (t, start) = (app.set.tracks[0].id, app.set.tracks[0].clips[0].start);
        let c = app.set.tracks[0].clips[0].id;
        let _ = app.update(Message::OpenClip(c));
        app.playing = true;
        let _ = app.update(Message::LoopClip);
        app.set.track_mut(t).unwrap().arm = true;
        (app.recording, app.rec_from, app.playhead) = (true, Some(start), start + 3.0);
        let own = app.kept();
        let count = |app: &App| app.set.clip(c).unwrap().1.notes.len();
        let was = count(&app);
        let hit = |app: &mut App, pass: u32, beat: f64, on: bool| {
            let what = audio::Played::Note;
            app.rec_notes.push(RecNote { beat, pass, key: 61, velocity: 0.8, on, what, who: 0 });
            let _ = app.update(Message::Tick);
        };
        hit(&mut app, 0, start + 1.0, true);
        assert_eq!(count(&app), was, "it's not over yet");
        let mut ui = iced_test::simulator(app.view());
        assert!(ui.find("Stop").is_ok() && ui.find("Play").is_err() && ui.find("Pause").is_err());
        drop(ui);
        hit(&mut app, 0, start + 1.5, false);
        hit(&mut app, 0, start + 2.0, true);
        hit(&mut app, 0, start + 2.5, false);
        assert_eq!(count(&app), was + 2, "seen as it's played");
        // a click somewhere else, or a key, doesn't take it out of the loop
        let at = app.playhead;
        for m in [Message::Seek(200.0), Message::Key("Home".into()), Message::Key("Shift+Right".into())] {
            let _ = app.update(m);
            assert_eq!((app.playhead, app.recording, app.clip_loops().is_some()), (at, true, true));
            assert!(app.status.starts_with("Still recording"), "{}", app.status);
        }
        // held past the end of the loop, it ends there
        let end = app.set.loop_end;
        hit(&mut app, 1, end - 0.5, true);
        hit(&mut app, 2, start + 0.25, false);
        let n = app.set.clip(c).unwrap().1.notes.iter().rfind(|n| n.key == 61).unwrap().clone();
        assert_eq!((n.start + start, n.length), (end - 0.5, 0.5));
        // the last time round goes, and it's still recording
        let _ = app.update(Message::Undo);
        assert_eq!((count(&app), app.recording), (was + 2, true), "{}", app.status);
        hit(&mut app, 2, start + 1.0, true);
        hit(&mut app, 2, start + 1.5, false);
        // held when it's stopped, it's kept
        hit(&mut app, 3, start + 2.0, true);
        let _ = app.update(Message::Stop);
        assert_eq!(count(&app), was + 4);
        assert!(app.status.starts_with("Added 3 layers"), "{}", app.status);
        assert_eq!(app.set.tracks[0].clips.len(), own.tracks[0].clips.len());
        for left in [3, 2, 0] {
            let _ = app.update(Message::Undo);
            assert_eq!(count(&app), was + left);
        }
        assert_eq!(app.kept(), own);
    }

    /// Nothing that's pressed while it records loses what's played, or moves what it's played to.
    #[test]
    fn a_recording_is_not_disturbed() {
        let others: Vec<fn(&App) -> Message> = vec![
            |a| Message::OpenClip(a.set.tracks[1].clips[0].id),
            |_| Message::CloseEditor,
            |_| Message::ToggleLoop,
            |_| Message::LoopClip,
            |_| Message::SetLoop(0.0, 4.0),
            |_| Message::Nudge(5.0),
            |_| Message::BeatsPerBar(3),
            |a| Message::Arm(a.set.tracks[0].id),
            |_| Message::DeleteSelected,
            |a| Message::SelectTrack(a.set.tracks[1].id),
            |_| Message::SetView(View::Mixer),
        ];
        for (i, other) in others.into_iter().enumerate() {
            let mut app = App::new(Set::demo(), None, false);
            let (t, c) = (app.set.tracks[0].id, app.set.tracks[0].clips[0].id);
            let _ = app.update(Message::OpenClip(c));
            app.playing = true;
            let _ = app.update(Message::LoopClip);
            app.set.track_mut(t).unwrap().arm = true;
            (app.recording, app.rec_from, app.playhead) = (true, Some(0.0), 3.0);
            let loop_of = |a: &App| (a.set.loop_start, a.set.loop_end, a.set.looping, a.set.tempo, a.set.beats_per_bar);
            let (was, notes) = (loop_of(&app), app.set.clip(c).unwrap().1.notes.len());
            let m = other(&app);
            let _ = app.update(m);
            assert_eq!((loop_of(&app), app.clip_loops()), (was, Some((c, false))), "{i}");
            assert_eq!(app.playable().map(|t| t.id), Some(t), "{i}: the letters are for what records");
            for (beat, on) in [(1.0, true), (1.5, false)] {
                let what = audio::Played::Note;
                app.rec_notes.push(RecNote { beat, pass: 0, key: 61, velocity: 0.8, on, what, who: 0 });
            }
            let _ = app.update(Message::Tick);
            let _ = app.update(Message::Stop);
            assert_eq!(app.set.clip(c).unwrap().1.notes.len(), notes + 1, "{i}");
        }
        // to export it, it's stopped, with what's been played kept
        let mut app = recording(0, &[60, 62]);
        let was = app.set.tracks[0].clips.len();
        let _ = app.update(Message::ExportOpen);
        assert_eq!((app.recording, app.set.tracks[0].clips.len()), (false, was + 1));
    }

    #[test]
    fn nothing_played_is_said() {
        let mut app = recording(0, &[]);
        let was = app.set.tracks[0].clips.len();
        let _ = app.update(Message::Stop);
        assert!(app.status.contains("Nothing was played") && app.status.contains("Keys"), "{}", app.status);
        assert_eq!(app.set.tracks[0].clips.len(), was);
        let mut app = recording(0, &[60, 62]);
        let _ = app.update(Message::Stop);
        assert!(app.status.starts_with("Recorded"), "{}", app.status);
        assert_eq!(app.set.tracks[0].clips.len(), was + 1);
    }

    /// Played a little out of time, it can be put right at once; played well, nothing's offered.
    #[test]
    fn loose_playing_can_be_tidied() {
        let mut app = recording(0, &[60, 62, 64, 65]);
        let _ = app.update(Message::Stop);
        assert!(app.loose().is_empty());
        let mut app = recording(0, &[60, 62, 64, 65]);
        for (i, n) in app.rec_notes.iter_mut().enumerate() {
            n.beat += [0.07, 0.07, -0.05, -0.05, 0.08, 0.08, 0.04, 0.04][i];
        }
        let _ = app.update(Message::Stop);
        let c = app.loose()[0];
        let was = app.set.clip(c).unwrap().1.notes.clone();
        let _ = app.update(Message::InTime);
        let starts: Vec<f64> = app.set.clip(c).unwrap().1.notes.iter().map(|n| n.start).collect();
        assert!(starts.iter().all(|s| (s - s.round()).abs() < 1e-6), "{starts:?}");
        assert!(app.loose().is_empty() && app.status.contains("on the beat"));
        let _ = app.update(Message::Undo);
        assert_eq!(app.set.clip(c).unwrap().1.notes, was);
    }

    /// Played over a clip, only what's been played is put in time, and what was early for the end
    /// goes to the start; and that's so whether or not the clip goes round.
    #[test]
    fn a_loose_layer_can_be_tidied() {
        for round in [true, false] {
            let mut app = App::new(Set::demo(), None, false);
            let t = app.set.tracks[0].id;
            let (c, start) = (app.set.tracks[0].clips[0].id, app.set.tracks[0].clips[0].start);
            // (what's there isn't quite in time, and that's how it's meant)
            app.set.clip_mut(c).unwrap().notes.iter_mut().for_each(|n| n.start += 0.05);
            let _ = app.update(Message::OpenClip(c));
            app.playing = true;
            if round {
                let _ = app.update(Message::LoopClip);
            } else {
                app.set.looping = false;
            }
            app.set.track_mut(t).unwrap().arm = true;
            let own = app.set.clip(c).unwrap().1.notes.clone();
            (app.recording, app.rec_from, app.playhead) = (true, Some(start), start + 3.0);
            for at in [1.06, 1.94, 3.07, 3.93] {
                for (beat, on) in [(start + at, true), (start + at + 0.5, false)] {
                    let what = audio::Played::Note;
                    app.rec_notes.push(RecNote { beat, pass: 0, key: 61, velocity: 0.8, on, what, who: 0 });
                }
            }
            let _ = app.update(Message::Stop);
            assert_eq!(app.loose(), [c], "{round}: {}", app.status);
            let _ = app.update(Message::InTime);
            let notes = &app.set.clip(c).unwrap().1.notes;
            assert_eq!(notes[..own.len()], own, "the rest is let be");
            let starts: Vec<f64> = notes[own.len()..].iter().map(|n| n.start).collect();
            assert_eq!(starts, [1.0, 2.0, 3.0, 4.0]);
            assert!(app.loose().is_empty());
            // taken back altogether, there's nothing to tidy
            let _ = app.update(Message::Undo);
            let _ = app.update(Message::Undo);
            assert_eq!(app.set.clip(c).unwrap().1.notes, own);
            assert!(app.loose().is_empty());
        }
    }

    /// Played again over the last try, it's added to it; and one press has it be instead.
    #[test]
    fn another_try_can_be_instead() {
        let mut app = recording(0, &[60, 62]);
        let _ = app.update(Message::Stop);
        assert!(app.played_over().is_empty(), "it was empty there");
        let c = app.set.tracks[0].clips.last().unwrap().id;
        let keys = |app: &App| app.set.clip(c).unwrap().1.notes.iter().map(|n| n.key).collect::<Vec<_>>();
        (app.recording, app.playing, app.rec_from, app.playhead) = (true, true, Some(20.0), 28.0);
        for (i, k) in [70, 71, 72].iter().enumerate() {
            let at = 20.0 + i as f64;
            for (beat, on) in [(at, true), (at + 0.5, false)] {
                let what = audio::Played::Note;
                app.rec_notes.push(RecNote { beat, pass: 0, key: *k, velocity: 0.8, on, what, who: 0 });
            }
        }
        let _ = app.update(Message::Stop);
        assert_eq!(keys(&app), [60, 62, 70, 71, 72], "{}", app.status);
        assert_eq!(app.played_over().len(), 1);
        assert_eq!(app.playhead, 20.0, "where it was begun, to hear it or try again");
        // put in time first, which is new is known still
        app.set.clip_mut(c).unwrap().notes.iter_mut().skip(2).for_each(|n| n.start += 0.06);
        app.fresh.iter_mut().for_each(|f| f.1.start += 0.06);
        assert_eq!(app.loose(), [c]);
        let _ = app.update(Message::InTime);
        assert!(app.loose().is_empty() && app.played_over().len() == 1);
        let _ = app.update(Message::OnlyNew);
        assert_eq!(keys(&app), [70, 71, 72]);
        assert!(app.played_over().is_empty(), "it's done");
        let takes = &app.set.clip(c).unwrap().1.takes;
        assert_eq!((takes.len(), takes[0].notes.len(), app.set.clip(c).unwrap().1.playing()), (2, 2, Some(1)));
        let _ = app.update(Message::Undo);
        assert_eq!(keys(&app), [60, 62, 70, 71, 72]);
    }

    /// In a song that goes round, playing over the last try adds to it as it goes; and one press has it
    /// be instead, unless it's a clip that's looped to be built up.
    #[test]
    fn another_try_round_the_loop() {
        for built_up in [false, true] {
            let mut app = App::new(Set::demo(), None, false);
            let (t, c) = (app.set.tracks[0].id, app.set.tracks[0].clips[0].id);
            (app.set.loop_start, app.set.loop_end, app.set.looping) = (0.0, 16.0, true);
            app.set.track_mut(t).unwrap().arm = true;
            if built_up {
                let _ = app.update(Message::OpenClip(c));
                app.playing = true;
                let _ = app.update(Message::LoopClip);
            }
            let had = app.set.clip(c).unwrap().1.notes.len();
            (app.recording, app.playing, app.rec_from, app.playhead) = (true, true, Some(0.0), 9.0);
            for (pass, at) in [(0, 1.0), (1, 2.0)] {
                for (beat, on) in [(at, true), (at + 0.5, false)] {
                    let what = audio::Played::Note;
                    app.rec_notes.push(RecNote { beat, pass, key: 90, velocity: 0.8, on, what, who: 0 });
                }
            }
            let _ = app.update(Message::Stop);
            assert_eq!(app.set.clip(c).unwrap().1.notes.len(), had + 2, "{}", app.status);
            assert_eq!((app.played_over().is_empty(), app.playhead == 0.0), (built_up, !built_up));
            if !built_up {
                let _ = app.update(Message::OnlyNew);
                assert_eq!(app.set.clip(c).unwrap().1.notes.len(), 2);
            }
        }
    }

    /// A chord's told by one of its notes, and another that fits takes its place, to try one after another.
    #[test]
    fn a_chord_is_swapped() {
        let mut app = App::new(Set::demo(), None, false);
        let clip = app.set.tracks[0].clips[0].id;
        let _ = app.update(Message::OpenClip(clip));
        let _ = app.update(Message::OtherChords);
        assert!(app.menu.is_none() && app.status.starts_with("Click a note of the chord"), "{}", app.status);
        let _ = app.update(Message::NoteMenu(Some(0)));
        let (of, name) = app.chord_in_hand().unwrap();
        assert_eq!((of.len(), name.as_deref()), (3, Some("A minor")));
        let was = app.set.clip(clip).unwrap().1.notes.clone();
        let _ = app.update(Message::OtherChords);
        for (root, minor, said) in [(5, false, "F major"), (0, false, "C major")] {
            let _ = app.update(Message::MenuDo(vec![Message::SwapChord(root, minor)]));
            assert_eq!(app.chord_in_hand().unwrap().1.as_deref(), Some(said));
            assert!(app.menu.is_some(), "there to try another");
        }
        let now = &app.set.clip(clip).unwrap().1.notes;
        assert!(now[3..] == was[3..], "only that one");
        // the first one again is just as it was
        let _ = app.update(Message::MenuDo(vec![Message::SwapChord(9, true)]));
        assert_eq!(app.set.clip(clip).unwrap().1.notes, was);
        let _ = app.update(Message::Undo);
        let _ = app.update(Message::Undo);
        let _ = app.update(Message::Undo);
        assert_eq!(app.set.clip(clip).unwrap().1.notes, was);
    }

    /// With a clip's notes showing, clicking another clip shows that one's.
    #[test]
    fn whats_chosen_is_whats_open() {
        let mut app = App::new(Set::demo(), None, false);
        let clips: Vec<u64> = app.set.tracks.iter().filter_map(|t| Some(t.clips.first()?.id)).collect();
        let _ = app.update(Message::OpenClip(clips[0]));
        let _ = app.update(Message::SelectClip(Some(clips[1])));
        assert_eq!((app.open, &app.selected[..]), (Some(clips[1]), &clips[1..2]));
        // (not away from what's being recorded, and nothing's opened that wasn't)
        app.recording = true;
        let _ = app.update(Message::SelectClip(Some(clips[0])));
        assert_eq!(app.open, Some(clips[1]));
        app.recording = false;
        let _ = app.update(Message::CloseEditor);
        let _ = app.update(Message::SelectClip(Some(clips[1])));
        assert_eq!(app.open, None);
        // while one goes round, another that's only clicked doesn't take its place; twice, and it does
        let _ = app.update(Message::OpenClip(clips[0]));
        app.playing = true;
        let _ = app.update(Message::LoopClip);
        let _ = app.update(Message::SelectClip(Some(clips[1])));
        assert_eq!((app.clip_loops().map(|l| l.0), app.open), (Some(clips[0]), Some(clips[0])));
        assert!(app.status.contains("keeps going round"), "{}", app.status);
        let _ = app.update(Message::OpenClip(clips[1]));
        assert_eq!(app.clip_loops().map(|l| l.0), Some(clips[1]));
        assert!(app.status.ends_with("goes round now"), "{}", app.status);
        let _ = app.update(Message::LoopClip);
        app.playing = false;
        // a run of presses on the speed is one thing to undo
        let was = app.set.tempo;
        for _ in 0..5 {
            let _ = app.update(Message::Nudge(-1.0));
        }
        let _ = app.update(Message::Undo);
        assert_eq!(app.set.tempo, was);
        // (but not with something else done in between)
        let _ = app.update(Message::Nudge(-1.0));
        let _ = app.update(Message::Mute(app.set.tracks[0].id));
        let _ = app.update(Message::Nudge(-1.0));
        let _ = app.update(Message::Undo);
        assert_eq!((app.set.tempo, app.set.tracks[0].mute), (was - 1.0, true));
    }

    /// Another part of the song isn't jumped to in the middle of a recording.
    #[test]
    fn no_jumping_about_while_it_records() {
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::AddMarker(8.0));
        (app.recording, app.playing, app.rec_from, app.playhead) = (true, true, Some(0.0), 3.0);
        let _ = app.update(Message::Launch(0));
        assert!(app.status.starts_with("Still recording"), "{}", app.status);
        (app.recording, app.playing) = (false, false);
        let _ = app.update(Message::Launch(0));
        assert!(app.playing && app.playhead == app.set.markers[0].beat);
    }

    /// A track called after its sound is called after the next one; a name it was given stays.
    #[test]
    fn a_track_is_called_what_it_plays() {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::sampler("Grand piano")));
        let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::sampler("Harpsichord")));
        let (a, b) = (app.set.tracks[0].id, app.set.tracks[1].id);
        let name = |app: &App, id| app.set.track(id).unwrap().name.clone();
        let _ = app.update(Message::SetInstrument(a, "Real · Harp".into()));
        assert_eq!(name(&app, a), "Harp");
        let _ = app.update(Message::SetInstrument(b, "Real · Harp".into()));
        assert_eq!(name(&app, b), "Harp 2");
        let _ = app.update(Message::Undo);
        assert_eq!((name(&app, b), app.set.track(b).unwrap().instrument.label()), {
            ("Harpsichord".into(), "Real · Harpsichord".into())
        });
        let _ = app.update(Message::RenameTrack(a, "The tune".into()));
        let _ = app.update(Message::Released);
        let _ = app.update(Message::SetInstrument(a, "Real · Marimba".into()));
        assert_eq!(name(&app, a), "The tune");
    }

    /// The test sound's long enough to hear, never sudden, and never loud.
    #[test]
    fn a_test_sound() {
        let x = test_sound(48000.0);
        let top = x.iter().fold(0f32, |a, b| a.max(b.abs()));
        assert!((0.2..0.35).contains(&top) && x.len() / 2 > 48000, "{top}");
        assert!(x.chunks(2).zip(x.chunks(2).skip(1)).all(|(a, b)| (a[0] - b[0]).abs() < 0.05));
        // with nothing to play through, it goes where that's put right
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::TestSound);
        assert!(app.tab == Tab::Setup && app.panel && app.status.contains("Plug something in"), "{}", app.status);
        assert!(!app.dirty);
    }

    /// With everything in the grid, Play is for a row of it; and with something on the timeline, for that.
    #[test]
    fn play_finds_whats_in_the_grid() {
        let mut app = App::new(Set::default(), None, false);
        assert_eq!(app.row_to_play(), None);
        let _ = app.update(Message::SetView(View::Clips));
        let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::kit()));
        let t = app.track.unwrap();
        // a clip with nothing in it isn't worth playing; the one that's chosen is what's played
        let _ = app.update(Message::GridAdd(t, 0));
        assert_eq!(app.row_to_play(), None);
        for row in [1, 2] {
            let _ = app.update(Message::GridAdd(t, row));
            let id = app.set.track(t).unwrap().slots.iter().map(|s| s.clip.id).max().unwrap();
            app.set.clip_mut(id).unwrap().notes.push(Note { key: 36, start: 0.0, ..Default::default() });
        }
        for (at, want) in [(Some((t, 2)), 2), (Some((t, 0)), 1), (None, 1)] {
            app.launcher.at = at;
            assert_eq!(app.row_to_play(), Some(want));
        }
        // (whichever page it's pressed on)
        let _ = app.update(Message::SetView(View::Arrange));
        assert_eq!(app.row_to_play(), Some(1));
        app.playing = true;
        assert_eq!(app.row_to_play(), None);
        app.playing = false;
        let _ = app.update(Message::ReadyMade(t));
        assert_eq!(app.row_to_play(), None);
    }

    /// Getting ready to record isn't a step of its own: one Undo's for the recording, and the next for
    /// what was done before it.
    #[test]
    fn there_is_a_run_up_to_sing_from() {
        let mut app = App::new(Set::demo(), None, false);
        assert_eq!(app.run_up(8.0), 0.0, "nothing's to be recorded");
        let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
        let id = app.track.unwrap();
        app.set.track_mut(id).unwrap().arm = true;
        assert_eq!((app.run_up(8.0), app.run_up(6.0)), (4.0, 4.0));
        // with it playing already, it's from there and then
        app.playing = true;
        assert_eq!(app.run_up(8.0), 0.0);
        app.playing = false;
        // to play with the keys, it's the same: there's the way from the mouse to them, too
        let mut keys = App::new(Set::demo(), None, false);
        keys.set.tracks[3].arm = true;
        assert_eq!(keys.run_up(8.0), 4.0);
        let _ = keys.update(Message::OpenClip(keys.set.tracks[3].clips[0].id));
        keys.playing = true;
        let _ = keys.update(Message::LoopClip);
        keys.playing = false;
        assert_eq!(keys.run_up(8.0), 0.0, "a clip that goes round comes round again");
        // from the start there's nothing before it, and near it only that much
        assert_eq!((app.run_up(0.0), app.run_up(2.0)), (0.0, 2.0));
        // nor is there after the end, or with nothing to be heard
        assert_eq!(app.run_up(400.0), 0.0);
        app.set.tracks.iter_mut().for_each(|t| t.mute = true);
        assert_eq!(app.run_up(8.0), 0.0);
    }

    #[test]
    fn a_recording_is_one_step() {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
        let (steps, id) = (app.history_names().len(), app.track.unwrap());
        app.set_piano(true);
        app.arm_for_piano();
        app.quietly(|s| s.looping = false);
        assert!(app.set.track(id).unwrap().arm);
        assert_eq!(app.history_names().len(), steps);
        (app.recording, app.playing, app.rec_from, app.playhead) = (true, true, Some(0.0), 8.0);
        for (beat, on) in [(1.0, true), (2.0, false)] {
            let what = audio::Played::Note;
            app.rec_notes.push(RecNote { beat, pass: 0, key: 60, velocity: 0.8, on, what, who: 0 });
        }
        let _ = app.update(Message::Stop);
        assert_eq!((app.history_names().len(), app.set.track(id).unwrap().clips.len()), (steps + 1, 1));
        let _ = app.update(Message::Undo);
        let t = app.set.track(id).unwrap();
        assert!(t.clips.is_empty() && t.arm, "ready for another go");
        let _ = app.update(Message::Undo);
        assert!(app.set.track(id).is_none(), "and that's the track");
    }

    #[test]
    fn undo_takes_away_the_take() {
        let mut app = recording(0, &[60, 62]);
        app.edit(|s| s.tempo = 99.0);
        let clips = app.set.tracks[0].clips.len();
        let _ = app.update(Message::Undo);
        assert!(!app.recording && !app.playing);
        assert_eq!((app.set.tracks[0].clips.len(), app.set.tempo), (clips, 99.0), "only the take: {}", app.status);
        let _ = app.update(Message::Redo);
        assert_eq!(app.set.tracks[0].clips.len(), clips + 1);
        // with nothing played there's nothing to take away
        let mut app = recording(0, &[]);
        app.edit(|s| s.tempo = 99.0);
        let _ = app.update(Message::Undo);
        assert_eq!((app.recording, app.set.tempo), (false, 99.0));
    }

    #[test]
    fn what_was_played_is_kept() {
        for m in [Message::New, Message::Template("band".into()), Message::RemoveTrack(Set::demo().tracks[0].id)] {
            let mut app = recording(0, &[60, 62]);
            app.dirty = true;
            let clips = app.set.tracks[0].clips.len();
            let _ = app.update(m.clone());
            if app.closing.is_some() {
                let _ = app.update(Message::Close(Close::Lose));
            }
            assert!(!app.recording, "{m:?}");
            let _ = app.update(Message::Undo);
            assert_eq!(app.set.tracks[0].clips.len(), clips + 1, "{m:?}: undone, it's there with the take");
        }
    }

    #[test]
    fn a_silent_microphone_is_said() {
        let dir = std::env::temp_dir().join(format!("prismo-silent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (loud, says) in [
            (0.0f32, "Couldn't hear anything"),
            (0.2, "Recorded. "),
            (0.01, "Recorded, but very quietly"),
            (1.2, "Recorded, but too loud"),
        ] {
            let mut app = App::new(Set::demo(), None, false);
            let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
            let id = app.set.tracks.last().unwrap().id;
            app.edit(|s| s.track_mut(id).unwrap().arm = true);
            let file = dir.join(format!("{loud}.wav"));
            let spec = hound::WavSpec {
                channels: 2,
                sample_rate: app.rate as u32,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            };
            let mut w = hound::WavWriter::create(&file, spec).unwrap();
            for i in 0..48000 {
                w.write_sample((i as f32 * 0.05).sin() * loud).unwrap();
            }
            app.rec_files = vec![TakeFile { track: id, file, w: Some(w), wave: vec![], coming: (0.0, 0) }];
            (app.rec_frames, app.recording, app.playing, app.playhead) = (48000, true, true, 4.0);
            let _ = app.update(Message::Stop);
            assert!(app.status.starts_with(says), "{loud}: {}", app.status);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A microphone that's off is said while it's recording, not after a whole song's been sung to it.
    #[test]
    fn silence_is_said_while_it_records() {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
        let track = app.track.unwrap();
        app.set.track_mut(track).unwrap().arm = true;
        let take = |wave| TakeFile { track, file: PathBuf::new(), w: None, wave, coming: (0.0, 0) };
        (app.recording, app.playing, app.rec_from, app.playhead) = (true, true, Some(0.0), 2.0);
        app.status = app.recording_line();
        app.rec_files = vec![take(vec![0.0; WAVES])];
        let _ = app.update(Message::Tick);
        assert!(app.status.starts_with("Recording"), "it's early yet: {}", app.status);
        app.rec_files[0].wave = vec![0.0; WAVES * 4];
        let _ = app.update(Message::Tick);
        assert!(app.status.starts_with(NO_SOUND_IN) && arrange::bad_news(&app.status), "{}", app.status);
        // it's switched on
        app.rec_files[0].wave.push(0.1);
        let _ = app.update(Message::Tick);
        assert!(app.status.starts_with("Recording"), "{}", app.status);
        // a rest in the middle's only a rest
        app.rec_files[0].wave.extend([0.0; WAVES * 10]);
        let _ = app.update(Message::Tick);
        assert!(app.status.starts_with("Recording"), "{}", app.status);
        app.rec_files.clear();
    }

    /// Recorded again in the same place, the new one's heard, and the one before can be gone back to;
    /// but silence takes nobody's place, nor does singing to something brought in.
    #[test]
    fn again_is_instead() {
        let dir = std::env::temp_dir().join(format!("prismo-again-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sing = |app: &mut App, id: u64, name: &str, loud: f32| {
            app.set.track_mut(id).unwrap().arm = true;
            let file = dir.join(name);
            let spec = hound::WavSpec {
                channels: 2,
                sample_rate: app.rate as u32,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            };
            let mut w = hound::WavWriter::create(&file, spec).unwrap();
            for i in 0..app.rate as usize * 4 {
                w.write_sample((i as f32 * 0.05).sin() * loud).unwrap();
            }
            app.rec_files = vec![TakeFile { track: id, file, w: Some(w), wave: vec![], coming: (0.0, 0) }];
            (app.rec_frames, app.recording, app.playing) = (app.rate as usize * 4, true, true);
            (app.rec_audio_from, app.playhead) = (0.0, 4.0);
            let _ = app.update(Message::Stop);
        };
        let song = || {
            let mut app = App::new(Set { looping: false, ..Set::default() }, None, false);
            let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
            let id = app.track.unwrap();
            (app, id)
        };
        let clips = |app: &App| app.set.tracks[0].clips.iter().map(|c| c.takes.len()).collect::<Vec<_>>();
        let (mut app, id) = song();
        sing(&mut app, id, "Song-Audio-1766700001.wav", 0.2);
        assert_eq!(clips(&app), [0]);
        sing(&mut app, id, "Song-Audio-1766700002.wav", 0.2);
        assert_eq!(clips(&app), [2], "{}", app.status);
        assert!(app.status.starts_with("This one plays now"), "{}", app.status);
        assert_eq!(app.set.tracks[0].clips[0].playing(), Some(1));
        // the one before's a click away, or an Undo
        let _ = app.update(Message::OpenClip(app.set.tracks[0].clips[0].id));
        let _ = app.update(Message::UseTake(0));
        assert_eq!(app.set.tracks[0].clips[0].playing(), Some(0));
        let _ = app.update(Message::Undo);
        let _ = app.update(Message::Undo);
        assert_eq!(clips(&app), [0]);
        // the microphone was off
        sing(&mut app, id, "Song-Audio-1766700003.wav", 0.0);
        assert_eq!(clips(&app), [0], "what was good is there still, with nothing over it");
        assert!(app.status.starts_with("Couldn't hear anything"), "{}", app.status);
        // something to sing to
        let (mut app, id) = song();
        sing(&mut app, id, "backing.wav", 0.2);
        sing(&mut app, id, "Song-Audio-1766700004.wav", 0.2);
        assert_eq!(clips(&app), [0, 0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What's been brought in to sing to isn't sung on top of; another take of one's own is.
    #[test]
    fn a_backing_track_has_one_beside_it() {
        for (path, name, beside) in
            [("/x/band.wav", "band", true), ("/x/Song-Audio-1766700001.wav", "Audio take", false)]
        {
            let mut app = App::new(Set { looping: false, ..Set::default() }, None, false);
            let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
            let first = app.track.unwrap();
            app.set.sounds.push(Sound { id: 7001, name: name.into(), path: path.into() });
            edit::lay_recording(&mut app.set, first, 7001, 0.0, 8.0, 0.0);
            app.beside_the_backing();
            assert_eq!((app.set.tracks.len(), app.track != Some(first)), (1 + beside as usize, beside), "{name}");
            // after it's over, there's nothing to be on top of
            let n = app.set.tracks.len();
            (app.track, app.playhead) = (Some(first), 100.0);
            app.beside_the_backing();
            assert_eq!(app.set.tracks.len(), n);
        }
    }

    /// What's being recorded is seen as it comes, this time round the loop and no more.
    #[test]
    fn a_recording_is_seen_as_it_comes() {
        let mut app = App::new(Set { looping: true, loop_end: 4.0, tempo: 120.0, ..Set::default() }, None, false);
        let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
        let track = app.track.unwrap();
        app.rec_files = vec![TakeFile { track, file: PathBuf::new(), w: None, wave: vec![0.5; 170], coming: (0.0, 0) }];
        (app.recording, app.rec_from, app.playhead) = (true, Some(2.0), 3.0);
        let seen = |app: &App| app.recording_waves().first().map(|w| w.1.len());
        assert_eq!((app.recording_span(), seen(&app)), (Some((2.0, 3.0)), Some(25)), "half a second");
        (app.rec_rounds, app.playhead) = (1, 1.0);
        assert_eq!((app.recording_span(), seen(&app)), (Some((0.0, 1.0)), Some(25)));
        app.recording = false;
        assert!(app.recording_waves().is_empty());
    }

    /// It's the chosen track that's recorded, not the last one that was; but R lit by hand is meant.
    #[test]
    fn the_light_goes_with_the_choice() {
        let mut app = App::new(Set::demo(), None, false);
        let (a, b) = (app.set.tracks[0].id, app.set.tracks[1].id);
        let lit = |app: &App| app.set.tracks.iter().filter(|t| t.arm).map(|t| t.id).collect::<Vec<_>>();
        app.set.tracks[0].arm = true;
        (app.lit, app.track) = (Some(a), Some(a));
        app.relight();
        assert_eq!(lit(&app), [a], "again on the same");
        app.track = Some(b);
        app.relight();
        assert!(lit(&app).is_empty(), "free for the one that's chosen");
        let _ = app.update(Message::Arm(a));
        app.relight();
        assert_eq!(lit(&app), [a], "lit by hand");
    }

    /// Recording a synth with no keyboard plugged in, the letters play.
    /// Stopped, it's back where the recording starts, and in sight, for Play to play it.
    #[test]
    fn play_plays_what_was_recorded() {
        let mut app = recording(0, &[60, 62]);
        app.scroll = 40.0;
        let _ = app.update(Message::Stop);
        let start = app.set.tracks[0].clips.last().unwrap().start;
        assert_eq!(app.playhead, start);
        assert!(app.scroll <= start, "in sight: {}", app.scroll);
        assert!(app.status.contains("Press Play to hear it"), "{}", app.status);
        // from a page that doesn't show it, where it is is said
        let mut app = recording(0, &[60, 62]);
        let _ = app.update(Message::SetView(View::Studio));
        let _ = app.update(Message::Stop);
        assert!(app.status.starts_with("Recorded onto Pad, in Arrange. Press Play"), "{}", app.status);
        // with nothing played, it stays
        let mut app = recording(0, &[]);
        let _ = app.update(Message::Stop);
        assert_eq!(app.playhead, 28.0);
    }

    /// On the Clips page with nothing on it, the red button's for playing the first clip in.
    #[test]
    fn the_first_clip_is_played_in() {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::prism(None)));
        assert!(!app.record_in_square(), "not in Arrange");
        let _ = app.update(Message::SetView(View::Clips));
        app.playing = true;
        assert!(app.record_in_square() && app.taking_square());
        assert!(app.piano_on() && app.clicking, "with letters to play, and clicks to keep time");
        // what'd spoil it waits, and the letters are for it, whatever's looked at
        let (synth, tempo) = (app.track, app.set.tempo);
        let _ = app.update(Message::Nudge(5.0));
        assert!(app.set.tempo == tempo && app.status.starts_with("Still recording"), "{}", app.status);
        let _ = app.update(Message::AddTrack(Kind::Instrument, Instrument::kit()));
        assert!(app.track != synth && app.playable().map(|t| t.id) == synth);
        app.track = synth;
        // Undo's for the recording, and not for what was done before it
        let n = app.set.tracks.len();
        let _ = app.update(Message::Undo);
        assert!(!app.taking_square() && !app.clicking && app.set.tracks.len() == n, "{}", app.status);
        assert!(app.record_in_square() && app.clicking);
        // from another page, the red button ends it all the same
        let _ = app.update(Message::SetView(View::Arrange));
        assert!(app.record_in_square() && app.status.starts_with("Until the next bar"), "{}", app.status);
        let _ = app.update(Message::SetView(View::Clips));
        let _ = app.update(Message::Undo);
        assert!(app.record_in_square());
        assert!(app.status.contains("Press the red button or the square to end it"), "{}", app.status);
        // again, for its end
        assert!(app.record_in_square() && app.status.starts_with("Until the next bar"), "{}", app.status);
        // with clips to start, it's for recording that
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::SetView(View::Clips));
        let _ = app.update(Message::GridFromSong);
        assert!(!app.record_in_square());
        // but with a new one open and nothing in it, that's to be played in
        let drums = app.set.tracks[2].id;
        let _ = app.update(Message::GridAdd(drums, 5));
        let new = app.open.unwrap();
        app.playing = true;
        assert!(app.record_in_square() && app.taking_square() && app.track == Some(drums));
        app.launcher.taking = None;
        // or an empty square that's only been chosen
        let _ = app.update(Message::GridChoose(drums, 6));
        assert!(app.record_in_square());
        assert_eq!(app.launcher.taking.map(|t| (t.track, t.row)), Some((drums, 6)));
        app.launcher.taking = None;
        // (but not once clips are being started: then it's that that's to be recorded)
        let first = app.set.tracks[0].slots[0].clip.id;
        let _ = app.update(Message::GridPress(first));
        assert!(app.empty_square().is_none() && !app.record_in_square());
        let _ = app.update(Message::OpenClip(new));
        let _ = app.update(Message::GridChoose(drums, 5));
        let _ = app.update(Message::AddNote { key: 36, start: 0.0, length: 0.25 });
        assert!(app.open == Some(new) && !app.record_in_square(), "it has something in it now");
        app.playing = false;
        assert!(app.recording_line().starts_with("Recording which clips"), "{}", app.recording_line());
        // and if none is, nothing's said to be recording any more
        (app.recording, app.playing) = (true, true);
        app.status = app.recording_line();
        let _ = app.update(Message::Stop);
        assert!(app.status.starts_with("Nothing was recorded: no clip was started"), "{}", app.status);
    }

    #[test]
    fn there_is_somewhere_to_record() {
        let mut app = App::new(Set::default(), None, false);
        assert!(!app.somewhere_to_record());
        assert!(app.status.starts_with("There's no track to record on yet. Choose Record"), "{}", app.status);
        let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
        let one = app.track;
        app.track = app.set.all_tracks().find(|t| t.kind == Kind::Master).map(|t| t.id);
        assert_ne!(app.track, one);
        assert!(app.somewhere_to_record());
        assert_eq!(app.track, one, "it's the only one it could be");
        // of two, it's for you to say
        let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
        app.track = None;
        assert!(app.somewhere_to_record() && app.track.is_none());
    }

    #[test]
    fn letters_are_there_to_record_with() {
        let mut app = App::new(Set::demo(), None, false);
        let id = app.set.tracks[0].id;
        let _ = app.update(Message::SelectTrack(id));
        app.letters_to_play();
        assert!(app.piano_on());
        app.set_piano(false);
        // but not when it's a voice that's recorded
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
        app.track = app.set.tracks.last().map(|t| t.id);
        app.letters_to_play();
        assert!(!app.piano_on());
    }
}

#[cfg(test)]
mod stray {
    use super::*;

    /// A key pressed by mistake says what it did, whenever it's the song that it changed.
    #[test]
    fn keys_say_what_they_did() {
        let mut ks: Vec<String> = ('A'..='Z').flat_map(|c| [c.to_string(), format!("Shift+{c}")]).collect();
        ks.extend(["Delete", "Backspace", "Shift+Up", "Shift+Down", "Alt+Up", "Alt+Down"].map(String::from));
        for k in ks {
            for note in [false, true] {
                let mut app = App::new(Set::demo(), None, false);
                let (t, c) = (app.set.tracks[1].id, app.set.tracks[1].clips[0].id);
                let _ = app.update(Message::SelectTrack(t));
                let _ = app.update(Message::OpenClip(c));
                let _ = app.update(if note { Message::SelectNotes(vec![0]) } else { Message::SelectClip(Some(c)) });
                app.status.clear();
                let was = app.set.clone();
                let _ = app.update(Message::Key(k.clone()));
                let said = !app.status.is_empty() || app.hushed().is_some();
                // (a note that's moved can be seen to have)
                let seen = note && (k.contains("Up") || k.contains("Down") || k == "Delete" || k == "Backspace");
                assert!(app.set == was || said || seen, "{k} says nothing (a note chosen: {note})");
            }
        }
    }

    #[test]
    fn a_take_thats_too_quiet_or_too_loud_is_said_to_be() {
        let of = |v: f32| {
            let tone = (0..48000).flat_map(|i| [(i as f32 * 0.05).sin() * v; 2]).map(|x| x.clamp(-1.0, 1.0));
            loud_or_quiet(&Audio::new(tone.collect()))
        };
        assert!(of(0.01).unwrap().contains("quietly"));
        assert_eq!((of(0.1), of(0.9)), (None, None));
        assert!(of(1.6).unwrap().contains("too loud"));
        // one loud knock isn't a loud recording
        let mut knock = vec![0.2f32; 48000];
        knock[4000] = 1.0;
        assert_eq!(loud_or_quiet(&Audio::new(knock)), None);
    }

    #[test]
    fn silence_is_explained() {
        let mut app = App::new(Set::demo(), None, false);
        let ids: Vec<u64> = app.set.tracks.iter().map(|t| t.id).collect();
        assert_eq!(app.hushed(), None);
        let _ = app.update(Message::Mute(ids[2]));
        assert_eq!(app.hushed(), None, "one that's muted was meant to be");
        let _ = app.update(Message::Solo(ids[1]));
        assert_eq!(app.hushed().as_deref(), Some("Only Bass is heard"));
        let _ = app.update(Message::Solo(ids[0]));
        assert_eq!(app.hushed().as_deref(), Some("Only Pad and Bass are heard"));
        let _ = app.update(Message::HearAll);
        assert_eq!((app.hushed(), app.set.tracks[2].mute), (None, true));
        for i in [0, 1, 3] {
            let _ = app.update(Message::Mute(ids[i]));
        }
        assert_eq!(app.hushed().as_deref(), Some("Every track is muted"));
        let _ = app.update(Message::HearAll);
        assert!(app.hushed().is_none() && app.set.tracks.iter().all(|t| !t.mute));
        let _ = app.update(Message::Mute(crate::model::MASTER));
        assert_eq!(app.hushed().as_deref(), Some("Everything is muted"));
        let _ = app.update(Message::HearAll);
        assert_eq!(app.hushed(), None);
        // turned down, too
        let _ = app.update(Message::Volume(crate::model::MASTER, -60.0));
        assert_eq!(app.hushed().as_deref(), Some("Master is turned all the way down"));
        let _ = app.update(Message::HearAll);
        assert_eq!((app.hushed(), app.set.master.volume), (None, 0.0));
        let _ = app.update(Message::Volume(ids[0], -60.0));
        assert_eq!(app.hushed(), None, "one that's down was meant to be");
        for i in [1, 2, 3] {
            let _ = app.update(Message::Volume(ids[i], -60.0));
        }
        assert_eq!(app.hushed().as_deref(), Some("Every track is turned all the way down"));
        let _ = app.update(Message::HearAll);
        assert!(app.hushed().is_none() && app.set.tracks.iter().all(|t| t.volume > -1.0));
    }

    /// Play says so when what it's about to play is empty, and says nothing when it isn't.
    #[test]
    fn a_silent_part_is_explained() {
        let mut app = App::new(Set::demo(), None, false);
        assert_eq!(app.nothing_here(), None);
        let end = app.set.length();
        (app.set.looping, app.set.loop_start, app.set.loop_end) = (true, end + 4.0, end + 8.0);
        app.playhead = end + 4.0;
        assert!(app.nothing_here().unwrap().contains("loop button"));
        app.playhead = 0.0;
        assert_eq!(app.nothing_here(), None, "there's the song before it");
        app.set.looping = false;
        app.set.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| c.mute = true);
        assert!(app.nothing_here().unwrap().contains("Every clip is muted"));
        assert_eq!(App::new(Set::default(), None, false).nothing_here(), None, "that's said another way");
    }
}

#[cfg(test)]
mod steps {
    use super::*;

    /// Plugins found go on the chosen track, by a button or dragged: an instrument is what it plays,
    /// an effect is added to it.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn plugins_go_on_a_track() {
        crate::au_host::sys::install();
        let info = |id: &str, name: &str, instrument| crate::clap_host::Info {
            path: crate::au_host::PATH.into(),
            id: id.into(),
            name: name.into(),
            vendor: "Prsm".into(),
            instrument,
        };
        let mut app = App::new(Set::demo(), None, false);
        app.found = vec![info("aumu:Psin:Prsm", "Test sine", true), info("aufx:Gain:Prsm", "Test gain", false)];
        let (t, n) = (app.set.tracks[0].id, app.set.tracks.len());
        app.track = Some(t);
        let _ = app.update(Message::AddPlugin(1, false));
        assert_eq!(app.set.tracks[0].devices.len(), 1, "the effect's there");
        let _ = app.update(Message::AddPlugin(0, false));
        assert!(matches!(app.set.tracks[0].instrument, Instrument::Plugin { .. }));
        assert_eq!((app.set.tracks[0].devices.len(), app.set.tracks.len()), (1, n), "as its sound, not an effect");
        let _ = app.update(Message::Undo);
        assert!(!matches!(app.set.tracks[0].instrument, Instrument::Plugin { .. }));
        let _ = app.update(Message::AddPlugin(0, true));
        assert_eq!(app.set.tracks.len(), n + 1);
        // dragged
        let sine = Hear::Plugin { at: 0, name: "Test sine".into(), plays: true };
        let gain = Hear::Plugin { at: 1, name: "Test gain".into(), plays: false };
        let _ = app.update(Message::PickUp(gain.clone()));
        let _ = app.update(Message::DropOn(Some(app.set.tracks[1].id), 3.0));
        assert_eq!(app.set.tracks[1].devices.len(), 1);
        let _ = app.update(Message::PickUp(sine.clone()));
        let _ = app.update(Message::DropOn(Some(app.set.tracks[1].id), 3.0));
        assert!(matches!(app.set.tracks[1].instrument, Instrument::Plugin { .. }));
        let _ = app.update(Message::PickUp(sine));
        let _ = app.update(Message::DropOn(None, 3.0));
        assert_eq!(app.set.tracks.len(), n + 2);
        // an effect on nothing has nothing to change
        let was = app.set.clone();
        let _ = app.update(Message::PickUp(gain));
        let _ = app.update(Message::DropOn(None, 3.0));
        assert!(app.set == was && app.status.contains("over a track"), "{}", app.status);
    }

    /// What's changed by a switch, a menu or half a name is a step like any other, in its place.
    #[test]
    fn undo_goes_back_in_order() {
        let mut app = App::new(Set::demo(), None, false);
        let t = app.set.tracks[0].id;
        let _ = app.update(Message::AddDevice(t, "delay".into()));
        let d = app.set.tracks[0].devices[0].id;
        let mut was = vec![app.set.clone()];
        // (as a switch does it: nothing's let go of after)
        for m in [
            Message::DeviceParam(d, 0, 0.9),
            Message::Nudge(1.0),
            Message::Volume(t, -20.0),
            Message::DeviceParam(d, 0, 0.1),
            Message::Mute(t),
        ] {
            let _ = app.update(m);
            was.push(app.set.clone());
        }
        let last = was.pop().unwrap();
        for (i, w) in was.iter().enumerate().rev() {
            let _ = app.update(Message::Undo);
            assert!(app.set == *w, "back to {i}: {}", app.status);
        }
        for _ in 0..was.len() {
            let _ = app.update(Message::Redo);
        }
        assert!(app.set == last, "and on again");
    }

    /// Two switches are two steps, and a knob that's turned is one however far it goes.
    #[test]
    fn a_switch_is_a_step() {
        let mut app = App::new(Set::demo(), None, false);
        let t = app.set.tracks[0].id;
        let _ = app.update(Message::AddDevice(t, "delay".into()));
        let d = app.set.tracks[0].devices[0].id;
        let n = app.history_names().len();
        for v in [0.2, 0.9] {
            let _ = app.update(Message::Once(Box::new(Message::DeviceParam(d, 0, v))));
        }
        assert_eq!(app.history_names().len(), n + 2);
        for v in [0.3, 0.4, 0.5] {
            let _ = app.update(Message::DeviceParam(d, 0, v));
        }
        let _ = app.update(Message::Released);
        assert_eq!(app.history_names().len(), n + 3);
        assert_eq!(app.history_names()[0], "Turn a knob");
    }
}

#[cfg(test)]
mod files {
    use super::*;

    #[test]
    fn names_make_files() {
        for (name, file) in [
            ("Don't Stop (é) & 夜", "Don't Stop (é) & 夜"),
            ("AC/DC: live?", "AC-DC- live-"),
            ("  .hidden. ", "hidden"),
            ("...", "Song"),
            ("", "Song"),
        ] {
            assert_eq!(file_safe(name), file);
        }
        assert_eq!(of_kind("/a/My song v1.2".into(), "mp3"), PathBuf::from("/a/My song v1.2.mp3"));
        assert_eq!(of_kind("/a/My song.MP3".into(), "mp3"), PathBuf::from("/a/My song.MP3"));
        let mut s = Set::demo();
        s.name = "AC/DC".into();
        for (t, n) in s.tracks.iter_mut().zip(["Synth", "synth", "Synth", "Kick/Snare"]) {
            t.name = n.into();
        }
        let ids: Vec<u64> = s.tracks.iter().map(|t| t.id).collect();
        let names = stem_names(&s, &ids);
        assert_eq!(
            names[..],
            ["AC-DC - Synth.wav", "AC-DC - synth 2.wav", "AC-DC - Synth 3.wav", "AC-DC - Kick-Snare.wav"]
        );
    }
}

#[cfg(test)]
mod copies {
    use super::*;

    fn starts(app: &App, track: usize) -> Vec<f64> {
        let mut v: Vec<f64> = app.set.tracks[track].clips.iter().map(|c| c.start).collect();
        v.sort_by(f64::total_cmp);
        v
    }

    #[test]
    fn pasting_into_nothing() {
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(Message::SelectClip(Some(app.set.tracks[0].clips[0].id)));
        for m in [Message::Copy, Message::New, Message::Paste] {
            let _ = app.update(m);
        }
        assert!(app.status.contains("no tracks"), "{}", app.status);
    }

    /// Whoever asks for live coding is shown code, and it's running.
    #[test]
    fn live_coding_starts_with_code() {
        let mut app = App::new(Set::default(), None, false);
        let _ = app.update(Message::Template("live".into()));
        assert_eq!((app.tab, app.panel), (Tab::Script, true));
        assert!(!app.loops.is_empty() && !app.nothing_at_all(), "{:?}", app.script_log);
        assert!(app.status.starts_with("Press Play to hear this code"), "{}", app.status);
        assert!(!app.dirty, "nothing to save yet");
        // and an empty song is known for one (the band's has its click on)
        // (the demo's a whole song, its parts named)
        let demo = template("demo");
        assert!(demo.seconds(demo.length()) > 110.0 && !demo.looping, "{}", demo.seconds(demo.length()));
        let parts: Vec<&str> = demo.markers.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(parts, ["Start", "Build", "Main", "Break", "Main again", "End"]);
        for (name, empty) in [("band", false), ("empty", true), ("beat", false), ("demo", false), ("first", true)] {
            let mut app = App::new(Set::default(), None, false);
            let _ = app.update(Message::Template(name.into()));
            assert_eq!(app.nothing_at_all(), empty, "{name}");
        }
    }

    /// A copy's in step with the song as what it's of was, wherever in a bar the playhead is.
    #[test]
    fn copies_are_in_step() {
        let paste = |start: f64, length: f64, at: f64| {
            let mut app = App::new(Set::demo(), None, false);
            let t = app.set.tracks[3].id;
            app.set.tracks[3].clips.truncate(1);
            let c = &mut app.set.tracks[3].clips[0];
            (c.start, c.length) = (start, length);
            let id = c.id;
            for m in [
                Message::SelectTrack(t),
                Message::SelectClip(Some(id)),
                Message::Copy,
                Message::Seek(at),
                Message::Paste,
            ] {
                let _ = app.update(m);
            }
            (app.set.tracks[3].clips[1].start, app.status)
        };
        let (at, said) = paste(8.0, 8.0, 22.25);
        assert!(at == 20.0 && said.contains("start of bar 6"), "{at} {said}");
        // on a bar already, there's nothing to say
        let (at, said) = paste(8.0, 8.0, 20.0);
        assert!(at == 20.0 && !said.contains("in step"), "{said}");
        // straight after another that ends in the middle of one, there; a little on from it, the next bar
        assert_eq!(paste(8.0, 6.0, 14.0).0, 14.0);
        assert_eq!(paste(8.0, 6.0, 15.0).0, 16.0);
        // one that came in on a beat does so again; one between them's where it's put
        assert_eq!(paste(9.0, 4.0, 22.25).0, 22.0);
        assert_eq!(paste(9.5, 4.0, 22.25).0, 22.25);
    }

    /// Copies go one after another, however often it's asked for, and never unsaid on top of each other.
    #[test]
    fn copies_make_a_row() {
        let mut app = App::new(Set::demo(), None, false);
        let clip = app.set.tracks[3].clips[0].id;
        let _ = app.update(Message::SelectTrack(app.set.tracks[3].id));
        let _ = app.update(Message::SelectClip(Some(clip)));
        for m in [Message::Copy, Message::Seek(16.0), Message::Paste, Message::Paste, Message::Paste] {
            let _ = app.update(m);
        }
        assert_eq!(starts(&app, 3), [8.0, 16.0, 24.0, 32.0]);
        // the last of them's in sight, start and end, and so are copies made after it
        let wide = ((app.size.0 - arrange::HEADER) / app.zoom) as f64;
        let seen = |app: &App| {
            let (_, c) = app.set.clip(app.selected[0]).unwrap();
            app.scroll <= c.start && c.start + c.length < app.scroll + wide
        };
        assert!(seen(&app), "{}", app.scroll);
        let many = app.set.clone();
        for _ in 0..6 {
            let _ = app.update(Message::Duplicate);
            assert!(seen(&app), "{}", app.scroll);
        }
        app.set = many;
        // into a row that's full, it goes to the end
        let _ = app.update(Message::SelectClip(Some(clip)));
        let _ = app.update(Message::Duplicate);
        assert_eq!(starts(&app, 3), [8.0, 16.0, 24.0, 32.0, 40.0]);
        // on top of one, it's said
        let _ = app.update(Message::Seek(8.0));
        let _ = app.update(Message::Paste);
        assert!(app.status.contains("on top of another"), "{}", app.status);
        // and where it can't go
        let _ = app.update(Message::AddTrack(Kind::Audio, Instrument::kit()));
        let was = app.set.clone();
        let _ = app.update(Message::Paste);
        assert!(app.set == was && app.status.contains("notes go on a synth"), "{}", app.status);
    }
}

#[cfg(test)]
mod note_copies {
    use super::*;

    /// However often notes are pasted or copied, no two are in one place.
    #[test]
    fn notes_do_not_pile_up() {
        for how in [Message::Paste, Message::Duplicate] {
            let mut app = App::new(Set::demo(), None, false);
            let clip = app.set.tracks[3].clips[0].id;
            let _ = app.update(Message::SelectTrack(app.set.tracks[3].id));
            let _ = app.update(Message::OpenClip(clip));
            let _ = app.update(Message::SelectNotes(vec![0, 1]));
            let _ = app.update(Message::Copy);
            for _ in 0..6 {
                let _ = app.update(how.clone());
                let n = &app.open_clip().unwrap().1.notes;
                for (i, a) in n.iter().enumerate() {
                    assert!(!n[i + 1..].iter().any(|b| same_place(b, a.key, a.start)), "{how:?}: {a:?} twice");
                }
            }
            assert!(app.open_clip().unwrap().1.notes.len() > 9, "{how:?}: some were put in");
            assert!(app.status.contains("No room left"), "{how:?}: {}", app.status);
        }
        // dragged onto another, it's said
        let mut app = App::new(Set::demo(), None, false);
        let clip = app.set.tracks[3].clips[0].id;
        let _ = app.update(Message::OpenClip(clip));
        let (a, b) = {
            let n = &app.open_clip().unwrap().1.notes;
            (n[0].clone(), n[1].clone())
        };
        let _ = app.update(Message::SelectNotes(vec![0]));
        let keys = b.key as i32 - a.key as i32;
        let _ = app.update(Message::MoveNotes { keys, beats: b.start - a.start, copy: false });
        assert!(app.status.contains("on top of another note"), "{}", app.status);
    }
}

#[cfg(test)]
mod from_the_end {
    use super::*;

    #[test]
    fn play_finds_something_to_play() {
        let mut app = App::new(Set::demo(), None, false);
        app.set.looping = false;
        for (at, from) in [(0.0, None), (15.0, None), (16.0, Some(0.0)), (90.0, Some(0.0))] {
            app.playhead = at;
            assert_eq!(app.nothing_after(), from, "from {at}");
        }
        // what's just been pasted at the end is heard, with all before it
        let _ = app.update(Message::SelectTrack(app.set.tracks[3].id));
        let _ = app.update(Message::SelectClip(Some(app.set.tracks[3].clips[0].id)));
        for m in [Message::Copy, Message::Seek(16.0), Message::Paste] {
            let _ = app.update(m);
        }
        assert_eq!(app.nothing_after(), Some(0.0));
        // round a loop, silence at its end is only a rest
        (app.set.looping, app.set.loop_start, app.set.loop_end) = (true, 8.0, 40.0);
        app.playhead = 30.0;
        assert_eq!(app.nothing_after(), None);
        app.playhead = 50.0;
        assert_eq!(app.nothing_after(), Some(8.0), "back into the loop");
        // played to its end, it stops, a little after; but not for someone who may go on
        let mut app = App::new(Set::demo(), None, false);
        (app.set.looping, app.playing) = (false, true);
        for (at, over) in [(8.0, None), (17.0, None), (21.0, Some(0.0))] {
            app.playhead = at;
            assert_eq!(app.over(), over, "at {at}");
        }
        for hold in [
            |a: &mut App| a.set.metronome = true,
            |a: &mut App| a.recording = true,
            |a: &mut App| {
                a.set.tracks[0].arm = true;
            },
        ] {
            let mut app = App::new(Set::demo(), None, false);
            (app.set.looping, app.playing, app.playhead) = (false, true, 90.0);
            hold(&mut app);
            assert_eq!(app.over(), None);
        }
        let _ = app.update(Message::MidiIn([0x90, 60, 100]));
        let _ = app.update(Message::Tick);
        assert!(app.playing, "someone's playing along");
        app.touched = app.touched.map(|t| t - Duration::from_secs(20));
        let _ = app.update(Message::Tick);
        assert_eq!((app.playing, app.playhead), (false, 0.0), "{}", app.status);
        // what recording leaves on doesn't keep it from stopping: the letters, and the track's light
        let mut app = App::new(Set::demo(), None, false);
        let id = app.set.tracks[0].id;
        let _ = app.update(Message::SelectTrack(id));
        app.set_piano(true);
        app.arm_for_piano();
        assert!(app.set.tracks[0].arm && app.piano_on());
        (app.set.looping, app.playing, app.playhead) = (false, true, 90.0);
        assert!(app.over().is_some());
        // but playing with the letters does, for as long as that goes on
        let _ = app.piano_press(piano::Press::Note(0, true));
        let _ = app.piano_press(piano::Press::Note(0, false));
        assert_eq!(app.over(), None);
        app.touched = app.touched.map(|t| t - Duration::from_secs(20));
        assert!(app.over().is_some());
        // (and what was played for the recording isn't playing along with it)
        let _ = app.piano_press(piano::Press::Note(0, true));
        let _ = app.piano_press(piano::Press::Note(0, false));
        let _ = app.update(Message::TogglePlay);
        assert!(app.touched.is_none());
        // and wherever it's put, it's in sight
        for (from, to) in [(400.0, 0.0), (0.0, 400.0), (400.0, 90.0)] {
            app.scroll = from;
            let _ = app.update(Message::Seek(to));
            assert!(app.scroll <= to && to < app.scroll + 20.0, "{to} from {from}: {}", app.scroll);
        }
        app.scroll = 2.0;
        let _ = app.update(Message::Seek(6.0));
        assert_eq!(app.scroll, 2.0, "in sight already, nothing moves");
        // with nothing to play at all, the clock may as well run
        let mut app = App::new(Set::default(), None, false);
        app.playhead = 8.0;
        assert_eq!(app.nothing_after(), None);
    }
}

#[cfg(test)]
mod news {
    use super::*;

    #[test]
    fn what_is_said_goes_when_it_has_been_read() {
        let mut app = App::new(Set::demo(), None, false);
        let secs = Duration::from_secs;
        let mut old = |s: &str, after: u64| {
            app.status = s.into();
            app.is_old_news(secs(after))
        };
        assert!(!old("Its notes are above", 5) && old("Its notes are above", 9));
        // trouble's there for longer, and what isn't done yet till it is
        assert!(!old("Couldn't open it: it's damaged", 15) && old("Couldn't open it: it's damaged", 21));
        assert!(!old("Exporting…", 500));
        // the next thing that happens takes it down, whatever that is; until then, nothing does
        app.status = "Its notes are above".into();
        let _ = app.update(Message::Noop);
        assert!(!app.status.is_empty());
        app.said -= secs(9);
        let _ = app.update(Message::Noop);
        assert!(app.status.is_empty());
        // and what's new starts afresh, the same words or not
        let q = || Message::Paste;
        let _ = app.update(q());
        app.said -= secs(30);
        let _ = app.update(q());
        assert!(app.status.starts_with("Nothing to paste"), "{}", app.status);
        let _ = app.update(Message::ToggleLoop);
        let _ = app.update(Message::Noop);
        assert!(!app.status.is_empty());
    }
}

#[cfg(test)]
mod making_way {
    use super::*;

    fn unsaved(path: Option<PathBuf>) -> App {
        let mut app = App::new(Set::demo(), path, false);
        let _ = app.update(Message::SetName("My masterpiece".into()));
        let _ = app.update(Message::Released);
        app
    }

    /// A song that isn't saved is asked about before another takes its place, however that's come to.
    #[test]
    fn it_asks_first() {
        let dir = std::env::temp_dir().join(format!("prismo-way-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let other = dir.join("other.prismo");
        std::fs::write(&other, Set::demo().to_json()).unwrap();
        for m in [Message::New, Message::Template("beat".into()), Message::OpenPath(other)] {
            // stay
            let mine = dir.join("mine.prismo");
            let mut app = unsaved(Some(mine.clone()));
            app.home = true;
            let _ = app.update(m.clone());
            assert!(app.closing.is_some() && app.set.name == "My masterpiece", "{m:?}");
            let _ = app.update(Message::Close(Close::Stay));
            assert!(app.closing.is_none() && app.leaving.is_none() && app.set.name == "My masterpiece");
            // save, and go on
            let _ = app.update(m.clone());
            let _ = app.update(Message::Close(Close::Save));
            assert!(app.closing.is_none() && app.set.name != "My masterpiece", "{m:?}: {}", app.status);
            let kept = Set::from_json(&std::fs::read_to_string(&mine).unwrap()).unwrap();
            assert_eq!(kept.name, "My masterpiece");
            // go on without: and even so, Undo has it
            let mut app = unsaved(None);
            let _ = app.update(m.clone());
            let _ = app.update(Message::Close(Close::Lose));
            assert!(app.closing.is_none() && app.set.name != "My masterpiece", "{m:?}");
            let _ = app.update(Message::Undo);
            assert_eq!(app.set.name, "My masterpiece", "{m:?}");
            // with nothing to lose, there's nothing to ask
            let mut app = App::new(Set::demo(), None, false);
            let _ = app.update(m.clone());
            assert!(app.closing.is_none(), "{m:?}");
        }
        // the autosave isn't written over by the song it's to replace
        let mut app = unsaved(None);
        app.leaving = Some(Box::new(Message::RestoreAutosave));
        let last = app.last_save;
        let _ = app.update(Message::Autosave);
        assert_eq!(app.last_save, last);
        let _ = app.update(Message::Close(Close::Stay));
        let _ = app.update(Message::RestoreAutosave);
        assert!(app.closing.is_some() && app.set.name == "My masterpiece");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Its sounds come back with it, and none of the other song's under the same number.
    #[test]
    fn undo_brings_its_sounds_back() {
        let mut app = unsaved(None);
        let _ = app.update(Message::Template("empty".into()));
        let _ = app.update(Message::Close(Close::Lose));
        app.pool.sounds.insert(1, Arc::new(pool::Audio::new(vec![0.0; 8])));
        let _ = app.update(Message::Undo);
        assert!(app.pool.sounds.is_empty());
    }

    /// Undo leads back to the song before, and to its file: saving goes there, and never over the other.
    #[test]
    fn undo_goes_back_to_its_file() {
        let dir = std::env::temp_dir().join(format!("prismo-way-back-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (mine, other) = (dir.join("mine.prismo"), dir.join("other.prismo"));
        let theirs = Set { name: "Theirs".into(), ..Set::demo() }.to_json();
        let name = |p: &PathBuf| Set::from_json(&std::fs::read_to_string(p).unwrap()).unwrap().name;
        let wish = dir.join("beat.wish");
        std::fs::write(&wish, "bpm(120)").unwrap();
        let another = Set { name: "Brought in".into(), ..Set::demo() };
        for m in [
            Message::New,
            Message::Template("beat".into()),
            Message::OpenPath(other.clone()),
            Message::OpenPath(wish),
            Message::ImportedProject(Some(Ok((another, vec![])))),
        ] {
            std::fs::write(&other, &theirs).unwrap();
            let _ = std::fs::remove_file(&mine);
            let mut app = unsaved(Some(mine.clone()));
            app.home = true;
            let _ = app.update(m.clone());
            let _ = app.update(Message::Close(Close::Lose));
            let to = app.path.clone();
            assert_ne!(to, Some(mine.clone()), "{m:?}");
            let _ = app.update(Message::Undo);
            assert_eq!((app.set.name.as_str(), &app.path), ("My masterpiece", &Some(mine.clone())), "{m:?}");
            let _ = app.update(Message::Redo);
            assert_eq!(app.path, to, "{m:?}: and there again");
            let _ = app.update(Message::Undo);
            let _ = app.update(Message::Save);
            assert_eq!((name(&mine).as_str(), name(&other).as_str()), ("My masterpiece", "Theirs"), "{m:?}");
        }
        // a step within a song leaves its file be, even one it was saved to since
        let mut app = unsaved(None);
        let _ = app.update(Message::Saved(Some(mine.clone())));
        let _ = app.update(Message::Undo);
        assert_eq!(app.path, Some(mine));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
