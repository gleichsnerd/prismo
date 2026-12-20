/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* internal.h -- what the plugin's files share: the instance, and the pieces each file provides */
#ifndef PRISMO_CLAP_INTERNAL_H
#define PRISMO_CLAP_INTERNAL_H

#include <clap/clap.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>

#include "prismo_engine.h"

#define PC_ID "tech.normalvector.prismo"
#define PC_NAME "Prismo"
#define PC_VENDOR "Normal Vector"
#define PC_URL "https://github.com/gleichsnerd/prismo"
#define PC_VERSION "0.1.0"

/* One instance of the plugin.
 *
 * The parameters live in `values` (the plugin's own copy, so they exist before the host activates
 * us and the engine is made). The audio thread owns the engine. A state load on the main thread
 * writes `pending` under `lock` and raises `dirty`; the next process (or flush) takes it in. */
typedef struct pc_plugin {
    clap_plugin_t plugin;
    const clap_host_t *host;
    const clap_host_params_t *host_params;
    const clap_host_state_t *host_state;

    prismo *engine;  /* made at activate, freed at deactivate */
    double rate;
    uint32_t max_frames;
    float *scratch;  /* 2 x max_frames, interleaved, for one render */

    int count;       /* prismo_param_count() */
    uint32_t *ids;   /* each parameter's CLAP id, by engine index */
    float *values;   /* the current value of every parameter, by engine index */
    float *pending;  /* a whole set of values waiting for the audio thread */
    atomic_flag lock;
    atomic_bool dirty;

    double tempo;    /* the last tempo given to the engine */
    /* which CLAP note id / key / channel sounds which engine key, for note expressions */
    int32_t note_ids[128];
    int16_t key_channel[128];
} pc_plugin;

/* params.c */
uint32_t pc_param_id(int index);                 /* a parameter's stable CLAP id */
int pc_param_index(const pc_plugin *pc, clap_id id); /* the engine index for a CLAP id, or -1 */
void pc_param_set(pc_plugin *pc, int index, float value, bool now);
extern const clap_plugin_params_t pc_params_ext;

/* events.c */
void pc_handle_event(pc_plugin *pc, const clap_event_header_t *ev);
void pc_take_pending(pc_plugin *pc);

/* state.c */
extern const clap_plugin_state_t pc_state_ext;
/* The parameters as a patch (JSON, docs/patch-format.md): a malloc'd string. */
char *pc_patch_write(const pc_plugin *pc, const char *name);
/* Read a patch's values into `out` (defaults for anything it leaves out): 0, or -1 if it isn't one. */
int pc_patch_read(const char *json, size_t len, float *out, int count);

#endif
