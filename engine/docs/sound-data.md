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

Building the octave levels takes a while on a small device (a fifth of a
second for 64 frames on a handheld). `prismo_load_wavetable_later` builds the
table on a thread of its own while the oscillator keeps playing its old one;
`prismo_commit_wavetables` swaps in every table that is ready (call it every
block if you like), and `prismo_wavetables_pending` says how many are still
being built.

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
prismo_draw_lfo(p, 3, shape, 4);                  /* LFO 4, when its SHAPE i## Streaming

Long samples can stay on disk. The host keeps a few blocks of each sound in
memory and lends them to the engine through a `prismo_streams`:

```c
static const float *my_block(void *user, int stream, int block);  /* NULL: not in yet */
static int my_frames(void *user, int stream);
prismo_streams s = {4096, my_state, my_block, my_frames};
prismo_set_streams(p, &s);
prismo_load_sample_stream(p, PRISMO_OSC_B, zones, 2, stream_id);
```

`block` is called on the audio thread, so it must never wait: return NULL for
a block that isn't in yet (it plays as silence) and fetch it, and the blocks
after it, for next time. A pointer it returns must stay good until the render
call it was asked in returns. `prismo_load_sample_side_stream`,
`prismo_load_noise_stream` and `prismo_load_noise_side_stream` do the same
for the other loaders. SPECTRAL needs the sample in memory: a streamed one
plays nothing in that mode.
