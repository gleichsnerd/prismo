/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* internal.h -- the kit's state, shared by its source files.
 *
 *   kit.c        lifetime, the render loop, every output, readouts
 *   pads.c       pads: models, sample layers (each pad has its own Prismo Sampler), hits, chokes
 *   models.c     the synthesized drums
 *   sequencer.c  patterns and the clock: which hits fall in a stretch of time
 *   params.c     the pad and kit parameter tables
 */
#ifndef PRISMO_KIT_INTERNAL_H
#define PRISMO_KIT_INTERNAL_H

#include "prismo_kit.h"

#include <stdint.h>

#include "dsp.h"

#define CTRL 32           /* frames per control step: filter coefficients, level and pan ramps */
#define SYNTH_VOICES 8    /* synthesized voices a pad can hold */
#define KILL_SECONDS 0.005f
#define LAYERS_MAX 64

/* pad parameters */
enum {
    PP_LEVEL, PP_PAN, PP_TUNE, PP_DECAY, PP_TONE, PP_SNAP,
    PP_FILTER, PP_CUTOFF, PP_RESONANCE, PP_DRIVE,
    PP_SEND_A, PP_SEND_B, PP_VEL_AMP, PP_CHOKE, PP_MODE, PP_VOICES,
    PP_ROUND_ROBIN, PP_MUTE, PP_SOLO,
    PP_COUNT
};
enum { MODE_ONE_SHOT, MODE_GATE };
enum { PF_OFF, PF_LOW, PF_HIGH, PF_BAND };
/* kit parameters */
enum { KP_VOLUME, KP_TEMPO, KP_SWING, KP_STEPS_PER_BEAT, KP_COUNT };

/* ---- a synthesized drum hit ---- */
typedef struct synth_voice {
    int active;
    int model;
    uint64_t born;
    float gain;           /* velocity and level together */
    float t;              /* seconds since the hit */
    float tone, snap;     /* the pad's settings when it was hit */
    float f[6];           /* oscillator frequencies, Hz */
    float ph[6];          /* their phases, 0..1 */
    float env[4], ek[4];  /* envelopes and what each is multiplied by per frame */
    int main_env;         /* the one that lasts longest: the voice ends when it has gone */
    float span[2];        /* model timings: clap burst spacing, shaker attack ... */
    float lp, hp_prev, hp; /* noise shaping */
    svf_coef bp;          /* a band pass, set at the hit */
    float z1, z2;
    float kill, kill_step;
    float gate, gate_k;   /* gate mode: 1 while held, falling once let go */
    uint32_t rng;
} synth_voice;

typedef struct pad {
    int model;
    int note;
    char name[32];
    float p[PP_COUNT];
    prismo_sampler *smp;   /* made when the first layer comes */
    int layers;
    int sampler_mode;      /* the mode the sampler's zones were last set for */
    synth_voice v[SYNTH_VOICES];
    /* the strip */
    float z1[2], z2[2];    /* filter state, per channel */
    float cut_s;           /* smoothed cutoff */
    float gl, gr, ga, gb;  /* where the level, pan and send ramps ended */
    /* activity */
    float hit_vel;
    uint64_t hit_time;
} pad;

/* ---- the sequencer ---- */
typedef struct step_cell {
    float vel, chance, nudge;
    int8_t flam, ratchet;
} step_cell;

typedef struct pattern {
    int length;
    step_cell s[PRISMO_KIT_PADS][PRISMO_KIT_MAX_STEPS];
} pattern;

typedef struct hit {
    double at;   /* beats from the start of the current cycle */
    int pad;
    float vel;
} hit;

struct prismo_kit {
    float rate;
    int max_block;
    float kp[KP_COUNT];
    pad pads[PRISMO_KIT_PADS];
    uint64_t clock, births;

    /* sequencer */
    pattern *patterns;     /* PRISMO_KIT_PATTERNS of them */
    int playing;
    double pos;            /* beats into the current cycle of the current pattern */
    int cur, prev, queued; /* patterns: playing, played last cycle, next (-1: same again) */
    int64_t cycle;         /* how many times round, for chance */
    int prev_valid;        /* a cycle was played before this one (its late hits may still be due) */
    uint32_t seed;

    prismo_sampler_streams streams;
    int have_streams;

    float volume_g;        /* where the volume ramp ended */
    float peak;
    /* scratch: max_block frames, stereo interleaved */
    float *pad_buf, *main_buf, *send_buf[PRISMO_KIT_SENDS];
};

/* params.c */
void params_pad_defaults(float *p);
void params_kit_defaults(float *kp);
float param_clamp(const prismo_kit_param *info, float v);

/* models.c */
void model_defaults(int model, float *p); /* writes PP_TUNE, PP_DECAY, PP_TONE, PP_SNAP, PP_CUTOFF ... */
void synth_start(synth_voice *v, int model, const float *p, float vel, float rate, uint32_t seed);
/* add n frames of the voice into a stereo interleaved buffer */
void synth_render(synth_voice *v, float *buf, int n, float rate);

/* pads.c */
void pad_init(prismo_kit *k, int i);
void pad_hit(prismo_kit *k, int i, float vel);
void pad_release(prismo_kit *k, int i);
void pad_cut(prismo_kit *k, int i);
void pad_free(pad *p);
void pad_sync_sampler(prismo_kit *k, int i); /* push the pad's settings into its sampler */
int pad_voices(const prismo_kit *k, int i);

/* sequencer.c */
void seq_init(prismo_kit *k);
/* the hits due in (from, to] beats of the current cycle, sorted; at most cap */
int seq_hits(prismo_kit *k, double from, double to, hit *out, int cap);
double seq_cycle_beats(const prismo_kit *k, int pattern);
void seq_wrap(prismo_kit *k);

#endif
