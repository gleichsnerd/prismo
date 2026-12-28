/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* render_all.c -- a short phrase on every instrument, one WAV each:
 *     build/render_all some/folder */
#include "prismo_instruments.h"

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define RATE 48000
#define BLOCK 240 /* 5 ms: near enough for notes */

static void put32(FILE *f, uint32_t v) { for (int i = 0; i < 4; i++) fputc((int)(v >> (8 * i)) & 255, f); }
static void header(FILE *f, uint32_t frames) {
    fputs("RIFF", f), put32(f, 36 + frames * 4), fputs("WAVEfmt ", f), put32(f, 16);
    put32(f, 1 | 2 << 16), put32(f, RATE), put32(f, RATE * 4), put32(f, 4 | 16 << 16);
    fputs("data", f), put32(f, frames * 4);
}

int main(int argc, char **argv) {
    static const int tune[8] = {57, 60, 64, 62, 60, 64, 69, 57};
    static float io[2 * BLOCK];
    const char *folder = argc > 1 ? argv[1] : ".";
    for (int i = 0; i < prismo_instruments_count(); i++) {
        const char *id = prismo_instruments_id(i);
        if (!strcmp(id, "vocoder")) continue; /* it needs a voice to listen to */
        char path[1024];
        snprintf(path, sizeof path, "%s/%s.wav", folder, id);
        FILE *f = fopen(path, "wb");
        prismo_instrument *p = f ? prismo_instrument_new(id, RATE, BLOCK) : NULL;
        if (!p) return fprintf(stderr, "can't write %s\n", path), 1;
        const int steps = 8, step = RATE / 2 / BLOCK, blocks = (steps + 4) * step;
        header(f, (uint32_t)(blocks * BLOCK));
        for (int b = 0; b < blocks; b++) {
            const int s = b / step;
            if (s < steps && b % step == 0) prismo_instrument_note_on(p, tune[s], 0.8f);
            if (s < steps && b % step == step * 3 / 4) prismo_instrument_note_off(p, tune[s]);
            prismo_instrument_render(p, io, BLOCK);
            for (int n = 0; n < 2 * BLOCK; n++) {
                const float x = io[n] < -1.f ? -1.f : (io[n] > 1.f ? 1.f : io[n]);
                const int v = (int)(x * 32767.f);
                fputc(v & 255, f), fputc(v >> 8 & 255, f);
            }
        }
        fclose(f);
        prismo_instrument_free(p);
        printf("%s\n", path);
    }
    return 0;
}
