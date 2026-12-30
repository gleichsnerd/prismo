# Prismo Sampler

**A multisampling instrument in portable C.** Zones by key and velocity with
crossfades, round robins, loops, release triggers and choke groups; samples in
memory or streamed from disk. No dependencies beyond the C standard library,
real-time safe, and free software (GPLv3+). It is the engine behind the
Sampler in Prismo, the DAW, and the pads of its drum kit.

```c
#include "prismo_sampler.h"

prismo_sampler *s = prismo_sampler_new(48000.f, 512);
int piano = prismo_sampler_add_sample(s, audio, frames, 2, 44100.f); /* stereo, interleaved */

prismo_sampler_zone z;
prismo_sampler_zone_init(&z, piano);        /* every key and velocity */
z.root = 60;
z.loop_mode = PRISMO_SAMPLER_LOOP_SUSTAIN;
z.loop_start = 90000, z.loop_end = 180000, z.loop_fade = 4800;
prismo_sampler_add_zone(s, &z);

prismo_sampler_note_on(s, 64, 0.8f);
prismo_sampler_render(s, buffer, 512);      /* stereo, interleaved, float */
prismo_sampler_free(s);
```

## What's inside

| | |
|---|---|
| **Samples** | Mono or stereo, at any rate. Held in memory with band-limited copies at 1/2, 1/4, 1/8 and 1/16 of their rate, so a sample pitched up octaves stays clean; or **streamed**: the host hands over blocks as they're needed, the same way Prismo Engine streams. |
| **Zones** | Up to 4096, each a key range and a velocity range with **equal-power crossfades** at either edge, a root, tuning and key tracking, level and pan, and the stretch of the sample it plays. A note plays every zone it falls in: layers come free. |
| **Round robin** | Zones that share a group take turns: in order, at random, or at random but never the same one twice. |
| **Loops** | Forward, ping-pong, or **sustain** (loop while the key is held, then play on to the end), with a crossfade into the loop start for seamless loops. |
| **Drums** | One-shots that ignore note off, and **choke groups**: a closed hat cuts the open one, with a 5 ms fade rather than a click. |
| **Release triggers** | Zones that play on note off, for key-up noises and release tails, quieter the longer the key was held. |
| **Voice** | Amp and filter envelopes (attack, hold, decay, sustain, release); a filter (low pass 12 and 24 dB, high pass, band pass, notch) with key tracking, velocity and envelope amounts; glide; start offset by velocity; sustain pedal; pitch bend. |
| **Shapes** | A zone can differ from the instrument in its envelopes, filter and velocity response, or begin a little later, as SoundFont and SFZ zones do (`prismo_sampler_shape_zone`). The instrument's own controls still move every zone. |
| **Motion** | LFOs and a pitch envelope for each zone (`prismo_sampler_move_zone`), and what wheels, pedals, pressure, velocity and the key do to it (`prismo_sampler_route_zone`, `prismo_sampler_control`). |
| **Fonts** | A reader for other programs' instruments, SoundFonts (`.sf2`, `.sf3`) and `.sfz` files (`prismo_fonts.h`): what's in one, where its recordings are, and how each is played. It gives them to a sampler with their envelopes, vibrato, wheels and pedals. Undoing FLAC, MP3 and Ogg is left to the host. |
| **Performance** | Up to 256 voices; the oldest released voice is stolen first, with a fade. Hermite interpolation at high quality, linear at draft. 64 looping stereo voices take about 7% of one core (`make bench`). Nothing on the audio path allocates or locks. |

Every parameter is in [docs/parameters.md](docs/parameters.md).

## Building

```sh
make            # build/libprismo_sampler.a and .so (or .dylib)
make test       # the tests
make sanitize   # and again, under the address and undefined behaviour sanitizers
make examples   # build/render_keys: builds a small multisampled instrument and writes keys.wav
make bench      # how much of a core 64 voices take
make docs       # regenerate docs/parameters.md
```

It needs only a C11 compiler. `src/` stands alone: leave `fonts/` out where there are no files to read,
as the web demo does.

`web/build.sh` builds a playable demo page: the sampler compiled to WebAssembly with four
instruments made in code (keys with layers and round robins, a drum kit with choke groups, a
looping pad, and an aliasing test), a keyboard or pads, and a zone map that lights up as you
play. It needs clang's wasm32 target and a WASI libc; `node web/smoke.mjs` runs every demo
without a browser.

## Using it

- **Threading.** Call everything from one thread. Adding samples allocates
  (and builds the band-limited copies), so do it between renders, never in a
  real-time callback. Rendering never allocates and never waits.
- **Streaming.** `prismo_sampler_set_streams` takes the same callbacks as
  Prismo Engine's `prismo_set_streams`: `block` must return at once, NULL for a
  block not in yet (it plays as silence and is counted in
  `PRISMO_SAMPLER_READ_STARVED`). Keep the first second of each sample in
  memory on the host side so notes start straight away.
- **Editing.** `prismo_sampler_set_zone` changes a zone while it plays: voices
  pick up new loop points and level. `prismo_sampler_clear` drops everything.
- **Levels.** A zone's level is `gain_db`; velocity scales it by
  `1 - vel_amp + vel_amp × velocity²`; the `volume` and `pan` parameters glide
  rather than jump.

## Layout

| | |
|---|---|
| `include/prismo_sampler.h` | the sampler's public API |
| `include/prismo_fonts.h` | the font reader's |
| `src/sampler.c` | lifetime, notes, voice allocation, the render loop |
| `src/zones.c` | checking zones; choosing what a note plays: ranges, crossfades, round robin |
| `src/routes.c` | what moves in a zone: LFOs, and routes from wheels, pedals, velocity and the key |
| `src/voice.c` | one voice: pitch and glide, loops, envelopes, filter |
| `src/sample.c` | samples in memory and on streams, their band-limited copies, reading them |
| `src/params.c` | the parameter table |
| `fonts/fonts.c`, `fonts/give.c` | the font reader's calls: opening, choosing, handing to a sampler or to another language |
| `fonts/sf2.c`, `fonts/modulators.c` | SoundFonts, and their modulators |
| `fonts/sfz.c`, `fonts/text.c`, `fonts/moves.c`, `fonts/beside.c` | .sfz files: their text, what moves, and finding the recordings beside them |
| `fonts/memory.c`, `fonts/disk.c` | memory that's let go all at once; files with names in any alphabet |
| `tests/` | the tests (`make test`) |

License: GPL-3.0-or-later, as the rest of Prismo.
