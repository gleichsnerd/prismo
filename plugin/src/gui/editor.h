/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* editor.h -- the editors and what they need from their plugin beyond its parameters */
#ifndef PG_EDITOR_H
#define PG_EDITOR_H

#include "ui.h"

/* An editor: drawn into a canvas, fed input, ticked on a timer. */
typedef struct pg_editor {
    void *self;
    int w, h; /* logical size */
    /* draw a frame with this input (a timer frame repeats the last input) */
    void (*frame)(void *self, pg_canvas *c, const pg_input *in);
    /* on the timer: true if it should be drawn again (something it shows moved) */
    bool (*tick)(void *self);
    void (*destroy)(void *self);
} pg_editor;

/* ---- Prismo ---- */

typedef struct sy_display {
    float shape[3][64]; /* each oscillator's current frame */
    float lfo[10], env[4];
    int voices;
    float peak;
    unsigned version;   /* moves whenever the rest does */
} sy_display;

typedef struct sy_editor_api {
    void *ctx;
    pg_host params;
    void (*display)(void *ctx, sy_display *out);
    /* the factory patches: their count, a name, the one loaded (-1: none), and loading one */
    int (*presets)(void *ctx);
    const char *(*preset_name)(void *ctx, int i);
    int (*preset_current)(void *ctx);
    void (*preset_load)(void *ctx, int i);
    /* play a note from the editor's keyboard (velocity 0: off) */
    void (*note)(void *ctx, int key, float velocity);
} sy_editor_api;

pg_editor *sy_editor_new(const sy_editor_api *api);

/* ---- Prismo Kit ---- */

typedef struct kt_display {
    float activity[16];  /* how hard each pad was last hit, fading */
    int step, pattern;   /* the step playing (-1: stopped) and the pattern */
    float peak;
    unsigned version;
} kt_display;

typedef struct kt_editor_api {
    void *ctx;
    pg_host params;
    void (*display)(void *ctx, kt_display *out);
    const char *(*pad_name)(void *ctx, int pad);
    int (*pad_note)(void *ctx, int pad);
    /* the pattern's steps: get one (velocity 0: none), set one, the length */
    float (*step)(void *ctx, int pattern, int pad, int step);
    void (*set_step)(void *ctx, int pattern, int pad, int step, float velocity);
    int (*length)(void *ctx, int pattern);
    void (*set_length)(void *ctx, int pattern, int steps);
    void (*hit)(void *ctx, int pad, float velocity);
    int (*kits)(void *ctx);
    const char *(*kit_name)(void *ctx, int i);
    int (*kit_current)(void *ctx);
    void (*kit_load)(void *ctx, int i);
} kt_editor_api;

pg_editor *kt_editor_new(const kt_editor_api *api);

/* ---- Prismo Sampler ---- */

#include "prismo_sampler.h"

typedef struct sm_display {
    int voices;
    float peak;
    int sounding[64]; /* the zones playing now */
    int nsounding;
    unsigned version;
} sm_display;

typedef struct sm_editor_api {
    void *ctx;
    pg_host params;
    void (*display)(void *ctx, sm_display *out);
    int (*zones)(void *ctx);
    bool (*zone)(void *ctx, int i, prismo_sampler_zone *out);
    void (*set_zone)(void *ctx, int i, const prismo_sampler_zone *z);
    void (*remove_zone)(void *ctx, int i);
    /* ask for a WAV file and add it as a zone over every key; the new zone's index, or -1 */
    int (*add_file)(void *ctx);
    const char *(*sample_name)(void *ctx, int sample);
    int (*sample_frames)(void *ctx, int sample);
    /* a waveform overview: n columns of min and max between frames a and b */
    void (*sample_peaks)(void *ctx, int sample, int a, int b, float *mins, float *maxs, int n);
    int (*presets)(void *ctx);
    const char *(*preset_name)(void *ctx, int i); /* -1: the instrument's own name */
    int (*preset_current)(void *ctx);
    void (*preset_load)(void *ctx, int i);
    void (*note)(void *ctx, int key, float velocity);
} sm_editor_api;

pg_editor *sm_editor_new(const sm_editor_api *api);

#endif
