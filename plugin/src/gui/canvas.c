/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* canvas.c -- software drawing: every shape is a distance function, and each pixel near its
 * edge is covered by how far inside it falls, which antialiases at any scale. Text comes from
 * stb_truetype, rasterized once per font and size into a small glyph cache. */
#include "canvas.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../util/blob.h"

#define PG_PI 3.14159265f

#define STB_TRUETYPE_IMPLEMENTATION
#define STBTT_STATIC
#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-function"
#pragma GCC diagnostic ignored "-Wsign-compare"
#pragma GCC diagnostic ignored "-Wconversion"
#pragma GCC diagnostic ignored "-Wshadow"
#pragma GCC diagnostic ignored "-Wpedantic"
#endif
#include "../../third_party/stb/stb_truetype.h"
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/* ---- the buffer ------------------------------------------------------------------------------- */

bool pg_canvas_init(pg_canvas *c, int w, int h, float scale) {
    memset(c, 0, sizeof *c);
    c->scale = scale > 0 ? scale : 1;
    c->w = (int)ceilf((float)w * c->scale);
    c->h = (int)ceilf((float)h * c->scale);
    c->px = calloc((size_t)c->w * (size_t)c->h, 4);
    pg_unclip(c);
    return c->px != NULL;
}

void pg_canvas_free(pg_canvas *c) {
    free(c->px);
    c->px = NULL;
}

void pg_clip(pg_canvas *c, float x, float y, float w, float h) {
    c->cx0 = (int)floorf(x * c->scale), c->cy0 = (int)floorf(y * c->scale);
    c->cx1 = (int)ceilf((x + w) * c->scale), c->cy1 = (int)ceilf((y + h) * c->scale);
    if (c->cx0 < 0) c->cx0 = 0;
    if (c->cy0 < 0) c->cy0 = 0;
    if (c->cx1 > c->w) c->cx1 = c->w;
    if (c->cy1 > c->h) c->cy1 = c->h;
}

void pg_unclip(pg_canvas *c) { c->cx0 = 0, c->cy0 = 0, c->cx1 = c->w, c->cy1 = c->h; }

uint32_t pg_mix(uint32_t a, uint32_t b, float t) {
    if (t <= 0) return a;
    if (t >= 1) return b;
    uint32_t o = 0;
    for (int s = 0; s < 32; s += 8) {
        float x = (float)(a >> s & 255), y = (float)(b >> s & 255);
        o |= (uint32_t)(x + (y - x) * t + 0.5f) << s;
    }
    return o;
}

/* one pixel, covered by `cov` (0..1) of a color */
static inline void blend(pg_canvas *c, int x, int y, uint32_t color, float cov) {
    float a = (float)(color >> 24) / 255.f * cov;
    if (a <= 0.002f) return;
    uint32_t *d = &c->px[(size_t)y * (size_t)c->w + (size_t)x];
    if (a >= 0.998f) {
        *d = color | 0xff000000u;
        return;
    }
    uint32_t dst = *d, o = 0xff000000u;
    for (int s = 0; s < 24; s += 8) {
        float dv = (float)(dst >> s & 255), sv = (float)(color >> s & 255);
        o |= (uint32_t)(dv + (sv - dv) * a + 0.5f) << s;
    }
    *d = o;
}

/* a box in pixels, clipped: x0..x1, y0..y1 (exclusive) */
static bool box(const pg_canvas *c, float x0, float y0, float x1, float y1, int *bx0, int *by0, int *bx1, int *by1) {
    *bx0 = (int)floorf(x0), *by0 = (int)floorf(y0), *bx1 = (int)ceilf(x1), *by1 = (int)ceilf(y1);
    if (*bx0 < c->cx0) *bx0 = c->cx0;
    if (*by0 < c->cy0) *by0 = c->cy0;
    if (*bx1 > c->cx1) *bx1 = c->cx1;
    if (*by1 > c->cy1) *by1 = c->cy1;
    return *bx0 < *bx1 && *by0 < *by1;
}

void pg_clear(pg_canvas *c, uint32_t color) {
    for (size_t i = 0, n = (size_t)c->w * (size_t)c->h; i < n; i++) c->px[i] = color | 0xff000000u;
}

void pg_rect(pg_canvas *c, float x, float y, float w, float h, uint32_t color) {
    pg_round(c, x, y, w, h, 0, color);
}

static inline float clampf(float v, float lo, float hi) { return v < lo ? lo : v > hi ? hi : v; }

/* signed distance to a rounded box centred at the origin with half-size (hx, hy) */
static inline float sd_round(float px, float py, float hx, float hy, float r) {
    float qx = fabsf(px) - hx + r, qy = fabsf(py) - hy + r;
    if (qx <= 0 || qy <= 0) return (qx > qy ? qx : qy) - r; /* off the corners: no square root */
    return sqrtf(qx * qx + qy * qy) - r;
}

void pg_round(pg_canvas *c, float x, float y, float w, float h, float r, uint32_t color) {
    float s = c->scale;
    x *= s, y *= s, w *= s, h *= s, r *= s;
    if (w <= 0 || h <= 0) return;
    if (r > w / 2) r = w / 2;
    if (r > h / 2) r = h / 2;
    int x0, y0, x1, y1;
    if (!box(c, x, y, x + w, y + h, &x0, &y0, &x1, &y1)) return;
    float cx = x + w / 2, cy = y + h / 2;
    for (int j = y0; j < y1; j++) {
        float py = (float)j + 0.5f - cy;
        for (int i = x0; i < x1; i++) {
            float d = sd_round((float)i + 0.5f - cx, py, w / 2, h / 2, r);
            float cov = clampf(0.5f - d, 0, 1);
            if (cov > 0) blend(c, i, j, color, cov);
        }
    }
}

void pg_round_line(pg_canvas *c, float x, float y, float w, float h, float r, float t, uint32_t color) {
    float s = c->scale;
    x *= s, y *= s, w *= s, h *= s, r *= s, t *= s;
    if (r > w / 2) r = w / 2;
    if (r > h / 2) r = h / 2;
    int x0, y0, x1, y1;
    if (!box(c, x - 1, y - 1, x + w + 1, y + h + 1, &x0, &y0, &x1, &y1)) return;
    float cx = x + w / 2, cy = y + h / 2;
    for (int j = y0; j < y1; j++) {
        float py = (float)j + 0.5f - cy;
        for (int i = x0; i < x1; i++) {
            float d = sd_round((float)i + 0.5f - cx, py, w / 2 - t / 2, h / 2 - t / 2, r - t / 2 > 0 ? r - t / 2 : 0);
            float cov = clampf(t / 2 + 0.5f - fabsf(d), 0, 1);
            if (cov > 0) blend(c, i, j, color, cov);
        }
    }
}

void pg_circle(pg_canvas *c, float cx, float cy, float r, uint32_t color) {
    pg_round(c, cx - r, cy - r, 2 * r, 2 * r, r, color);
}

/* distance from p to segment ab */
static inline float sd_segment(float px, float py, float ax, float ay, float bx, float by) {
    float vx = bx - ax, vy = by - ay, wx = px - ax, wy = py - ay;
    float l = vx * vx + vy * vy, t = l > 0 ? clampf((wx * vx + wy * vy) / l, 0, 1) : 0;
    float dx = wx - vx * t, dy = wy - vy * t;
    return sqrtf(dx * dx + dy * dy);
}

void pg_line(pg_canvas *c, float x0, float y0, float x1, float y1, float t, uint32_t color) {
    float s = c->scale;
    x0 *= s, y0 *= s, x1 *= s, y1 *= s, t *= s;
    float hw = t / 2 + 1;
    int bx0, by0, bx1, by1;
    if (!box(c, fminf(x0, x1) - hw, fminf(y0, y1) - hw, fmaxf(x0, x1) + hw, fmaxf(y0, y1) + hw, &bx0, &by0, &bx1, &by1))
        return;
    for (int j = by0; j < by1; j++)
        for (int i = bx0; i < bx1; i++) {
            float d = sd_segment((float)i + 0.5f, (float)j + 0.5f, x0, y0, x1, y1);
            float cov = clampf(t / 2 + 0.5f - d, 0, 1);
            if (cov > 0) blend(c, i, j, color, cov);
        }
}

void pg_polyline(pg_canvas *c, const float *xy, int n, float t, uint32_t color) {
    /* each pixel takes its nearest segment, so joints don't double up */
    float s = c->scale, hw = t * s / 2 + 1;
    float minx = 1e9f, miny = 1e9f, maxx = -1e9f, maxy = -1e9f;
    for (int k = 0; k < n; k++) {
        minx = fminf(minx, xy[2 * k] * s), maxx = fmaxf(maxx, xy[2 * k] * s);
        miny = fminf(miny, xy[2 * k + 1] * s), maxy = fmaxf(maxy, xy[2 * k + 1] * s);
    }
    if (n < 2) return;
    int bx0, by0, bx1, by1;
    if (!box(c, minx - hw, miny - hw, maxx + hw, maxy + hw, &bx0, &by0, &bx1, &by1)) return;
    float tt = t * s;
    for (int k = 0; k + 1 < n; k++) {
        float ax = xy[2 * k] * s, ay = xy[2 * k + 1] * s, bx = xy[2 * k + 2] * s, by = xy[2 * k + 3] * s;
        int sx0, sy0, sx1, sy1;
        if (!box(c, fminf(ax, bx) - hw, fminf(ay, by) - hw, fmaxf(ax, bx) + hw, fmaxf(ay, by) + hw, &sx0, &sy0, &sx1, &sy1))
            continue;
        for (int j = sy0; j < sy1; j++)
            for (int i = sx0; i < sx1; i++) {
                float px = (float)i + 0.5f, py = (float)j + 0.5f;
                float d = sd_segment(px, py, ax, ay, bx, by);
                if (k > 0) { /* the previous segment drew this pixel if it was nearer */
                    float dp = sd_segment(px, py, xy[2 * k - 2] * s, xy[2 * k - 1] * s, ax, ay);
                    if (dp <= d) continue;
                }
                float cov = clampf(tt / 2 + 0.5f - d, 0, 1);
                if (cov > 0) blend(c, i, j, color, cov);
            }
    }
}

void pg_arc(pg_canvas *c, float cx, float cy, float r, float t, float a0, float a1, uint32_t color) {
    float s = c->scale;
    cx *= s, cy *= s, r *= s, t *= s;
    if (a1 < a0) {
        float tmp = a0;
        a0 = a1, a1 = tmp;
    }
    if (a1 - a0 < 1e-4f) return;
    int x0, y0, x1, y1;
    if (!box(c, cx - r - t, cy - r - t, cx + r + t, cy + r + t, &x0, &y0, &x1, &y1)) return;
    float mid = (a0 + a1) / 2, half = (a1 - a0) / 2;
    /* the ends, for round caps */
    float e0x = cx + sinf(a0) * r, e0y = cy - cosf(a0) * r, e1x = cx + sinf(a1) * r, e1y = cy - cosf(a1) * r;
    for (int j = y0; j < y1; j++)
        for (int i = x0; i < x1; i++) {
            float px = (float)i + 0.5f - cx, py = (float)j + 0.5f - cy;
            float ang = atan2f(px, -py); /* 0 up, clockwise */
            float da = ang - mid;
            while (da > PG_PI) da -= 2 * PG_PI;
            while (da < -PG_PI) da += 2 * PG_PI;
            float d;
            if (fabsf(da) <= half) {
                d = fabsf(sqrtf(px * px + py * py) - r);
            } else {
                float qx = px + cx, qy = py + cy;
                float d0 = sqrtf((qx - e0x) * (qx - e0x) + (qy - e0y) * (qy - e0y));
                float d1 = sqrtf((qx - e1x) * (qx - e1x) + (qy - e1y) * (qy - e1y));
                d = fminf(d0, d1);
            }
            float cov = clampf(t / 2 + 0.5f - d, 0, 1);
            if (cov > 0) blend(c, i, j, color, cov);
        }
}

void pg_gradient(pg_canvas *c, float x, float y, float w, float h, uint32_t top, uint32_t bottom) {
    float s = c->scale;
    int x0, y0, x1, y1;
    if (!box(c, x * s, y * s, (x + w) * s, (y + h) * s, &x0, &y0, &x1, &y1)) return;
    for (int j = y0; j < y1; j++) {
        uint32_t col = pg_mix(top, bottom, ((float)j - y * s) / (h * s));
        for (int i = x0; i < x1; i++) blend(c, i, j, col, 1);
    }
}

/* ---- text ------------------------------------------------------------------------------------- */

typedef struct glyph {
    unsigned char *bm;
    int w, h, xoff, yoff;
    float advance;
} glyph;

typedef struct cache {
    int font, px; /* which font at which pixel size */
    float scale;  /* stbtt's for that size */
    glyph g[96];  /* ASCII 32..127; 127 stands in for anything else */
} cache;

static stbtt_fontinfo fonts[PG_FONTS];
static bool fonts_ok;
static cache *caches;
static int ncaches, capcaches;

bool pg_fonts_init(void) {
    if (fonts_ok) return true;
    const char *names[PG_FONTS] = {"SpaceGrotesk-Medium", "JetBrainsMono-Regular"};
    for (int f = 0; f < PG_FONTS; f++) {
        const pu_blob *b = pu_blob_find(pu_fonts, pu_fonts_count, names[f]);
        if (!b || !stbtt_InitFont(&fonts[f], b->data, stbtt_GetFontOffsetForIndex(b->data, 0))) return false;
    }
    fonts_ok = true;
    return true;
}

void pg_fonts_free(void) {
    for (int k = 0; k < ncaches; k++)
        for (int i = 0; i < 96; i++) free(caches[k].g[i].bm);
    free(caches);
    caches = NULL, ncaches = capcaches = 0;
    fonts_ok = false;
}

static cache *get_cache(int font, int px) {
    for (int k = 0; k < ncaches; k++)
        if (caches[k].font == font && caches[k].px == px) return &caches[k];
    if (!fonts_ok || ncaches == 64) return NULL; /* plenty: an editor uses a handful */
    if (ncaches == capcaches) {
        int nc = capcaches ? capcaches * 2 : 8;
        cache *t = realloc(caches, sizeof(cache) * (size_t)nc);
        if (!t) return NULL;
        caches = t, capcaches = nc;
    }
    cache *ch = &caches[ncaches++];
    memset(ch, 0, sizeof *ch);
    ch->font = font, ch->px = px;
    ch->scale = stbtt_ScaleForPixelHeight(&fonts[font], (float)px);
    for (int i = 0; i < 96; i++) {
        int cp = i == 95 ? 0x2022 /* a bullet for what we can't show */ : 32 + i;
        glyph *g = &ch->g[i];
        int adv, lsb;
        stbtt_GetCodepointHMetrics(&fonts[font], cp, &adv, &lsb);
        g->advance = (float)adv * ch->scale;
        g->bm = stbtt_GetCodepointBitmap(&fonts[font], ch->scale, ch->scale, cp, &g->w, &g->h, &g->xoff, &g->yoff);
    }
    return ch;
}

static const glyph *glyph_of(cache *ch, unsigned char c) {
    return &ch->g[c >= 32 && c < 127 ? c - 32 : 95];
}

float pg_text_width(int font, float size, float scale, const char *s) {
    cache *ch = get_cache(font, (int)lroundf(size * scale));
    if (!ch) return 0;
    float w = 0;
    for (const unsigned char *p = (const unsigned char *)s; *p; p++) {
        if ((*p & 0xc0) == 0x80) continue; /* the rest of a UTF-8 character */
        w += glyph_of(ch, *p)->advance;
    }
    return w / scale;
}

float pg_text(pg_canvas *c, int font, float size, float x, float y, const char *s, uint32_t color, int align) {
    float w = pg_text_width(font, size, c->scale, s);
    if (align == PG_CENTER) x -= w / 2;
    else if (align == PG_RIGHT) x -= w;
    cache *ch = get_cache(font, (int)lroundf(size * c->scale));
    if (!ch) return w;
    float pen = x * c->scale;
    int base = (int)lroundf(y * c->scale);
    for (const unsigned char *p = (const unsigned char *)s; *p; p++) {
        if ((*p & 0xc0) == 0x80) continue;
        const glyph *g = glyph_of(ch, *p);
        int gx = (int)lroundf(pen) + g->xoff, gy = base + g->yoff;
        for (int j = 0; j < g->h; j++) {
            int yy = gy + j;
            if (yy < c->cy0 || yy >= c->cy1) continue;
            for (int i = 0; i < g->w; i++) {
                int xx = gx + i;
                if (xx < c->cx0 || xx >= c->cx1) continue;
                unsigned char a = g->bm[j * g->w + i];
                if (a) blend(c, xx, yy, color, (float)a / 255.f);
            }
        }
        pen += g->advance;
    }
    return w;
}

/* ---- PNG, for tests and screenshots: stored (uncompressed) deflate blocks ---------------------- */

static uint32_t crc_table[256];
static void crc_init(void) {
    for (uint32_t n = 0; n < 256; n++) {
        uint32_t c = n;
        for (int k = 0; k < 8; k++) c = c & 1 ? 0xedb88320u ^ (c >> 1) : c >> 1;
        crc_table[n] = c;
    }
}
static uint32_t crc(uint32_t c, const unsigned char *b, size_t n) {
    for (size_t i = 0; i < n; i++) c = crc_table[(c ^ b[i]) & 255] ^ (c >> 8);
    return c;
}
static void be32(unsigned char *b, uint32_t v) { b[0] = (unsigned char)(v >> 24), b[1] = (unsigned char)(v >> 16), b[2] = (unsigned char)(v >> 8), b[3] = (unsigned char)v; }

static void chunk(FILE *f, const char *type, const unsigned char *data, uint32_t len) {
    unsigned char h[8];
    be32(h, len);
    memcpy(h + 4, type, 4);
    fwrite(h, 1, 8, f);
    if (len) fwrite(data, 1, len, f);
    uint32_t c = crc(0xffffffffu, (const unsigned char *)type, 4);
    c = crc(c, data, len) ^ 0xffffffffu;
    be32(h, c);
    fwrite(h, 1, 4, f);
}

bool pg_write_png(const pg_canvas *c, const char *path) {
    if (!crc_table[1]) crc_init();
    size_t row = (size_t)c->w * 3 + 1, raw_len = row * (size_t)c->h;
    unsigned char *raw = malloc(raw_len);
    if (!raw) return false;
    for (int y = 0; y < c->h; y++) {
        unsigned char *r = raw + row * (size_t)y;
        r[0] = 0;
        for (int x = 0; x < c->w; x++) {
            uint32_t p = c->px[(size_t)y * (size_t)c->w + (size_t)x];
            r[1 + 3 * x] = (unsigned char)(p >> 16), r[2 + 3 * x] = (unsigned char)(p >> 8), r[3 + 3 * x] = (unsigned char)p;
        }
    }
    size_t blocks = (raw_len + 65534) / 65535, zlen = 2 + raw_len + blocks * 5 + 4;
    unsigned char *z = malloc(zlen), *q = z;
    if (!z) {
        free(raw);
        return false;
    }
    *q++ = 0x78, *q++ = 0x01;
    uint32_t a = 1, b = 0;
    for (size_t off = 0; off < raw_len;) {
        size_t n = raw_len - off > 65535 ? 65535 : raw_len - off;
        *q++ = off + n == raw_len;
        *q++ = (unsigned char)n, *q++ = (unsigned char)(n >> 8), *q++ = (unsigned char)~n, *q++ = (unsigned char)(~n >> 8);
        memcpy(q, raw + off, n);
        for (size_t i = 0; i < n; i++) a = (a + raw[off + i]) % 65521, b = (b + a) % 65521;
        q += n, off += n;
    }
    be32(q, b << 16 | a);
    q += 4;
    FILE *f = fopen(path, "wb");
    bool ok = f != NULL;
    if (f) {
        fwrite("\x89PNG\r\n\x1a\n", 1, 8, f);
        unsigned char ih[13];
        be32(ih, (uint32_t)c->w), be32(ih + 4, (uint32_t)c->h);
        ih[8] = 8, ih[9] = 2, ih[10] = 0, ih[11] = 0, ih[12] = 0;
        chunk(f, "IHDR", ih, 13);
        chunk(f, "IDAT", z, (uint32_t)(q - z));
        chunk(f, "IEND", NULL, 0);
        ok = fclose(f) == 0;
    }
    free(raw);
    free(z);
    return ok;
}
