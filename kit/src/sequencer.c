/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* sequencer.c -- patterns, and the hits they make in a stretch of time.
 *
 * Hits are gathered for a stretch (from, to]: open at the start, closed at the end, so
 * stretches laid end to end never drop a hit or play one twice.
 *
 * Time is in beats from the start of the current cycle (one time round the current
 * pattern). A step's hits can fall outside its cycle: a nudge or flam on step 1 lands just
 * before the cycle starts, a late nudge on the last step just after it ends. So the hits in
 * a stretch come from the cycle before, this one, and the next. */
#include "internal.h"

#include <stdlib.h>
#include <string.h>

static const int spb_of[] = {2, 3, 4, 6, 8};

static int steps_per_beat(const prismo_kit *k) { return spb_of[clampi((int)k->kp[KP_STEPS_PER_BEAT], 0, 4)]; }

void seq_init(prismo_kit *k) {
    for (int p = 0; p < PRISMO_KIT_PATTERNS; p++) k->patterns[p].length = 16;
    k->cur = k->prev = 0;
    k->queued = -1;
    k->pos = 0.0;
    k->cycle = 0;
    k->prev_valid = 0;
}

double seq_cycle_beats(const prismo_kit *k, int pattern) {
    return (double)k->patterns[pattern].length / steps_per_beat(k);
}

void seq_wrap(prismo_kit *k) {
    k->pos -= seq_cycle_beats(k, k->cur);
    k->prev = k->cur;
    if (k->queued >= 0) k->cur = k->queued, k->queued = -1;
    k->cycle++;
    k->prev_valid = 1;
}

/* the same answer for the same step on the same time round, however the time is cut up */
static float chance_roll(uint32_t seed, int64_t cycle, int pad, int step) {
    uint32_t h = seed ^ ((uint32_t)cycle * 0x9E3779B1u) ^ (uint32_t)(pad * 0x85EBCA77u) ^ (uint32_t)(step * 0xC2B2AE3Du);
    h ^= h >> 16, h *= 0x7FEB352Du, h ^= h >> 15, h *= 0x846CA68Bu, h ^= h >> 16;
    return (h >> 8) * (1.f / 16777216.f);
}

static int add_hit(hit *out, int n, int cap, double at, int pad, float vel) {
    if (n >= cap) return n;
    int i = n;
    while (i > 0 && (out[i - 1].at > at || (out[i - 1].at == at && out[i - 1].pad > pad))) out[i] = out[i - 1], i--;
    out[i].at = at, out[i].pad = pad, out[i].vel = vel;
    return n + 1;
}

int seq_hits(prismo_kit *k, double from, double to, hit *out, int cap) {
    int n = 0, spb = steps_per_beat(k);
    double sl = 1.0 / spb;
    double swing = (spb % 2 == 0) ? (k->kp[KP_SWING] - 0.5) * 2.0 * sl : 0.0;
    double flam = 0.018 * k->kp[KP_TEMPO] / 60.0; /* 18 ms, in beats */
    for (int c = -1; c <= 1; c++) {
        int pid;
        double offset;
        if (c < 0) {
            if (!k->prev_valid) continue;
            pid = k->prev, offset = -seq_cycle_beats(k, k->prev);
        } else if (c == 0) {
            pid = k->cur, offset = 0.0;
        } else {
            pid = k->queued >= 0 ? k->queued : k->cur, offset = seq_cycle_beats(k, k->cur);
        }
        const pattern *pt = &k->patterns[pid];
        int s0 = (int)floor((from - offset) / sl) - 2, s1 = (int)ceil((to - offset) / sl) + 2;
        if (s0 < 0) s0 = 0;
        if (s1 > pt->length) s1 = pt->length;
        for (int s = s0; s < s1; s++)
            for (int pad = 0; pad < PRISMO_KIT_PADS; pad++) {
                const step_cell *cell = &pt->s[pad][s];
                if (cell->vel <= 0.f) continue;
                if (cell->chance < 1.f && chance_roll(0x5EEDA5A5u, k->cycle + c, pad, s) >= cell->chance) continue;
                double base = offset + s * sl + (s % 2 ? swing : 0.0) + cell->nudge * sl;
                int r = cell->ratchet < 1 ? 1 : cell->ratchet;
                if (cell->flam && base - flam > from && base - flam <= to) n = add_hit(out, n, cap, base - flam, pad, cell->vel * 0.5f);
                for (int j = 0; j < r; j++) {
                    double at = base + j * sl / r;
                    if (at > from && at <= to) n = add_hit(out, n, cap, at, pad, cell->vel);
                }
            }
    }
    return n;
}

/* ---- the public sequencer calls ---- */

static step_cell *cell_at(const prismo_kit *k, int pattern, int pad, int step) {
    if (!k || pattern < 0 || pattern >= PRISMO_KIT_PATTERNS || pad < 0 || pad >= PRISMO_KIT_PADS || step < 0 ||
        step >= PRISMO_KIT_MAX_STEPS)
        return NULL;
    return (step_cell *)&k->patterns[pattern].s[pad][step];
}

int prismo_kit_set_step(prismo_kit *k, int pattern, int pad, int step, const prismo_kit_step *s) {
    step_cell *c = cell_at(k, pattern, pad, step);
    if (!c || !s) return -1;
    float vel = s->velocity == s->velocity ? s->velocity : 0.f;
    c->vel = clampf(vel, 0.f, 1.f);
    c->chance = s->chance == s->chance ? clampf(s->chance, 0.f, 1.f) : 1.f;
    c->flam = s->flam != 0;
    c->ratchet = (int8_t)clampi(s->ratchet, 1, 8);
    c->nudge = s->nudge == s->nudge ? clampf(s->nudge, -0.5f, 0.5f) : 0.f;
    return 0;
}

int prismo_kit_get_step(const prismo_kit *k, int pattern, int pad, int step, prismo_kit_step *s) {
    const step_cell *c = cell_at(k, pattern, pad, step);
    if (!c || !s) return -1;
    s->velocity = c->vel, s->chance = c->chance, s->flam = c->flam, s->ratchet = c->ratchet, s->nudge = c->nudge;
    return 0;
}

int prismo_kit_set_length(prismo_kit *k, int pattern, int steps) {
    if (!k || pattern < 0 || pattern >= PRISMO_KIT_PATTERNS || steps < 1 || steps > PRISMO_KIT_MAX_STEPS) return -1;
    k->patterns[pattern].length = steps;
    if (pattern == k->cur && k->pos >= seq_cycle_beats(k, pattern)) k->pos = fmod(k->pos, seq_cycle_beats(k, pattern));
    return 0;
}

int prismo_kit_length(const prismo_kit *k, int pattern) {
    return k && pattern >= 0 && pattern < PRISMO_KIT_PATTERNS ? k->patterns[pattern].length : 0;
}

void prismo_kit_clear_pattern(prismo_kit *k, int pattern) {
    if (!k || pattern < 0 || pattern >= PRISMO_KIT_PATTERNS) return;
    memset(k->patterns[pattern].s, 0, sizeof k->patterns[pattern].s);
}

void prismo_kit_play(prismo_kit *k, int playing) {
    if (!k) return;
    if (playing && !k->playing) k->prev_valid = 0;
    k->playing = playing != 0;
}

int prismo_kit_playing(const prismo_kit *k) { return k ? k->playing : 0; }

void prismo_kit_queue_pattern(prismo_kit *k, int pattern) {
    if (!k || pattern < 0 || pattern >= PRISMO_KIT_PATTERNS) return;
    if (k->playing) {
        k->queued = pattern == k->cur ? -1 : pattern;
    } else {
        k->cur = pattern;
        k->queued = -1;
        double len = seq_cycle_beats(k, pattern);
        if (k->pos >= len) k->pos = fmod(k->pos, len);
    }
}

void prismo_kit_locate(prismo_kit *k, double beat) {
    if (!k || beat != beat) return;
    beat = beat < 0.0 ? 0.0 : beat > 1e9 ? 1e9 : beat; /* a thousand years of song: more would overflow the count */
    double len = seq_cycle_beats(k, k->cur);
    double c = floor(beat / len);
    k->cycle = (int64_t)c;
    k->pos = beat - c * len;
    k->prev_valid = 0;
}

double prismo_kit_position(const prismo_kit *k) {
    return k ? (double)k->cycle * seq_cycle_beats(k, k->cur) + k->pos : 0.0;
}
