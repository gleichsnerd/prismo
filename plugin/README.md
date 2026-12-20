# Prismo (plugin)

Prismo Engine as an instrument plugin for other DAWs. **0.1.0: CLAP.** VST3 and AU come
next, from this same plugin (see [Next](#next)).

## Building

```sh
cd plugin
make            # Linux: build/prismo.clap   Mac: build/Prismo.clap (a universal bundle)
make test       # loads it in a small host of our own and plays it
make install    # Linux: ~/.clap   Mac: ~/Library/Audio/Plug-Ins/CLAP
```

It needs a C11 compiler and nothing else: the engine is compiled straight into the plugin, and
the [CLAP headers](third_party/clap) (MIT) are kept here. Only `clap_entry` is exported. On a Mac
the bundle is ad-hoc signed; hosts that want more (notarized builds) will need a real identity.

Then rescan plugins in any CLAP host (Bitwig, Reaper, FL Studio, Studio One, Renoise, Zrythm...)
and look for **Prismo** by Normal Vector.

## What it does

| | |
|---|---|
| **Audio** | One stereo out. 32- or 64-bit buffers, any block size. |
| **Notes** | One note port: CLAP notes (preferred), MIDI and MPE. Notes land on the exact frame the host puts them. |
| **Expression** | CLAP note expressions map onto the engine's per-note controls: TUNING → bend, PRESSURE → pressure, BRIGHTNESS → slide. They follow a note by key or by note id. |
| **MPE (MIDI)** | Lower zone: channel 1 is the master (bend ±2 semitones, pressure and CC74 for every voice); channels 2–16 steer their own notes (bend ±48, channel pressure, CC74 → slide). Poly aftertouch → pressure. CC120/123 → all notes off. |
| **Parameters** | Every engine parameter (several hundred), grouped by section (`a`, `f1`, `lfo3`, `mod12`...). Choices show and accept their names ("LADDER"). |
| **Parameter ids** | Each CLAP id is a hash of the engine's id string (`f1_cutoff`), not its position, so automation saved today still finds its knob after the engine grows. The test fails if two ever collide. |
| **Tempo** | The host's tempo drives synced LFOs and delays. |
| **State** | A project saves the synth as a [Prismo patch](../docs/patch-format.md), every value written. A patch file loads as state, and the state opens in the engine, Wish or the DAW. |

### Not yet

- **A UI.** Hosts show their generic parameter lists for now. The editor will be the DAW's
  instrument view ([designs](https://claude.ai/artifact/N9vPrPWjBbivFduvs7d9DR)), shared so the two
  never drift.
- **Wavetables and samples in state.** Projects keep the built-in tables; a patch's
  `wavetables` key is read past, not loaded, until the plugin can bundle the audio with the project.
- **Modulation from the host** (CLAP's non-destructive parameter modulation and polyphonic
  modulation). The engine has its own mod matrix; host modulation needs an offset path in the engine first.

## Next

- **VST3 and AU** through [clap-wrapper](https://github.com/free-audio/clap-wrapper), which builds
  both from this CLAP. It's a CMake build that fetches the VST3 SDK.
- **The sampler and the kit** as their own plugins from the same code.
- **The editor**, then **Wish** inside it.

## Layout

```
plugin/
  src/plugin.c     the entry point, the factory, an instance's life, ports, process
  src/params.c     every engine parameter as a CLAP parameter: ids, info, text
  src/events.c     notes, note expressions, MIDI and parameter changes
  src/state.c      state as a patch: a JSON writer and a small reader
  src/internal.h   the instance, shared by the files above
  tests/test_host.c  a CLAP host that loads the built plugin and checks it (64 checks)
  third_party/clap/  the CLAP 1.2.6 headers (MIT)
  Info.plist, exports.*  the Mac bundle and the one exported symbol
```

License: GPL-3.0-or-later, as the rest of Prismo. The CLAP headers are MIT (their own LICENSE beside them).
