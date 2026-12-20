/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* render_beat.c -- program two patterns on the starter kit (swing, ghost notes, flams,
 * ratchets, a hat that only sometimes plays), play the first twice and the second twice,
 * and write beat.wav.
 *
 *     make examples && build/render_beat    (writes beat.wav) */
#include "prismo_kit.h"

#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define RATE 48000
#define BLOCK 512

enum { KICK, RIM, SNARE, CLAP, CHAT, OHAT, LTOM, MTOM, HTOM, CRASH, RIDE, BELL, SHAKER, BOOM, SNARE2, PHAT };

static void hit(prismo_kit *k, int pattern, int pad, int step, float vel) {
    prismo_kit_step s = {vel, 1.f, 0, 1, 0.f};
    prismo_kit_set_step(k, pattern, pad, step, &s);
}
static void hit_with(prismo_kit *k, int pattern, int pad, int step, float vel, float chance, int flam, int ratchet) {
    prismo_kit_step s = {vel, chance, flam, ratchet, 0.f};
    prismo_kit_set_step(k, pattern, pad, step, &s);
}

static void put16(FILE *f, int v) { fputc(v & 255, f), fputc((v >> 8) & 255, f); }
static void put32(FILE *f, uint32_t v) { put16(f, (int)(v & 0xffff)), put16(f, (int)(v >> 16)); }

int main(void) {
    prismo_kit *k = prismo_kit_new(RATE, BLOCK);
    prismo_kit_set_by_id(k, "tempo", 96.f);
    prismo_kit_set_by_id(k, "swing", 0.58f);
    prismo_kit_set_by_id(k, "volume", -6.f);

    /* pattern 0: a laid-back groove */
    for (int s = 0; s < 16; s++) hit_with(k, 0, CHAT, s, s % 4 == 2 ? 0.75f : 0.45f, s % 2 ? 0.8f : 1.f, 0, 1);
    hit(k, 0, KICK, 0, 1.f), hit(k, 0, KICK, 7, 0.7f), hit(k, 0, KICK, 10, 0.9f);
    hit(k, 0, SNARE, 4, 0.95f), hit_with(k, 0, SNARE, 12, 0.95f, 1.f, 1, 1);
    hit(k, 0, SNARE2, 9, 0.25f), hit(k, 0, SNARE2, 15, 0.3f); /* ghost notes */
    hit(k, 0, SHAKER, 6, 0.5f), hit(k, 0, SHAKER, 14, 0.5f);
    hit_with(k, 0, CHAT, 14, 0.6f, 1.f, 0, 3); /* a ratchet roll into the next bar */

    /* pattern 1: busier, with the open hat and a tom fill at the end */
    for (int s = 0; s < 16; s += 2) hit(k, 1, s % 4 == 2 ? OHAT : CHAT, s, 0.6f);
    hit(k, 1, KICK, 0, 1.f), hit(k, 1, KICK, 3, 0.6f), hit(k, 1, KICK, 8, 1.f), hit(k, 1, BOOM, 10, 0.8f);
    hit(k, 1, CLAP, 4, 0.9f), hit(k, 1, CLAP, 12, 0.9f), hit(k, 1, SNARE, 12, 0.6f);
    hit(k, 1, BELL, 7, 0.4f), hit(k, 1, RIM, 11, 0.5f);
    hit_with(k, 1, HTOM, 13, 0.8f, 1.f, 0, 2), hit(k, 1, MTOM, 14, 0.85f), hit_with(k, 1, LTOM, 15, 0.9f, 1.f, 0, 2);
    hit(k, 1, CRASH, 0, 0.8f);

    prismo_kit_pad_set_by_id(k, SNARE, "send_a", 0.3f); /* a host would put a reverb on send A */
    prismo_kit_pad_set_by_id(k, KICK, "drive", 4.f);

    int bar = (int)(RATE * 60.0 / 96.0 * 4), frames = bar * 4 + RATE;
    float *out = calloc((size_t)frames * 2, sizeof(float));
    prismo_kit_play(k, 1);
    for (int at = 0; at < frames; at += BLOCK) {
        if (at >= bar && at - BLOCK < bar) prismo_kit_queue_pattern(k, 1); /* switches at the end of bar 2 */
        if (at >= bar * 4) prismo_kit_play(k, 0);
        prismo_kit_render(k, out + 2 * at, frames - at < BLOCK ? frames - at : BLOCK);
    }
    FILE *f = fopen("beat.wav", "wb");
    if (!f) return 1;
    fwrite("RIFF", 1, 4, f), put32(f, 36 + (uint32_t)frames * 4), fwrite("WAVEfmt ", 1, 8, f);
    put32(f, 16), put16(f, 1), put16(f, 2), put32(f, RATE), put32(f, RATE * 4), put16(f, 4), put16(f, 16);
    fwrite("data", 1, 4, f), put32(f, (uint32_t)frames * 4);
    float peak = 0;
    for (int i = 0; i < 2 * frames; i++) {
        float v = out[i] < -1.f ? -1.f : (out[i] > 1.f ? 1.f : out[i]);
        peak = fabsf(out[i]) > peak ? fabsf(out[i]) : peak;
        put16(f, (int)lrintf(v * 32767.f));
    }
    fclose(f);
    printf("wrote beat.wav: %.1f s, peak %.2f\n", (double)frames / RATE, peak);
    free(out);
    prismo_kit_free(k);
    return 0;
}
