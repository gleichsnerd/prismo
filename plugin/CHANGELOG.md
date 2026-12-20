# Changelog

## 0.3.0

- **Editors** for all three plugins, drawn in software in the DAW's look (Space Grotesk and
  JetBrains Mono, carried in the plugin) and put on screen by a small layer for each platform:
  X11 (Linux), Cocoa (Mac) and Win32 (Windows). Crisp at any scale (Retina, 150%).
  - Prismo: oscillators (with each one's wavetable frame drawn live), filters and amp (with the
    envelope drawn), modulation (envelopes, LFOs with their value, macros, the 64-route matrix),
    effects (the twelve-slot rack, buses and split), a preset bar and a keyboard.
  - Prismo Kit: sixteen pads that light when hit, the picked pad's sound, and the step
    sequencer (patterns A-P, length, a grid to click, the playhead).
  - Prismo Sampler: the zone map, the picked zone's waveform and settings, the voice and
    filter, and Add sample / Remove zone.
  Every change made in an editor reaches the host as a gesture and its values, so the DAW
  records it; a kit's steps and a sampler's zones mark the project changed.
- **Prismo Sampler** as a plugin: multisampled instruments from the factory (Keys, Choir, made
  in code, saved by name) or from files and the editor (samples carried in the project).
- **Per-note modulation from the host** (CLAP polyphonic modulation) for the synth's oscillator,
  filter, envelope and LFO parameters, and NOTE_END events so hosts know when a voice is done.
- **Windows**: the plugin builds with MinGW (`make windows`), and its tests pass there.
- Tests: `make test` (170 checks) and `make gui-test` (96: every editor opened in an X window,
  clicked and dragged, at 1x and 2x, screenshots saved), clean under ASan and UBSan; the
  Windows build's tests pass under Wine; the VST3 build of all three passes Steinberg's validator
  in extensive mode (1611 tests).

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
