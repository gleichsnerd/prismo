# Set format

A Prismo set (a DAW project) is a JSON file. Version 1:

```json
{
  "version": 1,
  "name": "First light",
  "tempo": 112.0,
  "beats_per_bar": 4,
  "loop_start": 0.0,
  "loop_end": 16.0,
  "looping": true,
  "metronome": false,
  "next_id": 9,
  "tracks": [
    {
      "id": 1,
      "name": "Pad",
      "color": 0,
      "instrument": { "kind": "prism", "patch": "Glass pad", "values": [["f1_cutoff", 2400.0]] },
      "volume": -9.0,
      "pan": 0.0,
      "mute": false,
      "solo": false,
      "clips": [
        {
          "id": 5,
          "name": "Chords",
          "start": 0.0,
          "length": 16.0,
          "notes": [{ "key": 57, "start": 0.0, "length": 3.75, "velocity": 0.7 }]
        }
      ]
    }
  ]
}
```

- Times are in **beats** (quarter notes): a clip's `start` from the start of
  the set, a note's `start` from the start of its clip. Notes past a clip's
  `length` don't play; a note that runs past it is cut at the clip's end.
- `volume` is in dB (-60 and below is silent); `pan` runs -1 (left) to 1.
- `color` indexes the DAW's track colours. `id`s are unique across tracks and
  clips; `next_id` is the next one to hand out.
- `instrument` is one of:
  - `{"kind": "prism", "patch": NAME or null, "values": [[ID, VALUE], ...]}`:
    Prism with a factory patch (or Init, for null), then any values on top, by
    the engine's parameter ids.
  - `{"kind": "kit"}`: Prismo Kit's synthesized kit, pads by note from C1 (36).
  - `{"kind": "sampler", "instrument": "Keys"}`: Prismo Sampler with a
    built-in instrument (`Keys` or `Choir`).
- A reader refuses a `version` newer than it knows.
