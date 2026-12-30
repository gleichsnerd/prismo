/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* modulators.c -- what a SoundFont's wheels, pedals, pressure, keys and velocity do, as the sampler's routes. The
 * numbers are the specification's: 8.2 for what they're from, 8.1.2 for where they go. */
#include "internal.h"

#define LINEAR PRISMO_SAMPLER_CURVE_LINEAR
#define TO(what) PRISMO_SAMPLER_TO_##what

/* What every instrument has unless it says otherwise: being hit harder is louder, the wheel's vibrato and
 * pressure's, and the volume and expression pedals. (The balance and the pitch wheel are the track's. Being hit
 * softly making it darker is in the specification too, but what fonts are made with leaves that out.) */
static const modulator hit = {0x502, 48, 960, 0, 0};
static const modulator plain[] = {{0x81, 6, 50, 0, 0}, {0x0d, 6, 50, 0, 0}, {0x587, 48, 960, 0, 0}, {0x58b, 48, 960, 0, 0}};

/* Two of these are one, and the nearer to the sample is the one that's heeded. */
static int same(const modulator *a, const modulator *b) {
    return a->from == b->from && a->to == b->to && a->by == b->by && a->bent == b->bent;
}

void modulators_add(modulators *m, modulator x) {
    for (int i = 0; i < m->count; i++)
        if (same(&m->all[i], &x)) {
            m->all[i] = x;
            return;
        }
    if (m->count < (int)(sizeof m->all / sizeof *m->all)) m->all[m->count++] = x;
}

typedef struct from {
    int which;
    int downwards, both_ways, curve;
} from;

static int read_from(unsigned x, from *f) {
    const int n = (int)(x & 0x7f);
    if (x & 0x80) {
        if (n > 119) return -1;
        f->which = n;
    } else
        switch (n) {
        case 0: f->which = PRISMO_SAMPLER_FROM_NOTHING; break;
        case 2: f->which = PRISMO_SAMPLER_FROM_VELOCITY; break;
        case 3: f->which = PRISMO_SAMPLER_FROM_KEY; break;
        case 10:
        case 13: f->which = PRISMO_SAMPLER_FROM_PRESSURE; break;
        default: return -1;
        }
    f->downwards = (x >> 8) & 1, f->both_ways = (x >> 9) & 1, f->curve = (int)(x >> 10);
    return f->curve < 4 ? 0 : -1;
}
static int as_it_comes(const from *f) { return !f->downwards && !f->both_ways && f->curve == LINEAR; }

static void route(const modulator *m, float rings, const float rates[2], routes *to) {
    from a, b;
    if (read_from(m->from, &a) || read_from(m->by, &b)) return;
    /* Only one of the two can have a curve: the other's as it comes. */
    if (!as_it_comes(&b)) {
        const from c = a;
        a = b, b = c;
    }
    if (!as_it_comes(&b) || m->bent || !m->amount) return;
    const float x = (float)m->amount, doubled = x / 1200.f;
    const float faster = exp2f(clampf(x, -12000.f, 12000.f) / 1200.f) - 1.f;
    int where = -1;
    float by = 0.f, quieter = 0.f;
    float lo = a.downwards ? 1.f : 0.f, hi = 1.f - lo;
    switch (m->to) {
    case 5: where = TO(LFO_PITCH), by = x / 100.f; break;
    case 6: where = TO(LFO_PITCH) + 1, by = x / 100.f; break;
    case 7: where = TO(PENV), by = x / 100.f; break;
    case 8: where = TO(CUTOFF), by = doubled; break;
    case 9: { /* it can't ring less than not at all: that's as far as it goes */
        const float most = fmaxf(x, -10.f * fmaxf(rings, 0.f));
        where = TO(RESONANCE), by = resonance(rings + most / 10.f) - resonance(rings);
        quieter = -most / 20.f;
        if (x < 0.f && a.curve == LINEAR && !a.both_ways) hi = lo + (hi - lo) * clampf(rings / (-x / 10.f), 0.01f, 1.f);
        break;
    }
    case 10: where = TO(LFO_CUTOFF), by = doubled; break;
    case 11: where = TO(FENV), by = doubled; break;
    case 13: where = TO(LFO_LEVEL), by = x / 10.f; break;
    case 17: where = TO(PAN), by = x / 500.f; break;
    case 22: where = TO(LFO_RATE), by = rates[0] * faster; break;
    case 24: where = TO(LFO_RATE) + 1, by = rates[1] * faster; break;
    case 26: where = TO(FENV_ATTACK), by = doubled; break;
    case 28: where = TO(FENV_DECAY), by = doubled; break;
    case 30: where = TO(FENV_RELEASE), by = doubled; break;
    case 34: where = TO(ATTACK), by = doubled; break;
    case 35: where = TO(HOLD), by = doubled; break;
    case 36: where = TO(DECAY), by = doubled; break;
    case 38: where = TO(RELEASE), by = doubled; break;
    case 48: where = TO(LEVEL), by = -x / 10.f; break;
    case 51: where = TO(PITCH), by = x; break;
    case 52: where = TO(PITCH), by = x / 100.f; break;
    default: return;
    }
    prismo_sampler_route r = {a.which, where, a.curve, lo, hi, a.both_ways, b.which, by};
    *add_route(to, 0, 0, 0.f) = r;
    if (m->to == 9) {
        r.to = TO(LEVEL), r.amount = quieter;
        *add_route(to, 0, 0, 0.f) = r;
    }
}

int modulators_route(const modulators *instrument, const modulators *preset, float rings, const float rates[2], routes *to) {
    modulators all = {.count = 0};
    modulators_add(&all, hit);
    for (size_t i = 0; i < sizeof plain / sizeof *plain; i++) modulators_add(&all, plain[i]);
    for (int i = 0; i < instrument->count; i++) modulators_add(&all, instrument->all[i]);
    int harder = 0;
    const modulators *both[2] = {&all, preset};
    for (int k = 0; k < 2; k++)
        for (int i = 0; i < both[k]->count; i++)
            if (same(&both[k]->all[i], &hit)) harder += both[k]->all[i].amount;
    /* What the preset's say is besides what the instrument's do. */
    for (int k = 0; k < 2; k++)
        for (int i = 0; i < both[k]->count; i++)
            if (harder != hit.amount || !same(&both[k]->all[i], &hit)) route(&both[k]->all[i], rings, rates, to);
    return harder == hit.amount;
}
