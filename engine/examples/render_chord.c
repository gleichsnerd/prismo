/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* render_chord.c -- play a chord through Prismo Engine and write it to a WAV file.
 *
 *     make examples && build/render_chord chord.wav
 *
 * A detuned seven-voice saw pad through the ladder filter, a slow LFO on
 * the cutoff, and a hall: about the shortest path from nothing to a sound.
 */
#include "prismo_engine.h"

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define RATE 48000
#define SECONDS 6

static void set(prismo *p, const char *id, float v) {
    if (prismo_set_by_id(p, id, v) != 0) fprintf(stderr, "no parameter called %s\n", id);
}
static void choose(prismo *p, const char *id, const char *choice) {
    if (prismo_set_choice(p, id, choice) != 0) fprintf(stderr, "%s has no choice called %s\n", id, choice);
}

/* a 32-bit float stereo WAV */
static int write_wav(const char *path, const float *audio, int frames) {
    FILE *f = fopen(path, "wb");
    if (!f) return -1;
    uint32_t data = (uint32_t)frames * 2 * 4, u32;
    uint16_t u16;
#define W32(v) (u32 = (v), fwrite(&u32, 4, 1, f))
#define W16(v) (u16 = (v), fwrite(&u16, 2, 1, f))
    fwrite("RIFF", 1, 4, f), W32(36 + data), fwrite("WAVEfmt ", 1, 8, f);
    W32(16), W16(3), W16(2), W32(RATE), W32(RATE * 8), W16(8), W16(32);
    fwrite("data", 1, 4, f), W32(data);
    fwrite(audio, 4, (size_t)frames * 2, f);
    return fclose(f);
}

int main(int argc, char **argv) {
    const char *path = argc > 1 ? argv[1] : "chord.wav";
    prismo *p = prismo_new(RATE, 512);
    if (!p) return 1;

    /* oscillator A: the built-in table at its saw end, seven detuned copies */
    set(p, "a_position", 1.0f);
    set(p, "a_unison", 7);
    set(p, "a_detune", 18);
    set(p, "a_width", 0.9f);
    /* filter 1: the ladder, opened and closed by LFO 1 */
    choose(p, "f1_type", "LADDER");
    set(p, "f1_cutoff", 700);
    set(p, "f1_reso", 0.35f);
    set(p, "lfo1_rate", 0.2f);
    choose(p, "mod1_source", "LFO 1");
    choose(p, "mod1_dest", "F1 CUTOFF");
    set(p, "mod1_amount", 0.25f);
    /* a slow amp envelope and a hall to finish */
    set(p, "env_attack", 400);
    set(p, "env_release", 1500);
    choose(p, "fx1_type", "HALL");
    set(p, "fx1_mix", 0.3f);

    float *out = (float *)calloc((size_t)RATE * SECONDS * 2, sizeof(float));
    if (!out) return 1;
    const int chord[] = {48, 55, 60, 64, 67};
    for (int i = 0; i < 5; i++) prismo_note_on(p, chord[i], 0.8f);
    const int held = RATE * 4, block = 512;
    for (int at = 0; at < RATE * SECONDS; at += block) {
        if (at == held)
            for (int i = 0; i < 5; i++) prismo_note_off(p, chord[i]);
        int n = RATE * SECONDS - at < block ? RATE * SECONDS - at : block;
        prismo_render(p, out + 2 * at, n);
    }
    int ok = write_wav(path, out, RATE * SECONDS) == 0;
    printf("%s %s (Prismo Engine %s, %d parameters)\n", ok ? "wrote" : "could not write", path, prismo_version(),
           prismo_param_count());
    free(out);
    prismo_free(p);
    return ok ? 0 : 1;
}
