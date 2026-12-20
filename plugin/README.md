# Prismo (plugins)

Prismo's instruments as plugins for other DAWs: **Prismo**, the synth, and **Prismo Kit**, the
drum machine, in one binary. **0.2.0:** CLAP, VST3 and (on a Mac) Audio Unit.

## Building

```sh
cd plugin
make            # the CLAP: build/prismo.clap (Linux), build/Prismo.clap (Mac, a universal bundle)
make test       # loads it in a small host of our own and plays it
make install    # Linux: ~/.clap   Mac: ~/Library/Audio/Plug-Ins/CLAP
make wrapped    # CLAP, VST3 and (Mac) AU in build/wrap/out, through clap-wrapper (needs CMake)
```

`make` needs a C11 compiler and nothing else: the engine, the sampler and the kit are compiled
into the plugin with the factory wavetables, patches and kits, and the
[CLAP headers](third_party/clap) (MIT) are kept here. Only `clap_entry` is exported.

`make wrapped` also needs CMake 3.21 and a C++17 compiler. The first time, it fetches
[clap-wrapper](https://github.com/free-audio/clap-wrapper) (pinned to a commit) and the VST3 SDK
from GitHub (set `VST3_SDK_ROOT` to use a copy you have). Copy what it makes into place:

| | Mac | Linux | Windows |
|---|---|---|---|
| `Prismo.clap` | `~/Library/Audio/Plug-Ins/CLAP` | `~/.clap` | `%COMMONPROGRAMFILES%\CLAP` |
| `Prismo.vst3` | `~/Library/Audio/Plug-Ins/VST3` | `~/.vst3` | `%COMMONPROGRAMFILES%\VST3` |
| `Prismo.component` | `~/Library/Audio/Plug-Ins/Components` | | |

On a Mac the bundles are ad-hoc signed, which is enough on your own machine; sharing them takes a
Developer ID and notarizing. Then rescan in your DAW and look for **Prismo** and **Prismo Kit** by
Normal Vector (AU codes `aumu Prsm NmVc` and `aumu PKit NmVc`).

## Prismo

| | |
|---|---|
| **Audio** | One stereo out. 32- or 64-bit buffers, any block size, any sample rate. |
| **Notes** | CLAP notes (preferred), MIDI and MPE, each landing on the frame the host puts it. |
| **Expression** | CLAP note expressions drive the engine's per-note controls: TUNING → bend, PRESSURE → pressure, BRIGHTNESS → slide, by key or note id. |
| **MPE (MIDI)** | Lower zone: channel 1 is the master (bend ±2, pressure and CC74 for every voice); channels 2–16 steer their own notes (bend ±48, pressure, CC74 → slide). Poly aftertouch → pressure. |
| **Parameters** | Every engine parameter, grouped by section, with named choices ("LADDER"), plus **A/B/C TABLE**: each oscillator's wavetable (built in, Bell, Formant, Harmonics, or the loaded patch's own). |
| **Modulation** | Every continuous parameter takes the host's modulation, an offset on top of its value that leaves the knob where it is. |
| **Tempo** | The host's tempo drives synced LFOs and delays. |
| **Presets** | The six factory patches show in the host's preset browser, with any patch files you keep in `~/Documents/Prismo`. A patch file can name WAV tables and samples beside it. |
| **State** | A project saves the synth as a [Prismo patch](../docs/patch-format.md), every value written, with any table or sample it loaded carried inside, so the project never depends on those files. |

## Prismo Kit

| | |
|---|---|
| **Pads** | Sixteen pads, played by notes (C1 up, by default) or MIDI: synthesized kick, snare, clap, hats, toms, rim, cymbal, cowbell and shaker, or sample layers with velocity ranges and round robin. Hosts with drum editors show each pad's name at its note. |
| **Outputs** | Main, Send A, Send B, and a stereo stem for every pad. At 0 dB the stems add up to the main mix. |
| **Sequencer** | Sixteen patterns of up to 64 steps (velocity, chance, flams, ratchets, nudge, swing). **Sequencer**: Off (notes only), Follow host (plays when the host plays, locked to its timeline, jumping when it loops), or Free run. **Pattern** picks A–P. |
| **Parameters** | The kit's volume, swing and steps per beat; every pad's model, level, pan, tune, decay, tone, snap, filter, drive, sends, choke group, voices and more. Continuous ones take host modulation. |
| **Presets** | The factory **Starter** kit: the synthesized pads and four grooves (straight, ghost notes, half time, a fill), set to follow the host. A new instance starts with it, sequencer off. |
| **State** | A [kit patch](../docs/patch-format.md#kits): values, pad names and notes, sample layers (carried inside), and every pattern. |

### Not yet

- **Editors.** Hosts show their generic parameter lists. The editors will be the DAW's
  instrument views ([designs](https://claude.ai/artifact/N9vPrPWjBbivFduvs7d9DR)), shared so the two
  never drift. Until then, a kit's patterns and sample layers come from kit files.
- **Per-voice host modulation** (CLAP polyphonic modulation). The engine's own matrix is where
  per-voice modulation lives for now.
- **Prismo Sampler** as a plugin: it needs an editor to be any use (zones are made by hand).

## Tests

`make test` runs `tests/test_host.c`, a CLAP host that loads the built binary as a DAW would.
It checks 145 things, among them: descriptors and ports; every parameter's info, ids and text;
notes to the frame; note expressions and MPE; modulation; wavetables and samples from files and
from state, each bit-identical after a save and a load; the preset browser and loading every
factory patch; the kit's notes, stems, sequencer following the host, and kits with samples; and
loading presets and state from another thread while the audio thread plays. It runs clean under
AddressSanitizer, UndefinedBehaviorSanitizer and ThreadSanitizer.

The VST3 build passes Steinberg's validator (`validator -e`: 1074 tests, both plugins).

## Layout

```
plugin/
  src/entry.c          init, the plugin and preset-browser factories, AU codes
  src/clap_entry.c     clap_entry (apart, so clap-wrapper can build each format around the rest)
  src/synth/           Prismo: plugin.c (ports, process), params.c, events.c, state.c
  src/kit/             Prismo Kit: plugin.c (ports, sequencer, process), params.c, state.c
  src/util/            json.c (a small reader and writer), audio.c (WAV, base64, paths), blob.h
  kits/                factory kits (Starter.json)
  tools/embed.c        puts the factory tables, patches and kits inside the plugin at build time
  tests/               test_host.c and more_tests.inc
  wrap/CMakeLists.txt  the VST3 and AU builds, through clap-wrapper
  third_party/clap/    the CLAP 1.2.6 headers (MIT)
```

License: GPL-3.0-or-later, as the rest of Prismo. The CLAP headers and clap-wrapper are MIT.
