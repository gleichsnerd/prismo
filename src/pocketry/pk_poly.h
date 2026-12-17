/* pk_poly.h -- the plumbing a simple polyphonic engine repeats: eight
 * voices, the shared envelope, GLIDE and pitch bend. An engine keeps a
 * pk_poly, hands it its events with pk_poly_event (which says which voice
 * a new note got, so the engine can set that voice up), and in process
 * walks the voices with pk_poly_note (the pitch to play) and
 * pk_voice_adsr (the level).
 *
 * The engines that use it list PK_POLY_PARAMS last: LEVEL, the four
 * envelope controls, GLIDE and PLAY MODE, in that order.
 *
 * PLAY MODE: POLY (eight voices); MONO (one voice, the last key held wins,
 * and letting go goes back to the key still held, each note a new attack);
 * LEGATO (as MONO, but a key pressed while another is held only moves the
 * pitch, gliding if GLIDE is set, and the envelope carries on).
 */
#ifndef PK_POLY_H
#define PK_POLY_H

#include "pk_voice.h"

#include <stdlib.h>
#include <string.h>

#define PK_POLY_VOICES 8

#define PK_POLY_PARAMS(a, d, s, r)                                             \
    {"level", "LEVEL", "", 0.f, 1.f, 0.7f, 0},                                 \
    PK_ENV_PARAMS(a, d, s, r),                                                 \
    PK_GLIDE_PARAM,                                                            \
    {"play_mode", "PLAY MODE", "POLY|MONO|LEGATO", 0.f, 2.f, 0.f, PK_PARAM_STEPPED}
#define PK_POLY_COUNT 7 /* how many controls PK_POLY_PARAMS adds */
#define PK_POLY_HELD 16 /* keys MONO and LEGATO remember, to go back to */
enum { PK_PLAY_POLY, PK_PLAY_MONO, PK_PLAY_LEGATO };

typedef struct pk_poly {
    pk_voice v[PK_POLY_VOICES];
    pk_glide glide[PK_POLY_VOICES];
    uint32_t clock;
    float bend, last_note, sr;
    float vbend[PK_POLY_VOICES]; /* NOTE_BEND: each voice's own bend (MPE) */
    float tune[128];             /* TUNE: each key's offset from equal temperament */
    int limit;                   /* POLYPHONY: voices it may use; 0 = all */
    int held[PK_POLY_HELD]; /* MONO and LEGATO: keys down, oldest first */
    float held_vel[PK_POLY_HELD];
    int nheld;
} pk_poly;

static inline void pk_poly_init(pk_poly *p, float sr) {
    memset(p, 0, sizeof(*p));
    p->sr = sr;
    p->last_note = -1.f;
}

/* Silence everything; the tuning stays. */
static inline void pk_poly_reset(pk_poly *p) {
    float tune[128];
    int limit = p->limit;
    memcpy(tune, p->tune, sizeof(tune));
    pk_poly_init(p, p->sr);
    memcpy(p->tune, tune, sizeof(tune));
    p->limit = limit;
}

/* The events every mode handles the same way: tuning and per-note bend. */
static inline int pk_poly_expression(pk_poly *p, const pk_event *ev) {
    if (ev->type == PK_EV_TUNE) {
        if (ev->note < 0) memset(p->tune, 0, sizeof(p->tune));
        else if (ev->note < 128) p->tune[ev->note] = ev->value;
        return 1;
    }
    if (ev->type == PK_EV_POLYPHONY) {
        p->limit = ev->value > 0.f ? (int)(ev->value + 0.5f) : 0;
        for (int i = pk_voices_allowed(p->limit, PK_POLY_VOICES); i < PK_POLY_VOICES; i++)
            pk_voice_release(&p->v[i]);
        return 1;
    }
    if (ev->type == PK_EV_NOTE_BEND) {
        for (int i = 0; i < PK_POLY_VOICES; i++)
            if (p->v[i].note == ev->note && p->v[i].gate) p->vbend[i] = ev->value;
        return 1;
    }
    return 0;
}

static inline void pk_poly_unhold(pk_poly *p, int note) {
    int k = 0;
    for (int j = 0; j < p->nheld; j++)
        if (p->held[j] != note) {
            p->held[k] = p->held[j];
            p->held_vel[k++] = p->held_vel[j];
        }
    p->nheld = k;
}

/* MONO and LEGATO: voice 0 plays `note`; `attack` restarts its envelope. */
static inline int pk_poly_mono(pk_poly *p, int note, float vel, float glide_ms, int attack, int *fresh) {
    pk_voice *v = &p->v[0];
    if (fresh) *fresh = pk_voice_idle(v);
    pk_glide_start(&p->glide[0], pk_voice_idle(v) ? p->last_note : (float)v->note, note, glide_ms);
    v->note = note;
    v->gate = 1;
    p->vbend[0] = 0.f;
    if (attack || pk_voice_idle(v)) {
        v->stage = PK_ENV_ATTACK;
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
static inline int pk_poly_event_mode(pk_poly *p, const pk_event *ev, float glide_ms, int mode, int *fresh) {
    if (pk_poly_expression(p, ev)) return -1;
    if (mode != PK_PLAY_POLY) {
        switch (ev->type) {
        case PK_EV_NOTE_ON: {
            int was = p->nheld > 0 && p->v[0].gate;
            pk_poly_unhold(p, ev->note);
            if (p->nheld == PK_POLY_HELD) pk_poly_unhold(p, p->held[0]);
            p->held[p->nheld] = ev->note;
            p->held_vel[p->nheld++] = ev->value;
            return pk_poly_mono(p, ev->note, ev->value, glide_ms, !(mode == PK_PLAY_LEGATO && was), fresh);
        }
        case PK_EV_NOTE_OFF:
            pk_poly_unhold(p, ev->note);
            if (ev->note != p->v[0].note || !p->v[0].gate) return -1;
            if (p->nheld > 0) /* back to the key still held */
                return pk_poly_mono(p, p->held[p->nheld - 1], p->held_vel[p->nheld - 1], glide_ms,
                                    mode == PK_PLAY_MONO, fresh);
            pk_voice_release(&p->v[0]);
            return -1;
        case PK_EV_ALL_OFF: p->nheld = 0; break;
        default: break;
        }
    }
    int i;
    switch (ev->type) {
    case PK_EV_NOTE_ON:
        i = pk_voice_on(p->v, pk_voices_allowed(p->limit, PK_POLY_VOICES), &p->clock, ev->note, ev->value, fresh);
        p->vbend[i] = 0.f;
        pk_glide_start(&p->glide[i], p->last_note, ev->note, glide_ms);
        p->last_note = (float)ev->note;
        return i;
    case PK_EV_NOTE_OFF: pk_voice_off(p->v, PK_POLY_VOICES, ev->note); break;
    case PK_EV_ALL_OFF: pk_voice_all_off(p->v, PK_POLY_VOICES); break;
    case PK_EV_BEND: p->bend = ev->value; break;
    default: break;
    }
    return -1;
}

static inline int pk_poly_event(pk_poly *p, const pk_event *ev, float glide_ms, int *fresh) {
    return pk_poly_event_mode(p, ev, glide_ms, PK_PLAY_POLY, fresh);
}

/* The note a voice plays this call: glide, the tuning, bend and the
 * voice's own bend included. */
static inline float pk_poly_note(pk_poly *p, int i, float glide_ms, int frames) {
    return pk_glide_step(&p->glide[i], p->v[i].note, glide_ms, frames, p->sr) + p->tune[p->v[i].note & 127] +
           p->bend + p->vbend[i];
}

/* The rest of a module, for an engine type T with: a struct T holding
 * `float sr, p[T_COUNT]; pk_poly poly;`, an enum ending in T_COUNT with
 * PK_POLY_PARAMS last, the table T_params, and the functions
 * T_init(T *) (clear its own state), T_start(T *, voice, fresh) (a note
 * began) and T_process. Gives pk_module_entry. */
#define PK_POLY_MODULE(T, ID, LABEL) PK_POLY_MODULE_WITH(T, ID, LABEL, NULL)
/* The same, with a readout function (float T_readout(void *self, int what)) for views. */
#define PK_POLY_MODULE_READOUT(T, ID, LABEL) PK_POLY_MODULE_WITH(T, ID, LABEL, T##_readout)
#define PK_POLY_MODULE_WITH(T, ID, LABEL, READOUT)                                                       \
    static void *T##_create(const pk_ctx *ctx) {                                                         \
        T *m = (T *)calloc(1, sizeof(T));                                                                \
        if (!m) return NULL;                                                                             \
        m->sr = ctx->sample_rate;                                                                        \
        m->ctx = ctx;                                                                                    \
        for (int i = 0; i < T##_COUNT; i++) m->p[i] = T##_params[i].def;                                 \
        pk_poly_init(&m->poly, m->sr);                                                                   \
        T##_init(m);                                                                                     \
        return m;                                                                                        \
    }                                                                                                    \
    static void T##_destroy(void *self) { free(self); }                                                  \
    static void T##_reset(void *self) {                                                                  \
        T *m = (T *)self;                                                                                \
        pk_poly_reset(&m->poly);                                                                         \
        T##_init(m);                                                                                     \
    }                                                                                                    \
    static void T##_set_param(void *self, int i, float v) {                                              \
        if (i >= 0 && i < T##_COUNT) ((T *)self)->p[i] = v;                                              \
    }                                                                                                    \
    static void T##_event(void *self, const pk_event *ev) {                                              \
        T *m = (T *)self;                                                                                \
        int fresh = 0;                                                                                   \
        int i = pk_poly_event_mode(&m->poly, ev, m->p[T##_COUNT - 2], (int)(m->p[T##_COUNT - 1] + 0.5f), \
                                   &fresh);                                                              \
        if (i >= 0) T##_start(m, i, fresh);                                                              \
    }                                                                                                    \
    static const pk_module_desc T##_desc = {PK_ABI_VERSION, ID, LABEL, PK_SOURCE, T##_COUNT, T##_params, \
                                            T##_create, T##_destroy, T##_reset, T##_set_param,           \
                                            T##_process, NULL, READOUT, T##_event};                      \
    const pk_module_desc *pk_module_entry(int index) { return index == 0 ? &T##_desc : NULL; }

/* In process: the envelope constants, LEVEL and GLIDE of a PK_POLY engine. */
#define PK_POLY_ENV(T, m, env)                                                                           \
    pk_adsr env;                                                                                         \
    pk_adsr_set(&env, (m)->p[T##_COUNT - 6], (m)->p[T##_COUNT - 5], (m)->p[T##_COUNT - 4],               \
                (m)->p[T##_COUNT - 3], (m)->sr)
#define PK_POLY_LEVEL(T, m) ((m)->p[T##_COUNT - 7])
#define PK_POLY_GLIDE(T, m) ((m)->p[T##_COUNT - 2])

#endif
