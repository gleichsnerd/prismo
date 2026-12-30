# The patch format

A Prismo patch is a JSON file. The engine, the plugins, the DAW, Wish and
Pocketry all read and write it. There are three kinds, told apart by `module`:
a synth patch (`"prism"`), a kit (`"kit"`) and a sampler instrument (`"sampler"`).

## Synth patches

```json
{
  "version": 1,
  "module": "prism",
  "name": "Glass pad",
  "values": {
    "a_unison": 4,
    "a_detune": 9,
    "f1_type": 14,
    "f1_cutoff": 2400,
    "fx1_type": 15
  },
  "wavetables": {"a": "Formant", "b": "tables/my-table.wav"},
  "samples": {"c": {"file": "piano-c4.wav", "root": 60}}
}
```

| key | |
|---|---|
| `version` | The format's version: 1. |
| `module` | `"prism"`: the engine's module id (the name it had in Pocketry, kept so patches move between them). A patch without one is read as a synth patch. |
| `name` | A display name. |
| `values` | Parameters by id, as listed in [engine/docs/parameters.md](../engine/docs/parameters.md). Anything left out is at its default. Stepped parameters are stored as their number, so a patch doesn't change meaning if a label is renamed. |
| `wavetables` | Optional: a table for oscillator `a`, `b` or `c` (see below). An oscillator not named plays the built-in table. |
| `samples` | Optional: a sample for oscillator `a`, `b` or `c`, played when that oscillator's type is SAMPLE, GRANULAR or SPECTRAL (see below). |
| `noise` | Optional: a WAV for the noise source, played when its type is SAMPLE, by a path relative to the patch. |
| `lfo_shapes` | Optional: drawn shapes, by LFO number (`"1"` to `"10"`): each a list of points from -1 to 1 spread over one cycle, played when that LFO's shape is DRAWN. |
| `irs` | Optional: impulse responses, by effect slot (`"1"` to `"12"`): each a WAV by a path relative to the patch, played when that slot's effect is CONVOLVE. |
| `daw` | Optional: what a sound from a song of the DAW's has that the handheld app doesn't play and keeps for it: `samples`, `shapes` and `morphs`, as in [set-format.md](set-format.md). Written by the handheld app. |
| `converted_from` | Optional: what a converter made this patch from, and its notes on what didn't come across. |

The Python bindings, the converters and Pocketry read `noise`, `lfo_shapes`, `irs` and lists of zones. The
plugins and the DAW skip them so far.

A **wavetable** is one of:

- a factory table by name: `"Formant"` (Bell, Formant, Harmonics, Squeeze, Strands);
- a WAV file, by a path relative to the patch: `"tables/my-table.wav"`, or
  `{"file": "tables/my-table.wav", "frame_len": 1024}`. The single-cycle length
  comes from `frame_len`, else the file's `clm` chunk, else 2048;
- audio carried in the patch: `{"frame_len": 2048, ...}` plus the
  [carried audio](#carried-audio) keys, mono, `frame_len` samples per frame.

A **sample** is one of:

- a WAV file: `"piano-c4.wav"` or `{"file": "piano-c4.wav", "root": 60}`;
- audio carried in the patch: `{"root": 60, ...}` plus the carried audio keys,
  mono or stereo;
- a list of zones, for a multisample:
  `[{"path": "samples/C3.wav", "root": 48, "lo": 0, "hi": 54, "vlo": 0, "vhi": 1}, ...]`, each a WAV with the
  keys (`lo` to `hi`) and velocities (`vlo` to `vhi`, 0-1) it plays.

`root` is the MIDI note the sample sounds at its own speed (default 60).

## Kits

A kit is everything Prismo Kit needs: the kit's values, its sixteen pads and
its sixteen patterns.

```json
{
  "version": 1,
  "module": "kit",
  "name": "Starter",
  "values": {"volume": -9, "swing": 0.5, "steps_per_beat": 2, "sequencer": 1, "pattern": 1},
  "pads": [
    {"name": "Kick", "note": 36, "values": {"model": 1, "decay": 0.6, "level": 0}},
    {"name": "Tone", "note": 37, "values": {"model": 0},
     "layers": [{"file": "tone.wav", "vel_lo": 0, "vel_hi": 1, "take": 0}]}
  ],
  "patterns": [
    {"length": 16, "steps": [[0, 0, 1, 1, 0, 1, 0], [0, 8, 0.9, 1, 0, 1, 0]]}
  ]
}
```

| key | |
|---|---|
| `module` | `"kit"`. |
| `values` | The kit's parameters ([kit/docs/parameters.md](../kit/docs/parameters.md), less `tempo`, which the host sets), plus the plugin's `sequencer` (0 off, 1 follow the host, 2 free run) and `pattern` (1-16). |
| `pads` | Up to sixteen pads, in order. Each has a `name`, the MIDI `note` that plays it, its `values` (the pad parameters, plus `model`: 0 Sample, 1 Kick, 2 Snare, 3 Clap, 4 Hat, 5 Tom, 6 Rim, 7 Cymbal, 8 Cowbell, 9 Shaker) and optional sample `layers`. A pad left out keeps the starter kit's sound. |
| `layers` | A pad's samples: each a WAV `file` beside the kit or carried audio, with the velocities it answers (`vel_lo`, `vel_hi`, 0-1) and its `take` (layers sharing a range with takes 1, 2, 3 ... take turns; take 0 always plays). Set the pad's `model` to 0 to play them. |
| `patterns` | Up to sixteen patterns, in order: `length` in steps (1-64) and the steps that play, each `[pad, step, velocity, chance, flam, ratchet, nudge]` (velocity and chance 0-1, flam 0 or 1, ratchet 1-8, nudge -0.5 to 0.5 of a step). |

## Sampler instruments

An instrument for Prismo Sampler: its values, its samples and its zones.

```json
{
  "version": 1,
  "module": "sampler",
  "name": "Felt piano",
  "values": {"volume": -4, "amp_release": 0.4, "filter": 2, "cutoff": 6000},
  "builtin": "Keys",
  "samples": [{"name": "felt C4", "file": "felt-c4.wav"}],
  "zones": [
    {"sample": 0, "root": 60, "key_lo": 54, "key_hi": 66, "vel_lo": 0, "vel_hi": 1,
     "loop_mode": 0, "rr_group": 0, "rr_slot": 0, "choke_group": 0}
  ]
}
```

| key | |
|---|---|
| `values` | The sampler's parameters ([sampler/docs/parameters.md](../sampler/docs/parameters.md)). |
| `builtin` | Optional: a factory instrument (`"Keys"`, `"Choir"`) whose samples come first, made by the plugin, not stored. Its zones are not implied: list the ones wanted in `zones`. |
| `samples` | The instrument's own samples, after any built-in ones: each a WAV `file` beside the patch or [carried audio](#carried-audio), with a `name`. |
| `zones` | Which sample plays where, with every setting of [`prismo_sampler_zone`](../sampler/include/prismo_sampler.h) by its field name: `sample` (its number, built-in samples first), `root`, `tune`, `key_track`, `key_lo`, `key_hi`, `vel_lo`, `vel_hi` (0-1), the four fades, `gain_db`, `pan`, `start`, `end`, `loop_mode` (0 off, 1 forward, 2 ping-pong, 3 sustain), `loop_start`, `loop_end`, `loop_fade` (frames), `trigger` (0 attack, 1 release), `release_decay_db`, `one_shot`, `rr_group`, `rr_slot`, `choke_group`. Fields left out take the zone defaults. |

## Carried audio

Sound kept inside a patch, so it never depends on a file staying where it was
(the plugins save projects this way):

```json
{"channels": 2, "rate": 48000, "frames": 24000, "f32": "AAAAAPa2Iz0..."}
```

`f32` is the samples as 32-bit little-endian floats, interleaved, in base64.
`frames` (optional) must agree with it. `rate` 0 means the player's own rate.

## Rules

- **Readers ignore keys they don't know**, at the top level and in `values`,
  so newer patches still load in older builds (unknown parameters are
  skipped).
- **A file that isn't there is skipped**, not fatal: the oscillator plays its
  built-in table, the layer is left out, and the rest of the patch loads.
- **Ids never change meaning.** A parameter that has to work differently gets
  a new id; the old one keeps being read (and mapped) for as long as patches
  using it exist.
- **New keys are additive**, and optional like `wavetables`.
- Writers may store only the values that differ from the default. The plugins
  store every value, so a saved project keeps its sound even if a later
  release changes a default.
