/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* events.c -- notes, note expressions, MIDI and parameter changes, from the host to the engine.
 *
 * CLAP note expressions map straight onto the engine's per-note controls: TUNING -> note bend,
 * PRESSURE -> pressure, BRIGHTNESS -> slide. Plain MIDI is read the MPE way: channel 1 is the
 * master channel (bend +-2 semitones for every voice, pressure and CC74 for every voice) and
 * channels 2-16 are member channels, each steering the notes that started on it (bend +-48). */
#include <stdlib.h>
#include <string.h>

#include "internal.h"

#define MASTER_BEND 2.f
#define MEMBER_BEND 48.f

static void note_on(sy_plugin *s, int key, int channel, int16_t port, int32_t note_id, double velocity) {
    if (key < 0 || key > 127) return;
    if (velocity <= 0) {
        prismo_note_off(s->engine, key);
        return;
    }
    if (s->started[key] && s->note_ids[key] != note_id) sy_note_ended(s, key); /* the key retriggered */
    s->note_ids[key] = note_id;
    s->key_channel[key] = (int16_t)channel;
    s->key_port[key] = port;
    s->started[key] = true;
    prismo_note_on(s->engine, key, (float)velocity);
}

static void note_off(sy_plugin *s, int key) {
    if (key < 0) {
        prismo_all_notes_off(s->engine);
        return;
    }
    if (key > 127) return;
    prismo_note_off(s->engine, key); /* its id is kept until the note ends: it can still be modulated */
}

/* a key whose voice has died away (or been taken for another note): tell the host it's over,
 * which closes its modulation lanes */
void sy_note_ended(sy_plugin *s, int key) {
    if (!s->started[key]) return;
    s->started[key] = false;
    if (s->out) {
        clap_event_note_t e = {{sizeof e, s->out_time, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_NOTE_END, 0},
                               s->note_ids[key], s->key_port[key], s->key_channel[key], (int16_t)key, 0.0};
        s->out->try_push(s->out, &e.header);
    }
    s->note_ids[key] = -1;
}

void sy_notes_ending(sy_plugin *s) {
    for (int k = 0; k < 128; k++)
        if (s->started[k] && !prismo_note_sounding(s->engine, k)) sy_note_ended(s, k);
}

/* the keys an expression is meant for: by key, else by note id, else every key */
static int expression_keys(const sy_plugin *s, const clap_event_note_expression_t *e, int keys[128]) {
    if (e->key >= 0 && e->key <= 127) {
        keys[0] = e->key;
        return 1;
    }
    int n = 0;
    for (int k = 0; k < 128; k++)
        if (e->note_id < 0 || s->note_ids[k] == e->note_id) keys[n++] = k;
    return n;
}

static void expression(sy_plugin *s, const clap_event_note_expression_t *e) {
    int keys[128];
    bool every = e->key < 0 && e->note_id < 0;
    switch (e->expression_id) {
    case CLAP_NOTE_EXPRESSION_TUNING: {
        int n = expression_keys(s, e, keys);
        for (int i = 0; i < n; i++) prismo_note_bend(s->engine, keys[i], (float)e->value);
        break;
    }
    case CLAP_NOTE_EXPRESSION_PRESSURE:
    case CLAP_NOTE_EXPRESSION_BRIGHTNESS: {
        void (*fn)(prismo *, int, float) =
            e->expression_id == CLAP_NOTE_EXPRESSION_PRESSURE ? prismo_pressure : prismo_slide;
        if (every) {
            fn(s->engine, -1, (float)e->value);
            break;
        }
        int n = expression_keys(s, e, keys);
        for (int i = 0; i < n; i++) fn(s->engine, keys[i], (float)e->value);
        break;
    }
    default:
        break; /* volume, pan, vibrato, expression: nothing in the engine takes them per note yet */
    }
}

/* a channel-wide control: the master channel steers every voice, a member channel its own notes */
static void channel_control(sy_plugin *s, int channel, void (*fn)(prismo *, int, float), float v) {
    if (channel == 0) {
        fn(s->engine, -1, v);
        return;
    }
    for (int k = 0; k < 128; k++)
        if (s->key_channel[k] == channel) fn(s->engine, k, v);
}

static void midi(sy_plugin *s, const uint8_t d[3]) {
    int status = d[0] & 0xf0, ch = d[0] & 0x0f;
    switch (status) {
    case 0x90:
        note_on(s, d[1] & 0x7f, ch, 0, -1, (d[2] & 0x7f) / 127.0);
        break;
    case 0x80:
        note_off(s, d[1] & 0x7f);
        break;
    case 0xa0: /* polyphonic aftertouch */
        prismo_pressure(s->engine, d[1] & 0x7f, (d[2] & 0x7f) / 127.f);
        break;
    case 0xd0:
        channel_control(s, ch, prismo_pressure, (d[1] & 0x7f) / 127.f);
        break;
    case 0xe0: {
        float b = (float)(((d[2] & 0x7f) << 7 | (d[1] & 0x7f)) - 8192) / 8192.f;
        if (ch == 0) {
            prismo_pitch_bend(s->engine, b * MASTER_BEND);
        } else {
            for (int k = 0; k < 128; k++)
                if (s->key_channel[k] == ch) prismo_note_bend(s->engine, k, b * MEMBER_BEND);
        }
        break;
    }
    case 0xb0:
        if (d[1] == 74) channel_control(s, ch, prismo_slide, (d[2] & 0x7f) / 127.f);
        else if (d[1] == 120 || d[1] == 123) prismo_all_notes_off(s->engine);
        break;
    default:
        break;
    }
}

void sy_handle_event(sy_plugin *s, const clap_event_header_t *ev) {
    if (ev->space_id != CLAP_CORE_EVENT_SPACE_ID) return;
    if (ev->type == CLAP_EVENT_PARAM_VALUE) {
        const clap_event_param_value_t *e = (const clap_event_param_value_t *)ev;
        sy_param_set(s, sy_param_index(s, e->param_id), (float)e->value, false);
        return;
    }
    if (ev->type == CLAP_EVENT_PARAM_MOD) {
        /* the host's modulation: one offset per parameter, on top of its value (the engine's
         * own matrix is where per-voice modulation lives) */
        const clap_event_param_mod_t *e = (const clap_event_param_mod_t *)ev;
        int i = sy_param_index(s, e->param_id);
        if (e->note_id < 0 && e->key < 0) {
            sy_param_mod(s, i, (float)e->amount);
        } else if (s->engine && i >= 0 && i < s->engine_count) { /* polyphonic: one note's voice */
            for (int k = 0; k < 128; k++)
                if (s->started[k] && (e->key < 0 || e->key == k) && (e->note_id < 0 || e->note_id == s->note_ids[k]))
                    prismo_note_mod(s->engine, k, i, (float)e->amount);
        }
        return;
    }
    if (!s->engine) return; /* notes need an engine; parameters don't */
    switch (ev->type) {
    case CLAP_EVENT_NOTE_ON: {
        const clap_event_note_t *e = (const clap_event_note_t *)ev;
        note_on(s, e->key, e->channel, e->port_index, e->note_id, e->velocity);
        break;
    }
    case CLAP_EVENT_NOTE_OFF:
    case CLAP_EVENT_NOTE_CHOKE:
        note_off(s, ((const clap_event_note_t *)ev)->key);
        break;
    case CLAP_EVENT_NOTE_EXPRESSION:
        expression(s, (const clap_event_note_expression_t *)ev);
        break;
    case CLAP_EVENT_MIDI:
        midi(s, ((const clap_event_midi_t *)ev)->data);
        break;
    default:
        break;
    }
}

/* ---- sound data ---------------------------------------------------------------------------- */

/* Each oscillator's table as its choice says. `later`: build it on a thread of its own while the
 * old table plays (on the audio thread); else build it now (activate, main thread). */
void sy_apply_tables(sy_plugin *s, bool later) {
    for (int w = 0; w < PRISMO_OSCS; w++) {
        if (!s->tables_dirty[w]) continue;
        s->tables_dirty[w] = false;
        int c = (int)s->values[s->engine_count + w];
        const pu_audio *t = NULL;
        if (c > 0 && c <= sy_table_choices() - 2) t = sy_factory_table(c - 1);
        else if (c == sy_table_choices() - 1 && s->src) t = s->src->table[w].data ? &s->src->table[w] : NULL;
        if (!t) {
            prismo_builtin_wavetable(s->engine, w);
            continue;
        }
        int (*load)(prismo *, int, const float *, int, int) = later ? prismo_load_wavetable_later : prismo_load_wavetable;
        if (load(s->engine, w, t->data, t->cycle, t->frames / t->cycle) != 0) prismo_builtin_wavetable(s->engine, w);
    }
}

void sy_apply_samples(sy_plugin *s) {
    for (int w = 0; w < PRISMO_OSCS && s->src; w++) {
        const pu_audio *a = &s->src->sample[w];
        if (a->data) prismo_load_sample_simple(s->engine, w, a->data, a->frames, a->channels, a->rate, s->src->root[w]);
    }
}

/* A patch loaded on the main thread, taken in on the audio thread. */
void sy_take_pending(sy_plugin *s) {
    if (!atomic_load_explicit(&s->dirty, memory_order_acquire)) return;
    if (atomic_flag_test_and_set_explicit(&s->lock, memory_order_acquire)) return; /* next block */
    memcpy(s->values, s->pending, sizeof(float) * (size_t)s->count);
    memcpy(s->shown, s->pending, sizeof(float) * (size_t)s->count);
    s->changed = false;
    bool new_src = s->pending_src != NULL;
    if (new_src) {
        if (!s->trash) { /* the old set goes back to the main thread to be freed */
            s->trash = s->src;
            s->src = s->pending_src;
            s->pending_src = NULL;
            s->host->request_callback(s->host); /* on_main_thread frees the trash */
        } else {
            new_src = false; /* the last one isn't freed yet: take it next block */
        }
    }
    atomic_store_explicit(&s->dirty, s->pending_src != NULL, memory_order_relaxed);
    atomic_flag_clear_explicit(&s->lock, memory_order_release);
    for (int w = 0; w < PRISMO_OSCS; w++) s->tables_dirty[w] = true;
    if (!s->engine) return;
    for (int i = 0; i < s->engine_count; i++) {
        s->mods[i] = 0;
        prismo_set_now(s->engine, i, s->values[i]);
    }
    if (new_src) sy_apply_samples(s); /* copies the audio: a patch load is allowed to cost */
    sy_apply_tables(s, s->processing);
}
