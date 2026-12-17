/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* engine_protocol.h -- the messages the engine takes through load_sample.
 *
 * Sound data reaches the engine as one float buffer whose first value names
 * what it is. The public API (prismo_engine.c) builds these; a host speaking the
 * module ABI directly (as Pocketry does) sends them itself.
 *
 *   [MAGIC_A | MAGIC_B | MAGIC_C, frame length, frames...]   a wavetable
 *   [MAGIC_LATER_A + osc, frame length, frames...]           the same, made off to the side,
 *                                                             swapped in by [MAGIC_COMMIT]
 *   [MAGIC_SAMPLE, osc, zones, zones x (root, key lo, key hi, vel lo, vel hi,
 *    start, frames, rate), audio...]                         a sample map
 *   [MAGIC_SIDE, osc, side...]                               a sample's side, same frames
 *   [MAGIC_NOISE, rate, audio...]                            the noise's sample
 *   [MAGIC_NOISE_SIDE, 0, side...]                           its side
 *   [MAGIC_LFO, lfo, points...]                              a drawn LFO shape
 *   [MAGIC_IR, slot, channels, rate, samples...]             an impulse response
 *   [MAGIC_LIMITS, max unison, max IR seconds, worker threads]
 *
 * In place of the audio, [PK_STREAM_MARK, stream] names a stream the host
 * reads from disk (pocketry.h). */
#ifndef PRISMO_PROTOCOL_H
#define PRISMO_PROTOCOL_H

#define MAGIC_A 7178.f
#define MAGIC_B 7179.f
#define MAGIC_C 7190.f
#define MAGIC_SAMPLE 7191.f
#define MAGIC_NOISE 7192.f
#define MAGIC_LFO 7193.f
#define MAGIC_IR 7194.f
#define MAGIC_LIMITS 7195.f
#define MAGIC_COMMIT 7196.f
#define MAGIC_LATER_A 7197.f /* B 7198, C 7199 */
#define MAGIC_SIDE 7200.f
#define MAGIC_NOISE_SIDE 7201.f

#define PRISMO_OSCS 3
#define PRISMO_LFOS 10
#define PRISMO_FX_SLOTS 12
#define PRISMO_MAX_ZONES 128 /* a factory piano: 128 (velocity layers over the keys) */

#endif
