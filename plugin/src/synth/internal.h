/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* internal.h -- the synth plugin's instance, and what its files share */
#ifndef PRISMO_SYNTH_INTERNAL_H
#define PRISMO_SYNTH_INTERNAL_H

#include <clap/clap.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>

#include "../plugins.h"
#include "../util/audio.h"
#include "../util/json.h"
#include "../util/ring.h"
#include "../gui/gui.h"
#include "prismo_engine.h"

/* The parameters are the engine's, then one per oscillator choosing its wavetable. */
#define SY_TABLE_PARAMS PRISMO_OSCS
enum { SY_TABLE_BUILTIN = 0 }; /* then the factory tables in name order, then SY_TABLE_PATCH */

/* The sound data a patch brings with it: a wavetable of its own and a sample, per oscillator.
 * One set plays; a loaded patch makes a new set, handed to the audio thread whole. */
typedef struct sy_sources {
    pu_audio table[PRISMO_OSCS];  /* mono, `cycle` long frames; data NULL if none */
    pu_audio sample[PRISMO_OSCS]; /* mono or stereo; data NULL if none */
    float root[PRISMO_OSCS];      /* the sample's pitch, as a MIDI note */
} sy_sources;

/* One instance.
 *
 * The parameters live in `values` (the plugin's own copy, so they exist before the host
 * activates us and the engine is made); `mods` are the host's modulation offsets on top. The
 * audio thread owns the engine. A loaded patch arrives as `pending` values and `pending_src`,
 * written under `lock` on the main thread with `dirty` raised; the next process (or flush)
 * takes them in. What it replaces goes to `trash`, freed back on the main thread. */
typedef struct sy_plugin {
    clap_plugin_t plugin;
    pg_gui *gui;      /* second, as pg_plugin_head says */
    pg_gui gui_store;
    pu_ring *from_gui; /* the editor's changes and notes, for the audio thread */
    sy_display disp;   /* what the editor shows, written by the audio thread under `lock` */
    uint32_t disp_frames;
    float block_peak;  /* the loudest sample of this block */
    int preset;        /* the factory patch loaded last (-1: none) */
    char name[64];     /* the patch's name (main thread) */
    const clap_host_t *host;
    const clap_host_params_t *host_params;
    const clap_host_preset_load_t *host_preset;

    prismo *engine;
    double rate;
    uint32_t max_frames;
    float *scratch;   /* 2 x max_frames, interleaved, for one render */
    bool processing;

    int engine_count; /* prismo_param_count() */
    int count;        /* engine_count + SY_TABLE_PARAMS */
    uint32_t *ids;    /* each parameter's CLAP id, by index */
    float *values, *mods, *pending;
    float *shown;     /* what the main thread sees of `values`: copied over under `lock` */
    bool changed;     /* `values` moved since they were last shown */
    sy_sources *src, *pending_src, *trash;
    bool tables_dirty[PRISMO_OSCS]; /* a table choice changed: load it on the audio thread */
    atomic_flag lock;
    atomic_bool dirty;

    double tempo;
    int32_t note_ids[128];
    int16_t key_channel[128], key_port[128];
    bool started[128];               /* a note began on this key and hasn't ended (NOTE_END) */
    const clap_output_events_t *out; /* during process: where NOTE_END goes */
    uint32_t out_time;
} sy_plugin;

static inline void sy_lock(sy_plugin *s) {
    while (atomic_flag_test_and_set_explicit(&s->lock, memory_order_acquire)) {
    }
}
static inline bool sy_try_lock(sy_plugin *s) { return !atomic_flag_test_and_set_explicit(&s->lock, memory_order_acquire); }
static inline void sy_unlock(sy_plugin *s) { atomic_flag_clear_explicit(&s->lock, memory_order_release); }

/* params.c */
/* audio thread: let the main thread see the values as they are now (if it isn't looking) */
void sy_publish(sy_plugin *s);
uint32_t sy_hash_id(const char *id);
int sy_param_index(const sy_plugin *s, clap_id id);
void sy_param_set(sy_plugin *s, int index, float value, bool now);
void sy_param_mod(sy_plugin *s, int index, float amount);
/* parameter `index`'s id, label, range and flags, the engine's or the plugin's own */
bool sy_param_describe(int index, const char **id, const char **label, float *min, float *max, float *def,
                       bool *stepped);
int sy_table_choices(void); /* BUILT-IN + factory tables + PATCH */
const char *sy_table_choice_name(int choice);
extern const clap_plugin_params_t sy_params_ext;

/* events.c */
void sy_handle_event(sy_plugin *s, const clap_event_header_t *ev);
void sy_take_pending(sy_plugin *s);
void sy_note_ended(sy_plugin *s, int key);
/* after a render: end every key that no longer sounds */
void sy_notes_ending(sy_plugin *s);
void sy_apply_tables(sy_plugin *s, bool later);
void sy_apply_samples(sy_plugin *s);

/* state.c */
extern const clap_plugin_state_t sy_state_ext;
extern const clap_plugin_preset_load_t sy_preset_ext;
/* the instance as a patch (JSON, docs/patch-format.md): a malloc'd string */
char *sy_patch_write(const float *values, const sy_sources *src, int engine_count, const char *name);
/* Read a patch into values (every parameter, defaults for what it leaves out) and sources.
 * Relative WAV paths are found under `dir` (NULL: none). 0, or -1 if it isn't a synth patch. */
int sy_patch_read(const js *patch, const char *dir, float *values, int count, sy_sources *src);
/* Hand a read patch to the instance: now if nothing plays, else at the next process. */
void sy_patch_hand_over(sy_plugin *s, float *values, sy_sources *src);
void sy_sources_free(sy_sources *src);
/* main thread: free the sources the audio thread let go of */
void sy_empty_trash(sy_plugin *s);

/* gui.c */
pg_editor *sy_make_editor(void *plugin);
/* the audio thread: take the editor's messages (out: where the host hears about them) */
void sy_drain_gui(sy_plugin *s, const clap_output_events_t *out);
/* the audio thread: refresh what the editor shows, now and then */
void sy_update_display(sy_plugin *s, float peak, uint32_t frames);
/* load a factory patch by number (main thread) */
bool sy_load_factory(sy_plugin *s, int n);

/* factory wavetables, decoded once: mono, `cycle` long frames */
const pu_audio *sy_factory_table(int n);

#endif
