/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* osc/render.c -- an oscillator's samples: wavetable reads (SIMD where plain) and sample playback */
#include "osc/osc.h"

/* One oscillator's next n samples, every copy summed into L and R (added to), and its own mono
 * sum (for others' FM, AM and RING) into mono. src: the block of what FM, AM and RING take. */
void pe_osc_block(prism *m, pvoice *v, int w, const osc_now *o, int n, const float *src, float *L, float *R,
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
#if PK_SIMD
                { /* four samples at once: four phases a step apart, the reads lane by lane */
                    const pk_v4u step = pk_v4u_splat(inc * 4u), m4 = pk_v4u_splat(msk), one = pk_v4u_splat(1u);
                    const pk_v4f vff = pk_v4f_splat(ff), vla = pk_v4f_splat(la), vra = pk_v4f_splat(ra),
                                 vma = pk_v4f_splat(ma), vsc = pk_v4f_splat(scale);
                    pk_v4u p4 = pk_v4u_splat(ph) + (pk_v4u){0u, inc, 2u * inc, 3u * inc};
                    for (; i + 4 <= n; i += 4) {
                        pk_v4u i0 = p4 >> sh, i1 = (i0 + one) & m4;
                        pk_v4f fr = pk_v4u_to_f((p4 << lg) >> 8) * vsc;
                        pk_v4f a0 = pk_v4f_gather(ta, i0), a1 = pk_v4f_gather(ta, i1);
                        pk_v4f b0 = pk_v4f_gather(tb, i0), b1 = pk_v4f_gather(tb, i1);
                        pk_v4f a = a0 + (a1 - a0) * fr, b = b0 + (b1 - b0) * fr;
                        pk_v4f s = a + (b - a) * vff;
                        pk_v4f_add_to(L + i, s * vla);
                        pk_v4f_add_to(R + i, s * vra);
                        pk_v4f_add_to(mono + i, s * vma);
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
#if PK_SIMD
                /* four at once unless a sample needs the one before it: SELF FM, or a LOW/HIGH-PASS out */
                const int stateful = o->self_fm != 0.f || o->eo != 0.f || (o->outwarp && (o->wm[0] == W_LP || o->wm[0] == W_HP ||
                                                                          o->wm[1] == W_LP || o->wm[1] == W_HP));
                if (!stateful) {
                    const pk_v4u step = pk_v4u_splat(inc * 4u), m4 = pk_v4u_splat(msk), one = pk_v4u_splat(1u);
                    const pk_v4f vff = pk_v4f_splat(ff), vla = pk_v4f_splat(la), vra = pk_v4f_splat(ra),
                                 vma = pk_v4f_splat(ma), vsc = pk_v4f_splat(scale), vlen = pk_v4f_splat(len),
                                 zero = pk_v4f_splat(0.f), vone = pk_v4f_splat(1.f);
                    const pk_v4u lut_top = pk_v4u_splat(LUT_N - 1);
                    pk_v4u p4 = pk_v4u_splat(ph) + (pk_v4u){0u, inc, 2u * inc, 3u * inc};
                    for (; i + 4 <= n; i += 4) {
                        pk_v4u qq = p4;
                        if (o->fm != 0.f) { /* the phase moved by src, as a share of a cycle wrapped to 0..1 */
                            pk_v4f f = pk_v4f_splat(o->fm) * pk_v4f_load(src + i) + pk_v4f_splat(64.f);
                            f -= pk_v4u_to_f(pk_v4f_to_u(f));
                            qq += pk_v4f_to_u(f * pk_v4f_splat(4294967040.f));
                        }
                        pk_v4f q = pk_v4u_to_f(qq >> 8) * vsc, mask = vone;
                        for (int k = 0; k < 2; k++) {
                            if (o->lut[k]) {
                                pk_v4f x = q * pk_v4f_splat((float)LUT_N);
                                pk_v4u j = pk_v4f_to_u(x);
                                j = (pk_v4u)pk_v4f_select((pk_v4i)(j > lut_top), (pk_v4f)lut_top, (pk_v4f)j);
                                pk_v4f l0 = pk_v4f_gather(o->lut[k], j), l1 = pk_v4f_gather(o->lut[k], j + one);
                                q = l0 + (l1 - l0) * (x - pk_v4u_to_f(j));
                            } else if (o->sync[k] != 0.f) {
                                q *= pk_v4f_splat(o->sync[k]);
                                q -= pk_v4u_to_f(pk_v4f_to_u(q));
                            } else if (o->pwm[k] != 0.f) {
                                pk_v4i in = q < pk_v4f_splat(o->pwm[k]);
                                q = pk_v4f_select(in, q / pk_v4f_splat(o->pwm[k]), zero);
                                mask = pk_v4f_select(in, mask, zero);
                            } else if (o->flip[k] != 0.f) {
                                mask = pk_v4f_select(q > pk_v4f_splat(o->flip[k]), -mask, mask);
                            }
                        }
                        pk_v4f x = q * vlen;
                        pk_v4u ix = pk_v4f_to_u(x), i0 = ix & m4, i1 = (i0 + one) & m4;
                        pk_v4f fr = x - pk_v4u_to_f(ix);
                        pk_v4f a0 = pk_v4f_gather(ta, i0), a1 = pk_v4f_gather(ta, i1);
                        pk_v4f b0 = pk_v4f_gather(tb, i0), b1 = pk_v4f_gather(tb, i1);
                        pk_v4f a = a0 + (a1 - a0) * fr, b = b0 + (b1 - b0) * fr;
                        pk_v4f s = (a + (b - a) * vff) * mask;
                        if (o->outwarp) {
                            float t[4];
                            pk_v4f_store(t, s);
                            for (int k = 0; k < 4; k++) {
                                t[k] = warp_out(o->wm[0], o->wa[0], t[k], src[i + k], &ws[0], o->lp_a);
                                t[k] = warp_out(o->wm[1], o->wa[1], t[k], src[i + k], &ws[0], o->lp_a);
                            }
                            s = pk_v4f_load(t);
                        }
                        ws[1] = s[3];
                        pk_v4f_add_to(L + i, s * vla);
                        pk_v4f_add_to(R + i, s * vra);
                        pk_v4f_add_to(mono + i, s * vma);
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
