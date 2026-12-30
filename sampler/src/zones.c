/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* zones.c -- checking a zone, and choosing which zones a note plays: key and velocity ranges
 * with equal-power crossfades at their edges, then one zone from each round robin group. */
#include "internal.h"

#include <stdlib.h>
#include <string.h>

int zone_resolve(const prismo_sampler *s, const prismo_sampler_zone *in, zone *out) {
    if (!in || in->sample < 0 || in->sample >= s->sample_count) return -1;
    const prismo_sampler_zone *z = in;
    if (!(z->key_lo <= z->key_hi) || !(z->vel_lo <= z->vel_hi)) return -1;
    if (!isfinite(z->root) || !isfinite(z->tune) || !isfinite(z->key_track)) return -1;
    if (z->loop_mode < PRISMO_SAMPLER_LOOP_OFF || z->loop_mode > PRISMO_SAMPLER_LOOP_SUSTAIN) return -1;
    if (z->trigger < PRISMO_SAMPLER_TRIGGER_ATTACK || z->trigger > PRISMO_SAMPLER_TRIGGER_CONTROL) return -1;
    int frames = s->samples[z->sample].frames;

    memset(out, 0, sizeof *out);
    out->z = *z;
    prismo_sampler_shape_init(&out->shape);
    prismo_sampler_motion_init(&out->motion);
    out->start = clampi(z->start, 0, frames - 1);
    out->end = z->end <= 0 || z->end > frames ? frames : z->end;
    if (out->end <= out->start) return -1;

    prismo_sampler_zone *c = &out->z;
    c->key_fade_lo = fmaxf(0.f, z->key_fade_lo);
    c->key_fade_hi = fmaxf(0.f, z->key_fade_hi);
    c->vel_fade_lo = fmaxf(0.f, z->vel_fade_lo);
    c->vel_fade_hi = fmaxf(0.f, z->vel_fade_hi);
    c->pan = clampf(z->pan == z->pan ? z->pan : 0.f, -1.f, 1.f);
    c->rr_group = clampi(z->rr_group, 0, RR_GROUPS - 1);
    c->rr_slot = c->rr_group ? (z->rr_slot < 1 ? 1 : z->rr_slot) : 0;
    c->choke_group = z->choke_group < 0 ? 0 : z->choke_group;
    c->release_decay_db = z->release_decay_db == z->release_decay_db ? fmaxf(0.f, z->release_decay_db) : 0.f;

    out->gain = db_to_gain(z->gain_db == z->gain_db ? clampf(z->gain_db, -96.f, 24.f) : 0.f);
    out->pan_l = c->pan > 0.f ? 1.f - c->pan : 1.f; /* balance: centre plays both sides at full level */
    out->pan_r = c->pan < 0.f ? 1.f + c->pan : 1.f;

    if (c->loop_mode != PRISMO_SAMPLER_LOOP_OFF) {
        int le = z->loop_end <= 0 || z->loop_end > out->end ? out->end : z->loop_end;
        int ls = clampi(z->loop_start, out->start, le);
        if (le - ls < 2) {
            c->loop_mode = PRISMO_SAMPLER_LOOP_OFF; /* nothing to loop */
        } else {
            out->loop_start = ls;
            out->loop_end = le;
            int fade = c->loop_mode == PRISMO_SAMPLER_LOOP_PINGPONG ? 0 : z->loop_fade;
            /* the fade reads the audio just before the loop start, so it can't be longer than
             * what the zone holds there, nor than the loop */
            fade = clampi(fade, 0, le - ls);
            fade = clampi(fade, 0, ls - out->start);
            out->loop_fade = fade;
        }
    }
    return 0;
}

/* how much of a zone sounds at `x`, a key or a velocity, given its range and fades */
static float edge_gain(float x, float lo, float hi, float fade_lo, float fade_hi) {
    float g = 1.f;
    if (fade_lo > 0.f && x < lo + fade_lo) g *= sinf((float)M_PI * 0.5f * clampf((x - lo) / fade_lo, 0.f, 1.f));
    if (fade_hi > 0.f && x > hi - fade_hi) g *= sinf((float)M_PI * 0.5f * clampf((hi - x) / fade_hi, 0.f, 1.f));
    return g;
}

static uint32_t rnd(prismo_sampler *s) {
    uint32_t x = s->rng;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    return s->rng = x;
}

/* the slot a round robin group plays this time, given the slots its candidates hold */
static int rr_pick(prismo_sampler *s, int group, const int *slots, int n) {
    int mode = (int)s->values[P_RR_MODE];
    int pick;
    if (mode == RR_CYCLE) {
        int top = 0;
        for (int i = 0; i < n; i++) top = slots[i] > top ? slots[i] : top;
        int want = s->rr_count[group]++ % top + 1;
        /* the slot asked for, or the next one there is, wrapping round */
        pick = -1;
        for (int i = 0; i < n; i++)
            if (slots[i] >= want && (pick < 0 || slots[i] < pick)) pick = slots[i];
        if (pick < 0)
            for (int i = 0; i < n; i++)
                if (pick < 0 || slots[i] < pick) pick = slots[i];
    } else {
        int distinct[64], d = 0;
        for (int i = 0; i < n && d < 64; i++) {
            int seen = 0;
            for (int k = 0; k < d; k++) seen |= distinct[k] == slots[i];
            if (!seen) distinct[d++] = slots[i];
        }
        if (mode == RR_RANDOM_NEW && d > 1) {
            int k = 0;
            for (int i = 0; i < d; i++)
                if (distinct[i] != s->rr_last[group]) distinct[k++] = distinct[i];
            d = k;
        }
        pick = distinct[rnd(s) % (uint32_t)d];
    }
    s->rr_last[group] = pick;
    return pick;
}

int zones_for_note(prismo_sampler *s, int note, float velocity, int trigger, int *which, float *fade, int cap) {
    int n = 0;
    float key = (float)note;
    for (int i = 0; i < s->zone_count && n < cap; i++) {
        const prismo_sampler_zone *z = &s->zones[i].z;
        if (z->trigger != trigger || !routes_play(s, &s->zones[i], note, velocity)) continue;
        if (key < z->key_lo || key > z->key_hi || velocity < z->vel_lo || velocity > z->vel_hi) continue;
        float g = edge_gain(key, z->key_lo, z->key_hi, z->key_fade_lo, z->key_fade_hi) *
                  edge_gain(velocity, z->vel_lo, z->vel_hi, z->vel_fade_lo, z->vel_fade_hi);
        if (g <= 0.f) continue;
        which[n] = i;
        fade[n] = g;
        n++;
    }
    /* each round robin group among them plays one slot: pick every group's slot first, then
     * drop the other slots' zones in one pass */
    int groups[RR_GROUPS], picks[RR_GROUPS], ng = 0;
    for (int i = 0; i < n; i++) {
        int g = s->zones[which[i]].z.rr_group, seen = 0;
        for (int k = 0; k < ng; k++) seen |= groups[k] == g;
        if (!g || seen) continue;
        int slots[256], m = 0;
        for (int k = 0; k < n && m < 256; k++)
            if (s->zones[which[k]].z.rr_group == g) slots[m++] = s->zones[which[k]].z.rr_slot;
        groups[ng] = g;
        picks[ng++] = rr_pick(s, g, slots, m);
    }
    int keep = 0;
    for (int i = 0; i < n; i++) {
        const prismo_sampler_zone *z = &s->zones[which[i]].z;
        int ok = 1;
        for (int k = 0; k < ng; k++)
            if (z->rr_group == groups[k] && z->rr_slot != picks[k]) ok = 0;
        if (!ok) continue;
        which[keep] = which[i];
        fade[keep] = fade[i];
        keep++;
    }
    n = keep;
    return n;
}
