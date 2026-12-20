# Prismo (DAW)

A music workstation built around Prismo's engines and, later, Wish. This is its
first piece: **the Timeline**.

![The Timeline with the demo set](docs/timeline.png)

**Status: 0.1.0.** A set of tracks, each playing Prism, Prismo Kit or Prismo
Sampler from MIDI clips laid out on a timeline, through a strip of volume, pan,
mute and solo. What's here:

- **Transport**: play, pause, stop, back to the start, loop, a click, tempo,
  and the position in bars and in time.
- **Tracks**: add one for Prism (any factory patch, or Init), the Kit, or the
  Sampler (Keys or Choir); change its instrument; mute, solo, volume, pan.
- **Clips**: double-click a lane for a two-bar clip, drag to move it (across
  tracks too), drag its right edge to resize it, Delete to remove it,
  Ctrl/Cmd+D to duplicate it after itself.
- **Piano roll**: double-click a clip. Click to add a note (drag to draw it
  longer), drag to move, drag the right edge to resize, double-click to
  delete. The keys on the left play the track; a Kit track names its pads.
- **The ruler**: click to move the playhead, drag to set the loop.
- **Undo and redo** for every edit (a slider is one edit per drag).
- **Sets** save and open as JSON ([format](../docs/set-format.md)); **Bounce**
  renders the set to a 32-bit float WAV.

![The piano roll](docs/piano-roll.png)

Keys: Space plays and pauses, Home goes to the start, L toggles the loop,
Delete removes, Ctrl/Cmd+Z and Shift+Ctrl/Cmd+Z undo and redo, Ctrl/Cmd+S
saves, Ctrl/Cmd+O opens, Esc closes the piano roll. Scroll pans the timeline;
Ctrl/Cmd+scroll zooms it.

## Running it

```sh
make run                       # the demo set ("First light")
cargo run --release -- my.json # a set
cargo run --release -- --bounce examples/first-light.json out.wav   # no window
```

Needs Rust 1.88 or newer and a C11 compiler (the engines are compiled in from
`../engine`, `../sampler` and `../kit`). On Linux, also the ALSA, xkbcommon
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
  Sampler and Prismo Kit from their folders; `src/ffi.rs` declares what's used.
  The Sampler's Keys and Choir are made in code, as the plugin's are.

```
src/
  model.rs       the set: tracks, clips, notes; JSON; undo history
  audio.rs       the player, offline bounce, WAV, the sound card
  instrument.rs  a track's engine, made from its instrument
  ffi.rs         the C engines' API
  ui/            the window: mod.rs (app), timeline.rs, roll.rs, style.rs
tests/ui.rs      the window, driven by simulated clicks and drags
```

`make test` runs the model and player tests (notes land on their exact frame,
mute, solo, volume and pan, loops, clip ends, engines swapped without freeing on
the audio thread) and the UI tests (clicking the transport, drawing and dragging
clips and notes, undo), which save screenshots in `target/ui/`.

## Next

The Timeline is the first of the [plan's](https://claude.ai/artifact/Vuq9TcoLWPUjgQrs9uL8Jw)
pieces. After it: the instruments' editors in a device panel, effects on the
strips, automation, audio clips and recording, plugin hosting, then Wish.

License: GPL-3.0-or-later, as the rest of Prismo.
