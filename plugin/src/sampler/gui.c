/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* gui.c -- Prismo Sampler's editor, wired to the plugin. Parameters go as in the other two.
 * A zone's settings change in the instrument kept for saving and, flagged, in the engine at the
 * next block; adding or removing a zone makes a new instrument and a new engine (on the main
 * thread, swapped in by the audio thread). */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "internal.h"

/* the instrument as the editor sees it (under the lock): a loaded one not yet playing counts */
static sm_inst *seen(sm_plugin *s) {
    return atomic_load_explicit(&s->dirty, memory_order_relaxed) && s->pending_inst ? s->pending_inst : s->inst;
}

/* ---- parameters --------------------------------------------------------------------------------- */

static int p_count(void *ctx) { return ((sm_plugin *)ctx)->count; }

static bool p_info(void *ctx, int i, pg_param *out) {
    const prismo_sampler_param *p = prismo_sampler_param_info(i);
    if (!p) return false;
    memset(out, 0, sizeof *out);
    out->id = p->id;
    snprintf(out->label, sizeof out->label, "%s", p->label);
    static const char *const shorter[][2] = {{"Velocity to level", "VEL > LEVEL"}, {"Velocity to start", "VEL > START"},
                                             {"Velocity to cutoff", "VEL > CUTOFF"}, {"Start offset", "START"},
                                             {"Key tracking", "KEY TRACK"}, {"Filter envelope", "ENVELOPE"},
                                             {"Round robin", "ROUND ROBIN"}};
    for (size_t k = 0; k < sizeof shorter / sizeof *shorter; k++)
        if (!strcmp(p->label, shorter[k][0])) snprintf(out->label, sizeof out->label, "%s", shorter[k][1]);
    if (!strncmp(out->label, "Filter ", 7)) memmove(out->label, out->label + 7, strlen(out->label + 7) + 1);
    for (char *c = out->label; *c; c++) *c = (char)(*c >= 'a' && *c <= 'z' ? *c - 32 : *c);
    out->min = p->min, out->max = p->max, out->def = p->def;
    out->stepped = p->choices > 0 || !strcmp(p->id, "polyphony");
    out->choices = p->choices;
    out->log = !out->stepped && p->min > 0 && p->max / p->min >= 100;
    return true;
}

static float p_get(void *ctx, int i) {
    sm_plugin *s = ctx;
    sm_lock(s);
    float v = atomic_load_explicit(&s->dirty, memory_order_relaxed) ? s->pending[i] : s->shown[i];
    sm_unlock(s);
    return v;
}

static void send(sm_plugin *s, const pu_msg *m) {
    pu_ring_push(s->from_gui, m);
    if (!s->processing && s->host_params) s->host_params->request_flush(s->host);
}

static void p_begin(void *ctx, int i) { send(ctx, &(pu_msg){PU_MSG_BEGIN, i, 0, 0, 0}); }
static void p_end(void *ctx, int i) { send(ctx, &(pu_msg){PU_MSG_END, i, 0, 0, 0}); }
static void p_set(void *ctx, int i, float v) {
    sm_plugin *s = ctx;
    sm_lock(s);
    s->shown[i] = v;
    sm_unlock(s);
    send(s, &(pu_msg){PU_MSG_SET, i, 0, 0, v});
}
static void p_text(void *ctx, int i, float v, char *buf, int size) {
    sm_plugin *s = ctx;
    if (!sm_params_ext.value_to_text(&s->plugin, s->ids[i], v, buf, (uint32_t)size)) snprintf(buf, (size_t)size, "%g", v);
}

/* ---- zones and samples ------------------------------------------------------------------------ */

static int e_zones(void *ctx) {
    sm_plugin *s = ctx;
    sm_lock(s);
    int n = seen(s)->nzones;
    sm_unlock(s);
    return n;
}

static bool e_zone(void *ctx, int i, prismo_sampler_zone *out) {
    sm_plugin *s = ctx;
    sm_lock(s);
    sm_inst *inst = seen(s);
    bool ok = i >= 0 && i < inst->nzones;
    if (ok) *out = inst->zones[i];
    sm_unlock(s);
    return ok;
}

static void mark(sm_plugin *s) {
    if (s->host_state) s->host_state->mark_dirty(s->host);
}

static void e_set_zone(void *ctx, int i, const prismo_sampler_zone *z) {
    sm_plugin *s = ctx;
    sm_lock(s);
    sm_inst *inst = seen(s);
    bool ok = i >= 0 && i < inst->nzones && z->sample >= 0 && z->sample < inst->nsamples;
    if (ok) inst->zones[i] = *z;
    sm_unlock(s);
    if (!ok) return;
    send(s, &(pu_msg){PU_MSG_ZONE, i, 0, 0, 0});
    mark(s);
}

static void e_remove_zone(void *ctx, int i) {
    sm_plugin *s = ctx;
    sm_lock(s);
    sm_inst *copy = sm_inst_copy(seen(s));
    float *vals = malloc(sizeof(float) * (size_t)s->count);
    if (vals) memcpy(vals, atomic_load_explicit(&s->dirty, memory_order_relaxed) ? s->pending : s->shown, sizeof(float) * (size_t)s->count);
    sm_unlock(s);
    if (copy && vals && i >= 0 && i < copy->nzones) {
        memmove(&copy->zones[i], &copy->zones[i + 1], sizeof copy->zones[0] * (size_t)(copy->nzones - i - 1));
        copy->nzones--;
        sm_hand_over(s, copy, vals);
        mark(s);
    } else {
        sm_inst_free(copy);
    }
    free(vals);
}

/* add a WAV file as a new zone over every key; its root from a note in its name ("piano C4.wav"), else C4 */
int sm_add_sample_file(sm_plugin *s, const char *path) {
    pu_audio a;
    if (pu_wav_read(path, &a) != 0) return -1;
    if (a.channels > 2) {
        float *m = pu_mono(&a);
        free(a.data);
        a.data = m, a.channels = 1;
        if (!m) return -1;
    }
    const char *base = strrchr(path, '/'), *back = strrchr(path, '\\');
    if (back > base) base = back;
    base = base ? base + 1 : path;
    char name[64];
    snprintf(name, sizeof name, "%s", base);
    char *dot = strrchr(name, '.');
    if (dot) *dot = 0;
    float root = 60;
    static const char letters[] = "CDEFGAB";
    static const int steps[] = {0, 2, 4, 5, 7, 9, 11};
    for (const char *c = name; *c; c++) { /* the last note name in it: C4, F#2, Bb3 */
        const char *l = strchr(letters, *c >= 'a' && *c <= 'g' ? *c - 32 : *c);
        if (!l || !*c || (c > name && ((c[-1] | 32) >= 'a' && (c[-1] | 32) <= 'z'))) continue;
        int n = steps[l - letters], k = 1;
        if (c[1] == '#') n++, k++;
        else if (c[1] == 'b') n--, k++;
        if (c[k] == '-' && c[k + 1] >= '0' && c[k + 1] <= '9') root = (float)(12 * (-(c[k + 1] - '0') + 1) + n);
        else if (c[k] >= '0' && c[k] <= '9') root = (float)(12 * (c[k] - '0' + 1) + n);
    }
    sm_sample *smp = sm_sample_new(&a, name);
    if (!smp) return -1;
    sm_lock(s);
    sm_inst *copy = sm_inst_copy(seen(s));
    float *vals = malloc(sizeof(float) * (size_t)s->count);
    if (vals) memcpy(vals, atomic_load_explicit(&s->dirty, memory_order_relaxed) ? s->pending : s->shown, sizeof(float) * (size_t)s->count);
    sm_unlock(s);
    int zone = -1;
    sm_sample **t = copy && vals && copy->nzones < SM_MAX_ZONES ? realloc(copy->samples, sizeof *t * (size_t)(copy->nsamples + 1)) : NULL;
    if (t) {
        copy->samples = t;
        copy->samples[copy->nsamples] = smp;
        prismo_sampler_zone *z = &copy->zones[copy->nzones];
        prismo_sampler_zone_init(z, copy->nsamples);
        z->root = root;
        copy->nsamples++;
        zone = copy->nzones++;
        if (!sm_hand_over(s, copy, vals)) zone = -1;
        else mark(s);
        copy = NULL;
        smp = NULL;
    }
    sm_inst_free(copy);
    sm_sample_unref(smp);
    free(vals);
    return zone;
}

static int e_add_file(void *ctx) {
    sm_plugin *s = ctx;
    char *path = pg_open_file(s->gui, "Add a sample (WAV)");
    if (!path) return -1;
    int z = sm_add_sample_file(s, path);
    free(path);
    return z;
}

static sm_sample *sample_ref(sm_plugin *s, int i) {
    sm_lock(s);
    sm_inst *inst = seen(s);
    sm_sample *x = i >= 0 && i < inst->nsamples ? inst->samples[i] : NULL;
    sm_sample_ref(x);
    sm_unlock(s);
    return x;
}

static const char *e_sample_name(void *ctx, int i) {
    static char name[64];
    sm_sample *x = sample_ref(ctx, i);
    snprintf(name, sizeof name, "%s", x ? x->name : "");
    sm_sample_unref(x);
    return name;
}

static int e_sample_frames(void *ctx, int i) {
    sm_sample *x = sample_ref(ctx, i);
    int n = x ? x->audio.frames : 0;
    sm_sample_unref(x);
    return n;
}

static void e_sample_peaks(void *ctx, int i, int a, int b, float *mins, float *maxs, int n) {
    sm_sample *x = sample_ref(ctx, i);
    for (int k = 0; k < n; k++) mins[k] = maxs[k] = 0;
    if (x && x->audio.frames > 0) {
        const pu_audio *au = &x->audio;
        if (b > au->frames) b = au->frames;
        for (int k = 0; k < n; k++) {
            int f0 = a + (int)((int64_t)(b - a) * k / n), f1 = a + (int)((int64_t)(b - a) * (k + 1) / n);
            if (f1 <= f0) f1 = f0 + 1;
            float lo = 0, hi = 0;
            int stride = (f1 - f0) > 256 ? (f1 - f0) / 256 : 1; /* enough for a picture */
            for (int f = f0; f < f1 && f < au->frames; f += stride) {
                float v = 0;
                for (int c = 0; c < au->channels; c++) v += au->data[(size_t)f * (size_t)au->channels + (size_t)c];
                v /= (float)au->channels;
                lo = fminf(lo, v), hi = fmaxf(hi, v);
            }
            mins[k] = lo, maxs[k] = hi;
        }
    }
    sm_sample_unref(x);
}

static void e_display(void *ctx, sm_display *out) {
    sm_plugin *s = ctx;
    sm_lock(s);
    *out = s->disp;
    sm_unlock(s);
}

static int e_presets(void *ctx) { return sm_factory_count(); }
static const char *e_preset_name(void *ctx, int i) {
    sm_plugin *s = ctx;
    return i >= 0 ? sm_factory_name(i) : s->name[0] ? s->name : "Instrument";
}
static int e_preset_current(void *ctx) { return ((sm_plugin *)ctx)->preset; }
static void e_preset_load(void *ctx, int i) { sm_load_factory(ctx, i); }
static void e_note(void *ctx, int key, float v) { send(ctx, &(pu_msg){PU_MSG_NOTE, key, 0, 0, v}); }

pg_editor *sm_make_editor(void *plugin) {
    sm_plugin *s = plugin;
    sm_editor_api api = {
        s,
        {s, p_count, p_info, p_get, p_begin, p_set, p_end, p_text, NULL},
        e_display, e_zones, e_zone, e_set_zone, e_remove_zone, e_add_file, e_sample_name, e_sample_frames,
        e_sample_peaks, e_presets, e_preset_name, e_preset_current, e_preset_load, e_note,
    };
    return sm_editor_new(&api);
}

/* ---- the audio thread's side --------------------------------------------------------------------- */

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

void sm_drain_gui(sm_plugin *s, const clap_output_events_t *out) {
    pu_msg m;
    while (pu_ring_pop(s->from_gui, &m)) {
        if (m.kind == PU_MSG_NOTE) {
            if (!s->engine || m.a < 0 || m.a > 127) continue;
            if (m.value > 0) prismo_sampler_note_on(s->engine, m.a, m.value);
            else prismo_sampler_note_off(s->engine, m.a);
        } else if (m.kind == PU_MSG_ZONE) {
            /* the zone as the instrument now has it (the lock: the editor writes it there) */
            if (s->engine && sm_try_lock(s)) {
                if (m.a >= 0 && m.a < s->inst->nzones) prismo_sampler_set_zone(s->engine, m.a, &s->inst->zones[m.a]);
                sm_unlock(s);
            } else if (s->engine) {
                s->zone_retry = true; /* the editor held the lock: all of them next block */
            }
        } else if (m.a >= 0 && m.a < s->count) {
            if (m.kind == PU_MSG_BEGIN) out_param(out, CLAP_EVENT_PARAM_GESTURE_BEGIN, s->ids[m.a], 0);
            else if (m.kind == PU_MSG_END) out_param(out, CLAP_EVENT_PARAM_GESTURE_END, s->ids[m.a], 0);
            else {
                sm_param_set(s, m.a, m.value);
                out_param(out, CLAP_EVENT_PARAM_VALUE, s->ids[m.a], s->values[m.a]);
            }
        }
    }
    if (s->zone_retry && s->engine && sm_try_lock(s)) {
        for (int z = 0; z < s->inst->nzones; z++) prismo_sampler_set_zone(s->engine, z, &s->inst->zones[z]);
        s->zone_retry = false;
        sm_unlock(s);
    }
}

void sm_update_display(sm_plugin *s, uint32_t frames) {
    s->disp_frames += frames;
    if (s->disp_frames < (uint32_t)(s->rate / 30) || !sm_try_lock(s)) return;
    s->disp_frames = 0;
    sm_display *d = &s->disp;
    d->voices = (int)prismo_sampler_readout(s->engine, PRISMO_SAMPLER_READ_VOICES);
    d->nsounding = prismo_sampler_voice_zones(s->engine, d->sounding, 64);
    d->peak = fmaxf(s->block_peak, d->peak * 0.7f);
    d->version++;
    sm_unlock(s);
}
