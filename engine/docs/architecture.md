# How Prismo Engine is put together

```
 per voice (up to 8, spread over worker threads if allowed)                     once, after the voices
┌───────────────────────────────────────────────────────────────────────┐    ┌──────────────────────────────┐
│  A ─┐                                                                 │    │  RACK DRIVE                  │
│  B ─┼─ ROUTE ─► F1 ─┐ (serial: F1 ► F2;    ─► amp env ─► pan ─────────┼──► │  12 slots, in order, each on │
│  C ─┤  each:  ─► F2 ─┘  parallel: side by     (ENV 1)                 │    │  MAIN, BUS 1/2, LOW/MID/HIGH │
│ SUB─┤  F1, F2,         side, summed)                                  │    │  or M/S                      │
│NOISE┘  both, DIRECT ──────────────────────────────►                   │    │  ─► LEVEL ─► OUTPUT          │
│                                                                       │    └──────────────────────────────┘
│  ENV 2-4, LFO 1-10 (per note), 64-route matrix, ticking every 32 samples │
└───────────────────────────────────────────────────────────────────────┘
```

## A voice

**Sources.** Oscillators A, B and C each play one of four kinds of sound,
chosen by their TYPE:

- **WAVETABLE**: up to 256 single-cycle frames, kept at ten octave levels
  (each holding only the harmonics it can carry below Nyquist), so high notes
  don't alias. POSITION scans the frames,
  and MORPH goes from this table to a second one, if it's been given one.
- **SAMPLE**: a sample map of up to 128 zones over keys and velocities, with
  loop (forward or bounce), start and key tracking. A stereo recording keeps
  its side and plays it back beside the middle.
- **GRANULAR**: grains of the sample; POSITION is where, WARP the grain size,
  WARP 2 the density, BLEND the spray.
- **SPECTRAL**: a wavetable made from the sample's spectrum at the harmonics
  of its root, scanned by POSITION.

Each oscillator has unison (up to 16 copies, spread across DETUNE and WIDTH),
and two warps from eighteen modes: bend, sync, PWM, asymmetry, mirror, flip,
quantize, phase distortion, self-FM, FM / AM / ring from another source, fold,
drive, low and high pass, even/odd, deep FM.

The **sub** follows oscillator A's pitch (or the key) up to two octaves either
way; the **noise** is coloured white noise or a sample of its own.

**Routing and filters.** Every source has a ROUTE: filter 1, filter 2, both,
or straight past them. The filters run SERIAL (F1 into F2) or PARALLEL. Each
is one of seventeen kinds, with drive, key tracking, a dry/wet MIX, a VAR
whose meaning depends on the kind (a peak's gain, a formant's vowel, a comb's
damping, a ladder's bass) and SPREAD (left and right cutoffs apart).

**Amplitude.** ENV 1 is the amp envelope: attack, hold, decay, sustain,
release, each segment with a curve; RISE and FALL add slow swells.

## Modulation

Sources: four envelopes, ten LFOs, eight macros, velocity, key, two per-note
randoms, pressure, slide, pitch bend, the mod wheel, rise and fall, alternate
(flips each note), a constant one, and the voice's own sound: OSC A, B and C,
SUB, NOISE, FILTER 1 and FILTER 2.

**LFOs** run FREE (one for all notes), per NOTE, or ONCE (one cycle a note,
then held); shapes are sine, triangle, saws, square, stepped and smooth
random, a drawn shape (`prismo_draw_lfo`), and the Lorenz and Rössler
attractors for slow, never-repeating motion. Any LFO can sync to the tempo. With FAST on, RATE goes 25 times higher, up to
1000 Hz, unless the LFO is synced.

**The matrix** has 64 routes. Each has a SOURCE, a DEST (any of 269 targets:
oscillator, filter, envelope, LFO, effect knobs…), an AMOUNT (1 sweeps the
whole range, logarithmically where the control is), an AUX source it is
multiplied by (velocity-scaled LFO depth, macro-controlled amounts), a CURVE
that bends the source, and BIPOLAR. Modulation is worked out every 32 samples
per voice and smoothed, or every 4 when the voice has a FAST LFO or its own
sound as a source, which costs about three times as much. Routes into the effects follow the newest note.

## The rack

After the voices are summed, **twelve effect slots** run in order. Each slot
has a TYPE, a MIX, up to eight knobs (A-H, whose meaning depends on the
effect: see the top of `src/fx/fx.h`), an output level, a low and high cut
on its input and on its wet signal alone, and a PLACE:

- **MAIN**: in the main chain.
- **BUS 1 / BUS 2**: on a send bus, fed by BUS SEND (everything) or by each
  source's own send; buses return after the main chain or into it.
- **LOW / MID / HIGH**: on one band of a three-way split of the main chain
  (SPLIT LOW / SPLIT HIGH set the joins).
- **M / S**: on the mid or the side of the main chain.

The time effects (reverb, hall, convolution, delay, chorus, flanger, phaser,
dimension, frequency shifter) keep the dry sound whole up to half MIX and
bring the wet up to full by then; the others crossfade. Each slot owns its
memory from the start, so switching an effect allocates nothing on the audio
thread.

## Real-time rules

- Nothing on the render path allocates, locks or makes a system call. The
  loaders (`prismo_load_*`) do allocate: call them between renders.
- A wavetable can also be built on a background thread and swapped in at a
  block boundary (the engine's "later" messages; see
  [sound-data.md](sound-data.md)).
- With `prismo_set_limits(p, …, worker_threads)`, voices are spread over that
  many worker threads beside the rendering thread; the rack always runs on
  the rendering thread.

## The source

`include/prismo_engine.h` is the whole public API, and `src/prismo_engine.c`
implements it over the engine: it keeps each parameter's target and glides
continuous ones every 64 frames, queues note events for the next render, and
checks what it is handed before calling the engine (`src/internal.h`, every
function there prefixed `pe_`).

| where | what |
|---|---|
| `engine.c` | making an engine, events, settings, readouts |
| `params.[ch]` | every control, and their layout in the engine's `p[]` |
| `process.c` | one block: modulation, the voices, the buses, the rack |
| `voice.c`, `poly.h` | a note: which voice it gets, then oscillators, sub, noise, filters, amp |
| `osc/` | an oscillator's setup each block, wavetable and sample rendering, warps, granular, spectral |
| `filter.[ch]` | the voice filters |
| `modulation.[ch]` | envelopes, LFOs, the matrix's routes |
| `workers.c` | voices on worker threads |
| `data/` | wavetables (built now or in the background), sample maps, streaming |
| `fx/` | the rack: a slot (`fx.c`) and one file per effect |
| `dsp/`, `util/` | small DSP helpers, SIMD, wavetable making, threads |

The engine began inside [Pocketry](https://github.com/gleichsnerd/pocketry),
a synth framework for handheld game consoles, as a module in its plugin ABI;
it no longer depends on it. Pocketry now plays it through this API.
