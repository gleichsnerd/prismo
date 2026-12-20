/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* canvas.h -- the editors draw here: a 32-bit pixel buffer and antialiased shapes and text,
 * all in software, so every platform only has to put the pixels on screen.
 *
 * Coordinates are logical (the editor's own size); `scale` turns them into pixels (2 on a
 * Retina screen). Colors are 0xAARRGGBB, not premultiplied; the buffer is opaque. */
#ifndef PG_CANVAS_H
#define PG_CANVAS_H

#include <stdbool.h>
#include <stdint.h>

typedef struct pg_canvas {
    uint32_t *px; /* w x h, rows of `w` */
    int w, h;     /* in pixels */
    float scale;
    int cx0, cy0, cx1, cy1; /* the clip, in pixels */
} pg_canvas;

enum { PG_FONT_UI, PG_FONT_MONO, PG_FONTS };
enum { PG_LEFT, PG_CENTER, PG_RIGHT };

/* a canvas of logical size w x h at `scale`; false if out of memory */
bool pg_canvas_init(pg_canvas *c, int w, int h, float scale);
void pg_canvas_free(pg_canvas *c);

void pg_clip(pg_canvas *c, float x, float y, float w, float h);
void pg_unclip(pg_canvas *c);

void pg_clear(pg_canvas *c, uint32_t color);
void pg_rect(pg_canvas *c, float x, float y, float w, float h, uint32_t color);
void pg_round(pg_canvas *c, float x, float y, float w, float h, float r, uint32_t color);
/* the outline of a rounded rectangle, `t` thick */
void pg_round_line(pg_canvas *c, float x, float y, float w, float h, float r, float t, uint32_t color);
void pg_circle(pg_canvas *c, float cx, float cy, float r, uint32_t color);
/* an arc from angle a0 to a1 (radians, 0 = up, clockwise), `t` thick, round ends */
void pg_arc(pg_canvas *c, float cx, float cy, float r, float t, float a0, float a1, uint32_t color);
void pg_line(pg_canvas *c, float x0, float y0, float x1, float y1, float t, uint32_t color);
/* a connected line through n points */
void pg_polyline(pg_canvas *c, const float *xy, int n, float t, uint32_t color);
/* a vertical gradient from top to bottom color */
void pg_gradient(pg_canvas *c, float x, float y, float w, float h, uint32_t top, uint32_t bottom);

/* text at a baseline; returns its width. `size` in logical pixels. */
float pg_text(pg_canvas *c, int font, float size, float x, float y, const char *s, uint32_t color, int align);
float pg_text_width(int font, float size, float scale, const char *s);
/* the fonts (TrueType data, carried in the plugin); once, before any text */
bool pg_fonts_init(void);
void pg_fonts_free(void);

/* a color with its alpha scaled */
static inline uint32_t pg_alpha(uint32_t c, float a) {
    uint32_t al = (uint32_t)((float)(c >> 24) * (a < 0 ? 0 : a > 1 ? 1 : a) + 0.5f);
    return (c & 0xffffffu) | al << 24;
}
/* between two colors */
uint32_t pg_mix(uint32_t a, uint32_t b, float t);

/* the canvas as a PNG file (for tests and screenshots); false on failure */
bool pg_write_png(const pg_canvas *c, const char *path);

#endif
