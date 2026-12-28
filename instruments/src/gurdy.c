/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* gurdy.c -- the hurdy-gurdy
 *
 * A wheel rosined like a bow turns against every string at once. The keys
 * stop the melody string (each voice is one); two drone strings, the
 * bourdon on DRONE NOTE and the mouche a fifth above it, sound whenever the
 * wheel turns, which is whenever any key is held; and the trompette, a
 * drone an octave up, rests on a loose bridge (the chien) that rattles
 * against the soundboard when the wheel is jerked. Those jerks, the coups,
 * are how a player puts rhythm into a drone: COUP times them to the tempo
 * (OFF: a steady rattle in proportion to BUZZ).
 *
 * Every string is the same friction model as the bowed engine (stick and
 * slip at the wheel), so the wheel's WHEEL speed and ROSIN grip behave as a
 * bow's would: slow and light whistles, fast and heavy scratches.
 *
 * ACTION is the machine itself: rosin hissing under the wheel (swelling a
 * little once a turn, as no wheel is quite round, which also wavers the drones'
 * bow speed) and the wooden tangents clacking onto the melody string as each
 * key goes down.
 *
 * readouts: 0 the wheel's speed (0..1), 1 the chien's rattle (0..1).
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"

#define GY_LEN 4096
enum { gurdy_WHEEL, gurdy_ROSIN, gurdy_DRONES, gurdy_DNOTE, gurdy_BUZZ, gurdy_COUP, gurdy_ACTION, gurdy_LEVEL, gurdy_A, gurdy_D,
       gurdy_S, gurdy_R, gurdy_GLIDE, gurdy_MODE, gurdy_COUNT };
static const pi_param_info gurdy_params[gurdy_COUNT] = {
    {"wheel", "WHEEL", "", 0.f, 1.f, 0.6f, 0},
    {"rosin", "ROSIN", "", 0.f, 1.f, 0.5f, 0},
    {"drones", "DRONES", "", 0.f, 1.f, 0.5f, 0},
    {"drone_note", "DRONE NOTE", "note", 31.f, 60.f, 43.f, PI_PARAM_STEPPED},
    {"buzz", "BUZZ", "", 0.f, 1.f, 0.4f, 0},
    {"coup", "COUP", PI_DIVISIONS, 0.f, PI_DIVISION_COUNT - 1, 6.f, PI_PARAM_STEPPED},
    {"action", "ACTION", "", 0.f, 1.f, 0.35f, 0},
    {"level", "LEVEL", "", 0.f, 1.f, 0.7f, 0},
    PI_ENV_PARAMS(60.f, 200.f, 1.f, 140.f),
    PI_GLIDE_PARAM,
    {"play_mode", "PLAY MODE", "POLY|MONO|LEGATO", 0.f, 2.f, 1.f, PI_PARAM_STEPPED},
};

/* one string against the wheel: two delay lines meeting at the contact */
typedef struct {
    float neck[GY_LEN], bridge[GY_LEN];
    int w;
    float lp;
} gy_string;

typedef struct {
    const pi_ctx *ctx;
    float sr, p[gurdy_COUNT];
    pi_poly poly;
    gy_string mel[PI_POLY_VOICES];
    gy_string drone[3]; /* bourdon, mouche, trompette */
    float wheel_env;    /* the drones' wheel: follows the loudest voice */
    float coup_ph, coup_env, coup_late, rattle_hp, rattle_lp;
    pi_svf body[3];
    pi_svf hiss, clack;
    float turn_ph, click; /* the wheel's rotation; the last key's clack */
    uint32_t rng;
    float show[2];
} gurdy;

static void gy_clear(gy_string *s) { memset(s, 0, sizeof(*s)); }
static void gurdy_init(gurdy *m) {
    for (int i = 0; i < PI_POLY_VOICES; i++) gy_clear(&m->mel[i]);
    for (int i = 0; i < 3; i++) gy_clear(&m->drone[i]);
    m->wheel_env = m->coup_ph = m->coup_env = m->coup_late = m->rattle_hp = m->rattle_lp = 0.f;
    memset(m->body, 0, sizeof(m->body));
    memset(&m->hiss, 0, sizeof(m->hiss));
    memset(&m->clack, 0, sizeof(m->clack));
    m->turn_ph = m->click = 0.f;
    m->rng = 0x6E7D1u;
    m->show[0] = m->show[1] = 0.f;
}
static void gurdy_start(gurdy *m, int i, int fresh) {
    if (fresh) gy_clear(&m->mel[i]);
    /* a tangent strikes the string: harder for a harder key */
    float c = 0.5f + 0.5f * m->poly.v[i].vel;
    if (c > m->click) m->click = c;
}
static inline float gy_tap(const float *b, int w, float d) {
    float rp = (float)w - d;
    while (rp < 0.f) rp += GY_LEN;
    int i0 = (int)rp;
    float fr = rp - (float)i0;
    return b[i0 & (GY_LEN - 1)] * (1.f - fr) + b[(i0 + 1) & (GY_LEN - 1)] * fr;
}
/* one sample of a string `total` samples round, driven at speed `bow` with grip `slope` */
static inline float gy_step(gy_string *s, float total, float bow, float slope) {
    float lb = total * 0.11f, ln = total - lb;
    float from_neck = -gy_tap(s->neck, s->w, ln);
    float b = gy_tap(s->bridge, s->w, lb);
    s->lp += (b - s->lp) * 0.55f;
    float from_bridge = -0.994f * s->lp;
    float dv = bow - (from_neck + from_bridge);
    float y = fabsf(dv * slope) + 0.75f, y2 = y * y;
    float f = clampf(1.f / (y2 * y2), 0.01f, 0.98f); /* friction: grips at small differences */
    float push = dv * f;
    s->neck[s->w] = from_bridge + push;
    s->bridge[s->w] = from_neck + push;
    s->w = (s->w + 1) & (GY_LEN - 1);
    return from_bridge;
}
static inline float gy_len(float sr, float note) { return clampf(sr / pi_note_hz(note) - 2.f, 8.f, (float)GY_LEN - 4.f); }

static void gurdy_process(void *self, float *io, int frames) {
    gurdy *m = (gurdy *)self;
    PI_POLY_ENV(gurdy, m, env);
    const float slope = 5.f - 4.f * m->p[gurdy_ROSIN];
    const float speed = 0.05f + 0.25f * m->p[gurdy_WHEEL];
    const float amp = PI_POLY_LEVEL(gurdy, m) * 1.3f;
    const float drones = m->p[gurdy_DRONES], buzz = m->p[gurdy_BUZZ];
    const float dnote = floorf(m->p[gurdy_DNOTE] + 0.5f);
    const float dlen[3] = {gy_len(m->sr, dnote), gy_len(m->sr, dnote + 7.f), gy_len(m->sr, dnote + 12.f)};
    const int coup = (int)(m->p[gurdy_COUP] + 0.5f);
    const float beats = coup > 0 && coup < PI_DIVISION_COUNT ? pi_division_beats[coup] : 0.f;
    const float bpm = m->ctx && m->ctx->bpm > 1.f ? m->ctx->bpm : 120.f;
    const float coup_inc = beats > 0.f ? bpm / (60.f * beats * m->sr) : 0.f;
    const float coup_fall = expf(-1.f / (0.045f * m->sr));
    const float hp_k = 1.f - expf(-2.f * (float)M_PI * 700.f / m->sr);
    const float lp_k = 1.f - expf(-2.f * (float)M_PI * 5200.f / m->sr);
    const float wheel_k = 1.f - expf(-1.f / (0.02f * m->sr));
    static const float body_hz[3] = {240.f, 520.f, 2600.f};
    float bg[3];
    for (int k = 0; k < 3; k++) bg[k] = pi_svf_g(body_hz[k], m->sr);
    const float bk = pi_svf_k(0.7f);
    const float action = m->p[gurdy_ACTION];
    const float turn_inc = (0.8f + 2.6f * m->p[gurdy_WHEEL]) / m->sr; /* turns a second */
    const float hiss_g = pi_svf_g(2400.f + 2600.f * m->p[gurdy_ROSIN], m->sr), hiss_k = pi_svf_k(0.35f);
    const float clack_g = pi_svf_g(1700.f, m->sr), clack_k = pi_svf_k(0.8f);
    const float click_fall = expf(-1.f / (0.006f * m->sr));
    float mix[64];
    float rattle_show = 0.f, wheel_show = 0.f;
    for (int done = 0; done < frames; done += 64) {
        const int n = frames - done < 64 ? frames - done : 64;
        memset(mix, 0, sizeof(mix));
        float hz_len[PI_POLY_VOICES];
        int live[PI_POLY_VOICES], nlive = 0;
        for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
            if (pi_voice_idle(&m->poly.v[vi])) continue;
            hz_len[nlive] = gy_len(m->sr, pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(gurdy, m), n));
            live[nlive++] = vi;
        }
        for (int i = 0; i < n; i++) {
            float turning = 0.f;
            for (int j = 0; j < nlive; j++) {
                pi_voice *v = &m->poly.v[live[j]];
                float e = pi_voice_adsr(v, &env) * (0.6f + 0.4f * v->vel);
                if (e > turning) turning = e;
                mix[i] += gy_step(&m->mel[live[j]], hz_len[j], speed * e, slope);
            }
            /* the wheel turns the drones as long as anything sounds */
            m->wheel_env += (turning - m->wheel_env) * wheel_k;
            float coup_kick = 0.f;
            if (coup_inc > 0.f && m->wheel_env > 0.05f) {
                m->coup_ph += coup_inc;
                if (m->coup_ph >= 1.f + m->coup_late) {
                    /* the wrist is never even: each coup a little harder or softer, a hair early or
                       late (around the beat: the phase itself stays on the grid) */
                    m->coup_ph -= 1.f;
                    if (m->coup_ph >= 1.f) m->coup_ph -= floorf(m->coup_ph);
                    m->coup_late = 0.03f * pi_noise(&m->rng);
                    m->coup_env = 0.7f + 0.3f * (0.5f + 0.5f * pi_noise(&m->rng));
                }
                coup_kick = m->coup_env;
                m->coup_env = m->coup_env > 1e-5f ? m->coup_env * coup_fall : 0.f;
            } else if (coup_inc <= 0.f) {
                coup_kick = 0.6f; /* no coups: the chien rattles steadily */
            }
            /* the wheel: a little out of round, so the grip and the hiss swell once a turn */
            m->turn_ph += turn_inc;
            if (m->turn_ph >= 1.f) m->turn_ph -= 1.f;
            float round = sinf(2.f * (float)M_PI * m->turn_ph);
            float wv = speed * m->wheel_env * (1.f + 0.03f * action * round);
            float hb;
            pi_svf_run(&m->hiss, pi_noise(&m->rng), hiss_g, hiss_k, &hb, NULL);
            mix[i] += hb * action * m->wheel_env * (0.015f + 0.04f * m->p[gurdy_ROSIN]) * (1.f + 0.45f * round) *
                      (0.4f + m->p[gurdy_WHEEL]);
            if (m->click > 1e-4f) {
                float cb;
                pi_svf_run(&m->clack, pi_noise(&m->rng) * m->click, clack_g, clack_k, &cb, NULL);
                mix[i] += cb * action * 1.2f;
                m->click *= click_fall;
            } else {
                m->click = 0.f;
            }
            float d = 0.f;
            if (m->wheel_env > 1e-4f) {
                d += gy_step(&m->drone[0], dlen[0], wv, slope) * 0.8f;
                d += gy_step(&m->drone[1], dlen[1], wv, slope) * 0.55f;
            }
            /* the trompette: pushed harder on each coup, its bridge buzzing against the board */
            float t = m->wheel_env > 1e-4f ? gy_step(&m->drone[2], dlen[2], wv * (1.f + 0.6f * coup_kick * buzz), slope) : 0.f;
            float lift = buzz * coup_kick * m->wheel_env;
            float th = 0.06f * (1.f - lift);
            float r = fabsf(t) > th ? (t > 0.f ? t - th : t + th) * (2.f + 30.f * lift) : 0.f;
            r = pi_soft(r);
            m->rattle_hp += (r - m->rattle_hp) * hp_k;
            float rr = r - m->rattle_hp;
            m->rattle_lp += (rr - m->rattle_lp) * lp_k;
            float rattle = m->rattle_lp * buzz * 0.5f;
            mix[i] += drones * d + t * 0.25f * buzz + rattle;
            if (fabsf(rattle) > rattle_show) rattle_show = fabsf(rattle);
        }
        wheel_show = m->wheel_env * m->p[gurdy_WHEEL];
        /* the box: three wooden resonances */
        for (int i = 0; i < n; i++) {
            float x = mix[i], y = x * 0.6f;
            for (int k = 0; k < 3; k++) {
                float band;
                pi_svf_run(&m->body[k], x, bg[k], bk, &band, NULL);
                y += band * 0.35f;
            }
            y = pi_soft(y * amp);
            io[2 * (done + i)] += y;
            io[2 * (done + i) + 1] += y;
        }
    }
    m->show[0] = fminf(1.f, wheel_show);
    m->show[1] = fminf(1.f, rattle_show * 6.f);
}
static float gurdy_readout(void *self, int what) {
    gurdy *m = (gurdy *)self;
    return what >= 0 && what < 2 ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(gurdy, "gurdy", "Hurdy-gurdy")
