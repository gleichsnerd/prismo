/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* params.c -- Prismo Sampler's parameters: the sampler's own, by hashed id */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "internal.h"

uint32_t sy_hash_id(const char *id);

static bool stepped(const prismo_sampler_param *p) { return p->choices > 0 || !strcmp(p->id, "polyphony"); }

int sm_param_index(const sm_plugin *s, clap_id id) {
    for (int i = 0; i < s->count; i++)
        if (s->ids[i] == id) return i;
    return -1;
}

void sm_param_set(sm_plugin *s, int i, float v) {
    if (i < 0 || i >= s->count) return;
    const prismo_sampler_param *p = prismo_sampler_param_info(i);
    if (stepped(p)) v = roundf(v);
    v = v < p->min ? p->min : v > p->max ? p->max : v;
    s->values[i] = v;
    s->changed = true;
    if (s->engine) prismo_sampler_set(s->engine, i, v + s->mods[i]);
}

void sm_publish(sm_plugin *s) {
    if (!s->changed || !sm_try_lock(s)) return;
    memcpy(s->shown, s->values, sizeof(float) * (size_t)s->count);
    s->changed = false;
    sm_unlock(s);
}

static uint32_t params_count(const clap_plugin_t *plugin) { return (uint32_t)((sm_plugin *)plugin->plugin_data)->count; }

static bool params_info(const clap_plugin_t *plugin, uint32_t index, clap_param_info_t *info) {
    const sm_plugin *s = (const sm_plugin *)plugin->plugin_data;
    const prismo_sampler_param *p = prismo_sampler_param_info((int)index);
    if (!p || (int)index >= s->count) return false;
    memset(info, 0, sizeof *info);
    info->id = s->ids[index];
    info->flags = CLAP_PARAM_IS_AUTOMATABLE | (stepped(p) ? CLAP_PARAM_IS_STEPPED : CLAP_PARAM_IS_MODULATABLE);
    info->min_value = p->min, info->max_value = p->max, info->default_value = p->def;
    snprintf(info->name, sizeof info->name, "%s", p->label);
    const char *mod = !strncmp(p->id, "amp_", 4) ? "Amp" : !strncmp(p->id, "fenv_", 5) || !strcmp(p->id, "filter") ||
                      !strcmp(p->id, "cutoff") || !strcmp(p->id, "resonance") || !strcmp(p->id, "key_track") ||
                      !strcmp(p->id, "vel_cutoff") ? "Filter" : "Sampler";
    snprintf(info->module, sizeof info->module, "%s", mod);
    return true;
}

static bool params_value(const clap_plugin_t *plugin, clap_id id, double *value) {
    sm_plugin *s = (sm_plugin *)plugin->plugin_data;
    int i = sm_param_index(s, id);
    if (i < 0) return false;
    sm_lock(s);
    *value = atomic_load_explicit(&s->dirty, memory_order_relaxed) ? s->pending[i] : s->shown[i];
    sm_unlock(s);
    return true;
}

static bool params_value_to_text(const clap_plugin_t *plugin, clap_id id, double value, char *out, uint32_t size) {
    const sm_plugin *s = (const sm_plugin *)plugin->plugin_data;
    int i = sm_param_index(s, id);
    if (i < 0 || !size) return false;
    const prismo_sampler_param *p = prismo_sampler_param_info(i);
    int c = (int)lround(value);
    if (p->choices > 0 && c >= 0 && c < p->choices) snprintf(out, size, "%s", p->choice_names[c]);
    else if (stepped(p)) snprintf(out, size, "%d", c);
    else snprintf(out, size, fabs(value) >= 100 ? "%.0f%s%s" : "%.3g%s%s", value, *p->unit ? " " : "", p->unit);
    return true;
}

static bool params_text_to_value(const clap_plugin_t *plugin, clap_id id, const char *text, double *value) {
    const sm_plugin *s = (const sm_plugin *)plugin->plugin_data;
    int i = sm_param_index(s, id);
    if (i < 0) return false;
    const prismo_sampler_param *p = prismo_sampler_param_info(i);
    for (int c = 0; c < p->choices; c++)
        if (!strcmp(p->choice_names[c], text)) return *value = c, true;
    char *end;
    double v = strtod(text, &end);
    if (end == text) return false;
    *value = v;
    return true;
}

static void params_flush(const clap_plugin_t *plugin, const clap_input_events_t *in, const clap_output_events_t *out) {
    sm_plugin *s = (sm_plugin *)plugin->plugin_data;
    sm_take_pending(s);
    sm_drain_gui(s, out);
    for (uint32_t n = in->size(in), e = 0; e < n; e++) {
        const clap_event_header_t *ev = in->get(in, e);
        if (ev->space_id != CLAP_CORE_EVENT_SPACE_ID) continue;
        if (ev->type == CLAP_EVENT_PARAM_VALUE) {
            const clap_event_param_value_t *p = (const clap_event_param_value_t *)ev;
            sm_param_set(s, sm_param_index(s, p->param_id), (float)p->value);
        } else if (ev->type == CLAP_EVENT_PARAM_MOD) {
            const clap_event_param_mod_t *p = (const clap_event_param_mod_t *)ev;
            int i = sm_param_index(s, p->param_id);
            if (i >= 0 && p->note_id < 0 && p->key < 0) {
                s->mods[i] = (float)p->amount;
                sm_param_set(s, i, s->values[i]);
            }
        }
    }
    sm_publish(s);
}

const clap_plugin_params_t sm_params_ext = {
    params_count, params_info, params_value, params_value_to_text, params_text_to_value, params_flush,
};
