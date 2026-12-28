/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* instrument.h -- what every instrument in here is made of.
 *
 * One file, one instrument: a pi_desc at the bottom of it, named pi_ and the
 * file's name, listed in instruments.c. Its functions run on the audio
 * thread, apart from create, destroy and load. Sound is 32-bit float,
 * stereo, interleaved, and process() adds to what is in the buffer.
 */
#ifndef PI_INSTRUMENT_H
#define PI_INSTRUMENT_H

#include "prismo_instruments.h"

#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef prismo_instrument_param pi_param_info;
enum {
    PI_PARAM_LOG = PRISMO_INSTRUMENT_LOG,
    PI_PARAM_STEPPED = PRISMO_INSTRUMENT_STEPPED,
    PI_PARAM_TOGGLE = PRISMO_INSTRUMENT_TOGGLE
};

/* `note` names the voice as well as its pitch, so a note-off and any per-note
 * change say which note they belong to. */
enum {
    PI_EV_NOTE_ON,    /* value = velocity, 0..1 */
    PI_EV_NOTE_OFF,
    PI_EV_ALL_OFF,    /* release everything */
    PI_EV_BEND,       /* value = semitones, every voice */
    PI_EV_PRESSURE,   /* value = 0..1; note < 0 means every voice */
    PI_EV_NOTE_BEND,  /* value = semitones for the voice playing `note`, on top of BEND */
    PI_EV_TUNE,       /* value = `note`'s offset from equal temperament; note < 0 clears them all */
    PI_EV_SLIDE,      /* value = 0..1, the third MPE dimension */
    PI_EV_POLYPHONY   /* value = how many voices it may use (0: all it has) */
};
typedef struct pi_event {
    int type, note;
    float value;
} pi_event;

typedef struct pi_ctx {
    float sample_rate;
    int max_block; /* process() never gets more frames than this */
    float bpm;     /* the tempo now: keep the pointer from create() and read it in process() */
    const prismo_instrument_streams *streams; /* or NULL */
} pi_ctx;

typedef struct pi_desc {
    const char *id, *name;
    int num_params;
    const pi_param_info *params;
    void *(*create)(const pi_ctx *ctx);
    void (*destroy)(void *self);
    void (*reset)(void *self);
    void (*set_param)(void *self, int index, float value); /* already in range */
    void (*process)(void *self, float *io, int frames);
    void (*event)(void *self, const pi_event *ev);
    float (*readout)(void *self, int what); /* may be NULL */
    /* sound for sample `which`, copied from `data`, or read from `stream` when data is NULL */
    int (*load)(void *self, int which, const float *data, int stream, int frames, float rate, int root); /* may be NULL */
    int samples; /* how many it takes */
} pi_desc;

/* Reading a stream one sample at a time. Call pi_reader_begin on every reader
 * at the start of each process() (it forgets the block it held: the host may
 * reuse it between calls), then pi_reader_at for each frame. Blocks that
 * aren't in yet read as silence. */
typedef struct pi_reader {
    int stream, block;
    const float *p;
} pi_reader;
static inline void pi_reader_begin(pi_reader *r) { r->block = -1, r->p = 0; }
static inline float pi_reader_at(pi_reader *r, const pi_ctx *ctx, long frame) {
    if (frame < 0 || !ctx->streams) return 0.f;
    const int bf = ctx->streams->block_frames;
    int b = (int)(frame / bf);
    if (b != r->block) {
        r->block = b;
        r->p = ctx->streams->block(ctx->streams->self, r->stream, b);
    }
    return r->p ? r->p[frame - (long)b * bf] : 0.f;
}

/* Note values for anything that follows the tempo, as a stepped control's
 * choices, and their length in beats. Step 0 is OFF: free, not synced.
 * T = triplet, D = dotted. */
#define PI_DIVISIONS "OFF|1/32|1/16T|1/16|1/8T|1/16D|1/8|1/4T|1/8D|1/4|1/2T|1/4D|1/2|1 BAR|2 BAR|4 BAR"
#define PI_DIVISION_COUNT 16
static const float pi_division_beats[PI_DIVISION_COUNT] = {
    0.f, 0.125f, 1.f / 6.f, 0.25f, 1.f / 3.f, 0.375f, 0.5f, 2.f / 3.f,
    0.75f, 1.f, 4.f / 3.f, 1.5f, 2.f, 4.f, 8.f, 16.f};

#endif
