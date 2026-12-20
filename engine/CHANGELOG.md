# Changelog

## Unreleased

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
