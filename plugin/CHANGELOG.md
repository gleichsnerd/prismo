# Changelog

## 0.2.0

- **Prismo Kit** as a plugin, in the same binary: sixteen pads by note or MIDI, outputs for the
  main mix, both sends and every pad, a step sequencer that follows the host's transport (or
  runs free, or stays off), pad names for drum editors, kits with sample layers, and the
  factory Starter kit.
- **VST3 and AU** through clap-wrapper (`make wrapped`, wrap/CMakeLists.txt). The VST3 passes
  Steinberg's validator in extensive mode.
- Wavetables: an A/B/C TABLE choice per oscillator (built in, the factory tables, or the
  patch's own), and tables and samples from patch files, carried inside saved state.
- Presets: the factory patches and kit in the host's preset browser (CLAP preset discovery),
  with patch files kept in ~/Documents/Prismo; loading a patch file or a factory patch.
- Host modulation of every continuous parameter, as an offset that leaves the knob alone.
- Voice info for hosts.
- Loading presets or state while playing hands the audio thread a ready set (for the kit, a
  whole new engine), with no allocation on the audio thread for the kit and no waiting on it;
  what's replaced is freed back on the main thread.
- The source split by plugin (src/synth, src/kit) with shared helpers (src/util), and clap_entry
  on its own.
- Tests: 145 checks, including loading from another thread while playing, clean under ASan,
  UBSan and TSan.

## 0.1.0

- Prismo as a CLAP instrument: one stereo out, one note port (CLAP, MIDI, MPE),
  note expressions (tuning, pressure, brightness), every engine parameter with
  stable hashed ids and named choices, host tempo, and state saved as a Prismo patch.
- Events placed to the frame; any block size; loads state while playing.
- `make install` for Linux and Mac (a universal, ad-hoc signed bundle).
- A test host (tests/test_host.c): 64 checks, clean under ASan and UBSan.
