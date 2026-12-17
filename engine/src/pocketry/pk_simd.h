/* pk_simd.h -- four floats (or four 32-bit integers) at a time, written once for
 * every target: GCC and Clang vector extensions become NEON on the handheld's
 * Cortex-A53 and SSE on x86, and WebAssembly's SIMD128 when built with it.
 * Compilers without them (MSVC) get PK_SIMD 0 and the callers' plain loops.
 *
 *   pk_v4f x = pk_v4f_load(p);    four floats from anywhere (no alignment)
 *   pk_v4f_store(p, x);
 *   pk_v4f_add_to(p, x);          p[0..3] += x
 *   pk_v4u ramp = {0, 1, 2, 3};   integer lanes; +, *, >>, <<, & work lane by lane
 *   pk_v4f f = pk_v4u_to_f(u);    lane-wise conversion
 *   pk_v4f_select(a < b, x, y);   per lane, x where a < b, else y
 */
#ifndef PK_SIMD_H
#define PK_SIMD_H

#include <stdint.h>

#if (defined(__GNUC__) || defined(__clang__)) && !defined(PK_NO_SIMD)
#define PK_SIMD 1
typedef float pk_v4f __attribute__((vector_size(16)));
typedef uint32_t pk_v4u __attribute__((vector_size(16)));
typedef int32_t pk_v4i __attribute__((vector_size(16)));  /* what comparisons give: all ones where true */
typedef float pk_v4f_unaligned __attribute__((vector_size(16), aligned(4), may_alias));

/* through a 4-byte-aligned vector type, not memcpy: fortified builds turn memcpy into a call */
static inline pk_v4f pk_v4f_load(const float *p) { return *(const pk_v4f_unaligned *)p; }
static inline void pk_v4f_store(float *p, pk_v4f x) { *(pk_v4f_unaligned *)p = x; }
static inline void pk_v4f_add_to(float *p, pk_v4f x) { pk_v4f_store(p, pk_v4f_load(p) + x); }
static inline pk_v4f pk_v4f_splat(float a) { return (pk_v4f){a, a, a, a}; }
static inline pk_v4u pk_v4u_splat(uint32_t a) { return (pk_v4u){a, a, a, a}; }
static inline pk_v4f pk_v4u_to_f(pk_v4u u) { return __builtin_convertvector(u, pk_v4f); }
static inline pk_v4u pk_v4f_to_u(pk_v4f f) { return __builtin_convertvector(f, pk_v4u); } /* f >= 0, truncated */
/* where m (a comparison) is true, a; else b */
static inline pk_v4f pk_v4f_select(pk_v4i m, pk_v4f a, pk_v4f b) {
    return (pk_v4f)(((pk_v4u)m & (pk_v4u)a) | (~(pk_v4u)m & (pk_v4u)b));
}
/* four table reads: t[i[0]], t[i[1]], t[i[2]], t[i[3]] */
static inline pk_v4f pk_v4f_gather(const float *t, pk_v4u i) { return (pk_v4f){t[i[0]], t[i[1]], t[i[2]], t[i[3]]}; }
#else
#define PK_SIMD 0
#endif

#endif
