/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* state.c -- an instrument as a patch ("module": "sampler", docs/patch-format.md): the
 * sampler's values, its samples (a factory instrument's by name, the rest carried or by file)
 * and its zones. A new instrument while one plays becomes a whole new engine, built here on
 * the main thread and swapped in by the audio thread, as in the kit. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "internal.h"

#define MAX_STATE ((size_t)1 << 30)

/* ---- samples and instruments ------------------------------------------------------------------- */

sm_sample *sm_sample_new(pu_audio *audio, const char *name) {
    sm_sample *x = calloc(1, sizeof *x);
    if (!x) {
        pu_audio_free(audio);
        return NULL;
    }
    x->audio = *audio;
    memset(audio, 0, sizeof *audio);
    snprintf(x->name, sizeof x->name, "%s", name ? name : "");
    atomic_init(&x->refs, 1);
    return x;
}

void sm_sample_ref(sm_sample *x) {
    if (x) atomic_fetch_add(&x->refs, 1);
}

void sm_sample_unref(sm_sample *x) {
    if (x && atomic_fetch_sub(&x->refs, 1) == 1) {
        pu_audio_free(&x->audio);
        free(x);
    }
}

sm_inst *sm_inst_copy(const sm_inst *from) {
    sm_inst *i = calloc(1, sizeof *i);
    if (!i) return NULL;
    if (!from) return i;
    *i = *from;
    i->samples = calloc((size_t)(from->nsamples ? from->nsamples : 1), sizeof *i->samples);
    if (!i->samples) {
        free(i);
        return NULL;
    }
    for (int k = 0; k < from->nsamples; k++) sm_sample_ref(i->samples[k] = from->samples[k]);
    return i;
}

void sm_inst_free(sm_inst *inst) {
    if (!inst) return;
    for (int k = 0; k < inst->nsamples; k++) sm_sample_unref(inst->samples[k]);
    free(inst->samples);
    free(inst);
}

prismo_sampler *sm_build(const sm_inst *inst, const float *values, double rate, uint32_t max_frames) {
    prismo_sampler *e = prismo_sampler_new((float)rate, (int)(max_frames < 512 ? max_frames : 512));
    if (!e) return NULL;
    for (int k = 0; k < inst->nsamples; k++) {
        const pu_audio *a = &inst->samples[k]->audio;
        if (prismo_sampler_add_sample(e, a->data, a->frames, a->channels, a->rate) != k) { /* keep the numbering */
            prismo_sampler_free(e);
            return NULL;
        }
    }
    for (int z = 0; z < inst->nzones; z++) prismo_sampler_add_zone(e, &inst->zones[z]);
    for (int p = 0; p < prismo_sampler_param_count(); p++) prismo_sampler_set(e, p, values[p]);
    prismo_sampler_reset(e); /* values in place at once, no glide from the defaults */
    return e;
}

/* ---- handing over ------------------------------------------------------------------------------ */

void sm_take_pending(sm_plugin *s) {
    if (!atomic_load_explicit(&s->dirty, memory_order_acquire)) return;
    if (!sm_try_lock(s)) return;
    if (s->trash_inst || s->trash_engine) { /* the last swap isn't freed yet */
        sm_unlock(s);
        return;
    }
    memcpy(s->values, s->pending, sizeof(float) * (size_t)s->count);
    memcpy(s->shown, s->pending, sizeof(float) * (size_t)s->count);
    memset(s->mods, 0, sizeof(float) * (size_t)s->count);
    s->changed = false;
    s->trash_inst = s->inst;
    s->inst = s->pending_inst;
    s->pending_inst = NULL;
    if (s->pending_engine) {
        s->trash_engine = s->engine;
        s->engine = s->pending_engine;
        s->pending_engine = NULL;
    }
    atomic_store_explicit(&s->dirty, false, memory_order_relaxed);
    sm_unlock(s);
    s->host->request_callback(s->host);
}

void sm_empty_trash(sm_plugin *s) {
    sm_lock(s);
    sm_inst *inst = s->trash_inst;
    prismo_sampler *e = s->trash_engine;
    s->trash_inst = NULL, s->trash_engine = NULL;
    sm_unlock(s);
    sm_inst_free(inst);
    if (e) prismo_sampler_free(e);
}

bool sm_hand_over(sm_plugin *s, sm_inst *inst, const float *values) {
    prismo_sampler *e = s->active ? sm_build(inst, values, s->rate, s->max_frames) : NULL;
    if (s->active && !e) {
        sm_inst_free(inst);
        return false;
    }
    sm_empty_trash(s);
    sm_lock(s);
    sm_inst *old_inst = s->pending_inst;
    prismo_sampler *old_engine = s->pending_engine;
    memcpy(s->pending, values, sizeof(float) * (size_t)s->count);
    s->pending_inst = inst;
    s->pending_engine = e;
    atomic_store_explicit(&s->dirty, true, memory_order_release);
    sm_unlock(s);
    sm_inst_free(old_inst);
    if (old_engine) prismo_sampler_free(old_engine);
    if (!s->active) {
        sm_take_pending(s);
        sm_empty_trash(s);
    }
    if (s->ready && s->host_params) s->host_params->rescan(s->host, CLAP_PARAM_RESCAN_VALUES);
    return true;
}

/* ---- writing ---------------------------------------------------------------------------------- */

#define ZONE_FIELDS(X)                                                                                              \
    X(sample, i) X(root, f) X(tune, f) X(key_track, f) X(key_lo, f) X(key_hi, f) X(vel_lo, f) X(vel_hi, f)           \
    X(key_fade_lo, f) X(key_fade_hi, f) X(vel_fade_lo, f) X(vel_fade_hi, f) X(gain_db, f) X(pan, f) X(start, i)        \
    X(end, i) X(loop_mode, i) X(loop_start, i) X(loop_end, i) X(loop_fade, i) X(trigger, i) X(release_decay_db, f)    \
    X(one_shot, i) X(rr_group, i) X(rr_slot, i) X(choke_group, i)

static char *patch_write(const float *values, const sm_inst *inst, const char *name) {
    jw w;
    jw_init(&w);
    jw_raw(&w, "{\n \"version\": 1,\n \"module\": \"sampler\",\n \"name\": ");
    jw_string(&w, name ? name : "Prismo Sampler");
    jw_raw(&w, ",\n \"values\": {");
    for (int p = 0; p < prismo_sampler_param_count(); p++) {
        jw_key(&w, prismo_sampler_param_info(p)->id, p == 0, 2);
        jw_raw(&w, "%.9g", (double)values[p]);
    }
    jw_raw(&w, "\n }");
    if (inst->builtin[0] && inst->builtin_samples) {
        jw_raw(&w, ",\n \"builtin\": ");
        jw_string(&w, inst->builtin);
    }
    jw_raw(&w, ",\n \"samples\": [");
    for (int k = inst->builtin_samples; k < inst->nsamples; k++) {
        jw_raw(&w, "%s\n  {\"name\": ", k > inst->builtin_samples ? "," : "");
        jw_string(&w, inst->samples[k]->name);
        pu_audio_write(&w, &inst->samples[k]->audio, 3);
        jw_raw(&w, "}");
    }
    jw_raw(&w, "\n ],\n \"zones\": [");
    for (int z = 0; z < inst->nzones; z++) {
        const prismo_sampler_zone *zz = &inst->zones[z];
        jw_raw(&w, "%s\n  {", z ? "," : "");
        bool first = true;
#define W_i(n) jw_raw(&w, "%s\"" #n "\": %d", first ? "" : ", ", zz->n), first = false;
#define W_f(n) jw_raw(&w, "%s\"" #n "\": %.9g", first ? "" : ", ", (double)zz->n), first = false;
#define X(n, t) W_##t(n)
        ZONE_FIELDS(X)
#undef X
#undef W_i
#undef W_f
        jw_raw(&w, "}");
    }
    jw_raw(&w, "\n ]\n}\n");
    return jw_take(&w);
}

/* ---- reading ---------------------------------------------------------------------------------- */

static int read_patch(const js *doc, const char *dir, float *values, sm_inst **out) {
    const char *module = js_str(js_get(doc, "module"));
    if (!doc || doc->type != JS_OBJ || !module || strcmp(module, "sampler")) return -1;
    for (int p = 0; p < prismo_sampler_param_count(); p++) values[p] = prismo_sampler_param_info(p)->def;
    sm_inst *inst = sm_inst_copy(NULL);
    if (!inst) return -1;
    const char *builtin = js_str(js_get(doc, "builtin"));
    if (builtin) {
        for (int f = 0; f < sm_factory_count(); f++)
            if (!strcmp(builtin, sm_factory_name(f))) {
                float scratch[64];
                sm_factory_build(f, inst, scratch); /* its samples; the zones and values come from the patch */
                inst->nzones = 0;
            }
    }
    const js *vals = js_get(doc, "values");
    for (int k = 0; vals && vals->type == JS_OBJ && k < vals->count; k++) {
        int p = prismo_sampler_param_find(vals->kids[k].key);
        if (p < 0 || vals->kids[k].type != JS_NUM) continue;
        const prismo_sampler_param *pi = prismo_sampler_param_info(p);
        float v = (float)vals->kids[k].num;
        values[p] = v < pi->min ? pi->min : v > pi->max ? pi->max : v;
    }
    const js *samples = js_get(doc, "samples");
    int first_own = inst->nsamples;
    for (int k = 0; samples && samples->type == JS_ARR && k < samples->count; k++) {
        const js *o = &samples->kids[k];
        const char *file = js_str(o) ? js_str(o) : js_str(js_get(o, "file"));
        pu_audio a;
        int ok;
        if (file) {
            char *path = dir ? pu_path_join(dir, file) : NULL;
            ok = path && pu_wav_read(path, &a) == 0;
            free(path);
        } else {
            ok = pu_audio_read(o, &a) == 0;
        }
        if (ok && a.channels > 2) {
            float *m = pu_mono(&a);
            free(a.data);
            a.data = m, a.channels = 1;
            ok = m != NULL;
        }
        sm_sample **t = realloc(inst->samples, sizeof *t * (size_t)(inst->nsamples + 1));
        if (!t) {
            if (ok) pu_audio_free(&a);
            break;
        }
        inst->samples = t;
        if (!ok) { /* a sample that's gone: a silent stand-in keeps the zones' numbers right */
            float *z = calloc(2, sizeof(float));
            a = (pu_audio){z, 1, 1, 0, 0};
        }
        const char *name = js_str(js_get(o, "name"));
        inst->samples[inst->nsamples++] = sm_sample_new(&a, name ? name : file ? file : "sample");
    }
    (void)first_own;
    const js *zones = js_get(doc, "zones");
    for (int k = 0; zones && zones->type == JS_ARR && k < zones->count && inst->nzones < SM_MAX_ZONES; k++) {
        const js *o = &zones->kids[k];
        prismo_sampler_zone z;
        prismo_sampler_zone_init(&z, (int)js_num(js_get(o, "sample"), 0));
#define R_i(n) z.n = (int)js_num(js_get(o, #n), z.n);
#define R_f(n) z.n = (float)js_num(js_get(o, #n), z.n);
#define X(n, t) R_##t(n)
        ZONE_FIELDS(X)
#undef X
#undef R_i
#undef R_f
        if (z.sample < 0 || z.sample >= inst->nsamples) continue;
        inst->zones[inst->nzones++] = z;
    }
    *out = inst;
    return 0;
}

static bool load_text(sm_plugin *s, const char *text, size_t len, const char *dir) {
    js *doc = js_parse(text, len);
    float *vals = malloc(sizeof(float) * (size_t)s->count);
    sm_inst *inst = NULL;
    bool ok = doc && vals && read_patch(doc, dir, vals, &inst) == 0;
    if (ok) {
        const char *name = js_str(js_get(doc, "name"));
        snprintf(s->name, sizeof s->name, "%s", name ? name : "Untitled");
        s->preset = -1;
        ok = sm_hand_over(s, inst, vals);
    }
    js_free(doc);
    free(vals);
    return ok;
}

bool sm_load_factory(sm_plugin *s, int i) {
    if (i < 0 || i >= sm_factory_count()) return false;
    float *vals = malloc(sizeof(float) * (size_t)s->count);
    sm_inst *inst = sm_inst_copy(NULL);
    if (!vals || !inst) {
        free(vals);
        sm_inst_free(inst);
        return false;
    }
    for (int p = 0; p < s->count; p++) vals[p] = prismo_sampler_param_info(p)->def;
    bool ok = sm_factory_build(i, inst, vals);
    if (ok) ok = sm_hand_over(s, inst, vals);
    else sm_inst_free(inst);
    free(vals);
    if (ok) {
        snprintf(s->name, sizeof s->name, "%s", sm_factory_name(i));
        s->preset = i;
    }
    return ok;
}

/* ---- the CLAP extensions ------------------------------------------------------------------------ */

static bool state_save(const clap_plugin_t *plugin, const clap_ostream_t *stream) {
    sm_plugin *s = (sm_plugin *)plugin->plugin_data;
    float *vals = malloc(sizeof(float) * (size_t)s->count);
    if (!vals) return false;
    sm_lock(s);
    bool dirty = atomic_load_explicit(&s->dirty, memory_order_relaxed);
    memcpy(vals, dirty ? s->pending : s->shown, sizeof(float) * (size_t)s->count);
    sm_inst *inst = sm_inst_copy(dirty && s->pending_inst ? s->pending_inst : s->inst);
    sm_unlock(s);
    char *text = inst ? patch_write(vals, inst, s->name[0] ? s->name : NULL) : NULL;
    sm_inst_free(inst);
    free(vals);
    if (!text) return false;
    size_t len = strlen(text), done = 0;
    while (done < len) {
        int64_t n = stream->write(stream, text + done, len - done);
        if (n <= 0) break;
        done += (size_t)n;
    }
    free(text);
    return done == len;
}

static bool state_load(const clap_plugin_t *plugin, const clap_istream_t *stream) {
    size_t cap = 65536, len = 0;
    char *text = malloc(cap + 1);
    while (text) {
        if (len == cap) {
            char *t = cap < MAX_STATE ? realloc(text, cap * 2 + 1) : NULL;
            if (!t) break;
            text = t;
            cap *= 2;
        }
        int64_t n = stream->read(stream, text + len, cap - len);
        if (n <= 0) break;
        len += (size_t)n;
    }
    if (!text) return false;
    bool ok = load_text((sm_plugin *)plugin->plugin_data, text, len, NULL);
    free(text);
    return ok;
}

const clap_plugin_state_t sm_state_ext = {state_save, state_load};

static bool preset_load(const clap_plugin_t *plugin, uint32_t kind, const char *location, const char *key) {
    sm_plugin *s = (sm_plugin *)plugin->plugin_data;
    bool ok = false;
    if (kind == CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN) {
        for (int i = 0; key && i < sm_factory_count(); i++)
            if (!strcmp(key, sm_factory_name(i))) ok = sm_load_factory(s, i);
    } else if (kind == CLAP_PRESET_DISCOVERY_LOCATION_FILE && location) {
        size_t len;
        char *text = pu_read_file(location, MAX_STATE, &len), *dir = pu_dirname(location);
        ok = text && dir && load_text(s, text, len, dir);
        free(text);
        free(dir);
    }
    if (s->host_preset) {
        if (ok) s->host_preset->loaded(s->host, kind, location, key);
        else s->host_preset->on_error(s->host, kind, location, key, 0, "not an instrument Prismo Sampler can read");
    }
    return ok;
}

const clap_plugin_preset_load_t sm_preset_ext = {preset_load};
