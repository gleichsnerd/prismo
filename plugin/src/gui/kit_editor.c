/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* kit_editor.c -- Prismo Kit's editor: sixteen pads to play and pick, the picked pad's sound,
 * and the step sequencer: patterns A-P, a grid of every pad's steps (click to set or clear,
 * shift-click for a soft hit, the wheel for velocity), with the playhead from the audio. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "editor.h"

#define W 980
#define H 644

typedef struct kt_ed {
    pg_editor base;
    kt_editor_api api;
    pg_ui ui;
    pg_param *info;
    int count;
    int pad, step_page;
    kt_display disp;
    unsigned last_version;
    int hit_pad; /* the pad held down by the mouse (-1) */
    bool drawn;
} kt_ed;

static int find(kt_ed *e, const char *id) {
    for (int i = 0; i < e->count; i++)
        if (e->info[i].id && !strcmp(e->info[i].id, id)) return i;
    return -1;
}

static void header(kt_ed *e) {
    pg_canvas *c = e->ui.c;
    pg_gradient(c, 0, 0, W, 46, 0xff0c0e13u, PG_BG);
    pg_rect(c, 0, 46, W, 1, PG_LINE);
    float px = 22, py = 13;
    pg_line(c, px + 8, py, px + 15, py + 14, 2.2f, PG_LILAC);
    pg_line(c, px + 15, py + 14, px, py + 14, 2.2f, PG_BLUE);
    pg_line(c, px, py + 14, px + 8, py, 2.2f, 0xffffb3d1u);
    pg_circle(c, px + 18, py - 1, 2, 0xfffff4e6u);
    float tw = pg_text(c, PG_FONT_UI, 19, 46, 30, "prismo", PG_BRIGHT, PG_LEFT);
    pg_text(c, PG_FONT_UI, 19, 50 + tw, 30, "kit", PG_LILAC, PG_LEFT);
    int n = e->api.kits(e->api.ctx), cur = e->api.kit_current(e->api.ctx);
    if (pg_button(&e->ui, "<", 160, 11, 24, 24, false, PG_LILAC) && n) e->api.kit_load(e->api.ctx, cur <= 0 ? n - 1 : cur - 1);
    pg_round(c, 188, 11, 190, 24, 6, PG_PANEL);
    pg_round_line(c, 188, 11, 190, 24, 6, 1, PG_LINE);
    const char *name = e->api.kit_name(e->api.ctx, cur);
    pg_clip(c, 190, 11, 186, 24);
    pg_text(c, PG_FONT_UI, 12, 283, 27.5f, name ? name : "", PG_BRIGHT, PG_CENTER);
    pg_unclip(c);
    if (pg_button(&e->ui, ">", 382, 11, 24, 24, false, PG_LILAC) && n) e->api.kit_load(e->api.ctx, cur < 0 || cur >= n - 1 ? 0 : cur + 1);
    /* the kit's own controls, small, on the right */
    static const char *const kit[] = {"volume", "swing", "steps_per_beat"};
    static const char *const labels[] = {"VOLUME", "SWING", "STEPS"};
    for (int k = 0; k < 3; k++) {
        int i = find(e, kit[k]);
        if (i < 0) continue;
        float x = 560 + (float)k * 140;
        pg_text(c, PG_FONT_MONO, 8.5f, x, 27, labels[k], PG_DIM, PG_RIGHT);
        if (e->info[i].stepped) pg_choice(&e->ui, i, x + 6, 13, 110, 20, PG_LILAC);
        else pg_slider(&e->ui, i, x + 6, 18, 110, 10, PG_LILAC);
    }
    float pk = e->disp.peak > 1 ? 1 : e->disp.peak;
    pg_round(c, 890, 18, 72, 8, 4, PG_PANEL2);
    pg_round(c, 890, 18, 72 * sqrtf(pk), 8, 4, pk > 0.98f ? PG_ROSE : PG_MINT);
}

static void pads(kt_ed *e) {
    pg_canvas *c = e->ui.c;
    pg_panel(&e->ui, 16, 56, 330, 330, "PADS", PG_LILAC);
    int over = -1;
    for (int p = 0; p < 16; p++) {
        int row = 3 - p / 4, col = p % 4; /* pad 1 bottom left, as on hardware */
        float x = 28 + (float)col * 78, y = 84 + (float)row * 74, s = 70;
        float act = e->disp.activity[p];
        bool sel = p == e->pad, hot = e->ui.menu < 0 && pg_hit(&e->ui, x, y, s, s - 4);
        if (hot) over = p;
        pg_round(c, x, y, s, s - 4, 9, pg_mix(PG_PANEL2, PG_LILAC, act * 0.55f));
        pg_round_line(c, x, y, s, s - 4, 9, sel ? 1.6f : 1, sel ? PG_LILAC : hot ? PG_DIM : PG_LINE);
        const char *name = e->api.pad_name(e->api.ctx, p);
        pg_clip(c, x + 4, y, s - 8, s);
        pg_text(c, PG_FONT_UI, 11, x + s / 2, y + 30, name ? name : "", PG_BRIGHT, PG_CENTER);
        pg_unclip(c);
        char num[24];
        static const char *const notes[12] = {"C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"};
        int n = e->api.pad_note(e->api.ctx, p);
        snprintf(num, sizeof num, "%d · %s%d", p + 1, notes[(n % 12 + 12) % 12], n / 12 - 1);
        pg_text(c, PG_FONT_MONO, 8, x + s / 2, y + 50, num, PG_DIM, PG_CENTER);
    }
    /* press to play and pick; let go to stop (pads in gate mode listen for that) */
    if (e->ui.pressed && !e->ui.menu_eaten && e->ui.menu < 0 && over >= 0) {
        e->pad = over;
        e->hit_pad = over;
        e->api.hit(e->api.ctx, over, e->ui.in.shift ? 0.45f : 0.9f);
        e->ui.redraw = true;
    }
    if (e->hit_pad >= 0 && !e->ui.in.down) {
        e->api.hit(e->api.ctx, e->hit_pad, 0);
        e->hit_pad = -1;
    }
}

static void pad_panel(kt_ed *e) {
    char title[64], id[32];
    const char *name = e->api.pad_name(e->api.ctx, e->pad);
    snprintf(title, sizeof title, "PAD %d  %s", e->pad + 1, name ? name : "");
    pg_panel(&e->ui, 356, 56, 608, 330, title, PG_BLUE);
    snprintf(id, sizeof id, "p%d_model", e->pad + 1);
    int model = find(e, id);
    if (model >= 0) pg_choice(&e->ui, model, 850, 62, 106, 20, PG_BLUE);
    static const char *const ps[] = {"level", "pan", "tune", "decay", "tone", "snap", "drive", "filter", "cutoff",
                                     "resonance", "send_a", "send_b", "vel_amp", "choke", "mode", "voices",
                                     "round_robin", "mute", "solo"};
    int k = 0;
    for (size_t j = 0; j < sizeof ps / sizeof *ps; j++) {
        snprintf(id, sizeof id, "p%d_%s", e->pad + 1, ps[j]);
        int i = find(e, id);
        if (i < 0) continue;
        pg_control(&e->ui, i, 366 + (float)(k % 7) * 84, 94 + (float)(k / 7) * 92, 84, PG_BLUE);
        k++;
    }
}

static void sequencer(kt_ed *e) {
    pg_canvas *c = e->ui.c;
    pg_panel(&e->ui, 16, 396, 948, 238, "SEQUENCER", PG_AMBER);
    int seq = find(e, "sequencer"), pat = find(e, "pattern");
    if (seq >= 0) pg_choice(&e->ui, seq, 110, 401, 110, 20, PG_AMBER);
    int pattern = pat >= 0 ? (int)lroundf(e->api.params.get(e->api.params.ctx, pat)) - 1 : 0;
    for (int t = 0; t < 16; t++) {
        char n[2] = {(char)('A' + t), 0};
        bool playing = e->disp.step >= 0 && e->disp.pattern == t;
        if (pg_button(&e->ui, n, 232 + (float)t * 25, 401, 22, 20, t == pattern, playing ? PG_MINT : PG_AMBER) && pat >= 0) {
            e->api.params.begin(e->api.params.ctx, pat);
            e->api.params.set(e->api.params.ctx, pat, (float)(t + 1));
            e->api.params.end(e->api.params.ctx, pat);
            pattern = t;
        }
    }
    /* the length, and which sixteen steps are shown */
    int len = e->api.length(e->api.ctx, pattern);
    char l[24];
    snprintf(l, sizeof l, "%d STEPS", len);
    pg_text(c, PG_FONT_MONO, 9, 712, 415, l, PG_TEXT, PG_CENTER);
    if (pg_button(&e->ui, "-", 662, 401, 20, 20, false, PG_AMBER) && len > 1) e->api.set_length(e->api.ctx, pattern, len - 1);
    if (pg_button(&e->ui, "+", 742, 401, 20, 20, false, PG_AMBER) && len < 64) e->api.set_length(e->api.ctx, pattern, len + 1);
    int pages = (len + 15) / 16;
    if (e->step_page >= pages) e->step_page = pages - 1;
    for (int p = 0; p < 4; p++) {
        char n[16];
        snprintf(n, sizeof n, "%d", p * 16 + 1);
        if (p < pages && pg_button(&e->ui, n, 780 + (float)p * 44, 401, 40, 20, p == e->step_page, PG_AMBER)) e->step_page = p;
    }
    /* the grid: every pad, sixteen steps */
    float gx = 104, gy = 428, cw = (948 - 96) / 16.f, rh = 12.6f;
    for (int s = 0; s < 16; s++) {
        int step = e->step_page * 16 + s;
        float x = gx + (float)s * cw;
        if (step >= len) {
            pg_rect(c, x, gy, cw - 2, rh * 16, pg_alpha(PG_BG, 0.6f));
            continue;
        }
        bool head = e->disp.step == step && e->disp.pattern == pattern;
        if (head) pg_round(c, x - 1, gy - 2, cw, rh * 16 + 3, 3, pg_alpha(PG_MINT, 0.18f));
        if (step % 4 == 0) {
            char n[16];
            snprintf(n, sizeof n, "%d", step + 1);
            pg_text(c, PG_FONT_MONO, 7.5f, x + 2, gy + rh * 16 + 9, n, PG_DIM, PG_LEFT);
        }
    }
    for (int r = 0; r < 16; r++) {
        int pad = r;
        float y = gy + (float)r * rh;
        const char *name = e->api.pad_name(e->api.ctx, pad);
        pg_clip(c, 26, y, 74, rh);
        pg_text(c, PG_FONT_MONO, 8, 28, y + rh - 3, name ? name : "", pad == e->pad ? PG_BRIGHT : PG_DIM, PG_LEFT);
        pg_unclip(c);
        for (int s = 0; s < 16; s++) {
            int step = e->step_page * 16 + s;
            if (step >= len) break;
            float x = gx + (float)s * cw;
            float v = e->api.step(e->api.ctx, pattern, pad, step);
            bool hot = e->ui.menu < 0 && pg_hit(&e->ui, x, y, cw - 2, rh - 1);
            uint32_t off = (step / 4) % 2 ? PG_PANEL2 : 0xff181b23u;
            pg_round(c, x, y, cw - 2, rh - 1.5f, 2.5f, v > 0 ? pg_mix(pg_alpha(PG_AMBER, 0.35f), PG_AMBER, v) : hot ? PG_LINE : off);
            if (pg_clicked(&e->ui, x, y, cw - 2, rh - 1)) {
                e->api.set_step(e->api.ctx, pattern, pad, step, v > 0 ? 0.f : e->ui.in.shift ? 0.4f : 0.85f);
                e->pad = pad;
                e->ui.redraw = true;
            } else if (hot && e->ui.in.wheel != 0 && v > 0) {
                float nv = fminf(1.f, fmaxf(0.05f, v + 0.05f * e->ui.in.wheel));
                e->api.set_step(e->api.ctx, pattern, pad, step, nv);
                e->ui.redraw = true;
            }
        }
    }
}

static void frame(void *self, pg_canvas *c, const pg_input *in) {
    kt_ed *e = self;
    if (e->api.display) e->api.display(e->api.ctx, &e->disp);
    pg_ui_begin(&e->ui, c, in);
    e->ui.redraw = false;
    pg_clear(c, PG_BG);
    header(e);
    pads(e);
    pad_panel(e);
    sequencer(e);
    pg_ui_end(&e->ui);
    e->last_version = e->disp.version;
    e->drawn = true;
}

static bool tick(void *self) {
    kt_ed *e = self;
    kt_display d;
    e->api.display(e->api.ctx, &d);
    return !e->drawn || e->ui.redraw || d.version != e->last_version;
}

static void destroy(void *self) {
    kt_ed *e = self;
    if (e->hit_pad >= 0) e->api.hit(e->api.ctx, e->hit_pad, 0);
    free(e->info);
    free(e);
}

pg_editor *kt_editor_new(const kt_editor_api *api) {
    kt_ed *e = calloc(1, sizeof *e);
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
    e->hit_pad = -1;
    e->base.self = e;
    e->base.w = W, e->base.h = H;
    e->base.frame = frame;
    e->base.tick = tick;
    e->base.destroy = destroy;
    return &e->base;
}
