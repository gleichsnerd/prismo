/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* prismo_instruments.h -- Prismo Instruments: physical models, period
 * instruments, drones and animals, in portable C.
 *
 * Where Prism is one synth that can be patched into most things, these are
 * each one thing: a harp, a hurdy-gurdy, a war horn, a pond of frogs. Every
 * one has its own few controls and is played the same way.
 *
 *     prismo_instrument *h = prismo_instrument_new("harp", 48000.f, 512);
 *     prismo_instrument_set_by_id(h, "shimmer", 0.5f);
 *     prismo_instrument_note_on(h, 60, 0.8f);
 *     prismo_instrument_render(h, buffer, 512);     // stereo, interleaved, float
 *     prismo_instrument_free(h);
 *
 * Threading: call everything from one thread, or keep calls on one
 * instrument from overlapping. Rendering never allocates and never waits.
 * Notes and changes land at the start of the next render, so a host that
 * wants them on the frame renders up to that frame first. Controls jump to
 * their new value: glide them from the host if they're moved while sounding.
 */
#ifndef PRISMO_INSTRUMENTS_H
#define PRISMO_INSTRUMENTS_H

#ifdef __cplusplus
extern "C" {
#endif

#if defined(PRISMO_INSTRUMENTS_SHARED) && defined(_WIN32)
#define PRISMO_INSTRUMENTS_API __declspec(dllexport)
#elif defined(PRISMO_INSTRUMENTS_SHARED)
#define PRISMO_INSTRUMENTS_API __attribute__((visibility("default")))
#else
#define PRISMO_INSTRUMENTS_API
#endif

#define PRISMO_INSTRUMENTS_VERSION "0.1.0"

typedef struct prismo_instrument prismo_instrument;

/* ---- what there is ----------------------------------------------------- */

enum {
    PRISMO_INSTRUMENT_LOG = 1,     /* a knob should move through the range logarithmically */
    PRISMO_INSTRUMENT_STEPPED = 2, /* whole numbers: it goes from one to the next */
    PRISMO_INSTRUMENT_TOGGLE = 4   /* 0 or 1 */
};
typedef struct prismo_instrument_param {
    const char *id;    /* stable, for files: "shimmer" */
    const char *label; /* for a screen: "SHIMMER" */
    const char *unit;  /* "ms", "Hz", "st", "" ...; a stepped control may name its steps
                        * ("SHAWM|CRUMHORN"), and "note" is a note number */
    float min, max, def;
    int flags;
} prismo_instrument_param;

PRISMO_INSTRUMENTS_API const char *prismo_instruments_version(void);
PRISMO_INSTRUMENTS_API int prismo_instruments_count(void);
/* Of the instrument at `index` in the list; NULL or 0 past its end. */
PRISMO_INSTRUMENTS_API const char *prismo_instruments_id(int index);
PRISMO_INSTRUMENTS_API const char *prismo_instruments_name(int index);
PRISMO_INSTRUMENTS_API int prismo_instruments_param_count(int index);
PRISMO_INSTRUMENTS_API const prismo_instrument_param *prismo_instruments_params(int index);
PRISMO_INSTRUMENTS_API int prismo_instruments_samples(int index); /* how many samples it takes (the drone: 4) */
PRISMO_INSTRUMENTS_API int prismo_instruments_find(const char *id); /* its index, or -1 */

/* ---- playing one ------------------------------------------------------- */

/* NULL for an id there isn't, a sample rate or block size out of reason, or no memory. */
PRISMO_INSTRUMENTS_API prismo_instrument *prismo_instrument_new(const char *id, float sample_rate, int max_block);
PRISMO_INSTRUMENTS_API void prismo_instrument_free(prismo_instrument *p);
PRISMO_INSTRUMENTS_API void prismo_instrument_reset(prismo_instrument *p); /* silence; controls, tuning and samples stay */
PRISMO_INSTRUMENTS_API int prismo_instrument_index(const prismo_instrument *p); /* which it is, in the list */

/* Values are held to the control's range. */
PRISMO_INSTRUMENTS_API void prismo_instrument_set(prismo_instrument *p, int param, float value);
PRISMO_INSTRUMENTS_API int prismo_instrument_set_by_id(prismo_instrument *p, const char *id, float value); /* 0, or -1 */
PRISMO_INSTRUMENTS_API float prismo_instrument_get(const prismo_instrument *p, int param);
PRISMO_INSTRUMENTS_API void prismo_instrument_set_tempo(prismo_instrument *p, float bpm); /* 120 as made */

PRISMO_INSTRUMENTS_API void prismo_instrument_note_on(prismo_instrument *p, int note, float velocity); /* 0..127, 0..1 */
PRISMO_INSTRUMENTS_API void prismo_instrument_note_off(prismo_instrument *p, int note);
PRISMO_INSTRUMENTS_API void prismo_instrument_all_off(prismo_instrument *p);
PRISMO_INSTRUMENTS_API void prismo_instrument_bend(prismo_instrument *p, float semitones);
PRISMO_INSTRUMENTS_API void prismo_instrument_note_bend(prismo_instrument *p, int note, float semitones); /* one note's own (MPE) */
PRISMO_INSTRUMENTS_API void prismo_instrument_pressure(prismo_instrument *p, int note, float amount); /* note < 0: all of them */
PRISMO_INSTRUMENTS_API void prismo_instrument_slide(prismo_instrument *p, int note, float amount);
/* How far a key sits from equal temperament; note < 0 puts every key back. */
PRISMO_INSTRUMENTS_API void prismo_instrument_tune(prismo_instrument *p, int note, float semitones);
PRISMO_INSTRUMENTS_API void prismo_instrument_polyphony(prismo_instrument *p, int voices); /* 0: all it has */

/* Any number of frames. render_add adds to what is in the buffer. The
 * vocoder listens to what is in the buffer, so it only makes sense there. */
PRISMO_INSTRUMENTS_API void prismo_instrument_render(prismo_instrument *p, float *out, int frames);
PRISMO_INSTRUMENTS_API void prismo_instrument_render_add(prismo_instrument *p, float *io, int frames);

/* Values for a picture of it: the note sounding, how loud, how far a beak
 * is open. Each instrument's are listed at the top of its source. */
PRISMO_INSTRUMENTS_API float prismo_instrument_readout(prismo_instrument *p, int what);

/* ---- samples ------------------------------------------------------------
 * For an instrument that takes them. `which` counts from 0 and `root` is
 * the note the sound was recorded at. Not while it's rendering. */

/* A mono sound, copied. 0, or -1. */
PRISMO_INSTRUMENTS_API int prismo_instrument_load_sample(prismo_instrument *p, int which, const float *mono, int frames,
                                                         float sample_rate, int root);

/* Long sounds the host keeps on disk. `block` never waits: NULL means that
 * block isn't in yet, which plays as silence. What it returns must stay good
 * until the render call ends. The struct must outlive the instrument. */
typedef struct prismo_instrument_streams {
    void *self;
    int block_frames;
    const float *(*block)(void *self, int stream, int block);
    int (*frames)(void *self, int stream); /* a stream's length, 0 if it is gone */
} prismo_instrument_streams;
PRISMO_INSTRUMENTS_API void prismo_instrument_set_streams(prismo_instrument *p, const prismo_instrument_streams *s);
PRISMO_INSTRUMENTS_API int prismo_instrument_load_stream(prismo_instrument *p, int which, int stream, float sample_rate, int root);

#ifdef __cplusplus
}
#endif
#endif
