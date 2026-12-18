/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* data/load.c -- the data messages: wavetables, samples, noise, drawn LFOs, impulse responses, limits */
#include "osc/osc.h"

int pe_load(void *self, const float *data, int frames, float sr) {
    prism *m = (prism *)self;
    if (frames < 2) return -1;
    float magic = data[0];
    if (magic >= MAGIC_LATER_A && magic <= MAGIC_LATER_A + 2.f) {
        int w = (int)(magic - MAGIC_LATER_A);
        struct tbuild *b = &m->bld[w];
        pe_table_drop(b); /* one still being made for this oscillator: superseded */
        b->data = (float *)malloc(sizeof(float) * (size_t)frames);
        if (!b->data) return -1;
        memcpy(b->data, data, sizeof(float) * (size_t)frames);
        b->frames = frames;
        atomic_store(&b->state, 1);
        if (pk_thread_start(&b->th, pe_table_builder, b) == 0) {
            b->started = 1;
            return 0;
        }
        pe_table_builder(b); /* no threads: made now, swapped in now */
        if (atomic_load(&b->state) != 2) return pe_table_drop(b), -1;
        pe_free_table(m->mip[w]);
        m->mip[w] = b->result, m->frames[w] = b->count, b->result = NULL;
        atomic_store(&b->state, 0);
        return 0;
    }
    if (magic == MAGIC_COMMIT) {
        int bad = 0;
        for (int w = 0; w < NOSC; w++) {
            struct tbuild *b = &m->bld[w];
            int st = atomic_load_explicit(&b->state, memory_order_acquire);
            if (st == 2) {
                pe_table_settle(b);
                pe_free_table(m->mip[w]);
                m->mip[w] = b->result, m->frames[w] = b->count, b->result = NULL;
                atomic_store(&b->state, 0);
            } else if (st == 3) {
                pe_table_drop(b), bad = 1;
            }
        }
        return bad ? -1 : 0;
    }
    if (magic == MAGIC_A || magic == MAGIC_B || magic == MAGIC_C) {
        int w = magic == MAGIC_A ? 0 : magic == MAGIC_B ? 1 : 2, count = 0;
        float *mip = wt_load_table(data, frames, &count);
        if (!mip) return -1;
        pe_free_table(m->mip[w]);
        m->mip[w] = mip;
        m->frames[w] = count;
        return 0;
    }
    if (magic == MAGIC_SAMPLE) return frames >= 3 ? pe_load_zones(m, data, frames) : -1;
    if (magic == MAGIC_SIDE) { /* the side of the sample an oscillator has: the same frames, or it's refused */
        int w = frames >= 2 ? (int)data[1] : -1;
        if (w < 0 || w >= NOSC || m->smp[w].nz <= 0) return -1;
        psample *s = &m->smp[w];
        float *copy = NULL;
        int stream = -1;
        if (frames == 4 && data[2] == PK_STREAM_MARK) {
            stream = (int)data[3];
            if (!m->ctx->host || stream < 0 || m->ctx->host->frames(m->ctx->host->self, stream) != s->frames) return -1;
        } else if (frames - 2 == s->frames) {
            copy = (float *)malloc(sizeof(float) * (size_t)s->frames);
            if (!copy) return -1;
            memcpy(copy, data + 2, sizeof(float) * (size_t)s->frames);
        } else if (frames != 2) {
            return -1;
        }
        float *old = s->side;
        s->side = copy, s->side_stream = stream;
        free(old);
        return 0;
    }
    if (magic == MAGIC_NOISE) {
        int n = frames - 2, stream = -1;
        float rate = data[1] > 0.f ? data[1] : sr;
        if (n == 2 && data[2] == PK_STREAM_MARK) {
            stream = (int)data[3];
            n = m->ctx->host && stream >= 0 ? m->ctx->host->frames(m->ctx->host->self, stream) : 0;
        }
        float *copy = NULL;
        if (n >= 2 && stream < 0) {
            copy = (float *)malloc(sizeof(float) * (size_t)n);
            if (!copy) return -1;
            memcpy(copy, data + 2, sizeof(float) * (size_t)n);
        }
        free(m->nz_audio), free(m->nz_side);
        m->nz_audio = copy, m->nz_side = NULL, m->nz_side_stream = -1;
        m->nz_stream = stream;
        m->nz_frames = n >= 2 ? n : 0;
        m->nz_rate = rate;
        pk_poly_reset(&m->poly);
        return 0;
    }
    if (magic == MAGIC_NOISE_SIDE) { /* the same frames as the noise's sample, or it's refused */
        float *copy = NULL;
        int stream = -1;
        if (frames == 4 && data[2] == PK_STREAM_MARK) {
            stream = (int)data[3];
            if (!m->ctx->host || stream < 0 || m->ctx->host->frames(m->ctx->host->self, stream) != m->nz_frames) return -1;
        } else if (m->nz_frames >= 2 && frames - 2 == m->nz_frames) {
            copy = (float *)malloc(sizeof(float) * (size_t)m->nz_frames);
            if (!copy) return -1;
            memcpy(copy, data + 2, sizeof(float) * (size_t)m->nz_frames);
        } else if (frames != 2) {
            return -1;
        }
        free(m->nz_side);
        m->nz_side = copy, m->nz_side_stream = stream;
        return 0;
    }
    if (magic == MAGIC_LFO) {
        int l = (int)data[1], n = frames - 2;
        if (l < 0 || l >= NLFO || n < 1) return -1;
        for (int i = 0; i < LFO_TAB; i++) {
            float x = n > 1 ? (float)i / (LFO_TAB - 1) * (float)(n - 1) : 0.f;
            int i0 = (int)x, i1 = i0 + 1 < n ? i0 + 1 : i0;
            m->lfo_tab[l][i] = clampf(data[2 + i0] + (data[2 + i1] - data[2 + i0]) * (x - (float)i0), -1.f, 1.f);
        }
        return 0;
    }
    if (magic == MAGIC_IR) {
        if (frames < 4) return -1;
        int slot = (int)data[1], ch = (int)data[2];
        if (slot < 0 || slot >= FX_SLOTS) return -1;
        fx_conv *c = NULL;
        if (ch > 0) {
            c = pe_fx_conv_make(data + 4, (frames - 4) / ch, ch, data[3] > 0.f ? data[3] : sr, m->sr, m->max_ir);
            if (!c) return -1;
        }
        pe_fx_conv_free(m->fx[slot].cv);
        m->fx[slot].cv = c;
        m->fx[slot].type = -1; /* starts clean */
        return 0;
    }
    if (magic == MAGIC_LIMITS) {
        int u = (int)data[1];
        m->max_uni = u < 1 ? 1 : (u > UNI ? UNI : u);
        if (frames >= 3 && data[2] > 0.f) m->max_ir = data[2];
        if (frames >= 4 && (int)data[3] != m->nworkers) pe_workers_start(m, (int)data[3] < 0 ? 0 : (int)data[3]);
        return 0;
    }
    return -1;
}
