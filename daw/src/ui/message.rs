// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What can happen in the window: every button, key and drag is one of these messages.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Arrange,
    /// The grid to play from.
    Clips,
    /// Making sounds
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
    /// Everything on the network with Ableton Link.
    Link,
    /// The beat that comes from a MIDI port.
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
    /// The window's been told to close.
    Ask,
    Save,
    Lose,
    /// Not after all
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
    /// Where its sound comes back in.
    Hear(Option<crate::model::From>),
    Ms(f32),
    /// Time how long it takes to come back.
    LineUp,
    /// A track that records it.
    Record,
}

/// What effect settings are of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FxOf {
    /// One effect
    One(u64),
    /// All of a track's.
    All(u64),
}

#[derive(Debug, Clone)]
pub enum Message {
    Noop,
    /// Right-click menus: open one (its place in the lanes' own coordinates), a track's, do
    /// what was chosen, close it.
    OpenMenu(menus::Menu),
    TrackMenu(u64),
    /// A knob's, where the pointer is.
    KnobMenu(u64, Target, String, f32),
    /// A knob was clicked, and not turned.
    KnobStill,
    /// Another page of the menu that's open.
    MenuPage(menus::MenuOf),
    /// What can be done to the open clip's notes.
    NotesMenu,
    /// Where how hard each note's played is changed; and where a recording is.
    HowHard,
    FindRecording,
    /// The feel the open clip plays with; one taken from a clip (the open one's, if it's none).
    Feel(Option<String>),
    /// The keyboard that plays a track.
    Keyboard(u64, Option<String>),
    /// What the song's tuned to, and the key that's built up from.
    Tuning(String),
    TuningRoot(u8),
    TuningRead(Result<crate::tuning::Tuning, String>),
    TakeFeel(Option<u64>),
    Strum,
    Arpeggio,
    Chop(f64),
    Ornament,
    /// Make something up for the open clip.
    Idea(edit::Idea),
    MenuDo(Vec<Message>),
    CloseMenu,
    /// The clip that's open goes round and round while it's worked on, or stops; and only its track's
    /// heard, or the rest with it.
    LoopClip,
    LoopAlone,
    /// Only from one beat of what the open clip holds to another.
    LoopBeats(f64, f64),
    /// Escape: close whatever is on top.
    Dismiss,
    LanesScrolled(f32),
    Resized(iced::Size),
    /// The window's being resized: how big it is, whatever size things are in it, has to be asked.
    Resizing(iced::window::Id),
    /// How big everything is: 1 is as designed.
    Size(f32),
    /// The first steps: begin them, or put them away; go to where the current one happens.
    FirstSteps(bool),
    ShowMe,
    NextStep(guide::Next),
    DuplicateTrack(u64),
    /// Select a track and show its sound and effects.
    OpenTrack(u64),
    /// Type a new name for a track, or (None) be done with it.
    Rename(Option<u64>),
    /// A track's name was pressed: twice is to rename it.
    NamePress(u64),
    /// Set the export up for a purpose (see `export::FOR`); show its details.
    ExportFor(usize),
    ExportMore,
    /// A file dragged onto the window.
    FileDropped(PathBuf),
    /// Every sound that was dropped together has come.
    DroppedAll,
    // Transport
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
    // Song
    AddMarker(f64),
    Launch(usize),
    Freeze(u64),
    /// A track gets a modulator: an LFO (false) or an envelope (true).
    AddMod(u64, bool),
    /// Plugins in a process of their own (crash-safe) or in Prismo's.
    Sandbox(bool),
    /// The open clip written as Wish: shown or not, edited, run (again: the next time round).
    ClipWish,
    ClipCode(iced::widget::text_editor::Action),
    ClipRun(bool),
    /// Open the help at a page (None closes it).
    Help(Option<usize>),
    /// A Wish lesson, into the Wish tab and running.
    Lesson(usize),
    /// Draw a shape (arrange::SHAPES) into a lane over the loop.
    LaneShape(u64, Target, usize),
    /// Write a Wish script to a file.
    SaveWish(String),
    /// A plugin's state kept as a preset (its owner: a track or a device), or one loaded.
    PresetSave(u64),
    PresetLoad(u64, String),
    AudioDevice(String),
    AudioRate(String),
    AudioBuffer(String),
    AudioCores(String),
    AudioLook,
    /// Hear whether sound comes out, and where, whatever the song's doing.
    TestSound,
    AudioInput(String),
    AudioCue(String),
    /// Hear a track in the headphones.
    Cue(u64),
    /// What an audio track records.
    RecordFrom(u64, crate::model::From),
    /// The open audio clip cut where its sounds start, or every so many beats.
    SliceTransients,
    SliceEvery(f64),
    BrowseQuery(String),
    BrowseShelf(String),
    /// A star for something in Browse, or off it, by its key.
    Star(String),
    /// The words a starred thing's given, and which of them to show.
    StarTags(String, String),
    StarTag(Option<String>),
    /// Folders of sounds of the user's own.
    AddFolder,
    FolderAdded(Option<PathBuf>),
    DropFolder(PathBuf),
    /// Only the sounds in this folder; only those of this kind.
    SampleFolder(Option<PathBuf>),
    SampleKind(Option<u8>),
    BrowseScan,
    BrowseFound(Vec<crate::shelf::Found>),
    /// Hear a sound file (None: stop)
    /// play something in Browse, or stop it if it's playing (None stops whatever is).
    Hear(Option<Hear>),
    HearLoaded(Hear, Result<Arc<Audio>, String>),
    /// A sound file onto an audio track at the playhead.
    AddSample(PathBuf),
    /// An instrument (by its label) on the selected track, or a new one.
    UseInstrument(String, bool),
    /// A script into the Wish tab.
    UseScript(String),
    /// The X/Y pad: what an axis moves (false: X), and the pad moved (0 .. 1 each).
    XyTarget(bool, String),
    XyMove(f32, f32),
    /// The drum grid: a step set or cleared (key, start, length), accented, flammed, its chance
    /// fill (or clear) a drum's squares, from one beat to another.
    GridPaint {
        key: u8,
        from: f64,
        to: f64,
        step: f64,
        on: bool,
    },
    /// What a click on a square is to make.
    GridHit(grid::Hit),
    /// Every drum of the kit, or the ones there's most use for.
    AllDrums(bool),
    GridAccent(u8, f64),
    GridFlam(u8, f64),
    GridChance(u8, f64),
    DrumView,
    /// Undo this many steps.
    UndoTo(usize),
    RedoTo(usize),
    /// The song as it was at one of its saves, and what that's called.
    BackToVersion(usize),
    NameVersion(usize, String),
    /// More of the steps and versions there are in History.
    Earlier,
    /// Ask what of the history is to be let go of, or don't.
    AskCompress(bool),
    /// Let go of what hasn't a name, but for so many of the last steps.
    Compress(usize),
    /// Open a set from its file (a recent one, a saved version).
    OpenPath(PathBuf),
    /// A set to start from: "demo", "beat", "band", "live".
    Template(String),
    RestoreAutosave,
    HomeClose,
    ShowHome,
    /// The export dialog: open, its settings, go.
    ExportOpen,
    ExportClose,
    ExportFormat(String),
    ExportRange(bool),
    ExportLufs(String),
    ExportRate(u32),
    ExportDither,
    ExportGo,
    /// MIDI learn on or off.
    Learn,
    RemoveMapping(usize),
    Mpe(bool),
    /// A controller message (from the input, or a test).
    MidiIn([u8; 3]),
    /// A track gets a follower, steps or a Wish shape.
    AddModOf(u64, String),
    /// A follower listens to a track (by name; "Itself").
    ModFollow(u64, u64, String),
    ModStep(u64, u64, usize, f32),
    ModStepCount(u64, u64, i32),
    ModExpr(u64, u64, String),
    SnapshotTake,
    SnapshotRecall(usize),
    /// Recall it when the playhead reaches the next bar.
    SnapshotLaunch(usize),
    SnapshotRemove(usize),
    SnapshotRename(usize, String),
    /// The open clip plays take n.
    UseTake(usize),
    /// The open clip plays take n between the loop points.
    CompTake(usize),
    /// A clip goes round to the end of the part of the song it's in.
    FillPart(u64),
    /// The open clip's copies are changed to what it is now.
    MatchTwins,
    /// Each track's listened to and turned to where it belongs; and where that is.
    Balance,
    Balanced(Vec<(u64, f32)>),
    /// What's just been played in is put in time.
    InTime,
    /// What's just been played over a clip's notes is to be instead of them.
    OnlyNew,
    /// A track's sound, as it came.
    PutBack(u64),
    /// A track, louder or quieter by so many decibels.
    Louder(u64, f32),
    /// An effect's Mix, turned to that.
    LessOf(u64, usize, f32),
    /// Another ready-made beat or tune, in place of the one just begun with.
    AnotherOne,
    /// The sound after the one it has, of its kind, for the chosen track.
    NextSound,
    /// The part of the open recording to take from another (song beats), or none.
    MarkPart(Option<(f64, f64)>),
    /// Take what's marked out of a recording, closing the gap or not.
    CutMarked(bool),
    /// The paper (light) theme on or off.
    Paper(bool),
    ModSelect(u64),
    /// Track, modulator, which setting (rate, phase, attack, decay, sustain, release), value.
    ModSet(u64, u64, usize, f32),
    ModWave(u64, u64, crate::model::Wave),
    /// Gear on a track, and gear that keeps time (on or off).
    Gear(u64, GearDo),
    BeatTo(String, bool),
    Close(Close),
    /// The backup that's later than the project: use it, or leave it be.
    Newer(bool),
    KeepTime(With),
    /// What others on the network can hear.
    ShareSound(Shares),
    /// Time a box outside, by its device.
    LineUpBox(u64),
    /// Turn a control with a knob of one's own (None: a new one).
    KnobRoute(u64, Option<u64>, Target),
    /// Track, modulator, its name.
    ModName(u64, u64, String),
    /// Route the selected modulator (or a new LFO) to a control.
    ModRoute(u64, Target),
    ModDepth(u64, u64, usize, f32),
    ModUnroute(u64, u64, usize),
    ModOn(u64, u64),
    ModRemove(u64, u64),
    FreezeDone(u64, String),
    RemoveMarker(usize),
    RenameMarker(usize, String),
    /// A part begins somewhere else.
    MoveMarker(usize, f64),
    /// A part, music and all: played again, taken out, or changing places with the next (with whose
    /// menu it was).
    PartTwice(usize),
    PartOut(usize),
    PartLater(usize, usize),
    AddTempo,
    /// Whether a tempo change comes little by little.
    TempoSmooth(usize),
    /// Bars put in before the one at a beat, taken out from it on, or played again.
    InsertBars(f64, u32),
    RemoveBars(f64, u32),
    RepeatBars(f64, u32),
    /// The loop there is, laid out as a whole song.
    MakeSong,
    /// The end of the song fades to nothing.
    FadeOut,
    /// The song's file, in its folder.
    ShowSong,
    TempoAt(usize, String, String),
    RemoveTempo(usize),
    AddMeter,
    MeterAt(usize, String, String, String),
    RemoveMeter(usize),
    BeatsPerBar(u32),
    SetName(String),
    // Tracks
    AddTrack(Kind, Instrument),
    RemoveTrack(u64),
    SelectTrack(u64),
    /// One of the clips that are chosen has been taken hold of, on this track: the rest go with it.
    HoldClips(u64),
    RenameTrack(u64, String),
    /// Never mind the name being written: whatever it's of has the one it had.
    NameBack,
    SetInstrument(u64, String),
    Mute(u64),
    Solo(u64),
    /// No track holds the others silent any more, nor is all of it muted.
    HearAll,
    /// The song's too loud to play cleanly: Master's turned down by as much.
    TurnDown,
    /// A track onto one end of the crossfader (-1 its left, 1 its right), or off it.
    Side(u64, i8),
    Crossfade(f32),
    Arm(u64),
    Volume(u64, f32),
    Pan(u64, f32),
    /// A track later than it's written, or earlier, in milliseconds.
    Shift(u64, f32),
    /// To where that's done, for this track.
    ShowShift(u64),
    Released,
    /// A change that's all there is to it, by a control that's pressed and not held.
    Once(Box<Message>),
    Output(u64, String),
    Fold(u64),
    TrackColor(u64, u8),
    MoveTrack(u64, i32),
    /// A track's header is taken hold of, carried over another, and let go.
    TrackHold(u64),
    TrackOver(u64),
    TrackDrop,
    /// The mouse's button has gone down, and has come up, wherever it is.
    ButtonDown,
    ButtonUp,
    /// Something in Browse is taken hold of, and let go of over the song: on a track (or under them
    /// all), at a beat.
    PickUp(Hear),
    /// Or it's only clicked: to hear it.
    PutDown(Hear),
    DropOn(Option<u64>, f64),
    /// The same in the grid: on a track, or a new one, in a row.
    DropIn(Option<u64>, usize),
    AddSend(u64, String),
    SendLevel(u64, usize, f32),
    SendPre(u64, usize),
    RemoveSend(u64, usize),
    // Automation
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
    /// Bend the line after a point.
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
    // Devices
    /// Another sound that plays along with a track.
    AddLayer(u64),
    /// Another sound for one drum (a key), on the open clip's track.
    PadSound(u8),
    /// What a drum of the kit in hand could be instead, by its key; and one of them: its track, its key,
    /// and which kit's to have.
    DrumMenu(u8),
    DrumFrom(u64, u8, Option<String>),
    Hears(u64, Option<crate::model::Hears>),
    /// A track for one of the other outputs of a track's plugin (from 0), or for each of them.
    SplitOut(u64, Option<u8>),
    /// A track that plays the notes a track's plugins make.
    PlayMade(u64),
    AddNoteFx(u64, crate::notefx::Does),
    /// What one of a track's note effects does now, or whether it's on.
    NoteFx(u64, crate::notefx::NoteFx),
    RemoveNoteFx(u64, u64),
    AddDevice(u64, String),
    RemoveDevice(u64),
    DeviceOn(u64),
    /// Hear an effect's other settings (A or B). With none yet, they begin as these.
    Compare(u64),
    /// Make the settings that aren't heard the same as those that are.
    CompareCopy(u64),
    /// Keep the settings that are heard, and be done comparing.
    CompareKeep(u64),
    MoveDevice(u64, i32),
    DeviceParam(u64, usize, f32),
    Sidechain(u64, String),
    /// The track a track's vocoder speaks with.
    SpeaksWith(u64, Option<u64>),
    InstParam(u64, String, f32),
    InstGroup(String),
    /// Every effect to choose from, or the few that most songs use.
    AllFx(bool),
    ParamFilter(String),
    Automate(u64, Target),
    // Clips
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
    /// Split what's chosen at a beat; take out what of it is in the bar that beat's in.
    SplitAt(f64),
    EmptyBar(f64),
    /// Have a track come into the song later: see `App::next_entrance`.
    ComeInLater(u64),
    /// Have it stop sooner: see `App::next_exit`.
    EndEarlier(u64),
    /// The project's name, ready to be typed over.
    NameSong,
    Join,
    Copy,
    Cut,
    Paste,
    ClipMute,
    /// The chosen clips (or the open one) go round, or stop.
    ClipLoop,
    /// The part of the open clip that repeats.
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
    /// How the open recording is stretched.
    ClipStretch(crate::model::Stretch),
    /// Pin a moment of it (seconds) where it is; move a pin to a beat of its own; take one out.
    PinIn(f64),
    PinTo(usize, f64),
    PinOut(usize),
    /// Look for its beats, and what was found.
    FindBeats,
    BeatsFound(u64, Option<crate::tempo::Beats>),
    /// Make the song's tempo that of the open recording.
    FollowClip,
    ClipTranspose(f32),
    Normalize,
    // Notes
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
    /// What the strip under the notes shows.
    Under(roll::Under),
    /// Have the open clip move one of its track's controls.
    Carry(Target),
    /// Make edits to one of a group's tracks to all of them.
    Together(u64),
    /// Turn a clip into audio, where it is.
    ToAudio(u64),
    /// A line drawn in it.
    DrawUnder(Vec<crate::model::Point>),
    /// Put a stretch of it back to rest.
    WipeUnder {
        from: f64,
        to: f64,
    },
    Grid(f64),
    Quantize,
    Legato,
    Transpose(i32),
    /// The whole song higher or lower, by semitones.
    ShiftSong(i32),
    /// The song in minor (true) or in major, from the same first note.
    TurnSong(bool),
    /// The menu of a note, or of them all.
    NoteMenu(Option<usize>),
    /// The menu of a hit in the drum squares, or of them all; and how many times in four it plays.
    HitMenu(Option<(u8, f64)>),
    HitPlays(u8, f64, u8),
    /// What's been recorded, by as much as the song's been moved without it.
    ShiftSung,
    FitScale,
    Chord(String),
    /// Others to have in place of the chord in hand, and one of them: its root, and whether it's minor.
    OtherChords,
    SwapChord(u8, bool),
    Humanize,
    ScaleRoot(String),
    ScaleKind(String),
    StepInput,
    // View
    Zoom {
        factor: f32,
        anchor: f64,
    },
    Scroll(f64),
    SetView(View),
    SetTab(Tab),
    TogglePanel,
    // History and files
    Undo,
    Redo,
    New,
    Open,
    Opened(Option<(PathBuf, String)>),
    Save,
    SaveAs,
    /// A copy without what came before, and where it goes.
    SaveBare,
    SavedBare(Option<PathBuf>),
    Saved(Option<PathBuf>),
    Bounce,
    /// Where to, and whether it was too loud to fit.
    Bounced(Result<(PathBuf, bool), String>),
    /// Straight to a 32-bit WAV of the whole song.
    BounceWav,
    /// Where to write what's being exported; none, if that was called off.
    ExportTo(Option<PathBuf>),
    /// Show what was just made, in its folder.
    ShowMade,
    ExportStems,
    StemsTo(Option<PathBuf>),
    /// Where, how many, and by how much they were turned down to fit.
    StemsDone(Result<(PathBuf, usize, Option<f32>), String>),
    ExportMidi,
    /// Write the set as a DAWproject, for other DAWs.
    ExportProject,
    ExportedProject(Result<PathBuf, String>),
    /// Read a DAWproject from another DAW.
    ImportProject,
    /// Bring in tracks from another song: choose its file, or this one; what was read; one of its tracks,
    /// all of them or none; what's on them too, or only their sounds; and do it, or don't.
    BringFind,
    BringFrom(PathBuf),
    BringRead(Option<Box<Result<crate::bring::Other, String>>>),
    BringPick(u64),
    BringAll(bool),
    BringBare(bool),
    BringIn,
    BringOff,
    ImportedProject(Option<Result<(Set, Vec<String>), String>>),
    /// What a look round the window found; look again; go on to the next control or back.
    Seen(Vec<say::Node>),
    Look,
    RoundTo(i32),
    /// What a control had to say: its name, what was asked, and what's to be done.
    Answered(String, say::Ask, Vec<(String, Message)>),
    Reader(crate::reader::Heard),
    /// The window's ready for a reader; how big its dots are; it's in front or not.
    ReaderReady,
    Scale(f32),
    Front(bool),
    /// The opening's next picture, and no more of it.
    SplashNext(std::time::Instant),
    SplashSkip,
    /// A recording taken apart: that of the chosen clip, or this one; what came of it; enough of it.
    SplitChosen,
    SplitParts(u64),
    PartsMade(u64, Result<Vec<(PathBuf, Arc<Audio>)>, String>),
    PartsStop,
    /// A film to make music to: choose one, and what's done with it.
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
    /// Prismo's own sounds, made or stopped being made.
    MakeLibrary,
    StopLibrary,
    /// Nothing but to show how far it's got.
    LibraryLook,
    LibraryMade(Result<usize, String>),
    /// A Wish script's file: read into the Wish tab.
    WishFile(PathBuf),
    WishOpen,
    /// What didn't come over from another DAW has been read.
    CameRead,
    ImportMidi,
    MidiFile(Option<Vec<u8>>),
    ImportAudio,
    AudioLoaded(Vec<(PathBuf, Result<Arc<Audio>, String>)>),
    SoundsLoaded(Vec<(u64, Result<Arc<Audio>, String>)>),
    /// Look for the sounds that are missing in a folder of the user's choosing.
    FindLost,
    /// Where they were found, by where they were; and whether it was the user who asked.
    LostFound(Vec<(String, PathBuf)>, bool),
    /// Put the word about missing sounds away.
    LostLater,
    VariantsMade(Vec<(Variant, Arc<Audio>)>),
    Collect,
    Autosave,
    /// A few seconds have gone by: back up what's changed, if anything has.
    BackUp,
    // MIDI input
    // the clip grid: its squares are a track and a row.
    GridPress(u64),
    GridRelease,
    GridScene(usize),
    /// A track, or all of them.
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
    /// Make a clip of what was last played on the keyboard.
    KeepPlayed,
    MidiRefresh,
    /// The same, when asked to: it says what it found.
    MidiLook,
    MidiPort(String),
    /// Setup with what few need, or without.
    MoreSetup(bool),
    /// Switch an early feature on or off.
    Early(super::early::Early, bool),
    /// Whether agents may use the song that's open.
    LetAgents(bool),
    /// Disconnect those that are.
    SendAgentsAway,
    /// What to paste for one to be told about Prismo.
    CopyAgentLine,
    /// The rarer kinds of track to add.
    MoreTracks(bool),
    /// Put a known controller to work, or leave it a plain one.
    UseDeck(String, bool),
    /// A port's a box of faders.
    FaderBox(String),
    /// Look for keyboards over Bluetooth, or stop.
    BluetoothLook(bool),
    BluetoothJoin(crate::bluetooth::Found),
    BluetoothLeave,
    /// Pick up the keyboard that was connected last time.
    BluetoothWake,
    // The command palette
    /// All of the screen, or a window again.
    FullScreen,
    OpenPalette,
    /// Letters are notes, or shortcuts again.
    TogglePiano,
    Piano(piano::Press),
    /// Everything held on it let go.
    PianoOff,
    /// A tap in time: enough of them set the tempo.
    Tap,
    /// A beat or a tune (patterns::ALL) into the song.
    UsePattern(usize),
    /// A beat or a tune that suits it, onto an empty track, and opened.
    ReadyMade(u64),
    /// What kind of sound Browse lists.
    BrowseGroup(String),
    /// Every sound, in Browse, for this track.
    MoreSounds(u64),
    /// The Studio: its page, the drum it's on, dials turned, a kind chosen, a corner's sound,
    /// where a blend's light is, and the tune that plays.
    StudioPage(crate::studio::Page),
    StudioPad(usize),
    StudioTurn(Vec<(usize, f32)>),
    StudioSet(Vec<(String, f32)>),
    /// What moves the wave, or how: what that does, in a sentence, and what it sets.
    StudioMover(&'static str, Vec<(String, f32)>),
    StudioCorner(usize, String),
    StudioBlend(f32, f32),
    StudioTune(Option<crate::studio::Tune>),
    /// The Player's toy, its mood, a dot of its grid, and what it plays into the song.
    StudioToy(crate::selfplay::Toy),
    StudioMood(usize),
    StudioDot(usize, usize, bool),
    StudioKeep,
    StudioTape(studio::TapeDo),
    /// The wavetable, picked or edited.
    StudioWave(waves::WaveDo),
    /// What moves another of the page's dials, or one on another page (and of which wave).
    StudioMoves(usize),
    StudioGo(crate::studio::Page, usize, usize),
    StudioShape(shaping::ShapeDo),
    StudioFilter(studio::FilterDo),
    StudioEffect(chain::EffectDo),
    /// The same, of a wave that isn't the one being worked on.
    StudioWaveOf(usize, waves::WaveDo),
    /// A recording chopped into pieces or put back together, and a piece to hear.
    StudioChop(bool),
    StudioPiece(usize),
    /// The sample button pressed, or let go of.
    StudioSample(bool),
    /// Name the track's sound to keep it (None: don't), what's typed, and keep it.
    KeepSound(Option<u64>),
    KeepName(String),
    KeepSoundAs,
    /// An effect's settings, or a track's whole chain: chosen by name, or kept under one.
    UseFx(FxOf, String),
    KeepFx(Option<FxOf>),
    KeepFxName(String),
    KeepFxAs,
    ForgetFx,
    /// An effect into a part of a split, and which part's effects are shown.
    AddTo(u64, u8, String),
    ShowPart(u64, u8),
    /// A looper's buttons, and what it's playing made a clip.
    Loop(u64, crate::effects::Ask),
    LoopKeep(u64),
    /// Delete a kept sound.
    ForgetSound(String),
    /// The track's sound changed by chance.
    Surprise(u64),
    /// An instrument from an audio clip, or from a file (and once it's read).
    KeysFromClip(u64),
    /// Listen for notes in a recording, and what was heard.
    HearNotes(u64, crate::hear::What),
    NotesHeard(u64, crate::hear::What, Vec<crate::hear::Heard>),
    KeysFromFile(PathBuf),
    KeysPick,
    /// Recordings for the instrument in the Studio, or for a new one.
    ZonesFromFiles(Vec<PathBuf>, bool),
    ZonesFromRead(Vec<(String, Result<Arc<Audio>, String>)>, bool),
    ZonesPick,
    Zone(studio::ZoneDo),
    /// A key of the Studio's picture.
    StudioKey(u8),
    KeysFromRead(String, Result<Arc<Audio>, String>),
    /// The note an instrument's recording sounds, and whether it goes round while held.
    SampleNote(u64, u8),
    SampleHold(u64),
    /// A drone's recordings: one more, or another in place of one it has.
    Drone(u64, drone::DroneDo),
    /// The room Convolution plays through.
    Room(u64, room::RoomDo),
    /// SoundFonts and .sfz files.
    Font(fonts::FontDo),
    /// Finding sounds like one there is.
    Alike(alike::AlikeDo),
    /// A shortcut pressed: what it does waits on whether a box is being typed in.
    KeyAsked(String),
    /// A shortcut, by its keys.
    Key(String),
    /// Browse, ready to type in.
    FindSound,
    /// The whole song across the window.
    ZoomAll,
    /// Every note, in the editor, or every clip.
    SelectAll,
    PaletteQuery(String),
    PaletteRun(usize),
    ClosePalette,
    /// Where what's picked in Find is, rather than doing it.
    PaletteWhere,
    /// Somewhere in the window or the song, to be shown it.
    GoTo(places::Place),
    /// To where someone was before that.
    GoBack,
    /// Where what was looked for is; and time to look again.
    Spotted(Option<say::Spotted>),
    SpotLook,
    // Plugins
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
    /// Look at what a script's loops play on a track, and change it.
    OpenLoops(u64),
    /// Have them play a track again that's been changed by hand.
    GiveBack(u64),
    /// To a line of the script, or of the open clip's (true): the one something's wrong with.
    CodeLine(bool, usize),
    /// The list of what could be written next.
    Suggest(super::writing::Pick),
    /// The code hasn't been written in since it had been changed this many times: see if it's right.
    LookOver(bool, u64),
    LookedOver(bool, Option<Box<super::live::Looked>>),
    /// A number in the code's being turned.
    TurnNumber(super::live::Turn),
    ReplInput(String),
    ReplRun,
}

/// How moving a control while the set plays writes automation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoMode {
    /// Nothing is written; lanes play.
    Read,
    /// Written while a control is held.
    Touch,
    /// Written from a touch until the set stops.
    Latch,
    /// The selected track's lanes all take its controls' values.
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
