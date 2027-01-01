# Prismo (DAW)

A music workstation built around Prismo's engines and Wish: arrange, record,
edit, mix and export a finished song, with your own plugins, and script any of
it.

![The Timeline with the demo set](docs/timeline.png)

**Status: 0.4.0.** What's here (four of these are marked *early*: they work, but haven't been tried enough yet, so
they're off until you switch them on in Setup, More settings, Early features):

- **Six views of one set.** *Arrange* (tracks, clips, automation lanes),
  *Clips* (a grid of them to start as you like), *Studio* (where sounds are made),
  *Mixer* (a strip per track, group, return and the master), *Stage* (the parts of
  the song to jump between, an X/Y pad, level rings, a Wish prompt), *Code* (the
  song as a Wish document that builds it again). There's a start screen too, with
  templates, recent sets and the autosave.
- **Transport and time**: play, record, loop, click, count-in, punch, tempo and
  time-signature changes (tempo slides too), swing; the parts of a song named, dragged,
  played twice, moved and taken out whole, and gone to on the next bar; the whole song
  higher or lower, and what's been sung with it.
- **Arrangement**: clips that split, join, trim, duplicate, fade and
  crossfade; groups that fold; snap; takes recorded round the loop, chosen or
  comped; bars put in, taken out or repeated on every track; a group's tracks
  edited as one; automation that bends, on a track or inside a clip; a clip turned
  into audio where it is, or a whole track frozen; a loop laid out as a song, start to
  end, in one press; a clip's copies changed to match it; tracks brought in from another song, with all that's
  theirs or only their sounds.
- **Clips**: a grid to play live from, with scenes, launch timing, clips that lead to
  others, recording into squares, and performances recorded onto the timeline.
- **MIDI editing**: the song's key worked out, and its notes lit; ready-made tunes, chords
  and bass lines over the song's own chords; loose playing put in time; several clips at once; a keyboard given to a track; other tunings
  (some built in, or any Scala file); the piano roll (velocity, scales and chords, quantize,
  humanize, legato, strum, arpeggios, ornaments, ideas to start from, step input),
  a feel for each clip (Prismo's own, or taken from a clip or a recording), the drum grid (accents, flams, chance per hit),
  and clips written as Wish.
- **Audio**: recording several inputs at once (each track picks its own, or another
  track), import (WAV, FLAC, MP3, Ogg, AIFF), gain and fades,
  reverse, pitch, stretch to the tempo (its own way for drums, a voice
  or anything; moments pinned to beats; a drifting song's beats found), normalize, slicing at hits;
  beats, tunes and chords turned into notes; headphones apart from the song;
  long takes record straight to disk and stream from it.
- **Instruments**: Prism (every parameter as knobs), Prismo Kit and Prismo
  Sampler built in; strings, bars, bells, bowls and electric pianos worked out as they
  ring; four tones that bend each other any way you like (FM); any CLAP or VST3 instrument. Keep sounds of your own, and
  play any recording on the keys, or several: each finds its own note and plays the keys
  near it, soft ones and hard ones apart, or in turns. SoundFonts (.sf2, .sf3) and .sfz instruments, every
  sound in them.
- **Prismo Instruments**: harp, fiddle and hurdy-gurdy, war horns, shawms and bagpipes, organs,
  field drums and a forge, a cow, a goose and a pond of frogs, drones, and a vocoder that speaks with
  any track. A drone's layers can play recordings of yours. Their songs play on a handheld too
  (`examples/village-fair.prismo`).
- **Your gear**: play a synth or drum machine from a track over MIDI, with its knobs;
  bring its sound back in, lined up with the rest, to mix and record; send the song's beat
  to what keeps time; put a pedal or a rack box in a track's effects.
- **Playing live**: record notes or sound straight into a square of the grid, and it goes round
  in time; a crossfader, once a track's put on one end of it (its menu).
- **Your own sounds**: any folder of any size in Browse, sorted by kind; star anything, tag it, and
  find it by either.
- **Nothing lost**: sounds that have moved are looked for beside the song, then in any folder you
  choose; Save with all its sounds copies them next to it.
- **Controllers**: Launchpad X, Mini MK3, Pro MK3 and MK2, APC mini and mk2, Launchkey MK3,
  nanoKONTROL2, MPK mini, MiniLab 3 and fader boxes that speak Mackie Control work as they're
  plugged in: pads start clips and light up as they do, faders are volumes, knobs the sound.
- **Real instruments**: two pianos, harpsichord, organ, harp, sax, recorder, harmonica, mallets
  and more, and two kits of real drums, recorded note by note and carried in the program. (They're
  from the Versilian Community Sample Library, CC0; `tools/recordings.py` makes the pack.)
- **Sound over the network** (*early*) with Live and anything else that has Link Audio: they can take
  in the song or any track, and audio tracks record theirs, put back in time.
- **In time with others**: Ableton Link, coming in on their bar; or following the beat a
  drum machine or sequencer sends.
- **Studio**: make a sound with four dials and a living picture, or blend
  between four. Hold to sample; toys that play by themselves; a tape loop to layer;
  up to three waves at once, from tables drawn by hand or your own recordings (whole, as a cloud of grains, or just
  their tone), each able to turn into another; two filters; a chain of effects; any dial moved by itself, in a way
  you can draw, or as fast as sound; recordings chopped across the keys.
- **Layers**: sounds that play along with another, split by key or by how hard it's
  played; any sound on any drum.
- **Note effects**: arpeggiator, chord, scale, note length, velocity, random and pitch.
- **Effects**: the engine's fifteen rack effects as devices, a parametric EQ,
  compressor (with sidechain), limiter, gate, tuner, spectrum and loudness
  meters; CLAP and VST3 effects; presets for plugins. One with several
  outputs gets a track for each, another track can play the notes one makes, and they all know
  the tempo and where the song is.
  To play with: a looper (its loop can be kept as a clip), beat repeat, auto pan and a tape
  echo. For voices and guitars: pitch correction, a vocoder, and an amp with its speaker.
  Ready-made settings for most, whole chains of effects, and your own of either.
  A/B on each, to go back and forth between two ways of setting it.
  Side by side: copies of a sound, or its lows and highs, each through effects of their own
  and blended.
- **Knobs of your own**: one that turns several controls, each as far and whichever way you
  like; drawn over the song, turned by a controller, and saved with the sound.
- **Plugins**: CLAP, VST3 and (on macOS) Audio Unit hosting, each plugin
  inside Prismo or in a process of its own that restarts after a crash, windows embedded, state saved in the set,
  delay compensation, scanning each file in its own process (a crashing plugin
  goes on a blocked list).
- **Mixing**: sends pre and post, groups, returns, sidechains, mute, solo,
  meters and LUFS; exports brought to a loudness, and a song that's too loud said to be; automation with read, touch, latch and write, and shapes
  drawn into lanes; mix snapshots that launch like sections.
- **Modulation**: LFOs, envelopes, followers, step sequences and Wish shapes on
  any control.
- **Wish**: a script per set, live loops, a REPL, coloured code with suggestions
  as you type, controller scripts (`midi.cc(21, ...)`), five lessons in the help.
- **Sounds of its own**: 644 drum hits, basses, notes, chords, textures, effects
  and loops in fourteen styles, which Prismo plays and records itself (Browse,
  Samples; or `--library FOLDER`). Nothing's downloaded, and they're free to use
  in anything. All the loops share their notes, so any go together.
- **Without a mouse, or without seeing it**: F6 has Tab go round every control,
  Enter press it and the arrows turn it. VoiceOver, NVDA and Orca are told what
  each is called, does and is set to (through AccessKit; tried on Linux so far).
- **Taking a recording apart** (*early*): right-click one, Turn it into, Its parts, for its
  drums, bass, voice and rest on four tracks. No trained model, so it's rougher
  than those that have one, but the four add up to just what was there.
- **A film beside the timeline** (*early*), or in a window of its own, always where the song
  is. H.264 films need nothing else; with ffmpeg installed it shows nearly any,
  and can save the film again with your music.
- **Modular synths** (*early*), by the spare outputs of a DC-coupled sound card: a volt an
  octave on the left, and on the right held, struck, how hard, or a shape.
- **Files**: `.prismo` projects (plain text: JSON inside, so they diff and
  merge) with autosave, and with their saved versions and Undo history in them; `.wish` scripts. The Mac app and
  `tools/linux-install.sh` have both open with a double click; MIDI
  import and export; stems; export to WAV, FLAC, MP3 or Ogg at a loudness
  target; DAWproject import and export for Bitwig, Studio One and Cubase.
- **Ableton Live sets** (Live 8 to 12): tracks and groups, both views' clips,
  notes, warping, tempo, mixer, sends and automation of the faders. Drum Racks
  and Simplers play their own samples; Reverb, Delay, Compressor, Limiter,
  EQ Eight and Utility become Prismo's nearest. Live's other instruments and
  effects, and plugins, aren't brought: Prismo lists them when the set opens.
- **Hardware and workflow**: choice of output, rate and buffer; MIDI input
  over a wire or Bluetooth, MIDI learn and MPE; undo with named steps; Find
  (Cmd+K), which does anything by name and takes you to any track, clip, knob
  or setting; a sheet of shortcuts (?);
  dark and paper themes; help (F1).

| | |
|---|---|
| ![Studio](docs/studio.png) | ![Studio, the Space page](docs/studio-space.png) |
| ![Studio, the Player](docs/studio-player.png) | ![Studio, the Tape](docs/studio-tape.png) |
| ![Studio, editing a wavetable](docs/studio-draw.png) | ![Studio, where a sound starts](docs/studio-door.png) |
| ![Mixer](docs/mixer.png) | ![Stage](docs/stage.png) |
| ![Code](docs/score.png) | ![Drum grid](docs/drum-grid.png) |
| ![Modulators](docs/modulators.png) | ![Paper](docs/paper.png) |

## Running it

```sh
make run                       # the start screen
tools/mac-app.sh               # on a Mac: make target/Prismo.app
cargo run --release -- my.prismo # a project (or a .wish, .als or .dawproject)
# without a window:
cargo run --release -- --bounce examples/first-light.prismo out.flac --lufs -14
cargo run --release -- --wish ../wish/examples/night-drive.wish night.wav --beats 64
cargo run --release -- --report my.prismo --picture my.png   # what it sounds like, in words and as a picture
cargo run --release -- --report my.prismo --against older.prismo # what's different from how it was
cargo run --release -- --headless my.prismo                  # kept open, for a script to work on
cargo run --release -- --mcp my.prismo --silent              # an MCP server, for Claude and other agents
cargo run --release -- --convert my.prismo my.dawproject
cargo run --release -- --convert "My set.als" my.prismo
cargo run --release -- --plugins            # every CLAP and VST3 plugin found
```

[What a song sounds like](docs/report.md) says what `--report` tells you, and what it can't. [Prismo for agents](docs/agents.md)
says how to connect Claude to a song, open or not, what it can do, and what's left to you.

Trying it with somebody new, or for the first time on a Mac? [Trying it out](docs/trying-it.md) says what
to look for.

Needs Rust 1.90 or newer and a C and C++ compiler (the engines are compiled in from
`../engine`, `../sampler`, `../kit` and `../instruments`). On Linux, also the ALSA, xkbcommon
and Wayland development packages (`libasound2-dev libxkbcommon-dev
libwayland-dev` on Debian and Ubuntu).

## How it's built

- **UI: [iced](https://iced.rs) 0.14.** Retained-mode Elm-style Rust GUI,
  drawn on the GPU through wgpu (Metal, Vulkan, DX12) with a software fallback.
  Chosen over egui (immediate mode: fine for tools, harder to make a dense,
  stable DAW layout feel finished), Slint (its own markup language between us
  and the model), Vizia (audio-focused but small and thin on docs) and Tauri
  (a web view: a second language and a process boundary on the hot path). The
  timeline and the piano roll are iced canvases; the rest are iced widgets.
  iced's test harness drives the UI headless and screenshots it.
- **Audio: [cpal](https://github.com/RustAudio/cpal).** The player runs on the
  audio thread: it holds a frozen copy of the set (`Arc<Set>`) and each track's
  engine, schedules notes to the exact frame, and mixes the tracks. The UI sends
  it new sets and engines over a lock-free ring (`rtrb`) and reads the playhead
  from atomics; engines it lets go of come back over a second ring to be freed
  on the UI thread. Nothing on the audio thread allocates or locks.
- **Engines: the C ones, built in.** `build.rs` compiles Prismo Engine, Prismo
  Sampler, Prismo Kit and Prismo Instruments from their folders; `src/ffi.rs` declares what's used.
  The Sampler's Keys and Choir are made in code, as the plugin's are.

[docs/the-code.md](docs/the-code.md) is the map: what's in each file, how a click becomes a change to the song, and
how to add something.

`make test` runs the model and player tests (frame-accurate notes, tempo
changes, groups, sends, sidechain, automation, modulation, takes, delay
compensation, exports, DAWproject round trips, CLAP and VST3 hosting against
Prismo's own plugins) and the UI tests, which save screenshots in
`target/ui/`.

Audio Units have been tested here only against a stand-in AudioToolbox; their first real run is on a Mac.

License: GPL-3.0-or-later, as the rest of Prismo.
