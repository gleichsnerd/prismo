# Changelog

## Unreleased

- The shawm keeps its own note. Its reed overblew on most notes, so the octave above drowned the note and it
  sounded shrill. It also speaks when played softly now. The crumhorn is unchanged.
- The presets are about as loud as each other, and as Prism's sounds: they ranged over 30 dB. Only `level` changed,
  in 42 of the 61. A project made with one before keeps the level it had.

## 0.1.0

First release. These instruments were part of Pocketry and now live here,
sounding exactly as they did.

- Twenty-two instruments: harp, string, bowed, hurdy-gurdy, bugle, carnyx,
  shawm, war pipes, tube, positive organ, organ, struck bars, field drums,
  forge, moo, goose, frogs, drone, vocoder, FM, chip and digital.
- One C API over all of them: controls with ranges, notes, bend, per-note
  bend, tunings, a voice limit, tempo, and readouts for pictures.
- The drone plays four samples, from memory or streamed by the host.
- 61 factory presets.
