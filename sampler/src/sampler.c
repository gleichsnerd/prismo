/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* sampler.c -- the public API: lifetime, samples and zones, notes, and the render loop. */
#include "internal.h"

#include <stdlib.h>
#include <string.h>

#define STR2(x) #x
#define STR(x) STR2(x)

const char *prismo_sampler_version(void) {
    return STR(PRISMO_SAMPLER_VERSION_MAJOR) "." STR(PRISMO_SAMPLER_VERSION_MINOR) "." STR(PRISMO_SAMPLER_VERSION_PATCH);
}

/* ---- lifetime ------------------------------------------------------------------------------ */

prismo_sampler *prismo_sampler_new(float sample_rate, int max_block) {
    if (!(sample_rate > 0.f) || sample_rate > 4e6f || max_block <= 0) return NULL;
    prismo_sampler *s = (prismo_sampler *)calloc(1, sizeof *s);
    if (!s) return NULL;
    s->rate = sample_rate;
    s->max_block = max_block;
    int subs = max_block / SUB + 2;
    s->bus_l = (float *)calloc((size_t)max_block, sizeof(float));
    s->bus_r = (float *)calloc((size_t)max_block, sizeof(float));
    s->sub_tune = (float *)calloc((size_t)subs, sizeof(float));
    s->sub_cut = (float *)calloc((size_t)subs, sizeof(float));
    if (!s->bus_l || !s->bus_r || !s->sub_tune || !s->sub_cut) {
        prismo_sampler_free(s);
        return NULL;
    }
    s->controls[7] = s->controls[11] = 1.f;
    s->controls[8] = s->controls[10] = 0.5f;
    prismo_sampler_defaults(s);
    prismo_sampler_reset(s);
    return s;
}

void prismo_sampler_free(prismo_sampler *s) {
    if (!s) return;
    sample_free_all(s);
    zones_free(s);
    free(s->bus_l);
    free(s->bus_r);
    free(s->sub_tune);
    free(s->sub_cut);
    free(s);
}

static void master_targets(const float *sm, float *g, float *l, float *r) {
    *g = db_to_gain(sm[P_VOLUME] <= -59.9f ? -200.f : sm[P_VOLUME]);
    float pan = sm[P_PAN];
    *l = pan > 0.f ? 1.f - pan : 1.f;
    *r = pan < 0.f ? 1.f + pan : 1.f;
}

void prismo_sampler_reset(prismo_sampler *s) {
    if (!s) return;
    for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++) s->voices[i].active = 0;
    s->last_zone = -1;
    s->last_key = -1.f;
    s->bend = 0.f;
    s->pedal = 0;
    s->rng = 0x9E3779B9u;
    memset(s->rr_count, 0, sizeof s->rr_count);
    memset(s->rr_last, 0, sizeof s->rr_last);
    memset(s->key_velocity, 0, sizeof s->key_velocity);
    s->starved = 0;
    s->peak = 0.f;
    for (int i = 0; i < P_SMOOTHED; i++) s->smooth[i] = s->values[i];
    master_targets(s->smooth, &s->master_gain, &s->master_l, &s->master_r);
}

/* ---- samples and zones ------------------------------------------------------------------------ */

int prismo_sampler_add_sample(prismo_sampler *s, const float *audio, int frames, int channels, float sample_rate) {
    return s ? sample_add_memory(s, audio, frames, channels, sample_rate) : -1;
}

int prismo_sampler_share_samples(prismo_sampler *s, const prismo_sampler *from) {
    return s && from ? sample_share(s, from) : -1;
}

int prismo_sampler_set_streams(prismo_sampler *s, const prismo_sampler_streams *st) {
    if (!s) return -1;
    if (!st) {
        s->have_streams = 0;
        return 0;
    }
    if (st->block_frames <= 0 || !st->block || !st->frames) return -1;
    s->streams = *st;
    s->have_streams = 1;
    return 0;
}

int prismo_sampler_add_sample_stream(prismo_sampler *s, int left, int right, float sample_rate) {
    return s ? sample_add_stream(s, left, right, sample_rate) : -1;
}

int prismo_sampler_sample_count(const prismo_sampler *s) { return s ? s->sample_count : 0; }

int prismo_sampler_sample_frames(const prismo_sampler *s, int i) {
    return s && i >= 0 && i < s->sample_count ? s->samples[i].frames : 0;
}

void prismo_sampler_zone_init(prismo_sampler_zone *z, int smp) {
    if (!z) return;
    memset(z, 0, sizeof *z);
    z->sample = smp;
    z->root = 60.f;
    z->key_track = 1.f;
    z->key_lo = 0.f;
    z->key_hi = 127.f;
    z->vel_lo = 0.f;
    z->vel_hi = 1.f;
}

int prismo_sampler_add_zone(prismo_sampler *s, const prismo_sampler_zone *z) {
    if (!s || s->zone_count >= PRISMO_SAMPLER_MAX_ZONES) return -1;
    zone resolved;
    if (zone_resolve(s, z, &resolved)) return -1;
    zone *grown = (zone *)realloc(s->zones, sizeof(zone) * (size_t)(s->zone_count + 1));
    if (!grown) return -1;
    s->zones = grown;
    s->zones[s->zone_count] = resolved;
    return s->zone_count++;
}

int prismo_sampler_set_zone(prismo_sampler *s, int index, const prismo_sampler_zone *z) {
    if (!s || index < 0 || index >= s->zone_count) return -1;
    zone resolved;
    if (zone_resolve(s, z, &resolved)) return -1;
    for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++) {
        voice *v = &s->voices[i];
        if (!v->active || v->zone != index) continue;
        if (resolved.z.sample != s->zones[index].z.sample)
            v->active = 0; /* its audio is gone from under it */
        else
            voice_rezone(v, &resolved);
    }
    const zone *was = &s->zones[index];
    resolved.shape = was->shape;
    resolved.motion = was->motion, resolved.moves = was->moves;
    resolved.routes = was->routes, resolved.route_count = was->route_count;
    s->zones[index] = resolved;
    return 0;
}

void prismo_sampler_shape_init(prismo_sampler_shape *p) {
    if (!p) return;
    memset(p, 0, sizeof *p);
    p->amp_decay = p->amp_release = p->fenv_decay = p->fenv_release = 1.f;
}

int prismo_sampler_shape_zone(prismo_sampler *s, int index, const prismo_sampler_shape *p) {
    if (!s || !p || index < 0 || index >= s->zone_count) return -1;
    const float all[] = {p->delay,       p->amp_attack,  p->amp_hold,   p->amp_decay,    p->amp_release,
                         p->amp_sustain, p->vel_amp,     p->cutoff,     p->resonance,    p->fenv_amount,
                         p->fenv_attack, p->fenv_decay,  p->fenv_release, p->fenv_sustain};
    for (size_t i = 0; i < sizeof all / sizeof *all; i++)
        if (!isfinite(all[i])) return -1;
    s->zones[index].shape = *p;
    return 0;
}

int prismo_sampler_get_zone(const prismo_sampler *s, int index, prismo_sampler_zone *z) {
    if (!s || !z || index < 0 || index >= s->zone_count) return -1;
    *z = s->zones[index].z;
    return 0;
}

int prismo_sampler_zone_count(const prismo_sampler *s) { return s ? s->zone_count : 0; }

void prismo_sampler_clear(prismo_sampler *s) {
    if (!s) return;
    prismo_sampler_all_sound_off(s);
    sample_free_all(s);
    zones_free(s);
    s->last_zone = -1;
    memset(s->rr_count, 0, sizeof s->rr_count);
}

/* ---- notes ------------------------------------------------------------------------------------- */

static voice *voice_alloc(prismo_sampler *s) {
    int limit = (int)s->values[P_POLYPHONY];
    int alive = 0;
    voice *oldest = NULL, *oldest_released = NULL;
    for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++) {
        voice *v = &s->voices[i];
        if (!v->active || v->kill_step > 0.f) continue;
        alive++;
        if (!oldest || v->born < oldest->born) oldest = v;
        if (v->released && (!oldest_released || v->born < oldest_released->born)) oldest_released = v;
    }
    /* over the limit: the oldest released voice fades out, else the oldest of all */
    if (alive >= limit) voice_kill(s, oldest_released ? oldest_released : oldest);
    voice *pick = NULL;
    for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++) {
        voice *v = &s->voices[i];
        if (!v->active) return v;
        /* every slot busy (voices still fading out): reuse the quietest fading one, or the oldest */
        if (!pick || (v->kill_step > 0.f && (pick->kill_step == 0.f || v->kill < pick->kill)) ||
            (pick->kill_step == 0.f && v->kill_step == 0.f && v->born < pick->born))
            pick = v;
    }
    return pick;
}

/* start the zones a note picked: first cut whatever their choke groups hold */
static void play_zones(prismo_sampler *s, int note, float velocity, const int *which, const float *gain, int n) {
    for (int k = 0; k < n; k++) {
        int c = s->zones[which[k]].z.choke_group;
        if (!c) continue;
        for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++)
            if (s->voices[i].active && s->voices[i].choke_group == c) voice_kill(s, &s->voices[i]);
    }
    for (int k = 0; k < n; k++) {
        voice *v = voice_alloc(s);
        voice_start(s, v, which[k], note, velocity, gain[k]);
        s->last_zone = which[k];
    }
}

#define MAX_LAYERS 128

void prismo_sampler_note_on(prismo_sampler *s, int note, float velocity) {
    if (!s || note < 0 || note > 127 || velocity != velocity) return;
    if (velocity <= 0.f) {
        prismo_sampler_note_off(s, note);
        return;
    }
    velocity = clampf(velocity, 0.f, 1.f);
    s->key_velocity[note] = velocity;
    s->key_time[note] = s->clock;
    int which[MAX_LAYERS];
    float gain[MAX_LAYERS];
    int n = zones_for_note(s, note, velocity, PRISMO_SAMPLER_TRIGGER_ATTACK, which, gain, MAX_LAYERS);
    play_zones(s, note, velocity, which, gain, n);
    s->last_key = (float)note;
}

void prismo_sampler_note_off(prismo_sampler *s, int note) {
    if (!s || note < 0 || note > 127) return;
    for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++) {
        voice *v = &s->voices[i];
        if (!v->active || v->note != note || v->released || s->zones[v->zone].z.one_shot) continue;
        if (s->zones[v->zone].z.trigger == PRISMO_SAMPLER_TRIGGER_RELEASE) continue;
        if (s->pedal)
            v->sustained = 1;
        else
            voice_release(s, v);
    }
    float velocity = s->key_velocity[note];
    if (velocity <= 0.f) return; /* the key wasn't down */
    s->key_velocity[note] = 0.f;
    int which[MAX_LAYERS];
    float gain[MAX_LAYERS];
    int n = zones_for_note(s, note, velocity, PRISMO_SAMPLER_TRIGGER_RELEASE, which, gain, MAX_LAYERS);
    float held = (float)(s->clock - s->key_time[note]) / s->rate;
    for (int k = 0; k < n; k++) gain[k] *= db_to_gain(-s->zones[which[k]].z.release_decay_db * held);
    play_zones(s, note, velocity, which, gain, n);
}

void prismo_sampler_control(prismo_sampler *s, int from, float value) {
    if (!s || from < 0 || from > PRISMO_SAMPLER_FROM_PRESSURE || value != value) return;
    value = clampf(value, 0.f, 1.f);
    float was = s->controls[from];
    if (was == value) return;
    s->controls[from] = value;
    s->turns++;
    /* what plays as it gets there, if it wasn't there already */
    int which[MAX_LAYERS], n = 0;
    float gain[MAX_LAYERS];
    for (int i = 0; i < s->zone_count && n < MAX_LAYERS; i++) {
        const zone *z = &s->zones[i];
        if (z->z.trigger != PRISMO_SAMPLER_TRIGGER_CONTROL) continue;
        int note = clampi((int)z->z.root, 0, 127), comes = 0;
        for (int k = 0; k < z->route_count; k++) {
            const prismo_sampler_route *r = &z->routes[k];
            if (r->to == PRISMO_SAMPLER_TO_PLAYS && r->from == from && (was < r->lo || was > r->hi)) comes = 1;
        }
        if (comes && routes_play(s, z, note, 1.f)) which[n] = i, gain[n++] = 1.f;
    }
    for (int k = 0; k < n; k++) play_zones(s, clampi((int)s->zones[which[k]].z.root, 0, 127), 1.f, &which[k], &gain[k], 1);
}

void prismo_sampler_all_notes_off(prismo_sampler *s) {
    if (!s) return;
    s->pedal = 0;
    for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++) voice_release(s, &s->voices[i]);
    memset(s->key_velocity, 0, sizeof s->key_velocity);
}

void prismo_sampler_all_sound_off(prismo_sampler *s) {
    if (!s) return;
    for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++) s->voices[i].active = 0;
    s->pedal = 0;
    memset(s->key_velocity, 0, sizeof s->key_velocity);
}

void prismo_sampler_cut(prismo_sampler *s) {
    if (!s) return;
    for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++) voice_kill(s, &s->voices[i]);
    s->pedal = 0;
}

void prismo_sampler_sustain(prismo_sampler *s, int down) {
    if (!s) return;
    s->pedal = down != 0;
    if (s->pedal) return;
    for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++) {
        voice *v = &s->voices[i];
        if (v->active && v->sustained) v->sustained = 0, voice_release(s, v);
    }
}

void prismo_sampler_pitch_bend(prismo_sampler *s, float semitones) {
    if (s && semitones == semitones) s->bend = clampf(semitones, -96.f, 96.f);
}

void prismo_sampler_tune(prismo_sampler *s, int note, float semitones) {
    if (!s || semitones != semitones || note > 127) return;
    semitones = clampf(semitones, -96.f, 96.f);
    if (note >= 0) {
        s->key_tune[note] = semitones;
        return;
    }
    memset(s->key_tune, 0, sizeof s->key_tune);
}

/* ---- rendering ------------------------------------------------------------------------------- */

#define MAX_SUBS 64

static void render_chunk(prismo_sampler *s, float *out, int frames, int add) {
    float *L = s->bus_l, *R = s->bus_r;
    memset(L, 0, sizeof(float) * (size_t)frames);
    memset(R, 0, sizeof(float) * (size_t)frames);

    /* the smoothed controls, one step every SUB frames: about 10 ms to settle */
    const float k = 1.f - expf(-(float)SUB / (0.01f * s->rate));
    int subs = (frames + SUB - 1) / SUB;
    float g0 = s->master_gain, l0 = s->master_l, r0 = s->master_r;
    float gains[3][MAX_SUBS]; /* chunks are at most MAX_SUBS steps long */
    for (int j = 0; j < subs; j++) {
        for (int i = 0; i < P_SMOOTHED; i++) {
            float d = s->values[i] - s->smooth[i];
            s->smooth[i] = fabsf(d) < 1e-6f ? s->values[i] : s->smooth[i] + d * k;
        }
        s->sub_tune[j] = s->smooth[P_TUNE] + s->smooth[P_FINE] * 0.01f + s->bend;
        s->sub_cut[j] = s->smooth[P_CUTOFF];
        master_targets(s->smooth, &gains[0][j], &gains[1][j], &gains[2][j]);
    }

    for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++) {
        voice *v = &s->voices[i];
        if (v->active) voice_render(s, v, L, R, frames);
    }

    /* the master level and pan, ramped across each step */
    float peak = 0.f;
    for (int j = 0, at = 0; j < subs; j++) {
        float g1 = gains[0][j], l1 = gains[1][j], r1 = gains[2][j];
        int n = frames - at < SUB ? frames - at : SUB;
        for (int i = 0; i < n; i++, at++) {
            float t = (float)(i + 1) / (float)n;
            float g = g0 + (g1 - g0) * t;
            float yl = L[at] * g * (l0 + (l1 - l0) * t);
            float yr = R[at] * g * (r0 + (r1 - r0) * t);
            if (add) {
                out[2 * at] += yl;
                out[2 * at + 1] += yr;
            } else {
                out[2 * at] = yl;
                out[2 * at + 1] = yr;
            }
            float m = fabsf(yl) > fabsf(yr) ? fabsf(yl) : fabsf(yr);
            peak = m > peak ? m : peak;
        }
        g0 = g1, l0 = l1, r0 = r1;
    }
    s->master_gain = g0, s->master_l = l0, s->master_r = r0;
    if (peak > s->peak) s->peak = peak;
    s->clock += (uint64_t)frames;
}

static void render(prismo_sampler *s, float *out, int frames, int add) {
    if (!s || !out || frames <= 0) return;
    /* blocks the streams handed over last time may be gone: ask again */
    for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++) reader_drop(&s->voices[i].rd);
    s->peak = 0.f;
    int chunk = s->max_block < MAX_SUBS * SUB ? s->max_block : MAX_SUBS * SUB;
    for (int at = 0; at < frames; at += chunk) {
        int n = frames - at < chunk ? frames - at : chunk;
        render_chunk(s, out + 2 * (size_t)at, n, add);
    }
}

void prismo_sampler_render(prismo_sampler *s, float *out, int frames) { render(s, out, frames, 0); }
void prismo_sampler_render_add(prismo_sampler *s, float *out, int frames) { render(s, out, frames, 1); }

float prismo_sampler_readout(const prismo_sampler *s, int what) {
    if (!s) return 0.f;
    switch (what) {
    case PRISMO_SAMPLER_READ_VOICES: {
        int n = 0;
        for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES; i++) n += s->voices[i].active;
        return (float)n;
    }
    case PRISMO_SAMPLER_READ_LAST_ZONE: return (float)s->last_zone;
    case PRISMO_SAMPLER_READ_PEAK: return s->peak;
    case PRISMO_SAMPLER_READ_STARVED: return (float)s->starved;
    default: return 0.f;
    }
}

int prismo_sampler_voice_zones(const prismo_sampler *s, int *zones, int cap) {
    if (!s || !zones) return 0;
    int n = 0;
    for (int i = 0; i < PRISMO_SAMPLER_MAX_VOICES && n < cap; i++)
        if (s->voices[i].active && s->voices[i].kill_step == 0.f) zones[n++] = s->voices[i].zone;
    return n;
}
