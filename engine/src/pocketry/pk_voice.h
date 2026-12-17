/* pk_voice.h -- helpers for modules that play notes.
 *
 * A module keeps an array of pk_voice next to whatever else it stores per
 * voice (phases, filters ...), using the same index for both. The helpers
 * decide which voice a new note gets and run the shared ADSR envelope.
 * Header-only; include it after pocketry.h.
 *
 * The envelope is shared in two senses: every engine runs the same code,
 * and every engine names its controls the same way (PK_ENV_PARAMS), so the
 * app shows one envelope page for any of them.
 */
#ifndef PK_VOICE_H
#define PK_VOICE_H

#include <math.h>
#include <string.h>
#include <stdint.h>

/* The four envelope controls, in this order, with these ids. Put them in a
 * module's parameter list and pass their values to pk_adsr_set. Arguments
 * are the defaults: attack, decay and release in ms, sustain 0..1. */
#define PK_ENV_PARAMS(a, d, s, r)                                              \
    {"env_attack", "ATTACK", "ms", 0.5f, 5000.f, (a), PK_PARAM_LOG},           \
    {"env_decay", "DECAY", "ms", 5.f, 10000.f, (d), PK_PARAM_LOG},             \
    {"env_sustain", "SUSTAIN", "", 0.f, 1.f, (s), 0},                          \
    {"env_release", "RELEASE", "ms", 5.f, 10000.f, (r), PK_PARAM_LOG}

enum { PK_ENV_IDLE = 0, PK_ENV_ATTACK, PK_ENV_DECAY, PK_ENV_RELEASE };

typedef struct pk_voice {
    int note;      /* the note this voice is playing or last played */
    int gate;      /* 1 while the note is held */
    int stage;     /* PK_ENV_* */
    float vel;     /* 0..1 */
    float env;     /* envelope level 0..1 */
    uint32_t born; /* allocation order, for stealing the oldest */
} pk_voice;

/* Per-sample envelope constants, from the four controls. */
typedef struct pk_adsr {
    float attack_step; /* added per sample: a straight rise */
    float decay_mul;   /* distance to sustain shrinks by this per sample */
    float sustain;
    float release_mul; /* level shrinks by this per sample */
} pk_adsr;

static inline int pk_voice_idle(const pk_voice *v) { return v->stage == PK_ENV_IDLE; }

/* Frames for a time in ms, never less than one. */
static inline float pk_frames(float ms, float sample_rate) {
    float f = ms * 0.001f * sample_rate;
    return f < 1.f ? 1.f : f;
}

/* Decay and release are exponential and reach -60 dB of their distance in
 * the time given, which is how long they sound to the ear. */
static inline void pk_adsr_set(pk_adsr *a, float attack_ms, float decay_ms, float sustain, float release_ms,
                               float sample_rate) {
    a->attack_step = 1.f / pk_frames(attack_ms, sample_rate);
    a->decay_mul = expf(-6.9078f / pk_frames(decay_ms, sample_rate));
    a->sustain = sustain < 0.f ? 0.f : (sustain > 1.f ? 1.f : sustain);
    a->release_mul = expf(-6.9078f / pk_frames(release_ms, sample_rate));
}

/* Advance one sample and return the level. A retriggered voice attacks
 * from wherever it is, so it never clicks. The attack always runs to the
 * top, even if the note has already been let go: a quick tap still sounds. */
static inline float pk_voice_adsr(pk_voice *v, const pk_adsr *a) {
    switch (v->stage) {
    case PK_ENV_ATTACK:
        v->env += a->attack_step;
        if (v->env >= 1.f) {
            v->env = 1.f;
            v->stage = v->gate ? PK_ENV_DECAY : PK_ENV_RELEASE;
        }
        break;
    case PK_ENV_DECAY:
        v->env = a->sustain + (v->env - a->sustain) * a->decay_mul;
        break;
    case PK_ENV_RELEASE:
        v->env *= a->release_mul;
        if (v->env < 1e-4f) {
            v->env = 0.f;
            v->stage = PK_ENV_IDLE;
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
static inline int pk_voice_on(pk_voice *v, int n, uint32_t *clock, int note, float vel, int *fresh) {
    int pick = -1, idle = -1, released = -1, oldest = -1, lo = -1, hi = -1, held = 0;
    for (int i = 0; i < n; i++) {
        if (v[i].note == note && !pk_voice_idle(&v[i])) {
            pick = i;
            break;
        }
        if (pk_voice_idle(&v[i])) {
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
    v[pick].stage = PK_ENV_ATTACK;
    v[pick].vel = vel;
    v[pick].born = ++*clock;
    return pick;
}

static inline void pk_voice_release(pk_voice *v) {
    if (v->gate) {
        v->gate = 0;
        if (v->stage == PK_ENV_DECAY) v->stage = PK_ENV_RELEASE; /* an attack finishes first */
    }
}

static inline void pk_voice_off(pk_voice *v, int n, int note) {
    for (int i = 0; i < n; i++)
        if (v[i].note == note) pk_voice_release(&v[i]);
}

static inline void pk_voice_all_off(pk_voice *v, int n) {
    for (int i = 0; i < n; i++) pk_voice_release(&v[i]);
}

/* Tuning and per-note bend (PK_EV_TUNE, PK_EV_NOTE_BEND) for an engine
 * that keeps its own voices rather than a pk_poly: keep a pk_expr, pass
 * events through pk_expr_event first, call pk_expr_start when a voice
 * gets a note, and add pk_expr_pitch to the voice's note. */
#define PK_EXPR_VOICES 16
typedef struct pk_expr {
    float tune[128];
    float vbend[PK_EXPR_VOICES];
    int limit; /* POLYPHONY; 0 = every voice */
} pk_expr;

/* How many of an engine's n voices it may use now. */
static inline int pk_voices_allowed(int limit, int n) { return limit > 0 && limit < n ? limit : n; }

static inline int pk_expr_event(pk_expr *x, pk_voice *v, int n, const pk_event *ev) {
    if (ev->type == PK_EV_POLYPHONY) {
        x->limit = ev->value > 0.f ? (int)(ev->value + 0.5f) : 0;
        for (int i = pk_voices_allowed(x->limit, n); i < n; i++) pk_voice_release(&v[i]);
        return 1;
    }
    if (ev->type == PK_EV_TUNE) {
        if (ev->note < 0) memset(x->tune, 0, sizeof(x->tune));
        else if (ev->note < 128) x->tune[ev->note] = ev->value;
        return 1;
    }
    if (ev->type == PK_EV_NOTE_BEND) {
        for (int i = 0; i < n && i < PK_EXPR_VOICES; i++)
            if (v[i].note == ev->note && v[i].gate) x->vbend[i] = ev->value;
        return 1;
    }
    return 0;
}

static inline void pk_expr_start(pk_expr *x, int i) {
    if (i >= 0 && i < PK_EXPR_VOICES) x->vbend[i] = 0.f;
}

static inline float pk_expr_pitch(const pk_expr *x, const pk_voice *v, int i) {
    return x->tune[v[i].note & 127] + (i < PK_EXPR_VOICES ? x->vbend[i] : 0.f);
}

static inline float pk_note_hz(float note) { return 440.f * powf(2.f, (note - 69.f) / 12.f); }

/* GLIDE (portamento): a new note's pitch slides from the note played before
 * it, reaching it (to -60 dB of the distance) in the time given. Put
 * PK_GLIDE_PARAM in a module's controls, keep a pk_glide per voice and the
 * last note played, start each note with pk_glide_start and read its pitch
 * with pk_glide_step once per process call. */
#define PK_GLIDE_PARAM {"glide", "GLIDE", "ms", 0.f, 2000.f, 0.f, 0}

typedef struct pk_glide {
    float now; /* the pitch sounding, as a fractional note */
} pk_glide;

static inline void pk_glide_start(pk_glide *g, float last_note, int note, float ms) {
    g->now = (ms > 0.f && last_note >= 0.f) ? last_note : (float)note;
}

static inline float pk_glide_step(pk_glide *g, int note, float ms, int frames, float sample_rate) {
    if (ms <= 0.f) {
        g->now = (float)note;
    } else {
        float k = 1.f - expf(-6.9078f * (float)frames / (ms * 0.001f * sample_rate));
        g->now += ((float)note - g->now) * k;
    }
    return g->now;
}

#endif /* PK_VOICE_H */
