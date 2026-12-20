/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* internal.h -- Prismo Sampler as a plugin: the instance, and what its files share */
#ifndef PRISMO_SAMPLER_PLUGIN_INTERNAL_H
#define PRISMO_SAMPLER_PLUGIN_INTERNAL_H

#include <clap/clap.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>

#include "../gui/gui.h"
#include "../plugins.h"
#include "../util/audio.h"
#include "../util/json.h"
#include "../util/ring.h"
#include "prismo_sampler.h"

#define SM_MAX_ZONES 256

/* An instrument: its samples and zones. Like a kit, it doesn't change once made: an edit makes
 * a new one (zones are small; the samples are shared by reference count). */
typedef struct sm_sample {
    pu_audio audio;
    char name[64];
    atomic_int refs;
} sm_sample;

typedef struct sm_inst {
    sm_sample **samples;
    int nsamples;
    int builtin_samples;  /* the first this many come from a factory instrument, by name */
    char builtin[32];
    prismo_sampler_zone zones[SM_MAX_ZONES];
    int nzones;
} sm_inst;

typedef struct sm_plugin {
    clap_plugin_t plugin;
    pg_gui *gui; /* second, as pg_plugin_head says */
    pg_gui gui_store;
    pu_ring *from_gui;
    sm_display disp;
    uint32_t disp_frames;
    float block_peak;
    const clap_host_t *host;
    const clap_host_params_t *host_params;
    const clap_host_preset_load_t *host_preset;
    const clap_host_state_t *host_state;

    prismo_sampler *engine;
    double rate;
    uint32_t max_frames;
    float *scratch;
    bool processing, active, ready;
    bool zone_retry; /* a zone change waits for the lock */

    int count;
    uint32_t *ids;
    float *values, *shown, *pending, *mods;
    bool changed;
    sm_inst *inst, *pending_inst, *trash_inst;
    prismo_sampler *pending_engine, *trash_engine;
    atomic_flag lock;
    atomic_bool dirty;

    int preset;     /* the factory instrument loaded last (-1) */
    char name[64];
    int32_t note_ids[128];
    bool started[128];
} sm_plugin;

static inline void sm_lock(sm_plugin *s) {
    while (atomic_flag_test_and_set_explicit(&s->lock, memory_order_acquire)) {
    }
}
static inline bool sm_try_lock(sm_plugin *s) { return !atomic_flag_test_and_set_explicit(&s->lock, memory_order_acquire); }
static inline void sm_unlock(sm_plugin *s) { atomic_flag_clear_explicit(&s->lock, memory_order_release); }

/* params.c */
int sm_param_index(const sm_plugin *s, clap_id id);
void sm_param_set(sm_plugin *s, int i, float v);
void sm_publish(sm_plugin *s);
extern const clap_plugin_params_t sm_params_ext;

/* factory.c: the factory instruments, made in code */
int sm_factory_count(void);
const char *sm_factory_name(int i);
/* a factory instrument's samples (shared, made once) and zones, and the values it sets */
bool sm_factory_build(int i, sm_inst *inst, float *values);
/* let the made instruments go (the entry point's deinit) */
void sm_factory_free(void);

/* state.c */
sm_sample *sm_sample_new(pu_audio *audio, const char *name); /* takes the audio */
void sm_sample_ref(sm_sample *x);
void sm_sample_unref(sm_sample *x);
sm_inst *sm_inst_copy(const sm_inst *from);
void sm_inst_free(sm_inst *inst);
prismo_sampler *sm_build(const sm_inst *inst, const float *values, double rate, uint32_t max_frames);
/* hand a new instrument (and values) over: now if nothing plays, else at the next block */
bool sm_hand_over(sm_plugin *s, sm_inst *inst, const float *values);
void sm_take_pending(sm_plugin *s);
void sm_empty_trash(sm_plugin *s);
bool sm_load_factory(sm_plugin *s, int i);
extern const clap_plugin_state_t sm_state_ext;
extern const clap_plugin_preset_load_t sm_preset_ext;

/* gui.c */
pg_editor *sm_make_editor(void *plugin);
void sm_drain_gui(sm_plugin *s, const clap_output_events_t *out);
void sm_update_display(sm_plugin *s, uint32_t frames);
/* add a WAV file as a new zone (main thread); its index, or -1 */
int sm_add_sample_file(sm_plugin *s, const char *path);

#endif
