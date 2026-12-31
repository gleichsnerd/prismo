# Wish: design

Status: draft, before any code. Comments welcome; nothing here is fixed until
there's a prototype to hold it against.

## What Wish is for

One language for three jobs:

1. **Building sounds.** Make, tweak, randomise, morph and save patches; batch
   jobs over a folder of them; generate wavetables and LFO shapes.
2. **Making music in time.** Patterns, loops and generative parts that play
   the engine on a clock, written ahead of time or live-coded while they play.
3. **Driving the DAW.** Automate the Prismo DAW (and, with less to reach, the
   plugin): tracks, clips, the mixer, commands, custom tools and macros.

The three share one runtime, so a live-coded loop can build its own patch
and a DAW macro can run a pattern.

## Shape

```
            ┌───────────────── the Wish runtime (a C library) ─────────────────┐
 .wish ───► │  the language (embedded Lua 5.4, to start)                        │
 files,     │  ├─ patch   sounds: parameters, choices, tables, files            │
 a REPL,    │  ├─ seq     time: the clock, loops, patterns, live reload          │
 a socket   │  └─ host    whatever the embedding app provides (nil in the CLI)  │
            └────────┬──────────────────────────────────────┬──────────────────┘
                     │ timestamped events (lock-free queue)  │ host calls
                     ▼                                       ▼
              prismo-engine                          the DAW / the plugin
              (audio thread: no scripts, ever)
```

- The runtime is a library, `libwish`, with a small C API. The DAW and the
  plugin embed it; `prismo-wish`, the command-line tool, is a thin host
  around it that adds an audio device, render-to-file and a REPL.
- Scripts run on a **script thread**, never on the audio thread. They reach
  the engine only through a queue of timestamped events, which the audio
  thread drains before each block. No script can make the audio glitch, and
  an error in one never stops the sound.
- The engine stays pure sound: it knows nothing about Wish.

## The clock

Everything musical is scheduled against one clock with two faces:

- **beats**, for music (`seq` speaks beats), following a tempo map, and
- **frames**, for the audio thread (the queue speaks frames).

The script thread runs **ahead** of the audio by a lookahead window (default
100 ms, settable). Each tick it asks every running loop for the events that
fall inside the window, converts their beats to frames, and queues them. The
audio thread plays each event at its exact frame, splitting a block where an
event falls inside it, so timing is sample-accurate however late the script
thread wakes, as long as it stays within the window.

In the DAW the clock follows the transport (play, stop, loop, tempo changes).
In the plugin it follows the plugin host's transport. In the CLI it runs from
the audio device, or from the render loop when writing a file (where the
lookahead is effectively infinite and rendering is faster than real time).

## The modules

### `patch`: sounds

```lua
local p = patch.load("Glass pad")       -- a factory patch, a file, or patch.new()
p.f1_cutoff = 1200                       -- parameters by id
p.f1_type   = "LADDER"                   -- choices by name
p.a.unison  = 7                          -- or grouped: p.a, p.f1, p.lfo[3], p.fx[2]
p.mod[1]    = {source = "LFO 1", dest = "F1 CUTOFF", amount = 0.25}
p.a.table   = wavetable.from(function(frame, x) return math.sin(2 * math.pi * x * (1 + frame)) end, 16)
p:save("my pad")

local q = p:mutate(0.1)                  -- small random variations
local m = patch.morph(p, q, 0.5)         -- halfway between two
```

A `patch` is a value: changing it changes nothing audible until it's sent to
an instrument (`synth:use(p)`), which turns the differences into parameter
changes on the queue. Names, ranges and choices come from the engine's
parameter table at run time, so Wish never falls behind the engine.

### `seq`: time

```lua
seq.tempo(118)
local bass = synth.new("Reese")          -- an engine instance (in the DAW: a track's)

seq.loop("bass", {every = 1}, function(t)  -- once a bar
  t:play(bass, 36, {len = 0.5, vel = 0.9})
  t:wait(0.75)
  t:play(bass, 43, {len = 0.25})
end)

seq.loop("hats", {every = 1/4}, function(t)
  if t:chance(0.7) then t:play(drums, 42, {vel = t:rand(0.4, 0.8)}) end
end)

seq.loop("filter", {every = 4}, function(t)
  t:ramp(bass, "f1_cutoff", 300, 2400, {over = 4})   -- automation, beat-timed
end)
```

- A **loop** is a named function the clock calls each period with a cursor
  `t` that starts at the period's beat; `t:wait` moves the cursor, `t:play`
  and `t:set` schedule at the cursor. Loops are plain code: conditionals,
  randomness and state work as you'd expect.
- **Patterns** are a library over loops (sequences, euclidean rhythms,
  probability, transforms like `rev`, `fast`, `every`), not syntax. If a
  pattern syntax earns its keep later (mini-notation like TidalCycles'), it
  can arrive as a string parser first.
- **Live coding:** re-running a file redefines its loops by name. A redefined
  loop takes over at its next period boundary, keeping its phase, so the
  music doesn't skip. A loop that raises an error keeps playing its last good
  version and reports the error.

### `host`: the app

What the embedding app exposes. The runtime only defines how a host
registers functions and events; the DAW fills it in:

```lua
local t = host.track("Bass")
t:select(); t.volume = -6
host.command("Bounce selection")
host.on("bar", function(n) if n % 8 == 0 then host.marker("Section " .. n // 8) end end)
host.menu("Scripts/Randomise patch", function() t.instrument.patch = t.instrument.patch:mutate(0.2) end)
```

Host calls run on the app's own terms: the DAW marshals them onto its UI
thread. A script can check `host.has("track")` to run in several apps.

## Embedding

```c
wish *w = wish_new(&(wish_config){ .sample_rate = 48000, .lookahead_ms = 100 });
wish_bind_engine(w, "lead", engine);          /* a prismo* the script can play */
wish_host_register(w, "track", track_fn, app); /* the app's host functions */
wish_load_file(w, "song.wish");

/* script thread, every few ms */
wish_tick(w, transport_frames_now);

/* audio thread, before each block: no locks, no allocation */
wish_drain(w, block_start_frame, frames, apply_event, engine);
```

`wish_drain` hands over the block's events in order with their frame
offsets; the caller (or a helper, `wish_render(w, engine, out, frames)`)
splits rendering at those offsets.

## The language

**Wish starts as embedded Lua 5.4** plus the modules above. Lua is small (one
C library, ~300 KB), fast, easy to embed and sandbox, well known from REAPER,
Renoise and games, and its coroutines suit `t:wait`.

Its own syntax can come later, once it's clear what writing music in Wish
wants to look like. The likely route is a front end that compiles to Lua, so
the runtime, the modules and every existing script keep working. Things that
might earn syntax: note and duration literals (`c4`, `1/8`), pattern
literals, and a pipeline operator for transforms.

## Names

- The language is **Wish**; files are `.wish` (plain Lua today).
- The command is **`prismo-wish`**, not `wish`: Tcl/Tk installs a `wish`
  command on many Unix systems and macOS.

## Open questions

- What a script from a downloaded patch may do (probably: `patch` only, no
  `host`). No script can open files or run programs: see `left_out` in
  `src/prelude.lua`.
- State across reloads: which loop-local state survives a redefinition.
- The DAW's object model, which `host` mirrors; decided with the DAW.
- MIDI in and out from scripts, and OSC for talking to other tools.

## Milestones

1. **Runtime and `patch`**: `libwish` on Lua, `prismo-wish run file.wish`,
   patch scripting, render to WAV. Proves the binding to the engine.
2. **`seq` and the clock**: loops, the lookahead queue, sample-accurate
   playback through the audio device; live reload from the REPL.
3. **Patterns**: the pattern library, mini-notation if wanted.
4. **`host`**: with the DAW's first object model; the plugin's smaller host.
