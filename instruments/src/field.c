/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* field.c -- field percussion
 *
 * The drums of a regiment and a fair: the field snare with its gut snares,
 * the tabor (a small high drum with one snare, played with a pipe), the
 * long bass drum, the timpani, and a frame drum played with the hand. DRUM
 * picks one, and the keys tune it (a semitone a key from C4; timpani play
 * the key's own pitch). KIT puts them all across the keys: C2 bass drum,
 * C#2 frame drum, D2 snare, D#2 tabor, E2 snare again, F2 to G3 timpani at
 * their own pitches, and above that the frame drum.
 *
 * Every drum is a membrane: a handful of modes at the ratios a round head
 * rings at (near harmonic for timpani, whose kettle pulls them into line),
 * a stick or mallet noise, and for snared drums the wires buzzing against
 * the lower head. TENSION tightens the heads: higher, shorter, drier.
 * SNARES is how firmly the wires press (0: slackened, the snares off).
 * MUFFLE lays a cloth over the head, as for a funeral march.
 *
 * Rudiments. ROLL makes a held key roll: strokes alternating hands, faster
 * as ROLL rises, until the key is let go. Each roll keeps the speed ROLL had
 * when it began, so a sequencer step can lock ROLL for just its first moment. FLAM puts a soft grace stroke
 * just before each hit, wider as FLAM rises (0: none).
 *
 * ACTION is everything around the skin: the stick's own click as it lands
 * (wood on the snare and tabor, a felt beater's thud on the bass drum and
 * kettles, a palm's slap on the frame drum), and the snare drum's wires
 * buzzing in sympathy whenever the other drums sound near it, as they do in
 * every band.
 *
 * readouts: 0 how many drums are ringing.
 */
#include "instrument.h"
#include "dsp.h"
#include "voice.h"

#include <stdlib.h>
#include <string.h>

#define FD_HITS 12
#define FD_MODES 5
#define FD_PENDING 16
#define FD_ROLLS 8
enum { FD_SNARE, FD_TABOR, FD_BASS, FD_TIMPANI, FD_FRAME, FD_KIT };
enum { FD_DRUM, FD_TENSION, FD_SNARES, FD_MUFFLE, FD_ROLL, FD_FLAM, FD_ACTION, FD_LEVEL, FD_COUNT };
static const pi_param_info field_params[FD_COUNT] = {
    {"drum", "DRUM", "SNARE|TABOR|BASS|TIMPANI|FRAME|KIT", 0.f, 5.f, 5.f, PI_PARAM_STEPPED},
    {"tension", "TENSION", "", 0.f, 1.f, 0.5f, 0},
    {"snares", "SNARES", "", 0.f, 1.f, 0.7f, 0},
    {"muffle", "MUFFLE", "", 0.f, 1.f, 0.f, 0},
    {"roll", "ROLL", "", 0.f, 1.f, 0.f, 0},
    {"flam", "FLAM", "", 0.f, 1.f, 0.f, 0},
    {"action", "ACTION", "", 0.f, 1.f, 0.4f, 0},
    {"level", "LEVEL", "", 0.f, 1.f, 0.8f, 0},
};

typedef struct {
    int on, drum;
    float vel, t, hz;
    float c[FD_MODES], s[FD_MODES], mag[FD_MODES], rot_c[FD_MODES], rot_s[FD_MODES], amp[FD_MODES], fall[FD_MODES];
    float drop;        /* the head's pitch falling after the strike (bass drum, frame) */
    float noise, noise_fall, wires, wires_fall, tick, tick_fall;
    pi_svf nf, wf, mf, tf;
    uint32_t born;
} fd_hit;
typedef struct {
    int frames, note, drum;
    float vel;
} fd_pending;
typedef struct {
    int note, drum, held, left, hand;
    float vel, rate; /* strokes a second, fixed when the roll starts */
} fd_roll;
typedef struct {
    const pi_ctx *ctx;
    float sr, p[FD_COUNT];
    fd_hit h[FD_HITS];
    fd_pending q[FD_PENDING];
    fd_roll r[FD_ROLLS];
    float sym[32];     /* this block's drive from the drums the snares are not on */
    float sym_env;
    pi_svf sym_f;
    uint32_t clock, rng;
} field_mod;
/* the stick: where its click sits (Hz), how long (s), how loud, per drum */
static const float fd_tick[5][3] = {{2900.f, 0.004f, 0.9f}, {3600.f, 0.003f, 0.8f}, {520.f, 0.012f, 0.9f},
                                    {700.f, 0.008f, 0.6f}, {1500.f, 0.005f, 0.7f}};

/* a drum's voice: its fundamental at the key, its mode ratios and decays */
typedef struct {
    float base_hz, decay_s, ratio[FD_MODES], gain[FD_MODES];
    float noise_s, noise_hz, noise_gain, wires, drop;
} fd_shape;
static const fd_shape fd_shapes[5] = {
    /* snare: a deep field drum, gut snares */
    {175.f, 0.28f, {1.f, 1.59f, 2.14f, 2.30f, 2.65f}, {1.f, 0.6f, 0.45f, 0.3f, 0.2f}, 0.05f, 3500.f, 0.5f, 1.f, 0.03f},
    /* tabor: small and high, one snare across it */
    {330.f, 0.18f, {1.f, 1.59f, 2.14f, 2.65f, 3.16f}, {1.f, 0.5f, 0.35f, 0.25f, 0.15f}, 0.03f, 4500.f, 0.35f, 0.6f, 0.02f},
    /* bass drum: long and low, the head stretched by the strike */
    {58.f, 0.9f, {1.f, 1.59f, 2.14f, 2.30f, 2.92f}, {1.f, 0.35f, 0.2f, 0.12f, 0.08f}, 0.02f, 900.f, 0.35f, 0.f, 0.25f},
    /* timpani: the kettle pulls the modes near harmonic; the "nominal" at 1 */
    {0.f, 2.2f, {1.f, 1.504f, 1.742f, 2.0f, 2.44f}, {1.f, 0.55f, 0.25f, 0.35f, 0.15f}, 0.015f, 1500.f, 0.25f, 0.f, 0.02f},
    /* frame drum: a hand on a wide shallow head */
    {110.f, 0.45f, {1.f, 1.59f, 2.14f, 2.30f, 2.65f}, {1.f, 0.4f, 0.3f, 0.2f, 0.1f}, 0.04f, 2200.f, 0.45f, 0.f, 0.12f},
};

static void *field_create(const pi_ctx *ctx) {
    field_mod *m = (field_mod *)calloc(1, sizeof(*m));
    if (!m) return NULL;
    m->ctx = ctx;
    m->sr = ctx->sample_rate;
    for (int i = 0; i < FD_COUNT; i++) m->p[i] = field_params[i].def;
    m->rng = 0xF1E1Du;
    return m;
}
static void field_destroy(void *self) { free(self); }
static void field_reset(void *self) {
    field_mod *m = (field_mod *)self;
    memset(m->h, 0, sizeof(m->h));
    memset(m->q, 0, sizeof(m->q));
    memset(m->r, 0, sizeof(m->r));
    memset(m->sym, 0, sizeof(m->sym));
    memset(&m->sym_f, 0, sizeof(m->sym_f));
    m->sym_env = 0.f;
    m->rng = 0xF1E1Du;
}
static void field_set_param(void *self, int i, float v) {
    if (i >= 0 && i < FD_COUNT) ((field_mod *)self)->p[i] = v;
}

/* which drum a key plays, and at what pitch (Hz) */
static int fd_which(const field_mod *m, int note, float *hz) {
    int drum = (int)(m->p[FD_DRUM] + 0.5f);
    float tension = m->p[FD_TENSION];
    float tune = powf(2.f, (tension - 0.5f) * 0.8f);
    if (drum == FD_KIT) {
        if (note <= 36) drum = FD_BASS;
        else if (note == 37) drum = FD_FRAME;
        else if (note == 38 || note == 40) drum = FD_SNARE;
        else if (note == 39) drum = FD_TABOR;
        else if (note <= 55) drum = FD_TIMPANI;
        else drum = FD_FRAME;
        *hz = drum == FD_TIMPANI ? pi_note_hz((float)note) : fd_shapes[drum].base_hz * tune;
        return drum;
    }
    *hz = drum == FD_TIMPANI ? pi_note_hz((float)note) : fd_shapes[drum].base_hz * tune * powf(2.f, (float)(note - 60) / 12.f);
    return drum;
}

static void fd_strike(field_mod *m, int drum, float hz, float vel) {
    int pick = 0;
    for (int i = 0; i < FD_HITS; i++) {
        if (!m->h[i].on) {
            pick = i;
            break;
        }
        if (m->h[i].born < m->h[pick].born) pick = i;
    }
    fd_hit *h = &m->h[pick];
    const fd_shape *s = &fd_shapes[drum];
    const float tension = m->p[FD_TENSION], muffle = m->p[FD_MUFFLE];
    memset(h, 0, sizeof(*h));
    h->on = 1;
    h->drum = drum;
    h->vel = vel;
    h->hz = hz;
    h->born = ++m->clock;
    /* no two strokes alike: where the stick lands moves the pitch and the
     * balance of the modes a little, and the hand is never quite even */
    hz *= 1.f + 0.012f * pi_noise(&m->rng);
    vel = clampf(vel * (1.f + 0.06f * pi_noise(&m->rng)), 0.02f, 1.f);
    h->vel = vel;
    /* tighter heads ring shorter; a cloth on the head shortens everything, the top most */
    float decay = s->decay_s * (1.4f - 0.8f * tension) * (1.f - 0.75f * muffle);
    for (int k = 0; k < FD_MODES; k++) {
        float f = hz * s->ratio[k] * (1.f + 0.006f * pi_noise(&m->rng) * (float)k);
        if (f > 0.45f * m->sr) f = 0.45f * m->sr;
        float w = 2.f * (float)M_PI * f / m->sr;
        h->rot_c[k] = cosf(w);
        h->rot_s[k] = sinf(w);
        h->c[k] = 0.f;
        h->mag[k] = 1.f;
        h->s[k] = 1.f; /* starts at the top of a cosine: a struck membrane moves at once */
        float dk = decay / (1.f + (float)k * (0.6f + 1.2f * muffle));
        h->fall[k] = expf(-6.9078f / (dk * m->sr));
        /* a harder hit excites the upper modes more */
        h->amp[k] = s->gain[k] * (k == 0 ? 1.f : 0.5f + 0.7f * vel) * (1.f - 0.5f * muffle * (k > 0))
                    * (1.f + 0.25f * pi_noise(&m->rng) * (k > 0));
    }
    h->drop = s->drop * (0.5f + vel);
    h->noise = s->noise_gain * (0.4f + 0.8f * vel) * (1.f - 0.6f * muffle);
    h->noise_fall = expf(-6.9078f / (s->noise_s * m->sr));
    h->wires = s->wires * m->p[FD_SNARES] * (0.5f + 0.5f * vel);
    float wire_s = (0.16f + 0.12f * (1.f - tension)) * (1.f - 0.6f * muffle);
    h->wires_fall = expf(-6.9078f / (wire_s * m->sr));
    h->tick = fd_tick[drum][2] * m->p[FD_ACTION] * (0.3f + 0.9f * vel) * (1.f - 0.5f * muffle);
    h->tick_fall = expf(-6.9078f / (fd_tick[drum][1] * m->sr));
}

static void fd_queue(field_mod *m, int frames, int note, int drum, float vel) {
    for (int i = 0; i < FD_PENDING; i++)
        if (m->q[i].frames <= 0 && m->q[i].vel <= 0.f) {
            m->q[i].frames = frames < 1 ? 1 : frames;
            m->q[i].note = note;
            m->q[i].drum = drum;
            m->q[i].vel = vel;
            return;
        }
}

static void field_event(void *self, const pi_event *ev) {
    field_mod *m = (field_mod *)self;
    if (ev->type == PI_EV_ALL_OFF) {
        for (int i = 0; i < FD_HITS; i++)
            for (int k = 0; k < FD_MODES; k++) m->h[i].mag[k] *= 0.1f;
        memset(m->q, 0, sizeof(m->q));
        memset(m->r, 0, sizeof(m->r));
        return;
    }
    if (ev->type == PI_EV_NOTE_OFF) {
        for (int i = 0; i < FD_ROLLS; i++)
            if (m->r[i].held && m->r[i].note == ev->note) m->r[i].held = 0;
        return;
    }
    if (ev->type != PI_EV_NOTE_ON) return;
    float hz;
    int drum = fd_which(m, ev->note, &hz);
    float flam = m->p[FD_FLAM];
    int delay = 0;
    if (flam > 0.01f) { /* the grace stroke first, the main one after it */
        fd_strike(m, drum, hz, ev->value * 0.35f);
        delay = (int)((0.012f + 0.035f * flam) * m->sr);
        fd_queue(m, delay, ev->note, drum, ev->value);
    } else {
        fd_strike(m, drum, hz, ev->value);
    }
    if (m->p[FD_ROLL] > 0.01f) {
        int pick = 0;
        for (int i = 0; i < FD_ROLLS; i++)
            if (!m->r[i].held) {
                pick = i;
                break;
            }
        fd_roll *r = &m->r[pick];
        r->note = ev->note;
        r->drum = drum;
        r->held = 1;
        r->hand = 1;
        r->vel = ev->value;
        r->rate = 8.f + 18.f * m->p[FD_ROLL];
        r->left = delay + (int)(m->sr / r->rate);
    }
}

static void field_render(field_mod *m, float *io, int frames) {
    const float amp = m->p[FD_LEVEL] * 0.55f;
    for (int vi = 0; vi < FD_HITS; vi++) {
        fd_hit *h = &m->h[vi];
        if (!h->on) continue;
        const fd_shape *s = &fd_shapes[h->drum];
        const float ng = pi_svf_g(s->noise_hz, m->sr), nk = pi_svf_k(0.2f);
        const float wg = pi_svf_g(5200.f, m->sr), wk = pi_svf_k(0.3f);
        const float mg = pi_svf_g(3000.f - 2200.f * m->p[FD_MUFFLE], m->sr), mk = pi_svf_k(0.05f);
        const float drop_k = expf(-1.f / (0.03f * m->sr));
        const float tg = pi_svf_g(fd_tick[h->drum][0], m->sr), tk = pi_svf_k(0.55f);
        const int snared = h->drum == FD_SNARE || h->drum == FD_TABOR;
        for (int i = 0; i < frames; i++) {
            float body = 0.f;
            float bend = 1.f + h->drop;
            h->drop = h->drop > 1e-6f ? h->drop * drop_k : 0.f;
            for (int k = 0; k < FD_MODES; k++) {
                /* a rotating phasor per mode; the pitch drop scales its step slightly */
                float rc = h->rot_c[k], rs = h->rot_s[k] * bend;
                float c = h->c[k] * rc - h->s[k] * rs, sn = h->c[k] * rs + h->s[k] * rc;
                float norm = 1.f / sqrtf(c * c + sn * sn + 1e-20f);
                h->c[k] = c * norm;
                h->s[k] = sn * norm;
                h->mag[k] *= h->fall[k];
                body += h->s[k] * h->amp[k] * h->mag[k];
            }
            float n = pi_noise(&m->rng);
            float stick = pi_svf_run(&h->nf, n, ng, nk, NULL, NULL) * h->noise;
            h->noise *= h->noise_fall;
            float wires = 0.f;
            if (h->wires > 1e-5f) { /* the wires rattle as long as the head moves them */
                float drive = fabsf(h->s[0]) * h->mag[0] + 0.3f;
                float band;
                pi_svf_run(&h->wf, n, wg, wk, &band, NULL);
                wires = 2.2f * band * h->wires * drive;
                h->wires *= h->wires_fall;
            }
            float tick = 0.f;
            if (h->tick > 1e-5f) {
                pi_svf_run(&h->tf, n, tg, tk, &tick, NULL);
                tick *= 3.f * h->tick;
                h->tick *= h->tick_fall;
            }
            if (!snared) m->sym[i] += fabsf(body) * h->vel;
            float y = (body * 0.6f + stick + wires) * h->vel + tick;
            y = pi_svf_run(&h->mf, y, mg, mk, NULL, NULL) * m->p[FD_MUFFLE] + y * (1.f - m->p[FD_MUFFLE]);
            y = pi_soft(y * amp * 1.5f);
            io[2 * i] += y;
            io[2 * i + 1] += y;
        }
        float left = 0.f;
        for (int k = 0; k < FD_MODES; k++) left += h->mag[k] * h->amp[k];
        if (left < 2e-4f && h->noise < 1e-4f && h->wires < 1e-4f && h->tick < 1e-4f) h->on = 0;
    }
    /* the snare drum stands among the others: its wires answer them */
    const float act = m->p[FD_ACTION] * m->p[FD_SNARES];
    const float sg = pi_svf_g(4800.f, m->sr), sk = pi_svf_k(0.3f);
    const float rise = 1.f - expf(-1.f / (0.004f * m->sr)), fall = 1.f - expf(-1.f / (0.06f * m->sr));
    for (int i = 0; i < frames; i++) {
        float d = m->sym[i];
        m->sym[i] = 0.f;
        m->sym_env += (d - m->sym_env) * (d > m->sym_env ? rise : fall);
        if (m->sym_env < 1e-6f) m->sym_env = 0.f;
        if (act <= 0.f || m->sym_env <= 0.f) continue;
        float band;
        pi_svf_run(&m->sym_f, pi_noise(&m->rng), sg, sk, &band, NULL);
        float y = band * act * fminf(1.f, m->sym_env) * 0.35f * amp;
        io[2 * i] += y;
        io[2 * i + 1] += y;
    }
}

static void field_process(void *self, float *io, int frames) {
    field_mod *m = (field_mod *)self;
    for (int done = 0; done < frames; done += 32) { /* strokes land on 32-frame steps (0.7 ms) */
        int n = frames - done < 32 ? frames - done : 32;
        for (int i = 0; i < FD_PENDING; i++) {
            fd_pending *q = &m->q[i];
            if (q->vel <= 0.f) continue;
            q->frames -= n;
            if (q->frames <= 0) {
                float hz;
                fd_which(m, q->note, &hz);
                fd_strike(m, q->drum, hz, q->vel);
                q->vel = 0.f;
                q->frames = 0;
            }
        }
        for (int i = 0; i < FD_ROLLS; i++) {
            fd_roll *r = &m->r[i];
            if (!r->held) continue; /* a roll runs at its own rate until the key is let go */
            r->left -= n;
            if (r->left <= 0) { /* the other hand: a little softer, a little uneven */
                float hz;
                fd_which(m, r->note, &hz);
                float v = r->vel * (r->hand ? 0.72f : 0.8f) * (1.f + 0.08f * pi_noise(&m->rng));
                fd_strike(m, r->drum, hz, clampf(v, 0.05f, 1.f));
                r->hand ^= 1;
                r->left += (int)(m->sr / r->rate * (1.f + 0.06f * pi_noise(&m->rng)));
            }
        }
        field_render(m, io + 2 * done, n);
    }
}
static float field_readout(void *self, int what) {
    field_mod *m = (field_mod *)self;
    int n = 0;
    for (int i = 0; i < FD_HITS; i++) n += m->h[i].on;
    return what == 0 ? (float)n : 0.f;
}
const pi_desc pi_field = {"field", "Field drums", FD_COUNT, field_params, field_create, field_destroy, field_reset,
                          field_set_param, field_process, field_event, field_readout, NULL, 0};
