/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* chip.c -- the chip instrument
 *
 * A home computer's sound chip, as it sounded rather than as it was wired:
 * WAVE picks a thin, medium or square pulse, a stepped triangle or noise
 * (long and hissy, or SHORT and metallic), with no band-limiting, so it buzzes
 * the way they did. ARP plays a chord as a fast arpeggio from one key
 * (octave, major, minor, power, seventh) at ARP SPEED. SWEEP slides the
 * pitch by up to two octaves over SWEEP TIME, for lasers and drops. CRUNCH
 * steps the loudness in sixteen levels, the samples in fewer bits and the
 * output to a lower, unfiltered rate.
 *
 * readouts: 0 the arpeggio's step (0..3) of the loudest voice, 1 its level.
 */
#include "instrument.h"
#include "dsp.h"
#include "poly.h"

enum { chip_WAVE, chip_ARP, chip_SPEED, chip_SWEEP, chip_SWEEP_T, chip_CRUNCH, chip_LEVEL, chip_A, chip_D, chip_S,
       chip_R, chip_GLIDE, chip_MODE, chip_COUNT };
static const pi_param_info chip_params[chip_COUNT] = {
    {"wave", "WAVE", "THIN|PULSE|SQUARE|TRI|NOISE|SHORT", 0.f, 5.f, 2.f, PI_PARAM_STEPPED},
    {"arp", "ARP", "OFF|OCT|MAJ|MIN|PWR|7TH", 0.f, 5.f, 0.f, PI_PARAM_STEPPED},
    {"arp_speed", "ARP SPEED", "Hz", 5.f, 60.f, 25.f, 0},
    {"sweep", "SWEEP", "st", -24.f, 24.f, 0.f, 0},
    {"sweep_time", "SWEEP TIME", "ms", 10.f, 2000.f, 150.f, PI_PARAM_LOG},
    {"crunch", "CRUNCH", "", 0.f, 1.f, 0.5f, 0},
    PI_POLY_PARAMS(1.f, 300.f, 0.7f, 80.f),
};
static const int CHIP_ARPS[6][4] = {{0, 0, 0, 0}, {0, 12, 0, 12}, {0, 4, 7, 12}, {0, 3, 7, 12}, {0, 7, 12, 7},
                                    {0, 4, 7, 10}};
typedef struct {
    const pi_ctx *ctx;
    float sr, p[chip_COUNT];
    pi_poly poly;
    float ph[PI_POLY_VOICES], arp_ph[PI_POLY_VOICES], age[PI_POLY_VOICES];
    uint32_t lfsr[PI_POLY_VOICES];
    float noise_hold[PI_POLY_VOICES];
    float held[2], hold_ph;
    float show[2];
} chip;
static void chip_init(chip *m) {
    memset(m->ph, 0, sizeof(m->ph));
    memset(m->arp_ph, 0, sizeof(m->arp_ph));
    memset(m->age, 0, sizeof(m->age));
    memset(m->noise_hold, 0, sizeof(m->noise_hold));
    for (int i = 0; i < PI_POLY_VOICES; i++) m->lfsr[i] = 1u;
    m->show[0] = m->show[1] = 0.f;
    m->held[0] = m->held[1] = m->hold_ph = 0.f;
}
static void chip_start(chip *m, int i, int fresh) {
    m->age[i] = 0.f;
    m->arp_ph[i] = 0.f;
    if (fresh) m->ph[i] = 0.f;
}
static void chip_process(void *self, float *io, int frames) {
    chip *m = (chip *)self;
    PI_POLY_ENV(chip, m, env);
    const int wave = (int)(m->p[chip_WAVE] + 0.5f), arp = (int)(m->p[chip_ARP] + 0.5f);
    const float crunch = m->p[chip_CRUNCH], amp = PI_POLY_LEVEL(chip, m) * 0.22f;
    const float steps = 16.f, bits = 256.f - 252.f * crunch; /* levels per half wave */
    const float sweep_t = m->p[chip_SWEEP_T] * 0.001f;
    float loud = 0.f;
    for (int vi = 0; vi < PI_POLY_VOICES; vi++) {
        pi_voice *v = &m->poly.v[vi];
        if (pi_voice_idle(v)) continue;
        int step = (int)m->arp_ph[vi] & 3;
        float sweep = m->p[chip_SWEEP] * fminf(1.f, m->age[vi] / sweep_t);
        float note = pi_poly_note(&m->poly, vi, PI_POLY_GLIDE(chip, m), frames) + (float)CHIP_ARPS[arp][step] + sweep;
        float d = fminf(0.49f, pi_note_hz(note) / m->sr);
        for (int i = 0; i < frames; i++) {
            float x, ph = m->ph[vi];
            switch (wave) {
            case 0: x = ph < 0.125f ? 1.f : -1.f; break;
            case 1: x = ph < 0.25f ? 1.f : -1.f; break;
            case 2: x = ph < 0.5f ? 1.f : -1.f; break;
            case 3: x = floorf((ph < 0.5f ? 4.f * ph - 1.f : 3.f - 4.f * ph) * 8.f) / 8.f; break; /* 16 steps */
            default: x = m->noise_hold[vi]; break;
            }
            m->ph[vi] += wave >= 4 ? d * 8.f : d;
            if (m->ph[vi] >= 1.f) {
                m->ph[vi] -= floorf(m->ph[vi]);
                if (wave >= 4) { /* clock the noise register: 15 bits, or 6 for the metallic SHORT one */
                    uint32_t r = m->lfsr[vi];
                    uint32_t bit = (r ^ (r >> 1)) & 1u;
                    r = (r >> 1) | (bit << (wave == 5 ? 5 : 14));
                    m->lfsr[vi] = r ? r : 1u;
                    m->noise_hold[vi] = (r & 1u) ? 1.f : -1.f;
                }
            }
            float e = pi_voice_adsr(v, &env) * v->vel;
            if (crunch > 0.f) e = floorf(e * steps + 0.5f) / steps * crunch + e * (1.f - crunch);
            x = floorf(x * bits + 0.5f) / bits;
            io[2 * i] += x * e * amp;
            io[2 * i + 1] += x * e * amp;
            if (e > loud) {
                loud = e;
                m->show[0] = (float)step;
            }
        }
        m->arp_ph[vi] += arp ? m->p[chip_SPEED] * (float)frames / m->sr : 0.f;
        m->age[vi] += (float)frames / m->sr;
    }
    m->show[1] = loud;
    if (crunch > 0.f) { /* a lower, unfiltered sample rate: hold each sample for a while */
        const float rate = 1.f / (1.f + 7.f * crunch);
        for (int i = 0; i < frames; i++) {
            m->hold_ph += rate;
            if (m->hold_ph >= 1.f) {
                m->hold_ph -= 1.f;
                m->held[0] = io[2 * i];
                m->held[1] = io[2 * i + 1];
            }
            io[2 * i] = m->held[0];
            io[2 * i + 1] = m->held[1];
        }
    }
}
static float chip_readout(void *self, int what) {
    chip *m = (chip *)self;
    return what >= 0 && what < 2 ? m->show[what] : 0.f;
}
PI_POLY_INSTRUMENT_READOUT(chip, "chip", "Chip")
