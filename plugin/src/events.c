/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* events.c -- notes, note expressions, MIDI and parameter changes, from the host to the engine.
 *
 * CLAP note expressions map straight onto the engine's per-note controls: TUNING -> note bend,
 * PRESSURE -> pressure, BRIGHTNESS -> slide. Plain MIDI is read the MPE way: channel 1 is the
 * master channel (bend +-2 semitones for every voice, pressure and CC74 for every voice) and
 * channels 2-16 are member channels, each steering the notes that started on it (bend +-48). */
#include <string.h>

#include "internal.h"

#define MASTER_BEND 2.f
#define MEMBER_BEND 48.f

static void note_on(pc_plugin *pc, int key, int channel, int32_t note_id, double velocity) {
    if (key < 0 || key > 127) return;
    if (velocity <= 0) {
        prismo_note_off(pc->engine, key);
        return;
    }
    pc->note_ids[key] = note_id;
    pc->key_channel[key] = (int16_t)channel;
    prismo_note_on(pc->engine, key, (float)velocity);
}

static void note_off(pc_plugin *pc, int key) {
    if (key < 0) {
        prismo_all_notes_off(pc->engine);
        return;
    }
    if (key > 127) return;
    prismo_note_off(pc->engine, key);
    pc->note_ids[key] = -1;
}

/* the keys an expression is meant for: by key, else by note id, else every key */
static int expression_keys(const pc_plugin *pc, const clap_event_note_expression_t *e, int keys[128]) {
    if (e->key >= 0 && e->key <= 127) {
        keys[0] = e->key;
        return 1;
    }
    int n = 0;
    for (int k = 0; k < 128; k++)
        if (e->note_id < 0 || pc->note_ids[k] == e->note_id) keys[n++] = k;
    return n;
}

static void expression(pc_plugin *pc, const clap_event_note_expression_t *e) {
    int keys[128];
    bool every = e->key < 0 && e->note_id < 0;
    switch (e->expression_id) {
    case CLAP_NOTE_EXPRESSION_TUNING: {
        int n = expression_keys(pc, e, keys);
        for (int i = 0; i < n; i++) prismo_note_bend(pc->engine, keys[i], (float)e->value);
        break;
    }
    case CLAP_NOTE_EXPRESSION_PRESSURE:
    case CLAP_NOTE_EXPRESSION_BRIGHTNESS: {
        void (*fn)(prismo *, int, float) =
            e->expression_id == CLAP_NOTE_EXPRESSION_PRESSURE ? prismo_pressure : prismo_slide;
        if (every) {
            fn(pc->engine, -1, (float)e->value);
            break;
        }
        int n = expression_keys(pc, e, keys);
        for (int i = 0; i < n; i++) fn(pc->engine, keys[i], (float)e->value);
        break;
    }
    default:
        break; /* volume, pan, vibrato, expression: nothing in the engine takes them per note yet */
    }
}

/* a channel-wide control: the master channel steers every voice, a member channel its own notes */
static void channel_control(pc_plugin *pc, int channel, void (*fn)(prismo *, int, float), float v) {
    if (channel == 0) {
        fn(pc->engine, -1, v);
        return;
    }
    for (int k = 0; k < 128; k++)
        if (pc->key_channel[k] == channel) fn(pc->engine, k, v);
}

static void midi(pc_plugin *pc, const uint8_t d[3]) {
    int status = d[0] & 0xf0, ch = d[0] & 0x0f;
    switch (status) {
    case 0x90:
        note_on(pc, d[1] & 0x7f, ch, -1, (d[2] & 0x7f) / 127.0);
        break;
    case 0x80:
        note_off(pc, d[1] & 0x7f);
        break;
    case 0xa0: /* polyphonic aftertouch */
        prismo_pressure(pc->engine, d[1] & 0x7f, (d[2] & 0x7f) / 127.f);
        break;
    case 0xd0:
        channel_control(pc, ch, prismo_pressure, (d[1] & 0x7f) / 127.f);
        break;
    case 0xe0: {
        float b = (float)(((d[2] & 0x7f) << 7 | (d[1] & 0x7f)) - 8192) / 8192.f;
        if (ch == 0) {
            prismo_pitch_bend(pc->engine, b * MASTER_BEND);
        } else {
            for (int k = 0; k < 128; k++)
                if (pc->key_channel[k] == ch) prismo_note_bend(pc->engine, k, b * MEMBER_BEND);
        }
        break;
    }
    case 0xb0:
        if (d[1] == 74) channel_control(pc, ch, prismo_slide, (d[2] & 0x7f) / 127.f);
        else if (d[1] == 120 || d[1] == 123) prismo_all_notes_off(pc->engine);
        break;
    default:
        break;
    }
}

void pc_handle_event(pc_plugin *pc, const clap_event_header_t *ev) {
    if (ev->space_id != CLAP_CORE_EVENT_SPACE_ID) return;
    if (ev->type == CLAP_EVENT_PARAM_VALUE) {
        const clap_event_param_value_t *e = (const clap_event_param_value_t *)ev;
        int i = pc_param_index(pc, e->param_id);
        if (i >= 0) pc_param_set(pc, i, (float)e->value, false);
        return;
    }
    if (!pc->engine) return; /* notes need an engine; parameters don't */
    switch (ev->type) {
    case CLAP_EVENT_NOTE_ON: {
        const clap_event_note_t *e = (const clap_event_note_t *)ev;
        note_on(pc, e->key, e->channel, e->note_id, e->velocity);
        break;
    }
    case CLAP_EVENT_NOTE_OFF:
    case CLAP_EVENT_NOTE_CHOKE:
        note_off(pc, ((const clap_event_note_t *)ev)->key);
        break;
    case CLAP_EVENT_NOTE_EXPRESSION:
        expression(pc, (const clap_event_note_expression_t *)ev);
        break;
    case CLAP_EVENT_MIDI:
        midi(pc, ((const clap_event_midi_t *)ev)->data);
        break;
    default:
        break;
    }
}

/* A patch loaded on the main thread, taken in on the audio thread. */
void pc_take_pending(pc_plugin *pc) {
    if (!atomic_load_explicit(&pc->dirty, memory_order_acquire)) return;
    if (atomic_flag_test_and_set_explicit(&pc->lock, memory_order_acquire)) return; /* next block */
    memcpy(pc->values, pc->pending, sizeof(float) * (size_t)pc->count);
    atomic_store_explicit(&pc->dirty, false, memory_order_relaxed);
    atomic_flag_clear_explicit(&pc->lock, memory_order_release);
    if (pc->engine)
        for (int i = 0; i < pc->count; i++) prismo_set_now(pc->engine, i, pc->values[i]);
}
