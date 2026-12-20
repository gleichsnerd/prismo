/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* audio.c -- WAV files in, audio in and out of patches as base64, and a few path helpers */
#include "audio.h"

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static uint32_t le32(const unsigned char *p) { return p[0] | p[1] << 8 | p[2] << 16 | (uint32_t)p[3] << 24; }
static uint16_t le16(const unsigned char *p) { return (uint16_t)(p[0] | p[1] << 8); }

int pu_wav_decode(const unsigned char *b, size_t len, pu_audio *out) {
    memset(out, 0, sizeof *out);
    if (len < 12 || memcmp(b, "RIFF", 4) || memcmp(b + 8, "WAVE", 4)) return -1;
    int fmt = 0, ch = 0, bits = 0, cycle = 0;
    uint32_t rate = 0;
    const unsigned char *data = NULL;
    size_t dlen = 0;
    for (size_t i = 12; i + 8 <= len;) {
        uint32_t sz = le32(b + i + 4);
        const unsigned char *c = b + i + 8;
        size_t avail = len - i - 8 < sz ? len - i - 8 : sz;
        if (!memcmp(b + i, "fmt ", 4) && avail >= 16) {
            fmt = le16(c), ch = le16(c + 2), rate = le32(c + 4), bits = le16(c + 14);
            if (fmt == 0xfffe && avail >= 26) fmt = le16(c + 24); /* WAVE_FORMAT_EXTENSIBLE: the sub-format */
        } else if (!memcmp(b + i, "data", 4)) {
            data = c, dlen = avail;
        } else if (!memcmp(b + i, "clm ", 4) && avail > 3 && !memcmp(c, "<!>", 3)) {
            cycle = atoi((const char *)c + 3 < (const char *)c + avail ? (const char *)c + 3 : "0");
        }
        i += 8 + (size_t)sz + (sz & 1);
    }
    if (!data || ch < 1 || ch > 64 || rate == 0) return -1;
    int bytes = bits / 8;
    bool ok = (fmt == 1 && (bits == 8 || bits == 16 || bits == 24 || bits == 32)) || (fmt == 3 && (bits == 32 || bits == 64));
    if (!ok) return -1;
    size_t frames = dlen / ((size_t)bytes * (size_t)ch);
    if (frames == 0 || frames > 0x7fffffff / (size_t)ch) return -1;
    float *d = malloc(sizeof(float) * frames * (size_t)ch);
    if (!d) return -1;
    size_t n = frames * (size_t)ch;
    for (size_t k = 0; k < n; k++) {
        const unsigned char *s = data + k * (size_t)bytes;
        float v;
        if (fmt == 3 && bits == 32) {
            uint32_t u = le32(s);
            memcpy(&v, &u, 4);
        } else if (fmt == 3) {
            uint64_t u = le32(s) | (uint64_t)le32(s + 4) << 32;
            double x;
            memcpy(&x, &u, 8);
            v = (float)x;
        } else if (bits == 8) {
            v = (s[0] - 128) / 128.f;
        } else if (bits == 16) {
            v = (int16_t)le16(s) / 32768.f;
        } else if (bits == 24) {
            int32_t x = (int32_t)((uint32_t)s[0] << 8 | (uint32_t)s[1] << 16 | (uint32_t)s[2] << 24) >> 8;
            v = x / 8388608.f;
        } else {
            v = (float)((int32_t)le32(s) / 2147483648.0);
        }
        d[k] = v;
    }
    out->data = d, out->frames = (int)frames, out->channels = ch, out->rate = (float)rate, out->cycle = cycle;
    return 0;
}

char *pu_read_file(const char *path, size_t max, size_t *len) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    size_t cap = 1 << 16, n = 0;
    char *s = malloc(cap + 1);
    while (s) {
        size_t got = fread(s + n, 1, cap - n, f);
        n += got;
        if (n < cap) break;
        if (cap >= max) { /* too big */
            free(s);
            s = NULL;
            break;
        }
        char *t = realloc(s, cap * 2 + 1);
        if (!t) {
            free(s);
            s = NULL;
            break;
        }
        s = t;
        cap *= 2;
    }
    fclose(f);
    if (!s) return NULL;
    s[n] = 0;
    if (len) *len = n;
    return s;
}

int pu_wav_read(const char *path, pu_audio *out) {
    size_t len;
    char *b = pu_read_file(path, (size_t)1 << 30, &len);
    if (!b) return -1;
    int r = pu_wav_decode((const unsigned char *)b, len, out);
    free(b);
    return r;
}

float *pu_mono(const pu_audio *a) {
    float *m = malloc(sizeof(float) * (size_t)(a->frames ? a->frames : 1));
    if (!m) return NULL;
    for (int i = 0; i < a->frames; i++) {
        float s = 0;
        for (int c = 0; c < a->channels; c++) s += a->data[(size_t)i * (size_t)a->channels + (size_t)c];
        m[i] = s / (float)a->channels;
    }
    return m;
}

void pu_audio_free(pu_audio *a) {
    free(a->data);
    memset(a, 0, sizeof *a);
}

/* ---- base64 ----------------------------------------------------------------------------------- */

static const char B64[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

char *pu_b64_floats(const float *data, size_t count) {
    size_t n = count * 4;
    char *o = malloc((n + 2) / 3 * 4 + 1), *q = o;
    if (!o) return NULL;
    unsigned char tri[3];
    for (size_t i = 0; i < n; i += 3) {
        int k = 0;
        for (; k < 3 && i + (size_t)k < n; k++) {
            size_t j = i + (size_t)k;
            uint32_t u;
            memcpy(&u, &data[j / 4], 4);
            tri[k] = (unsigned char)(u >> (8 * (j % 4)));
        }
        for (int z = k; z < 3; z++) tri[z] = 0;
        *q++ = B64[tri[0] >> 2];
        *q++ = B64[(tri[0] & 3) << 4 | tri[1] >> 4];
        *q++ = k > 1 ? B64[(tri[1] & 15) << 2 | tri[2] >> 6] : '=';
        *q++ = k > 2 ? B64[tri[2] & 63] : '=';
    }
    *q = 0;
    return o;
}

float *pu_unb64_floats(const char *t, size_t *count) {
    signed char map[256];
    memset(map, -1, sizeof map);
    for (int i = 0; i < 64; i++) map[(unsigned char)B64[i]] = (signed char)i;
    size_t len = strlen(t), bytes = 0;
    unsigned char *b = malloc(len / 4 * 3 + 4);
    if (!b) return NULL;
    uint32_t acc = 0;
    int bitsn = 0;
    for (size_t i = 0; i < len; i++) {
        unsigned char c = (unsigned char)t[i];
        if (c == '=' || c == '\n' || c == '\r' || c == ' ') continue;
        if (map[c] < 0) {
            free(b);
            return NULL;
        }
        acc = acc << 6 | (uint32_t)map[c];
        bitsn += 6;
        if (bitsn >= 8) {
            bitsn -= 8;
            b[bytes++] = (unsigned char)(acc >> bitsn);
        }
    }
    if (bytes % 4) {
        free(b);
        return NULL;
    }
    float *f = malloc(bytes ? bytes : 4);
    if (f) {
        for (size_t i = 0; i < bytes / 4; i++) {
            uint32_t u = le32(b + 4 * i);
            memcpy(&f[i], &u, 4);
        }
        *count = bytes / 4;
    }
    free(b);
    return f;
}

void pu_audio_write(jw *w, const pu_audio *a, int indent) {
    jw_key(w, "channels", false, indent);
    jw_raw(w, "%d", a->channels);
    jw_key(w, "rate", false, indent);
    jw_raw(w, "%.9g", (double)a->rate);
    jw_key(w, "frames", false, indent);
    jw_raw(w, "%d", a->frames);
    char *s = pu_b64_floats(a->data, (size_t)a->frames * (size_t)a->channels);
    if (!s) {
        w->failed = true;
        return;
    }
    jw_key(w, "f32", false, indent);
    jw_string(w, s);
    free(s);
}

int pu_audio_read(const js *o, pu_audio *out) {
    memset(out, 0, sizeof *out);
    const char *s = js_str(js_get(o, "f32"));
    int ch = (int)js_num(js_get(o, "channels"), 1), frames = (int)js_num(js_get(o, "frames"), -1);
    if (!s || ch < 1 || ch > 64) return -1;
    size_t n;
    float *d = pu_unb64_floats(s, &n);
    if (!d || n == 0 || n % (size_t)ch || (frames >= 0 && (size_t)frames * (size_t)ch != n)) {
        free(d);
        return -1;
    }
    out->data = d, out->channels = ch, out->frames = (int)(n / (size_t)ch);
    out->rate = (float)js_num(js_get(o, "rate"), 0);
    out->cycle = (int)js_num(js_get(o, "frame_len"), 0);
    return 0;
}

/* ---- paths ------------------------------------------------------------------------------------ */

static bool absolute(const char *p) {
    return p[0] == '/' || p[0] == '\\' || (p[0] && p[1] == ':');
}

char *pu_path_join(const char *dir, const char *rel) {
    size_t a = dir && !absolute(rel) ? strlen(dir) : 0, b = strlen(rel);
    char *s = malloc(a + b + 2);
    if (!s) return NULL;
    if (a) {
        memcpy(s, dir, a);
        s[a++] = '/';
    }
    memcpy(s + a, rel, b + 1);
    return s;
}

char *pu_dirname(const char *path) {
    const char *slash = strrchr(path, '/'), *back = strrchr(path, '\\');
    if (back > slash) slash = back;
    if (!slash) {
        char *d = malloc(2);
        if (d) strcpy(d, ".");
        return d;
    }
    size_t n = (size_t)(slash - path);
    char *d = malloc(n + 2);
    if (!d) return NULL;
    memcpy(d, path, n ? n : 1);
    d[n ? n : 1] = 0;
    return d;
}
