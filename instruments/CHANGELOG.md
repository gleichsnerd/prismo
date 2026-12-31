# Changelog

## Unreleased

- The Synthesis ToolKit (STK) licence goes with the shawm and the pipes, whose reeds follow it.

## 0.2.0

- The drone's shimmer no longer runs away. With a long decay in a small room, or anything off centre in the
  sound, each octave up came back louder than it went in, for ever. The two presets that use it stay within
  a quarter of a decibel of where they were.
- The drone's grains stop at the end of a sample shorter than they are. They read on past it, up to 500 times too loud.
- The drone's echo and comb can't read one sample past the end of their memory, which they did very rarely.
- Struck bars keep their level when they're bent or glide. Down an octave used to double it.
- Bends are held to 96 semitones, velocity, pressure and slide to 0..1, and numbers that aren't are ignored.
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
