/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* audio.h -- sound data for patches: WAV files, and audio carried inside state as base64 */
#ifndef PU_AUDIO_H
#define PU_AUDIO_H

#include <stddef.h>

#include "json.h"

typedef struct pu_audio {
    float *data;   /* interleaved */
    int frames, channels;
    float rate;
    int cycle;     /* a wavetable's single-cycle length from its clm chunk ("<!>2048"), else 0 */
} pu_audio;

/* A WAV file's audio: 8/16/24/32-bit PCM or 32/64-bit float, any channel count (kept as is).
 * 0, or -1 if it isn't one we read. */
int pu_wav_decode(const unsigned char *bytes, size_t len, pu_audio *out);
int pu_wav_read(const char *path, pu_audio *out);
/* A copy with every channel averaged into one. */
float *pu_mono(const pu_audio *a);
void pu_audio_free(pu_audio *a);

/* base64 of 32-bit little-endian floats */
char *pu_b64_floats(const float *data, size_t count);
/* `count` floats from base64 (malloc'd), or NULL */
float *pu_unb64_floats(const char *text, size_t *count);

/* Audio inside a patch: {"channels": 2, "rate": 48000, "frames": N, "f32": "<base64>"} plus any
 * keys the caller adds. These write and read just those four. */
void pu_audio_write(jw *w, const pu_audio *a, int indent);
int pu_audio_read(const js *obj, pu_audio *out);

/* Join a patch's folder and a relative path ("tables/x.wav"); absolute paths are kept. */
char *pu_path_join(const char *dir, const char *rel);
/* The folder a file is in (malloc'd), "." for a bare name. */
char *pu_dirname(const char *path);
/* A whole file (malloc'd, with a 0 after it), or NULL. At most `max` bytes. */
char *pu_read_file(const char *path, size_t max, size_t *len);

#endif
