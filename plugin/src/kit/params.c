/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* params.c -- Prismo Kit's parameters: the kit's own (volume, swing, steps per beat), the
 * sequencer's mode and pattern, then sixteen pads of a model and the pad parameters each.
 * Ids are hashes of names such as "p3_decay", so automation never moves. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "internal.h"

uint32_t sy_hash_id(const char *id); /* the synth's: one hash for both */

static const char *const seq_names[] = {"OFF", "FOLLOW HOST", "FREE RUN"};

/* the kit parameters shown: every one but tempo */
static int kit_params(int *map) {
    int n = 0;
    for (int i = 0; i < prismo_kit_param_count(); i++)
        if (strcmp(prismo_kit_param_info(i)->id, "tempo")) {
            if (map) map[n] = i;
            n++;
        }
    return n;
}

static int kit_shown(void) { return kit_params(NULL); }
static int per_pad(void) { return 1 + prismo_kit_pad_param_count(); }
int kt_seq_index(void) { return kit_shown(); }
int kt_pattern_index(void) { return kit_shown() + 1; }
int kt_pad_base(int pad) { return kit_shown() + 2 + pad * per_pad(); }
int kt_param_count(void) { return kt_pad_base(PRISMO_KIT_PADS); }

static bool pad_stepped(const prismo_kit_param *p) {
    return p->choices > 0 || !strcmp(p->id, "choke") || !strcmp(p->id, "voices");
}

bool kt_param_describe(int i, char *id, size_t ids, char *label, size_t ls, float *min, float *max, bool *stepped) {
    int map[16];
    int ks = kit_params(map);
    if (i < 0 || i >= kt_param_count()) return false;
    if (i < ks) {
        const prismo_kit_param *p = prismo_kit_param_info(map[i]);
        snprintf(id, ids, "%s", p->id);
        snprintf(label, ls, "%s", p->label);
        *min = p->min, *max = p->max, *stepped = p->choices > 0;
    } else if (i == kt_seq_index()) {
        snprintf(id, ids, "sequencer");
        snprintf(label, ls, "Sequencer");
        *min = 0, *max = 2, *stepped = true;
    } else if (i == kt_pattern_index()) {
        snprintf(id, ids, "pattern");
        snprintf(label, ls, "Pattern");
        *min = 1, *max = PRISMO_KIT_PATTERNS, *stepped = true;
    } else {
        int pad = (i - kt_pad_base(0)) / per_pad(), j = (i - kt_pad_base(0)) % per_pad();
        if (j == 0) {
            snprintf(id, ids, "p%d_model", pad + 1);
            snprintf(label, ls, "Pad %d Model", pad + 1);
            *min = 0, *max = PRISMO_KIT_MODELS - 1, *stepped = true;
        } else {
            const prismo_kit_param *p = prismo_kit_pad_param_info(j - 1);
            snprintf(id, ids, "p%d_%s", pad + 1, p->id);
            snprintf(label, ls, "Pad %d %s", pad + 1, p->label);
            *min = p->min, *max = p->max, *stepped = pad_stepped(p);
        }
    }
    return true;
}

int kt_param_find(const char *id) {
    char pid[64], label[64];
    float lo = 0, hi = 0;
    bool st = false;
    for (int i = 0; i < kt_param_count(); i++)
        if (kt_param_describe(i, pid, sizeof pid, label, sizeof label, &lo, &hi, &st) && !strcmp(pid, id)) return i;
    return -1;
}

int kt_param_index(const kt_plugin *k, clap_id id) {
    for (int i = 0; i < k->count; i++)
        if (k->ids[i] == id) return i;
    return -1;
}

/* one value to an engine */
static void apply(prismo_kit *e, int i, float v) {
    int map[16];
    int ks = kit_params(map);
    if (!e) return;
    if (i < ks) {
        prismo_kit_set(e, map[i], v);
    } else if (i >= kt_pad_base(0)) {
        int pad = (i - kt_pad_base(0)) / per_pad(), j = (i - kt_pad_base(0)) % per_pad();
        if (j == 0) {
            if (prismo_kit_pad_model(e, pad) != (int)v) prismo_kit_pad_set_model(e, pad, (int)v);
        } else {
            prismo_kit_pad_set(e, pad, j - 1, v);
        }
    }
    /* the sequencer and the pattern are the plugin's: see process */
}

void kt_apply_values(prismo_kit *e, const float *values, const float *mods) {
    for (int i = 0; i < kt_param_count(); i++) apply(e, i, values[i] + (mods ? mods[i] : 0));
}

static float clamp_to(int i, float v) {
    char id[64], label[64];
    float lo = 0, hi = 0;
    bool st = false;
    kt_param_describe(i, id, sizeof id, label, sizeof label, &lo, &hi, &st);
    if (st) v = roundf(v);
    return v < lo ? lo : v > hi ? hi : v;
}

void kt_param_set(kt_plugin *k, int i, float value) {
    if (i < 0 || i >= k->count) return;
    k->values[i] = clamp_to(i, value);
    k->changed = true;
    apply(k->engine, i, k->values[i] + k->mods[i]);
}

void kt_publish(kt_plugin *k) {
    if (!k->changed || !kt_try_lock(k)) return; /* never wait on the main thread: next block */
    memcpy(k->shown, k->values, sizeof(float) * (size_t)k->count);
    k->changed = false;
    kt_unlock(k);
}

void kt_param_mod(kt_plugin *k, int i, float amount) {
    if (i < 0 || i >= k->count) return;
    k->mods[i] = amount;
    apply(k->engine, i, clamp_to(i, k->values[i] + amount));
}

/* ---- the CLAP extension ---------------------------------------------------------------------- */

static uint32_t params_count(const clap_plugin_t *plugin) { return (uint32_t)((kt_plugin *)plugin->plugin_data)->count; }

static bool params_info(const clap_plugin_t *plugin, uint32_t index, clap_param_info_t *info) {
    const kt_plugin *k = (const kt_plugin *)plugin->plugin_data;
    char id[64];
    float lo = 0, hi = 0;
    bool st = false;
    if ((int)index >= k->count) return false;
    memset(info, 0, sizeof *info);
    if (!kt_param_describe((int)index, id, sizeof id, info->name, sizeof info->name, &lo, &hi, &st)) return false;
    info->id = k->ids[index];
    info->flags = CLAP_PARAM_IS_AUTOMATABLE | (st ? CLAP_PARAM_IS_STEPPED : CLAP_PARAM_IS_MODULATABLE);
    info->min_value = lo, info->max_value = hi, info->default_value = k->defaults[index];
    if ((int)index >= kt_pad_base(0)) snprintf(info->module, sizeof info->module, "Pad %d", ((int)index - kt_pad_base(0)) / per_pad() + 1);
    else snprintf(info->module, sizeof info->module, "Kit");
    return true;
}

static bool params_value(const clap_plugin_t *plugin, clap_id id, double *value) {
    kt_plugin *k = (kt_plugin *)plugin->plugin_data;
    int i = kt_param_index(k, id);
    if (i < 0) return false;
    kt_lock(k);
    *value = atomic_load_explicit(&k->dirty, memory_order_relaxed) ? k->pending[i] : k->shown[i];
    kt_unlock(k);
    return true;
}

/* the choice names of parameter i, or NULL */
static const char *choice(int i, int c) {
    int map[16];
    int ks = kit_params(map);
    if (i < ks) {
        const prismo_kit_param *p = prismo_kit_param_info(map[i]);
        return p->choices > 0 && c >= 0 && c < p->choices ? p->choice_names[c] : NULL;
    }
    if (i == kt_seq_index()) return c >= 0 && c < 3 ? seq_names[c] : NULL;
    if (i == kt_pattern_index()) return NULL;
    int j = (i - kt_pad_base(0)) % per_pad();
    if (j == 0) return c >= 0 && c < PRISMO_KIT_MODELS ? prismo_kit_model_name(c) : NULL;
    const prismo_kit_param *p = prismo_kit_pad_param_info(j - 1);
    return p->choices > 0 && c >= 0 && c < p->choices ? p->choice_names[c] : NULL;
}

static const char *unit(int i) {
    int map[16];
    int ks = kit_params(map);
    if (i < ks) return prismo_kit_param_info(map[i])->unit;
    if (i < kt_pad_base(0)) return "";
    int j = (i - kt_pad_base(0)) % per_pad();
    return j ? prismo_kit_pad_param_info(j - 1)->unit : "";
}

static int nocase(const char *a, const char *b) {
    for (;; a++, b++) {
        int x = (*a >= 'A' && *a <= 'Z') ? *a + 32 : *a, y = (*b >= 'A' && *b <= 'Z') ? *b + 32 : *b;
        if (x != y || !x) return x - y;
    }
}

static bool params_value_to_text(const clap_plugin_t *plugin, clap_id id, double value, char *out, uint32_t size) {
    const kt_plugin *k = (const kt_plugin *)plugin->plugin_data;
    int i = kt_param_index(k, id);
    if (i < 0 || !size) return false;
    const char *c = choice(i, (int)lround(value)), *u = unit(i);
    if (c) snprintf(out, size, "%s", c);
    else if (i == kt_pattern_index()) snprintf(out, size, "%c", 'A' + (int)lround(value) - 1);
    else {
        char id[64], label[64];
        float lo = 0, hi = 0;
        bool st = false;
        kt_param_describe(i, id, sizeof id, label, sizeof label, &lo, &hi, &st);
        if (st) snprintf(out, size, "%d%s%s", (int)lround(value), *u ? " " : "", u); /* whole numbers */
        else snprintf(out, size, fabs(value) >= 100 ? "%.0f%s%s" : "%.2f%s%s", value, *u ? " " : "", u);
    }
    return true;
}

static bool params_text_to_value(const clap_plugin_t *plugin, clap_id id, const char *text, double *value) {
    const kt_plugin *k = (const kt_plugin *)plugin->plugin_data;
    int i = kt_param_index(k, id);
    if (i < 0) return false;
    for (int c = 0; c < 16; c++) {
        const char *n = choice(i, c);
        if (n && !nocase(n, text)) return *value = c, true;
    }
    if (i == kt_pattern_index() && text[0] && !text[1]) {
        int c = (text[0] | 32) - 'a' + 1;
        if (c >= 1 && c <= PRISMO_KIT_PATTERNS) return *value = c, true;
    }
    char *end;
    double v = strtod(text, &end);
    if (end == text) return false;
    *value = v;
    return true;
}

static void params_flush(const clap_plugin_t *plugin, const clap_input_events_t *in, const clap_output_events_t *out) {
    kt_plugin *k = (kt_plugin *)plugin->plugin_data;
    kt_take_pending(k);
    kt_drain_gui(k, out);
    for (uint32_t n = in->size(in), e = 0; e < n; e++) {
        const clap_event_header_t *ev = in->get(in, e);
        if (ev->space_id != CLAP_CORE_EVENT_SPACE_ID) continue;
        if (ev->type == CLAP_EVENT_PARAM_VALUE) {
            const clap_event_param_value_t *p = (const clap_event_param_value_t *)ev;
            kt_param_set(k, kt_param_index(k, p->param_id), (float)p->value);
        } else if (ev->type == CLAP_EVENT_PARAM_MOD) {
            const clap_event_param_mod_t *p = (const clap_event_param_mod_t *)ev;
            kt_param_mod(k, kt_param_index(k, p->param_id), (float)p->amount);
        }
    }
    kt_publish(k);
}

const clap_plugin_params_t kt_params_ext = {
    params_count, params_info, params_value, params_value_to_text, params_text_to_value, params_flush,
};
