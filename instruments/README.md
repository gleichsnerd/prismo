# Prismo Instruments

Twenty-two instruments that are each one thing: strings, horns, reeds,
organs, drums, animals and drones, most of them physical models. Where
[Prism](../engine) is one synth that can be patched into almost anything,
these are what it can't be patched into. Portable C11, no dependencies.

```c
#include "prismo_instruments.h"

prismo_instrument *h = prismo_instrument_new("harp", 48000.f, 512);
prismo_instrument_set_by_id(h, "shimmer", 0.5f);
prismo_instrument_note_on(h, 60, 0.8f);
prismo_instrument_render(h, buffer, 512);      /* stereo, interleaved, float */
prismo_instrument_free(h);
```

## What's inside

| | |
|---|---|
| **Strings** | `harp`, `string` (a plucked string), `bowed`, `gurdy` (hurdy-gurdy, with drones and a buzzing bridge) |
| **Wind** | `brass` (bugle and its valved cousins), `carnyx` (a war horn with a beast's head), `shawm` (and crumhorns), `pipes` (war pipes with three drones), `tube` (reeds and a flute) |
| **Organs** | `positive` (a chapel organ, blown by bellows), `organ` (nine drawbars and a rotary speaker) |
| **Struck** | `struck` (bars of wood, metal and glass), `field` (snare, tabor, bass drum, timpani, frame drum), `forge` (the smithy as a drum kit) |
| **Animals** | `moo`, `goose`, `frogs` |
| **Electronics** | `drone` (four sources, sixteen ambient beds, its own delay and reverb), `vocoder`, `fm` (four operators), `chip` (a home computer's sound chip), `digital` (wave shaping and ring modulation) |

Each has a handful of controls, listed in [docs/parameters.md](docs/parameters.md)
and explained at the top of its source file. Nearly all share an envelope,
glide and a choice of poly, mono or legato. `presets/` has factory sounds, a
folder an instrument: plain JSON, control ids to values.

## Building

```sh
make            # build/libprismo_instruments.a and .so (or .dylib)
make test       # every instrument, every control at both ends, and the presets
make examples   # build/render_all <folder>: a phrase on each, as WAVs
make bench      # what a chord costs on each
make docs       # regenerate docs/parameters.md
```

## Using it

- **Timing.** Notes and changes land at the start of the next render. To put
  one on an exact frame, render up to that frame first.
- **Controls jump** to what they're set to. A host that lets someone turn a
  knob while a note sounds should glide the value over a few blocks.
- **Threading.** Calls on one instrument mustn't overlap; different
  instruments are independent. Rendering never allocates or waits.
- **The vocoder** speaks with what is already in the buffer, so render it
  with `prismo_instrument_render_add` over a voice.
- **The drone's samples.** `prismo_instrument_load_sample` copies a mono sound
  in; `prismo_instrument_load_stream` plays one the host keeps on disk.
- **Level.** A chord at full velocity can pass 1.0, some instruments by a
  lot: leave headroom, or put a limiter after them.

## Adding one

Write `src/<id>.c` with a `pi_desc` called `pi_<id>` at the bottom (`src/poly.h`
does most of that for a polyphonic one), add it to the list in
`src/instruments.c`, and run `make docs test`.

## Layout

| | |
|---|---|
| `include/prismo_instruments.h` | the whole public API |
| `src/instruments.c` | the list, and the API over any of them |
| `src/<id>.c` | an instrument each |
| `src/instrument.h` | what an instrument is made of |
| `src/voice.h`, `poly.h` | voices, envelopes, glide, tuning |
| `src/dsp.h`, `wave.h` | filters and noise; reeds, lips and bores |
| `presets/` | factory sounds |

License: GPL-3.0-or-later, as the rest of Prismo. The reeds of the shawm and the
pipes follow the Synthesis ToolKit (STK) by Perry R. Cook and Gary P. Scavone,
whose licence is in [src/STK-LICENSE.txt](src/STK-LICENSE.txt).
