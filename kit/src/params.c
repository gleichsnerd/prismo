/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* params.c -- the pad and kit parameter tables and their accessors. */
#include "internal.h"

#include <string.h>

static const char *const filter_names[] = {"Off", "Low pass", "High pass", "Band pass"};
static const char *const mode_names[] = {"One shot", "Gate"};
static const char *const rr_names[] = {"Cycle", "Random", "Random, never twice"};
static const char *const off_on[] = {"Off", "On"};
static const char *const spb_names[] = {"2 (eighths)", "3 (triplet eighths)", "4 (sixteenths)", "6 (triplet sixteenths)", "8 (thirty-seconds)"};

#define NUM(id, label, unit, lo, hi, def) {id, label, unit, lo, hi, def, 0, NULL}
#define N_OF(a) (int)(sizeof(a) / sizeof(a[0]))
#define CHOICE(id, label, names, def) {id, label, "", 0, (float)(N_OF(names) - 1), def, N_OF(names), names}

static const prismo_kit_param pad_table[PP_COUNT] = {
    [PP_LEVEL] = NUM("level", "Level", "dB", -60.f, 12.f, 0.f),
    [PP_PAN] = NUM("pan", "Pan", "", -1.f, 1.f, 0.f),
    [PP_TUNE] = NUM("tune", "Tune", "st", -24.f, 24.f, 0.f),
    [PP_DECAY] = NUM("decay", "Decay", "s", 0.01f, 10.f, 10.f),
    [PP_TONE] = NUM("tone", "Tone", "", 0.f, 1.f, 0.5f),
    [PP_SNAP] = NUM("snap", "Snap", "", 0.f, 1.f, 0.5f),
    [PP_FILTER] = CHOICE("filter", "Filter", filter_names, PF_OFF),
    [PP_CUTOFF] = NUM("cutoff", "Cutoff", "Hz", 20.f, 20000.f, 20000.f),
    [PP_RESONANCE] = NUM("resonance", "Resonance", "", 0.f, 1.f, 0.f),
    [PP_DRIVE] = NUM("drive", "Drive", "dB", 0.f, 24.f, 0.f),
    [PP_SEND_A] = NUM("send_a", "Send A", "", 0.f, 1.f, 0.f),
    [PP_SEND_B] = NUM("send_b", "Send B", "", 0.f, 1.f, 0.f),
    [PP_VEL_AMP] = NUM("vel_amp", "Velocity to level", "", 0.f, 1.f, 0.7f),
    [PP_CHOKE] = NUM("choke", "Choke group", "", 0.f, 8.f, 0.f),
    [PP_MODE] = CHOICE("mode", "Mode", mode_names, MODE_ONE_SHOT),
    [PP_VOICES] = NUM("voices", "Voices", "", 1.f, (float)SYNTH_VOICES, 4.f),
    [PP_ROUND_ROBIN] = CHOICE("round_robin", "Round robin", rr_names, 0),
    [PP_MUTE] = CHOICE("mute", "Mute", off_on, 0),
    [PP_SOLO] = CHOICE("solo", "Solo", off_on, 0),
};

static const prismo_kit_param kit_table[KP_COUNT] = {
    [KP_VOLUME] = NUM("volume", "Volume", "dB", -60.f, 12.f, 0.f),
    [KP_TEMPO] = NUM("tempo", "Tempo", "BPM", 20.f, 300.f, 120.f),
    [KP_SWING] = NUM("swing", "Swing", "", 0.5f, 0.75f, 0.5f),
    [KP_STEPS_PER_BEAT] = CHOICE("steps_per_beat", "Steps per beat", spb_names, 2),
};

static int is_whole(int i) { return i == PP_CHOKE || i == PP_VOICES; }

float param_clamp(const prismo_kit_param *p, float v) {
    v = clampf(v, p->min, p->max);
    return p->choices ? floorf(v + 0.5f) : v;
}

void params_pad_defaults(float *p) {
    for (int i = 0; i < PP_COUNT; i++) p[i] = pad_table[i].def;
}
void params_kit_defaults(float *kp) {
    for (int i = 0; i < KP_COUNT; i++) kp[i] = kit_table[i].def;
}

int prismo_kit_pad_param_count(void) { return PP_COUNT; }
const prismo_kit_param *prismo_kit_pad_param_info(int i) { return i >= 0 && i < PP_COUNT ? &pad_table[i] : NULL; }
int prismo_kit_pad_param_find(const char *id) {
    if (!id) return -1;
    for (int i = 0; i < PP_COUNT; i++)
        if (!strcmp(pad_table[i].id, id)) return i;
    return -1;
}

void prismo_kit_pad_set(prismo_kit *k, int pad, int i, float v) {
    if (!k || pad < 0 || pad >= PRISMO_KIT_PADS || i < 0 || i >= PP_COUNT || v != v) return;
    v = param_clamp(&pad_table[i], v);
    if (is_whole(i)) v = floorf(v + 0.5f);
    float was = k->pads[pad].p[i];
    k->pads[pad].p[i] = v;
    if (was != v) pad_sync_sampler(k, pad);
}

int prismo_kit_pad_set_by_id(prismo_kit *k, int pad, const char *id, float v) {
    int i = prismo_kit_pad_param_find(id);
    if (i < 0) return -1;
    prismo_kit_pad_set(k, pad, i, v);
    return 0;
}

float prismo_kit_pad_get(const prismo_kit *k, int pad, int i) {
    if (!k || pad < 0 || pad >= PRISMO_KIT_PADS || i < 0 || i >= PP_COUNT) return 0.f;
    return k->pads[pad].p[i];
}

int prismo_kit_param_count(void) { return KP_COUNT; }
const prismo_kit_param *prismo_kit_param_info(int i) { return i >= 0 && i < KP_COUNT ? &kit_table[i] : NULL; }
int prismo_kit_param_find(const char *id) {
    if (!id) return -1;
    for (int i = 0; i < KP_COUNT; i++)
        if (!strcmp(kit_table[i].id, id)) return i;
    return -1;
}
void prismo_kit_set(prismo_kit *k, int i, float v) {
    if (!k || i < 0 || i >= KP_COUNT || v != v) return;
    k->kp[i] = param_clamp(&kit_table[i], v);
}
int prismo_kit_set_by_id(prismo_kit *k, const char *id, float v) {
    int i = prismo_kit_param_find(id);
    if (i < 0) return -1;
    prismo_kit_set(k, i, v);
    return 0;
}
float prismo_kit_get(const prismo_kit *k, int i) { return k && i >= 0 && i < KP_COUNT ? k->kp[i] : 0.f; }
