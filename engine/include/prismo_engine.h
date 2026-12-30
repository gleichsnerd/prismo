/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* prismo_engine.h -- Prismo Engine, a deep polyphonic synthesizer in portable C.
 *
 * Three wavetable / sample / granular / spectral oscillators with unison,
 * a sub and a noise source, two multimode filters, four envelopes, ten LFOs,
 * eight macros, a 64-route modulation matrix and a twelve-slot effects rack.
 *
 *     prismo *p = prismo_new(48000.f, 512);
 *     prismo_set_by_id(p, "a_unison", 7);
 *     prismo_note_on(p, 60, 0.8f);
 *     prismo_render(p, buffer, 512);     // stereo, interleaved, float
 *     prismo_free(p);
 *
 * Threading: everything here is meant to be called from one thread (the
 * audio thread, or a render loop). The loaders allocate; call them between
 * renders, not inside a real-time callback. The engine may start worker threads
 * of its own to play voices on (prismo_set_limits).
 *
 * Audio is 32-bit float, stereo, interleaved (L R L R ...).
 */
#ifndef PRISMO_ENGINE_H
#define PRISMO_ENGINE_H

#ifdef __cplusplus
extern "C" {
#endif

#define PRISMO_VERSION_MAJOR 1
#define PRISMO_VERSION_MINOR 3
#define PRISMO_VERSION_PATCH 0

#if defined(_WIN32) && defined(PRISMO_SHARED)
#define PRISMO_API __declspec(dllexport)
#elif defined(__GNUC__) && defined(PRISMO_SHARED)
#define PRISMO_API __attribute__((visibility("default")))
#else
#define PRISMO_API
#endif

typedef struct prismo prismo;

#define PRISMO_OSCS 3        /* A, B, C */
#define PRISMO_LFOS 10
#define PRISMO_FX_SLOTS 12
#define PRISMO_MAX_ZONES 128 /* zones in one oscillator's sample map */

/* ---- lifetime -------------------------------------------------------------- */

/* A new synth at `sample_rate`, rendering at most `max_block` frames per call
 * to the engine (prismo_render splits longer requests). NULL on failure. */
PRISMO_API prismo *prismo_new(float sample_rate, int max_block);
PRISMO_API void prismo_free(prismo *p);
/* Silence every voice and clear the effects' tails; parameters are kept. */
PRISMO_API void prismo_reset(prismo *p);
PRISMO_API const char *prismo_version(void);

/* ---- parameters ------------------------------------------------------------ */

enum {
    PRISMO_PARAM_LOG = 1,     /* best moved through logarithmically */
    PRISMO_PARAM_STEPPED = 2, /* whole steps (a choice); never smoothed */
    PRISMO_PARAM_TOGGLE = 4   /* 0 or 1 */
};

typedef struct prismo_param {
    const char *id;    /* stable machine name, e.g. "f1_cutoff" */
    const char *label; /* short display label, e.g. "F1 CUTOFF" */
    const char *unit;  /* "Hz", "ms", "st" ...; a stepped parameter lists its
                        * choices instead: "SINE|TRIANGLE|SAW|SQUARE" */
    float min, max, def;
    int flags;         /* PRISMO_PARAM_* */
} prismo_param;

PRISMO_API int prismo_param_count(void);
/* The parameter at `index` (0 .. count-1), or NULL. */
PRISMO_API const prismo_param *prismo_param_info(int index);
/* The index of the parameter called `id`, or -1. */
PRISMO_API int prismo_param_find(const char *id);

/* For a stepped parameter, the value of the choice called `name` (as listed
 * in its unit, case-insensitive), or -1. prismo_param_choice(i, "LADDER"). */
PRISMO_API int prismo_param_choice(int index, const char *name);
/* Set a stepped parameter by the name of its choice; 0, or -1 if either
 * name is unknown. prismo_set_choice(p, "f1_type", "LADDER"). */
PRISMO_API int prismo_set_choice(prismo *p, const char *id, const char *choice);

/* Set a parameter (clamped to its range). Continuous parameters glide to the
 * new value over about 20 ms so changes don't click; stepped ones jump. */
PRISMO_API void prismo_set(prismo *p, int index, float value);
/* The same by id; returns 0, or -1 if there is no such parameter. */
PRISMO_API int prismo_set_by_id(prismo *p, const char *id, float value);
/* Jump straight to a value, with no glide (for loading a patch). */
PRISMO_API void prismo_set_now(prismo *p, int index, float value);
/* The value last set (the target, not where a glide has got to). */
PRISMO_API float prismo_get(const prismo *p, int index);
/* Every parameter back to its default. */
PRISMO_API void prismo_defaults(prismo *p);

/* ---- playing --------------------------------------------------------------- */

/* Notes are MIDI numbers (60 = middle C); velocities 0..1. Events take effect
 * at the start of the next prismo_render call. */
PRISMO_API void prismo_note_on(prismo *p, int note, float velocity);
PRISMO_API void prismo_note_off(prismo *p, int note);
PRISMO_API void prismo_all_notes_off(prismo *p);
/* Pitch bend for every voice, in semitones. */
PRISMO_API void prismo_pitch_bend(prismo *p, float semitones);
/* Per-note expression (MPE): bend in semitones, pressure and slide 0..1.
 * A note < 0 sends pressure or slide to every voice. */
PRISMO_API void prismo_note_bend(prismo *p, int note, float semitones);
PRISMO_API void prismo_pressure(prismo *p, int note, float amount);
PRISMO_API void prismo_slide(prismo *p, int note, float amount);
/* A host's per-note modulation: an offset to parameter `index` for the voice playing `note`
 * (note < 0: every voice), in the parameter's own units, on top of its value and the matrix.
 * It lasts until the note ends. Only parameters the matrix moves voice by voice take it:
 * prismo_param_per_note says which (the oscillators', filters', envelopes' and LFOs', not the
 * effects rack's). Mapped as the matrix maps: a share of the range, or for a LOG parameter, a
 * share of its octaves. */
PRISMO_API void prismo_note_mod(prismo *p, int note, int index, float amount);
PRISMO_API int prismo_param_per_note(int index);
/* How many voices are sounding `note` (note < 0: any), released ones still ringing out
 * included, as of the last render: 0 once a note has died away (a host's "note end"). */
PRISMO_API int prismo_note_sounding(const prismo *p, int note);
/* Microtuning: how far `note` sits from equal temperament, in semitones
 * (note < 0 puts every key back). */
PRISMO_API void prismo_tune(prismo *p, int note, float semitones);
/* How many voices may play (0: all of them). */
PRISMO_API void prismo_set_polyphony(prismo *p, int voices);
/* The tempo synced LFOs and delays follow (default 120). */
PRISMO_API void prismo_set_tempo(prismo *p, float bpm);

/* Render `frames` frames into `out` (2 x frames floats), replacing what was there. */
PRISMO_API void prismo_render(prismo *p, float *out, int frames);
/* The same, but adding into `out` (for mixing several synths into one buffer). */
PRISMO_API void prismo_render_add(prismo *p, float *out, int frames);

/* ---- sound data -------------------------------------------------------------
 * Each loader copies what it is given and returns 0, or -1 if it was refused
 * (a bad size, out of memory). They allocate: call them between renders. */

enum { PRISMO_OSC_A = 0, PRISMO_OSC_B = 1, PRISMO_OSC_C = 2 };

/* A second wavetable for an oscillator, for its MORPH to go to: at 0 it plays its own table, at 1 this
 * one, and between them a mixture, both at the same POSITION. As prismo_load_wavetable; NULL takes it away. */
PRISMO_API int prismo_load_morph(prismo *p, int osc, const float *frames, int frame_len, int frame_count);
/* A wavetable for an oscillator: `frame_count` single cycles of `frame_len`
 * samples each, one after another. `frame_len` is a power of two from 64 to
 * 4096; at most 256 frames are used. POSITION scans through them. */
PRISMO_API int prismo_load_wavetable(prismo *p, int osc, const float *frames, int frame_len, int frame_count);
/* The same, but built on a thread of its own while the oscillator keeps playing
 * its old table (making one takes a while on a small device). It is swapped in
 * by prismo_commit_wavetables, which takes every table that is ready; one not
 * ready yet waits for the next commit. Without threads it is built at once. */
PRISMO_API int prismo_load_wavetable_later(prismo *p, int osc, const float *frames, int frame_len, int frame_count);
/* prismo_load_morph the same way: swapped in with the rest. */
PRISMO_API int prismo_load_morph_later(prismo *p, int osc, const float *frames, int frame_len, int frame_count);
/* Swap in every table that is ready: 0, or -1 if one of them failed. Cheap: a
 * render loop may call it every block. */
PRISMO_API int prismo_commit_wavetables(prismo *p);
/* Put an oscillator's built-in table back (and drop one still being built for
 * it). Cheap: nothing is made, so it may be called between any two renders. */
PRISMO_API int prismo_builtin_wavetable(prismo *p, int osc);
/* How many tables are still being built. */
PRISMO_API int prismo_wavetables_pending(const prismo *p);

/* One zone of a sample map: which keys and velocities play which stretch of
 * the audio, and at what pitch. */
typedef struct prismo_zone {
    float root;        /* the MIDI note the audio sounds at its own speed */
    float key_lo, key_hi; /* the keys it plays (inclusive) */
    float vel_lo, vel_hi; /* the velocities it plays, 0..1 */
    int start, length; /* where its audio sits in the buffer, in frames */
    float sample_rate; /* the audio's own rate (0: the synth's) */
} prismo_zone;

/* A sample for an oscillator to play when its TYPE is SAMPLE, GRANULAR or
 * SPECTRAL: mono `audio` holding every zone's stretch. One zone spanning all
 * the keys plays a single sample across the keyboard. */
PRISMO_API int prismo_load_sample(prismo *p, int osc, const prismo_zone *zones, int zone_count,
                                const float *audio, int frames);
/* For a sample recorded in stereo: its side, (left - right) / 2, over the same
 * frames as the audio passed to prismo_load_sample (which should be the mid). */
PRISMO_API int prismo_load_sample_side(prismo *p, int osc, const float *side, int frames);
/* Convenience: a single sample, mono or stereo interleaved (channels 1 or 2),
 * played across every key with `root` as its pitch. */
PRISMO_API int prismo_load_sample_simple(prismo *p, int osc, const float *audio, int frames, int channels,
                                       float sample_rate, float root);

/* A sample for the noise source to play when NOISE TYPE is SAMPLE. */
PRISMO_API int prismo_load_noise(prismo *p, const float *audio, int frames, float sample_rate);
PRISMO_API int prismo_load_noise_side(prismo *p, const float *side, int frames);

/* ---- streaming --------------------------------------------------------------
 * Long sounds can stay on disk: the host keeps a few blocks of each in memory
 * and hands them to the engine as it reads (on the audio thread, so `block`
 * must never wait: return NULL for a block not in yet, which plays as silence,
 * and fetch it, and the ones after it, for next time). A pointer `block`
 * returns must stay good until the render call it was asked in returns. */
typedef struct prismo_streams {
    int block_frames; /* frames in each block */
    void *user;       /* passed back to the functions below */
    const float *(*block)(void *user, int stream, int block);
    int (*frames)(void *user, int stream); /* a stream's length in frames; 0 if it is gone */
} prismo_streams;
/* Where streams are read from (copied); NULL for none. Set it before loading
 * any stream, and never while rendering. */
PRISMO_API int prismo_set_streams(prismo *p, const prismo_streams *streams);
/* The stream-backed versions of the loaders above: the audio is `stream`, a
 * mono stream (the sample's mid, for one recorded in stereo). */
PRISMO_API int prismo_load_sample_stream(prismo *p, int osc, const prismo_zone *zones, int zone_count, int stream);
PRISMO_API int prismo_load_sample_side_stream(prismo *p, int osc, int stream);
PRISMO_API int prismo_load_noise_stream(prismo *p, int stream, float sample_rate);
PRISMO_API int prismo_load_noise_side_stream(prismo *p, int stream);

/* A drawn shape for an LFO (0-9) whose SHAPE is DRAWN: `count` points from
 * -1 to 1, spread evenly across one cycle. */
PRISMO_API int prismo_draw_lfo(prismo *p, int lfo, const float *points, int count);

/* An impulse response for a CONVOLVE effect in `slot` (0-11): `frames` frames
 * of `channels` (1 or 2) interleaved channels at `sample_rate`. NULL clears it. */
PRISMO_API int prismo_load_impulse(prismo *p, int slot, const float *audio, int frames, int channels,
                                 float sample_rate);

/* Limits for small devices: the most unison copies an oscillator may play
 * (1-16), the longest impulse response kept (seconds), and how many worker
 * threads may play voices beside the rendering thread (0: none). */
PRISMO_API int prismo_set_limits(prismo *p, int max_unison, float max_impulse_seconds, int worker_threads);

/* ---- looking in ------------------------------------------------------------ */

enum {
    PRISMO_READ_LEVEL = 1,       /* the loudest voice's level */
    PRISMO_READ_A_POSITION = 0,  /* A's POSITION as heard (B: 4, C: 6) */
    PRISMO_READ_A_FRAMES = 2,    /* A's wavetable frame count (B: 3, C: 5) */
    PRISMO_READ_A_ZONES = 7,     /* A's sample zones (B: 8, C: 9) */
    PRISMO_READ_LFO = 10,        /* + n: LFO n+1's value */
    PRISMO_READ_ENV = 20,        /* + n: ENV n's level (n = 1..4) */
    PRISMO_READ_PENDING = 25,    /* wavetables still being built */
    PRISMO_READ_A_SPECTRAL = 26, /* A's SPECTRAL table frames (B: 27, C: 28) */
    PRISMO_READ_FX = 30,         /* + s: effect slot s's peak */
    PRISMO_READ_A_SHAPE = 100    /* + 64 f + i: point i of 64 along A's frame f (B: 20100, C: 40100) */
};
/* A cheap read-only value for a display (see PRISMO_READ_*). */
PRISMO_API float prismo_readout(const prismo *p, int what);

/* ---- standalone effects ------------------------------------------------------ */

/* One of the rack's effects on its own, for a host's own signal (a DAW's track):
 * the same fifteen effects, knobs and MIX as a rack slot (see the FX TYPE choices
 * and src/fx/fx.h for what knobs A-H do in each). Owns its memory from the start,
 * so processing allocates nothing; changing its type clears it. */
typedef struct prismo_fx prismo_fx;

enum {
    PRISMO_FX_OFF = 0, PRISMO_FX_REVERB, PRISMO_FX_DELAY, PRISMO_FX_CHORUS, PRISMO_FX_FLANGER,
    PRISMO_FX_PHASER, PRISMO_FX_COMP, PRISMO_FX_MULTIBAND, PRISMO_FX_EQ, PRISMO_FX_DISTORTION,
    PRISMO_FX_FILTER, PRISMO_FX_DIMENSION, PRISMO_FX_FREQ_SHIFT, PRISMO_FX_UTILITY,
    PRISMO_FX_CONVOLVE, PRISMO_FX_HALL, PRISMO_FX_TYPES
};
#define PRISMO_FX_KNOBS 8

/* An effect at `sample_rate`; `max_block` sizes its scratch (longer calls are split). */
PRISMO_API prismo_fx *prismo_fx_new(float sample_rate, int max_block);
PRISMO_API void prismo_fx_free(prismo_fx *f);
/* The name of effect `type` ("REVERB"), or NULL. */
PRISMO_API const char *prismo_fx_type_name(int type);
/* Forget what it's holding: tails, delay lines, followers. */
PRISMO_API void prismo_fx_reset(prismo_fx *f);
/* Run effect `type` on `frames` stereo interleaved frames of `io` in place: knobs A-H
 * (`knobs`, 0..1 each), `mix` 0..1, the tempo a synced delay follows, and the wet's
 * low and high cuts in Hz (20 and 20000: open). */
PRISMO_API void prismo_fx_process(prismo_fx *f, int type, float *io, int frames, const float *knobs, float mix,
                                  float bpm, float wet_lo, float wet_hi);
/* The loudest wet sample of the last call, for a meter. */
PRISMO_API float prismo_fx_peak(const prismo_fx *f);
/* An impulse response for CONVOLVE (NULL clears it), up to `max_seconds` long. Not
 * while another thread is processing the effect. */
PRISMO_API int prismo_fx_load_impulse(prismo_fx *f, const float *audio, int frames, int channels, float sample_rate,
                                      float max_seconds);

/* A limiter for the end of a mix, on its own as the rack has none: `gain_db` in, then no sample
 * over `ceiling_db`, letting go over `release_ms`. It looks PRISMO_LIMITER_MS ahead, so the sound
 * comes out that much later (prismo_limiter_latency, in frames). Processing allocates nothing. */
typedef struct prismo_limiter prismo_limiter;
#define PRISMO_LIMITER_MS 1.5f
PRISMO_API prismo_limiter *prismo_limiter_new(float sample_rate);
PRISMO_API void prismo_limiter_free(prismo_limiter *l);
PRISMO_API void prismo_limiter_reset(prismo_limiter *l);
PRISMO_API int prismo_limiter_latency(const prismo_limiter *l);
PRISMO_API void prismo_limiter_process(prismo_limiter *l, float *io, int frames, float gain_db, float ceiling_db,
                                       float release_ms);
/* The most it turned the last call down by, in dB (0: not at all). */
PRISMO_API float prismo_limiter_reduction(const prismo_limiter *l);

#ifdef __cplusplus
}
#endif
#endif /* PRISMO_ENGINE_H */
