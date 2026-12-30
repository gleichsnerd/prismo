# Changelog

## Unreleased

- Modulation as fast as sound. OSC A, B and C, SUB, NOISE, FILTER 1 and FILTER 2 are sources in the matrix, and
  LFOs have FAST, which takes RATE 25 times higher, up to 1000 Hz (not while they're in time with the song). A
  voice with one of these in use is worked out every 4 samples and not every 32, which costs about three times
  as much; the rest play exactly as they did.
- MORPH, from an oscillator's wavetable to a second one: `prismo_load_morph` (and `prismo_load_morph_later`, beside the sound), `a_morph` to `c_morph`, and
  A, B and C MORPH among the matrix's destinations. Python: `Synth.load_morph`.
- The hall at a SIZE under 20 could read a few samples of leftover memory as sound, at random: a click, or
  the output stuck at full level until the effect was reset. Only builds since 1.3.0 had it.
- Numbers that aren't (NaN, infinities) and ones far out of range are turned away or held to what makes
  sense: bends to 96 semitones, pressure and slide to 0..1, tempo to 1..9999, and the standalone effects'
  and the limiter's controls. A sample with such a root note crashed; one in its audio plays as silence.
- Ten factory patches that began as Pocketry instruments: Twin sines, Slow pulse, Two decays, Drifting
  saws, Squeezed saw, Saw cluster, Wide trio, Bent sine, Strand seven and Drum box.
- Two factory wavetables they play, Squeeze and Strands, made by `tools/make_tables.py`.
- A limiter for the end of a mix: `prismo_limiter_new`, `prismo_limiter_process` and friends.
  It was the DAW's own; now the DAW and the handheld app share it.
- Preset converters for Serum 2, theRiser and AIR Iona, and `serum_compare` to measure them, moved here
  from Pocketry (`tools/`, [docs/converting.md](docs/converting.md)).
- Python: `load_patch` also loads a patch's multisamples, noise, drawn LFO shapes and impulse responses.
  Noise recorded in stereo plays in stereo, and FLAC, AIFF, OGG and MP3 are read where `soundfile` is installed.
- `make race` plays the engine under ThreadSanitizer, and `tools/bench_patches.py` times whole folders of patches.
- Faster: `make bench` takes about two thirds of the time, and patches with a hall reverb
  save the most. The hall, the 12 and 24 dB, band, notch and formant filters, wavetable reads
  and unison's copies are worked out four samples at a time or kept from one block to the next.
- Renders are no longer bit for bit those of 1.3.0. Differences are rounding, below -90 dB,
  except the hall's: its drift kept time by adding up tiny steps, which rounding pulled off its
  rate, and now keeps to it. Levels are the same.
- Worker threads run just under the thread that renders, never over it. A worker ahead of
  the audio thread on one core could hold it up for a tenth of a second at a time.

## 1.3.0

- Standalone effects: `prismo_fx_new`, `prismo_fx_process` and friends run any of the
  rack's fifteen effects on a host's own signal (a DAW's track), with the same knobs,
  MIX and wet cuts as a rack slot, allocation-free while processing, and a convolution
  impulse of its own (`prismo_fx_load_impulse`).

## 1.2.0

- Per-note modulation from a host: `prismo_note_mod` offsets a parameter for one note's voice,
  in the parameter's own units, the way a matrix route of the same size would (the
  oscillators', filters', envelopes' and LFOs' parameters: `prismo_param_per_note` says which).
- `prismo_note_sounding`: whether a note's voice is still ringing, for a host's note-end events.
- Builds for Windows (MinGW): a static function no longer clashes with Winsock's `send`.
- `prismo_builtin_wavetable`: put an oscillator's built-in table back (and drop one still being
  built). Python: `Synth.builtin_wavetable`.
- Python `load_patch` reads the whole patch format: wavetables by name, by file (`"file"`,
  `"frame_len"`) or carried in the patch, and samples by file or carried. Oscillators a patch
  gives no table play the built-in one. Patches for another module are refused.
- The public symbols are exported only from shared builds (`PRISMO_SHARED`), so a plugin or
  app that compiles the engine in doesn't re-export it.
- The shared built-in wavetable is freed when the library is unloaded (a plugin
  host closing the plugin) instead of left behind.
- The background-wavetable test waits on the clock, so it no longer fails on a busy machine.

## 1.1.0

- The engine is its own code now: split from two large files into one file per
  subsystem (parameters, modulation, voices, oscillators, filters, the rack, one
  file per effect), with Pocketry's module ABI and data messages gone and its
  helpers made Prismo's own (`src/dsp/`, `src/util/`, `src/poly.h`). Renders
  are bit-identical to 1.0.0.
- Streaming: `prismo_set_streams` and `prismo_load_sample_stream`,
  `prismo_load_sample_side_stream`, `prismo_load_noise_stream`,
  `prismo_load_noise_side_stream`, for long sounds kept on disk.
- Wavetables built in the background: `prismo_load_wavetable_later`,
  `prismo_commit_wavetables`, `prismo_wavetables_pending`.
- `PRISMO_OSCS`, `PRISMO_LFOS`, `PRISMO_FX_SLOTS`, `PRISMO_MAX_ZONES` and more
  `PRISMO_READ_*` values in the public header.
- Python: `render()` no longer holds on to the output buffer; `load_patch`
  finds wavetables beside the patch.

## 1.0.0

First release as Prismo Engine: the Prism synth, split out of
[Pocketry](https://github.com/gleichsnerd/pocketry).

- A public C API (`include/prismo_engine.h`): parameters by index, id or choice name
  with built-in smoothing; notes, MPE and microtuning; rendering in any block
  size; loaders for wavetables, sample maps, noise samples, drawn LFOs and
  impulse responses; device limits.
- Python bindings (`prismo_engine`) over the C library, with patch loading and
  saving and WAV reading and writing.
- Licensed GPL-3.0-or-later (it was MIT inside Pocketry).
- Six factory patches and three factory wavetables.
- CMake and Make builds, C and Python tests, generated parameter reference.
