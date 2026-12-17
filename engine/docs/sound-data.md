# Sound data

Parameters describe a patch; some sounds also need data: wavetables, samples,
drawn LFO shapes, impulse responses. The public API takes each as plain
floats and copies it. All loaders allocate, so call them between renders.

## Wavetables

```c
prismo_load_wavetable(p, PRISMO_OSC_A, frames, 2048, 64);   /* 64 cycles of 2048 samples */
```

A table is single cycles back to back. The cycle length is a power of two
from 64 to 4096 (each cycle is resampled to 2048 internally); up to 256
cycles are used. The engine keeps every cycle at ten octave levels, each band-
limited to what it can carry, so a table needs no preparation. DC is removed.

In Python, `load_wavetable_file(osc, path)` reads a WAV and takes the cycle
length from its `clm ` chunk (the `<!>2048` marker most wavetable editors
write), else 2048.

## Samples

An oscillator plays a sample when its TYPE is SAMPLE, GRANULAR or SPECTRAL.

```c
prismo_zone zones[2] = {
    /* root, keys lo-hi, velocities lo-hi, start, length, rate */
    {48.f, 0.f, 54.f, 0.f, 1.f, 0,     96000, 48000.f},
    {60.f, 55.f, 127.f, 0.f, 1.f, 96000, 96000, 48000.f},
};
prismo_load_sample(p, PRISMO_OSC_B, zones, 2, audio, 192000);
```

All zones share one mono buffer; each names its stretch of it, the note it
sounds at its own speed (`root`), and the keys and velocities it answers.
Where zones overlap, the one nearest in velocity, then in pitch, plays. Up to
128 zones (a sampled piano with velocity layers fits).

For a stereo recording, pass the mid as `audio` and the side,
`(left - right) / 2`, to `prismo_load_sample_side`: the engine plays them back as
stereo. `prismo_load_sample_simple` does all of this for one sample across
the keyboard, mono or stereo.

The noise source takes a sample of its own (`prismo_load_noise`, and
`prismo_load_noise_side`), played when NOISE TYPE is SAMPLE.

## Drawn LFOs and impulse responses

```c
float shape[] = {0.f, 1.f, 0.2f, -1.f};
prismo_draw_lfo(p, 3, shape, 4);                  /* LFO 4, when its SHAPE is DRAWN */
prismo_load_impulse(p, 0, ir, frames, 2, 48000.f); /* FX 1, when its TYPE is CONVOLVE */
```

A drawn shape is any number of points from -1 to 1, spread evenly across a
cycle and joined with straight lines. An impulse response is mono or stereo;
it's resampled to the synth's rate and cut to the longest the limits allow
(`prismo_set_limits`). Without one, CONVOLVE plays as REVERB.

## The engine's messages

Underneath, every loader sends the engine one float buffer whose first value
says what it is (`src/engine_protocol.h`):

| message | layout |
|---|---|
| wavetable A / B / C | `[7178 / 7179 / 7190, cycle length, samples…]` |
| wavetable, built on a background thread | `[7197 + osc, cycle length, samples…]`, then `[7196]` swaps in every finished one |
| sample map | `[7191, osc, zones, zones × (root, key lo, key hi, vel lo, vel hi, start, length, rate), audio…]` |
| a sample's side | `[7200, osc, side…]` |
| noise sample / its side | `[7192, rate, audio…]` / `[7201, 0, side…]` |
| drawn LFO | `[7193, lfo, points…]` |
| impulse response | `[7194, slot, channels, rate, samples…]` |
| device limits | `[7195, max unison, max IR seconds, worker threads]` |

A host that streams long samples from disk (Pocketry does) passes
`[-7301, stream]` in place of the audio and serves the stream's blocks
through the ABI's `pk_host` (see `src/pocketry/pocketry.h`). The public API
here keeps everything in memory.
