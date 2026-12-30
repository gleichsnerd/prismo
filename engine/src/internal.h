/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* internal.h -- the engine's own: its sizes, its state (struct engine, a voice, a sample),
 * and the functions its files share. Nothing here is public: see include/prismo_engine.h. */
#ifndef PRISMO_INTERNAL_H
#define PRISMO_INTERNAL_H

#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include <stdatomic.h>

#include "prismo_engine.h"
#include "dsp/dsp.h"
#include "dsp/simd.h"
#include "dsp/wavetable.h"
#include "util/threads.h"
#include "data/stream.h"
#include "poly.h"
#include "fx/fx.h"

#define NOSC PRISMO_OSCS
#define UNI 16
#define NLFO PRISMO_LFOS
#define NENV 3 /* ENV 2-4 */
#define NMAC 8
#define NMOD 64
#define CR 32         /* samples between modulation updates */
#define CR_FAST 4     /* and between them when something moves as fast as sound does */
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
    pe_reader rd[NOSC][UNI], rs[NOSC][UNI]; /* rs: the side's */
    int zone[NOSC];
    float wst[NOSC][UNI][5];  /* per copy: the warp filter's state [0, 2..4], its last sample [1] (SELF FM) */
    float sub_ph;
    double nz_pos;
    pe_reader nz_rd, nz_srd;
    float noise_lp[2];
    dsp_svf sv[2][2][4];       /* filter, channel, stage */
    float st[2][2][8];
    float *comb[2];
    int comb_at[2], key;
    env e[NENV];
    float lfo_ph[NLFO], lfo_held[NLFO], lfo_prev[NLFO], lfo_sm[NLFO], lfo_x[NLFO][3];
    float age;                /* seconds since the note began: the LFOs' RISE */
    float rnd, rnd2, press, slide, alt;
    float note_mod[D_COUNT]; /* the host's per-note offsets, by destination, in the matrix's units */
    int has_note_mod;
    env amp;        /* the amp envelope, when it has a hold or curves (else poly_voice_adsr runs it) */
    float amp_out;  /* its level at the end of the last block, ramped from */
    float src[S_COUNT];       /* its sources as last worked out: the rack follows the newest's */
    struct grain {            /* GRANULAR: a grain plays a stretch of the sample through a window */
        double pos, inc;
        float age, len, pl, pr; /* samples in, how long, its pan's two gains */
    } gr[NOSC][GR_MAX];
    float gr_due[NOSC];       /* samples until the next grain */
    double scan[NOSC];        /* GRANULAR, SPECTRAL: seconds of the sample SCAN has moved through */
    struct { int uni, stack, placed; float det, spread, inc[UNI], width, pan, l[UNI], r[UNI]; } uc[NOSC]; /* what unison's copies came to, last block */
    float heard[7], amp_was;  /* the audio sources: what each came to over the last few samples; AMP's, to go on from */
    struct { const float *ta, *tb, *ua, *ub; float ff, gg, morph; } mo[NOSC]; /* what `between` holds */
    float rise, fall;         /* RISE: 0-1 from the note's start; FALL: 0-1 from its release */
} pvoice;
typedef struct {
    int src, dst, aux, bip;
    float amt, curve;
} route_t;
struct engine;
typedef struct { /* a thread that takes voices when there are some to take */
    struct engine *m;
    int id;
    pe_thread th;
    float buf[2 * CHUNK], loud;
    float sbuf[4 * CHUNK]; /* what its voices' sources send the buses themselves: bus 1 L R, then bus 2 */
    unsigned buf_gen; /* the round its buffer holds */
} pworker;
/* A table between two of its frames, worked out once and kept while nothing moves its POSITION: a read is
 * then two neighbours of one table and not of two. Each level's has its first sample again at the end. */
#define MIX_LEVELS 12
typedef struct {
    struct { const float *a, *b; float f; } made[MIX_LEVELS], asked[MIX_LEVELS]; /* what each level holds; what was last wanted of it */
    float t[2 * WT_N + 2 * MIX_LEVELS];
} pmixed;
typedef struct engine {
    float sr, bpm, p[P_COUNT];
    int max_block;
    prismo_streams streams; /* where streamed sounds are read from (block NULL: none) */
    pe_poly poly;
    float *mip[NOSC];
    float *mip2[NOSC];        /* a second table for MORPH to go to (NULL: none) */
    int frames2[NOSC];
    float *between;           /* each voice's own mixture of the two, while there are two: WT_N + 1 for each oscillator */
    pmixed mixed[NOSC];
    int frames[NOSC];
    float *spec[NOSC];        /* SPECTRAL: the sample's spectrum along it, as a table of its own */
    int spec_frames[NOSC];
    float spec_secs[NOSC];    /* how long the sample its frames came from is */
    psample smp[NOSC];
    float *nz_audio, *nz_side; /* the noise's sample mixed down, and what that lost (a stereo one) */
    int nz_stream, nz_frames, nz_side_stream;
    float nz_rate;
    float lfo_tab[NLFO][LFO_TAB];
    pvoice v[POLY_VOICES];
    float *combs;
    float lfo_ph[NLFO], lfo_held[NLFO], lfo_prev[NLFO], lfo_x[NLFO][3]; /* the FREE ones */
    float press, slide;
    float lfo_was[NLFO], lfo_held_was[NLFO], lfo_prev_was[NLFO]; /* the same as this block began, for the FAST ones */
    uint32_t lfo_seed;
    int quick, at0;  /* something moves at audio speed; how far into the block the voices have got */
    uint32_t rng, lfo_rng; /* lfo_rng: the FREE LFOs' own, so they never move the notes' random starts */
    int newest, max_uni, alt; /* ALTERNATE: flips with each note */
    float max_ir;
    pfx fx[FX_SLOTS];
    dsp_svf cut[FX_SLOTS][2][2]; /* each slot's LO CUT and HI CUT, per channel */
    float mixbuf[2 * CHUNK], wet[2 * CHUNK];
    float sendbuf[4 * CHUNK]; /* the sources' own sends this block (bus 1 L R, bus 2 L R), when src_sends */
    int src_sends;
    float busbuf[2][2 * CHUNK], band[3][2 * CHUNK]; /* the send buses; the main rack split low, mid, high */
    float split_st[2][4];                             /* per channel: the two crossovers' states */
    dsp_svf split_sv[2][12];                           /* the same at 24 dB: Linkwitz-Riley, four filters each */
    int bus_used;                                     /* a slot sits on a bus: its tail rings on */
    int hush;
    _Atomic float show[7], show_lfo[NLFO], show_env[4]; /* for the views: written here, read on theirs */
    /* voices over cores (pe_set_limits' worker threads): each round the audio thread posts
     * the voices to play; whoever is free takes the next by ticket (round << 8 | index), the
     * audio thread too, so it only ever waits for a voice already being played */
    int nworkers, quit, placed;
    pe_thread_id under; /* the thread the workers run just under: whichever's rendering */
    pworker wk[MAX_WORKERS];
    pe_mutex mu;
    pe_cond go;
    unsigned gen;
    atomic_uint ticket, finished;
    int job_list[POLY_VOICES], job_n, job_frames, job_nr;
    const route_t *job_routes;
    const float *job_free;
    struct tbuild { /* a table made ready on its own thread, while the old one plays */
        pe_thread th;
        int started;
        float *data, *result; /* the frames given; the table made from them */
        int flen, n, count;   /* frame length and frames given; frames made */
        atomic_int state; /* 0 nothing, 1 being made, 2 ready, 3 failed */
    } bld[2 * NOSC]; /* each oscillator's own table, then the ones MORPH goes to */
} engine;
extern const prismo_param pe_params[P_COUNT];
/* the matrix destination that moves parameter `param` for one voice, or -1 */
int pe_note_dest(int param);

static inline float urand(uint32_t *s) {
    *s = *s * 1664525u + 1013904223u;
    return (float)(*s >> 8) / 16777216.f;
}

/* A control's value moved by `mod` (a sum of amounts times sources), kept in its range. */
static inline float modded(const engine *m, int param, float mod) {
    const prismo_param *in = &pe_params[param];
    float v = m->p[param];
    if (mod == 0.f) return v;
    if (in->flags & PRISMO_PARAM_LOG) v *= powf(in->max / in->min, mod);
    else v += mod * (in->max - in->min);
    return clampf(v, in->min, in->max);
}

#include "modulation.h"

/* engine.c: the engine itself */
engine *pe_create(float sample_rate, int max_block);
void pe_destroy(engine *m);
void pe_reset(engine *m); /* silence: voices and tails; the controls kept */
static inline void pe_set_param(engine *m, int i, float v) { m->p[i] = v; }
void pe_apply_event(engine *m, const pe_event *ev);
float pe_readout(engine *m, int what);
void pe_set_limits(engine *m, int max_unison, float max_ir, int workers);
int pe_set_streams(engine *m, const prismo_streams *s);
int pe_load_impulse(engine *m, int slot, const float *audio, int frames, int channels, float rate);
/* process.c: the next `frames` (at most max_block) added into io, stereo interleaved */
void pe_process(engine *m, float *io, int frames);
/* voice.c */
void pe_voice_start(engine *m, int i, int fresh);
void pe_voice_render(engine *m, int vi, float *io, float *sx, int frames, const route_t *routes, int nr,
                     const float *free_now, float *loud);
/* workers.c */
void pe_workers_stop(engine *m);
void pe_workers_start(engine *m, int n);
void pe_play_voices(engine *m, float *io, int frames, const route_t *routes, int nr, const float *free_now, float *loud);
/* data/tables.c: wavetables */
const float *pe_builtin_table(int *frames);
void pe_free_table(float *t);
void pe_table_drop(struct tbuild *b);
int pe_load_table(engine *m, int osc, const float *frames, int frame_len, int count);
int pe_load_morph(engine *m, int osc, const float *frames, int frame_len, int count);
int pe_load_table_later(engine *m, int osc, const float *frames, int frame_len, int count);
int pe_commit_tables(engine *m);
int pe_builtin_back(engine *m, int osc);
int pe_tables_pending(engine *m);
/* data/samples.c: stream < 0 for audio in memory */
int pe_load_sample(engine *m, int osc, const prismo_zone *zones, int n, const float *audio, int frames, int stream);
int pe_load_side(engine *m, int osc, const float *side, int frames, int stream);
int pe_load_noise(engine *m, const float *audio, int frames, float rate, int stream);
int pe_load_noise_side(engine *m, const float *side, int frames, int stream);

#endif
