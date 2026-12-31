/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* models.c -- the synthesized drums. Every model reads four of the pad's settings: tune
 * (semitones), decay (seconds to fall 60 dB), and tone and snap (0..1), which each model
 * reads its own way:
 *
 *   kick     tone: how far the pitch falls (0..4 octaves)  snap: the beater, how loud and how hard
 *   snare    tone: the rattle against the body              snap: how bright the rattle is
 *   clap     tone: where it rings (700 Hz..2.2 kHz)         snap: how far apart the claps are
 *   hat      tone: brightness                              snap: noise in the metal
 *   tom      tone: how far the pitch falls                  snap: the stick, how loud and how hard
 *   rim      tone: the high ring against the low knock      snap: the stick
 *   cymbal   tone: brightness                              snap: the stick
 *   cowbell  tone: brightness                              snap: the first knock
 *   shaker   tone: brightness                              snap: how slowly it starts
 */
#include "internal.h"

#include <string.h>

static const char *const names[PRISMO_KIT_MODELS] = {"Sample", "Kick", "Snare", "Clap", "Hat", "Tom",
                                                      "Rim", "Cymbal", "Cowbell", "Shaker"};

const char *prismo_kit_model_name(int m) { return m >= 0 && m < PRISMO_KIT_MODELS ? names[m] : NULL; }

void model_defaults(int model, float *p) {
    /* decay, tone, snap, and a filter that suits */
    static const float d[PRISMO_KIT_MODELS][3] = {
        {10.f, 0.5f, 0.5f},  /* sample: plays to its end */
        {0.6f, 0.5f, 0.4f},  /* kick */
        {0.3f, 0.55f, 0.6f}, /* snare */
        {0.35f, 0.4f, 0.4f}, /* clap */
        {0.09f, 0.6f, 0.3f}, /* hat: closed; open is about 0.7 */
        {0.5f, 0.4f, 0.3f},  /* tom */
        {0.07f, 0.5f, 0.5f}, /* rim */
        {2.5f, 0.5f, 0.4f},  /* cymbal */
        {0.35f, 0.5f, 0.5f}, /* cowbell */
        {0.12f, 0.6f, 0.4f}, /* shaker */
    };
    if (model < 0 || model >= PRISMO_KIT_MODELS) return;
    p[PP_DECAY] = d[model][0];
    p[PP_TONE] = d[model][1];
    p[PP_SNAP] = d[model][2];
}

static inline float rnd(synth_voice *v) {
    uint32_t x = v->rng;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    v->rng = x;
    return (float)(int32_t)x * (1.f / 2147483648.f);
}

/* a multiplier that takes an envelope down 60 dB in `seconds` */
static float fall(float seconds, float rate) { return expf(-6.9078f / (fmaxf(seconds, 1e-4f) * rate)); }

/* What strikes a drum's skin. The noise goes through a low pass that opens with snap: a bare burst of
 * it reaches as high as we can hear, and is a click beside the drum, louder than it on a small speaker. */
static svf_coef beater(float snap, float rate) { return svf_make(400.f * exp2f(2.5f * snap), rate, 0.3f); }

/* 0 to 1 over the first two thousandths of a second, level at both ends: a skin takes a moment to move */
static inline float give(float t) {
    float x = t * 500.f;
    return x < 1.f ? x * x * (3.f - 2.f * x) : 1.f;
}

/* the six square waves of an analogue hat, their ratios to each other */
static const float metal[6] = {205.3f, 304.4f, 369.6f, 522.7f, 540.0f, 800.0f};

void synth_start(synth_voice *v, int model, const float *p, float vel, float rate, uint32_t seed) {
    memset(v, 0, sizeof *v);
    v->active = 1;
    v->model = model;
    float va = p[PP_VEL_AMP];
    v->gain = (1.f - va + va * vel * vel);
    v->tone = p[PP_TONE];
    v->snap = p[PP_SNAP];
    v->kill = 1.f;
    v->gate = 1.f;
    v->rng = seed ? seed : 0x2545F491u;
    float r = exp2f(p[PP_TUNE] / 12.f), d = p[PP_DECAY];
    for (int i = 0; i < 4; i++) v->env[i] = 1.f;
    switch (model) {
    case PRISMO_KIT_MODEL_KICK:
        v->f[0] = 50.f * r;
        v->ek[0] = fall(d, rate);              /* body */
        v->ek[1] = expf(-1.f / (0.035f * rate)); /* pitch */
        v->ek[2] = expf(-1.f / (0.004f * rate)); /* beater */
        v->bp = beater(v->snap, rate);
        break;
    case PRISMO_KIT_MODEL_SNARE:
        v->main_env = 1;
        v->f[0] = 180.f * r, v->f[1] = 330.f * r;
        v->ek[0] = fall(fminf(d, 0.6f) * 0.45f, rate); /* body */
        v->ek[1] = fall(d, rate);                        /* rattle */
        v->ek[2] = expf(-1.f / (0.008f * rate));         /* pitch */
        break;
    case PRISMO_KIT_MODEL_CLAP:
        v->main_env = 1;
        v->bp = svf_make((700.f + 1500.f * v->tone) * r, rate, 0.55f);
        v->span[0] = 0.006f + 0.012f * v->snap;
        v->ek[1] = fall(d, rate);
        break;
    case PRISMO_KIT_MODEL_HAT:
    case PRISMO_KIT_MODEL_CYMBAL: {
        int cym = model == PRISMO_KIT_MODEL_CYMBAL;
        for (int i = 0; i < 6; i++) v->f[i] = metal[i] * r * (cym ? 0.72f : 1.f) * 1.65f;
        v->bp = svf_make((cym ? 4500.f : 7000.f) * r * (0.7f + 0.6f * v->tone), rate, 0.35f);
        v->ek[0] = fall(d, rate);
        v->ek[1] = expf(-1.f / (0.004f * rate)); /* stick */
    } break;
    case PRISMO_KIT_MODEL_TOM:
        v->f[0] = 110.f * r;
        v->ek[0] = fall(d, rate);
        v->ek[1] = expf(-1.f / (0.06f * rate));
        v->ek[2] = expf(-1.f / (0.005f * rate)); /* stick */
        v->bp = beater(v->snap, rate);
        break;
    case PRISMO_KIT_MODEL_RIM:
        v->f[0] = 1700.f * r, v->f[1] = 470.f * r;
        v->ek[0] = fall(d, rate);
        v->ek[1] = fall(d * 0.6f, rate);
        v->ek[2] = expf(-1.f / (0.0015f * rate));
        break;
    case PRISMO_KIT_MODEL_COWBELL:
        v->main_env = 1;
        v->f[0] = 540.f * r, v->f[1] = 800.f * r;
        v->bp = svf_make(2600.f * r * (0.6f + 0.8f * v->tone), rate, 0.4f);
        v->ek[0] = expf(-1.f / (0.015f * rate));
        v->ek[1] = fall(d, rate);
        break;
    case PRISMO_KIT_MODEL_SHAKER:
        v->main_env = 1;
        v->span[0] = 0.002f + 0.03f * v->snap; /* the attack */
        v->ek[1] = fall(d, rate);
        break;
    default:
        v->active = 0;
    }
}

/* the correction that rounds off a step at phase t, for an oscillator moving dt per frame */
static inline float blep(float t, float dt) {
    if (t < dt) {
        t /= dt;
        return t + t - t * t - 1.f;
    }
    if (t > 1.f - dt) {
        t = (t - 1.f) / dt;
        return t * t + t + t + 1.f;
    }
    return 0.f;
}
/* +-1 square at phase p, band-limited (PolyBLEP) so the metal doesn't alias */
static inline float sq(float p, float dt) {
    float q = p + 0.5f;
    if (q >= 1.f) q -= 1.f;
    return (p < 0.5f ? 1.f : -1.f) + blep(p, dt) - blep(q, dt);
}

void synth_render(synth_voice *v, float *buf, int n, float rate) {
    const float dt = 1.f / rate, tau = 2.f * (float)M_PI;
    float out = 0.f;
    for (int i = 0; i < n && v->active; i++) {
        float t = v->t, e0 = v->env[0], e1 = v->env[1], e2 = v->env[2];
        switch (v->model) {
        case PRISMO_KIT_MODEL_KICK: {
            float f = v->f[0] * exp2f(4.f * v->tone * e1);
            v->ph[0] += f * dt;
            if (v->ph[0] >= 1.f) v->ph[0] -= 1.f;
            float body = sinf(tau * v->ph[0]);
            body = body * 1.15f / (1.f + 0.15f * fabsf(body)); /* a little round */
            float band, high, thud = svf_run(&v->bp, &v->z1, &v->z2, rnd(v), &band, &high);
            out = (body * e0 + v->snap * e2 * thud) * give(t);
        } break;
        case PRISMO_KIT_MODEL_SNARE: {
            float bend = 1.f + 0.5f * e2;
            v->ph[0] += v->f[0] * bend * dt, v->ph[1] += v->f[1] * bend * dt;
            if (v->ph[0] >= 1.f) v->ph[0] -= 1.f;
            if (v->ph[1] >= 1.f) v->ph[1] -= 1.f;
            float body = 0.6f * sinf(tau * v->ph[0]) + 0.4f * sinf(tau * v->ph[1]);
            float x = rnd(v);
            float hp = x - v->hp_prev; /* rattle: white noise, low end gone */
            v->hp_prev = x;
            v->lp += (0.25f + 0.7f * v->snap) * (hp - v->lp);
            out = body * e0 * (1.f - 0.7f * v->tone) * 0.9f + v->lp * e1 * (0.25f + 0.55f * v->tone);
        } break;
        case PRISMO_KIT_MODEL_CLAP: {
            float sp = v->span[0], env = 0.f;
            for (int b = 0; b < 4; b++) {
                float tb = t - b * sp;
                if (tb >= 0.f) env = fmaxf(env, expf(-tb / 0.005f));
            }
            if (t > 3.f * sp) env = fmaxf(env, 0.7f * e1);
            else v->env[1] = 1.f; /* the tail starts falling after the last clap */
            float band, high;
            svf_run(&v->bp, &v->z1, &v->z2, rnd(v), &band, &high);
            out = 2.2f * band * env;
        } break;
        case PRISMO_KIT_MODEL_HAT:
        case PRISMO_KIT_MODEL_CYMBAL: {
            float m = 0.f;
            for (int o = 0; o < 6; o++) {
                v->ph[o] += v->f[o] * dt;
                if (v->ph[o] >= 1.f) v->ph[o] -= 1.f;
                m += sq(v->ph[o], v->f[o] * dt);
            }
            m = m * (1.f / 6.f) * (1.f - 0.6f * v->snap) + rnd(v) * 0.6f * v->snap;
            float band, high;
            svf_run(&v->bp, &v->z1, &v->z2, m, &band, &high);
            float x = band - v->hp_prev; /* keep it out of the low mids */
            v->hp_prev = band;
            out = 1.6f * x * e0 + 0.2f * e1 * rnd(v) * v->snap;
        } break;
        case PRISMO_KIT_MODEL_TOM: {
            float f = v->f[0] * (1.f + 0.8f * v->tone * e1);
            v->ph[0] += f * dt;
            if (v->ph[0] >= 1.f) v->ph[0] -= 1.f;
            float band, high, thud = svf_run(&v->bp, &v->z1, &v->z2, rnd(v), &band, &high);
            out = (0.9f * sinf(tau * v->ph[0]) * e0 + v->snap * 0.7f * e2 * thud) * give(t);
        } break;
        case PRISMO_KIT_MODEL_RIM: {
            v->ph[0] += v->f[0] * dt, v->ph[1] += v->f[1] * dt;
            if (v->ph[0] >= 1.f) v->ph[0] -= 1.f;
            if (v->ph[1] >= 1.f) v->ph[1] -= 1.f;
            out = 0.6f * sinf(tau * v->ph[0]) * e1 * v->tone * 1.4f + 0.6f * sinf(tau * v->ph[1]) * e0 * (1.4f - v->tone) +
                  v->snap * 0.5f * e2 * rnd(v);
        } break;
        case PRISMO_KIT_MODEL_COWBELL: {
            v->ph[0] += v->f[0] * dt, v->ph[1] += v->f[1] * dt;
            if (v->ph[0] >= 1.f) v->ph[0] -= 1.f;
            if (v->ph[1] >= 1.f) v->ph[1] -= 1.f;
            float band, high;
            svf_run(&v->bp, &v->z1, &v->z2, 0.5f * (sq(v->ph[0], v->f[0] * dt) + sq(v->ph[1], v->f[1] * dt)), &band, &high);
            out = 1.1f * band * (0.6f * e0 * (0.5f + v->snap) + 0.4f * e1);
        } break;
        case PRISMO_KIT_MODEL_SHAKER: {
            float x = rnd(v), hp = x - v->hp_prev;
            v->hp_prev = x;
            v->lp += (0.15f + 0.8f * v->tone) * (hp - v->lp);
            float att = t < v->span[0] ? t / v->span[0] : 1.f;
            out = 0.7f * v->lp * att * e1;
        } break;
        default: out = 0.f;
        }
        for (int e = 0; e < 4; e++) v->env[e] *= v->ek[e] > 0.f ? v->ek[e] : 1.f;
        if (v->gate_k > 0.f) v->gate *= v->gate_k;
        float a = v->gain * v->gate;
        if (v->kill_step > 0.f) {
            v->kill -= v->kill_step;
            if (v->kill <= 0.f) v->kill = 0.f, v->active = 0;
            a *= v->kill;
        }
        out *= a;
        buf[2 * i] += out;
        buf[2 * i + 1] += out;
        v->t = t + dt;
        /* done once the longest envelope is out of earshot */
        if ((i & 63) == 0 && t > 0.05f && !(v->model == PRISMO_KIT_MODEL_CLAP && t <= 3.f * v->span[0]) &&
            v->env[v->main_env] * v->gate < 1e-5f)
            v->active = 0;
    }
}
