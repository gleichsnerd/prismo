/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* pads.c -- the pads: what each plays (a synthesized drum or its sample layers, through its
 * own Prismo Sampler), hitting them, letting go, and choking. */
#include "internal.h"

#include <stdlib.h>
#include <string.h>

/* the kit a new Prismo Kit starts with */
static const struct {
    const char *name;
    int model;
    float tune, decay, tone, snap, choke, pan;
} starter[PRISMO_KIT_PADS] = {
    {"Kick", PRISMO_KIT_MODEL_KICK, 0, 0.6f, 0.5f, 0.4f, 0, 0},
    {"Rim", PRISMO_KIT_MODEL_RIM, 0, 0.07f, 0.5f, 0.5f, 0, 0.15f},
    {"Snare", PRISMO_KIT_MODEL_SNARE, 0, 0.3f, 0.55f, 0.6f, 0, 0},
    {"Clap", PRISMO_KIT_MODEL_CLAP, 0, 0.35f, 0.4f, 0.4f, 0, -0.05f},
    {"Closed hat", PRISMO_KIT_MODEL_HAT, 0, 0.09f, 0.6f, 0.3f, 1, 0.25f},
    {"Open hat", PRISMO_KIT_MODEL_HAT, 0, 0.7f, 0.6f, 0.3f, 1, 0.25f},
    {"Low tom", PRISMO_KIT_MODEL_TOM, -5, 0.6f, 0.4f, 0.3f, 0, -0.3f},
    {"Mid tom", PRISMO_KIT_MODEL_TOM, 0, 0.5f, 0.4f, 0.3f, 0, 0},
    {"High tom", PRISMO_KIT_MODEL_TOM, 5, 0.45f, 0.4f, 0.3f, 0, 0.3f},
    {"Crash", PRISMO_KIT_MODEL_CYMBAL, 0, 2.5f, 0.5f, 0.4f, 0, -0.35f},
    {"Ride", PRISMO_KIT_MODEL_CYMBAL, 5, 1.4f, 0.85f, 0.7f, 0, 0.35f},
    {"Cowbell", PRISMO_KIT_MODEL_COWBELL, 0, 0.35f, 0.5f, 0.5f, 0, 0.2f},
    {"Shaker", PRISMO_KIT_MODEL_SHAKER, 0, 0.12f, 0.6f, 0.4f, 0, -0.2f},
    {"Boom", PRISMO_KIT_MODEL_KICK, -5, 1.8f, 0.3f, 0.1f, 0, 0},
    {"Snare 2", PRISMO_KIT_MODEL_SNARE, 3, 0.18f, 0.7f, 0.8f, 0, 0},
    {"Pedal hat", PRISMO_KIT_MODEL_HAT, -2, 0.05f, 0.4f, 0.2f, 1, 0.25f},
};

void pad_init(prismo_kit *k, int i) {
    pad *p = &k->pads[i];
    memset(p, 0, sizeof *p);
    params_pad_defaults(p->p);
    p->model = starter[i].model;
    p->note = 36 + i;
    strncpy(p->name, starter[i].name, sizeof p->name - 1);
    p->p[PP_TUNE] = starter[i].tune;
    p->p[PP_DECAY] = starter[i].decay;
    p->p[PP_TONE] = starter[i].tone;
    p->p[PP_SNAP] = starter[i].snap;
    p->p[PP_CHOKE] = starter[i].choke;
    p->p[PP_PAN] = starter[i].pan;
    p->cut_s = p->p[PP_CUTOFF];
    p->sampler_mode = -1;
}

void pad_free(pad *p) {
    prismo_sampler_free(p->smp);
    p->smp = NULL;
}

static int valid(const prismo_kit *k, int i) { return k && i >= 0 && i < PRISMO_KIT_PADS; }

void pad_sync_sampler(prismo_kit *k, int i) {
    pad *p = &k->pads[i];
    prismo_sampler *s = p->smp;
    if (!s) return;
    prismo_sampler_set_by_id(s, "tune", p->p[PP_TUNE]);
    prismo_sampler_set_by_id(s, "vel_amp", p->p[PP_VEL_AMP]);
    prismo_sampler_set_by_id(s, "polyphony", p->p[PP_VOICES]);
    prismo_sampler_set_by_id(s, "round_robin", p->p[PP_ROUND_ROBIN]);
    prismo_sampler_set_by_id(s, "amp_attack", 0.f);
    prismo_sampler_set_by_id(s, "amp_release", 0.03f);
    if (p->p[PP_DECAY] >= 9.99f) { /* the longest decay: the sample plays out */
        prismo_sampler_set_by_id(s, "amp_sustain", 1.f);
    } else {
        prismo_sampler_set_by_id(s, "amp_sustain", 0.f);
        prismo_sampler_set_by_id(s, "amp_decay", p->p[PP_DECAY]);
    }
    int mode = (int)p->p[PP_MODE];
    if (mode != p->sampler_mode) {
        for (int z = 0; z < prismo_sampler_zone_count(s); z++) {
            prismo_sampler_zone zone;
            prismo_sampler_get_zone(s, z, &zone);
            zone.one_shot = mode == MODE_ONE_SHOT;
            prismo_sampler_set_zone(s, z, &zone);
        }
        p->sampler_mode = mode;
    }
}

static void synth_kill(prismo_kit *k, synth_voice *v) {
    if (v->active && v->kill_step == 0.f) v->kill_step = 1.f / (KILL_SECONDS * k->rate);
}

void pad_cut(prismo_kit *k, int i) {
    pad *p = &k->pads[i];
    for (int v = 0; v < SYNTH_VOICES; v++) synth_kill(k, &p->v[v]);
    if (p->smp) prismo_sampler_cut(p->smp);
}

void pad_hit(prismo_kit *k, int i, float vel) {
    pad *p = &k->pads[i];
    if (!(vel > 0.f)) return;
    vel = clampf(vel, 0.f, 1.f);
    int choke = (int)p->p[PP_CHOKE];
    if (choke)
        for (int j = 0; j < PRISMO_KIT_PADS; j++)
            if (j != i && (int)k->pads[j].p[PP_CHOKE] == choke) pad_cut(k, j);
    p->hit_vel = vel;
    p->hit_time = k->clock;
    if (p->model == PRISMO_KIT_MODEL_SAMPLE) {
        if (p->smp) prismo_sampler_note_on(p->smp, 60, vel);
        return;
    }
    /* make room: past the pad's voice count, the oldest fades out */
    int limit = (int)p->p[PP_VOICES], alive = 0;
    synth_voice *oldest = NULL, *slot = NULL;
    for (int v = 0; v < SYNTH_VOICES; v++) {
        synth_voice *s = &p->v[v];
        if (!s->active) {
            if (!slot) slot = s;
            continue;
        }
        if (s->kill_step > 0.f) continue;
        alive++;
        if (!oldest || s->born < oldest->born) oldest = s;
    }
    if (alive >= limit && oldest) synth_kill(k, oldest);
    if (!slot) { /* every slot busy fading: take the quietest */
        slot = &p->v[0];
        for (int v = 1; v < SYNTH_VOICES; v++)
            if (p->v[v].kill < slot->kill) slot = &p->v[v];
    }
    k->seed = k->seed * 1664525u + 1013904223u;
    synth_start(slot, p->model, p->p, vel, k->rate, k->seed);
    slot->born = k->births++;
}

void pad_release(prismo_kit *k, int i) {
    pad *p = &k->pads[i];
    if ((int)p->p[PP_MODE] != MODE_GATE) return;
    if (p->smp) prismo_sampler_note_off(p->smp, 60);
    float gk = expf(-1.f / (0.03f * k->rate));
    for (int v = 0; v < SYNTH_VOICES; v++)
        if (p->v[v].active && p->v[v].gate_k == 0.f) p->v[v].gate_k = gk;
}

int pad_voices(const prismo_kit *k, int i) {
    const pad *p = &k->pads[i];
    int n = 0;
    for (int v = 0; v < SYNTH_VOICES; v++) n += p->v[v].active;
    if (p->smp) n += (int)prismo_sampler_readout(p->smp, PRISMO_SAMPLER_READ_VOICES);
    return n;
}

/* ---- the public pad calls ---- */

int prismo_kit_pad_set_model(prismo_kit *k, int i, int model) {
    if (!valid(k, i) || model < 0 || model >= PRISMO_KIT_MODELS) return -1;
    pad *p = &k->pads[i];
    for (int v = 0; v < SYNTH_VOICES; v++) p->v[v].active = 0;
    if (p->smp) prismo_sampler_all_sound_off(p->smp);
    p->model = model;
    model_defaults(model, p->p);
    pad_sync_sampler(k, i);
    return 0;
}

int prismo_kit_pad_model(const prismo_kit *k, int i) { return valid(k, i) ? k->pads[i].model : -1; }

int prismo_kit_pad_set_name(prismo_kit *k, int i, const char *name) {
    if (!valid(k, i) || !name) return -1;
    memset(k->pads[i].name, 0, sizeof k->pads[i].name);
    strncpy(k->pads[i].name, name, sizeof k->pads[i].name - 1);
    return 0;
}

const char *prismo_kit_pad_name(const prismo_kit *k, int i) { return valid(k, i) ? k->pads[i].name : NULL; }

static prismo_sampler *pad_sampler(prismo_kit *k, int i) {
    pad *p = &k->pads[i];
    if (!p->smp) {
        p->smp = prismo_sampler_new(k->rate, k->max_block);
        if (!p->smp) return NULL;
        if (k->have_streams) prismo_sampler_set_streams(p->smp, &k->streams);
        p->sampler_mode = -1;
    }
    return p->smp;
}

static int add_zone(prismo_kit *k, int i, int sample, float vel_lo, float vel_hi, int take) {
    pad *p = &k->pads[i];
    if (sample < 0) return -1;
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, sample);
    z.root = 60.f;
    z.vel_lo = clampf(fminf(vel_lo, vel_hi), 0.f, 1.f);
    z.vel_hi = clampf(fmaxf(vel_lo, vel_hi), 0.f, 1.f);
    z.rr_group = take > 0 ? 1 : 0;
    z.rr_slot = take > 0 ? take : 0;
    z.one_shot = (int)p->p[PP_MODE] == MODE_ONE_SHOT;
    int zi = prismo_sampler_add_zone(p->smp, &z);
    if (zi < 0) return -1;
    if (p->model != PRISMO_KIT_MODEL_SAMPLE) prismo_kit_pad_set_model(k, i, PRISMO_KIT_MODEL_SAMPLE);
    p->layers++;
    p->sampler_mode = (int)p->p[PP_MODE];
    pad_sync_sampler(k, i);
    return zi;
}

int prismo_kit_pad_add_layer(prismo_kit *k, int i, const float *audio, int frames, int channels, float rate,
                             float vel_lo, float vel_hi, int take) {
    if (!valid(k, i) || k->pads[i].layers >= LAYERS_MAX || !pad_sampler(k, i)) return -1;
    return add_zone(k, i, prismo_sampler_add_sample(k->pads[i].smp, audio, frames, channels, rate), vel_lo, vel_hi, take);
}

int prismo_kit_pad_add_layer_stream(prismo_kit *k, int i, int left, int right, float rate, float vel_lo, float vel_hi,
                                    int take) {
    if (!valid(k, i) || !k->have_streams || k->pads[i].layers >= LAYERS_MAX || !pad_sampler(k, i)) return -1;
    return add_zone(k, i, prismo_sampler_add_sample_stream(k->pads[i].smp, left, right, rate), vel_lo, vel_hi, take);
}

int prismo_kit_pad_layer_count(const prismo_kit *k, int i) { return valid(k, i) ? k->pads[i].layers : 0; }

void prismo_kit_pad_clear_layers(prismo_kit *k, int i) {
    if (!valid(k, i) || !k->pads[i].smp) return;
    prismo_sampler_clear(k->pads[i].smp);
    k->pads[i].layers = 0;
}

int prismo_kit_set_streams(prismo_kit *k, const prismo_sampler_streams *st) {
    if (!k) return -1;
    if (st && (st->block_frames <= 0 || !st->block || !st->frames)) return -1;
    k->have_streams = st != NULL;
    if (st) k->streams = *st;
    for (int i = 0; i < PRISMO_KIT_PADS; i++)
        if (k->pads[i].smp) prismo_sampler_set_streams(k->pads[i].smp, st);
    return 0;
}

int prismo_kit_pad_set_note(prismo_kit *k, int i, int note) {
    if (!valid(k, i) || note < 0 || note > 127) return -1;
    k->pads[i].note = note;
    return 0;
}

int prismo_kit_pad_note(const prismo_kit *k, int i) { return valid(k, i) ? k->pads[i].note : -1; }

void prismo_kit_trigger(prismo_kit *k, int i, float velocity) {
    if (valid(k, i) && velocity == velocity) pad_hit(k, i, velocity);
}

void prismo_kit_note_on(prismo_kit *k, int note, float velocity) {
    if (!k || velocity != velocity) return;
    if (velocity <= 0.f) {
        prismo_kit_note_off(k, note);
        return;
    }
    for (int i = 0; i < PRISMO_KIT_PADS; i++)
        if (k->pads[i].note == note) pad_hit(k, i, velocity);
}

void prismo_kit_note_off(prismo_kit *k, int note) {
    if (!k) return;
    for (int i = 0; i < PRISMO_KIT_PADS; i++)
        if (k->pads[i].note == note) pad_release(k, i);
}

void prismo_kit_cut(prismo_kit *k) {
    if (!k) return;
    for (int i = 0; i < PRISMO_KIT_PADS; i++) pad_cut(k, i);
}

float prismo_kit_pad_activity(const prismo_kit *k, int i) {
    if (!valid(k, i)) return 0.f;
    const pad *p = &k->pads[i];
    float age = (float)(k->clock - p->hit_time) / k->rate;
    return p->hit_vel * expf(-age / 0.25f);
}
