// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What things do, said where they are. Every button's tooltip comes from the message it sends
//! (`about`), so a button can't be added without one being looked for: in debug builds the ones
//! that have none are noted (`missing`), and a test fails on them.

use iced::mouse::Cursor;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::widget::{column, container, row, text, tooltip};
use iced::{Alignment, Color, Element, Point, Rectangle, Renderer, Size, Theme};

use super::alike::{AlikeDo, Of};
use super::say::button;
use super::style::*;
use super::{Message, Tab, View};
use crate::model::Kind;

/// A shortcut as this computer's keyboard has it.
pub fn keys(k: &str) -> String {
    if cfg!(target_os = "macos") { k.to_string() } else { k.replace("Cmd", "Ctrl") }
}

#[cfg(debug_assertions)]
thread_local! {
    static MISSING: std::cell::RefCell<std::collections::BTreeSet<String>> = const { std::cell::RefCell::new(std::collections::BTreeSet::new()) };
}

/// The buttons drawn so far on this thread that say nothing about themselves.
#[cfg(debug_assertions)]
pub fn missing() -> Vec<String> {
    MISSING.with(|m| m.borrow().iter().cloned().collect())
}

/// `about`, noting what has nothing to say.
pub fn tip_for(m: &Message) -> Option<(&'static str, &'static str)> {
    let a = about(m);
    #[cfg(debug_assertions)]
    if a.is_none() {
        let name: String = format!("{m:?}").chars().take_while(|c| c.is_alphanumeric()).collect();
        MISSING.with(|s| s.borrow_mut().insert(name));
    }
    // The keys as the table has them.
    a.map(|(words, key)| (words, super::keys::of(m).unwrap_or(key)))
}

/// What a button does, in a sentence, and its shortcut.
pub fn about(m: &Message) -> Option<(&'static str, &'static str)> {
    use Message::*;
    Some(match m {
        Once(m) => return about(m),
        TogglePlay => {
            ("Play from the playhead (the line across the tracks), or pause. While it records, this stops it", "")
        }
        Stop => ("Stop. Press again to go back to the start", ""),
        AllDrums(true) => ("Show the whole kit: toms, cymbals, a cowbell and more", ""),
        AllDrums(false) => ("Show the main drums, and any others you're using", ""),
        GridHit(h) => match h {
            super::grid::Hit::Plain => {
                ("Click a square for a hit, again to clear it. Drag along a row for several", "")
            }
            super::grid::Hit::Loud => ("Make a hit louder, or as it was. Shift-click does it at any time", ""),
            super::grid::Hit::Double => ("Two hits, one right after the other. Alt-click does it at any time", ""),
            super::grid::Hit::Sometimes => {
                ("A hit that's left out now and then: click again for less often. Right-click does it at any time", "")
            }
        },
        ToStart => ("Back to the start", ""),
        Record => ("Record what you play or sing on the chosen track, or those with Rec lit. Press again to stop", ""),
        ToggleLoop => ("Repeat the stretch marked by the bar on the ruler. Drag on the ruler to change it", ""),
        ToggleMetronome => ("Metronome: a click on every beat", ""),
        TogglePunch => ("Recording only happens inside the loop (punch in). Press to record until you stop", ""),
        AutoSet(_) => ("Moving a knob as the song plays is recorded, too. Press to leave them out", ""),
        AutoWrite => {
            ("Whether the song keeps how you move knobs and faders as it plays (automation). Press to change", "")
        }
        Nudge(by) if *by < 0.0 => ("Slower by one beat a minute", ""),
        Nudge(_) => ("Faster by one beat a minute", ""),
        Undo => ("Undo", ""),
        Redo => ("Redo", ""),
        Save => ("Save the project", ""),
        SaveBare => {
            ("A copy to send to someone: only the song as it is now, without its versions or anything to undo", "")
        }
        SaveAs => ("Save a copy under another name", ""),
        Collect => ("Save, and copy every sound the project uses in beside it, so it can move to another computer", ""),
        Bounce | ExportOpen => ("Turn the song into an audio file: WAV, FLAC, MP3 or Ogg", ""),
        ShowMade => ("Show it in its folder", ""),
        BounceWav => ("Write the whole song to a WAV file", ""),
        ExportStems => ("Write each track to its own WAV file, without the effects on Master", ""),
        ExportMidi => ("Write the notes to a MIDI file", ""),
        ExportProject => ("A DAWproject file, which Bitwig, Studio One and Cubase can open", ""),
        ExportFor(_) => ("Set everything for this", ""),
        ExportMore => ("Choose the format, rate and loudness yourself", ""),
        ExportClose => ("Close without exporting", ""),
        ExportGo => ("Choose where the file goes, and write it", ""),
        ExportRange(false) => ("Everything, from the start to the last clip", ""),
        ExportRange(true) => ("Only the looped stretch", ""),
        ExportDither => ("A little noise that hides rounding in 16-bit files", ""),
        ExportRate(_) => ("Samples a second. 44100 or 48000 suits nearly everything", ""),
        FullScreen => ("All of the screen for Prismo, or back to a window", ""),
        OpenPalette => ("Find any command, track, clip or knob by typing what you want", ""),
        PaletteWhere => ("Show where it is on screen, without doing it", ""),
        Help(None) => ("Close this", ""),
        Help(Some(p)) if *p == super::help::SHEET => ("Every shortcut, and what it does", ""),
        Help(Some(p)) if *p == super::help::REFERENCE => ("Everything you can write in Wish, with examples", ""),
        Help(Some(p)) if *p + 1 == super::help::SHEET => {
            ("Learn to make music by writing code, a little at a time", "")
        }
        Help(Some(1..)) => ("On or back through the tour", ""),
        Help(_) => ("Help: a short tour, Wish lessons and every shortcut (press ?)", ""),
        FirstSteps(true) => ("Start the first steps again", ""),
        FirstSteps(false) => ("Hide the first steps. Help has them if you want them back", ""),
        ShowMe => ("Take me there, or do it for me", ""),
        OpenTrack(_) => ("Show this track's sound and effects", ""),
        Rename(_) => ("Change the name", "Double-click"),
        SetView(View::Arrange) => ("Arrange: the song from left to right", ""),
        SetView(View::Mixer) => ("Mixer: how loud each track is, and what it goes through", ""),
        ZonesPick => ("Add sound files. Each finds its own note, and plays the keys near it", ""),
        Zone(super::studio::ZoneDo::Remove(_)) => ("Take this recording out", ""),
        Zone(super::studio::ZoneDo::Spread) => {
            ("Share the keys out again, each recording playing those nearest its note", "")
        }
        Zone(super::studio::ZoneDo::Turns(true)) => {
            ("Ones on the same note take turns, so the same key twice never sounds quite the same", "")
        }
        Zone(super::studio::ZoneDo::Turns(false)) => ("Of ones on the same note, the loudest is for playing hard", ""),
        KeysPick => ("Play sound files on the keys: one all over them, or several, each near its own note", ""),
        SetView(View::Studio) => ("Studio: make a sound of your own, with four dials and a picture", ""),
        StudioPage(p) => (p.about(), ""),
        StudioTune(Some(_)) => ("Play this over and over, to hear what you turn", ""),
        StudioTune(None) => ("Stop playing it", ""),
        StudioToy(crate::selfplay::Toy::Dots) => ("Dots: click where notes should go, and it goes along them", ""),
        StudioToy(crate::selfplay::Toy::Planets) => ("Orbits: each point plays its note as it crosses the line", ""),
        StudioToy(crate::selfplay::Toy::Balls) => ("Bounce: each plays as it lands, faster and faster", ""),
        StudioToy(crate::selfplay::Toy::Rain) => ("Rain: each drop plays the note it lands on", ""),
        StudioToy(crate::selfplay::Toy::Pendulums) => {
            ("Pendulums: each rings as it passes the middle, and they fall in and out of step", "")
        }
        StudioToy(crate::selfplay::Toy::Frog) => ("Wander: leaps from note to note as it likes", ""),
        StudioWave(w) | StudioWaveOf(_, w) => {
            use super::waves::WaveDo::*;
            match w {
                Edit(true) => ("Draw the waves, turn their harmonics up and down, and add more", ""),
                Edit(false) => ("Back to the whole table", ""),
                Straight(false) => ("Draw freely. Hold Shift for a straight line", ""),
                Straight(true) => ("Draw straight lines, from where you press to where you let go", ""),
                Of(0) => ("Wave A, to work on. Each wave has its own table, dials and movement", ""),
                Of(1) => ("Wave B, to work on. Each wave has its own table, dials and movement", ""),
                Of(_) => ("Wave C, to work on. Each wave has its own table, dials and movement", ""),
                Another => ("Another wave under this one, with a table of its own. A sound can have three", ""),
                TakeOut => ("Leave this wave out of the sound. It's as it was if you add it again", ""),
                PickSample => ("Choose a sound file for this wave to be made from", ""),
                Sample(_) => ("Make a wave of the synth's from it: played as it is, as a cloud, or just its tone", ""),
                From(_) => ("What this wave's made from", ""),
                Morph(_) => ("Another table for its waves to turn into, as far as the Morph dial says", ""),
                Pick => ("Make a table from a recording, or open a wavetable file from another synth", ""),
                _ => ("", ""),
            }
        }
        StudioMoves(_) => ("What moves this dial by itself", ""),
        StudioGo(..) => ("Something moves this by itself. Go to it", ""),
        StudioFilter(d) => {
            use super::studio::FilterDo::*;
            match d {
                Of(_) => ("Work on this filter", ""),
                Another => ("A second filter: two kinds at once, or one after the other", ""),
                TakeOut => ("Take this filter out of the sound", ""),
                Beside(false) => ("The second hears what the first lets through", ""),
                Beside(true) => ("Each hears the whole sound, and both are heard", ""),
            }
        }
        StudioEffect(d) => {
            use super::chain::EffectDo::*;
            match d {
                Of(_) => ("Work on this effect", ""),
                TakeOut => ("Take this effect out of the sound", ""),
                Earlier => ("The sound goes through it sooner", ""),
                Later => ("The sound goes through it later", ""),
                On(x) => (crate::studio::effects::PLACES.iter().find(|p| p.1 == *x).map_or("", |p| p.2), ""),
                Add(_) | Put(..) => ("", ""),
            }
        }
        StudioShape(d) => {
            use super::shaping::ShapeDo::*;
            match d {
                Open(_) => ("Draw how it goes there and back", ""),
                Close => ("Back to the picture. It goes on as it's drawn", ""),
                Steps(0) => ("Draw as smoothly as you like. Hold Shift for a straight line", ""),
                Steps(_) => ("Draw in this many steps, each one level: good for rhythms", ""),
                Once(_, true) => ("Each note goes through it once, and stays at the end", ""),
                Once(_, false) => ("Over and over, for as long as a note lasts", ""),
                Put(..) | Use(..) => ("", ""),
            }
        }
        StudioChop(true) => ("Cut it where each sound in it starts, a piece a key. Good for beats", ""),
        StudioChop(false) => ("One sound, high and low on the keys", ""),
        StudioMood(_) => ("Which notes it uses", ""),
        StudioKeep => ("Four bars of this, as a clip you can change", ""),
        StudioTape(d) => {
            use super::studio::TapeDo::*;
            match d {
                Record => ("Record once round the tape. The first layer starts when you play", ""),
                Go(true) => ("Start the tape", ""),
                Go(false) => ("Stop the tape", ""),
                Back => ("Play it backwards, or forwards again. You can record either way", ""),
                Bars(_) => ("How long the tape is", ""),
                Mic(true) => ("Record from the microphone. Use headphones, or it hears the tape too", ""),
                Mic(false) => ("Record what this track plays", ""),
                TakeOff => ("Remove the last layer", ""),
                Wipe => ("Remove every layer", ""),
                Keys => ("Make an instrument of the tape as it sounds now", ""),
                Song => ("Put the tape in your song as it sounds now, at the playhead", ""),
                Mute(_) | Spin(_) => ("", ""),
            }
        }
        StudioMover(about, _) => (*about, ""),
        StudioSet(_) => ("Another kind, turned by the same dials", ""),
        SetView(View::Stage) => ("Stage: big buttons for playing live", ""),
        SetView(View::Score) => ("Code: the whole song written as code", ""),
        SetTab(Tab::Devices) => ("The selected track's instrument and its effects", ""),
        SetTab(Tab::Editor) => ("The notes or the sound inside the clip you've opened", ""),
        SetTab(Tab::Song) => ("Tempo and time signature changes, parts of the song, swing, recording", ""),
        SetTab(Tab::Script) => ("Wish: make music by writing code", ""),
        SetTab(Tab::Setup) => ("Sound card, MIDI keyboard, plugins, look", ""),
        SetTab(Tab::History) => ("Everything you've done, to step back through, and earlier saves", ""),
        SetTab(Tab::Browse) => ("Find instruments, sounds, plugins and projects", ""),
        TogglePanel => ("Show or hide this panel", ""),
        Zoom { factor, .. } if *factor < 1.0 => ("Zoom out", "Cmd+scroll"),
        Zoom { .. } => ("Zoom in", "Cmd+scroll"),
        KeepSound(Some(_)) => ("Keep this sound under a name of yours, to use in any song", ""),
        KeepSound(None) => ("Don't save it", ""),
        KeepSoundAs => ("Save it. It's listed under Mine wherever you pick a sound", ""),
        AddTo(..) => ("Add it to this part", ""),
        ShowPart(..) => ("Show this part's effects, to the right", ""),
        Gear(_, super::GearDo::LineUp) => {
            ("Plays one note and times how long its sound takes to come back, so it's in time with the rest", "")
        }
        LineUpBox(_) => {
            ("Sends a click out and times how long it takes to come back. Turn your speakers down first", "")
        }
        Gear(_, super::GearDo::Record) => ("Make a track that records it, so it's in the song without the gear", ""),
        KeepTime(super::With::Alone) => ("In time with others by Ableton Link. Press to go on alone", ""),
        KeepTime(_) => ("Keep time with them", ""),
        Close(super::Close::Save) => ("Save it, then close", ""),
        Close(super::Close::Lose) => ("Close, and lose what's changed since the last save", ""),
        Close(_) => ("Go back to the song", ""),
        Newer(true) => ("The song as it was when Prismo last closed", ""),
        Newer(false) => ("The song as it was last saved", ""),
        ShareSound(_) => ("What others on the network can take in and record", ""),
        BeatTo(_, true) => ("Send it the song's beat, so it keeps time, and starts and stops when the song does", ""),
        BeatTo(_, false) => ("Stop sending it the beat", ""),
        AddTrack(Kind::Instrument, crate::model::Instrument::Gear { .. }) => ("A track whose notes this plays", ""),
        KeepFx(Some(super::FxOf::One(_))) => ("Save these settings under a name of yours", ""),
        KeepFx(Some(_)) => ("Save this track's effects, and how they're set, to use on any track", ""),
        KeepFx(None) => ("Don't save it", ""),
        KeepFxAs => ("Save it. It'll be in the same list, in any song", ""),
        ForgetFx => ("Delete the one you saved by this name. Songs that use it keep it", ""),
        Loop(_, crate::effects::Ask::Record) => {
            ("Record what's played on this track, from the next beat. Press again to add more on top", "")
        }
        Loop(_, crate::effects::Ask::Play) => ("Play the loop", ""),
        Loop(_, crate::effects::Ask::Stop) => ("Stop the loop. It's still there to play", ""),
        Loop(..) => ("Throw the loop away and start again", ""),
        LoopKeep(_) => ("Put the loop in your song as a clip. Until then it isn't saved with the song", ""),
        Surprise(_) => {
            ("Change this sound by chance into one like it. Press again for another. Undo brings it back", "")
        }
        Drone(_, super::drone::DroneDo::Pick(None)) => {
            ("Have a layer play a sound file of yours, for as long as a key's held", "")
        }
        Drone(_, super::drone::DroneDo::Pick(Some(_))) => ("Choose another sound file in place of this one", ""),
        Drone(_, super::drone::DroneDo::Take(_)) => ("Take this recording out", ""),
        Drone(_, super::drone::DroneDo::File(..)) => ("Have a layer of the drone play it", ""),
        Room(_, super::room::RoomDo::Pick) => {
            ("Choose a recording of a room: a clap or a burst balloon in one, or an impulse response", "")
        }
        Room(_, super::room::RoomDo::Leave) => ("Take the room out. It's a plain reverb without one", ""),
        Room(_, super::room::RoomDo::File(_)) => ("Have Convolution sound like the room this was recorded in", ""),
        Font(super::fonts::FontDo::Pick) => {
            ("Bring in instruments from a SoundFont (.sf2, .sf3) or an SFZ file. The file stays where it is", "")
        }
        Font(super::fonts::FontDo::Show(None)) => ("The sounds of every file", ""),
        Font(super::fonts::FontDo::Show(_)) => ("Only this file's sounds", ""),
        Font(super::fonts::FontDo::Forget(_)) => ("Take it off this list. The file isn't deleted", ""),
        SampleHold(_) => ("Keep sounding for as long as the key's held, or play once", ""),
        KeysFromFile(_) => ("Make an instrument of it: play it high and low on the keys", ""),
        ForgetSound(_) => ("Delete it from your sounds. Songs that use it keep it", ""),
        AddTrack(Kind::Instrument, crate::model::Instrument::Kit { .. }) => ("A track of drums", ""),
        AddTrack(Kind::Instrument, crate::model::Instrument::Sampler { .. }) => {
            ("A track that plays recorded sounds as notes: piano, strings, your own", "")
        }
        AddTrack(Kind::Instrument, _) => ("A track played by a synthesizer: basses, pads, leads", ""),
        AddTrack(Kind::Audio, _) => ("A track for recordings: a voice, a guitar, sound files", ""),
        AddTrack(Kind::Group, _) => {
            ("A folder of tracks with one fader. It takes in the selected track, and you can drag others in", "")
        }
        AddTrack(..) => {
            ("One effect shared by many tracks, such as a reverb. Tracks send some of their sound to it", "")
        }
        ImportAudio => ("Bring in a sound file. You can drag files onto the window, too", ""),
        ImportMidi => ("Bring in the notes from a MIDI file", ""),
        ImportProject => ("Open an Ableton Live set, or a DAWproject from Bitwig, Studio One or Cubase", ""),
        BringFind | BringFrom(_) => {
            ("Choose tracks of another song, and have them in this one: sounds, effects, notes and recordings", "")
        }
        BringPick(_) => ("Bring this track in, or leave it. A group brings all that's in it", ""),
        BringAll(true) => ("Choose every track", ""),
        BringAll(false) => ("Choose none of them", ""),
        BringBare(false) => ("The tracks with all that's on them, at the same bars", ""),
        BringBare(true) => ("Empty tracks that sound the same, to play something new on", ""),
        BringIn => ("Put them under the tracks you have. The other song stays as it is", ""),
        BringOff => ("Leave this song as it is", ""),
        Mute(_) => ("Mute: silence this track", "M"),
        Cue(_) => ("Hear this track in your headphones, whatever its fader does", ""),
        MatchTwins => ("The same clip is on this track elsewhere. This gives those the changes you've made here", ""),
        OpenClip(_) => ("Show what's in this clip, to change it", ""),
        NextSound => ("Try the next sound of its kind. Undo goes back to the one before", ""),
        AnotherOne => ("Try another in its place. Undo goes back to the one before", ""),
        PutBack(_) => ("Undo everything you've changed about this sound, and have it as it came", ""),
        OnlyNew => ("What was in the clip before stops playing. It's kept as another take, to go back to", ""),
        InTime => ("What you've just played, moved onto the beat. The notes and how hard you played them stay", ""),
        Balance => ("Listens to each track, and sets its fader for what it is: drums, bass, chords or a tune", ""),
        MakeSong => ("Brings the parts of your loop in and out over a few minutes. Undo takes it back", ""),
        TurnDown => ("Turn Master down by just enough for it all to fit", ""),
        HearAll => ("Put back every track that's been silenced", ""),
        Solo(_) => ("Solo: hear only this track", "S"),
        Arm(_) => {
            ("Record here: this track records when you press Record, and your MIDI keyboard stays on it", "Shift+R")
        }
        Fold(_) => ("Show or hide the tracks in this group", ""),
        RemoveTrack(_) => ("Delete the track", ""),
        TrackMenu(_) => ("More for this track: copy it, colour it, have it change as the song goes, delete it", ""),
        SendPre(..) => ("Keep sending as much even when this track's turned down. Otherwise it goes down with it", ""),
        RemoveSend(..) => ("Stop sending", ""),
        LaneOn(..) => ("Follow these points, or ignore them", ""),
        ClearLane(..) => ("Remove every point", ""),
        HideLane(..) => ("Hide the lane. Its points still play", ""),
        DeviceOn(_) => ("Turn the effect on or off", ""),
        Compare(_) => ("Go back and forth between two ways of setting this, A and B", ""),
        CompareCopy(_) => ("Make the other one the same as this, to go on from here", ""),
        CompareKeep(_) => ("Keep what you hear now, and let go of the other", ""),
        MoveDevice(_, n) if *n < 0 => ("Move earlier: sound goes through effects left to right", ""),
        MoveDevice(..) => ("Move later: sound goes through effects left to right", ""),
        RemoveDevice(_) => ("Remove the effect", ""),
        PluginWindow(_) => ("Open the plugin's own window", ""),
        PresetSave(_) => ("Keep these settings as a preset", ""),
        AddModOf(_, k) if k == "Knob" => ("One knob that turns several others at once", ""),
        AddMod(_, false) => ("Moves a knob over and over, in time with the song (an LFO)", ""),
        AddMod(_, true) => ("Moves a knob each time a note plays (an envelope)", ""),
        AddModOf(..) => ("Something that moves controls by itself", ""),
        ModSelect(_) => ("Show this one, and what it moves", ""),
        ModOn(..) => ("Let it move things, or hold still", ""),
        ModRemove(..) => ("Remove it. What it moved stays put", ""),
        ModUnroute(..) => ("Stop moving this control", ""),
        ModStepCount(..) => ("One step fewer, or one more", ""),
        CloseEditor => ("Close the clip", ""),
        ClipBars(_) => ("Make the clip shorter or longer by a bar", ""),
        Quantize => ("Move notes onto the grid, to tidy the timing", ""),
        Legato => ("Stretch each note to reach the next", ""),
        CutMarked(false) => ("Take it out. What comes after stays in time with the song", "Delete"),
        CutMarked(true) => ("Take it out, and move the rest of the recording up: for speech, with no music", ""),
        LoopClip => (
            "Play this clip round and round while you work on it, and the song's own loop comes back after",
            "Shift+Space",
        ),
        LoopAlone => ("Hear only this track, or the rest with it", ""),
        ShiftSung => ("What's been sung and played goes to the new key too, no faster or slower. Drums don't", ""),
        TurnSong(true) => ("The whole song sadder and darker. Drums stay as they are", ""),
        TurnSong(false) => ("The whole song happier and brighter. Drums stay as they are", ""),
        ShiftSong(n) if *n > 0 => ("The whole song a semitone higher, to suit a voice. Drums stay as they are", ""),
        ShiftSong(_) => ("The whole song a semitone lower, to suit a voice. Drums stay as they are", ""),
        Transpose(12) => ("Up an octave", ""),
        Transpose(-12) => ("Down an octave", ""),
        Transpose(n) if *n > 0 => ("Up a semitone", ""),
        Transpose(_) => ("Down a semitone", ""),
        FitScale => ("Move wrong notes to the nearest right one in the chosen scale", ""),
        Humanize => ("Nudge timing and loudness a little, as a person would", ""),
        StepInput => ("Enter notes one at a time from a MIDI keyboard", ""),
        ClipWish => ("Write this clip's notes as Wish code", ""),
        ClipRun(false) => ("Run the code and fill the clip with what it makes", ""),
        ClipRun(true) => ("Run it again: chances fall differently", ""),
        DrumView => ("Switch between drum squares and the piano roll", ""),
        ClipColor(_) | TrackColor(..) => ("Colour", ""),
        Normalize => ("Turn the clip up until its loudest moment is as loud as it can go", ""),
        SliceTransients => ("Cut the clip wherever a sound starts", ""),
        SliceEvery(_) => ("Cut the clip on every beat", ""),
        ClipReverse => ("Play it backwards", ""),
        OtherChords => ("Others that go with the song, in place of the chord whose note you've clicked", ""),
        HowHard => ("How hard each note's played", ""),
        FindRecording => ("The recording, to fade, stretch or turn round", ""),
        NotesMenu => {
            ("Tidy, move, strum, turn into chords, or ask for an idea: the notes you've chosen, or all of them", "")
        }
        ClipWarp => ("Stretch the recording to follow the song's tempo (warp)", ""),
        FindBeats => ("Hear where its beats are, even if it speeds up or slows down, and put them on the song's", ""),
        FollowClip => ("Leave the recording as it is, and make the song's tempo follow it", ""),
        UseTake(_) => ("Hear this one. The others are kept", ""),
        CompTake(_) => ("Take just this stretch from it, and leave the rest as it is", ""),
        AddTempo => ("Change the speed from here on: where the playhead is, the line across the tracks", ""),
        TempoSmooth(_) => ("Get there little by little from the tempo before, not all at once", ""),
        RemoveTempo(_) => ("Remove the tempo change", ""),
        AddMeter => {
            ("Change how many beats are in a bar from here on: where the playhead is, the line across the tracks", "")
        }
        RemoveMeter(_) => ("Remove the time signature change", ""),
        AddMarker(_) => ("Name this moment, such as Verse or Drop. On Stage, each one is a button", ""),
        RemoveMarker(_) => ("Take this name off. The music stays", ""),
        Seek(_) => ("Go there", ""),
        Launch(_) => ("Play from here. If it's playing already, it comes here when the bar's done", ""),
        SnapshotTake => ("Remember every fader, pan and mute as they are now", ""),
        SnapshotRecall(_) => ("Put the mix back to this one", ""),
        SnapshotLaunch(_) => ("Have the mix like this. If it's playing, it changes when the bar's done", ""),
        SnapshotRemove(_) => ("Forget this mix", ""),
        ScriptRun => ("Run the script. Running it again swaps loops over in time", ""),
        ScriptStop => ("Stop the script's loops", ""),
        Suggest(_) => ("Hear what this sounds like before you choose it", ""),
        CodeLine(..) => ("Go to the line that's gone wrong", ""),
        ScriptBake => ("Make all that the loops play into clips of your own", ""),
        OpenLoops(_) => ("Show what the script plays here. Change a note, and the part is yours", ""),
        GiveBack(_) => ("Have the script play this track again. The changes you made to its part go", ""),
        SaveWish(_) => ("Save this script as a file", ""),
        UseScript(_) => ("Copy it into the Wish tab, ready to run", ""),
        Lesson(_) => ("Open it in the Wish tab and run it", ""),
        ScanPlugins | BrowseScan => ("Look again for what's on this computer", ""),
        BrowseShelf(s) if s == "All" => ("Show everything", ""),
        BrowseShelf(_) => ("Show only these", ""),
        TogglePiano => ("Play notes with your computer's keyboard: the letters become a piano", ""),
        Piano(super::piano::Press::Octave(-1)) => ("An octave lower", ""),
        Piano(super::piano::Press::Octave(_)) => ("An octave higher", ""),
        Tap => ("Tap this in time with the music to set the tempo", ""),
        ReadyMade(_) => ("A beat or a tune that suits this track, as notes you can change", ""),
        UsePattern(_) => ("Put it in the song at the playhead, as notes you can change", ""),
        BrowseGroup(_) => ("Only sounds of this kind", ""),
        Hear(None) => ("Stop", ""),
        Hear(Some(_)) => ("Hear it without adding it. Then Up and Down play the ones above and below", ""),
        AddSample(_) => ("Put it on an audio track at the playhead", ""),
        UseInstrument(_, true) => ("Add a new track that plays it", ""),
        UseInstrument(_, false) => ("Play the selected track with it", ""),
        AddPlugin(_, true) => ("Add a new track that plays it", ""),
        AddPlugin(_, false) => {
            ("Put it on the chosen track: an instrument is what it plays, an effect changes its sound", "")
        }
        AddDevice(..) => ("Add it to the selected track", ""),
        SetView(View::Clips) => ("Clips: a grid of them to start and stop as you like", ""),
        GridPress(_) => ("Start this clip", ""),
        GridStop(None) => ("Every track stops, in time", ""),
        GridStop(Some(_)) => ("Stop this track, in time", ""),
        GridSong => ("Every track goes back to playing the timeline", ""),
        GridFromSong => ("Copy the clips on the timeline into the grid: a row for each part of the song", ""),
        KeepPlayed => ("Make a clip of what you just played on a keyboard, even though you weren't recording", ""),
        Launching(..) => ("Press to change", ""),
        AddLayer(_) => ("Add another sound that plays the same notes: thicker, or split across the keys", ""),
        SplitOut(_, None) => ("A track for each of its outputs, to mix them apart", ""),
        SplitOut(..) => ("A track of its own for this output", ""),
        PlayMade(_) => ("A new track that plays the notes this plugin makes", ""),
        Hears(_, None) => ("Stop playing along: it becomes a track of its own", ""),
        Hears(..) => ("Which notes this layer plays, and how far up or down it moves them", ""),
        NoteFx(..) => ("Change what it does to the notes, or turn it off and on", ""),
        RemoveNoteFx(..) => ("Take this note effect off", ""),
        AddNoteFx(_, d) => (d.words(), ""),
        ClipLoop => ("Make it repeat along the song: then drag its right edge, for as long as you like", "Shift+L"),
        BluetoothLook(true) => ("Look for MIDI keyboards and controllers over Bluetooth", ""),
        BluetoothLook(false) => ("Stop looking for Bluetooth keyboards", ""),
        BluetoothJoin(_) => ("Play from this one, now and next time", ""),
        BluetoothLeave => ("Let go of the Bluetooth keyboard, and don't connect to it next time", ""),
        MenuDo(v) => return v.first().and_then(about),
        MoveTrack(_, -1) => ("Above the track over it", ""),
        MoveTrack(..) => ("Below the track under it", ""),
        Side(_, 0) => ("The crossfader leaves it alone", ""),
        Side(..) => ("Put it on this end: slide between the two sides in Clips and the Mixer", ""),
        FindLost => ("Prismo looks through it, and the folders in it, by name", ""),
        WishFile(_) | WishOpen => ("Open a .wish file here", ""),
        MakeLibrary => ("Prismo plays and records them itself: nothing's downloaded", ""),
        StopLibrary => ("Keep what's made so far; the rest can be made later", ""),
        LibraryLook | LibraryMade(_) => ("", ""),
        Seen(_) | Look | RoundTo(_) | Answered(..) | Reader(_) | ReaderReady | Scale(_) | Front(_) => ("", ""),
        SplashNext(_) | SplashSkip => ("", ""),
        SplitChosen | SplitParts(_) => ("Take the recording apart, onto four tracks", ""),
        PartsMade(..) | PartsStop => ("Stop taking it apart", ""),
        FilmPick | FilmFile(_) => ("Bring in a film, to make music to its picture", ""),
        FilmBig => ("Change how much room the film has", ""),
        FilmWindow => ("The film in a window to itself, for another screen", ""),
        FilmHere => ("Have the film begin where the playhead is", ""),
        FilmBring => ("Put the film's own sound on a track", ""),
        FilmSave => ("Write the film again with your music for its sound", ""),
        FilmGone => ("Take the film out of the project. The file stays where it is", ""),
        FilmOpened(..) | FilmLook | FilmSound(..) | FilmSaved(_) => ("", ""),
        CameRead => ("Put this away", ""),
        LostLater => ("The song opens as it is: those are silent. Opening it again brings this back", ""),
        Alike(what) => match what {
            AlikeDo::To(Of::File(_)) => ("List the sounds that sound most like this one, whatever they're called", ""),
            AlikeDo::To(_) => ("List your sounds that sound most like it, to try in its place", ""),
            AlikeDo::Hear => ("Hear the one they're like, to compare", ""),
            AlikeDo::Back => ("List every sound again", ""),
            AlikeDo::Stop => ("Choose from those that have been listened to. The rest can be another time", ""),
            AlikeDo::Use(_, false) => ("Put it where the other one is, just as loud. Then try another", ""),
            AlikeDo::Use(_, true) => ("The same, everywhere the song plays that one from the same place in it", ""),
            AlikeDo::Known(..) | AlikeDo::Listened | AlikeDo::Ready(..) => ("", ""),
        },
        Star(_) => ("Keep it on the Starred shelf, or take it off", ""),
        StarTag(_) => ("Show only these", ""),
        AddFolder => ("Any folder of sounds, however big. The files stay where they are", ""),
        DropFolder(_) => ("Prismo stops looking there. The files aren't touched", ""),
        SampleFolder(_) => ("Show only what's in here", ""),
        SampleKind(_) => ("By what the file or its folder's called", ""),
        AllFx(true) => ("Every effect there is, and motion for the knobs", ""),
        AllFx(false) => ("Only the ones most songs use", ""),
        InstGroup(_) => ("Every control this sound has, in groups", ""),
        MoreTracks(true) => ("A group with one fader, or an effect several tracks share", ""),
        MoreTracks(false) => ("Only what most songs need", ""),
        MoreSetup(true) => ("Buffer, sample rate, knobs, playing in time with others and more", ""),
        MoreSetup(false) => ("Only what most people need", ""),
        Early(_, true) => ("Try it. It works, but it hasn't been tried enough yet", ""),
        Early(_, false) => ("Put it away again. Songs that have it still play it", ""),
        LetAgents(true) => ("Let programs on this computer that you've told about Prismo use the song that's open", ""),
        LetAgents(false) => ("Let nobody in, and disconnect any that are", ""),
        SendAgentsAway => ("An agent's connected to this song. Press to disconnect it", ""),
        CopyAgentLine => ("Copy it, to paste in a terminal", ""),
        UseDeck(_, true) => ("Put its pads, faders and lights to work", ""),
        UseDeck(_, false) => ("Leave it alone: it plays notes, like any keyboard", ""),
        MidiRefresh | MidiLook => ("Look again for MIDI keyboards and controllers", ""),
        Learn => ("Tie a knob on your controller to one on screen: press this, move one, then the other", ""),
        RemoveMapping(_) => ("Untie it", ""),
        Mpe(_) => ("For keyboards that sense each finger (Seaboard, LinnStrument, Osmose)", ""),
        Sandbox(_) => ("Run plugins apart from Prismo, so one that crashes can't take your song with it", ""),
        Size(_) => ("How big the words and buttons are", ""),
        Paper(_) => ("Light or dark", ""),
        TestSound => {
            ("Three notes, to hear whether sound comes out, and where. The song's mutes and faders don't touch it", "")
        }
        AudioLook => ("Look again for sound cards", ""),
        Earlier => ("Show what was done before these", ""),
        AskCompress(true) => ("Make the song's file smaller: choose how much of its history to let go of", ""),
        AskCompress(false) => ("Leave the history as it is", ""),
        Compress(_) => ("Let go of the rest. This can't be undone once you've saved", ""),
        BackToVersion(_) => ("Have the song as it was then. Undo brings back what you have now", ""),
        UndoTo(_) => ("Go back to before this", ""),
        RedoTo(_) => ("Go forward to after this", ""),
        New => ("A new project", ""),
        Open => ("Open a project, a Wish script or an Ableton Live set", ""),
        OpenPath(_) => ("Open it", ""),
        RestoreAutosave => ("Open the song as it was, from the copy Prismo keeps as you work", ""),
        ShowHome => ("The start screen: new projects and recent ones", ""),
        HomeClose => ("Close this screen", ""),
        Freeze(_) => ("Turn the track into audio, to spare the computer", ""),
        EndEarlier(_) => ("Silent from that bar on. What comes before stays as it is", ""),
        NameSong => ("The project's name, to type another", ""),
        ComeInLater(_) => ("Quiet until that bar. What comes after stays where it is", ""),
        DuplicateTrack(_) => ("A copy of the track, clips, effects and all", ""),
        CreateClip { .. } => ("An empty clip to fill with notes", ""),
        _ => return None,
    })
}

/// A control's name as it's shown: whole words for what's shorthand underneath. (What's searched
/// for elsewhere, as Q is, is in what it says about itself.)
pub fn plain(label: &str) -> &str {
    match label {
        "Time L" => "Time left",
        "Time R" => "Time right",
        "Freq" => "Frequency",
        "Freq 1" => "Frequency 1",
        "Freq 2" => "Frequency 2",
        "Q" => "Narrowness",
        "Curve A" => "Attack curve",
        "Curve d" => "Decay curve",
        "Curve r" => "Release curve",
        "Keytrack" | "Key" => "Key tracking",
        "Wet Low cut" => "Trim lows",
        "Wet High cut" => "Trim highs",
        "Q 1" => "Narrow 1",
        "Q 2" => "Narrow 2",
        _ => label,
    }
}

/// And one of its choices.
pub fn plain_choice(label: &str, c: &str) -> String {
    match (label, c) {
        // What part of the sound an effect is on.
        ("Place", "Main") => return "Everything".into(),
        ("Place", "Low") => return "The lows".into(),
        ("Place", "Mid") => return "The middle".into(),
        ("Place", "High") => return "The highs".into(),
        ("Place", "M") => return "The centre".into(),
        ("Place", "S") => return "The sides".into(),
        ("Route", "F1") => return "Filter 1".into(),
        ("Route", "F2") => return "Filter 2".into(),
        ("Route", "Direct") => return "No filter".into(),
        ("Route", "None") => return "Buses only".into(),
        ("Route", "Serial") => return "In a row".into(),
        ("Round robin", "Random, never twice") => return "No repeats".into(),
        ("Warp source", "A" | "B" | "C") => return format!("Osc. {c}"),
        ("Warp source", "F1") => return "Filter 1".into(),
        ("Warp source", "F2") => return "Filter 2".into(),
        ("Follow", "Osc A") => return "Osc. A".into(),
        _ => {}
    }
    // As the studio has them; the same words are other things elsewhere.
    let filter = match c {
        _ if !["Type", "Filter"].contains(&label) => "",
        "Low" | "Low 12" | "Low pass 12" => "Keep lows",
        "Low 24" | "Low pass 24" => "Just lows",
        "Low 6" => "Soft lows",
        "Low 18" => "Firm lows",
        "High" | "High 12" | "High pass 12" => "Keep highs",
        "High 24" => "Just highs",
        "Band" | "Band pass" => "Keep mid",
        "Band 24" => "Just mid",
        "Notch" => "Hollow",
        _ => "",
    };
    if !filter.is_empty() {
        return filter.into();
    }
    // A length of note: dotted, it's half as long again, and a triplet's three in the time of two.
    let whole = |n: &str| n.starts_with("1/") && n[2..].chars().all(|c| c.is_ascii_digit());
    match (c.strip_suffix('D').filter(|n| whole(n)), c.strip_suffix('T').filter(|n| whole(n))) {
        (Some(n), _) => format!("{n} dotted"),
        (_, Some(n)) => format!("{n} triplet"),
        _ => c.into(),
    }
}

/// A group of a synth's controls, as it's shown: what an effect in it is.
pub fn plain_group(inst: &crate::model::Instrument, g: &str) -> String {
    match g {
        "Modulation" => "What moves what".into(),
        "Global" => "Overall".into(),
        _ => match g.strip_prefix("Effect ").and_then(|n| n.parse().ok()) {
            Some(n) => match crate::devices::inside(inst, n) {
                Some(d) => format!("{g}: {}", d.name),
                None => format!("{g} (off)"),
            },
            None => g.into(),
        },
    }
}

/// What moves something in a synth, or is moved, as it's shown. None: there's nothing there to move.
pub fn plain_move(inst: &crate::model::Instrument, c: &str) -> Option<String> {
    if let Some((n, what)) = c.strip_prefix("FX ").and_then(|r| r.split_once(' ')) {
        let d = crate::devices::inside(inst, n.parse().ok()?)?;
        let k = "abcdefgh".find(&what.to_lowercase()).filter(|_| what.len() == 1);
        let knob = match k {
            Some(k) => plain(&d.params.get(k + 1).filter(|p| !p.hidden)?.label).to_lowercase(),
            None => what.to_lowercase(),
        };
        return Some(format!("{} {knob} (effect {n})", d.name));
    }
    let (head, tail) = c.split_once(' ').unwrap_or((c, ""));
    let tail = tail.to_lowercase();
    Some(match (head, c) {
        ("A" | "B" | "C", _) => format!("Oscillator {head} {tail}"),
        ("F1", _) => format!("Filter 1 {tail}"),
        ("F2", _) => format!("Filter 2 {tail}"),
        (_, "Env 1") => "Volume envelope".into(),
        ("Env", _) => format!("Envelope {tail}"),
        ("Amp", "Amp") => "Volume".into(),
        ("Amp", _) => format!("Volume {tail}"),
        (_, "Velocity") => "How hard it's played".into(),
        (_, "Key") => "How high it's played".into(),
        (_, "Note random") => "Chance, for each note".into(),
        (_, "Note random 2") => "Chance, another".into(),
        (_, "Alternate") => "Every other note".into(),
        (_, "One") => "Always".into(),
        _ => c.into(),
    })
}

/// One of a list, by where it is there, as it's shown.
#[derive(Clone)]
pub struct Nth(pub usize, pub String);
impl PartialEq for Nth {
    fn eq(&self, o: &Nth) -> bool {
        self.0 == o.0
    }
}
impl std::fmt::Display for Nth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// How wide the words of a choice can be, beside its arrow.
#[cfg(test)]
const WORDS_W: f32 = super::widgets::KNOB_W - 16.0;

/// Whether a control has a choice too long for its box at the usual size.
pub fn small_words(p: &crate::params::ParamSpec) -> bool {
    p.choices.iter().any(|c| plain_choice(&p.label, c).chars().count() > 8)
}

/// A choice in a list, worded plainly: whose it is, and which.
#[derive(Clone, PartialEq)]
pub struct Said(pub String, pub String);
impl std::fmt::Display for Said {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&plain_choice(&self.0, &self.1))
    }
}

/// What a control does. One inside an instrument is explained by where it is, for there the same word
/// can mean another thing.
pub fn explains(p: &crate::params::ParamSpec) -> Option<&'static str> {
    (!p.about.is_empty()).then_some(p.about).or_else(|| inner(&p.group, &p.label)).or_else(|| control(&p.label))
}

/// The controls of the synth's, the sampler's and the drum kit's own pages.
fn inner(group: &str, label: &str) -> Option<&'static str> {
    let osc = group.starts_with("Oscillator ");
    let env = group.starts_with("Envelope ") || group == "Volume envelope" || group == "Amp";
    let lfo = group.starts_with("LFO ");
    let filter = group.starts_with("Filter ");
    Some(match label {
        "Attack" if env => "How long it takes to rise to full, once a note's played",
        "Decay" if env => "How long it takes to fall from there to where it's held",
        "Sustain" if env => "Where it stays for as long as the note's held",
        "Release" if env => "How long it takes to fall away, once the note's let go",
        "Hold" if env || group == "Global" => "How long it stays at full before it starts to fall",
        "Attack curve" | "Curve A" => "The shape of the rise. Up is quick at first, down is slow at first",
        "Decay curve" | "Curve d" => "The shape of the fall to where it's held. Up drops at once, down lingers",
        "Release curve" | "Curve r" => "The shape of the last fall. Up drops at once, down lingers",
        "Rate" if lfo => "How fast it goes round, when Sync is off",
        "Fast" if lfo => {
            "Goes round 25 times as fast as its Rate says, up to a tone. Not when it's in time with the song"
        }
        "Sync" if lfo => "Goes round in time with the song, once in this long. Off to set the rate yourself",
        "Shape" if lfo => "The path it follows as it goes round",
        "Mode" if lfo => "Free runs all the time, Note starts over with each note, Once goes round a single time",
        "Phase" if lfo => "Where on its way round it starts",
        "Rise" if lfo => "How long after a note starts it takes to come in fully",
        "Smooth" if lfo => "Rounds off its corners and jumps",
        "Type" if osc => "Where its sound comes from: a wavetable, a recording, grains of one, or its spectrum",
        "Type" if group == "Noise" => "Plain noise, or a recording",
        "Morph" => {
            "How far its waves have turned into its second table's, if it has one. The Studio's Wave page gives it one"
        }
        "Position" => "Which of its waves is heard, or where in the recording",
        "Warp" => "How far the wave's bent, in the way Warp mode says. For grains, how long each one is",
        "Warp mode" => "The way the wave's bent out of shape by Warp",
        "Warp 2" => "A second bend, on top of the first. For grains, how many there are",
        "Warp 2 mode" => "The way it's bent by Warp 2",
        "Warp source" => "Which sound does the bending, for the kinds that take another: FM, AM and Ring",
        "Octave" => "Up or down by whole octaves",
        "Semitones" => "Up or down a key at a time",
        "Fine" => "Up or down by hundredths of a key",
        "Unison" => "How many copies of it play at once: more is thicker",
        "Blend" => "How loud the copies are beside the one in the middle. For grains, how scattered they are",
        "Stack" => "The copies are close together in pitch, or play a chord",
        "Spread" if osc => "How the copies sit between the furthest two: evenly, or crowded to the middle",
        "Spread" if filter => "Moves the filter lower on the left and higher on the right, for a wider sound",
        "Phase" => "Where in its wave a note starts",
        "Random" => "How much where it starts changes from note to note. At nothing, every note starts the same",
        "Route" if group == "Global" => "One filter into the other, or the two side by side",
        "Route" => "Which filter it goes through, if any",
        "Balance" => "With the filters side by side, how much goes to each: left is all Filter 1, right all Filter 2",
        "Start" | "Start offset" => "How far into the recording a note starts",
        "Start random" => "How much where a note starts changes from one to the next",
        "Loop" => "Goes round part of the recording for as long as a note's held. Bounce goes there and back",
        "Loop start" => "Where the part that goes round begins",
        "Loop end" => "Where the part that goes round ends",
        "Keytrack" => "On, higher keys play higher. Off, every key plays the same pitch",
        "Key" | "Key tracking" => "How much the filter opens for higher keys, so they're as bright as low ones",
        "Key low" => "The lowest key it plays on",
        "Key high" => "The highest key it plays on",
        "Scan" => "Moves on through the recording by itself: this fast, or backwards",
        "To bus 1" | "To bus 2" => "How much of it goes straight to that bus, for the effects placed there",
        "To main" => "How much of the filter's sound goes on to the effects",
        "Follow" => "Its pitch goes by Oscillator A's octave and semitones, or by the key alone",
        "Color" => "Dark to the left, bright to the right",
        "Pitch" if group == "Noise" => "On, a recording plays higher on higher keys",
        "Variation" => "What it does depends on the filter: which vowel for Formant, how dull the ringing is for Comb",
        "Drive" if filter => "Pushes the sound into the filter, for warmth and then grit",
        "Bus 1 send" | "Bus 2 send" => {
            "How much of the whole sound goes to that bus as well, for the effects placed there"
        }
        "Main" => "How much of the sound goes to the main effects itself, beside what goes by the buses",
        "Bus return" => "Whether the buses come back after the main effects, or go through them too",
        "Rack drive" => {
            "Pushes the sound harder into the effects, no louder overall: compressors and distortion do more"
        }
        "Split low" => "Where the lows end, for effects placed on only the lows, middle or highs",
        "Split high" => "Where the highs begin, for effects placed on only the lows, middle or highs",
        "Split slope" => "How sharply the lows, middle and highs are cut apart",
        "Drift" => "Lets the pitch wander a little, as old synths do when they warm up",
        "Rise time" => "How long Rise takes, for what it moves under What moves what",
        "Rise sync" => "Has Rise take this long in the song's time. Off to set it with Rise time",
        "Fall time" => "How long Fall takes after a note's let go, for what it moves under What moves what",
        "Play mode" => {
            "Poly plays chords. Mono plays one note at a time. Legato is Mono, and joined notes don't start afresh"
        }
        "Place" => "Which part of the sound this effect is on",
        "Low cut" if group.starts_with("Effect ") => "Takes away what's below this as it leaves the effect",
        "High cut" if group.starts_with("Effect ") => "Takes away what's above this as it leaves the effect",
        "Wet Low cut" => "Takes the lows out of what the effect adds, and leaves the sound itself alone",
        "Wet High cut" => "Takes the highs out of what the effect adds, and leaves the sound itself alone",
        "Quality" => {
            "How carefully it changes a recording's pitch. High sounds better, Draft is easier on the computer"
        }
        "Round robin" => "With several recordings of a note, whether they take turns or come at random",
        "Filter envelope" => "How far each note opens the filter as it starts, or closes it",
        "Filter attack" => "How long the filter takes to get there",
        "Filter decay" => "How long it takes to come back to where it's held",
        "Filter sustain" => "How much of that stays while a note's held",
        "Filter release" => "How long it takes to go back once a note's let go",
        "Velocity to level" => "How much harder playing is louder",
        "Velocity to start" => "How much harder playing starts further into the recording",
        "Velocity to cutoff" => "How much harder playing is brighter",
        "Choke group" => "Drums in the same group cut each other short, as a closed hat does an open one. 0 is none",
        "Snap" => "The click at the start of the hit",
        "Mute" => "Silences this drum",
        "Solo" => "Silences all the other drums",
        _ if label.starts_with("Macro ") => {
            "Moves whatever it's set to under What moves what: one knob for several things at once"
        }
        _ => return None,
    })
}

/// Whether a control does anything here. (The kit has a player of patterns of its own, and sends to go
/// with it, which are for programs that have none.)
pub fn does_something(inst: &crate::model::Instrument, id: &str) -> bool {
    let kit = matches!(inst, crate::model::Instrument::Kit { .. });
    let idle = ["tempo", "swing", "steps_per_beat"].contains(&id) || id.ends_with(".send_a") || id.ends_with(".send_b");
    !(kit && idle)
}

/// What a control does, from its name: the same words mean the same thing on every effect.
pub fn control(label: &str) -> Option<&'static str> {
    Some(match label {
        "Brightness" => "How bright or dark it sounds",
        "Cutoff" | "Freq" | "Freq 1" | "Freq 2" => "The pitch at which the filter begins to work",
        "Resonance" => "A ringing peak at the filter's edge",
        "Filter" => "What to take away: a low filter keeps the lows, a high one keeps the highs",
        "Fade in" => "How long a note takes to reach full strength. Low for plucks, high for pads",
        "Fade out" => "How long a note takes to die away. Low stops it short, high lets it ring on",
        "Attack" => "How quickly it reacts",
        "Release" => "How long it takes to let go",
        "Decay" => "How long it takes to die away",
        "Sustain" => "How strong it stays while a note is held",
        "Hold" => "How long it stays before letting go",
        "Voices" | "Unison" => "Copies of the sound played at once: more is thicker",
        "Detune" => "How far apart in pitch the copies are: a little is warm, a lot is wild",
        "Width" | "Stereo" => "How far it spreads between left and right",
        "Glide" => "How long the pitch takes to slide from note to note",
        "Loudness" | "Volume" | "Level" | "Gain" | "Output" => "How loud",
        "Touch" => "How much playing harder makes it louder",
        "Tune" => "Up or down in pitch",
        "Mix" => "How much of the effect you hear, against the sound without it",
        "Size" => "How big the space is",
        "Damping" | "Low damping" => "How quickly the walls soak up the sound",
        "Pre-delay" => "A gap before the room answers, which keeps the sound itself clear",
        "Time L" => "Time between echoes on the left, when In time is off",
        "Time R" => "Time between echoes on the right. With In time on, how the right differs from the left",
        "In time" => "Echoes in time with the song, a note apart. Off to set the times yourself",
        "Stages" => "How many hollows the swirl has",
        "Flip" => "Turns the wave upside down, for when two microphones cancel each other out",
        "Shift" => "How far every pitch moves, up or down",
        "Bloom" => "How slowly the room fills",
        "Upward" => "How much the quiet parts are brought up",
        "Feedback" => "How many times it repeats. Near the top it goes on for ever",
        "Tone" => "Darker or brighter",
        "Rate" => "How fast it moves",
        "Depth" => "How far it moves",
        "Drive" => "How hard it's pushed: from warm to broken",
        "Threshold" => "It acts on sound louder than this",
        "Ratio" => "How firmly it holds the loud parts down",
        "Knee" => "How gently it starts to act",
        "Makeup" => "Turns the result back up",
        "Ceiling" => "Nothing gets louder than this",
        "Range" => "How far it turns the quiet parts down",
        "Every" => "How often it comes round",
        "Moves" => "The sound from side to side, or its loudness up and down",
        "Piece" => "How much of the beat is repeated",
        "Lasts" => "How long it goes on repeating. It ends where the next bar begins",
        "Chance" => "How likely it is each time. All the way up, it always does",
        "Dies away" => "How much quieter each repeat is than the last",
        "Now" => "Repeats for as long as it's on",
        "Echo every" => "The time from one echo to the next, in the song's own time",
        "Wobble" => "How unsteady the tape is",
        "Age" => "How worn the tape is: darker and rougher",
        "Out by" => "The outputs of your sound card the box is plugged into",
        "Back in by" => "The inputs its sound comes back to",
        "Send" => "How loud the sound goes out to the box",
        "Return" => "How loud it comes back",
        "Delay" => "How long it takes to go out and back. Line it up finds it",
        "Split into" => "Copies of the whole sound, or its lows and highs apart",
        "Low split" => "Where the lows end",
        "High split" => "Where the highs begin",
        "Loop is" => "How long the next loop will be. This one stays as it is",
        "Loop level" => "How loud the loop is under what you play",
        "Key" => "The song's home note",
        "Scale" => "The notes it's allowed. All notes if you don't know",
        "Slide" => "How long it takes to reach the right note. At nothing it sounds like a robot",
        "Up or down" => "Moves the whole voice up or down",
        "Robot note" => "What it sings when it isn't given a synth to sing with",
        "Robot chord" => "One note or a chord",
        "Clearness" => "How easy the words are to make out",
        "Breath" => "The hiss in s and t, so words can be understood",
        "Smear" => "How long each sound hangs on",
        "Speaker" => "The box it's played through and recorded from",
        "Swing" => "Delays every other step, for a loose feel",
        "Pan" => "Left or right",
        "Low cut" => "Takes away the rumble below this",
        "Trim lows" => "Takes the rumble below this out of the effect, not the sound itself",
        "High cut" => "Takes away the hiss above this",
        "Trim highs" => "Takes the hiss above this out of the effect, not the sound itself",
        "Mono below" => "Puts the bass in the middle, where it's strongest",
        "Q" | "Q 1" | "Q 2" => "How narrow a stretch of sound it touches",
        "A4" => "What the A above middle C is tuned to. Leave it at 440 unless the others you play with don't",
        "Amount" => "How much it does. At nothing, the sound's as it was",
        "Amp" => "Which amplifier: clean, rough round the edges, or roaring",
        "Bass" => "Turn the lows up or down",
        "Middle" => "Turn the middle up or down: voices and guitars are mostly here",
        "Treble" => "Turn the highs up or down",
        "Low" | "Mid" | "High" => "How loud this third of the sound is: the lows, the middle or the highs",
        "Bias" => "Bends one side of the wave more than the other, for a warmer or a more broken sound",
        "Filter is" => "Whether the filter works before the grit or after it",
        "Mode" => "Which kind of it: each sounds different, so try them",
        "Type" => "Which part it lets through: the lows, a band in the middle, the highs, or all but a band",
        "Shape" => "The shape it follows. Try them and listen",
        "Gain 1" | "Gain 2" => "Turn this part of the sound up or down",
        "Centre" => "The pitch it sweeps around",
        "Length" => "How long it goes on for",
        "Kick" | "Snare" | "Clap" | "Rim" | "Closed hat" | "Open hat" | "Pedal hat" | "Low tom" | "Mid tom"
        | "High tom" | "Crash" | "Ride" | "Cowbell" | "Shaker" | "Boom" | "Snare 2" => "How loud this drum is",
        "Part 1" | "Part 2" | "Part 3" | "Part 4" => "How loud what goes through this part is",
        "What it is" => "What's being played: a string, a bar, a bell or a bowl",
        "Ring" => "How long it sounds after it's struck",
        "Hardness" => "What it's struck with: soft like felt, or hard like metal",
        "Where" => "Where along it it's struck. Near the end is thin and bright, the middle round and hollow",
        "Bow" => "Keeps it sounding while a key's held, as a bow does a string",
        "Growl" => "Makes it bark when it's played hard",
        "Hollow" => "How much of a hollow body is round it, like a guitar's",
        "Stiffness" => "Makes it more like metal: its tones drift out of tune with each other",
        "Metal" => "How bright and clangy it is",
        "Colour" => "Which tones make it up. Whole numbers are musical, those between are like bells",
        "Settle" => "How long it takes to die down to where it holds",
        "How long" => "How long it takes to go round once, in beats",
        "Starts at" => "How far round it is when the song starts",
        "Rises in" => "How quickly it goes up when the sound gets louder",
        "Falls in" => "How quickly it comes down again",
        "Strength" => "How much a quiet sound moves it",
        "Octave" => "Higher or lower, eight notes at a time",
        "Chorus" => "How much of the synth's own chorus there is, if it has one",
        "Reverb" => "How much of the synth's own reverb there is, if it has one",
        "Right says" => {
            "What goes out on the right: on while a key's held, a tick as it's struck, how hard, or a shape"
        }
        "Held is" => "How many volts mean on. Five suits most modulars",
        "Card gives" => "The most volts your sound card puts out. Turn it till octaves are in tune",
        _ => return None,
    })
}

/// The effects by what they're for: a heading, then each one's kind and what it does.
pub const EFFECTS: &[(&str, &[(&str, &str)])] = &[
    (
        "Space",
        &[
            ("reverb", "A room around the sound"),
            ("hall", "A bigger, longer room"),
            ("delay", "Echoes"),
            ("tape", "Echoes from an old tape machine: warm, and a little unsteady"),
            ("convolve", "A copy of a real space"),
        ],
    ),
    (
        "Movement",
        &[
            ("chorus", "Thick and shimmering, as if several played at once"),
            ("flanger", "A sweeping whoosh"),
            ("phaser", "A slow, hollow swirl"),
            ("autopan", "Swings from side to side, or swells and falls, in time"),
            ("dimension", "Wider, without the wobble"),
            ("freqshift", "Shifts every pitch by the same amount: metallic and strange"),
        ],
    ),
    (
        "Tone",
        &[
            ("eq4", "Turn bass, middle and treble up or down"),
            ("eq", "A quick equalizer with two bands"),
            ("filter", "Take away the highs or the lows"),
            ("distortion", "Grit, from a little warmth to fuzz"),
            ("amp", "A guitar amp and its speaker"),
        ],
    ),
    (
        "Voice",
        &[
            ("intune", "Puts a voice in tune, gently or like a robot"),
            ("vocoder", "Makes a synth speak with your voice"),
        ],
    ),
    (
        "Playing",
        &[
            ("repeat", "Stutters: a bit of the beat over and over"),
            ("looper", "Record a loop as you play, then play over it"),
            ("outside", "A pedal or a rack box of your own, by your sound card's other outputs and inputs"),
            ("split", "Treat copies of the sound, or its lows and highs, each their own way, and blend them"),
        ],
    ),
    (
        "Level",
        &[
            ("compressor", "Evens out the loud and the quiet"),
            ("comp", "A gentle compressor that holds a mix together"),
            ("multiband", "Compresses lows, middles and highs apart: big and bright"),
            ("limiter", "Louder, but never over the top. For the end of the chain"),
            ("gate", "Silence between the notes"),
            ("utility", "Volume, width and pan"),
        ],
    ),
    (
        "Look",
        &[
            ("tuner", "Shows the note being played"),
            ("spectrum", "Shows the lows to the highs"),
            ("loudness", "Shows how loud it is"),
        ],
    ),
];

/// A widget with a tooltip.
pub fn tip<'a>(
    what: impl Into<Element<'a, Message>>,
    words: impl Into<String>,
    key: &str,
    at: tooltip::Position,
) -> Element<'a, Message> {
    let key = keys(key);
    // Words of more than a line would have it all, and push the keys out of the box.
    let beside = if key.is_empty() { 0.0 } else { key.chars().count() as f32 * 6.8 + 8.0 };
    let words = container(text(words.into()).size(12).font(SANS).color(TEXT())).max_width(302.0 - beside);
    let mut say = row![words].spacing(8).align_y(Alignment::Center);
    if !key.is_empty() {
        say = say.push(text(key).size(11).font(MONO).color(AMBER()));
    }
    let bubble = container(say).padding([5, 9]).max_width(320).style(|_: &Theme| container::Style {
        background: Some(iced::Background::Color(ink(iced::color!(0x1a1e29)))),
        border: iced::Border { color: ink(iced::color!(0x343a4c)), width: 1.0, radius: 6.0.into() },
        ..Default::default()
    });
    super::bubble::bubble(what, bubble, at)
}

/// Whether a button for this stays on or off, and isn't only pressed.
pub fn stays(m: &Message) -> bool {
    use Message::*;
    matches!(
        m,
        Mute(_)
            | Solo(_)
            | Arm(_)
            | ToggleLoop
            | ToggleMetronome
            | TogglePunch
            | TogglePiano
            | AutoWrite
            | Record
            | TogglePlay
            | SetTab(_)
            | SetView(_)
            | TogglePanel
            | ClipWarp
            | ClipReverse
            | LaneOn(..)
            | DeviceOn(_)
            | StepInput
            | ExportDither
            | BringPick(_)
            | BringBare(_)
            | BrowseShelf(_)
            | Font(super::fonts::FontDo::Show(_))
            | BrowseGroup(_)
            | SampleFolder(_)
            | SampleKind(_)
            | Star(_)
            | TempoSmooth(_)
            | MoreSetup(_)
            | Early(..)
            | MoreTracks(_)
    )
}

/// A button with the tooltip its message has.
pub fn explained<'a>(b: super::say::Button<'a>, m: Message, at: tooltip::Position) -> Element<'a, Message> {
    let about = tip_for(&m);
    let b = b.on_press(m);
    match about {
        Some((words, key)) => tip(b.about(words), words, key, at),
        None => b.into(),
    }
}

// ---- icons ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    Start,
    Play,
    Pause,
    Stop,
    Record,
    Loop,
    Metronome,
    Keys,
    Undo,
    Redo,
    More,
}

impl Icon {
    /// What it's called, for those who can't see it.
    pub fn name(self) -> &'static str {
        match self {
            Icon::Start => "To the start",
            Icon::Play => "Play",
            Icon::Pause => "Pause",
            Icon::Stop => "Stop",
            Icon::Record => "Record",
            Icon::Loop => "Loop",
            Icon::Metronome => "Metronome",
            Icon::Keys => "Keys",
            Icon::Undo => "Undo",
            Icon::Redo => "Redo",
            Icon::More => "More",
        }
    }
}

struct Drawn {
    icon: Icon,
    color: Color,
}

/// An icon, 14 points square.
pub fn icon<'a>(icon: Icon, color: Color) -> Element<'a, Message> {
    iced::widget::canvas(Drawn { icon, color }).width(14).height(14).into()
}

impl canvas::Program<Message> for Drawn {
    type State = ();
    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let c = self.color;
        let pt = Point::new;
        let line = Stroke::default().with_width(1.6).with_color(c).with_line_cap(canvas::LineCap::Round);
        let shape = |pts: &[(f32, f32)]| {
            Path::new(|p| {
                p.move_to(pt(pts[0].0, pts[0].1));
                for q in &pts[1..] {
                    p.line_to(pt(q.0, q.1));
                }
                p.close();
            })
        };
        // An arc with an arrowhead where it ends: undo (left) and redo (its mirror).
        let turn = |f: &mut Frame, flip: bool| {
            let x = |v: f32| if flip { 14.0 - v } else { v };
            f.stroke(
                &Path::new(|p| {
                    p.move_to(pt(x(3.0), 5.0));
                    p.line_to(pt(x(8.5), 5.0));
                    p.bezier_curve_to(pt(x(13.3), 5.0), pt(x(13.3), 12.0), pt(x(8.5), 12.0));
                    p.line_to(pt(x(5.0), 12.0));
                }),
                line,
            );
            f.fill(&shape(&[(x(1.0), 5.0), (x(5.5), 1.5), (x(5.5), 8.5)]), c);
        };
        match self.icon {
            Icon::Play => f.fill(&shape(&[(3.0, 1.5), (12.5, 7.0), (3.0, 12.5)]), c),
            Icon::Pause => {
                f.fill_rectangle(pt(3.0, 2.0), Size::new(3.0, 10.0), c);
                f.fill_rectangle(pt(8.0, 2.0), Size::new(3.0, 10.0), c);
            }
            Icon::Stop => f.fill_rectangle(pt(2.5, 2.5), Size::new(9.0, 9.0), c),
            Icon::Record => f.fill(&Path::circle(pt(7.0, 7.0), 5.0), c),
            Icon::Start => {
                f.fill_rectangle(pt(2.0, 2.0), Size::new(2.0, 10.0), c);
                f.fill(&shape(&[(12.0, 2.0), (12.0, 12.0), (4.5, 7.0)]), c);
            }
            Icon::Loop => {
                f.stroke(
                    &Path::new(|p| {
                        p.move_to(pt(1.5, 7.0));
                        p.bezier_curve_to(pt(1.5, 3.5), pt(3.0, 3.5), pt(9.0, 3.5));
                        p.move_to(pt(12.5, 7.0));
                        p.bezier_curve_to(pt(12.5, 10.5), pt(11.0, 10.5), pt(5.0, 10.5));
                    }),
                    line,
                );
                f.fill(&shape(&[(12.0, 3.5), (8.5, 0.8), (8.5, 6.2)]), c);
                f.fill(&shape(&[(2.0, 10.5), (5.5, 7.8), (5.5, 13.2)]), c);
            }
            Icon::Metronome => {
                f.stroke(&shape(&[(5.0, 1.5), (9.0, 1.5), (12.0, 12.5), (2.0, 12.5)]), line);
                f.stroke(&Path::line(pt(6.5, 9.5), pt(11.5, 3.0)), line);
            }
            Icon::Keys => {
                f.stroke(&shape(&[(1.0, 2.5), (13.0, 2.5), (13.0, 11.5), (1.0, 11.5)]), line);
                for x in [5.0, 9.0] {
                    f.stroke(&Path::line(pt(x, 2.5), pt(x, 11.5)), line);
                    f.fill_rectangle(pt(x - 1.3, 2.5), Size::new(2.6, 5.0), c);
                }
            }
            Icon::Undo => turn(&mut f, false),
            Icon::Redo => turn(&mut f, true),
            Icon::More => {
                for x in [2.5, 7.0, 11.5] {
                    f.fill(&Path::circle(pt(x, 7.0), 1.4), c);
                }
            }
        }
        vec![f.into_geometry()]
    }
}

/// A toolbar button: an icon, a word, or both.
pub fn tool<'a>(
    ic: Option<Icon>,
    word: &'static str,
    on: bool,
    accent: Color,
    m: Option<Message>,
) -> Element<'a, Message> {
    tool_as(true, ic, word, on, accent, m)
}

/// The same, which needn't explain itself.
pub fn tool_as<'a>(
    explains: bool,
    ic: Option<Icon>,
    word: &'static str,
    on: bool,
    accent: Color,
    m: Option<Message>,
) -> Element<'a, Message> {
    let mut inside = row![].spacing(6).align_y(Alignment::Center);
    if let Some(i) = ic {
        let c = if m.is_none() {
            alpha(DIM(), 0.5)
        } else if on || i == Icon::Record {
            accent
        } else {
            TEXT()
        };
        inside = inside.push(icon(i, c));
    }
    if !word.is_empty() {
        inside = inside.push(text(word).size(12).font(SANS));
    }
    let stays = m.as_ref().is_some_and(stays);
    let b = button(container(inside).center_y(16))
        .padding([5, if word.is_empty() { 8 } else { 10 }])
        .style(quiet(on, accent));
    let b = if stays || on { b.on(on) } else { b };
    let b = b.named(if word.is_empty() { ic.map_or("", Icon::name) } else { word });
    match m {
        Some(m) if explains => explained(b, m, tooltip::Position::Bottom),
        Some(m) => {
            let about = tip_for(&m).map_or("", |a| a.0);
            b.about(about).on_press(m).into()
        }
        // It can't be pressed now, but it's still called something.
        None => b.into(),
    }
}

/// A line of quiet advice where there's nothing yet, with what to do about it.
pub fn empty<'a>(title: &'static str, words: &'static str) -> Element<'a, Message> {
    column![text(title).size(15).font(SANS).color(TEXT()), text(words).size(12).font(SANS).color(DIM())]
        .spacing(4)
        .into()
}

#[cfg(test)]
mod tests {
    use crate::model::{Instrument, Synth};

    /// Every knob on every effect, and every main one of every instrument, says what it does.
    #[test]
    fn every_knob_is_explained() {
        let mut bare = std::collections::BTreeMap::<String, Vec<String>>::new();
        let mut look = |whose: &str, all: &[crate::params::ParamSpec]| {
            for p in all.iter().filter(|p| !p.label.is_empty() && super::control(&p.label).is_none()) {
                bare.entry(p.label.clone())
                    .or_default()
                    .push(format!("{whose} [{} {}..{} {:?}]", p.unit, p.min, p.max, p.choices));
            }
        };
        for d in crate::devices::all() {
            look(d.name, &d.params);
        }
        let mut insts = vec![
            Instrument::prism(None),
            Instrument::kit(),
            Instrument::sampler("Keys"),
            Instrument::gear("x"),
            Instrument::gear(crate::volts::PORTS[0]),
        ];
        insts.extend(Synth::ALL.map(|synth| Instrument::Own { synth, sound: None, values: vec![] }));
        for i in &insts {
            look(&i.label(), crate::params::main(i));
        }
        assert!(bare.is_empty(), "{} with nothing to say: {bare:#?}", bare.len());
    }
}

#[cfg(test)]
mod plainly {
    use super::*;

    /// Every control there is says what it does.
    #[test]
    fn every_control_explains_itself() {
        use crate::model::Instrument;
        let mut bare = vec![];
        for i in [Instrument::prism(None), Instrument::sampler("Keys"), Instrument::kit()] {
            for p in crate::params::instrument(&i) {
                let known = p.group == "Modulation" || crate::devices::lettered(&p.id).is_some();
                if !known && does_something(&i, &p.id) && explains(p).is_none() {
                    bare.push(format!("{} / {}", p.group, p.label));
                }
            }
        }
        assert!(bare.is_empty(), "{bare:?}");
    }

    /// No control or choice is shown in shorthand, and no two choices of one come out the same.
    #[test]
    fn whole_words() {
        let mut bad = vec![];
        let sounds = [crate::model::Instrument::prism(None), crate::model::Instrument::sampler("Keys")];
        let mains = sounds.iter().flat_map(crate::params::main);
        for p in crate::devices::all().iter().flat_map(|d| &d.params).chain(mains) {
            let l = plain(&p.label);
            if l.chars().count() == 1 || l.starts_with("Freq ") || l == "Freq" || l.ends_with(" L") || l.ends_with(" R")
            {
                bad.push(l.to_string());
            }
            let said: Vec<String> = p.choices.iter().map(|c| plain_choice(&p.label, c)).collect();
            bad.extend(said.iter().filter(|c| c.starts_with("1/") && c.ends_with(['T', 'D'])).cloned());
            let mut once = said.clone();
            once.sort();
            once.dedup();
            assert_eq!(once.len(), said.len(), "{}: {said:?}", p.label);
        }
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!(
            (plain_choice("In time", "1/16T").as_str(), plain_choice("Mode", "Diode").as_str()),
            ("1/16 triplet", "Diode")
        );
    }
}

#[cfg(test)]
mod fits {
    use super::*;
    use iced::advanced::text::{Alignment as Side, LineHeight, Paragraph as _, Shaping, Text, Wrapping};

    /// Every choice can be read in the box it's in, once it's chosen.
    #[test]
    fn choices_fit_their_boxes() {
        use crate::model::Instrument;
        type Para = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;
        for f in super::super::style::FONTS {
            iced::advanced::graphics::text::font_system().write().unwrap().load_font(f.into());
        }
        let wide = |s: &str| {
            Para::with_text(Text {
                content: s,
                bounds: Size::INFINITE,
                size: 11.0.into(),
                line_height: LineHeight::default(),
                font: SANS,
                align_x: Side::Left,
                align_y: iced::alignment::Vertical::Top,
                shaping: Shaping::Basic,
                wrapping: Wrapping::None,
            })
            .min_width()
        };
        let sounds = [Instrument::prism(None), Instrument::sampler("Keys"), Instrument::kit()];
        let theirs = sounds.iter().flat_map(|i| crate::params::instrument(i).iter().chain(crate::params::main(i)));
        let mut long = std::collections::BTreeSet::new();
        // A split has a wider one, and what does nothing has none.
        let effects = crate::devices::all().iter().filter(|d| d.kind != "split").flat_map(|d| &d.params);
        let shown = |p: &&crate::params::ParamSpec| p.group != "Modulation" && p.id != "steps_per_beat";
        for p in effects.chain(theirs).filter(shown) {
            let longest = p.choices.iter().map(|c| wide(&plain_choice(&p.label, c))).fold(0.0, f32::max);
            // As wide as that, they're drawn a size smaller.
            assert!(small_words(p) || longest <= WORDS_W, "{}: {longest}", p.label);
            for c in &p.choices {
                let said = plain_choice(&p.label, c);
                let w = wide(&said);
                if w > WORDS_W * 1.1 {
                    long.insert(format!("{}: {said} ({w:.0})", p.label));
                }
            }
        }
        assert!(long.is_empty(), "{long:#?}");
    }
}
