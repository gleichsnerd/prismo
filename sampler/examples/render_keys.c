/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* render_keys.c -- build a small multisampled instrument from tones made here (five roots,
 * two velocity layers crossfaded, two round robins each, a key-up thunk on release), play a
 * few bars of chords through it and write keys.wav.
 *
 *     make examples && build/render_keys    (writes keys.wav) */
#include "prismo_sampler.h"

#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define RATE 48000
#define BLOCK 256
#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

static uint32_t seed = 1;
static float noise(void) {
    seed ^= seed << 13, seed ^= seed >> 17, seed ^= seed << 5;
    return (float)(int32_t)seed / 2147483648.f;
}

/* a struck, decaying tone: `bright` sets how many partials, `take` nudges the details */
static float *tone(float note, float bright, int take, int frames) {
    float *x = calloc((size_t)frames * 2, sizeof(float));
    double hz = 440.0 * pow(2.0, (note - 69.0) / 12.0);
    for (int h = 1; h <= 12; h++) {
        double f = hz * h * (1.0 + 0.0004 * h * h); /* a little stretch, like a string */
        if (f > RATE * 0.45) break;
        double amp = pow(bright, h - 1) / h, decay = 1.5 + 4.0 / h + 0.3 * take;
        double detune = 1.0 + 0.0007 * (take ? 1 : -1);
        for (int c = 0; c < 2; c++) {
            double ph = 0.3 * h * (c + 1) + take, w = 2 * M_PI * f * (c ? detune : 1.0) / RATE;
            for (int i = 0; i < frames; i++)
                x[2 * i + c] += (float)(0.25 * amp * exp(-i / (decay * RATE)) * sin(w * i + ph));
        }
    }
    for (int i = 0; i < 64; i++) x[2 * i] *= i / 64.f, x[2 * i + 1] *= i / 64.f; /* no click */
    return x;
}

static float *thunk(int frames) {
    float *x = calloc((size_t)frames * 2, sizeof(float));
    float lp = 0;
    for (int i = 0; i < frames; i++) {
        lp += 0.05f * (noise() - lp);
        x[2 * i] = x[2 * i + 1] = 0.6f * lp * expf(-i / (0.02f * RATE));
    }
    return x;
}

static void put16(FILE *f, int v) { fputc(v & 255, f), fputc((v >> 8) & 255, f); }
static void put32(FILE *f, uint32_t v) { put16(f, (int)(v & 0xffff)), put16(f, (int)(v >> 16)); }
static int write_wav(const char *path, const float *x, int frames) {
    FILE *f = fopen(path, "wb");
    if (!f) return -1;
    fwrite("RIFF", 1, 4, f), put32(f, 36 + (uint32_t)frames * 4), fwrite("WAVEfmt ", 1, 8, f);
    put32(f, 16), put16(f, 1), put16(f, 2), put32(f, RATE), put32(f, RATE * 4), put16(f, 4), put16(f, 16);
    fwrite("data", 1, 4, f), put32(f, (uint32_t)frames * 4);
    for (int i = 0; i < 2 * frames; i++) {
        float v = x[i] < -1.f ? -1.f : (x[i] > 1.f ? 1.f : x[i]);
        put16(f, (int)lrintf(v * 32767.f));
    }
    return fclose(f);
}

int main(void) {
    prismo_sampler *s = prismo_sampler_new(RATE, BLOCK);
    int len = 3 * RATE;
    /* five roots, a soft and a hard layer, two takes of each */
    for (int r = 0; r < 5; r++) {
        float root = 36.f + 12.f * r;
        for (int layer = 0; layer < 2; layer++)
            for (int take = 0; take < 2; take++) {
                float *audio = tone(root, layer ? 0.75f : 0.4f, take, len);
                prismo_sampler_zone z;
                prismo_sampler_zone_init(&z, prismo_sampler_add_sample(s, audio, len, 2, RATE));
                free(audio);
                z.root = root;
                z.key_lo = r ? root - 6.f : 0.f, z.key_hi = r < 4 ? root + 7.f : 127.f;
                z.key_fade_lo = r ? 2.f : 0.f, z.key_fade_hi = r < 4 ? 2.f : 0.f;
                if (layer) z.vel_lo = 0.45f, z.vel_fade_lo = 0.2f;
                else z.vel_hi = 0.65f, z.vel_fade_hi = 0.2f;
                z.rr_group = 1 + r * 2 + layer;
                z.rr_slot = take + 1;
                prismo_sampler_add_zone(s, &z);
            }
    }
    float *t = thunk(RATE / 4);
    prismo_sampler_zone z;
    prismo_sampler_zone_init(&z, prismo_sampler_add_sample(s, t, RATE / 4, 2, RATE));
    z.trigger = PRISMO_SAMPLER_TRIGGER_RELEASE;
    z.key_track = 0.f;
    z.gain_db = -12.f;
    z.release_decay_db = 6.f;
    prismo_sampler_add_zone(s, &z);
    free(t);

    prismo_sampler_set_by_id(s, "amp_release", 0.4f);
    prismo_sampler_set_by_id(s, "vel_amp", 0.5f);
    prismo_sampler_set_by_id(s, "volume", -4.f);

    /* Am - F - C - G, a chord a bar at 90 BPM, the melody on top getting louder */
    static const int chords[4][4] = {{45, 57, 60, 64}, {41, 57, 60, 65}, {48, 55, 60, 64}, {43, 55, 59, 62}};
    static const int tune[8] = {76, 72, 77, 72, 79, 76, 74, 71};
    int bar = (int)(RATE * 60.0 / 90.0 * 4), frames = bar * 4 + RATE * 2;
    float *out = calloc((size_t)frames * 2, sizeof(float));
    for (int at = 0, b = -1, half = -1; at < frames; at += BLOCK) {
        int nb = at / bar, nh = at / (bar / 2);
        if (nh != half && nh < 8) {
            if (half >= 0) prismo_sampler_note_off(s, tune[half]);
            prismo_sampler_note_on(s, tune[nh], 0.35f + 0.08f * nh);
            half = nh;
        }
        if (nb != b) {
            if (b >= 0 && b < 4)
                for (int k = 0; k < 4; k++) prismo_sampler_note_off(s, chords[b][k]);
            if (nb < 4)
                for (int k = 0; k < 4; k++) prismo_sampler_note_on(s, chords[nb][k], 0.3f + 0.05f * k);
            b = nb;
        }
        if (half == 7 && at > bar * 4) prismo_sampler_note_off(s, tune[7]), half = 8;
        prismo_sampler_render(s, out + 2 * at, frames - at < BLOCK ? frames - at : BLOCK);
    }
    int rc = write_wav("keys.wav", out, frames);
    printf("%s keys.wav: %d zones, %d samples, %.1f s\n", rc ? "could not write" : "wrote", prismo_sampler_zone_count(s),
           prismo_sampler_sample_count(s), (double)frames / RATE);
    free(out);
    prismo_sampler_free(s);
    return rc ? 1 : 0;
}
