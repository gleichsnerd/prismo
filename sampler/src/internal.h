/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* internal.h -- the sampler's state, shared by its source files.
 *
 *   sample.c   samples in memory and on streams, their band-limited copies, reading them
 *   zones.c    which zones a note plays: ranges, crossfades, round robin, choke groups
 *   routes.c   what LFOs, wheels, pedals and velocity move in a zone
 *   voice.c    one voice: pitch, interpolation, loops, envelopes, filter
 *   params.c   the parameter table
 *   sampler.c  lifetime, notes, the render loop
 */
#ifndef PRISMO_SAMPLER_INTERNAL_H
#define PRISMO_SAMPLER_INTERNAL_H

#include "prismo_sampler.h"

#include <stdint.h>

#include "dsp.h"
#include "params.h"

#define SUB 32         /* frames per control step: pitch, filter coefficients, smoothing */
#define MIPS 5         /* band-limited copies: the sample, then 1/2, 1/4, 1/8, 1/16 rate */
#define RR_GROUPS 256  /* round robin groups 1..255 */
#define KILL_SECONDS 0.005f /* how fast a stolen or choked voice fades out */

/* ---- samples ---- */
typedef struct sample {
    int frames, channels;
    float rate;
    /* in memory: planar channels, one array per band-limited level; levels[0] is the audio */
    float *level[MIPS][2];
    int level_frames[MIPS];
    int levels;
    /* on streams instead */
    int streamed;
    int stream[2];
    int shared; /* another sampler's: not to be freed here */
} sample;

/* A reader caches the stream block it read last, per channel: blocks may only be held for one
 * render call, so the cache is dropped at the start of each. */
typedef struct reader {
    int block[2];
    const float *data[2];
} reader;

/* ---- zones ---- */
typedef struct zone {
    prismo_sampler_zone z;
    float gain;          /* from gain_db */
    float pan_l, pan_r;  /* pan law for mono, balance for stereo */
    int start, end;      /* resolved: 0 <= start < end <= frames */
    int loop_start, loop_end, loop_fade; /* resolved, inside start..end; loop_end > loop_start */
    prismo_sampler_shape shape;
    prismo_sampler_motion motion;
    int moves; /* it has some */
    prismo_sampler_route *routes;
    int route_count;
} zone;

/* What routes add up to: each of PRISMO_SAMPLER_TO_* up to the envelopes' times, with the level as a gain
 * (TO_GAIN's in it). */
#define SUMS PRISMO_SAMPLER_TO_ATTACK

/* ---- envelopes ---- */
enum { ENV_IDLE, ENV_ATTACK, ENV_HOLD, ENV_DECAY, ENV_SUSTAIN, ENV_RELEASE };
typedef struct env {
    int stage;
    float level;
    float step;      /* attack: added per frame */
    int hold_left;
    float decay_k, release_k, sustain;
} env;

/* ---- voices ---- */
typedef struct voice {
    int active;
    int zone, smp;
    int note;
    float key;           /* the note as a pitch, for glide and key tracking */
    float velocity;
    uint64_t born;       /* for stealing: the oldest goes first */
    int released;        /* note off has come (or it is a one-shot that ignores it) */
    int sustained;       /* note off came while the pedal was down */
    int choke_group;
    float gain;          /* velocity, crossfade, zone level and release decay together */
    float kill;          /* 1 while alive; falls to 0 when stolen or choked */
    float kill_step;
    double pos;          /* in frames of the sample, always level 0's scale */
    int dir;             /* +1 forward, -1 back (ping-pong) */
    int looping;         /* wrap at the loop end while this is set */
    int wait;            /* frames before it begins */
    int in_loop;         /* has reached the loop start (ping-pong reflects only once inside) */
    float glide;         /* semitones still to glide, toward 0 */
    float glide_step;
    env amp, fenv, penv;
    int penv_wait;
    float lfo_age;            /* seconds since it began */
    float lfo_phase[PRISMO_SAMPLER_LFOS];
    float to[SUMS], now[SUMS]; /* where the routes are taking it, and where it's got to */
    unsigned heard;           /* the s->turns `to` is from */
    int settled;              /* `now` has got there */
    float moved_level;        /* the level the last step ended at */
    float z1[2][2], z2[2][2]; /* filter state: [stage][channel] */
    reader rd;
} voice;

struct prismo_sampler {
    float rate;
    int max_block;
    float values[P_COUNT];
    float smooth[P_SMOOTHED]; /* the smoothed values, stepped every SUB frames */

    sample *samples;
    int sample_count;
    zone *zones;
    int zone_count;

    voice voices[PRISMO_SAMPLER_MAX_VOICES];
    uint64_t clock;          /* frames rendered, and voices born */
    uint64_t births;
    int last_zone;
    float last_key;          /* where the next note glides from (-1: nowhere yet) */
    float bend;
    float key_tune[128];     /* how far each key is from equal temperament, in semitones */
    int pedal;
    float controls[PRISMO_SAMPLER_FROM_PRESSURE + 1];
    unsigned turns;          /* goes up as one of those moves */
    uint32_t rng;
    int rr_count[RR_GROUPS];
    int rr_last[RR_GROUPS];
    float key_velocity[128];
    uint64_t key_time[128];

    prismo_sampler_streams streams;
    int have_streams;
    int starved;

    float peak;
    float master_gain, master_l, master_r; /* where the output ramp ended last render */
    /* scratch, max_block frames each */
    float *bus_l, *bus_r;
    float *sub_tune, *sub_cut; /* the smoothed pitch and cutoff at each control step of a chunk */
};

/* sample.c */
int sample_add_memory(prismo_sampler *s, const float *audio, int frames, int channels, float rate);
int sample_add_stream(prismo_sampler *s, int left, int right, float rate);
int sample_share(prismo_sampler *s, const prismo_sampler *from);
void sample_free_all(prismo_sampler *s);
/* one frame at `pos` (level-0 frames) from band-limited level `lv`, into l and r */
void sample_read(prismo_sampler *s, const sample *sm, reader *rd, double pos, int lv, int hq, float *l, float *r);
void reader_drop(reader *rd);
/* which band-limited copy to read for a playback ratio */
int sample_level_for(const sample *sm, double ratio);

/* routes.c */
void routes_sum(const prismo_sampler *s, const zone *z, int note, float velocity, float *to);
/* how many times as long one of the times (TO_ATTACK ...) is */
float routes_time(const prismo_sampler *s, const zone *z, int note, float velocity, int to);
int routes_play(const prismo_sampler *s, const zone *z, int note, float velocity);
void zones_free(prismo_sampler *s);

/* zones.c */
int zone_resolve(const prismo_sampler *s, const prismo_sampler_zone *in, zone *out);
/* the zones a note on (or, with trigger RELEASE, a note off) plays, with each one's crossfade
 * gain; returns how many, at most `cap` */
int zones_for_note(prismo_sampler *s, int note, float velocity, int trigger, int *which, float *fade, int cap);

/* voice.c */
void voice_start(prismo_sampler *s, voice *v, int zone, int note, float velocity, float gain);
void voice_rezone(voice *v, const zone *z);
void voice_release(prismo_sampler *s, voice *v);
void voice_kill(prismo_sampler *s, voice *v);
void voice_render(prismo_sampler *s, voice *v, float *l, float *r, int frames);
void env_set(env *e, float rate, float a, float h, float d, float su, float r);

#endif
