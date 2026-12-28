/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* osc/render.c -- an oscillator's samples: wavetable reads (SIMD where plain) and sample playback */
#include "osc/osc.h"

/* One oscillator's next n samples, every copy summed into L and R (added to), and its own mono
 * sum (for others' FM, AM and RING) into mono. src: the block of what FM, AM and RING take. */
void pe_osc_block(engine *m, pvoice *v, int w, const osc_now *o, int n, const float *src, float *L, float *R,
                      float *mono) {
    const float scale = 1.f / 16777216.f; /* 2^-24: the top 24 bits of a phase as 0..1 */
    for (int i = 0; i < n; i++) mono[i] = 0.f;
    for (int u = 0; u < o->n; u++) {
        float *ws = v->wst[w][u];
        const float la = o->l_amp[u], ra = o->r_amp[u], ma = 0.5f * (la + ra);
        if (o->kind == 1) {
            const float *ta = o->ta, *tb = o->tb, ff = o->ff;
            const int lg = o->lenlog, sh = 32 - lg;
            const uint32_t msk = (1u << lg) - 1u, inc = o->inc32[u];
            uint32_t ph = v->ph32[w][u];
            if (o->plain) { /* the common case: straight reads */
                int i = 0;
#if PE_SIMD
                { /* four samples at once: four phases a step apart, the reads lane by lane */
                    const v4u step = v4u_splat(inc * 4u), m4 = v4u_splat(msk), one = v4u_splat(1u);
                    const v4f vff = v4f_splat(ff), vla = v4f_splat(la), vra = v4f_splat(ra),
                                 vma = v4f_splat(ma), vsc = v4f_splat(scale);
                    v4u p4 = v4u_splat(ph) + (v4u){0u, inc, 2u * inc, 3u * inc};
                    if (o->mixed)
                        for (; i + 4 <= n; i += 4) {
                            v4f a0, a1;
                            v4f_pairs(o->mixed, p4 >> sh, &a0, &a1);
                            const v4f s = a0 + (a1 - a0) * (v4u_to_f((p4 << lg) >> 8) * vsc);
                            v4f_add_to(L + i, s * vla);
                            v4f_add_to(R + i, s * vra);
                            v4f_add_to(mono + i, s * vma);
                            p4 += step;
                        }
                    for (; i + 4 <= n; i += 4) {
                        v4u i0 = p4 >> sh, i1 = (i0 + one) & m4;
                        v4f fr = v4u_to_f((p4 << lg) >> 8) * vsc;
                        v4f a0 = v4f_gather(ta, i0), a1 = v4f_gather(ta, i1);
                        v4f b0 = v4f_gather(tb, i0), b1 = v4f_gather(tb, i1);
                        v4f a = a0 + (a1 - a0) * fr, b = b0 + (b1 - b0) * fr;
                        v4f s = a + (b - a) * vff;
                        v4f_add_to(L + i, s * vla);
                        v4f_add_to(R + i, s * vra);
                        v4f_add_to(mono + i, s * vma);
                        p4 += step;
                    }
                    ph += inc * (uint32_t)i;
                }
#endif
                for (; i < n; i++) {
                    uint32_t i0 = ph >> sh, i1 = (i0 + 1u) & msk;
                    float fr = (float)((ph << lg) >> 8) * scale;
                    float a = ta[i0] + (ta[i1] - ta[i0]) * fr, b = tb[i0] + (tb[i1] - tb[i0]) * fr;
                    float s = a + (b - a) * ff;
                    L[i] += s * la, R[i] += s * ra, mono[i] += s * ma;
                    ph += inc;
                }
            } else {
                const float len = (float)(1 << lg);
                int i = 0;
#if PE_SIMD
                /* four at once unless a sample needs the one before it: SELF FM, or a LOW/HIGH-PASS out */
                const int stateful = o->self_fm != 0.f || o->eo != 0.f || (o->outwarp && (o->wm[0] == W_LP || o->wm[0] == W_HP ||
                                                                          o->wm[1] == W_LP || o->wm[1] == W_HP));
                if (!stateful) {
                    const v4u step = v4u_splat(inc * 4u), m4 = v4u_splat(msk), one = v4u_splat(1u);
                    const v4f vff = v4f_splat(ff), vla = v4f_splat(la), vra = v4f_splat(ra),
                                 vma = v4f_splat(ma), vsc = v4f_splat(scale), vlen = v4f_splat(len),
                                 zero = v4f_splat(0.f), vone = v4f_splat(1.f);
                    const v4u lut_top = v4u_splat(LUT_N - 1);
                    v4u p4 = v4u_splat(ph) + (v4u){0u, inc, 2u * inc, 3u * inc};
                    for (; i + 4 <= n; i += 4) {
                        v4u qq = p4;
                        if (o->fm != 0.f) { /* the phase moved by src, as a share of a cycle wrapped to 0..1 */
                            v4f f = v4f_splat(o->fm) * v4f_load(src + i) + v4f_splat(64.f);
                            f -= v4u_to_f(v4f_to_u(f));
                            qq += v4f_to_u(f * v4f_splat(4294967040.f));
                        }
                        v4f q = v4u_to_f(qq >> 8) * vsc, mask = vone;
                        for (int k = 0; k < 2; k++) {
                            if (o->lut[k]) {
                                v4f x = q * v4f_splat((float)LUT_N);
                                v4u j = v4f_to_u(x);
                                j = (v4u)v4f_select((v4i)(j > lut_top), (v4f)lut_top, (v4f)j);
                                v4f l0 = v4f_gather(o->lut[k], j), l1 = v4f_gather(o->lut[k], j + one);
                                q = l0 + (l1 - l0) * (x - v4u_to_f(j));
                            } else if (o->sync[k] != 0.f) {
                                q *= v4f_splat(o->sync[k]);
                                q -= v4u_to_f(v4f_to_u(q));
                            } else if (o->pwm[k] != 0.f) {
                                v4i in = q < v4f_splat(o->pwm[k]);
                                q = v4f_select(in, q / v4f_splat(o->pwm[k]), zero);
                                mask = v4f_select(in, mask, zero);
                            } else if (o->flip[k] != 0.f) {
                                mask = v4f_select(q > v4f_splat(o->flip[k]), -mask, mask);
                            }
                        }
                        v4f x = q * vlen;
                        v4u ix = v4f_to_u(x), i0 = ix & m4, i1 = (i0 + one) & m4;
                        v4f fr = x - v4u_to_f(ix);
                        v4f s;
                        if (o->mixed) {
                            v4f a0, a1;
                            v4f_pairs(o->mixed, i0, &a0, &a1);
                            s = (a0 + (a1 - a0) * fr) * mask;
                        } else {
                            v4f a0 = v4f_gather(ta, i0), a1 = v4f_gather(ta, i1);
                            v4f b0 = v4f_gather(tb, i0), b1 = v4f_gather(tb, i1);
                            v4f a = a0 + (a1 - a0) * fr, b = b0 + (b1 - b0) * fr;
                            s = (a + (b - a) * vff) * mask;
                        }
                        if (o->outwarp) {
                            float t[4];
                            v4f_store(t, s);
                            for (int k = 0; k < 4; k++) {
                                t[k] = warp_out(o->wm[0], o->wa[0], t[k], src[i + k], &ws[0], o->lp_a);
                                t[k] = warp_out(o->wm[1], o->wa[1], t[k], src[i + k], &ws[0], o->lp_a);
                            }
                            s = v4f_load(t);
                        }
                        ws[1] = s[3];
                        v4f_add_to(L + i, s * vla);
                        v4f_add_to(R + i, s * vra);
                        v4f_add_to(mono + i, s * vma);
                        p4 += step;
                    }
                    ph += inc * (uint32_t)i;
                }
#endif
                for (; i < n; i++) {
                    uint32_t qq = ph; /* FM in fixed point: the wrap comes free */
                    if (o->fm != 0.f) qq += (uint32_t)(int64_t)(o->fm * src[i] * 4294967296.f);
                    if (o->self_fm != 0.f) qq += (uint32_t)(int64_t)(o->self_fm * ws[1] * 4294967296.f);
                    float q = (float)(qq >> 8) * scale, mask = 1.f;
                    for (int k = 0; k < 2; k++) {
                        if (o->lut[k]) {
                            float x = q * LUT_N;
                            int j = (int)x;
                            if (j >= LUT_N) j = LUT_N - 1;
                            q = o->lut[k][j] + (o->lut[k][j + 1] - o->lut[k][j]) * (x - (float)j);
                        } else if (o->sync[k] != 0.f) {
                            q *= o->sync[k];
                            q -= (float)(int)q;
                        } else if (o->pwm[k] != 0.f) {
                            if (q < o->pwm[k]) q /= o->pwm[k];
                            else mask = 0.f, q = 0.f;
                        } else if (o->flip[k] != 0.f && q > o->flip[k]) {
                            mask = -mask;
                        }
                    }
                    float s = 0.f;
                    if (mask != 0.f) {
                        float x = q * len;
                        uint32_t ix = (uint32_t)x, i0 = ix & msk, i1 = (i0 + 1u) & msk;
                        float fr = x - (float)ix;
                        float a = ta[i0] + (ta[i1] - ta[i0]) * fr, b = tb[i0] + (tb[i1] - tb[i0]) * fr;
                        s = (a + (b - a) * ff) * mask;
                        if (o->eo != 0.f) { /* the cycle half a turn on: added, the odd harmonics cancel */
                            float x2 = x + 0.5f * len;
                            uint32_t j = (uint32_t)x2, j0 = j & msk, j1 = (j0 + 1u) & msk;
                            float f2 = x2 - (float)j;
                            float a2 = ta[j0] + (ta[j1] - ta[j0]) * f2, b2 = tb[j0] + (tb[j1] - tb[j0]) * f2;
                            s = (s + o->eo * (a2 + (b2 - a2) * ff) * mask) / (1.f + fabsf(o->eo));
                        }
                    }
                    if (o->outwarp) {
                        s = warp_out(o->wm[0], o->wa[0], s, src[i], &ws[0], o->lp_a);
                        s = warp_out(o->wm[1], o->wa[1], s, src[i], &ws[0], o->lp_a);
                    }
                    ws[1] = s;
                    L[i] += s * la, R[i] += s * ra, mono[i] += s * ma;
                    ph += inc;
                }
            }
            v->ph32[w][u] = ph;
        } else if (o->kind == 3) {
            if (u > 0) break;
            pe_grain_block(m, v, w, o, n, L, R, mono);
        } else {
            if (v->done[w][u]) continue;
            const psample *sm = &m->smp[w];
            const int wide = sm->side || sm->side_stream >= 0;
            double p = v->ph[w][u];
            for (int i = 0; i < n; i++) {
                float s = smp_read(m, sm, &v->rd[w][u], o->z, p);
                if (wide) { /* a stereo recording: its side goes out left and against it right, as it was */
                    float d = side_read(m, sm, &v->rs[w][u], o->z, p) * ma;
                    L[i] += d, R[i] -= d;
                }
                double inc = o->inc[u];
                if (o->fm != 0.f) inc *= 1.0 + 2.0 * o->fm * src[i];
                p += v->dir[w][u] >= 0 ? inc : -inc;
                if (o->loop == 1 && p >= o->le) {
                    p -= o->le - o->ls;
                } else if (o->loop == 2) {
                    if (p >= o->le) p = o->le - (p - o->le), v->dir[w][u] = -1;
                    else if (p <= o->ls && v->dir[w][u] < 0) p = o->ls + (o->ls - p), v->dir[w][u] = 1;
                } else if (p >= o->z->len - 1) {
                    v->done[w][u] = 1;
                    break;
                }
                if (o->outwarp) {
                    s = warp_out(o->wm[0], o->wa[0], s, src[i], &ws[0], o->lp_a);
                    s = warp_out(o->wm[1], o->wa[1], s, src[i], &ws[0], o->lp_a);
                }
                L[i] += s * la, R[i] += s * ra, mono[i] += s * ma;
            }
            v->ph[w][u] = p;
        }
    }
    if (o->amp > 0.f)
        for (int i = 0; i < n; i++) mono[i] /= o->amp;
}
