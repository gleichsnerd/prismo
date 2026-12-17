# The patch format

A Prismo patch is a JSON file. The engine, the plugin, the DAW, Wish and
Pocketry all read and write it.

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
  "wavetables": {"a": "Formant", "b": "tables/my-table.wav"}
}
```

| key | |
|---|---|
| `version` | The format's version: 1. |
| `module` | `"prism"`: the engine's module id (the name it had in Pocketry, kept so patches move between them). |
| `name` | A display name. |
| `values` | Parameters by id, as listed in [engine/docs/parameters.md](../engine/docs/parameters.md). Anything left out is at its default. Stepped parameters are stored as their number, so a patch doesn't change meaning if a label is renamed. |
| `wavetables` | Optional: for oscillator `a`, `b` or `c`, a factory table by name or a WAV path relative to the patch. |

## Rules

- **Readers ignore keys they don't know**, at the top level and in `values`,
  so newer patches still load in older builds (unknown parameters are
  skipped).
- **Ids never change meaning.** A parameter that has to work differently gets
  a new id; the old one keeps being read (and mapped) for as long as patches
  using it exist.
- **New keys are additive.** Samples, drawn LFO shapes and impulse responses
  will join as optional keys like `wavetables`, by path, when the first tool
  needs them.
- Writers should store only values that differ from the default.
