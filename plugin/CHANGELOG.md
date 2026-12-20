# Changelog

## 0.1.0

- Prismo as a CLAP instrument: one stereo out, one note port (CLAP, MIDI, MPE),
  note expressions (tuning, pressure, brightness), every engine parameter with
  stable hashed ids and named choices, host tempo, and state saved as a Prismo patch.
- Events placed to the frame; any block size; loads state while playing.
- `make install` for Linux and Mac (a universal, ad-hoc signed bundle).
- A test host (tests/test_host.c): 64 checks, clean under ASan and UBSan.
