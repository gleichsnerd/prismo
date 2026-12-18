/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* internal.h -- the engine's own: its sizes, its state (struct prism, a voice, a sample),
 * and the functions its files share. Nothing here is public: see include/prismo_engine.h. */
#ifndef PRISMO_INTERNAL_H
#define PRISMO_INTERNAL_H

#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "pocketry.h"
#include "pk_dsp.h"
#include "pk_poly.h"
#pragma GCC diagnostic push /* its helpers are static: not every file uses them all */
#pragma GCC diagnostic ignored "-Wunused-function"
#include "pk_table.h"
#pragma GCC diagnostic pop
#include "engine_protocol.h"
#include "fx/fx.h"
#include "pk_threads.h"
#include "pk_simd.h"
#include <stdatomic.h>

#define NOSC PRISMO_OSCS
#define UNI 16
#define NLFO PRISMO_LFOS
#define NENV 3 /* ENV 2-4 */
#define NMAC 8
#define NMOD 64
#define CR 32         /* samples between modulation updates */
#define COMB_MAX 4096 /* the comb's longest delay: below 12 Hz at 48 kHz */
#define LFO_TAB 256
#define LUT_N 256    /* a phase warp, as a curve this many steps long */
#define MAX_ZONES PRISMO_MAX_ZONES
#define CHUNK 512     /* the rack runs on this many frames at a time */
#define MAX_WORKERS 7 /* threads beside the audio thread that may take voices */
#define SHARE_FROM 40 /* voices x (copies + 2) from which the workers are woken */

#include "params.h"

/* ---- state ----------------------------------------------------------------------------------- */
typedef struct {
    float root, lo, hi, vlo, vhi, sr;
    int start, len;
} pzone;
typedef struct { /* a sample oscillator's sound: zones over one buffer or stream */
    float *audio, *side; /* side: (left - right) / 2, when it was recorded in stereo */
    int stream, side_stream, frames, nz;
    pzone z[MAX_ZONES];
} psample;
typedef struct {
    float level, from, x;
    int stage;
} env;
enum { E_ATTACK, E_HOLD, E_DECAY, E_SUSTAIN, E_RELEASE, E_IDLE };
typedef struct {
    double ph[NOSC][UNI];     /* a sample's position (frames into the zone) */
    float drift[NOSC][UNI], drift_to[NOSC][UNI]; /* DRIFT: where each copy's pitch sits (-1..1) and is heading */
    float drift_left[NOSC][UNI];                 /* seconds until it picks somewhere new */
    uint32_t ph32[NOSC][UNI]; /* a table's phase: the whole cycle is 2^32 */
    float lut[NOSC][2][LUT_N + 1], lut_amt[NOSC][2]; /* each warp's shape, made when its amount moves */
    int lut_mode[NOSC][2];
    float prev[NOSC][CR];     /* each oscillator's last block: FM from one not worked out yet */
    float fout[2][CR];        /* each filter's last block (mono): a warp from F1 or F2 runs a block behind */
    uint32_t rng;
    signed char dir[NOSC][UNI];
    unsigned char done[NOSC][UNI];
    pk_reader rd[NOSC][UNI], rs[NOSC][UNI]; /* rs: the side's */
    int zone[NOSC];
    float wst[NOSC][UNI][5];  /* per copy: the warp filter's state [0, 2..4], its last sample [1] (SELF FM) */
    float sub_ph;
    double nz_pos;
    pk_reader nz_rd, nz_srd;
    float noise_lp[2];
    pk_svf sv[2][2][4];       /* filter, channel, stage */
    float st[2][2][8];
    float *comb[2];
    int comb_at[2], key;
    env e[NENV];
    float lfo_ph[NLFO], lfo_held[NLFO], lfo_prev[NLFO], lfo_sm[NLFO], lfo_x[NLFO][3];
    float age;                /* seconds since the note began: the LFOs' RISE */
    float rnd, rnd2, press, slide, alt;
    env amp;        /* the amp envelope, when it has a hold or curves (else pk_voice_adsr runs it) */
    float amp_out;  /* its level at the end of the last block, ramped from */
    float src[S_COUNT];       /* its sources as last worked out: the rack follows the newest's */
    struct grain {            /* GRANULAR: a grain plays a stretch of the sample through a window */
        double pos, inc;
        float age, len, pl, pr; /* samples in, how long, its pan's two gains */
    } gr[NOSC][GR_MAX];
    float gr_due[NOSC];       /* samples until the next grain */
    double scan[NOSC];        /* GRANULAR, SPECTRAL: seconds of the sample SCAN has moved through */
    float rise, fall;         /* RISE: 0-1 from the note's start; FALL: 0-1 from its release */
} pvoice;
typedef struct {
    int src, dst, aux, bip;
    float amt, curve;
} route_t;
struct prism;
typedef struct { /* a thread that takes voices when there are some to take */
    struct prism *m;
    int id;
    pk_thread th;
    float buf[2 * CHUNK], loud;
    float sbuf[4 * CHUNK]; /* what its voices' sources send the buses themselves: bus 1 L R, then bus 2 */
    unsigned buf_gen; /* the round its buffer holds */
} pworker;
typedef struct prism {
    const pk_ctx *ctx;
    float sr, p[prism_COUNT];
    pk_poly poly;
    float *mip[NOSC];
    int frames[NOSC];
    float *spec[NOSC];        /* SPECTRAL: the sample's spectrum along it, as a table of its own */
    int spec_frames[NOSC];
    float spec_secs[NOSC];    /* how long the sample its frames came from is */
    psample smp[NOSC];
    float *nz_audio, *nz_side; /* the noise's sample mixed down, and what that lost (a stereo one) */
    int nz_stream, nz_frames, nz_side_stream;
    float nz_rate;
    float lfo_tab[NLFO][LFO_TAB];
    pvoice v[PK_POLY_VOICES];
    float *combs;
    float lfo_ph[NLFO], lfo_held[NLFO], lfo_prev[NLFO], lfo_x[NLFO][3]; /* the FREE ones */
    float press, slide;
    uint32_t rng, lfo_rng; /* lfo_rng: the FREE LFOs' own, so they never move the notes' random starts */
    int newest, max_uni, alt; /* ALTERNATE: flips with each note */
    float max_ir;
    pfx fx[FX_SLOTS];
    pk_svf cut[FX_SLOTS][2][2]; /* each slot's LO CUT and HI CUT, per channel */
    float mixbuf[2 * CHUNK], wet[2 * CHUNK];
    float sendbuf[4 * CHUNK]; /* the sources' own sends this block (bus 1 L R, bus 2 L R), when src_sends */
    int src_sends;
    float busbuf[2][2 * CHUNK], band[3][2 * CHUNK]; /* the send buses; the main rack split low, mid, high */
    float split_st[2][4];                             /* per channel: the two crossovers' states */
    pk_svf split_sv[2][12];                           /* the same at 24 dB: Linkwitz-Riley, four filters each */
    int bus_used;                                     /* a slot sits on a bus: its tail rings on */
    int hush;
    _Atomic float show[7], show_lfo[NLFO], show_env[4]; /* for the views: written here, read on theirs */
    /* voices over cores (load_sample 7195's fourth number): each round the audio thread posts
     * the voices to play; whoever is free takes the next by ticket (round << 8 | index), the
     * audio thread too, so it only ever waits for a voice already being played */
    int nworkers, quit;
    pworker wk[MAX_WORKERS];
    pk_mutex mu;
    pk_cond go;
    unsigned gen;
    atomic_uint ticket, finished;
    int job_list[PK_POLY_VOICES], job_n, job_frames, job_nr;
    const route_t *job_routes;
    const float *job_free;
    struct tbuild { /* a table made ready on its own thread, while the old one plays */
        pk_thread th;
        int started;
        float *data, *result;
        int frames, count;
        atomic_int state; /* 0 nothing, 1 being made, 2 ready, 3 failed */
    } bld[NOSC];
} prism;
extern const pk_param_info pe_params[prism_COUNT];

static inline float urand(uint32_t *s) {
    *s = *s * 1664525u + 1013904223u;
    return (float)(*s >> 8) / 16777216.f;
}

/* A control's value moved by `mod` (a sum of amounts times sources), kept in its range. */
static inline float modded(const prism *m, int param, float mod) {
    const pk_param_info *in = &pe_params[param];
    float v = m->p[param];
    if (mod == 0.f) return v;
    if (in->flags & PK_PARAM_LOG) v *= powf(in->max / in->min, mod);
    else v += mod * (in->max - in->min);
    return clampf(v, in->min, in->max);
}

#include "modulation.h"

/* data/load.c */
int pe_load(void *self, const float *data, int frames, float sr);
/* data/tables.c */
const float *pe_builtin_table(int *frames);
void pe_free_table(float *t);
void *pe_table_builder(void *arg);
void pe_table_settle(struct tbuild *b);
void pe_table_drop(struct tbuild *b);
/* data/zones.c */
int pe_load_zones(prism *m, const float *data, int frames);
/* process.c */
void pe_process(void *self, float *io, int frames);
/* voice.c */
void pe_voice_start(prism *m, int i, int fresh);
void pe_voice_render(prism *m, int vi, float *io, float *sx, int frames, const route_t *routes, int nr,
                     const float *free_now, float *loud);
/* workers.c */
void pe_workers_stop(prism *m);
void pe_workers_start(prism *m, int n);
void pe_play_voices(prism *m, float *io, int frames, const route_t *routes, int nr, const float *free_now,
                    float *loud);

#endif
