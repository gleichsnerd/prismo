# Changelog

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
