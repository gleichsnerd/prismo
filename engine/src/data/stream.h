/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* data/stream.h -- reading a streamed sound (prismo_streams) one frame at a time on the audio
 * thread. Every reader forgets its block at the start of each render (pe_reader_begin): the host
 * may reuse its blocks between calls. A block not in yet reads as silence. */
#ifndef PRISMO_DATA_STREAM_H
#define PRISMO_DATA_STREAM_H

#include "prismo_engine.h"

typedef struct pe_reader {
    int stream, block;
    const float *p;
} pe_reader;

static inline void pe_reader_begin(pe_reader *r) { r->block = -1, r->p = 0; }
static inline float pe_reader_at(pe_reader *r, const prismo_streams *s, long frame) {
    if (frame < 0 || !s->block) return 0.f;
    const int bf = s->block_frames;
    int b = (int)(frame / bf);
    if (b != r->block) {
        r->block = b;
        r->p = s->block(s->user, r->stream, b);
    }
    return r->p ? r->p[frame - (long)b * bf] : 0.f;
}

#endif
