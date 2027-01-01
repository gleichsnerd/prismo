// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The window. Two views share it, the arrangement and the mixer, over a bottom panel with the
//! selected track's devices, the open clip's editor, the song's time settings and the setup.
//! Every edit goes through [`App::edit`], which keeps the undo history and sends the new set to
//! the player.

pub mod alike;
pub mod arrange;
mod arranging;
mod asked;
mod bluetooth;
mod bringing;
mod bubble;
pub mod chain;
pub mod clips;
pub mod decks;
pub mod drone;
pub mod early;
mod engine;
mod files;
pub mod fonts;
mod footer;
pub mod grid;
pub mod guide;
pub mod help;
mod instruments;
mod keyboards;
pub mod keys;
mod layers;
mod letting;
mod limits;
pub mod live;
mod looping;
pub mod marks;
pub mod menus;
mod message;
pub mod mixer;
mod naming;
pub mod neon;
pub mod net;
mod notes;
pub mod palette;
pub mod panel;
pub mod piano;
pub mod pictures;
pub mod places;
mod playing;
mod recording;
pub mod roll;
pub mod room;
mod round;
mod said;
pub mod say;
pub mod score;
pub mod screen;
pub mod shaping;
mod shelves;
pub mod splash;
pub mod stage;
pub mod studio;
pub mod style;
mod templates;
pub mod timeline;
pub mod tips;
mod top_bar;
mod unfinished;
mod update;
pub mod warp;
pub mod waves;
pub mod why;
pub mod widgets;
mod windows;
pub mod writing;

use arranging::*;
pub use bluetooth::Air;
pub use engine::*;
pub use files::*;
pub use instruments::*;
pub use message::*;
use naming::*;
use notes::*;
use playing::*;
use recording::*;
use said::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
pub use templates::*;
use unfinished::*;
pub use windows::*;

use iced::widget::{container, opaque, stack};
use iced::{Element, Fill, Subscription, Task, Theme, keyboard};

use wish::{Said, Trouble};

use crate::audio::{self, Command, Handle, Output, RecNote};
use crate::devices::Loudness;
use crate::edit;
use crate::instrument::{PRISM_PATCHES, Running, SAMPLER_INSTRUMENTS};
use crate::model::{
    AudioPart, Clip, History, Home, Instrument, Kind, Marker, MeterChange, Modulator, Note, Past, Point, Route, Send,
    Set, Sound, Source, Target, TempoChange, Versions,
};
use crate::patterns::Harmony;
use crate::plan::{self, Plan};
use crate::pool::{self, Audio, Pool, Variant};
use crate::preview::Hear;
use crate::time;

/// What a song's tuned to unless it's tuned to something else, and how to bring one in.
pub const USUAL: &str = "As a piano is";
pub const SCALA: &str = "From a Scala file\u{2026}";

/// How many times a second what's being recorded is measured, for its picture.
const WAVES: usize = 50;

/// What a pad's axis moves: a track's control.
type Axis = (u64, Target);

pub struct App {
    pub set: Set,
    history: History,
    pub path: Option<PathBuf>,
    /// Its saves, each to go back to.
    versions: Versions,
    /// How many pages of its history are shown, and whether it's being asked what to let go of.
    earlier: usize,
    compressing: bool,
    /// How big the history was when it was last said to be.
    said_big: usize,
    dirty: bool,
    output: Option<Output>,
    /// What keeps time when that's nothing.
    silence: Option<audio::Silence>,
    player: Option<Handle>,
    pub rate: f64,
    pub pool: Pool,
    making: HashSet<Variant>,
    /// What each track's running engine was made from, and the devices the player has.
    sent: HashMap<u64, Instrument>,
    sent_devices: HashSet<u64>,
    /// Whether it's B that each plugin effect has been given, of two settings being compared.
    sent_b: HashMap<u64, bool>,
    /// The effect last gone back and forth between A and B on, and how many edits there had been.
    compared: Option<(u64, u64)>,
    /// Where each box outside is plugged in and how long it takes, as the player has it.
    boxes: std::collections::HashMap<u64, [u32; 2]>,
    /// The room each Convolution plays through, as the player has it.
    rooms: HashMap<u64, Option<String>>,
    pub plan: Plan,
    pub playhead: f64,
    pub playing: bool,
    pub recording: bool,
    rec_notes: Vec<RecNote>,
    /// Clips that have been opened: how each was, and those that were the same as it then.
    twins: std::collections::HashMap<u64, (Vec<crate::model::Clip>, Vec<u64>)>,
    /// The part marked in a recording's wave, and the clip it's in.
    pub part: Option<(u64, (f64, f64))>,
    /// The take being recorded, written to its file as it comes (long takes never sit in
    /// memory): the file, its writer, the frames so far
    /// a file for each audio track being recorded.
    rec_files: Vec<TakeFile>,
    rec_frames: usize,
    /// How often it's been round the loop.
    rec_rounds: usize,
    /// What it's put in clips that go round, as it was played.
    layers: layers::Layers,
    rec_from: Option<f64>,
    /// Whether there was a count before that.
    rec_led: bool,
    rec_audio_from: f64,
    pub meters: Vec<(f32, f32)>,
    pub lufs: (f32, f32, f32),
    /// The song's been too loud: how, since Master was last turned.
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
    /// The sounds in it, by where their files are: in another song, their numbers are other sounds'.
    copied_sounds: Vec<Sound>,
    /// Where in the song what's copied began: so its copy's as much in step.
    copied_from: Began,
    /// A clip made longer than what's in it: which, how long it was, and how long it is.
    stretched: Option<(u64, f64, f64)>,
    /// Notes copied, from the first one's start, and where that was.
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
    /// The modulator shown in the Devices tab.
    pub mod_sel: Option<u64>,
    pub filter: String,
    /// How moving a control while playing writes automation.
    pub auto_mode: AutoMode,
    /// Latch: controls let go of but still writing, with their value.
    latched: Vec<(u64, Target, f32)>,
    /// A snapshot waiting for a bar line: which, and the beat.
    snap_at: Option<(usize, f64, f64)>,
    pub grid: f64,
    /// The key picked for the notes editor (none: the song's own, unless it's to be any notes).
    pub scale: Option<(u8, usize)>,
    pub any_notes: bool,
    pub step: Option<f64>,
    pub palette: Option<(String, usize)>,
    /// What the finder's to list instead of commands: a list's name, and what's in it.
    pub offer: Option<(String, Vec<(String, Message)>)>,
    /// Where Find has taken someone, and what it's lit up.
    pub ways: places::Ways,
    /// Going round the window with keys, and what a screen reader's told.
    pub round: round::Round,
    pub wires: keyboards::Wires,
    pub decks: decks::Decks,
    pub more_setup: bool,
    pub early: early::Flags,
    pub more_tracks: bool,
    /// Where sounds were that aren't there now, and whether that's being said.
    pub lost: Vec<String>,
    /// The user's folders and stars, and the sounds that have been looked for.
    pub shelf: crate::shelf::Shelf,
    scanned: bool,
    /// The SoundFonts and .sfz files there are, and the one whose sounds are listed.
    pub fonts: Vec<fonts::FontFile>,
    pub font: Option<PathBuf>,
    /// Sounds of theirs being read for tracks to play, and those that couldn't be.
    fonts_coming: Vec<fonts::Coming>,
    fonts_lost: Vec<(String, String)>,
    /// Those to list, of all there are, and how many more there'd be.
    pub picked: Vec<usize>,
    pub picked_of: usize,
    /// A sound that others like it are being looked for; what those there are are like; and how listening to
    /// them is going, and whether it's to be begun again.
    alike: Option<alike::Looking>,
    pub ears: Arc<crate::alike::Ears>,
    pub listening: Option<Arc<crate::library::Going>>,
    listen_again: bool,
    pub sample_folder: Option<PathBuf>,
    pub sample_kind: Option<u8>,
    pub star_tag: Option<String>,
    lost_shown: bool,
    /// Prismo's own sounds being made; and how many there are still to make.
    pub library: Option<Arc<crate::library::Going>>,
    pub library_wants: usize,
    /// The film, and where it's shown.
    pub screen: screen::Screen,
    /// A recording being taken apart: how much of it is done, in thousandths (past them: stop).
    pub apart: Option<Arc<std::sync::atomic::AtomicU32>>,
    /// What didn't come over from another DAW's project, to be read.
    came: Option<String>,
    /// Another song, to choose tracks from.
    pub bringing: Option<Box<crate::bring::Other>>,
    pub all_fx: bool,
    /// Who the song keeps time with, and what's been agreed with them.
    pub with: With,
    lead: Option<crate::together::Lead>,
    told: Arc<crate::together::Told>,
    agreed: f64,
    lead_starts: u64,
    /// Being closed: it's asking first, or (true) it's saving first.
    pub closing: Option<bool>,
    /// A backup of this project that's later than its own file.
    pub newer: Option<PathBuf>,
    /// Sound over the network.
    pub net: net::Net,
    lead_going: bool,
    pub air: Air,
    pub launcher: clips::State,
    /// Learning: the next control moved, then the next CC, make a mapping.
    pub learn_armed: bool,
    learn: Option<(u64, Target)>,
    /// MIDI input read as MPE.
    pub mpe: bool,
    /// The open clip's Wish (shown, its text, which time round).
    pub clip_wish: bool,
    /// How many ideas have been asked for: each is another.
    ideas: u64,
    pub clip_code: marks::Code,
    clip_round: u32,
    /// The help, and its page.
    pub help: Option<usize>,
    pub menu: Option<menus::Menu>,
    pub steps: Option<guide::Steps>,
    /// The window's size, and how far the lanes are scrolled down.
    pub size: (f32, f32),
    /// The window itself, and how big everything in it was asked to be.
    window: (f32, f32),
    pub big: f32,
    lanes_y: f32,
    /// The track whose name is being typed.
    pub renaming: Option<u64>,
    /// A clip that goes round and round while it's worked on.
    looping: Option<looping::Looping>,
    /// The track whose name was last pressed in the mixer, and when; and whether that was twice, quickly.
    strip_held: Option<(u64, std::time::Instant)>,
    name_twice: bool,
    /// A note letting a sound just picked be heard: its track, its key, and when it ends.
    pub studio: studio::Studio,
    /// A sound being named to keep: its track, and the name so far.
    pub keeping: Option<(u64, String)>,
    /// Which part of each split shows its effects (the first, if it isn't said).
    pub shown_part: std::collections::HashMap<u64, u8>,
    /// Effect settings being given a name.
    pub keeping_fx: Option<(FxOf, String)>,
    /// The chain last chosen, its track and its effects: another takes its place.
    chain_put: Option<(u64, Vec<u64>)>,
    chain_name: String,
    /// A kept sound that was asked to be deleted once.
    forgetting: Option<String>,
    taste: Vec<(u64, u8, std::time::Instant)>,
    /// A chord others are being tried for: its keys as they were, and as the last one tried left them.
    swapped: Option<(Vec<u8>, Vec<u8>)>,
    /// Record was pressed, and starts once the input's open.
    pub record_soon: bool,
    /// The computer's keyboard plays notes; how many octaves up; and what's held.
    piano: bool,
    octave: i32,
    held: Vec<piano::Held>,
    /// When the tempo was tapped.
    taps: Vec<std::time::Instant>,
    /// When - or + by the speed was last pressed, and the speed it left: a run of them is one step to undo.
    nudged: Option<(std::time::Instant, f64)>,
    /// Browse's sounds of one kind ("All" for every).
    pub browse_group: String,
    /// What's coming in is the song's own sound (frozen), at the song's tempo already.
    own_sound: bool,
    /// What was last heard in Browse.
    pub heard: Option<Heard>,
    /// Plugins have been looked for.
    pub looked: bool,
    /// The last thing touched was a note, so Delete means notes and not the clip they're in.
    on_notes: bool,
    pub export_more: bool,
    /// The output, rate, buffer and cores asked for.
    pub audio_setup: audio::AudioSetup,
    pub outputs: Vec<String>,
    /// How many outputs the song's sound card has.
    pub out_channels: u16,
    /// The inputs there are, and how many channels each has.
    pub inputs: Vec<(String, u16)>,
    /// The browser: what's searched for, which shelf, the sound files found.
    pub browse_query: String,
    pub browse_shelf: String,
    /// Beats and tunes in the order they're listed: what the song hasn't got first, as it was when
    /// the list was opened (so it doesn't move about as they're added).
    tunes_first: [crate::patterns::Part; 4],
    pub samples: Vec<crate::shelf::Found>,
    /// The Stage's X/Y pad: what X and Y move.
    pub xy: (Option<Axis>, Option<Axis>),
    /// A Kit clip opens as the drum grid (else the piano roll).
    pub drum_grid: bool,
    /// And what a click there makes.
    pub hit: grid::Hit,
    pub all_drums: bool,
    /// Drums that have been touched since the clip was opened: they stay where they are.
    drums_hit: (Option<u64>, Vec<u8>),
    under: roll::Under,
    /// What the message being handled does, for the history.
    doing: String,
    gesture_name: String,
    /// The start screen, shown over the set.
    pub home: bool,
    /// The opening, over that, till it's played.
    pub splash: Option<splash::Splash>,
    /// The export dialog's settings, while it's open.
    pub export: Option<crate::export::Options>,
    tap: Vec<f32>,
    pub spectrum: Vec<f32>,
    pub tuner: Option<(f32, String, f32)>,
    tap_loudness: Loudness,
    pub tap_lufs: f32,
    watching: u64,
    /// The track the player last heard is the chosen one.
    focus: u64,
    last_save: Instant,
    /// What's been backed up since, and whether the backup of a song that isn't saved
    /// is this one's (it's one that was lost, till then).
    backed: Option<Set>,
    kept: bool,
    pub warp_text: String,
    /// What's being written in a box, and which: it isn't so until it's done.
    draft: Option<(String, String)>,
    /// A file that was just made, for as long as the status says so.
    made: Option<(String, PathBuf)>,
    /// This take has a click of its own; and none's wanted, it's been turned off.
    pub clicking: bool,
    no_click: bool,
    /// What's just been played in, and when.
    played: Option<(Vec<u64>, std::time::Instant)>,
    /// The notes of it that went in clips there were already, each with the clip.
    fresh: Vec<(u64, Note)>,
    /// When it was asked to play, till it does.
    asked: Option<std::time::Instant>,
    /// Whether they were laid down as a clip went round.
    fresh_laid: bool,
    /// Whether the panel's to come back when the Stage is left.
    off_stage: Option<bool>,
    /// The track that was clicked last, if nothing's been changed since (by how many edits there'd been): it's
    /// what Delete is for.
    in_hand: Option<(u64, u64)>,
    /// A sound that's just been picked: its track, what it's called in the menu, and how many edits
    /// there had been.
    picked_sound: Option<(u64, String, u64)>,
    /// The last clip begun with something ready-made, and what key and chords that was fitted to.
    ready: Option<(u64, Option<crate::patterns::Harmony>)>,
    /// When what the status says was said.
    said: std::time::Instant,
    /// The track whose R was lit by pressing Record, not by hand.
    lit: Option<u64>,
    /// The track that's held by its header, and whether it's been moved.
    pub carry: Option<(u64, bool)>,
    /// What's being dragged from Browse, and where the last such thing was let go.
    pub holding: Option<Hear>,
    /// What was last clicked in Browse, and when.
    put: Option<(Hear, std::time::Instant)>,
    /// How many changes have been made to the song, and how deep in one message another's being done.
    edits: u64,
    within: u32,
    drop: Option<(Option<u64>, f64)>,
    /// The track whose name was last pressed, and when.
    named: Option<(u64, Instant)>,
    /// What's to be done once it's settled whether this song's saved, and that it has been.
    leaving: Option<Box<Message>>,
    let_go: bool,
    /// When a keyboard or a controller was last played.
    touched: Option<std::time::Instant>,
    /// Sounds being dropped on the window.
    dropped: Vec<PathBuf>,
    /// Where the hits are in the sound the open clip plays, and which that is.
    pub hits: (u64, Vec<f64>),
    /// Something's changed that might need stretching.
    stale: bool,
    /// Plugins' UI ends, by the track (instruments) or device they belong to.
    pub plugins: HashMap<u64, crate::clap_host::Instance>,
    pub found: Vec<crate::clap_host::Info>,
    windows: HashMap<iced::window::Id, u64>,
    /// Windows whose plugin has gone, to be closed.
    left_open: Vec<iced::window::Id>,
    pub main: Option<iced::window::Id>,
    script: Option<crate::script::Script>,
    pub editor: marks::Code,
    pub repl: String,
    pub script_log: Vec<Said>,
    /// What's wrong with the script, since it was last run; and with the open clip's.
    pub script_trouble: Option<Trouble>,
    pub clip_trouble: Option<Trouble>,
    pub loops: Vec<String>,
    /// What its effects and clips became here.
    wish_made: crate::script::Made,
    /// It was an agent that last had the song's script run, so what that asks for is held to an agent's limits.
    wish_by_agent: bool,
    /// Whoever's asked for things without a window's help.
    agent: asked::Agent,
    letting: letting::Letting,
    /// What could be written next, while there's code being written.
    pub suggest: Option<writing::Suggest>,
    /// What's wrong in the code, what's playing from it, and the number that's being turned.
    live: live::Live,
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

/// Said while Record waits for the input.
/// What's said during a count, after how many.
const THEN_PLAY: &str = "clicks, then play";
const THEN_SING: &str = "clicks, then it records";

/// While it records, and what comes in is silence.
const NO_SOUND_IN: &str = "Can't hear anything yet";

const OPENING: &str = "Getting the microphone. Allow it if you're asked, and recording starts";

/// What a song's played through.
#[derive(Clone, Copy, PartialEq)]
enum Through {
    /// Nothing, and it isn't played.
    Nothing,
    Card,
    /// Nobody hears it, but it plays.
    Air,
    CardOrAir,
}

const OUTSIDE: &str = "Outside · ";
const GIVEN: &str = "With recordings · ";
const RECORDED: &str = "Recording · ";
const SEVERAL: &str = "Recordings · ";
const DRAWN: &str = "Drawn · ";

/// Where a set's sounds and recordings live: beside the set, or in the data folder.
const NO_TEMPO: &str = "Can't make that out: a tempo is a number from 20 to 400, such as 120";

/// A message's step in the history, as a person reads it ("Add device", "Volume").
pub const NAMELESS: &str = "Change the song";

/// Held as a backup's written; and counted up when there's to be none, so that one on its way doesn't
/// come after all.
static BACKING_UP: std::sync::Mutex<u64> = std::sync::Mutex::new(0);

/// Scripts to start from.
pub const SCRIPTS: &[(&str, &str)] = &[
    ("Loops to start with", EXAMPLE),
    ("Night drive (a whole song)", include_str!("../../../wish/examples/night-drive.wish")),
    (
        "A controller",
        "-- knobs 1 to 4 on a controller: the selected tracks' volumes\nlocal names = {\"Pad\", \"Bass\", \"Drums\", \"Keys\"}\nfor i, n in ipairs(names) do\n  midi.cc(20 + i, function(v) host.track(n).volume = -40 + v * 46 end)\nend\n",
    ),
];

impl App {
    /// The window, with audio if there's an output (the tests make one without).
    pub fn new(set: Set, path: Option<PathBuf>, with_audio: bool) -> App {
        App::with(set, path, if with_audio { Through::Card } else { Through::Nothing })
    }

    /// For when there's no window. Without a sound card, or if it's to be silent, it keeps time all the same.
    pub fn headless(set: Set, path: Option<PathBuf>, silent: bool) -> App {
        let mut app = App::with(set, path, if silent { Through::Air } else { Through::CardOrAir });
        let sounds = app.load_sounds();
        app.finish(sounds);
        app
    }

    fn with(set: Set, path: Option<PathBuf>, through: Through) -> App {
        let audio_setup: audio::AudioSetup = std::fs::read_to_string(data_dir().join("audio.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let card = matches!(through, Through::Card | Through::CardOrAir).then(|| audio::open_with(&audio_setup));
        let (output, player) = match card {
            Some(Ok((o, h))) => (Some(o), Some(h)),
            Some(Err(e)) => {
                eprintln!("prismo: no audio: {e}");
                (None, None)
            }
            None => (None, None),
        };
        let (silence, player) = match player {
            None if matches!(through, Through::Air | Through::CardOrAir) => {
                let (s, h) = audio::silence(48000.0);
                (Some(s), Some(h))
            }
            p => (None, p),
        };
        let rate = player.as_ref().map(|h| h.rate).unwrap_or(48000.0);
        let mut app = App {
            tempo: format!("{:.1}", set.tempo),
            set,
            history: History::default(),
            versions: Versions::default(),
            earlier: 1,
            compressing: false,
            said_big: 0,
            path,
            dirty: false,
            output,
            silence,
            player,
            rate,
            pool: Pool { rate, ..Pool::default() },
            making: HashSet::new(),
            sent: HashMap::new(),
            sent_devices: HashSet::new(),
            sent_b: HashMap::new(),
            compared: None,
            boxes: Default::default(),
            rooms: HashMap::new(),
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
            rec_led: false,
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
            copied_sounds: Vec::new(),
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
            status: String::new(),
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
            ways: places::Ways::default(),
            round: Default::default(),
            wires: keyboards::Wires::load(),
            decks: decks::Decks::load(),
            more_setup: false,
            early: early::Flags::load(through != Through::Nothing),
            more_tracks: false,
            lost: vec![],
            shelf: crate::shelf::Shelf::read(&std::fs::read_to_string(data_dir().join("shelf")).unwrap_or_default()),
            scanned: false,
            fonts: vec![],
            font: None,
            fonts_coming: vec![],
            fonts_lost: vec![],
            picked: vec![],
            picked_of: 0,
            alike: None,
            ears: Arc::new(crate::alike::Ears::new(data_dir().join("prints"))),
            listening: None,
            listen_again: false,
            sample_folder: None,
            sample_kind: None,
            star_tag: None,
            lost_shown: false,
            library: None,
            screen: Default::default(),
            apart: None,
            library_wants: crate::library::wanting(&library_dir()),
            came: None,
            bringing: None,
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
            clip_code: marks::Code::new(),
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
            splash: None,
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
            left_open: vec![],
            main: None,
            script: None,
            editor: marks::Code::new(),
            repl: String::new(),
            script_log: Vec::new(),
            script_trouble: None,
            suggest: None,
            live: live::Live::default(),
            clip_trouble: None,
            loops: Vec::new(),
            wish_made: Default::default(),
            wish_by_agent: false,
            agent: Default::default(),
            letting: Default::default(),
        };
        app.start_script();
        app.editor = marks::Code::with_text(if app.set.script.is_empty() { EXAMPLE } else { &app.set.script });
        app.track = app.set.tracks.first().map(|t| t.id);
        app.sync();
        app.look_back();
        app
    }

    /// Start-up work: read the set's sounds, find MIDI inputs.
    pub fn boot(&mut self) -> Task<Message> {
        let mut tasks = vec![self.load_sounds()];
        if let Some(id) = self.main {
            self.let_agents_as_before();
            tasks.push(iced::window::scale_factor(id).map(Message::Scale));
            tasks.push(iced::window::run(id, |w| crate::reader::attach(raw_handle(w))).map(|_| Message::ReaderReady));
        }
        if self.player.is_some() {
            self.outputs = audio::outputs();
            self.out_channels = audio::channels(self.audio_setup.device.as_deref());
            self.inputs = audio::inputs();
        }
        // PRISMO_PLUGIN=path#id: start with that plugin on a track, its window open (for trying
        // a plugin out, and for checking hosting by hand).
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

    /// Change the set as one undoable edit.
    fn edit(&mut self, f: impl FnOnce(&mut Set)) {
        // What came before it goes before it.
        self.step_done();
        let before = self.set.clone();
        let live = self.live_clip();
        f(&mut self.set);
        self.mind_what_changed(live);
        // A loop round the whole song goes on being round the whole of it as it grows: what's
        // just been added would never be heard otherwise.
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

    /// Get ready for something, which will be a step for Undo itself: this isn't one.
    fn quietly(&mut self, f: impl FnOnce(&mut Set)) {
        self.step_done();
        f(&mut self.set);
        self.sync();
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
        let live = self.live_clip();
        f(&mut self.set);
        self.mind_what_changed(live);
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
        self.compared = None;
        self.look_again();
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
        // (A song with no script has the one to try, unless that's been rubbed out.)
        let there = self.editor.text();
        let code = if self.set.script.is_empty() && !there.trim().is_empty() { EXAMPLE } else { &self.set.script };
        if there.trim_end() != code.trim_end() {
            self.editor = marks::Code::with_text(code);
            self.code_replaced(false);
        }
        self.sync();
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        // Many times a second, and nothing to do with the song.
        if let Message::SplashNext(now) = message {
            self.splash = self.splash.take().and_then(|mut s| s.go_on(now).then_some(s));
            return Task::none();
        }
        // A song that's asked for doesn't wait for it.
        if matches!(message, Message::OpenPath(_) | Message::FileDropped(_)) {
            self.splash = None;
        }
        let name = self
            .steps
            .is_some()
            .then(|| format!("{message:?}").chars().take_while(|c| c.is_alphanumeric()).collect::<String>());
        // First, so that the same thing said again is new.
        if self.is_old_news(self.said.elapsed()) {
            self.status.clear();
        }
        // What's still going on, or was made and can be shown, is so whatever else is done.
        let stays = self.recording || self.status.ends_with('…') || self.just_made();
        let before = if self.within == 0 && !stays { std::mem::take(&mut self.status) } else { self.status.clone() };
        let (edits, chosen) = (self.edits, self.track);
        // A note's just been picked: there's what to do with that one to say.
        let picks = matches!(&message, Message::SelectNotes(n) if !n.is_empty() && *n != self.notes);
        self.within += 1;
        let mut task = self.act(message);
        self.within -= 1;
        let spoke = self.within == 0 && !stays && !self.status.is_empty();
        if self.within == 0 {
            self.follow_loop();
            self.keep_looping();
        }
        // What was said before stands till something else is, or till the song's been changed since.
        if self.within == 0 && self.status.is_empty() && self.edits == edits && !picks {
            self.status.clone_from(&before);
        }
        // What's folded away isn't what's chosen, where it can't be seen (the mixer has them all).
        if matches!(self.view, View::Arrange | View::Clips)
            && let Some(t) = self.track.filter(|t| self.set.hidden(*t))
        {
            self.track = self.set.up_from(t).find(|t| !self.set.hidden(t.id)).map(|t| t.id);
        }
        // A track that's just been made is at the bottom, which may be far out of sight.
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

    fn act(&mut self, message: Message) -> Task<Message> {
        if self.mind_the_take(&message) {
            return Task::none();
        }
        if self.recording {
            match message {
                // A take that went wrong: it's the take that's to go, not what was done before it.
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
                // The song's about to go, or the track: what's been played so far is kept first.
                Message::New
                | Message::Opened(Some(_))
                | Message::Template(_)
                | Message::ImportedProject(Some(Ok(_)))
                | Message::ExportOpen
                | Message::Bounce
                | Message::ExportStems
                | Message::RemoveTrack(_) => drop(self.act(Message::Stop)),
                Message::Redo => return Task::none(),
                // What's recorded is one stretch from where it began: jumping about in the middle of it
                // would put the rest in the wrong place.
                Message::Seek(_) | Message::ToStart | Message::Launch(_) => return self.not_yet("go where you like"),
                // Nor can what it's played to change under it, or whether it's kept.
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
        // Another song in this one's place: it's asked about first, as when Prismo's closed.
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
        if let Some(task) = self.grid_instead(&message) {
            return task;
        }
        // What's about the song's own loop, or all of the song, isn't about a clip that's going round.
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
        // Asked for just now, that is, and not in the course of something else.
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
        // A note held on one track isn't left sounding when another's chosen.
        let was = self.track;
        let task = self.act_first(message);
        if picks && self.set.tracks.iter().any(|t| t.together) {
            // Those edited as one are picked as one, and let go of as one.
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
        // A slider's still being dragged: once it's let go.
        if self.stale && self.gesture.is_none() {
            self.stale = false;
            return Task::batch([task, self.make_variants()]);
        }
        task
    }

    fn act_first(&mut self, message: Message) -> Task<Message> {
        // Going elsewhere ends the typing of a name.
        if self.renaming.is_some() && matches!(message, Message::SelectTrack(_) | Message::OpenClip(_)) {
            self.renaming = None;
            let _ = self.act(Message::Released);
        }
        if !matches!(
            message,
            Message::Tick
                | Message::Released
                | Message::Noop
                | Message::BackUp
                | Message::ButtonUp
                | Message::ButtonDown
        ) {
            self.doing = step_name(&message);
        }
        // A slider or knob let go of ends its gesture whatever comes next.
        self.carry_out(message)
    }
}

pub const EXAMPLE: &str = r#"-- Press Run, then Play. These loops play along with your song,
-- and running again changes them on their next turn.

seq.loop("hats", {every = 1}, function(t)
  t:steps("Drums", "e1 e1 e1 [e1 e1]", {vel = 0.5})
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

#[cfg(test)]
mod tests;
