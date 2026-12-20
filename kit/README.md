# Prismo Kit

**A drum machine engine in portable C.** Sixteen pads that play drums
synthesized on the spot or your own samples, a strip on every pad, choke
groups, and a step sequencer with velocity, chance, flams, ratchets, nudge and
swing, every hit placed to the frame. Real-time safe, no dependencies beyond
the C standard library and Prismo Sampler (built in), and free software
(GPLv3+). It is the engine behind the drum kit in Prismo, the DAW.

```c
#include "prismo_kit.h"

prismo_kit *k = prismo_kit_new(48000.f, 512);    /* sixteen pads, a ready kit */

prismo_kit_trigger(k, 0, 1.f);                     /* hit the kick now */

prismo_kit_step on = {1.f, 1.f, 0, 1, 0.f};        /* velocity, chance, flam, ratchet, nudge */
for (int s = 0; s < 16; s += 4) prismo_kit_set_step(k, 0, 0, s, &on);   /* four on the floor */
prismo_kit_set_by_id(k, "swing", 0.58f);
prismo_kit_play(k, 1);

prismo_kit_render(k, buffer, 512);                 /* stereo, interleaved, float */
prismo_kit_free(k);
```

## What's inside

| | |
|---|---|
| **Pads** | Sixteen, each a **synthesized drum** or **samples**. A new kit starts as Kick, Rim, Snare, Clap, Closed hat, Open hat, three toms, Crash, Ride, Cowbell, Shaker, Boom, Snare 2 and Pedal hat, mapped from C1 up. |
| **Drum models** | Kick, snare, clap, hat, tom, rim, cymbal, cowbell, shaker. Each reads tune, decay, tone and snap its own way: a kick's tone is how far its pitch falls, a clap's snap how far apart its claps are. The metal is band-limited, so high hats don't alias. |
| **Samples** | Velocity layers and round robin takes on any pad, from memory or streamed from disk, played by [Prismo Sampler](../sampler). |
| **The strip** | On every pad: filter (low, high or band pass), drive, level, pan, two sends, velocity to level, mute and solo. Level, pan and sends glide rather than jump. |
| **Playing** | Choke groups across pads (a closed hat cuts the open one with a 5 ms fade), one-shot or gate, up to eight voices a pad, MIDI notes mapped per pad. |
| **Sequencer** | Sixteen patterns of up to 64 steps. Every step has velocity, **chance**, **flam**, **ratchet** (up to 8 hits) and **nudge**. Swing; 2, 3, 4, 6 or 8 steps a beat; a queued pattern takes over at the end of the one playing; a host can lock it to its own clock with `prismo_kit_locate`. Hits land on the exact frame, whatever the block size. |
| **Outputs** | The main mix, two sends (post-fader) and a stem per pad, all from one call. The stems add up to the main mix. |
| **Cost** | A very busy kit (all sixteen pads on every other step at 174 BPM, four of them sampled, filter and drive on everywhere) takes about 12% of one core (`make bench`). Nothing on the audio path allocates or locks. |

Every parameter is in [docs/parameters.md](docs/parameters.md).

## Building

```sh
make            # build/libprismo_kit.a and .so (or .dylib), with the sampler inside
make test       # the tests
make examples   # build/render_beat: programs two patterns and writes beat.wav
make bench
make docs       # regenerate docs/parameters.md
```

It needs only a C11 compiler, and `../sampler` beside it (as in this repo).

## Using it

- **Threading.** One thread for everything. Adding sample layers allocates,
  so do it between renders; rendering never allocates or waits.
- **Timing.** The sequencer keeps its own clock at the `tempo` parameter. To
  follow a host instead, call `prismo_kit_locate(k, beat)` before each render
  with the host's position in beats.
- **Choke groups.** Pads that share a nonzero `choke` cut each other. The
  starter kit puts the three hats in group 1.
- **Layers.** `prismo_kit_pad_add_layer(k, pad, audio, frames, channels, rate,
  vel_lo, vel_hi, take)`: layers with the same velocity range and takes 1, 2,
  3 ... take turns; take 0 always plays.

## Layout

| | |
|---|---|
| `include/prismo_kit.h` | the whole public API |
| `src/kit.c` | lifetime, the render loop, hits placed to the frame, the strips, outputs |
| `src/pads.c` | pads: models, sample layers, hits, chokes |
| `src/models.c` | the synthesized drums |
| `src/sequencer.c` | patterns, and the hits they make in a stretch of time |
| `src/params.c` | the pad and kit parameter tables |
| `tests/` | the tests (`make test`) |

License: GPL-3.0-or-later, as the rest of Prismo.
