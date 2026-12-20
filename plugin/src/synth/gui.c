/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* gui.c -- Prismo's editor, wired to the plugin. The editor runs on the main thread: it reads
 * values as the host sees them, and its changes go to the audio thread through a queue, which
 * applies them and tells the host (gesture begin, value, gesture end), so the DAW records them
 * as automation. What it shows that moves (the oscillators' frames, the LFOs, the level) the
 * audio thread writes about thirty times a second. */
#include <math.h>
#include <stdio.h>
#include <string.h>

#include "../util/blob.h"
#include "internal.h"

/* ---- the editor's view of the parameters (main thread) --------------------------------------- */

static int p_count(void *ctx) { return ((sy_plugin *)ctx)->count; }

static bool p_info(void *ctx, int i, pg_param *out) {
    const char *id, *label;
    float lo, hi, def;
    bool stepped = false;
    if (!sy_param_describe(i, &id, &label, &lo, &hi, &def, &stepped)) return false;
    memset(out, 0, sizeof *out);
    out->id = id;
    snprintf(out->label, sizeof out->label, "%s", label);
    /* drop the section from the label where its panel already says it: "A LEVEL" -> "LEVEL",
     * "LFO 3 RATE" -> "RATE" */
    const char *us = strchr(id, '_'), *sp = strchr(label, ' ');
    static const char *const sections[] = {"a_", "b_", "c_", "sub_", "noise_", "f1_", "f2_", "env", "lfo", "fx"};
    bool titled = false;
    for (size_t k = 0; k < sizeof sections / sizeof *sections; k++)
        if (!strncmp(id, sections[k], strlen(sections[k])) && strncmp(id, "env_", 4)) titled = true;
    if (us && sp && titled) {
        char sect[16] = {0};
        size_t n = 0, letters = 0;
        for (const char *c = id; c < us && n < 13; c++) { /* "lfo3" -> "LFO 3", "fx1" -> "FX 1", "f1" stays "F1" */
            bool digit = *c >= '0' && *c <= '9';
            if (digit && letters >= 2) sect[n++] = ' ';
            letters = digit ? 0 : letters + 1;
            sect[n++] = (char)(*c >= 'a' && *c <= 'z' ? *c - 32 : *c);
        }
        size_t sl = strlen(sect);
        if (!strncmp(label, sect, sl) && label[sl] == ' ') snprintf(out->label, sizeof out->label, "%s", label + sl + 1);
    }
    out->min = lo, out->max = hi, out->def = def, out->stepped = stepped;
    int ec = prismo_param_count();
    if (i < ec) {
        const prismo_param *p = prismo_param_info(i);
        out->log = (p->flags & PRISMO_PARAM_LOG) != 0;
        if (stepped && strchr(p->unit, '|')) out->choices = (int)(hi - lo) + 1;
    } else {
        out->choices = sy_table_choices();
    }
    return true;
}

static float p_get(void *ctx, int i) {
    sy_plugin *s = ctx;
    sy_lock(s);
    float v = atomic_load_explicit(&s->dirty, memory_order_relaxed) ? s->pending[i] : s->shown[i];
    sy_unlock(s);
    return v;
}

static void send(sy_plugin *s, int kind, int i, float v) {
    pu_msg m = {kind, i, 0, 0, v};
    pu_ring_push(s->from_gui, &m);
    /* nothing playing: ask the host to call flush, which takes the queue */
    if (!s->processing && s->host_params) s->host_params->request_flush(s->host);
}

static void p_begin(void *ctx, int i) { send(ctx, PU_MSG_BEGIN, i, 0); }
static void p_end(void *ctx, int i) { send(ctx, PU_MSG_END, i, 0); }

static void p_set(void *ctx, int i, float v) {
    sy_plugin *s = ctx;
    sy_lock(s); /* the editor sees its own change at once */
    s->shown[i] = v;
    sy_unlock(s);
    send(s, PU_MSG_SET, i, v);
}

static void p_text(void *ctx, int i, float v, char *buf, int size) {
    sy_plugin *s = ctx;
    if (!sy_params_ext.value_to_text(&s->plugin, s->ids[i], v, buf, (uint32_t)size)) snprintf(buf, (size_t)size, "%g", v);
}

static const char *p_choice(void *ctx, int i, int c) {
    sy_plugin *s = ctx;
    return i >= s->engine_count ? sy_table_choice_name(c) : NULL; /* the engine's: by text */
}

/* ---- the rest of what the editor needs --------------------------------------------------------- */

static void e_display(void *ctx, sy_display *out) {
    sy_plugin *s = ctx;
    sy_lock(s);
    *out = s->disp;
    sy_unlock(s);
}

static int e_presets(void *ctx) { return pu_factory_patches_count; }

static const char *e_preset_name(void *ctx, int i) {
    sy_plugin *s = ctx;
    if (i < 0) return s->name[0] ? s->name : "Init";
    return i < pu_factory_patches_count ? pu_factory_patches[i].name : "";
}

static int e_preset_current(void *ctx) { return ((sy_plugin *)ctx)->preset; }
static void e_preset_load(void *ctx, int i) { sy_load_factory(ctx, i); }
static void e_note(void *ctx, int key, float velocity) { send(ctx, PU_MSG_NOTE, key, velocity); }

pg_editor *sy_make_editor(void *plugin) {
    sy_plugin *s = plugin;
    sy_editor_api api = {
        s,
        {s, p_count, p_info, p_get, p_begin, p_set, p_end, p_text, p_choice},
        e_display, e_presets, e_preset_name, e_preset_current, e_preset_load, e_note,
    };
    return sy_editor_new(&api);
}

/* ---- the audio thread's side ------------------------------------------------------------------- */

static void out_param(const clap_output_events_t *out, uint16_t type, clap_id id, double v) {
    if (!out) return;
    if (type == CLAP_EVENT_PARAM_VALUE) {
        clap_event_param_value_t e = {{sizeof e, 0, CLAP_CORE_EVENT_SPACE_ID, type, 0}, id, NULL, -1, -1, -1, -1, v};
        out->try_push(out, &e.header);
    } else {
        clap_event_param_gesture_t e = {{sizeof e, 0, CLAP_CORE_EVENT_SPACE_ID, type, 0}, id};
        out->try_push(out, &e.header);
    }
}

void sy_drain_gui(sy_plugin *s, const clap_output_events_t *out) {
    pu_msg m;
    while (pu_ring_pop(s->from_gui, &m)) {
        if (m.kind == PU_MSG_NOTE) {
            if (!s->engine || m.a < 0 || m.a > 127) continue;
            if (m.value > 0) prismo_note_on(s->engine, m.a, m.value);
            else prismo_note_off(s->engine, m.a);
            continue;
        }
        if (m.a < 0 || m.a >= s->count) continue;
        clap_id id = s->ids[m.a];
        if (m.kind == PU_MSG_BEGIN) out_param(out, CLAP_EVENT_PARAM_GESTURE_BEGIN, id, 0);
        else if (m.kind == PU_MSG_END) out_param(out, CLAP_EVENT_PARAM_GESTURE_END, id, 0);
        else if (m.kind == PU_MSG_SET) {
            sy_param_set(s, m.a, m.value, false);
            out_param(out, CLAP_EVENT_PARAM_VALUE, id, s->values[m.a]);
        }
    }
}

void sy_update_display(sy_plugin *s, float peak, uint32_t frames) {
    s->disp_frames += frames;
    if (s->disp_frames < (uint32_t)(s->rate / 30) || !sy_try_lock(s)) {
        if (peak > s->disp.peak && sy_try_lock(s)) s->disp.peak = peak, sy_unlock(s);
        return;
    }
    s->disp_frames = 0;
    sy_display *d = &s->disp;
    static const int frames_of[3] = {PRISMO_READ_A_FRAMES, 3, 5}, pos_of[3] = {PRISMO_READ_A_POSITION, 4, 6};
    for (int w = 0; w < 3; w++) {
        int n = (int)prismo_readout(s->engine, frames_of[w]);
        float pos = prismo_readout(s->engine, pos_of[w]);
        int f = n > 1 ? (int)lroundf(fminf(fmaxf(pos, 0.f), 1.f) * (float)(n - 1)) : 0;
        for (int i = 0; i < 64; i++) d->shape[w][i] = prismo_readout(s->engine, PRISMO_READ_A_SHAPE + 20000 * w + 64 * f + i);
    }
    for (int l = 0; l < 10; l++) d->lfo[l] = prismo_readout(s->engine, PRISMO_READ_LFO + l);
    for (int e = 0; e < 4; e++) d->env[e] = prismo_readout(s->engine, PRISMO_READ_ENV + e + 1);
    d->voices = prismo_note_sounding(s->engine, -1);
    d->peak = fmaxf(peak, d->peak * 0.7f);
    d->version++;
    sy_unlock(s);
}
