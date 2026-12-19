/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* params.c -- the parameter table and its accessors. */
#include "internal.h"

#include <string.h>

static const char *const quality_names[] = {"Draft", "High"};
static const char *const rr_names[] = {"Cycle", "Random", "Random, never twice"};
static const char *const filter_names[] = {"Off", "Low pass 12", "Low pass 24", "High pass 12", "Band pass", "Notch"};

#define NUM(id, label, unit, lo, hi, def) {id, label, unit, lo, hi, def, 0, NULL}
#define CHOICE(id, label, names, def) \
    {id, label, "", 0, (float)(sizeof(names) / sizeof(names[0]) - 1), def, (int)(sizeof(names) / sizeof(names[0])), names}

static const prismo_sampler_param table[P_COUNT] = {
    [P_VOLUME] = NUM("volume", "Volume", "dB", -60.f, 12.f, 0.f),
    [P_PAN] = NUM("pan", "Pan", "", -1.f, 1.f, 0.f),
    [P_TUNE] = NUM("tune", "Tune", "st", -48.f, 48.f, 0.f),
    [P_FINE] = NUM("fine", "Fine", "ct", -100.f, 100.f, 0.f),
    [P_CUTOFF] = NUM("cutoff", "Cutoff", "Hz", 20.f, 20000.f, 20000.f),
    [P_RESONANCE] = NUM("resonance", "Resonance", "", 0.f, 1.f, 0.f),
    [P_POLYPHONY] = NUM("polyphony", "Voices", "", 1.f, (float)PRISMO_SAMPLER_MAX_VOICES, 32.f),
    [P_QUALITY] = CHOICE("quality", "Quality", quality_names, QUALITY_HIGH),
    [P_GLIDE] = NUM("glide", "Glide", "s", 0.f, 5.f, 0.f),
    [P_RR_MODE] = CHOICE("round_robin", "Round robin", rr_names, RR_CYCLE),
    [P_VEL_AMP] = NUM("vel_amp", "Velocity to level", "", 0.f, 1.f, 0.7f),
    [P_START] = NUM("start", "Start offset", "s", 0.f, 10.f, 0.f),
    [P_VEL_START] = NUM("vel_start", "Velocity to start", "s", 0.f, 1.f, 0.f),
    [P_AMP_A] = NUM("amp_attack", "Attack", "s", 0.f, 20.f, 0.001f),
    [P_AMP_H] = NUM("amp_hold", "Hold", "s", 0.f, 10.f, 0.f),
    [P_AMP_D] = NUM("amp_decay", "Decay", "s", 0.001f, 30.f, 1.f),
    [P_AMP_S] = NUM("amp_sustain", "Sustain", "", 0.f, 1.f, 1.f),
    [P_AMP_R] = NUM("amp_release", "Release", "s", 0.001f, 30.f, 0.25f),
    [P_FILTER] = CHOICE("filter", "Filter", filter_names, FILTER_OFF),
    [P_KEY_TRACK] = NUM("key_track", "Key tracking", "", 0.f, 1.f, 0.f),
    [P_VEL_CUTOFF] = NUM("vel_cutoff", "Velocity to cutoff", "oct", 0.f, 8.f, 0.f),
    [P_FENV_AMOUNT] = NUM("fenv_amount", "Filter envelope", "oct", -8.f, 8.f, 0.f),
    [P_FENV_A] = NUM("fenv_attack", "Filter attack", "s", 0.f, 20.f, 0.001f),
    [P_FENV_D] = NUM("fenv_decay", "Filter decay", "s", 0.001f, 30.f, 0.5f),
    [P_FENV_S] = NUM("fenv_sustain", "Filter sustain", "", 0.f, 1.f, 0.f),
    [P_FENV_R] = NUM("fenv_release", "Filter release", "s", 0.001f, 30.f, 0.25f),
};

int prismo_sampler_param_count(void) { return P_COUNT; }

const prismo_sampler_param *prismo_sampler_param_info(int index) {
    return index >= 0 && index < P_COUNT ? &table[index] : NULL;
}

int prismo_sampler_param_find(const char *id) {
    if (!id) return -1;
    for (int i = 0; i < P_COUNT; i++)
        if (strcmp(table[i].id, id) == 0) return i;
    return -1;
}

void prismo_sampler_set(prismo_sampler *s, int index, float value) {
    if (!s || index < 0 || index >= P_COUNT || value != value) return;
    const prismo_sampler_param *p = &table[index];
    value = clampf(value, p->min, p->max);
    if (p->choices || index == P_POLYPHONY) value = floorf(value + 0.5f);
    s->values[index] = value;
}

int prismo_sampler_set_by_id(prismo_sampler *s, const char *id, float value) {
    int i = prismo_sampler_param_find(id);
    if (i < 0) return -1;
    prismo_sampler_set(s, i, value);
    return 0;
}

float prismo_sampler_get(const prismo_sampler *s, int index) {
    return s && index >= 0 && index < P_COUNT ? s->values[index] : 0.f;
}

void prismo_sampler_defaults(prismo_sampler *s) {
    if (!s) return;
    for (int i = 0; i < P_COUNT; i++) s->values[i] = table[i].def;
    for (int i = 0; i < P_SMOOTHED; i++) s->smooth[i] = s->values[i];
}
