# Prismo (plugins)

Prismo's instruments as plugins for other DAWs, with their editors, in one binary:
**Prismo** (the synth), **Prismo Kit** (the drum machine) and **Prismo Sampler**.
**0.3.0:** CLAP, VST3 and Audio Unit; Linux, Mac and Windows.

![Prismo's editor](docs/prismo.png)

## Building

```sh
cd plugin
make              # the CLAP: build/prismo.clap (Linux), build/Prismo.clap (Mac, a universal bundle)
make test         # loads it in a small host of our own and plays it
make gui-test     # opens every editor in an X window, clicks and drags, saves screenshots (Linux)
make install      # Linux: ~/.clap   Mac: ~/Library/Audio/Plug-Ins/CLAP
make wrapped      # CLAP, VST3 and (Mac) AU in build/wrap/out, through clap-wrapper (needs CMake)
make windows      # Prismo.clap for Windows and its tests, with MinGW (tools/windows.sh)
```

`make` needs a C11 compiler, and on Linux Xlib (`libx11-dev`). Everything else is in the
plugin: the engine, the sampler and the kit, the factory wavetables, patches, kits and
instruments, the fonts ([Space Grotesk](third_party/fonts/SpaceGrotesk-OFL.txt) and
[JetBrains Mono](third_party/fonts/JetBrainsMono-OFL.txt), OFL), [stb_truetype](third_party/stb)
(public domain) and the [CLAP headers](third_party/clap) (MIT). Only `clap_entry` is exported.

`make wrapped` also needs CMake 3.21 and a C++17 compiler. The first time, it fetches
[clap-wrapper](https://github.com/free-audio/clap-wrapper) (pinned to a commit) and the VST3 SDK
from GitHub. Copy what it makes into place:

| | Mac | Linux | Windows |
|---|---|---|---|
| `Prismo.clap` | `~/Library/Audio/Plug-Ins/CLAP` | `~/.clap` | `%COMMONPROGRAMFILES%\CLAP` |
| `Prismo.vst3` | `~/Library/Audio/Plug-Ins/VST3` | `~/.vst3` | `%COMMONPROGRAMFILES%\VST3` |
| `Prismo.component` | `~/Library/Audio/Plug-Ins/Components` | | |

On a Mac the bundles are ad-hoc signed, which is enough on your own machine; sharing them takes a
Developer ID and notarizing. Rescan in your DAW and look for the three by Normal Vector (AU codes
`aumu Prsm`, `aumu PKit`, `aumu PSmp`, maker `NmVc`).

## The editors

Drawn in software in the DAW's look, crisp at any scale, and put on screen by a few hundred
lines per platform (`src/gui/window_x11.c`, `window_cocoa.m`, `window_win32.c`). Knobs drag up and
down (shift for fine), double-click back to their default, and turn with the wheel; lists open
on a click. Every change goes to the DAW as a gesture and its values, so it's recorded as
automation like a change from the DAW's own controls.

| | |
|---|---|
| **Prismo** | Four pages: oscillators (each one's current wavetable frame drawn live), filters and amp (with the envelope drawn), modulation (envelopes, the ten LFOs with their value, macros, the 64-route matrix), effects (the twelve-slot rack, buses and split). A preset bar steps through the factory patches; a keyboard plays it. |
| **Prismo Kit** | Sixteen pads that light when hit (click one to hear and pick it), the picked pad's sound, and the sequencer: patterns A–P, length, a grid of every pad's steps (click to set or clear, shift-click for a soft hit, the wheel for velocity) and the playhead. |
| **Prismo Sampler** | The zone map (keys across, velocity up; zones light as they play), the picked zone's waveform with its start, end and loop and every zone setting, the voice and the filter. **Add sample** opens a WAV (its root taken from a note in its name, "piano C4.wav"); **Remove zone** takes one away. |

![Prismo Kit](docs/kit.png)
![Prismo Sampler](docs/sampler.png)

## Prismo

| | |
|---|---|
| **Audio** | One stereo out. 32- or 64-bit buffers, any block size, any sample rate. |
| **Notes** | CLAP notes (preferred), MIDI and MPE, each landing on the frame the host puts it. Note-end events tell the host when a voice is done. |
| **Expression** | CLAP note expressions drive the engine's per-note controls: TUNING → bend, PRESSURE → pressure, BRIGHTNESS → slide, by key or note id. |
| **MPE (MIDI)** | Lower zone: channel 1 is the master (bend ±2, pressure and CC74 for every voice); channels 2–16 steer their own notes (bend ±48, pressure, CC74 → slide). Poly aftertouch → pressure. |
| **Parameters** | Every engine parameter, grouped by section, with named choices, plus **A/B/C TABLE**: each oscillator's wavetable (built in, Bell, Formant, Harmonics, Squeeze, Strands, or the patch's own). |
| **Modulation** | Every continuous parameter takes the host's modulation, an offset that leaves the knob alone. The oscillators', filters', envelopes' and LFOs' parameters also take it **per note** (CLAP polyphonic modulation), the way a matrix route of the same size would. |
| **Presets** | The six factory patches in the host's browser, with patch files kept in `~/Documents/Prismo`. A patch file can name WAV tables and samples beside it. |
| **State** | A [Prismo patch](../docs/patch-format.md), every value written, with any table or sample carried inside. |

## Prismo Kit

| | |
|---|---|
| **Pads** | Sixteen pads by note (C1 up) or MIDI: synthesized kick, snare, clap, hats, toms, rim, cymbal, cowbell and shaker, or sample layers. Drum editors show each pad's name at its note. |
| **Outputs** | Main, Send A, Send B, and a stereo stem for every pad; at 0 dB the stems add up to the main mix. |
| **Sequencer** | Sixteen patterns of up to 64 steps (velocity, chance, flams, ratchets, nudge, swing). Off, Follow host (locked to its timeline), or Free run. |
| **Presets** | The factory **Starter** kit and its four grooves. A new instance starts with it, sequencer off. |
| **State** | A [kit patch](../docs/patch-format.md#kits): values, pads, sample layers (carried) and patterns. |

## Prismo Sampler

| | |
|---|---|
| **Instruments** | Zones by key and velocity with fades, round robin, loops (forward, ping-pong, sustain) with crossfades, release triggers, one-shots and choke groups; a filter with its envelope. MIDI sustain pedal and pitch bend. |
| **Presets** | **Keys** (a struck tone: two layers, two takes, five roots and a key-up thunk) and **Choir** (a breathing pad, looped), made in code so the plugin carries no recordings, and saved by name. |
| **State** | An [instrument](../docs/patch-format.md#sampler-instruments): values, samples (carried; a factory instrument's by name) and zones. |

## Tests

- `make test`: `tests/test_host.c`, a CLAP host that loads the built binary as a DAW would. 170
  checks: descriptors and ports; every parameter's info, ids and text; notes to the frame; note
  expressions, MPE, modulation and per-note modulation; note ends; wavetables and samples from
  files and state, bit-identical after a save and a load; the preset browser; the kit's stems and
  sequencer; the sampler's instruments; and loading presets and state from another thread while
  the audio thread plays. Clean under AddressSanitizer, UndefinedBehaviorSanitizer and
  ThreadSanitizer.
- `make gui-test`: `tests/gui_test.c` opens each editor the way a Linux DAW does (a parent X
  window, the host's timer and file-descriptor support), at 1x and 2x, clicks tabs, drags knobs,
  picks from lists, sets steps, adds and removes a sample, checks the host hears each change, and
  saves screenshots to `build/shots`. 96 checks, clean under ASan.
- `make windows`: the Windows build, whose `test_host.exe` (all 170) and `gui_test_win.exe` pass
  under Wine.
- The VST3 build of all three passes Steinberg's validator (`validator -e`: 1611 tests).

The Mac build (`window_cocoa.m`, the universal bundle, the AU) is the one part these tests don't
run: build it on a Mac with `make && make test` and `make wrapped`.

## Layout

```
plugin/
  src/entry.c            init, the plugin and preset-browser factories, AU codes
  src/clap_entry.c       clap_entry (apart, so clap-wrapper can build each format around the rest)
  src/synth/             Prismo: plugin.c, params.c, events.c, state.c, gui.c
  src/kit/               Prismo Kit: plugin.c, params.c, state.c, gui.c
  src/sampler/           Prismo Sampler: plugin.c, params.c, state.c, factory.c, gui.c
  src/gui/               canvas.c (drawing, text), ui.c (controls), the three editors, gui.c (the
                         CLAP gui extension), window_x11.c, window_cocoa.m, window_win32.c
  src/util/              json.c, audio.c (WAV, base64, paths), ring.h (editor → audio thread)
  kits/                  factory kits
  tools/                 embed.c (factory content into the plugin), windows.sh
  tests/                 test_host.c, more_tests.inc, gui_test.c, gui_test_win.c
  wrap/CMakeLists.txt    the VST3 and AU builds, through clap-wrapper
  third_party/           clap (MIT), stb (public domain), fonts (OFL)
```

License: GPL-3.0-or-later, as the rest of Prismo. The CLAP headers and clap-wrapper are MIT,
stb_truetype public domain, the fonts OFL.
