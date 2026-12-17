/* pk_dsp.h -- small helpers the bundled modules share. Optional for your
 * own modules: nothing in the engine depends on it. */
#ifndef PK_DSP_H
#define PK_DSP_H

#include <math.h>
#include <stdint.h>

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif
#define TINY 1e-18f /* keeps feedback paths out of slow denormal territory */
/* x * k for a value dying away, landing on zero instead of drifting into denormals (the engine
 * flushes them while it renders, but not every host does: a browser's WebAssembly can't) */
static inline float pk_fade(float x, float k) {
    x *= k;
    return (x > 1e-15f || x < -1e-15f) ? x : 0.f;
}

static inline float clampf(float v, float lo, float hi) {
    return v < lo ? lo : (v > hi ? hi : v);
}

/* xorshift32 noise, -1..1 */
static inline float pk_noise(uint32_t *s) {
    uint32_t x = *s;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *s = x;
    return (float)(int32_t)x * (1.f / 2147483648.f);
}

/* band-limited step correction for a phase t in 0..1 advancing dt per sample */
static inline float pk_blep(float t, float dt) {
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
static inline float pk_saw(float ph, float dt) { return 2.f * ph - 1.f - pk_blep(ph, dt); }
static inline float pk_pulse(float ph, float dt, float width) {
    float b = ph + 1.f - width;
    b -= floorf(b);
    return (ph < width ? 1.f : -1.f) + pk_blep(ph, dt) - pk_blep(b, dt);
}

/* a state-variable filter (topology-preserving), 12 dB/octave */
typedef struct pk_svf {
    float ic1, ic2;
} pk_svf;
/* g from cutoff, k from resonance 0..1 (1 rings) */
static inline float pk_svf_g(float hz, float sr) {
    float f = hz / sr;
    if (f > 0.49f) f = 0.49f;
    return tanf(3.14159265f * f);
}
static inline float pk_svf_k(float res) { return 2.f - 1.98f * (res < 0.f ? 0.f : (res > 1.f ? 1.f : res)); }
/* returns low-pass; *band and *high may be NULL */
static inline float pk_svf_run(pk_svf *f, float x, float g, float k, float *band, float *high) {
    float a1 = 1.f / (1.f + g * (g + k)), a2 = g * a1, a3 = g * a2;
    float v3 = x - f->ic2, v1 = a1 * f->ic1 + a2 * v3, v2 = f->ic2 + a2 * f->ic1 + a3 * v3;
    f->ic1 = 2.f * v1 - f->ic1 + 1e-18f;
    f->ic2 = 2.f * v2 - f->ic2 + 1e-18f;
    if (band) *band = v1;
    if (high) *high = x - k * v1 - v2;
    return v2;
}

static inline float pk_soft(float x) { /* cheap tanh: exact enough for saturation, never past +-1 */
    if (x > 3.f) return 1.f;
    if (x < -3.f) return -1.f;
    float x2 = x * x;
    return x * (27.f + x2) / (27.f + 9.f * x2);
}

#endif
