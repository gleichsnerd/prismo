/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* osc/read.h -- reading a sample (in memory or streamed), its side, between frames.
 * Part of osc/osc.h. */
#ifndef PRISMO_OSC_READ_H
#define PRISMO_OSC_READ_H

static inline float smp_at(const engine *m, const psample *s, pe_reader *r, long i) {
    if (i < 0 || i >= s->frames) return 0.f;
    if (s->audio) return s->audio[i];
    r->stream = s->stream;
    return pe_reader_at(r, &m->streams, i);
}
/* the side at f, between two frames (it carries no pitch of its own to keep clean) */
static inline float side_read(const engine *m, const psample *s, pe_reader *r, const pzone *z, double f) {
    long i = (long)floor(f);
    float t = (float)(f - (double)i);
    long a = z->start + i, b = i + 1 < z->len ? a + 1 : a;
    if (a < 0 || b >= s->frames) return 0.f;
    if (s->side) return s->side[a] + (s->side[b] - s->side[a]) * t;
    r->stream = s->side_stream;
    float x0 = pe_reader_at(r, &m->streams, a);
    return x0 + (pe_reader_at(r, &m->streams, b) - x0) * t;
}
static inline float smp_read(const engine *m, const psample *s, pe_reader *r, const pzone *z, double f) {
    long i = (long)floor(f);
    float t = (float)(f - (double)i);
    long b = z->start;
    float xm = i - 1 >= 0 ? smp_at(m, s, r, b + i - 1) : 0.f, x0 = smp_at(m, s, r, b + i);
    float x1 = i + 1 < z->len ? smp_at(m, s, r, b + i + 1) : 0.f, x2 = i + 2 < z->len ? smp_at(m, s, r, b + i + 2) : 0.f;
    float c1 = 0.5f * (x1 - xm), c2 = xm - 2.5f * x0 + 2.f * x1 - 0.5f * x2, c3 = 0.5f * (x2 - xm) + 1.5f * (x0 - x1);
    return ((c3 * t + c2) * t + c1) * t + x0;
}

#endif
