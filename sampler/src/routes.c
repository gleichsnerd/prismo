/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* routes.c -- what moves in a zone besides its envelopes: giving it LFOs, and routes from wheels, pedals,
 * pressure, velocity and the key to its pitch, level, filter and times. */
#include "internal.h"

#include <stdlib.h>
#include <string.h>

void prismo_sampler_motion_init(prismo_sampler_motion *m) {
    if (!m) return;
    memset(m, 0, sizeof *m);
    m->penv_sustain = 0.f;
}

int prismo_sampler_move_zone(prismo_sampler *s, int index, const prismo_sampler_motion *m) {
    if (!s || !m || index < 0 || index >= s->zone_count) return -1;
    float sum = m->penv_amount + m->penv_delay + m->penv_attack + m->penv_hold + m->penv_decay + m->penv_sustain + m->penv_release;
    for (int i = 0; i < PRISMO_SAMPLER_LFOS; i++) {
        const prismo_sampler_lfo *f = &m->lfo[i];
        if (f->wave < PRISMO_SAMPLER_WAVE_SINE || f->wave > PRISMO_SAMPLER_WAVE_SAW) return -1;
        sum += f->delay + f->fade + f->rate + f->pitch + f->level + f->cutoff;
    }
    if (!isfinite(sum)) return -1;
    s->zones[index].motion = *m;
    s->zones[index].moves = 1;
    return 0;
}

int prismo_sampler_route_zone(prismo_sampler *s, int index, const prismo_sampler_route *routes, int count) {
    if (!s || index < 0 || index >= s->zone_count || count < 0 || count > PRISMO_SAMPLER_MAX_ROUTES || (count && !routes)) return -1;
    for (int i = 0; i < count; i++) {
        const prismo_sampler_route *r = &routes[i];
        if (r->from < 0 || r->from >= PRISMO_SAMPLER_FROMS || r->by < 0 || r->by >= PRISMO_SAMPLER_FROMS) return -1;
        if (r->to < 0 || r->to >= PRISMO_SAMPLER_TOS) return -1;
        if (r->curve < PRISMO_SAMPLER_CURVE_LINEAR || r->curve > PRISMO_SAMPLER_CURVE_SQUARE) return -1;
        if (!isfinite(r->lo) || !isfinite(r->hi) || !isfinite(r->amount)) return -1;
    }
    prismo_sampler_route *copy = NULL;
    if (count) {
        copy = (prismo_sampler_route *)malloc(sizeof *copy * (size_t)count);
        if (!copy) return -1;
        memcpy(copy, routes, sizeof *copy * (size_t)count);
    }
    free(s->zones[index].routes);
    s->zones[index].routes = copy;
    s->zones[index].route_count = count;
    s->turns++;
    return 0;
}

void zones_free(prismo_sampler *s) {
    for (int i = 0; i < s->zone_count; i++) free(s->zones[i].routes);
    free(s->zones);
    s->zones = NULL;
    s->zone_count = 0;
}

/* ---- reading them ---------------------------------------------------------------------------- */

static float from_at(const prismo_sampler *s, int from, int note, float velocity) {
    switch (from) {
    case PRISMO_SAMPLER_FROM_VELOCITY: return velocity;
    case PRISMO_SAMPLER_FROM_KEY: return (float)note / 127.f;
    case PRISMO_SAMPLER_FROM_NOTHING: return 1.f;
    default: return s->controls[from];
    }
}

/* 40 log10 over 96 dB: SoundFont's idea of what's even to the ear */
static float concave(float t) { return t >= 1.f ? 1.f : fminf(1.f, -(400.f / 960.f) * log10f(1.f - t)); }

static float curve_at(int curve, float t) {
    switch (curve) {
    case PRISMO_SAMPLER_CURVE_CONCAVE: return concave(t);
    case PRISMO_SAMPLER_CURVE_CONVEX: return 1.f - concave(1.f - t);
    case PRISMO_SAMPLER_CURVE_SWITCH: return t >= 0.5f ? 1.f : 0.f;
    case PRISMO_SAMPLER_CURVE_POWER: return sqrtf(t);
    case PRISMO_SAMPLER_CURVE_SQUARE: return t * t;
    default: return t;
    }
}

static float route_at(const prismo_sampler *s, const prismo_sampler_route *r, int note, float velocity) {
    float x = from_at(s, r->from, note, velocity);
    float t = r->lo == r->hi ? (x >= r->hi ? 1.f : 0.f) : clampf((x - r->lo) / (r->hi - r->lo), 0.f, 1.f);
    if (!r->both_ways)
        t = curve_at(r->curve, t);
    else if (r->curve == PRISMO_SAMPLER_CURVE_SWITCH)
        t = t >= 0.5f ? 1.f : -1.f;
    else
        t = t >= 0.5f ? curve_at(r->curve, 2.f * t - 1.f) : -curve_at(r->curve, 1.f - 2.f * t);
    return t * from_at(s, r->by, note, velocity) * r->amount;
}

void routes_sum(const prismo_sampler *s, const zone *z, int note, float velocity, float *to) {
    float gain = 1.f;
    for (int i = 0; i < SUMS; i++) to[i] = 0.f;
    for (int i = 0; i < z->route_count; i++) {
        const prismo_sampler_route *r = &z->routes[i];
        if (r->to < SUMS)
            to[r->to] += route_at(s, r, note, velocity);
        else if (r->to == PRISMO_SAMPLER_TO_GAIN)
            gain *= fmaxf(0.f, route_at(s, r, note, velocity));
    }
    float db = to[PRISMO_SAMPLER_TO_LEVEL];
    to[PRISMO_SAMPLER_TO_LEVEL] = db <= -95.f ? 0.f : gain * db_to_gain(fminf(db, 48.f));
}

float routes_time(const prismo_sampler *s, const zone *z, int note, float velocity, int to) {
    float sum = 0.f;
    for (int i = 0; i < z->route_count; i++)
        if (z->routes[i].to == to) sum += route_at(s, &z->routes[i], note, velocity);
    return sum == 0.f ? 1.f : exp2f(clampf(sum, -20.f, 20.f));
}

int routes_play(const prismo_sampler *s, const zone *z, int note, float velocity) {
    for (int i = 0; i < z->route_count; i++) {
        const prismo_sampler_route *r = &z->routes[i];
        if (r->to != PRISMO_SAMPLER_TO_PLAYS) continue;
        float x = from_at(s, r->from, note, velocity);
        if (x < r->lo || x > r->hi) return 0;
    }
    return 1;
}
