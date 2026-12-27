// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The command palette (Cmd/Ctrl+K): every command by name, with its keys, filtered as you
//! type. Adding a device or a track, opening a view, any edit.

use super::{App, Message, Tab, View};
use crate::model::{Instrument, Kind};

/// How many are listed at once.
pub const SHOWN: usize = 14;

/// The commands matching a query: name, keys, and what it does.
/// What else people call things, by how the command's name starts.
const ALSO: &[(&str, &str)] = &[
    (
        "export the song",
        "mp3 wav bounce render share send mixdown finish download youtube spotify soundcloud email phone save",
    ),
    (
        "export audio",
        "mp3 wav bounce render share send mixdown finish download youtube spotify soundcloud email phone save",
    ),
    ("faster", "speed bpm quicker double up song"),
    ("slower", "speed bpm slow down half song"),
    ("tap the tempo", "speed bpm"),
    ("tempo,", "speed bpm"),
    ("metronome", "click beat count"),
    ("add an audio track", "microphone mic sing singing voice vocals guitar record myself"),
    ("record", "microphone mic sing capture again retake redo retry"),
    ("take a recording apart", "vocals acapella karaoke stems separate remove"),
    ("delete", "remove erase clear trash rid"),
    ("louder", "volume level raise boost"),
    ("quieter", "volume level lower softer"),
    ("mute", "silence quiet off"),
    ("unmute", "on"),
    ("hear every", "unmute unsolo silent sound no all solo mute"),
    ("hear only", "alone isolate"),
    ("duplicate", "copy clone again"),
    ("repeat clips", "again"),
    ("loop on", "repeat again cycle"),
    ("have another kit's", "different new swap replace choose pick drum sound"),
    ("undo", "mistake back wrong oops"),
    ("history", "mistake back restore earlier crash recover recovery backup autosave lost everything"),
    (
        "change a recording",
        "fade in out crossfade fades reverse backwards trim crop stretch speed pitch slice chop edit play",
    ),
    ("draw changes", "automate automation gradually fade in out ramp curve swell"),
    ("swing,", "shuffle groove metronome countdown"),
    ("add utility", "stereo mono left right wide narrow balance"),
    ("add auto pan", "left right"),
    ("add dimension", "widen wide stereo"),
    ("add gate", "noise hiss hum background clean"),
    (
        "make it a song",
        "arrange arrangement structure layout longer extend loop finish verse chorus intro outro build drop",
    ),
    ("balance the tracks", "mix level levels volume loud quiet automatic mixdown"),
    ("name a part", "verse chorus bridge intro section marker label scene"),
    ("add a group", "folder bus together"),
    ("tie a knob", "midi learn map mapping cc assign controller"),
    ("look for plugins", "vst vst3 clap au audio unit install kontakt serum"),
    ("notes into the scale", "key wrong notes"),
    ("humanize", "velocity natural robotic stiff"),
    ("clip editor", "piano roll notes velocity edit"),
    ("studio", "own create design synthesis synthesizer sound"),
    ("close prismo", "quit exit leave"),
    ("find a sound", "change instrument different another swap preset"),
    ("add a time signature", "3/4 6/8 5/4 waltz meter beats bar"),
    ("tempo,", "3/4 6/8 waltz bpm"),
    ("add chord", "chords harmony"),
    ("move the track", "order reorder arrange"),
    ("rename", "name call title"),
    ("add motion:", "lfo wobble modulation modulate"),
    ("add motion on each note", "envelope modulation modulate adsr"),
    ("colour the track", "color"),
    ("help", "tutorial manual learn guide lost"),
    ("first steps", "tutorial learn beginner new"),
    ("keyboard shortcuts", "keys hotkeys"),
    ("bigger words", "text font size large zoom read see small tiny glasses ui scale"),
    ("normal size", "text font smaller zoom ui scale"),
    ("dark colours", "mode theme night black colors"),
    ("light colours", "mode theme day white colors"),
    (
        "setup:",
        "settings preferences options speakers headphones sound no output microphone soundcard device connect keyboard midi usb plug",
    ),
    ("buffer", "settings preferences crackle latency lag slow glitch"),
    ("find a bluetooth", "midi wireless connect"),
    ("play notes with the computer", "midi typing piano keys"),
    ("new project", "start over blank empty fresh song"),
    ("open a project", "load file song"),
    ("open a project from another", "import als bitwig cubase logic"),
    ("split clips", "cut slice chop divide scissors"),
    ("join clips", "merge glue combine"),
    ("see the whole song", "zoom out fit"),
    ("bring in a film", "video movie picture"),
    ("import audio", "sound file sample wav mp3 bring add"),
    ("add a piano", "sax harp organ guitar strings keys instrument"),
    ("add a drum track", "beat kit percussion"),
    ("add a synth", "instrument bass pad lead"),
    ("add in tune", "autotune pitch correct voice vocals sing"),
    ("add reverb", "echo hall room space church"),
    ("add delay", "echo repeat"),
    ("add parametric eq", "equalizer equaliser bass treble tone"),
    ("add compressor", "punch squash sidechain duck ducking pump"),
    ("add distortion", "overdrive fuzz guitar"),
    ("transpose", "pitch higher lower key"),
    ("change the song's key: lower", "whole transpose too high sing voice down semitone pitch"),
    ("change the song's key: higher", "whole transpose too low sing voice up semitone pitch"),
    ("tidy the timing", "fix snap straighten"),
    ("browse sounds", "instruments samples presets library loops"),
    ("mixer", "volume levels faders balance"),
    ("save", "keep store"),
];

fn big(app: &App) -> bool {
    app.big > 1.1
}

/// What people say when they want something, where the words by themselves would find something else
/// ("too quiet" isn't asking for quieter): what's said, and how the commands for it begin.
const ASKED: &[(&[&str], &[&str])] = &[
    (&["first bar"], &["take out the first bar"]),
    (&["delete a section", "remove a section", "remove bars"], &["take out"]),
    (&["too quiet", "too soft", "not loud enough"], &["louder", "balance"]),
    (&["too loud"], &["quieter", "balance"]),
    (
        &["robotic", "sounds like a robot", "too perfect", "mechanical", "stiff"],
        &["humanize", "swing,", "add velocity"],
    ),
    (&["groovier", "more groove", "groovy"], &["swing,", "humanize", "ready-made"]),
    (&["boring", "too simple", "add interest"], &["surprise me", "next sound", "ready-made beats", "add motion:"]),
    (&["too short"], &["make it a song", "repeat clips"]),
    (
        &["sound bigger", "sound huge", "fuller", "too thin"],
        &["add hall", "add dimension", "add multiband", "make the whole song"],
    ),
    (
        &["warmer", "sound warm", "darker", "less bright", "softer sound"],
        &["add filter", "add tape echo", "add parametric"],
    ),
    (&["punchier", "more punch", "punchy", "hit harder"], &["add compressor", "add multiband", "add distortion"]),
    (&["pumping", "pump"], &["add compressor", "add auto pan"]),
    (&["telephone", "phone call", "megaphone", "walkie"], &["add filter", "add distortion"]),
    (&["clicking noise", "popping", "buzzing"], &["buffer", "metronome", "add gate"]),
    (&["delay in sound", "sound is late", "sound is delayed", "sounds late"], &["buffer"]),
    (&["mp3", "wav file"], &["export the song", "import audio"]),
    (&["=sing", "sing on", "sing over", "rap over"], &["add an audio track", "record"]),
    (&["share", "send it", "ringtone", "upload", "youtube", "spotify", "soundcloud"], &["export the song"]),
    (&["sheet music", "print", "score", "notation"], &["export a midi"]),
    (&["lost my", "find my song", "disappeared"], &["open a project", "history", "show where"]),
    (&["old song", "last song", "my songs"], &["open a project", "start screen"]),
    (&["another song"], &["copy", "paste", "open a project"]),
    (&["drum fill"], &["ready-made beats", "split clips"]),
    (&["note louder", "note quieter", "louder note", "one note"], &["how hard each", "add velocity"]),
    (&["mute a note", "silence a note"], &["clip editor"]),
    (&["chop"], &["split clips", "change a recording"]),
    (
        &["volume slowly", "slowly louder", "gradually", "get louder", "gets louder"],
        &["draw changes to the track's volume"],
    ),
    (
        &["left ear", "right ear", "to the left", "to the right", "one side"],
        &["add utility", "draw changes to the track's pan", "add auto pan"],
    ),
    (&["soundfont", "sf2", "kontakt"], &["add a sampler", "look for plugins", "add a piano"]),
    (
        &["beat drop", "the drop", "build up", "buildup"],
        &["make it a song", "new track: effect · rising", "leave a bar empty"],
    ),
    (&["move everything", "move the song", "move all"], &["select everything", "make room at the start"]),
    (&["pitch up", "pitch down"], &["change a recording", "add pitch", "transpose"]),
    (&["too slow"], &["faster"]),
    (&["too fast"], &["slower"]),
    (
        &["no sound", "can't hear", "cant hear", "cannot hear", "not hear", "silent", "nothing plays"],
        &["play a test sound", "setup", "hear every", "louder"],
    ),
    (&["crackl", "glitch", "stutters", "pops and clicks"], &["buffer"]),
    (&["delay when", "lag"], &["buffer"]),
    (&["longer"], &["make it a song", "repeat clips"]),
    (&["shorter", "take out", "remove part"], &["split clips"]),
    (&["section", "verse again", "chorus again", "chorus twice", "repeat the"], &["name a part", "duplicate"]),
    (&["make a beat", "add a beat", "drum loop", "add beat"], &["ready-made", "add a drum track"]),
    (&["chord progression", "add chords", "add melody", "add a melody", "bass line"], &["ready-made"]),
    (&["fade out", "fade the end", "ending"], &["fade out the end", "change a recording"]),
    (&["fade in", "volume change", "volume over"], &["draw changes to the track's volume"]),
    (&["intro", "at the start", "at start", "at the beginning", "everything later", "make room"], &["make room"]),
    (
        &["loop this", "loop a clip", "loop the clip", "loop clip", "keep playing", "round and round"],
        &["loop this clip"],
    ),
    (&["stop loop", "keeps repeating", "keeps looping"], &["loop on or off"]),
    (&["song saved", "where's my", "find my file", "find the file"], &["show where", "open a project"]),
    (&["mute everything", "mute the rest", "mute others", "hear only", "on its own", "by itself"], &["hear only"]),
    (&["microphone", "mic "], &["add an audio track", "setup"]),
    (&["keyboard not", "midi not", "midi keyboard", "piano not"], &["setup", "find a bluetooth"]),
    (&["own sample", "own sound file", "my sample", "sound file"], &["import audio", "add a sampler"]),
    (&["background noise", "remove noise", "hiss"], &["add gate"]),
    (&["church", "cathedral"], &["add reverb", "add hall"]),
    (
        &["muddy", "boomy", "harsh", "tinny", "too much bass", "more bass", "more treble", "brighter"],
        &["add parametric eq"],
    ),
    (
        &["voice sound", "my voice", "clean up", "vocals sound", "clearer", "podcast", "pop filter"],
        &["clear voice", "add parametric eq", "add gate"],
    ),
    (&["silence", "gap", "drop out", "for a bar", "go quiet", "break"], &["leave a bar empty", "split clips"]),
    (&["breath"], &["add gate", "split clips"]),
    // (which of these there are goes by what's on the track)
    (
        &["too much echo", "too much reverb", "less echo", "less reverb", "dry"],
        &[
            "less tape echo",
            "less delay",
            "less reverb",
            "less hall",
            "less convolution",
            "take off tape echo",
            "take off delay",
            "take off reverb",
            "take off hall",
            "take off convolution",
            "sound and effects",
        ],
    ),
    (
        &[
            "remove echo",
            "remove the echo",
            "no echo",
            "take off echo",
            "take off the echo",
            "delete echo",
            "stop echo",
        ],
        &["take off tape echo", "take off delay", "take off reverb", "take off hall", "sound and effects"],
    ),
    (
        &["remove reverb", "remove the reverb", "no reverb", "delete reverb"],
        &["take off reverb", "take off hall", "take off convolution", "sound and effects"],
    ),
    // (the plain one, before the one that's like an old tape machine)
    (&["=echo", "=echoes", "add echo", "an echo", "some echo"], &["add delay", "add tape echo"]),
    (&["mistake", "cut out", "remove a bit"], &["change a recording", "split clips"]),
    (&["add bass", "add a bass"], &["new track: bass", "ready-made beats"]),
    (&["hi hat", "hihat", "hi-hat"], &["add a drum track", "ready-made beats"]),
    (&["drum roll", "triplet"], &["tidy the timing", "clip editor"]),
    (&["half time", "double time"], &["slower", "faster", "tap the tempo"]),
    (&["what key", "which key"], &["tempo, key", "change the song's key"]),
    (&["what chord", "which chord", "wrong chord", "other chord"], &["change a chord", "clip editor", "tempo, key"]),
    (&["change instrument", "change the instrument", "different sound", "swap"], &["find a sound", "browse sounds"]),
    (&["another track", "other track"], &["copy", "paste"]),
    (
        &["old record", "vinyl", "sound old", "lofi", "lo-fi", "cassette"],
        &["worn cassette", "add tape echo", "new track: keys · dusty"],
    ),
    (&["tune my", "tune a guitar", "guitar tuner"], &["add tuner"]),
    (&["practice", "practise", "play along"], &["loop on or off", "slower"]),
    (&["without changing pitch"], &["slower", "faster"]),
    (&["chipmunk", "deep voice", "deeper voice"], &["change a recording"]),
    (
        &["master", "professional", "polish", "finish", "radio ready"],
        &["make the whole song sound finished", "balance"],
    ),
    (&["cpu", "slow computer", "computer is slow"], &["freeze", "buffer"]),
    (&["close panel", "more room", "bigger timeline"], &["show or hide the panel"]),
    (&["how do i start", "where do i start", "get started", "beginner"], &["first steps", "help:"]),
];

/// Whether two words are the same but for a slip of the fingers: one letter wrong, missing, extra or
/// swapped with the next (two, in a long word). `w` may also be only the start of the other.
fn slip(w: &str, other: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (w.chars().collect(), other.chars().collect());
    let allowed = match a.len() {
        0..=3 => return false,
        4..=7 => 1,
        _ => 2,
    };
    if a[0] != b.first().copied().unwrap_or(' ') {
        return false;
    }
    let mut rows = vec![(0..=b.len()).collect::<Vec<usize>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let mut d =
                (rows[i - 1][j] + 1).min(row[j - 1] + 1).min(rows[i - 1][j - 1] + (a[i - 1] != b[j - 1]) as usize);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(rows[i - 2][j - 2] + 1);
            }
            row.push(d);
        }
        rows.push(row);
    }
    rows[a.len()].iter().any(|d| *d <= allowed)
}

/// How what's shown was found.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    /// By what was typed.
    Found,
    /// By something like it.
    Near,
    /// It wasn't: these are places to look instead.
    Lost,
}

pub fn matches(app: &App, query: &str) -> Vec<(String, String, Message)> {
    find(app, query).0
}

/// What can be done that's called this, for someone who looked for it among the sounds: the first few.
pub fn instead(app: &App, query: &str) -> Vec<(String, Message)> {
    if app.offer.is_some() {
        return vec![];
    }
    let (found, how) = find(app, query);
    if how == How::Lost {
        return vec![];
    }
    // (not to look among the sounds: that's been done)
    let back = |m: &Message| format!("{m:?}").contains("BrowseQuery");
    found.into_iter().filter(|(_, _, m)| !back(m)).take(4).map(|(n, _, m)| (n, m)).collect()
}

pub fn find(app: &App, query: &str) -> (Vec<(String, String, Message)>, How) {
    if let Some((_, of)) = &app.offer {
        let q = query.trim().to_lowercase();
        let hit = |n: &str| q.is_empty() || n.to_lowercase().contains(&q);
        let of: Vec<_> = of.iter().filter(|o| hit(&o.0)).map(|(n, m)| (n.clone(), String::new(), m.clone())).collect();
        let how = if of.is_empty() { How::Lost } else { How::Found };
        return (of, how);
    }
    let mut all: Vec<(String, String, Message)> = vec![
        ("Play or pause".into(), "".into(), Message::TogglePlay),
        ("Stop".into(), "".into(), Message::Stop),
        ("Record".into(), "".into(), Message::Record),
        ("Go to the start".into(), "".into(), Message::ToStart),
        ("Loop on or off".into(), "".into(), Message::ToggleLoop),
        ("Loop this clip while you work on it".into(), "".into(), Message::LoopClip),
        ("Record only inside the loop, or until you stop (punch in)".into(), "".into(), Message::TogglePunch),
        ("Metronome on or off".into(), "".into(), Message::ToggleMetronome),
        ("Record knob moves as the song plays, or not (automation)".into(), "".into(), Message::AutoWrite),
        ("Play a test sound: is anything coming out?".into(), "".into(), Message::TestSound),
        ("Undo".into(), "".into(), Message::Undo),
        ("Next sound: try another on this track".into(), "".into(), Message::NextSound),
        ("Redo".into(), "".into(), Message::Redo),
        ("Split clips at the playhead".into(), "".into(), Message::Split),
        (
            "Leave a bar empty: the one at the playhead, in what's chosen".into(),
            "".into(),
            Message::EmptyBar(app.playhead),
        ),
        ("Join clips".into(), "".into(), Message::Join),
        ("Duplicate".into(), "".into(), Message::Duplicate),
        ("Copy".into(), "".into(), Message::Copy),
        ("Cut".into(), "".into(), Message::Cut),
        ("Paste at the playhead".into(), "".into(), Message::Paste),
        ("Delete".into(), "".into(), Message::DeleteSelected),
        ("Mute clips".into(), "".into(), Message::ClipMute),
        ("Repeat clips (loop them)".into(), "".into(), Message::ClipLoop),
        ("Tidy the timing of the notes (quantize)".into(), "".into(), Message::Quantize),
        ("Legato notes".into(), "".into(), Message::Legato),
        ("Change a chord to another that fits".into(), "".into(), Message::OtherChords),
        ("Humanize notes".into(), "".into(), Message::Humanize),
        ("Notes into the scale".into(), "".into(), Message::FitScale),
        ("Select everything".into(), "".into(), Message::SelectAll),
        ("Transpose up an octave".into(), "".into(), Message::Transpose(12)),
        ("Transpose down an octave".into(), "".into(), Message::Transpose(-12)),
        ("Step input".into(), "".into(), Message::StepInput),
        ("Arrangement".into(), "".into(), Message::SetView(View::Arrange)),
        ("Studio: make a sound".into(), "".into(), Message::SetView(View::Studio)),
        ("Mixer".into(), "".into(), Message::SetView(View::Mixer)),
        ("Clips: a grid to play from".into(), "".into(), Message::SetView(View::Clips)),
        ("Keep what I just played".into(), "".into(), Message::KeepPlayed),
        ("Stage: play live".into(), "".into(), Message::SetView(View::Stage)),
        ("Code: the song as Wish".into(), "".into(), Message::SetView(View::Score)),
        ("Make it a song: lay the loop out from start to end".into(), "".into(), Message::MakeSong),
        ("Balance the tracks: how loud each is".into(), "".into(), Message::Balance),
        ("See the whole song".into(), "".into(), Message::ZoomAll),
        ("Full screen, or back to a window".into(), "".into(), Message::FullScreen),
        ("Zoom in".into(), "".into(), Message::Zoom { factor: 1.6, anchor: app.playhead.max(app.scroll) }),
        ("Zoom out".into(), "".into(), Message::Zoom { factor: 0.625, anchor: app.playhead.max(app.scroll) }),
        (
            "Ready-made beats, bass lines, chords and tunes".into(),
            "".into(),
            Message::BrowseShelf("Beats & tunes".into()),
        ),
        ("Make room at the start: four empty bars, for an intro".into(), "".into(), Message::InsertBars(0.0, 4)),
        ("Take out the first bar, on every track".into(), "".into(), Message::RemoveBars(0.0, 1)),
        ("Fade out the end of the song".into(), "".into(), Message::FadeOut),
        ("Show where this song is saved".into(), "".into(), Message::ShowSong),
        ("Find a sound".into(), "".into(), Message::FindSound),
        ("Play notes with the computer keyboard".into(), "".into(), Message::TogglePiano),
        ("Tap the tempo".into(), "".into(), Message::Tap),
        ("Keyboard shortcuts".into(), "".into(), Message::Help(Some(super::help::SHEET))),
        ("Sound and effects of the track".into(), "".into(), Message::SetTab(Tab::Devices)),
        ("Clip editor".into(), "".into(), Message::SetTab(Tab::Editor)),
        ("How hard each note's played: louder or softer".into(), "".into(), Message::HowHard),
        ("Tempo, key, time signatures and parts of the song".into(), "".into(), Message::SetTab(Tab::Song)),
        ("Setup: audio and MIDI input".into(), "".into(), Message::SetTab(Tab::Setup)),
        ("Buffer, sample rate and computer cores".into(), "".into(), Message::MoreSetup(true)),
        ("Headphones apart from the song".into(), "".into(), Message::MoreSetup(true)),
        ("Play in time with others: Ableton Link, MIDI clock".into(), "".into(), Message::MoreSetup(true)),
        ("Tie a knob on a controller to a control".into(), "".into(), Message::MoreSetup(true)),
        ("Wish: the project's script".into(), "".into(), Message::SetTab(Tab::Script)),
        ("Make the library's sounds: drums, loops, chords".into(), "".into(), Message::MakeLibrary),
        ("Take a recording apart: drums, bass, vocals, rest".into(), "".into(), Message::SplitChosen),
        ("Bring in a film to make music to".into(), "".into(), Message::FilmPick),
        ("Open a Wish script (.wish)".into(), "".into(), Message::WishOpen),
        ("Save the script as a file (.wish)".into(), "".into(), Message::SaveWish(app.editor.text())),
        ("Run the script".into(), "".into(), Message::ScriptRun),
        ("Stop the script's loops".into(), "".into(), Message::ScriptStop),
        ("Turn the script into clips".into(), "".into(), Message::ScriptBake),
        ("Show or hide the panel".into(), "".into(), Message::TogglePanel),
        ("Name a part at the playhead".into(), "".into(), Message::AddMarker(app.playhead)),
        ("Add a tempo change at the playhead".into(), "".into(), Message::AddTempo),
        ("Add a time signature change".into(), "".into(), Message::AddMeter),
        ("New project".into(), "".into(), Message::New),
        ("Open a project".into(), "".into(), Message::Open),
        ("Save".into(), "".into(), Message::Save),
        ("Save as".into(), "".into(), Message::SaveAs),
        ("Close Prismo".into(), "".into(), Message::Close(super::Close::Ask)),
        ("Swing, count-in and tuning".into(), "".into(), Message::SetTab(Tab::Song)),
        ("Collect and save".into(), "".into(), Message::Collect),
        ("Import audio".into(), "".into(), Message::ImportAudio),
        ("Import a MIDI file".into(), "".into(), Message::ImportMidi),
        ("Export a MIDI file".into(), "".into(), Message::ExportMidi),
        ("Export a DAWproject (for other DAWs)".into(), "".into(), Message::ExportProject),
        ("Open a project from another DAW (Ableton Live set, DAWproject)".into(), "".into(), Message::ImportProject),
        ("Export the song as audio".into(), "".into(), Message::ExportOpen),
        ("Export each track separately (stems)".into(), "".into(), Message::ExportStems),
        ("Add a synth track".into(), "".into(), Message::AddTrack(Kind::Instrument, Instrument::prism(Some("Pluck")))),
        ("Add a drum track".into(), "".into(), Message::AddTrack(Kind::Instrument, Instrument::kit())),
        (
            "Add a piano, or another real instrument".into(),
            "".into(),
            Message::AddTrack(Kind::Instrument, Instrument::sampler("Grand piano")),
        ),
        ("Add a sampler track".into(), "".into(), Message::AddTrack(Kind::Instrument, Instrument::sampler("Keys"))),
        (
            "Add an audio track: record a voice or an instrument".into(),
            "".into(),
            Message::AddTrack(Kind::Audio, Instrument::kit()),
        ),
        ("Add a group (takes the selected track)".into(), "".into(), Message::AddTrack(Kind::Group, Instrument::kit())),
        ("Add a shared effect (return) track".into(), "".into(), Message::AddTrack(Kind::Return, Instrument::kit())),
    ];
    if app.set.tracks.iter().any(|t| matches!(t.instrument, Instrument::Kit { .. })) {
        for (key, name) in crate::instrument::kit_pads() {
            let name = name.to_lowercase();
            all.push((format!("Change the {name}: have another kit's"), "".into(), Message::DrumMenu(*key)));
        }
    }
    if let Some((_, c)) = app.selected.first().and_then(|c| app.set.clip(*c)) {
        all.push((
            "Set the song's loop round the chosen clip".into(),
            "".into(),
            Message::SetLoop(c.start, c.start + c.length),
        ));
    }
    all.push(("Find a Bluetooth keyboard".into(), "".into(), Message::BluetoothLook(true)));
    all.push(("Look for plugins".into(), "".into(), Message::ScanPlugins));
    for (i, p) in app.found.iter().enumerate() {
        if p.instrument {
            all.push((format!("New track with {} ({})", p.name, p.vendor), "".into(), Message::AddPlugin(i, true)));
        }
        all.push((format!("Add {} ({}) to the track", p.name, p.vendor), "".into(), Message::AddPlugin(i, false)));
    }
    all.push(("Save this mix, to come back to".into(), "".into(), Message::SnapshotTake));
    all.push(("Help: the tour and Wish lessons".into(), "".into(), Message::Help(Some(0))));
    all.push(("First steps: a guided start".into(), "".into(), Message::FirstSteps(true)));
    all.push(("Browse sounds, instruments and plugins".into(), "".into(), Message::SetTab(super::Tab::Browse)));
    if let Some(t) = app.track {
        all.push(("Duplicate the track".into(), "".into(), Message::DuplicateTrack(t)));
        all.push(("Crossfader: put this track on its left".into(), "".into(), Message::Side(t, -1)));
        all.push(("Crossfader: put this track on its right".into(), "".into(), Message::Side(t, 1)));
        all.push(("Delete the track".into(), "".into(), Message::RemoveTrack(t)));
        let there = |m: Message| Message::MenuDo(vec![Message::SetView(View::Arrange), m]);
        all.push(("Rename the track".into(), "".into(), there(Message::Rename(Some(t)))));
        all.push(("Move the track up".into(), "".into(), Message::MoveTrack(t, -1)));
        all.push(("Move the track down".into(), "".into(), Message::MoveTrack(t, 1)));
        all.push(("Colour the track".into(), "".into(), there(Message::TrackMenu(t))));
        for what in ["Volume", "Pan"] {
            let name = format!("Draw changes to the track's {} over the song", what.to_lowercase());
            all.push((name, "".into(), there(Message::ShowLane(t, what.into()))));
        }
        if app.set.track(t).is_some_and(|t| t.kind == Kind::Instrument) {
            for d in crate::notefx::Does::all() {
                let name = format!("Add {}: {}", d.name(), d.words().to_lowercase());
                all.push((name, "".into(), Message::AddNoteFx(t, d)));
            }
        }
    }
    // a recording that's open, or chosen, has all this in its editor
    if let Some((_, c)) = app.selected.first().copied().or(app.open).and_then(|c| app.set.clip(c))
        && c.audio.is_some()
    {
        let go = Message::MenuDo(vec![Message::OpenClip(c.id)]);
        all.push(("Change a recording: fades, speed, pitch, loudness, backwards".into(), "".into(), go));
    } else {
        let how = "Change a recording (choose one first): fades, speed, pitch, loudness, backwards";
        all.push((how.into(), "".into(), Message::FindRecording));
    }
    // the chosen track first, then the others by name
    let others = app.set.tracks.iter().filter(|t| Some(t.id) != app.track && t.kind != Kind::Master);
    for t in app.track.and_then(|t| app.set.track(t)).into_iter().chain(others) {
        let by = |d: f32| Message::Louder(t.id, d);
        all.push((format!("Louder: turn {} up", t.name), "".into(), by(3.0)));
        all.push((format!("Quieter: turn {} down", t.name), "".into(), by(-3.0)));
        all.push((format!("{} {}", if t.mute { "Unmute" } else { "Mute" }, t.name), "".into(), Message::Mute(t.id)));
        all.push((format!("Hear only {} (solo)", t.name), "".into(), Message::Solo(t.id)));
    }
    if app.hushed().is_some() {
        all.push(("Hear every track again".into(), "".into(), Message::HearAll));
    }
    all.push(("Faster: a higher tempo".into(), "".into(), Message::Nudge(5.0)));
    // the sets of effects made ready for a voice, and for the whole song
    let sung = |t: &&crate::model::Track| t.kind == Kind::Audio;
    let voice = app.track.and_then(|t| app.set.track(t)).filter(sung).or(app.set.tracks.iter().find(sung));
    for (t, set) in voice.iter().flat_map(|t| App::ready_for(t).iter().map(move |s| (t, *s))) {
        let go = vec![
            Message::SetTab(Tab::Devices),
            Message::SelectTrack(t.id),
            Message::UseFx(super::FxOf::All(t.id), set.into()),
        ];
        all.push((format!("{set}: ready-made effects for {}", t.name), "".into(), Message::MenuDo(go)));
    }
    let master = app.set.master.id;
    let go = vec![
        Message::SetTab(Tab::Devices),
        Message::SelectTrack(master),
        Message::UseFx(super::FxOf::All(master), "Finished song".into()),
    ];
    all.push(("Make the whole song sound finished: held together, and loud".into(), "".into(), Message::MenuDo(go)));
    if app.song_key().is_some() {
        all.push(("Change the song's key: lower".into(), "".into(), Message::ShiftSong(-1)));
        all.push(("Change the song's key: higher".into(), "".into(), Message::ShiftSong(1)));
    }
    all.push(("Slower: a lower tempo".into(), "".into(), Message::Nudge(-5.0)));
    all.push(("Start screen (new, recent, templates)".into(), "".into(), Message::ShowHome));
    all.push(("History: undo steps and saved versions".into(), "".into(), Message::SetTab(super::Tab::History)));
    for (i, m) in app.set.snapshots.iter().enumerate() {
        all.push((format!("Go to {}", m.name), "".into(), Message::SnapshotRecall(i)));
        all.push((format!("Go to {} on the next bar", m.name), "".into(), Message::SnapshotLaunch(i)));
    }
    for (i, m) in app.set.markers.iter().enumerate() {
        if crate::edit::part_bars(&app.set, i).is_some() {
            all.push((format!("Play {} twice", m.name), "".into(), Message::PartTwice(i)));
            all.push((format!("Take out {}, music and all", m.name), "".into(), Message::PartOut(i)));
        }
        all.push((format!("Go to {} on the next bar", m.name), "".into(), Message::Launch(i)));
    }
    all.push(("Bigger words and buttons".into(), "".into(), Message::Size(if big(app) { 1.45 } else { 1.2 })));
    if big(app) {
        all.push(("Normal size words and buttons".into(), "".into(), Message::Size(1.0)));
    }
    all.push(("Light colours".into(), "".into(), Message::Paper(true)));
    all.push(("Dark colours".into(), "".into(), Message::Paper(false)));
    if let Some(t) = app.track {
        if app
            .set
            .track(t)
            .is_some_and(|t| t.kind == Kind::Instrument && !matches!(t.instrument, Instrument::Plugin { .. }))
        {
            all.push(("Save this sound".into(), "".into(), Message::KeepSound(Some(t))));
            all.push(("Surprise me: a sound like this one".into(), "".into(), Message::Surprise(t)));
        }
        all.push(("Freeze the selected track to audio".into(), "".into(), Message::Freeze(t)));
        all.push(("Add motion: moves a knob over and over, in time".into(), "".into(), Message::AddMod(t, false)));
        all.push(("Add motion on each note: moves a knob when one plays".into(), "".into(), Message::AddMod(t, true)));
        // the effects tracks share, that this one doesn't go through yet
        if let Some(it) = app.set.track(t).filter(|t| matches!(t.kind, Kind::Instrument | Kind::Audio | Kind::Group)) {
            let there = |r: &&crate::model::Track| r.kind == Kind::Return && !it.sends.iter().any(|s| s.to == r.id);
            for r in app.set.tracks.iter().filter(there) {
                let name = format!("Send {} to {}: a shared effect", it.name, r.name);
                all.push((name, "".into(), Message::AddSend(t, r.name.clone())));
            }
        }
        // what's on it already: less of it, or none
        let on = app.set.track(t).map(|t| t.devices.as_slice()).unwrap_or_default();
        for (i, d) in on.iter().enumerate() {
            let Some(spec) = crate::devices::spec(&d.kind).filter(|_| !on[i + 1..].iter().any(|x| x.kind == d.kind))
            else {
                continue;
            };
            let mix = spec.params.iter().position(|p| p.label == "Mix");
            if let Some((p, now)) = mix.and_then(|p| Some((p, *d.params.get(p)?))).filter(|(_, now)| *now > 0.02) {
                let less = Message::LessOf(d.id, p, now * 0.6);
                all.push((format!("Less {}: turn it down, on this track", spec.name), "".into(), less));
            }
            let off = format!("Take off {}: remove the effect from this track", spec.name);
            all.push((off, "".into(), Message::RemoveDevice(d.id)));
        }
        for d in crate::devices::all() {
            let what = super::tips::EFFECTS.iter().flat_map(|e| e.1).find(|e| e.0 == d.kind).map(|e| e.1);
            all.push((
                format!("Add {}: {}", d.name, what.unwrap_or(d.family).to_lowercase()),
                "".into(),
                Message::AddDevice(t, d.kind.to_string()),
            ));
        }
    }
    // the sounds themselves, after everything there is to do
    if !query.trim().is_empty() {
        let bar = app.bar_here();
        for (i, p) in crate::patterns::ALL.iter().enumerate().filter(|x| x.1.suits(bar)) {
            use crate::patterns::Part;
            let kind = match p.part {
                Part::Drums => "beat",
                Part::Bass => "bass line",
                Part::Chords => "chords",
                Part::Melody => "tune",
            };
            // (what its name doesn't say)
            let kind = if p.name.contains(kind) { String::new() } else { format!(" ({kind})") };
            all.push((format!("Ready-made: {}{kind}", p.name), "".into(), Message::UsePattern(i)));
        }
        for c in app.choices.iter().filter(|c| !c.starts_with(crate::model::GEAR)) {
            all.push((format!("New track: {c}"), "".into(), Message::UseInstrument(c.clone(), true)));
        }
    }
    let q = query.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    // (what's only there to make a sentence of it, if there's more)
    let small = [
        "how",
        "do",
        "i",
        "the",
        "a",
        "an",
        "my",
        "to",
        "can",
        "it",
        "this",
        "is",
        "there",
        "with",
        "of",
        "in",
        "on",
        "for",
        "me",
        "and",
        "or",
        "at",
        "some",
        "please",
        "want",
        "need",
        "make",
        "get",
        "set",
        "put",
        "turn",
        "change",
        "everything",
        "as",
    ];
    let words = if words.iter().all(|w| small.contains(w)) {
        words
    } else {
        words.into_iter().filter(|w| !small.contains(w)).collect()
    };
    // every word must appear, those that start a word in the name first; if there's nothing, words spelled
    // nearly so; then whatever has most of the words
    let score = |name: &str, how: How| {
        let n = name.to_lowercase();
        let has = |w: &str| n.split_whitespace().any(|x| x == w);
        let too: String = ALSO.iter().filter(|a| n.starts_with(a.0)).map(|a| a.1).collect::<Vec<_>>().join(" ");
        let any = |s: &str, f: &dyn Fn(&str) -> bool| s.split(|ch: char| !ch.is_alphanumeric()).any(f);
        let too = if n.starts_with("new track: ") { crate::shelf::also(&n) } else { too };
        // (what it's called, before what's said about it)
        let called = if n.starts_with("new track: ") { &n } else { n.split(": ").next().unwrap_or(&n) };
        let (mut miss, mut had) = (0, 0);
        for w in &words {
            miss += match () {
                _ if any(called, &|x| x.starts_with(w)) => 0,
                _ if any(&n, &|x| x.starts_with(w)) => 1,
                _ if has(w) => 0,
                _ if any(&too, &|x| x.starts_with(w)) || too.split(' ').any(|x| x == *w) => 1,
                _ if n.contains(w) => 2,
                _ if how != How::Found && any(&n, &|x| slip(w, x)) => 3,
                _ if how != How::Found && any(&too, &|x| slip(w, x)) => 4,
                _ if how == How::Lost => {
                    miss += 10;
                    continue;
                }
                _ => return None,
            };
            had += 1;
        }
        (had > 0 || words.is_empty()).then_some(miss)
    };
    // with nothing typed yet, what people come for most
    if words.is_empty() {
        const FIRST: [&str; 11] = [
            "Add a drum track",
            "Add a synth track",
            "Add a piano",
            "Add an audio track",
            "Find a sound",
            "Record",
            "Undo",
            "Save",
            "Export the song as audio",
            "First steps",
            "Keyboard shortcuts",
        ];
        let at =
            |n: &str| FIRST.iter().position(|f| n == *f || f.contains(' ') && n.starts_with(f)).unwrap_or(FIRST.len());
        all.sort_by_key(|c| at(&c.0));
    }
    // (or it's the name of a sound, a loop or a plugin)
    let among = || {
        let q = query.trim().to_string();
        let go = vec![Message::SetTab(Tab::Browse), Message::BrowseQuery(q.clone())];
        (format!("Look for “{q}” in Browse"), String::new(), Message::MenuDo(go))
    };
    // (after "=", it's all that was typed)
    let said_so = |s: &&str| s.strip_prefix('=').map_or_else(|| q.contains(s), |all| q.trim() == all);
    for how in [How::Found, How::Near, How::Lost] {
        let mut scored: Vec<(usize, &(String, String, Message))> =
            all.iter().filter_map(|c| Some((score(&c.0, how)?, c))).collect();
        if scored.is_empty() && !ASKED.iter().any(|(said, _)| said.iter().any(said_so)) {
            continue;
        }
        // (of two as good, the one it's the name of, not only in what's said about it)
        let named = |c: &str| {
            let name = c.split(':').next().unwrap_or(c).to_lowercase();
            let has = |w: &&&str| {
                let mut of = name.split(|ch: char| !ch.is_alphanumeric());
                of.any(|x| x.starts_with(**w) || (how != How::Found && slip(w, x)))
            };
            words.iter().filter(has).count()
        };
        // (and of those, the one with the very word: a key before a keyboard)
        let exact = |c: &str| {
            let c = c.to_lowercase();
            words.iter().filter(|w| c.split(|ch: char| !ch.is_alphanumeric()).any(|x| x == **w)).count()
        };
        // (and before any of that, what's called just what was typed)
        let typed = q.trim();
        let called = |c: &str| {
            let c = c.to_lowercase();
            // (whole words of it: half a word is still being typed)
            let rest = c.strip_prefix(typed);
            typed.contains(' ') && rest.is_some_and(|r| !r.starts_with(char::is_alphanumeric))
        };
        scored.sort_by_key(|(miss, c)| (!called(&c.0), *miss, words.len() - named(&c.0), words.len() - exact(&c.0)));
        // what was meant, if it's known, before what the words alone would find
        let meant: Vec<&(String, String, Message)> = ASKED
            .iter()
            .filter(|(said, _)| said.iter().any(said_so))
            .flat_map(|(_, are)| are.iter())
            .flat_map(|a| {
                let mut of: Vec<_> = all.iter().filter(|c| c.0.to_lowercase().starts_with(a)).collect();
                // (of several alike, the one for the track that was named)
                let names = |n: &str| words.iter().any(|w| w.len() > 3 && n.contains(w.trim_end_matches('s')));
                of.sort_by_key(|c| !names(&c.0.to_lowercase()));
                of
            })
            .collect();
        let known = |c: &(String, String, Message)| meant.iter().any(|m| m.0 == c.0);
        let how = if meant.is_empty() { how } else { How::Found };
        scored.retain(|(_, c)| !known(c));
        let scored = meant.iter().map(|c| (0, *c)).chain(scored).collect::<Vec<_>>();
        let of = scored.into_iter().map(|(_, (n, k, m))| {
            let k = super::keys::of(m).unwrap_or(k);
            (n.clone(), super::tips::keys(k), m.clone())
        });
        // (guesses are few: a long list of them is no help)
        if how == How::Found {
            return (of.collect(), how);
        }
        let mut of: Vec<_> = of.take(5).collect();
        of.push(among());
        return (of, How::Near);
    }
    let ways = ["First steps", "Help:", "Keyboard shortcuts", "Browse sounds"];
    let of = ways.iter().filter_map(|w| all.iter().find(|c| c.0.starts_with(w)));
    let of = of.map(|(n, k, m)| (n.clone(), super::tips::keys(super::keys::of(m).unwrap_or(k)), m.clone()));
    (std::iter::once(among()).chain(of).collect(), How::Lost)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Set;
    use crate::ui::View;

    /// Something to do that's looked for among the sounds is found there; nonsense isn't.
    #[test]
    fn asked_among_the_sounds() {
        let app = App::new(Set::demo(), None, false);
        for (q, name) in [("fade out", "Fade out the end"), ("metronome", "Metronome"), ("export", "Export")] {
            let could = instead(&app, q);
            assert!(could.first().is_some_and(|c| c.0.starts_with(name)), "{q}: {could:?}");
        }
        assert!(instead(&app, "qqqq").is_empty());
    }

    /// What people say when something's not as they'd like, and what's for it.
    #[test]
    fn complaints_are_understood() {
        let app = App::new(Set::demo(), None, false);
        for (q, name) in [
            ("sounds robotic", "Humanize"),
            ("make it groovier", "Swing"),
            ("song too short", "Make it a song"),
            ("make it sound bigger", "Add Hall"),
            ("warmer", "Add Filter"),
            ("punchier", "Add Compressor"),
            ("telephone", "Add Filter"),
            ("delay in sound", "Buffer"),
            ("share with a friend", "Export the song"),
            ("ringtone", "Export the song"),
            ("mp3", "Export the song"),
            ("sing", "Add an audio track"),
            ("full screen", "Full screen"),
            ("sheet music", "Export a MIDI"),
            ("lost my song", "Open a project"),
            ("volume slowly up", "Draw changes to the track's volume"),
            ("left ear", "Add Utility"),
            ("note louder", "How hard each"),
            ("louder", "Louder: turn"),
            ("chop up", "Split clips"),
            ("move everything", "Select everything"),
            ("too quiet", "Louder"),
            ("mute the drums", "Mute Drums"),
        ] {
            let (l, how) = find(&app, q);
            assert!(
                how == How::Found && l[0].0.starts_with(name),
                "{q}: {how:?} {:?}",
                l.iter().take(3).collect::<Vec<_>>()
            );
        }
    }

    /// One way to say each thing: two that do the same leave you wondering which is right.
    #[test]
    fn nothing_is_there_twice() {
        let mut twice = std::collections::BTreeSet::new();
        for view in [View::Arrange, View::Clips, View::Mixer, View::Studio] {
            let mut app = App::new(Set::demo(), None, false);
            let _ = app.update(Message::SetView(view));
            let _ = app.update(Message::OpenClip(app.set.tracks[1].clips[0].id));
            let all = matches(&app, "");
            assert!(all.len() > 80, "{}", all.len());
            for (i, a) in all.iter().enumerate() {
                for b in &all[i + 1..] {
                    // (a page can be the answer to several questions)
                    let page = matches!(a.2, Message::SetTab(_) | Message::MoreSetup(_));
                    if a.0 == b.0 || !page && format!("{:?}", a.2) == format!("{:?}", b.2) {
                        twice.insert(format!("{:?} and {:?}", a.0, b.0));
                    }
                }
            }
        }
        assert!(twice.is_empty(), "{}", twice.into_iter().collect::<Vec<_>>().join("\n"));
    }
}
