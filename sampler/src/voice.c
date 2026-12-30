/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* voice.c -- one voice playing one zone: pitch (with glide), reading the sample at that speed
 * from the right band-limited copy, looping (with a crossfade), the amp and filter envelopes,
 * and the filter. */
#include "internal.h"

#include <string.h>

/* ---- envelopes --------------------------------------------------------------------------
 * Linear attack, then decay and release that fall exponentially: -60 dB over the time set. */
#define ENV_FLOOR 1e-5f /* -100 dB: where a release counts as finished */

void env_set(env *e, float rate, float a, float h, float d, float su, float r) {
    e->step = a > 0.f ? 1.f / (a * rate) : 1.f;
    e->hold_left = (int)(h * rate);
    e->decay_k = expf(-6.9078f / (fmaxf(d, 1e-4f) * rate));
    e->release_k = expf(-6.9078f / (fmaxf(r, 1e-4f) * rate));
    e->sustain = su;
    e->stage = ENV_ATTACK;
    e->level = 0.f;
}

static inline float env_next(env *e) {
    switch (e->stage) {
    case ENV_ATTACK:
        e->level += e->step;
        if (e->level >= 1.f) {
            e->level = 1.f;
            e->stage = e->hold_left > 0 ? ENV_HOLD : ENV_DECAY;
        }
        break;
    case ENV_HOLD:
        if (--e->hold_left <= 0) e->stage = ENV_DECAY;
        break;
    case ENV_DECAY:
        e->level = e->sustain + (e->level - e->sustain) * e->decay_k;
        if (e->level - e->sustain < ENV_FLOOR) {
            e->level = e->sustain;
            e->stage = e->sustain > 0.f ? ENV_SUSTAIN : ENV_IDLE;
        }
        break;
    case ENV_SUSTAIN:
        break;
    case ENV_RELEASE:
        e->level *= e->release_k;
        if (e->level < ENV_FLOOR) {
            e->level = 0.f;
            e->stage = ENV_IDLE;
        }
        break;
    default:
        e->level = 0.f;
    }
    return e->level;
}

static void env_release(env *e) {
    if (e->stage != ENV_IDLE) e->stage = ENV_RELEASE;
}

/* a stage's length, once a zone has had its say */
static float seconds(float t) { return clampf(t, 0.f, 1000.f); }

/* ---- starting and stopping ---------------------------------------------------------------- */

void voice_start(prismo_sampler *s, voice *v, int zi, int note, float velocity, float gain) {
    const zone *z = &s->zones[zi];
    const sample *sm = &s->samples[z->z.sample];
    const float *P = s->values;
    memset(v, 0, sizeof *v);
    v->active = 1;
    v->zone = zi;
    v->smp = z->z.sample;
    v->note = note;
    v->key = (float)note;
    v->velocity = velocity;
    v->born = s->births++;
    v->choke_group = z->z.choke_group;
    const prismo_sampler_shape *sh = &z->shape;
    v->wait = (int)(clampf(sh->delay, 0.f, 60.f) * s->rate);
    float va = clampf(P[P_VEL_AMP] + sh->vel_amp, 0.f, 1.f);
    v->gain = gain * (1.f - va + va * velocity * velocity);
    v->kill = 1.f;

    double offset = (double)(P[P_START] + P[P_VEL_START] * velocity) * sm->rate;
    v->pos = z->start + offset;
    if (v->pos > z->end - 1) v->pos = z->end - 1;
    v->dir = 1;
    v->looping = z->z.loop_mode != PRISMO_SAMPLER_LOOP_OFF;
    v->in_loop = v->looping && v->pos >= z->loop_start && v->pos < z->loop_end;

    if (P[P_GLIDE] > 0.f && s->last_key >= 0.f) {
        v->glide = s->last_key - (float)note;
        v->glide_step = fabsf(v->glide) / (P[P_GLIDE] * s->rate);
    }
#define TIMES(to) routes_time(s, z, note, velocity, PRISMO_SAMPLER_TO_##to)
    env_set(&v->amp, s->rate, seconds((P[P_AMP_A] + sh->amp_attack) * TIMES(ATTACK)),
            seconds((P[P_AMP_H] + sh->amp_hold) * TIMES(HOLD)), seconds(P[P_AMP_D] * sh->amp_decay * TIMES(DECAY)),
            clampf(P[P_AMP_S] + sh->amp_sustain, 0.f, 1.f), seconds(P[P_AMP_R] * sh->amp_release * TIMES(RELEASE)));
    env_set(&v->fenv, s->rate, seconds((P[P_FENV_A] + sh->fenv_attack) * TIMES(FENV_ATTACK)), 0.f,
            seconds(P[P_FENV_D] * sh->fenv_decay * TIMES(FENV_DECAY)), clampf(P[P_FENV_S] + sh->fenv_sustain, 0.f, 1.f),
            seconds(P[P_FENV_R] * sh->fenv_release * TIMES(FENV_RELEASE)));
#undef TIMES
    if (z->moves || z->route_count) {
        const prismo_sampler_motion *m = &z->motion;
        env_set(&v->penv, s->rate, seconds(m->penv_attack), seconds(m->penv_hold), seconds(m->penv_decay),
                clampf(m->penv_sustain, 0.f, 1.f), seconds(m->penv_release));
        v->penv_wait = (int)(seconds(m->penv_delay) * s->rate);
        v->lfo_age = 0.f;
        memset(v->lfo_phase, 0, sizeof v->lfo_phase);
        routes_sum(s, z, note, velocity, v->to);
        memcpy(v->now, v->to, sizeof v->now);
        v->heard = s->turns;
        v->settled = 1;
        v->moved_level = v->to[PRISMO_SAMPLER_TO_LEVEL];
    }
    reader_drop(&v->rd);
}

/* the zone it's playing is about to become `z`: loop, or stop looping, as that one says */
void voice_rezone(voice *v, const zone *z) {
    int mode = z->z.loop_mode;
    v->looping = mode != PRISMO_SAMPLER_LOOP_OFF && !(mode == PRISMO_SAMPLER_LOOP_SUSTAIN && v->released);
    v->in_loop = v->looping && (v->in_loop || (v->pos >= z->loop_start && v->pos < z->loop_end));
    if (mode != PRISMO_SAMPLER_LOOP_PINGPONG) v->dir = 1;
}

void voice_release(prismo_sampler *s, voice *v) {
    if (!v->active || v->released) return;
    v->released = 1;
    if (s->zones[v->zone].z.loop_mode == PRISMO_SAMPLER_LOOP_SUSTAIN) v->looping = 0;
    env_release(&v->amp);
    env_release(&v->fenv);
    env_release(&v->penv);
}

void voice_kill(prismo_sampler *s, voice *v) {
    if (v->active && v->kill_step == 0.f) v->kill_step = 1.f / (KILL_SECONDS * s->rate);
}

/* ---- what moves it ------------------------------------------------------------------------- */

typedef struct moved {
    float pitch, cutoff, resonance, fenv;
    float level, step; /* as the step begins, and what it goes up by each frame */
    float l, r;        /* balance */
} moved;

/* from -1 to 1, beginning at 0 on the way up */
static float wave_at(int wave, float x) {
    switch (wave) {
    case PRISMO_SAMPLER_WAVE_TRIANGLE: return x < 0.25f ? 4.f * x : x < 0.75f ? 2.f - 4.f * x : 4.f * x - 4.f;
    case PRISMO_SAMPLER_WAVE_SQUARE: return x < 0.5f ? 1.f : -1.f;
    case PRISMO_SAMPLER_WAVE_SAW: return x < 0.5f ? 2.f * x : 2.f * x - 2.f;
    default: return sinf(2.f * (float)M_PI * x);
    }
}

/* where a voice's LFOs, pitch envelope and routes have it for the next `n` frames */
static void voice_move(prismo_sampler *s, voice *v, const zone *z, int n, moved *m) {
    enum { LFOS = PRISMO_SAMPLER_LFOS };
    if (v->heard != s->turns) {
        routes_sum(s, z, v->note, v->velocity, v->to);
        v->heard = s->turns;
        v->settled = 0;
    }
    if (!v->settled) {
        float k = 1.f - expf(-(float)n / (0.01f * s->rate)), far = 0.f;
        for (int i = 0; i < SUMS; i++) {
            float d = v->to[i] - v->now[i];
            v->now[i] = fabsf(d) < 1e-5f ? v->to[i] : v->now[i] + d * k;
            far += fabsf(v->to[i] - v->now[i]);
        }
        v->settled = far == 0.f;
    }
    const float *now = v->now;
    m->pitch = now[PRISMO_SAMPLER_TO_PITCH];
    m->cutoff = now[PRISMO_SAMPLER_TO_CUTOFF];
    m->resonance = now[PRISMO_SAMPLER_TO_RESONANCE];
    m->fenv = now[PRISMO_SAMPLER_TO_FENV];
    float pan = clampf(now[PRISMO_SAMPLER_TO_PAN], -1.f, 1.f), db = 0.f;
    m->l = pan > 0.f ? 1.f - pan : 1.f;
    m->r = pan < 0.f ? 1.f + pan : 1.f;

    float dt = (float)n / s->rate;
    v->lfo_age += dt;
    for (int i = 0; i < LFOS && z->moves; i++) {
        const prismo_sampler_lfo *f = &z->motion.lfo[i];
        float t = v->lfo_age - f->delay;
        if (t <= 0.f) continue;
        v->lfo_phase[i] += fminf(dt, t) * clampf(f->rate + now[PRISMO_SAMPLER_TO_LFO_RATE + i], 0.f, 200.f);
        v->lfo_phase[i] -= floorf(v->lfo_phase[i]);
        float x = wave_at(f->wave, v->lfo_phase[i]) * (f->fade > t ? t / f->fade : 1.f);
        m->pitch += x * (f->pitch + now[PRISMO_SAMPLER_TO_LFO_PITCH + i]);
        m->cutoff += x * (f->cutoff + now[PRISMO_SAMPLER_TO_LFO_CUTOFF + i]);
        db += x * (f->level + now[PRISMO_SAMPLER_TO_LFO_LEVEL + i]);
    }
    float bends = z->motion.penv_amount + now[PRISMO_SAMPLER_TO_PENV];
    if (bends != 0.f) {
        m->pitch += bends * v->penv.level;
        for (int i = 0; i < n; i++) {
            if (v->penv_wait > 0 && v->penv.stage != ENV_RELEASE)
                v->penv_wait--;
            else
                env_next(&v->penv);
        }
    }
    float level = now[PRISMO_SAMPLER_TO_LEVEL] * (db != 0.f ? db_to_gain(clampf(db, -96.f, 24.f)) : 1.f);
    m->level = v->moved_level;
    m->step = (level - m->level) / (float)n;
    v->moved_level = level;
}

/* ---- rendering ---------------------------------------------------------------------------- */

/* one frame at `pos`, crossfading into the loop start over the last loop_fade frames */
static inline void read_frame(prismo_sampler *s, voice *v, const zone *z, const sample *sm, int lv, int hq,
                              float *l, float *r) {
    sample_read(s, sm, &v->rd, v->pos, lv, hq, l, r);
    int fade = z->loop_fade;
    if (fade > 0 && v->looping && v->dir > 0 && z->z.loop_mode != PRISMO_SAMPLER_LOOP_PINGPONG) {
        double from = (double)(z->loop_end - fade);
        if (v->pos >= from && v->pos < z->loop_end) {
            float t = (float)((v->pos - from) / fade), bl, br;
            sample_read(s, sm, &v->rd, v->pos - (z->loop_end - z->loop_start), lv, hq, &bl, &br);
            *l += (bl - *l) * t;
            *r += (br - *r) * t;
        }
    }
}

/* move on by `step` frames, looping, and stop at the end */
static inline void advance(voice *v, const zone *z, double step) {
    v->pos += step * v->dir;
    int mode = z->z.loop_mode;
    if (v->looping) {
        if (!v->in_loop && v->pos >= z->loop_start && v->pos < z->loop_end) v->in_loop = 1;
        if (v->in_loop) {
            double ls = z->loop_start, le = z->loop_end;
            if (mode == PRISMO_SAMPLER_LOOP_PINGPONG) {
                if (v->dir > 0 && v->pos >= le) v->pos = 2.0 * (le - 1.0) - v->pos, v->dir = -1; /* about the last frame */
                if (v->dir < 0 && v->pos < ls) v->pos = 2.0 * ls - v->pos, v->dir = 1; /* about the first */
                if (v->pos < ls || v->pos >= le) v->pos = ls; /* a step longer than the loop */
            } else if (v->pos >= le) {
                v->pos = ls + fmod(v->pos - le, le - ls);
            }
        }
    }
    if (v->pos >= z->end || v->pos < 0.0) v->active = 0;
}

void voice_render(prismo_sampler *s, voice *v, float *L, float *R, int frames) {
    const zone *z = &s->zones[v->zone];
    const sample *sm = &s->samples[v->smp];
    const float *P = s->values;
    const int hq = (int)P[P_QUALITY] == QUALITY_HIGH;
    const int ftype = (int)P[P_FILTER];
    const double conv = (double)sm->rate / s->rate;
    const float note_pitch =
        clampf(z->z.key_track * ((float)v->note - z->z.root) + z->z.tune, -240.f, 240.f) + s->key_tune[v->note & 127];
    const float gain = v->gain * z->gain;
    const float pl = z->pan_l, pr = z->pan_r;
    const prismo_sampler_shape *sh = &z->shape;
    const int moves = z->moves || z->route_count;

    if (v->wait > 0) {
        /* let go of (or cut) before it began: it never does */
        if (v->released || v->kill_step > 0.f) {
            v->active = 0;
            return;
        }
        int w = v->wait < frames ? v->wait : frames;
        v->wait -= w, L += w, R += w, frames -= w;
    }
    for (int off = 0, j = 0; off < frames && v->active; off += SUB, j++) {
        int n = frames - off < SUB ? frames - off : SUB;
        /* pitch for this step */
        if (v->glide != 0.f) {
            float d = v->glide_step * n;
            v->glide = fabsf(v->glide) <= d ? 0.f : v->glide - (v->glide > 0.f ? d : -d);
        }
        moved mv = {0};
        if (moves) voice_move(s, v, z, n, &mv);
        double ratio = conv * exp2((double)(note_pitch + s->sub_tune[j] + v->glide + clampf(mv.pitch, -96.f, 96.f)) / 12.0);
        int lv = hq ? sample_level_for(sm, ratio) : 0;
        /* the filter for this step */
        svf_coef fc;
        if (ftype != FILTER_OFF) {
            float oct = P[P_KEY_TRACK] * ((float)v->note - 60.f) / 12.f + P[P_VEL_CUTOFF] * (v->velocity - 1.f) +
                        (P[P_FENV_AMOUNT] + sh->fenv_amount + mv.fenv) * v->fenv.level + sh->cutoff + mv.cutoff;
            fc = svf_make(s->sub_cut[j] * exp2f(clampf(oct, -12.f, 12.f)), s->rate,
                          clampf(s->smooth[P_RESONANCE] + sh->resonance + mv.resonance, 0.f, 1.f));
        }
        for (int i = off; i < off + n; i++) {
            float l, r;
            read_frame(s, v, z, sm, lv, hq, &l, &r);
            if (ftype != FILTER_OFF) {
                float bl, hl, br, hr;
                float lo_l = svf_run(&fc, &v->z1[0][0], &v->z2[0][0], l, &bl, &hl);
                float lo_r = svf_run(&fc, &v->z1[0][1], &v->z2[0][1], r, &br, &hr);
                switch (ftype) {
                case FILTER_LP12: l = lo_l, r = lo_r; break;
                case FILTER_LP24: {
                    float b2, h2;
                    l = svf_run(&fc, &v->z1[1][0], &v->z2[1][0], lo_l, &b2, &h2);
                    r = svf_run(&fc, &v->z1[1][1], &v->z2[1][1], lo_r, &b2, &h2);
                } break;
                case FILTER_HP12: l = hl, r = hr; break;
                case FILTER_BP12: l = bl, r = br; break;
                default: l = lo_l + hl, r = lo_r + hr; break; /* notch */
                }
            }
            float a = env_next(&v->amp) * gain;
            env_next(&v->fenv);
            if (v->kill_step > 0.f) {
                v->kill -= v->kill_step;
                if (v->kill <= 0.f) v->active = 0, v->kill = 0.f;
                a *= v->kill;
            }
            if (moves) {
                a *= mv.level += mv.step;
                l *= mv.l, r *= mv.r;
            }
            L[i] += l * a * pl;
            R[i] += r * a * pr;
            advance(v, z, ratio);
            if (v->amp.stage == ENV_IDLE) v->active = 0;
            if (!v->active) break;
        }
    }
}
