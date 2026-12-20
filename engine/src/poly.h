/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* poly.h -- notes onto voices: which voice a new note gets (stealing the quietest released or the
 * oldest held), the amp envelope, GLIDE, pitch bend, per-note bend and tuning, and the PLAY MODEs.
 * The engine keeps a pe_poly, hands it each event with poly_event (which says which voice a new
 * note got, so the engine can set that voice up), and while rendering asks poly_note for the
 * pitch a voice plays and poly_voice_adsr for its level.
 *
 * POLY_PARAMS goes last in the parameter table: LEVEL, the four envelope controls, GLIDE and
 * PLAY MODE, in that order.
 *
 * PLAY MODE: POLY (eight voices); MONO (one voice, the last key held wins, and letting go goes
 * back to the key still held, each note a new attack); LEGATO (as MONO, but a key pressed while
 * another is held only moves the pitch, gliding if GLIDE is set, and the envelope carries on).
 */
#ifndef PRISMO_POLY_H
#define PRISMO_POLY_H

#include <math.h>
#include <stdint.h>
#include <string.h>

/* Things that happen at a moment rather than continuously. `note` names the voice as well as
 * its pitch, so a note-off and any per-note change find the note they belong to. */
enum {
    EV_NOTE_ON = 1,   /* value: velocity, 0..1 */
    EV_NOTE_OFF = 2,  /* value: release velocity, 0..1 */
    EV_ALL_OFF = 3,   /* release everything */
    EV_BEND = 4,      /* value: semitones, every voice */
    EV_PRESSURE = 5,  /* value: 0..1; note < 0: every voice */
    EV_NOTE_BEND = 6, /* value: semitones for the voice playing `note` only (MPE), on top of BEND */
    EV_TUNE = 7,      /* value: how far `note` sits from equal temperament, in semitones; note < 0
                       * puts every key back */
    EV_SLIDE = 8,     /* value: 0..1, the third MPE dimension (CC74) for `note` */
    EV_POLYPHONY = 9, /* value: how many voices may sound (0: all); voices past it are let go */
    EV_NOTE_MOD = 10  /* value: an offset for parameter `param` on the voice playing `note` (note < 0:
                       * every voice), in the parameter's own units */
};
typedef struct pe_event {
    int type;
    int note;
    float value;
    int param;
} pe_event;

/* The four envelope controls, in this order, with these ids. Put them in a
 * parameter list and pass their values to adsr_set. Arguments
 * are the defaults: attack, decay and release in ms, sustain 0..1. */
#define POLY_ENV_PARAMS(a, d, s, r)                                              \
    {"env_attack", "ATTACK", "ms", 0.5f, 5000.f, (a), PRISMO_PARAM_LOG},           \
    {"env_decay", "DECAY", "ms", 5.f, 10000.f, (d), PRISMO_PARAM_LOG},             \
    {"env_sustain", "SUSTAIN", "", 0.f, 1.f, (s), 0},                          \
    {"env_release", "RELEASE", "ms", 5.f, 10000.f, (r), PRISMO_PARAM_LOG}

enum { ENV_IDLE = 0, ENV_ATTACK, ENV_DECAY, ENV_RELEASE };

typedef struct poly_voice {
    int note;      /* the note this voice is playing or last played */
    int gate;      /* 1 while the note is held */
    int stage;     /* ENV_* */
    float vel;     /* 0..1 */
    float env;     /* envelope level 0..1 */
    uint32_t born; /* allocation order, for stealing the oldest */
} poly_voice;

/* Per-sample envelope constants, from the four controls. */
typedef struct adsr {
    float attack_step; /* added per sample: a straight rise */
    float decay_mul;   /* distance to sustain shrinks by this per sample */
    float sustain;
    float release_mul; /* level shrinks by this per sample */
} adsr;

static inline int poly_voice_idle(const poly_voice *v) { return v->stage == ENV_IDLE; }

/* Frames for a time in ms, never less than one. */
static inline float ms_frames(float ms, float sample_rate) {
    float f = ms * 0.001f * sample_rate;
    return f < 1.f ? 1.f : f;
}

/* Decay and release are exponential and reach -60 dB of their distance in
 * the time given, which is how long they sound to the ear. */
static inline void adsr_set(adsr *a, float attack_ms, float decay_ms, float sustain, float release_ms,
                               float sample_rate) {
    a->attack_step = 1.f / ms_frames(attack_ms, sample_rate);
    a->decay_mul = expf(-6.9078f / ms_frames(decay_ms, sample_rate));
    a->sustain = sustain < 0.f ? 0.f : (sustain > 1.f ? 1.f : sustain);
    a->release_mul = expf(-6.9078f / ms_frames(release_ms, sample_rate));
}

/* Advance one sample and return the level. A retriggered voice attacks
 * from wherever it is, so it never clicks. The attack always runs to the
 * top, even if the note has already been let go: a quick tap still sounds. */
static inline float poly_voice_adsr(poly_voice *v, const adsr *a) {
    switch (v->stage) {
    case ENV_ATTACK:
        v->env += a->attack_step;
        if (v->env >= 1.f) {
            v->env = 1.f;
            v->stage = v->gate ? ENV_DECAY : ENV_RELEASE;
        }
        break;
    case ENV_DECAY:
        v->env = a->sustain + (v->env - a->sustain) * a->decay_mul;
        break;
    case ENV_RELEASE:
        v->env *= a->release_mul;
        if (v->env < 1e-4f) {
            v->env = 0.f;
            v->stage = ENV_IDLE;
        }
        break;
    default: v->env = 0.f; break;
    }
    return v->env;
}

/* Start `note` and return the index of the voice it was given. Preference:
 * a voice already on that note, an idle voice, the quietest released voice,
 * and finally the oldest held voice. `fresh` (may be NULL) is set to 1 when
 * the voice was idle, so the caller can reset its phase without a click. */
static inline int poly_voice_on(poly_voice *v, int n, uint32_t *clock, int note, float vel, int *fresh) {
    int pick = -1, idle = -1, released = -1, oldest = -1, lo = -1, hi = -1, held = 0;
    for (int i = 0; i < n; i++) {
        if (v[i].note == note && !poly_voice_idle(&v[i])) {
            pick = i;
            break;
        }
        if (poly_voice_idle(&v[i])) {
            if (idle < 0) idle = i;
        } else if (!v[i].gate) {
            if (released < 0 || v[i].env < v[released].env) released = i;
        } else {
            held++;
            if (lo < 0 || v[i].note < v[lo].note) lo = i;
            if (hi < 0 || v[i].note > v[hi].note) hi = i;
        }
    }
    if (pick < 0 && idle < 0 && released < 0) {
        /* every voice held: take the oldest, sparing the lowest and highest
         * notes (the bass and the tune) when there are others to take */
        for (int i = 0; i < n; i++) {
            if (held > 2 && (i == lo || i == hi)) continue;
            if (oldest < 0 || v[i].born < v[oldest].born) oldest = i;
        }
    }
    if (fresh) *fresh = pick < 0 && idle >= 0;
    if (pick < 0) pick = idle >= 0 ? idle : (released >= 0 ? released : (oldest >= 0 ? oldest : 0));
    v[pick].note = note;
    v[pick].gate = 1;
    v[pick].stage = ENV_ATTACK;
    v[pick].vel = vel;
    v[pick].born = ++*clock;
    return pick;
}

static inline void poly_voice_release(poly_voice *v) {
    if (v->gate) {
        v->gate = 0;
        if (v->stage == ENV_DECAY) v->stage = ENV_RELEASE; /* an attack finishes first */
    }
}

static inline void poly_voice_off(poly_voice *v, int n, int note) {
    for (int i = 0; i < n; i++)
        if (v[i].note == note) poly_voice_release(&v[i]);
}

static inline void poly_voice_all_off(poly_voice *v, int n) {
    for (int i = 0; i < n; i++) poly_voice_release(&v[i]);
}

/* How many of an engine's n voices it may use now. */
static inline int poly_voices_allowed(int limit, int n) { return limit > 0 && limit < n ? limit : n; }

/* GLIDE (portamento): a new note's pitch slides from the note played before
 * it, reaching it (to -60 dB of the distance) in the time given. Put
 * GLIDE_PARAM in the controls, keep a poly_glide per voice and the
 * last note played, start each note with poly_glide_start and read its pitch
 * with poly_glide_step once per process call. */
#define GLIDE_PARAM {"glide", "GLIDE", "ms", 0.f, 2000.f, 0.f, 0}

typedef struct poly_glide {
    float now; /* the pitch sounding, as a fractional note */
} poly_glide;

static inline void poly_glide_start(poly_glide *g, float last_note, int note, float ms) {
    g->now = (ms > 0.f && last_note >= 0.f) ? last_note : (float)note;
}

static inline float poly_glide_step(poly_glide *g, int note, float ms, int frames, float sample_rate) {
    if (ms <= 0.f) {
        g->now = (float)note;
    } else {
        float k = 1.f - expf(-6.9078f * (float)frames / (ms * 0.001f * sample_rate));
        g->now += ((float)note - g->now) * k;
    }
    return g->now;
}

#define POLY_VOICES 8

#define POLY_PARAMS(a, d, s, r)                                             \
    {"level", "LEVEL", "", 0.f, 1.f, 0.7f, 0},                                 \
    POLY_ENV_PARAMS(a, d, s, r),                                                 \
    GLIDE_PARAM,                                                            \
    {"play_mode", "PLAY MODE", "POLY|MONO|LEGATO", 0.f, 2.f, 0.f, PRISMO_PARAM_STEPPED}
#define POLY_COUNT 7 /* how many controls POLY_PARAMS adds */
#define POLY_HELD 16 /* keys MONO and LEGATO remember, to go back to */
enum { PLAY_POLY, PLAY_MONO, PLAY_LEGATO };

typedef struct pe_poly {
    poly_voice v[POLY_VOICES];
    poly_glide glide[POLY_VOICES];
    uint32_t clock;
    float bend, last_note, sr;
    float vbend[POLY_VOICES]; /* NOTE_BEND: each voice's own bend (MPE) */
    float tune[128];             /* TUNE: each key's offset from equal temperament */
    int limit;                   /* POLYPHONY: voices it may use; 0 = all */
    int held[POLY_HELD]; /* MONO and LEGATO: keys down, oldest first */
    float held_vel[POLY_HELD];
    int nheld;
} pe_poly;

static inline void poly_init(pe_poly *p, float sr) {
    memset(p, 0, sizeof(*p));
    p->sr = sr;
    p->last_note = -1.f;
}

/* Silence everything; the tuning stays. */
static inline void poly_reset(pe_poly *p) {
    float tune[128];
    int limit = p->limit;
    memcpy(tune, p->tune, sizeof(tune));
    poly_init(p, p->sr);
    memcpy(p->tune, tune, sizeof(tune));
    p->limit = limit;
}

/* The events every mode handles the same way: tuning and per-note bend. */
static inline int poly_expression(pe_poly *p, const pe_event *ev) {
    if (ev->type == EV_TUNE) {
        if (ev->note < 0) memset(p->tune, 0, sizeof(p->tune));
        else if (ev->note < 128) p->tune[ev->note] = ev->value;
        return 1;
    }
    if (ev->type == EV_POLYPHONY) {
        p->limit = ev->value > 0.f ? (int)(ev->value + 0.5f) : 0;
        for (int i = poly_voices_allowed(p->limit, POLY_VOICES); i < POLY_VOICES; i++)
            poly_voice_release(&p->v[i]);
        return 1;
    }
    if (ev->type == EV_NOTE_BEND) {
        for (int i = 0; i < POLY_VOICES; i++)
            if (p->v[i].note == ev->note && p->v[i].gate) p->vbend[i] = ev->value;
        return 1;
    }
    return 0;
}

static inline void poly_unhold(pe_poly *p, int note) {
    int k = 0;
    for (int j = 0; j < p->nheld; j++)
        if (p->held[j] != note) {
            p->held[k] = p->held[j];
            p->held_vel[k++] = p->held_vel[j];
        }
    p->nheld = k;
}

/* MONO and LEGATO: voice 0 plays `note`; `attack` restarts its envelope. */
static inline int poly_mono(pe_poly *p, int note, float vel, float glide_ms, int attack, int *fresh) {
    poly_voice *v = &p->v[0];
    if (fresh) *fresh = poly_voice_idle(v);
    poly_glide_start(&p->glide[0], poly_voice_idle(v) ? p->last_note : (float)v->note, note, glide_ms);
    v->note = note;
    v->gate = 1;
    p->vbend[0] = 0.f;
    if (attack || poly_voice_idle(v)) {
        v->stage = ENV_ATTACK;
        v->vel = vel;
    }
    v->born = ++p->clock;
    p->last_note = (float)note;
    return 0;
}

/* Returns the voice a note-on was given (`fresh` set when it had been
 * silent), or -1 for other events. `glide_ms` is the GLIDE control and
 * `mode` PLAY MODE. In MONO and LEGATO a note-off that hands back to a key
 * still held also returns voice 0. */
static inline int poly_event(pe_poly *p, const pe_event *ev, float glide_ms, int mode, int *fresh) {
    if (poly_expression(p, ev)) return -1;
    if (mode != PLAY_POLY) {
        switch (ev->type) {
        case EV_NOTE_ON: {
            int was = p->nheld > 0 && p->v[0].gate;
            poly_unhold(p, ev->note);
            if (p->nheld == POLY_HELD) poly_unhold(p, p->held[0]);
            p->held[p->nheld] = ev->note;
            p->held_vel[p->nheld++] = ev->value;
            return poly_mono(p, ev->note, ev->value, glide_ms, !(mode == PLAY_LEGATO && was), fresh);
        }
        case EV_NOTE_OFF:
            poly_unhold(p, ev->note);
            if (ev->note != p->v[0].note || !p->v[0].gate) return -1;
            if (p->nheld > 0) /* back to the key still held */
                return poly_mono(p, p->held[p->nheld - 1], p->held_vel[p->nheld - 1], glide_ms,
                                    mode == PLAY_MONO, fresh);
            poly_voice_release(&p->v[0]);
            return -1;
        case EV_ALL_OFF: p->nheld = 0; break;
        default: break;
        }
    }
    int i;
    switch (ev->type) {
    case EV_NOTE_ON:
        i = poly_voice_on(p->v, poly_voices_allowed(p->limit, POLY_VOICES), &p->clock, ev->note, ev->value, fresh);
        p->vbend[i] = 0.f;
        poly_glide_start(&p->glide[i], p->last_note, ev->note, glide_ms);
        p->last_note = (float)ev->note;
        return i;
    case EV_NOTE_OFF: poly_voice_off(p->v, POLY_VOICES, ev->note); break;
    case EV_ALL_OFF: poly_voice_all_off(p->v, POLY_VOICES); break;
    case EV_BEND: p->bend = ev->value; break;
    default: break;
    }
    return -1;
}

/* The note a voice plays this call: glide, the tuning, bend and the
 * voice's own bend included. */
static inline float poly_note(pe_poly *p, int i, float glide_ms, int frames) {
    return poly_glide_step(&p->glide[i], p->v[i].note, glide_ms, frames, p->sr) + p->tune[p->v[i].note & 127] +
           p->bend + p->vbend[i];
}

/* The amp envelope's per-sample constants, LEVEL, GLIDE and PLAY MODE: POLY_PARAMS sits last. */
#define POLY_ENV(m, env)                                                                                  \
    adsr env;                                                                                             \
    adsr_set(&env, (m)->p[P_COUNT - 6], (m)->p[P_COUNT - 5], (m)->p[P_COUNT - 4], (m)->p[P_COUNT - 3],    \
             (m)->sr)
#define POLY_LEVEL(m) ((m)->p[P_COUNT - 7])
#define POLY_GLIDE(m) ((m)->p[P_COUNT - 2])
#define POLY_MODE(m) ((int)((m)->p[P_COUNT - 1] + 0.5f))

#endif
