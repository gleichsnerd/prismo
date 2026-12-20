# Changelog

## 0.1.0

The first piece of the DAW: the Timeline.

- Tracks playing Prism (factory patches or Init), Prismo Kit, or Prismo
  Sampler (Keys, Choir), each with volume, pan, mute and solo.
- MIDI clips on a timeline: create, move across tracks, resize, delete,
  duplicate. A piano roll to add, move, resize and delete notes, and play the
  track from its keys; a Kit track names its pads.
- Transport: play, pause, stop, loop (set by dragging the ruler), click, tempo.
- Undo and redo; sets saved and opened as JSON; bounce to WAV, also from the
  command line (`--bounce`).
- iced 0.14 UI; cpal audio with a lock-free player; the C engines built in.
