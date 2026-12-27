// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What can happen in the window: every button, key and drag is one of these messages.

use super::*;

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
