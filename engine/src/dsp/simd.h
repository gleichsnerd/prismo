/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* dsp/simd.h -- four floats (or four 32-bit integers) at a time, written once for every
 * target: GCC and Clang vector extensions become NEON on ARM, SSE on x86 and SIMD128 on
 * WebAssembly. Other compilers (MSVC), or PRISMO_NO_SIMD, get PE_SIMD 0 and the callers'
 * plain loops.
 *
 *   v4f x = v4f_load(p);      four floats from anywhere (no alignment)
 *   v4f_store(p, x);
 *   v4f_add_to(p, x);         p[0..3] += x
 *   v4u ramp = {0, 1, 2, 3};  integer lanes; +, *, >>, <<, & work lane by lane
 *   v4f f = v4u_to_f(u);      lane-wise conversion
 *   v4f_select(a < b, x, y);  per lane, x where a < b, else y
 */
#ifndef PRISMO_DSP_SIMD_H
#define PRISMO_DSP_SIMD_H

#include <stdint.h>

#if (defined(__GNUC__) || defined(__clang__)) && !defined(PRISMO_NO_SIMD)
#define PE_SIMD 1
typedef float v4f __attribute__((vector_size(16)));
typedef uint32_t v4u __attribute__((vector_size(16)));
typedef int32_t v4i __attribute__((vector_size(16)));  /* what comparisons give: all ones where true */
typedef float v4f_unaligned __attribute__((vector_size(16), aligned(4), may_alias));

/* through a 4-byte-aligned vector type, not memcpy: fortified builds turn memcpy into a call */
static inline v4f v4f_load(const float *p) { return *(const v4f_unaligned *)p; }
static inline void v4f_store(float *p, v4f x) { *(v4f_unaligned *)p = x; }
static inline void v4f_add_to(float *p, v4f x) { v4f_store(p, v4f_load(p) + x); }
static inline v4f v4f_splat(float a) { return (v4f){a, a, a, a}; }
static inline v4u v4u_splat(uint32_t a) { return (v4u){a, a, a, a}; }
static inline v4f v4u_to_f(v4u u) { return __builtin_convertvector(u, v4f); }
static inline v4u v4f_to_u(v4f f) { return __builtin_convertvector(f, v4u); } /* f >= 0, truncated */
/* where m (a comparison) is true, a; else b */
static inline v4f v4f_select(v4i m, v4f a, v4f b) {
    return (v4f)(((v4u)m & (v4u)a) | (~(v4u)m & (v4u)b));
}
/* four table reads: t[i[0]], t[i[1]], t[i[2]], t[i[3]] */
static inline v4f v4f_gather(const float *t, v4u i) { return (v4f){t[i[0]], t[i[1]], t[i[2]], t[i[3]]}; }
/* four pairs of neighbours: t[i] into *a and t[i + 1] into *b. Each pair is one read. */
typedef double v2d_ __attribute__((vector_size(16)));
typedef double pe_pair __attribute__((aligned(4), may_alias));
static inline void v4f_pairs(const float *t, v4u i, v4f *a, v4f *b) {
    const v4f x = (v4f)(v2d_){*(const pe_pair *)(t + i[0]), *(const pe_pair *)(t + i[1])};
    const v4f y = (v4f)(v2d_){*(const pe_pair *)(t + i[2]), *(const pe_pair *)(t + i[3])};
    *a = __builtin_shufflevector(x, y, 0, 2, 4, 6), *b = __builtin_shufflevector(x, y, 1, 3, 5, 7);
}
#else
#define PE_SIMD 0
#endif

#endif
