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
  don't alias. POSITION scans the frames.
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
(flips each note) and a constant one.

**LFOs** run FREE (one for all notes), per NOTE, or ONCE (one cycle a note,
then held); shapes are sine, triangle, saws, square, stepped and smooth
random, a drawn shape (`prismo_draw_lfo`), and the Lorenz and Rössler
attractors for slow, never-repeating motion. Any LFO can sync to the tempo.

**The matrix** has 64 routes. Each has a SOURCE, a DEST (any of 266 targets:
oscillator, filter, envelope, LFO, effect knobs…), an AMOUNT (1 sweeps the
whole range, logarithmically where the control is), an AUX source it is
multiplied by (velocity-scaled LFO depth, macro-controlled amounts), a CURVE
that bends the source, and BIPOLAR. Modulation is worked out every 32 samples
per voice and smoothed. Routes into the effects follow the newest note.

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

## The engine and its host

The engine (`src/engine.c` and the files beside it) is written as a module in a small plugin ABI
(`src/pocketry/pocketry.h`, from the Pocketry framework it was born in): a
parameter table, `create`, `set_param`, `process`, `event`, `load_sample`
and `readout`. `src/prismo_engine.c` is a minimal host for that one module: it keeps
parameter targets and glides them every 64 frames as a full host would,
queues note events for the next render, and packs sound data into the
engine's messages. Hosts that already speak the ABI (Pocketry does) load the
engine directly.
