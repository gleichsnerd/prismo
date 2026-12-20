/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* synth_editor.c -- Prismo's editor: four pages (oscillators, filters and amp, modulation,
 * effects) over every parameter, a preset bar, live wavetable and LFO displays, and a keyboard
 * to play it with. Laid out in the DAW's instrument-view style (see the design canvas). */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "editor.h"

#define W 980
#define H 700
#define KEYS_Y 652
#define NPAGES 4

typedef struct sy_ed {
    pg_editor base;
    sy_editor_api api;
    pg_ui ui;
    pg_param *info; /* every parameter, once */
    int count;
    int page, lfo, matrix_page, fx_slot;
    sy_display disp;
    unsigned last_version;
    int key_down; /* the keyboard's held key (-1) */
    pg_input last_in;
    bool drawn;
} sy_ed;

static const uint32_t osc_color[3] = {PG_LILAC, PG_BLUE, PG_AMBER};

/* ---- parameters by id ------------------------------------------------------------------------- */

static int find(sy_ed *e, const char *id) {
    for (int i = 0; i < e->count; i++)
        if (e->info[i].id && !strcmp(e->info[i].id, id)) return i;
    return -1;
}

static int findf(sy_ed *e, const char *fmt, const char *a) {
    char id[64];
    snprintf(id, sizeof id, fmt, a);
    return find(e, id);
}

static int findn(sy_ed *e, const char *fmt, int n) {
    char id[64];
    snprintf(id, sizeof id, fmt, n);
    return find(e, id);
}

/* a grid of controls from `ids` (already found), cols across, cell w x 58 */
static void grid(sy_ed *e, const int *ids, int n, float x, float y, int cols, float cw, uint32_t accent) {
    int k = 0;
    for (int i = 0; i < n; i++) {
        if (ids[i] < 0) continue;
        pg_control(&e->ui, ids[i], x + (float)(k % cols) * cw, y + (float)(k / cols) * 60, cw, accent);
        k++;
    }
}

static void grid_ids(sy_ed *e, const char *prefix, const char *const *names, int n, float x, float y, int cols, float cw,
                     uint32_t accent) {
    int ids[48];
    for (int i = 0; i < n && i < 48; i++) {
        char id[64];
        snprintf(id, sizeof id, "%s%s", prefix, names[i]);
        ids[i] = find(e, id);
    }
    grid(e, ids, n < 48 ? n : 48, x, y, cols, cw, accent);
}

/* ---- the oscillators -------------------------------------------------------------------------- */

static void scope(sy_ed *e, int w, float x, float y, float sw, float sh) {
    pg_canvas *c = e->ui.c;
    pg_round(c, x, y, sw, sh, 6, PG_BG);
    pg_rect(c, x + 6, y + sh / 2, sw - 12, 1, PG_LINE);
    float pts[128];
    for (int i = 0; i < 64; i++) {
        float v = e->disp.shape[w][i];
        v = v > 1.2f ? 1.2f : v < -1.2f ? -1.2f : v;
        pts[2 * i] = x + 6 + (sw - 12) * (float)i / 63.f;
        pts[2 * i + 1] = y + sh / 2 - v * (sh / 2 - 6);
    }
    pg_polyline(c, pts, 64, 1.6f, osc_color[w]);
}

static void page_osc(sy_ed *e) {
    static const char *const names[] = {"level", "octave", "semi", "fine", "position", "warp", "warp_mode", "warp2",
                                        "warp2_mode", "warp_src", "unison", "detune", "width", "pan", "phase", "random",
                                        "blend", "scan", "bal", "route", "start", "keytrack", "loop", "loop_start",
                                        "loop_end", "key_lo", "key_hi", "smp_random"};
    static const char *const letters[] = {"a", "b", "c"};
    static const char *const titles[] = {"OSC A", "OSC B", "OSC C"};
    for (int w = 0; w < 3; w++) {
        float x = 16 + (float)w * 322, y = 56, pw = 310;
        pg_panel(&e->ui, x, y, pw, 440, titles[w], osc_color[w]);
        int type = findf(e, "%s_type", letters[w]), table = findf(e, "%s_table", letters[w]);
        if (type >= 0) pg_choice(&e->ui, type, x + 96, y + 6, 98, 20, osc_color[w]);
        if (table >= 0) pg_choice(&e->ui, table, x + 200, y + 6, 98, 20, osc_color[w]);
        scope(e, w, x + 12, y + 34, pw - 24, 66);
        char prefix[8];
        snprintf(prefix, sizeof prefix, "%s_", letters[w]);
        grid_ids(e, prefix, names, (int)(sizeof names / sizeof *names), x + 8, y + 108, 6, (pw - 16) / 6, osc_color[w]);
    }
    static const char *const sub[] = {"level", "octave", "shape", "route", "balance", "follow", "bus1", "bus2"};
    static const char *const noise[] = {"level", "color", "type", "pitch", "route", "phase", "random", "balance", "bus1", "bus2"};
    pg_panel(&e->ui, 16, 506, 474, 138, "SUB", PG_MINT);
    grid_ids(e, "sub_", sub, 8, 24, 538, 8, 57, PG_MINT);
    pg_panel(&e->ui, 500, 506, 464, 138, "NOISE", PG_ROSE);
    grid_ids(e, "noise_", noise, 10, 506, 538, 10, 45.2f, PG_ROSE);
}

/* ---- filters, amp, global --------------------------------------------------------------------- */

static float val(sy_ed *e, const char *id, float def) {
    int i = find(e, id);
    return i >= 0 ? e->api.params.get(e->api.params.ctx, i) : def;
}

/* an envelope's shape from its attack, decay, sustain and release */
static void env_graph(sy_ed *e, float x, float y, float w, float h, float a, float d, float s, float r, uint32_t color) {
    pg_canvas *c = e->ui.c;
    pg_round(c, x, y, w, h, 6, PG_BG);
    float ta = log1pf(a / 10.f), td = log1pf(d / 10.f), tr = log1pf(r / 10.f), hold = 1.2f;
    float total = ta + td + hold + tr + 1e-3f, sx = (w - 16) / total;
    float x0 = x + 8, y0 = y + h - 8, top = y + 8, sy = y0 - (y0 - top) * (s < 0 ? 0 : s > 1 ? 1 : s);
    float pts[] = {x0, y0, x0 + ta * sx, top, x0 + (ta + td) * sx, sy, x0 + (ta + td + hold) * sx, sy,
                   x0 + total * sx, y0};
    pg_polyline(c, pts, 5, 1.8f, color);
    for (int k = 1; k < 4; k++) pg_circle(c, pts[2 * k], pts[2 * k + 1], 2.5f, color);
}

static void page_filter(sy_ed *e) {
    static const char *const f[] = {"type", "cutoff", "reso", "drive", "key", "mix", "var", "spread", "bus1", "bus2", "out"};
    static const uint32_t fc[2] = {PG_BLUE, PG_LILAC};
    for (int k = 0; k < 2; k++) {
        float x = 16 + (float)k * 484;
        pg_panel(&e->ui, x, 56, 474, 162, k ? "FILTER 2" : "FILTER 1", fc[k]);
        grid_ids(e, k ? "f2_" : "f1_", f, 11, x + 8, 86, 6, 76, fc[k]);
    }
    int route = find(e, "route");
    pg_panel(&e->ui, 16, 228, 948, 196, "AMP", PG_MINT);
    if (route >= 0) {
        pg_text(e->ui.c, PG_FONT_MONO, 9, 840, 248, "FILTER ROUTING", PG_DIM, PG_RIGHT);
        pg_choice(&e->ui, route, 848, 234, 108, 20, PG_MINT);
    }
    env_graph(e, 28, 262, 290, 150, val(e, "env_attack", 2), val(e, "env_decay", 400), val(e, "env_sustain", 0.8f),
              val(e, "env_release", 300), PG_MINT);
    static const char *const amp[] = {"env_attack", "env_decay", "env_sustain", "env_release", "amp_hold", "amp_curve_a",
                                      "amp_curve_d", "amp_curve_r", "rise_time", "rise_sync", "fall_time", "level"};
    grid_ids(e, "", amp, 12, 330, 262, 6, 104, PG_MINT);
    pg_panel(&e->ui, 16, 434, 948, 210, "GLOBAL", PG_AMBER);
    static const char *const glob[] = {"glide", "play_mode", "drift", "mod_wheel", "out_gain", "main_send", "bus1_send",
                                       "bus2_send", "bus_return", "split_low", "split_high", "split_slope", "rack_drive"};
    grid_ids(e, "", glob, 13, 24, 466, 8, 116, PG_AMBER);
}

/* ---- modulation ------------------------------------------------------------------------------- */

static void page_mod(sy_ed *e) {
    static const char *const env[] = {"attack", "decay", "sustain", "release", "hold", "curve_a", "curve_d", "curve_r"};
    for (int k = 0; k < 3; k++) {
        float x = 16 + (float)k * 322;
        char title[16], prefix[16];
        snprintf(title, sizeof title, "ENV %d", k + 2);
        snprintf(prefix, sizeof prefix, "env%d_", k + 2);
        pg_panel(&e->ui, x, 56, 310, 176, title, PG_MINT);
        float lv = e->disp.env[k + 1];
        pg_round(e->ui.c, x + 250, 12 + 56, 50, 6, 3, PG_BG);
        pg_round(e->ui.c, x + 250, 12 + 56, 50 * (lv < 0 ? 0 : lv > 1 ? 1 : lv), 6, 3, PG_MINT);
        grid_ids(e, prefix, env, 8, x + 8, 92, 4, 73, PG_MINT);
    }
    /* the LFOs, one at a time */
    pg_panel(&e->ui, 16, 242, 474, 176, "LFO", PG_BLUE);
    for (int l = 0; l < 10; l++) {
        char n[4];
        snprintf(n, sizeof n, "%d", l + 1);
        if (pg_button(&e->ui, n, 64 + (float)l * 30, 248, 26, 20, e->lfo == l, PG_BLUE)) e->lfo = l;
    }
    float lv = e->disp.lfo[e->lfo];
    pg_round(e->ui.c, 372, 252, 108, 12, 6, PG_BG);
    float mid = 372 + 54, to = mid + 52 * (lv < -1 ? -1 : lv > 1 ? 1 : lv);
    pg_round(e->ui.c, fminf(mid, to), 254, fabsf(to - mid) + 1, 8, 4, PG_BLUE);
    static const char *const lfo[] = {"rate", "sync", "shape", "mode", "phase", "rise", "smooth"};
    char prefix[16];
    snprintf(prefix, sizeof prefix, "lfo%d_", e->lfo + 1);
    grid_ids(e, prefix, lfo, 7, 24, 300, 7, 65, PG_BLUE);
    /* macros */
    pg_panel(&e->ui, 500, 242, 464, 176, "MACROS", PG_AMBER);
    int ids[8];
    for (int k = 0; k < 8; k++) ids[k] = findn(e, "macro%d", k + 1);
    grid(e, ids, 8, 508, 274, 4, 112, PG_AMBER);
    /* the matrix, eight routes at a time */
    pg_panel(&e->ui, 16, 428, 948, 216, "MATRIX", PG_ROSE);
    static const char *const pages[] = {"1-8", "9-16", "17-24", "25-32", "33-40", "41-48", "49-56", "57-64"};
    e->matrix_page = pg_tabs(&e->ui, pages, 8, e->matrix_page, 110, 430, 26, PG_ROSE);
    static const char *const heads[] = {"SOURCE", "DESTINATION", "AMOUNT", "BY", "CURVE", "POLARITY"};
    static const float hx[] = {60, 220, 420, 690, 820, 880};
    for (int k = 0; k < 6; k++) pg_text(e->ui.c, PG_FONT_MONO, 8.5f, 16 + hx[k], 470, heads[k], PG_DIM, PG_LEFT);
    for (int r = 0; r < 8; r++) {
        int n = e->matrix_page * 8 + r + 1;
        float y = 478 + (float)r * 20.5f;
        char num[16];
        snprintf(num, sizeof num, "%02d", n);
        pg_text(e->ui.c, PG_FONT_MONO, 9, 40, y + 13, num, PG_DIM, PG_LEFT);
        int src = findn(e, "mod%d_source", n), dst = findn(e, "mod%d_dest", n), amt = findn(e, "mod%d_amount", n),
            aux = findn(e, "mod%d_aux", n), crv = findn(e, "mod%d_curve", n), bip = findn(e, "mod%d_bipolar", n);
        if (src >= 0) pg_choice(&e->ui, src, 76, y, 150, 18, PG_ROSE);
        if (dst >= 0) pg_choice(&e->ui, dst, 236, y, 190, 18, PG_ROSE);
        if (amt >= 0) pg_slider(&e->ui, amt, 436, y + 3, 260, 12, PG_ROSE);
        if (aux >= 0) pg_choice(&e->ui, aux, 706, y, 120, 18, PG_ROSE);
        if (crv >= 0) pg_slider(&e->ui, crv, 836, y + 3, 50, 12, PG_ROSE);
        if (bip >= 0) pg_choice(&e->ui, bip, 896, y, 60, 18, PG_ROSE);
    }
}

/* ---- effects ---------------------------------------------------------------------------------- */

static void page_fx(sy_ed *e) {
    pg_panel(&e->ui, 16, 56, 300, 588, "RACK", PG_LILAC);
    for (int s = 0; s < 12; s++) {
        float y = 84 + (float)s * 46;
        bool sel = e->fx_slot == s;
        pg_round(e->ui.c, 24, y, 284, 40, 7, sel ? pg_alpha(PG_LILAC, 0.16f) : PG_PANEL2);
        if (sel) pg_round_line(e->ui.c, 24, y, 284, 40, 7, 1, PG_LILAC);
        char n[8];
        snprintf(n, sizeof n, "%d", s + 1);
        pg_text(e->ui.c, PG_FONT_UI, 13, 40, y + 25, n, sel ? PG_BRIGHT : PG_DIM, PG_CENTER);
        int type = findn(e, "fx%d_type", s + 1), mix = findn(e, "fx%d_mix", s + 1);
        if (type >= 0) pg_choice(&e->ui, type, 58, y + 10, 130, 20, PG_LILAC);
        if (mix >= 0) pg_slider(&e->ui, mix, 198, y + 15, 70, 10, PG_LILAC);
        if (pg_clicked(&e->ui, 24, y, 30, 40) || pg_clicked(&e->ui, 272, y, 36, 40)) e->fx_slot = s, e->ui.redraw = true;
        pg_text(e->ui.c, PG_FONT_MONO, 8, 290, y + 24, sel ? "<" : ">", PG_DIM, PG_CENTER);
    }
    char title[32], prefix[16];
    snprintf(title, sizeof title, "FX %d", e->fx_slot + 1);
    snprintf(prefix, sizeof prefix, "fx%d_", e->fx_slot + 1);
    pg_panel(&e->ui, 326, 56, 638, 304, title, PG_LILAC);
    int type = findn(e, "fx%d_type", e->fx_slot + 1);
    if (type >= 0) pg_choice(&e->ui, type, 400, 62, 150, 20, PG_LILAC);
    static const char *const knobs[] = {"mix", "a", "b", "c", "d", "e", "f", "g", "h", "place", "out", "lo", "hi", "wlo", "whi"};
    grid_ids(e, prefix, knobs, 15, 334, 96, 8, 78, PG_LILAC);
    pg_panel(&e->ui, 326, 370, 638, 274, "BUSES AND SPLIT", PG_BLUE);
    static const char *const bus[] = {"bus1_send", "bus2_send", "bus_return", "split_low", "split_high", "split_slope",
                                      "rack_drive", "main_send", "out_gain"};
    grid_ids(e, "", bus, 9, 334, 404, 5, 124, PG_BLUE);
}

/* ---- the keyboard ------------------------------------------------------------------------------- */

static void keyboard(sy_ed *e) {
    pg_canvas *c = e->ui.c;
    const int first = 36, whites = 28; /* C2 up four octaves */
    float x0 = 16, kw = (float)(W - 32) / (float)whites, kh = 40, y = KEYS_Y + 4;
    static const int white_of[7] = {0, 2, 4, 5, 7, 9, 11};
    int hover = -1;
    /* black keys first, for hit testing */
    for (int pass = 0; pass < 2; pass++)
        for (int wk = 0; wk < whites; wk++) {
            int oct = wk / 7, n = white_of[wk % 7];
            if (pass == 0) {
                if (n == 4 || n == 11) continue;
                float bx = x0 + (float)(wk + 1) * kw - kw * 0.3f;
                if (hover < 0 && pg_hit(&e->ui, bx, y, kw * 0.6f, kh * 0.6f)) hover = first + oct * 12 + n + 1;
            } else if (hover < 0 && pg_hit(&e->ui, x0 + (float)wk * kw, y, kw, kh)) {
                hover = first + oct * 12 + n;
            }
        }
    /* play: press, slide across, release */
    int want = e->ui.in.down && e->ui.menu < 0 && e->ui.active < 0 && (e->key_down >= 0 || e->ui.pressed) ? hover : -1;
    if (e->ui.pressed && hover < 0) want = -1;
    if (want != e->key_down) {
        if (e->key_down >= 0) e->api.note(e->api.ctx, e->key_down, 0);
        if (want >= 0) e->api.note(e->api.ctx, want, 0.8f);
        e->key_down = want;
        e->ui.redraw = true;
    }
    for (int wk = 0; wk < whites; wk++) {
        int key = first + (wk / 7) * 12 + white_of[wk % 7];
        pg_round(c, x0 + (float)wk * kw + 1, y, kw - 2, kh, 3, key == e->key_down ? PG_LILAC : 0xffd9dce4u);
        if (wk % 7 == 0) {
            char n[8];
            snprintf(n, sizeof n, "C%d", wk / 7 + 2);
            pg_text(c, PG_FONT_MONO, 8, x0 + (float)wk * kw + kw / 2, y + kh - 5, n, 0xff6a6f7au, PG_CENTER);
        }
    }
    for (int wk = 0; wk < whites; wk++) {
        int n = white_of[wk % 7];
        if (n == 4 || n == 11) continue;
        int key = first + (wk / 7) * 12 + n + 1;
        float bx = x0 + (float)(wk + 1) * kw - kw * 0.3f;
        pg_round(c, bx, y, kw * 0.6f, kh * 0.6f, 2, key == e->key_down ? PG_LILAC : 0xff15171du);
    }
}

/* ---- the frame -------------------------------------------------------------------------------- */

static void header(sy_ed *e) {
    pg_canvas *c = e->ui.c;
    pg_gradient(c, 0, 0, W, 46, 0xff0c0e13u, PG_BG);
    pg_rect(c, 0, 46, W, 1, PG_LINE);
    /* the wordmark: a little prism and the name */
    float px = 22, py = 13;
    pg_line(c, px + 8, py, px + 15, py + 14, 2.2f, PG_LILAC);
    pg_line(c, px + 15, py + 14, px, py + 14, 2.2f, PG_BLUE);
    pg_line(c, px, py + 14, px + 8, py, 2.2f, 0xffffb3d1u);
    pg_circle(c, px + 18, py - 1, 2, 0xfffff4e6u);
    pg_text(c, PG_FONT_UI, 19, 46, 30, "prismo", PG_BRIGHT, PG_LEFT);
    /* presets */
    int n = e->api.presets ? e->api.presets(e->api.ctx) : 0, cur = n ? e->api.preset_current(e->api.ctx) : -1;
    if (pg_button(&e->ui, "<", 140, 11, 24, 24, false, PG_LILAC) && n) e->api.preset_load(e->api.ctx, cur <= 0 ? n - 1 : cur - 1);
    pg_round(c, 168, 11, 190, 24, 6, PG_PANEL);
    pg_round_line(c, 168, 11, 190, 24, 6, 1, PG_LINE);
    const char *name = cur >= 0 ? e->api.preset_name(e->api.ctx, cur) : "Init";
    pg_clip(c, 170, 11, 186, 24);
    pg_text(c, PG_FONT_UI, 12, 263, 27.5f, name ? name : "", PG_BRIGHT, PG_CENTER);
    pg_unclip(c);
    if (pg_button(&e->ui, ">", 362, 11, 24, 24, false, PG_LILAC) && n) e->api.preset_load(e->api.ctx, cur < 0 || cur >= n - 1 ? 0 : cur + 1);
    static const char *const pages[NPAGES] = {"OSCILLATORS", "FILTER + AMP", "MODULATION", "EFFECTS"};
    int p = pg_tabs(&e->ui, pages, NPAGES, e->page, 420, 8, 34, PG_LILAC);
    if (p != e->page) e->page = p, e->ui.menu = -1;
    /* voices and level */
    char v[16];
    snprintf(v, sizeof v, "%d", e->disp.voices);
    pg_text(c, PG_FONT_MONO, 9, 878, 21, "VOICES", PG_DIM, PG_RIGHT);
    pg_text(c, PG_FONT_MONO, 11, 878, 35, v, PG_TEXT, PG_RIGHT);
    float pk = e->disp.peak > 1 ? 1 : e->disp.peak;
    pg_round(c, 890, 18, 72, 8, 4, PG_PANEL2);
    pg_round(c, 890, 18, 72 * sqrtf(pk), 8, 4, pk > 0.98f ? PG_ROSE : PG_MINT);
}

static void frame(void *self, pg_canvas *c, const pg_input *in) {
    sy_ed *e = self;
    e->last_in = *in;
    if (e->api.display) e->api.display(e->api.ctx, &e->disp);
    pg_ui_begin(&e->ui, c, in);
    e->ui.redraw = false;
    pg_clear(c, PG_BG);
    header(e);
    switch (e->page) {
    case 0: page_osc(e); break;
    case 1: page_filter(e); break;
    case 2: page_mod(e); break;
    default: page_fx(e); break;
    }
    keyboard(e);
    pg_ui_end(&e->ui);
    e->last_version = e->disp.version;
    e->drawn = true;
}

static bool tick(void *self) {
    sy_ed *e = self;
    sy_display d;
    if (e->api.display) e->api.display(e->api.ctx, &d);
    else d.version = e->last_version;
    return !e->drawn || e->ui.redraw || d.version != e->last_version;
}

static void destroy(void *self) {
    sy_ed *e = self;
    if (e->key_down >= 0) e->api.note(e->api.ctx, e->key_down, 0);
    free(e->info);
    free(e);
}

pg_editor *sy_editor_new(const sy_editor_api *api) {
    sy_ed *e = calloc(1, sizeof *e);
    if (!e) return NULL;
    e->api = *api;
    e->count = api->params.count(api->params.ctx);
    e->info = calloc((size_t)e->count + 1, sizeof *e->info);
    if (!e->info) {
        free(e);
        return NULL;
    }
    for (int i = 0; i < e->count; i++) api->params.info(api->params.ctx, i, &e->info[i]);
    pg_ui_init(&e->ui, &e->api.params);
    e->key_down = -1;
    e->base.self = e;
    e->base.w = W, e->base.h = H;
    e->base.frame = frame;
    e->base.tick = tick;
    e->base.destroy = destroy;
    return &e->base;
}
