/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* prismo_kit.h -- Prismo Kit, a drum machine engine in portable C.
 *
 * Sixteen pads. Each pad plays either a drum synthesized on the spot (kick, snare, hats,
 * clap, toms and more) or samples: velocity layers and round robin takes, played by Prismo
 * Sampler. Every pad has its own tuning, decay, filter, drive, level, pan and two sends,
 * and pads can choke each other. A step sequencer plays patterns of up to 64 steps with
 * velocity, chance, flams, ratchets and nudge on every step, and swing, all to the frame.
 *
 *     prismo_kit *k = prismo_kit_new(48000.f, 512);   // sixteen synthesized pads, ready
 *     prismo_kit_trigger(k, 0, 1.f);                    // pad 1: the kick
 *     prismo_kit_step on = {1.f, 1.f, 0, 1, 0.f};
 *     for (int s = 0; s < 16; s += 4) prismo_kit_set_step(k, 0, 0, s, &on); // four on the floor
 *     prismo_kit_play(k, 1);
 *     prismo_kit_render(k, buffer, 512);                // stereo, interleaved, float
 *     prismo_kit_free(k);
 *
 * Threading: call everything from one thread. Loading samples allocates; do it between
 * renders. Rendering never allocates and never waits.
 */
#ifndef PRISMO_KIT_H
#define PRISMO_KIT_H

#include "prismo_sampler.h"

#ifdef __cplusplus
extern "C" {
#endif

#define PRISMO_KIT_VERSION_MAJOR 0
#define PRISMO_KIT_VERSION_MINOR 1
#define PRISMO_KIT_VERSION_PATCH 0

#if defined(_WIN32) && defined(PRISMO_KIT_SHARED)
#define PRISMO_KIT_API __declspec(dllexport)
#elif defined(__GNUC__) && defined(PRISMO_KIT_SHARED)
#define PRISMO_KIT_API __attribute__((visibility("default")))
#else
#define PRISMO_KIT_API
#endif

typedef struct prismo_kit prismo_kit;

#define PRISMO_KIT_PADS 16
#define PRISMO_KIT_SENDS 2
#define PRISMO_KIT_PATTERNS 16
#define PRISMO_KIT_MAX_STEPS 64

/* ---- lifetime -------------------------------------------------------------------------- */

/* A kit at `sample_rate`, its sixteen pads set up as a synthesized kit (see the models
 * below), the sequencer stopped at 120 BPM with empty patterns. NULL on bad arguments or
 * no memory. Renders may be any length. */
PRISMO_KIT_API prismo_kit *prismo_kit_new(float sample_rate, int max_block);
PRISMO_KIT_API void prismo_kit_free(prismo_kit *k);
/* Silence every pad and rewind the sequencer. Keeps pads, samples, patterns and settings. */
PRISMO_KIT_API void prismo_kit_reset(prismo_kit *k);
PRISMO_KIT_API const char *prismo_kit_version(void);

/* ---- pads: what they play ----------------------------------------------------------------- */

enum {
    PRISMO_KIT_MODEL_SAMPLE = 0, /* the pad's sample layers */
    PRISMO_KIT_MODEL_KICK,
    PRISMO_KIT_MODEL_SNARE,
    PRISMO_KIT_MODEL_CLAP,
    PRISMO_KIT_MODEL_HAT,        /* closed or open: set the decay */
    PRISMO_KIT_MODEL_TOM,
    PRISMO_KIT_MODEL_RIM,
    PRISMO_KIT_MODEL_CYMBAL,
    PRISMO_KIT_MODEL_COWBELL,
    PRISMO_KIT_MODEL_SHAKER,
    PRISMO_KIT_MODELS
};
PRISMO_KIT_API const char *prismo_kit_model_name(int model);

/* What a pad plays. Changing it silences the pad. */
PRISMO_KIT_API int prismo_kit_pad_set_model(prismo_kit *k, int pad, int model);
PRISMO_KIT_API int prismo_kit_pad_model(const prismo_kit *k, int pad);
/* The pad's name, for people (copied, up to 31 bytes): "Kick", "Snare 2" ... */
PRISMO_KIT_API int prismo_kit_pad_set_name(prismo_kit *k, int pad, const char *name);
PRISMO_KIT_API const char *prismo_kit_pad_name(const prismo_kit *k, int pad);

/* A sample layer for a pad (and makes the pad play samples). The audio is copied: mono or
 * stereo interleaved, at `sample_rate` (0: the kit's). It plays for velocities vel_lo..vel_hi
 * (0..1); layers sharing a range with different `take` numbers (1, 2, 3 ...) take turns;
 * take 0 always plays. Returns the layer's index in the pad, or -1. */
PRISMO_KIT_API int prismo_kit_pad_add_layer(prismo_kit *k, int pad, const float *audio, int frames, int channels,
                                            float sample_rate, float vel_lo, float vel_hi, int take);
/* The same from the host's streams (see prismo_kit_set_streams): `left`, and `right` or -1. */
PRISMO_KIT_API int prismo_kit_pad_add_layer_stream(prismo_kit *k, int pad, int left, int right, float sample_rate,
                                                   float vel_lo, float vel_hi, int take);
PRISMO_KIT_API int prismo_kit_pad_layer_count(const prismo_kit *k, int pad);
/* Drop every layer of a pad. */
PRISMO_KIT_API void prismo_kit_pad_clear_layers(prismo_kit *k, int pad);
/* Where streamed layers are read from: the sampler's streams (copied); NULL for none. */
PRISMO_KIT_API int prismo_kit_set_streams(prismo_kit *k, const prismo_sampler_streams *streams);

/* The MIDI note that plays a pad (default 36 + pad: C1 for pad 0, up to D#2 for pad 15). */
PRISMO_KIT_API int prismo_kit_pad_set_note(prismo_kit *k, int pad, int note);
PRISMO_KIT_API int prismo_kit_pad_note(const prismo_kit *k, int pad);

/* ---- pads: how they sound ------------------------------------------------------------------- */

/* Each pad has the same set of parameters, by index. */
typedef struct prismo_kit_param {
    const char *id;
    const char *label;
    const char *unit; /* "dB", "st", "s", "Hz", "" */
    float min, max, def;
    int choices; /* >0: named choices 0 .. choices-1 */
    const char *const *choice_names;
} prismo_kit_param;

PRISMO_KIT_API int prismo_kit_pad_param_count(void);
PRISMO_KIT_API const prismo_kit_param *prismo_kit_pad_param_info(int index);
PRISMO_KIT_API int prismo_kit_pad_param_find(const char *id);
PRISMO_KIT_API void prismo_kit_pad_set(prismo_kit *k, int pad, int index, float value);
PRISMO_KIT_API int prismo_kit_pad_set_by_id(prismo_kit *k, int pad, const char *id, float value);
PRISMO_KIT_API float prismo_kit_pad_get(const prismo_kit *k, int pad, int index);

/* The kit's own parameters: volume, tempo, swing, steps per beat. */
PRISMO_KIT_API int prismo_kit_param_count(void);
PRISMO_KIT_API const prismo_kit_param *prismo_kit_param_info(int index);
PRISMO_KIT_API int prismo_kit_param_find(const char *id);
PRISMO_KIT_API void prismo_kit_set(prismo_kit *k, int index, float value);
PRISMO_KIT_API int prismo_kit_set_by_id(prismo_kit *k, const char *id, float value);
PRISMO_KIT_API float prismo_kit_get(const prismo_kit *k, int index);

/* ---- playing --------------------------------------------------------------------------------- */

/* Hit a pad now (velocity 0..1). */
PRISMO_KIT_API void prismo_kit_trigger(prismo_kit *k, int pad, float velocity);
/* By MIDI note: every pad mapped to the note plays. Note off matters only to pads in gate mode. */
PRISMO_KIT_API void prismo_kit_note_on(prismo_kit *k, int note, float velocity);
PRISMO_KIT_API void prismo_kit_note_off(prismo_kit *k, int note);
/* Fade every pad out over 5 ms. */
PRISMO_KIT_API void prismo_kit_cut(prismo_kit *k);

/* ---- the sequencer ----------------------------------------------------------------------------- */

typedef struct prismo_kit_step {
    float velocity; /* 0: no hit; else 0..1 */
    float chance;   /* 0..1: how likely it plays each time round */
    int flam;       /* nonzero: a softer grace hit just before */
    int ratchet;    /* 1: one hit; 2..8: that many hits spread across the step */
    float nudge;    /* -0.5 .. 0.5 of a step, early or late */
} prismo_kit_step;

PRISMO_KIT_API int prismo_kit_set_step(prismo_kit *k, int pattern, int pad, int step, const prismo_kit_step *s);
PRISMO_KIT_API int prismo_kit_get_step(const prismo_kit *k, int pattern, int pad, int step, prismo_kit_step *s);
/* Steps in a pattern, 1..64 (default 16). */
PRISMO_KIT_API int prismo_kit_set_length(prismo_kit *k, int pattern, int steps);
PRISMO_KIT_API int prismo_kit_length(const prismo_kit *k, int pattern);
PRISMO_KIT_API void prismo_kit_clear_pattern(prismo_kit *k, int pattern);

/* Start or stop the sequencer. Stopping lets ringing pads ring. */
PRISMO_KIT_API void prismo_kit_play(prismo_kit *k, int playing);
PRISMO_KIT_API int prismo_kit_playing(const prismo_kit *k);
/* Play `pattern` next: at once when stopped, else when the one playing reaches its end. */
PRISMO_KIT_API void prismo_kit_queue_pattern(prismo_kit *k, int pattern);
/* Jump to a position, in beats from the start of the pattern. A host that keeps its own
 * clock calls this before each render with its song position. */
PRISMO_KIT_API void prismo_kit_locate(prismo_kit *k, double beat);
PRISMO_KIT_API double prismo_kit_position(const prismo_kit *k);

/* ---- rendering ----------------------------------------------------------------------------- */

/* The main mix, stereo interleaved: replacing what is in `out`, or adding to it. */
PRISMO_KIT_API void prismo_kit_render(prismo_kit *k, float *out, int frames);
PRISMO_KIT_API void prismo_kit_render_add(prismo_kit *k, float *out, int frames);

/* Every output at once. Each pointer may be NULL; each buffer is stereo interleaved and is
 * written over. `sends` are post-fader, before the kit volume. `pads` are each pad alone after
 * its own strip and before the kit volume: stems that add up to the main mix at volume 0 dB. */
typedef struct prismo_kit_outputs {
    float *main;
    float *sends[PRISMO_KIT_SENDS];
    float *pads[PRISMO_KIT_PADS];
} prismo_kit_outputs;
PRISMO_KIT_API void prismo_kit_render_outputs(prismo_kit *k, const prismo_kit_outputs *o, int frames);

enum {
    PRISMO_KIT_READ_VOICES = 0,   /* voices sounding across every pad */
    PRISMO_KIT_READ_STEP = 1,     /* the step playing in the current pattern (-1 when stopped) */
    PRISMO_KIT_READ_PATTERN = 2,  /* the pattern playing */
    PRISMO_KIT_READ_PEAK = 3      /* the loudest sample of the last render, main mix */
};
PRISMO_KIT_API float prismo_kit_readout(const prismo_kit *k, int what);
/* How hard a pad was last hit, falling away over a quarter second: for pads that light up. */
PRISMO_KIT_API float prismo_kit_pad_activity(const prismo_kit *k, int pad);

#ifdef __cplusplus
}
#endif
#endif
