# Prismo Engine

**A deep polyphonic synthesizer in portable C.** Wavetables, samples, grains
and spectra; a modulation matrix with sixty-four routes; a twelve-slot effects
rack. No dependencies beyond the C standard library and threads, real-time
safe, small enough for a handheld, and free software (GPLv3+).

```c
#include "prismo_engine.h"

prismo *p = prismo_new(48000.f, 512);
prismo_set_by_id(p, "a_unison", 7);
prismo_set_choice(p, "f1_type", "LADDER");
prismo_note_on(p, 60, 0.8f);
prismo_render(p, buffer, 512);          /* stereo, interleaved, float */
prismo_free(p);
```

```python
from prismo_engine import Synth

synth = Synth(48000)
synth.load_patch("Glass pad")
synth.save_wav("pad.wav", synth.play([57, 60, 64], seconds=2, release=2))
```

---

## What's inside

| | |
|---|---|
| **Oscillators** | Three (A, B, C), each a **wavetable** (band-limited at every octave, up to 256 frames), a **sample** or multisample (up to 128 key and velocity zones), **granular** or **spectral**. Unison up to 16 with detune, blend, width and spread; two warps each from eighteen modes (sync, PWM, phase distortion, FM, AM, ring, fold…). |
| **Sub & noise** | A sub oscillator (four shapes, ±2 octaves) and a noise source (coloured white noise, or a sample of its own). |
| **Filters** | Two, serial or parallel, of seventeen kinds: low/high/band 6–24 dB, notch, peak, comb ±, allpass, formant, ladder, diffuse, ring. Drive, key tracking, stereo spread. |
| **Modulation** | Four envelopes with curves, ten LFOs (classic shapes, drawn shapes, Lorenz and Rössler attractors; free, per-note or one-shot), eight macros, velocity, key, mod wheel, pressure, slide, per-note random, rise and fall. A 64-route matrix where each route has an aux source it's scaled by and a curve. |
| **Effects** | Twelve slots of: hall, reverb, convolution, delay, chorus, flanger, phaser, dimension, frequency shifter, compressor, multiband (upward and downward), EQ, distortion (nine shapers), filter, utility. Each slot can run on the main path, a send bus, one band of a three-way split, or the mid or side. |
| **Playing** | Poly, mono and legato with glide; MPE (per-note bend, pressure, slide); microtuning; tempo sync. |
| **Performance** | Voices can be spread over worker threads; unison and impulse-response length can be capped per device. Everything allocated up front; nothing on the audio path allocates or locks. |

All 843 parameters are listed in [docs/parameters.md](docs/parameters.md).

## Building

Prismo Engine is two C files and some headers; it builds anywhere with a C11 compiler.

```sh
make              # build/libprismo_engine.a and build/libprismo_engine.so (.dylib on macOS)
make test         # C and Python tests
make examples     # build/render_chord: writes chord.wav
make install      # PREFIX=/usr/local
```

or with CMake:

```sh
cmake -B build -DBUILD_SHARED_LIBS=ON && cmake --build build && ctest --test-dir build
```

or drop `src/` and `include/` into your own project and compile every `.c` under `src/` with
`-Iinclude -Isrc`
(and link `-lm -lpthread`).

## Using it from C

The whole API is in [`include/prismo_engine.h`](include/prismo_engine.h). In short:

- **Parameters** by index or id: `prismo_set`, `prismo_set_by_id`,
  `prismo_set_choice` (for stepped ones, by name), `prismo_get`,
  `prismo_param_info` for ranges and labels. Continuous parameters glide
  over 20 ms so automation doesn't click; `prismo_set_now` jumps.
- **Notes and expression**: `prismo_note_on/off`, `prismo_pitch_bend`,
  `prismo_note_bend`, `prismo_pressure`, `prismo_slide`, `prismo_tune`.
- **Rendering**: `prismo_render` (replace) or `prismo_render_add` (mix in).
  Any length; it's split into blocks internally.
- **Sound data**: `prismo_load_wavetable`, `prismo_load_sample` (a zone map) or
  `prismo_load_sample_simple`, `prismo_load_noise`, `prismo_draw_lfo`,
  `prismo_load_impulse`. These copy what they're given and allocate, so call
  them between renders. Wavetables can be built in the background
  (`prismo_load_wavetable_later`, then `prismo_commit_wavetables`), the
  built-in table put back at any time (`prismo_builtin_wavetable`), and long
  samples streamed from disk (`prismo_set_streams`,
  `prismo_load_sample_stream`): see [docs/sound-data.md](docs/sound-data.md).
- **Small devices**: `prismo_set_limits` caps unison, impulse-response length
  and worker threads.

See [`examples/render_chord.c`](examples/render_chord.c) for a complete program.

## Using it from Python

The `prismo_engine` package (in [`python/`](python)) wraps the library with
`ctypes`, so it needs no compiler of its own:

```sh
make python && pip install ./python   # bundles libprismo_engine and the factory content
# or, from the source tree: make && PYTHONPATH=python python3 ...
```

```python
from prismo_engine import Synth, factory_patches

synth = Synth(48000)
synth.load_patch("Reese")                      # factory patches: factory_patches()
synth["f1_cutoff"] = 400                       # parameters by id
synth.choose("fx3_type", "HALL")               # choices by name
synth.load_wavetable_file("b", "Formant")      # a factory table, or any WAV
synth.load_sample_file("c", "piano_c4.wav", root=60)
audio = synth.play(48, seconds=1.5, release=1)  # array('f'), interleaved stereo
synth.save_wav("reese.wav", audio)
synth.save_patch("my reese.json")
```

`render_numpy(frames)` returns a `(frames, 2)` array if you have NumPy.
[`examples/render_patches.py`](examples/render_patches.py) renders every
factory patch.

## Patches

A patch is a small JSON file: the parameters that differ from their defaults,
and optionally the wavetables to load.

```json
{
  "version": 1,
  "module": "prism",
  "name": "My pad",
  "values": {"a_unison": 4, "a_detune": 9, "f1_cutoff": 2400, "fx1_type": 15},
  "wavetables": {"a": "Formant"}
}
```

Sixteen factory patches live in [`presets/`](presets), and five factory
wavetables in [`wavetables/`](wavetables) (`tools/make_tables.py` makes Squeeze and Strands). Wavetable WAVs are single cycles
back to back; the cycle length comes from the file's `clm ` chunk (as most
wavetable editors write it), else 2048.

## Documentation

- [docs/architecture.md](docs/architecture.md): how a voice and the rack are put together.
- [docs/parameters.md](docs/parameters.md): every parameter (generated by `make docs`).
- [docs/converting.md](docs/converting.md): Serum 2, theRiser and AIR Iona presets as Prism patches.
- [docs/sound-data.md](docs/sound-data.md): wavetables, sample maps, streaming and the engine's data messages.

## Layout

```
include/prismo_engine.h   the public API
src/prismo_engine.c       the API, hosting the engine
src/engine.c              the engine's lifetime, events and readouts
src/internal.h            its state, sizes and the functions its files share
src/params.[ch]           every control: ids, ranges, layout
src/modulation.[ch]       envelopes, LFOs, the matrix's routes
src/voice.c               a note: oscillators, sub, noise, filters, amp
src/osc/                  oscillators: setup, wavetable and sample rendering, warps, granular, spectral
src/filter.[ch]           the voice filters
src/process.c             a block: modulation, voices, buses, the rack
src/workers.c             voices on worker threads
src/poly.h                notes onto voices, the amp envelope, glide, play modes
src/data/                 wavetables, sample maps, streaming
src/fx/                   the effects rack: one file per effect
src/dsp/, src/util/       DSP helpers, SIMD, wavetable making, threads
python/prismo_engine/     Python bindings
presets/, wavetables/     factory content
examples/, tests/, tools/, docs/
```

## Origins

Prismo Engine began as Prism, the flagship synth of
[Pocketry](https://github.com/gleichsnerd/pocketry), a synth framework for
handheld game consoles, which still plays it, now through this API.
It is the sound engine of Prismo, a DAW and plugin to come.

## License

GNU General Public License, version 3 or (at your option) any later version;
see [LICENSE](LICENSE). The helpers in `src/dsp/`, `src/util/` and `src/poly.h`
grew out of Pocketry's MIT-licensed headers, by the same author.

Copies of this code released earlier inside Pocketry, under the MIT license,
stay available under MIT.
