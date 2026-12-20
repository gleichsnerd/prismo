/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* internal.h -- Prismo Kit as a plugin: the instance, and what its files share */
#ifndef PRISMO_KIT_PLUGIN_INTERNAL_H
#define PRISMO_KIT_PLUGIN_INTERNAL_H

#include <clap/clap.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>

#include "../plugins.h"
#include "../util/audio.h"
#include "../util/json.h"
#include "../util/ring.h"
#include "../gui/gui.h"
#include "prismo_kit.h"

/* The parameters, in order: the kit's (less tempo, which the host's transport sets), the
 * plugin's own (sequencer mode, pattern), then for each pad its model and the pad parameters. */
enum { KT_SEQ_OFF, KT_SEQ_FOLLOW, KT_SEQ_FREE };

typedef struct kt_layer {
    pu_audio audio;
    float vel_lo, vel_hi;
    int take;
} kt_layer;

/* Everything a kit is besides its parameter values: what a loaded kit brings and a saved one
 * writes. It doesn't change once made; a new kit is a new one of these. */
typedef struct kt_kit {
    char names[PRISMO_KIT_PADS][32];
    int notes[PRISMO_KIT_PADS];
    kt_layer *layers[PRISMO_KIT_PADS];
    int layer_count[PRISMO_KIT_PADS];
    int length[PRISMO_KIT_PATTERNS];
    /* every step of every pattern: [pattern][pad][step] */
    prismo_kit_step steps[PRISMO_KIT_PATTERNS][PRISMO_KIT_PADS][PRISMO_KIT_MAX_STEPS];
} kt_kit;

/* One instance. As in the synth: `values` are the parameters, the audio thread owns `engine`.
 * A loaded kit becomes a whole new engine, built on the main thread when one is playing, and
 * handed over as `pending_engine` (with `pending`, `pending_kit`); what it replaces comes back
 * through `trash_engine` and `trash_kit` to be freed on the main thread. */
typedef struct kt_plugin {
    clap_plugin_t plugin;
    pg_gui *gui;      /* second, as pg_plugin_head says */
    pg_gui gui_store;
    pu_ring *from_gui;
    kt_display disp;  /* what the editor shows, written by the audio thread under `lock` */
    uint32_t disp_frames;
    float block_peak;
    char (*idstr)[32]; /* each parameter's id, kept for the editor */
    int kit_index;     /* the factory kit loaded last (-1) */
    char name[64];     /* the kit's name */
    const clap_host_state_t *host_state;
    const clap_host_t *host;
    const clap_host_params_t *host_params;
    const clap_host_preset_load_t *host_preset;

    prismo_kit *engine;
    double rate;
    uint32_t max_frames;
    float *scratch; /* (1 + sends + pads) x 2 x max_frames */
    bool processing;
    bool active;    /* main thread's view: between activate and deactivate */
    bool ready; /* init is done: the host may be told about changes */

    int count;
    uint32_t *ids;
    float *values, *mods, *pending, *defaults;
    float *shown;   /* what the main thread sees of `values`: copied over under `lock` */
    bool changed;
    kt_kit *kit, *pending_kit, *trash_kit;
    prismo_kit *pending_engine, *trash_engine;
    atomic_flag lock;
    atomic_bool dirty;

    double tempo;
    int pattern_playing; /* the pattern last queued */
} kt_plugin;

static inline void kt_lock(kt_plugin *k) {
    while (atomic_flag_test_and_set_explicit(&k->lock, memory_order_acquire)) {
    }
}
static inline bool kt_try_lock(kt_plugin *k) { return !atomic_flag_test_and_set_explicit(&k->lock, memory_order_acquire); }
static inline void kt_unlock(kt_plugin *k) { atomic_flag_clear_explicit(&k->lock, memory_order_release); }

/* params.c */
void kt_publish(kt_plugin *k);
int kt_param_count(void);
/* parameter i: its id ("volume", "p3_decay"), label, range and whether it steps */
bool kt_param_describe(int i, char *id, size_t id_size, char *label, size_t label_size, float *min, float *max,
                       bool *stepped);
int kt_param_find(const char *id);
int kt_param_index(const kt_plugin *k, clap_id id);
/* the index of pad `pad`'s model (then its parameters follow), of the sequencer and the pattern */
int kt_pad_base(int pad);
int kt_seq_index(void);
int kt_pattern_index(void);
void kt_param_set(kt_plugin *k, int i, float value);
void kt_param_mod(kt_plugin *k, int i, float amount);
/* give every value to an engine (a new one, or the one playing after a load) */
void kt_apply_values(prismo_kit *e, const float *values, const float *mods);
extern const clap_plugin_params_t kt_params_ext;

/* state.c */
extern const clap_plugin_state_t kt_state_ext;
extern const clap_plugin_preset_load_t kt_preset_ext;
char *kt_patch_write(const float *values, const kt_kit *kit, const char *name);
int kt_patch_read(const js *patch, const char *dir, float *values, kt_kit *kit);
/* a playing engine for a kit at `rate`: layers, notes, names, patterns and values */
prismo_kit *kt_build(const kt_kit *kit, const float *values, double rate, uint32_t max_frames);
void kt_kit_free(kt_kit *kit);
/* a fresh kit's names, notes and pattern lengths (no layers, no steps) */
void kt_kit_defaults(kt_kit *kit);
void kt_take_pending(kt_plugin *k);
void kt_empty_trash(kt_plugin *k);
/* gui.c */
pg_editor *kt_make_editor(void *plugin);
void kt_drain_gui(kt_plugin *k, const clap_output_events_t *out);
void kt_update_display(kt_plugin *k, uint32_t frames);

/* the factory kit an instance starts with */
bool kt_load_factory(kt_plugin *k, const char *name);

#endif
