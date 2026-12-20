/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* sampler_editor.c -- Prismo Sampler's editor: the zone map (keys across, velocity up), the
 * picked zone with its sample's waveform and every zone setting, and the voice and filter.
 * Samples come in through "Add sample" (a WAV file, mapped over every key). The zone settings
 * aren't plugin parameters; they're edited through a second, small host of the editor's own, so
 * the same knobs and lists serve both. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "editor.h"

#define W 980
#define H 640
#define ZF 10000 /* the zone host's controls are numbered from here, apart from the parameters */

enum {
    F_ROOT, F_TUNE, F_KEY_LO, F_KEY_HI, F_VEL_LO, F_VEL_HI, F_GAIN, F_PAN, F_LOOP, F_LOOP_START, F_LOOP_END,
    F_LOOP_FADE, F_START, F_END, F_ONE_SHOT, F_TRIGGER, F_RR_GROUP, F_RR_SLOT, F_CHOKE, F_KEY_TRACK, F_COUNT
};

typedef struct sm_ed {
    pg_editor base;
    sm_editor_api api;
    pg_host zone_host;
    pg_ui ui;
    pg_param *info;
    int count;
    int zone; /* the picked zone (-1) */
    sm_display disp;
    unsigned last_version;
    int key_down;
    bool drawn;
    char msg[96];
} sm_ed;

static const uint32_t zone_colors[6] = {PG_LILAC, PG_BLUE, PG_AMBER, PG_MINT, PG_ROSE, 0xff9be7ffu};

/* ---- the zone host: the picked zone's settings as controls ------------------------------------- */

static int z_count(void *ctx) { return F_COUNT; }

static bool z_info(void *ctx, int i, pg_param *p) {
    sm_ed *e = ctx;
    prismo_sampler_zone z;
    int f = i - ZF;
    if (f < 0 || f >= F_COUNT || e->zone < 0 || !e->api.zone(e->api.ctx, e->zone, &z)) return false;
    float frames = (float)e->api.sample_frames(e->api.ctx, z.sample);
    static const struct { const char *label; float lo, hi, def; bool st; int ch; } t[F_COUNT] = {
        {"ROOT", 0, 127, 60, true, 0},      {"TUNE", -24, 24, 0, false, 0},   {"KEY LOW", 0, 127, 0, true, 0},
        {"KEY HIGH", 0, 127, 127, true, 0}, {"VEL LOW", 0, 127, 0, true, 0},  {"VEL HIGH", 0, 127, 127, true, 0},
        {"GAIN", -48, 12, 0, false, 0},     {"PAN", -1, 1, 0, false, 0},      {"LOOP", 0, 3, 0, true, 4},
        {"LOOP START", 0, 1, 0, false, 0},  {"LOOP END", 0, 1, 0, false, 0},  {"LOOP FADE", 0, 1, 0, false, 0},
        {"START", 0, 1, 0, false, 0},       {"END", 0, 1, 0, false, 0},       {"ONE SHOT", 0, 1, 0, true, 0},
        {"TRIGGER", 0, 1, 0, true, 2},      {"RR GROUP", 0, 16, 0, true, 0},  {"RR SLOT", 0, 16, 0, true, 0},
        {"CHOKE", 0, 8, 0, true, 0},        {"KEY TRACK", 0, 1, 1, false, 0},
    };
    memset(p, 0, sizeof *p);
    snprintf(p->label, sizeof p->label, "%s", t[f].label);
    p->min = t[f].lo, p->max = t[f].hi, p->def = t[f].def, p->stepped = t[f].st, p->choices = t[f].ch;
    if (f >= F_LOOP_START && f <= F_END) p->max = frames > 1 ? frames : 1, p->stepped = false; /* frames, by knob */
    if (f == F_END || f == F_LOOP_END) p->def = 0;
    return true;
}

static float z_get(void *ctx, int i) {
    sm_ed *e = ctx;
    prismo_sampler_zone z;
    if (e->zone < 0 || !e->api.zone(e->api.ctx, e->zone, &z)) return 0;
    switch (i - ZF) {
    case F_ROOT: return z.root;
    case F_TUNE: return z.tune;
    case F_KEY_LO: return z.key_lo;
    case F_KEY_HI: return z.key_hi;
    case F_VEL_LO: return roundf(z.vel_lo * 127);
    case F_VEL_HI: return roundf(z.vel_hi * 127);
    case F_GAIN: return z.gain_db;
    case F_PAN: return z.pan;
    case F_LOOP: return (float)z.loop_mode;
    case F_LOOP_START: return (float)z.loop_start;
    case F_LOOP_END: return (float)z.loop_end;
    case F_LOOP_FADE: return (float)z.loop_fade;
    case F_START: return (float)z.start;
    case F_END: return (float)z.end;
    case F_ONE_SHOT: return (float)z.one_shot;
    case F_TRIGGER: return (float)z.trigger;
    case F_RR_GROUP: return (float)z.rr_group;
    case F_RR_SLOT: return (float)z.rr_slot;
    case F_CHOKE: return (float)z.choke_group;
    case F_KEY_TRACK: return z.key_track;
    default: return 0;
    }
}

static void z_set(void *ctx, int i, float v) {
    sm_ed *e = ctx;
    prismo_sampler_zone z;
    if (e->zone < 0 || !e->api.zone(e->api.ctx, e->zone, &z)) return;
    int n = (int)lroundf(v);
    switch (i - ZF) {
    case F_ROOT: z.root = v; break;
    case F_TUNE: z.tune = v; break;
    case F_KEY_LO: z.key_lo = v, z.key_hi = fmaxf(z.key_hi, v); break;
    case F_KEY_HI: z.key_hi = v, z.key_lo = fminf(z.key_lo, v); break;
    case F_VEL_LO: z.vel_lo = v / 127.f, z.vel_hi = fmaxf(z.vel_hi, z.vel_lo); break;
    case F_VEL_HI: z.vel_hi = v / 127.f, z.vel_lo = fminf(z.vel_lo, z.vel_hi); break;
    case F_GAIN: z.gain_db = v; break;
    case F_PAN: z.pan = v; break;
    case F_LOOP: z.loop_mode = n; break;
    case F_LOOP_START: z.loop_start = n; break;
    case F_LOOP_END: z.loop_end = n; break;
    case F_LOOP_FADE: z.loop_fade = n; break;
    case F_START: z.start = n; break;
    case F_END: z.end = n; break;
    case F_ONE_SHOT: z.one_shot = n; break;
    case F_TRIGGER: z.trigger = n; break;
    case F_RR_GROUP: z.rr_group = n; break;
    case F_RR_SLOT: z.rr_slot = n; break;
    case F_CHOKE: z.choke_group = n; break;
    case F_KEY_TRACK: z.key_track = v; break;
    default: return;
    }
    e->api.set_zone(e->api.ctx, e->zone, &z);
}

static void z_noop(void *ctx, int i) {}

static void z_text(void *ctx, int i, float v, char *buf, int size) {
    static const char *const notes[12] = {"C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"};
    static const char *const loops[4] = {"OFF", "FORWARD", "PING-PONG", "SUSTAIN"};
    int n = (int)lroundf(v);
    switch (i - ZF) {
    case F_ROOT:
    case F_KEY_LO:
    case F_KEY_HI: snprintf(buf, (size_t)size, "%s%d", notes[(n % 12 + 12) % 12], n / 12 - 1); break;
    case F_LOOP: snprintf(buf, (size_t)size, "%s", n >= 0 && n < 4 ? loops[n] : "?"); break;
    case F_TRIGGER: snprintf(buf, (size_t)size, "%s", n ? "RELEASE" : "ATTACK"); break;
    case F_ONE_SHOT: snprintf(buf, (size_t)size, "%s", n ? "ON" : "OFF"); break;
    case F_TUNE: snprintf(buf, (size_t)size, "%+.2f st", v); break;
    case F_GAIN: snprintf(buf, (size_t)size, "%.1f dB", v); break;
    case F_PAN: snprintf(buf, (size_t)size, "%.2f", v); break;
    case F_KEY_TRACK: snprintf(buf, (size_t)size, "%.0f%%", v * 100); break;
    case F_END:
    case F_LOOP_END:
        if (n == 0) {
            snprintf(buf, (size_t)size, "END");
            break;
        }
        /* fall through */
    default: snprintf(buf, (size_t)size, "%d", n); break;
    }
}

/* ---- drawing ------------------------------------------------------------------------------------ */

static void header(sm_ed *e) {
    pg_canvas *c = e->ui.c;
    pg_gradient(c, 0, 0, W, 46, 0xff0c0e13u, PG_BG);
    pg_rect(c, 0, 46, W, 1, PG_LINE);
    float px = 22, py = 13;
    pg_line(c, px + 8, py, px + 15, py + 14, 2.2f, PG_LILAC);
    pg_line(c, px + 15, py + 14, px, py + 14, 2.2f, PG_BLUE);
    pg_line(c, px, py + 14, px + 8, py, 2.2f, 0xffffb3d1u);
    pg_circle(c, px + 18, py - 1, 2, 0xfffff4e6u);
    float tw = pg_text(c, PG_FONT_UI, 19, 46, 30, "prismo", PG_BRIGHT, PG_LEFT);
    pg_text(c, PG_FONT_UI, 19, 50 + tw, 30, "sampler", PG_BLUE, PG_LEFT);
    int n = e->api.presets(e->api.ctx), cur = e->api.preset_current(e->api.ctx);
    if (pg_button(&e->ui, "<", 210, 11, 24, 24, false, PG_BLUE) && n) e->api.preset_load(e->api.ctx, cur <= 0 ? n - 1 : cur - 1), e->zone = -1;
    pg_round(c, 238, 11, 190, 24, 6, PG_PANEL);
    pg_round_line(c, 238, 11, 190, 24, 6, 1, PG_LINE);
    const char *name = e->api.preset_name(e->api.ctx, cur >= 0 ? cur : -1);
    pg_clip(c, 240, 11, 186, 24);
    pg_text(c, PG_FONT_UI, 12, 333, 27.5f, name ? name : "", PG_BRIGHT, PG_CENTER);
    pg_unclip(c);
    if (pg_button(&e->ui, ">", 432, 11, 24, 24, false, PG_BLUE) && n) e->api.preset_load(e->api.ctx, cur < 0 || cur >= n - 1 ? 0 : cur + 1), e->zone = -1;
    if (pg_button(&e->ui, "+ ADD SAMPLE", 486, 11, 116, 24, false, PG_BLUE)) {
        int z = e->api.add_file(e->api.ctx);
        if (z >= 0) e->zone = z, snprintf(e->msg, sizeof e->msg, "added zone %d", z + 1);
        else snprintf(e->msg, sizeof e->msg, "no WAV file added");
    }
    if (pg_button(&e->ui, "REMOVE ZONE", 608, 11, 110, 24, false, PG_ROSE) && e->zone >= 0) {
        e->api.remove_zone(e->api.ctx, e->zone);
        e->zone = -1;
    }
    if (e->msg[0]) pg_text(c, PG_FONT_MONO, 8.5f, 726, 27, e->msg, PG_DIM, PG_LEFT);
    char v[16];
    snprintf(v, sizeof v, "%d", e->disp.voices);
    pg_text(c, PG_FONT_MONO, 9, 878, 21, "VOICES", PG_DIM, PG_RIGHT);
    pg_text(c, PG_FONT_MONO, 11, 878, 35, v, PG_TEXT, PG_RIGHT);
    float pk = e->disp.peak > 1 ? 1 : e->disp.peak;
    pg_round(c, 890, 18, 72, 8, 4, PG_PANEL2);
    pg_round(c, 890, 18, 72 * sqrtf(pk), 8, 4, pk > 0.98f ? PG_ROSE : PG_MINT);
}

/* the map: keys 0..127 across, velocity 0..127 up */
static void zone_map(sm_ed *e) {
    pg_canvas *c = e->ui.c;
    pg_panel(&e->ui, 16, 56, 948, 248, "ZONES", PG_BLUE);
    float mx = 28, my = 82, mw = 924, mh = 160, kw = mw / 128;
    pg_round(c, mx, my, mw, mh, 6, PG_BG);
    for (int o = 0; o <= 10; o++) { /* the octaves */
        float x = mx + (float)(o * 12) * kw;
        pg_rect(c, x, my, 1, mh, PG_LINE);
        char n[8];
        snprintf(n, sizeof n, "C%d", o - 1);
        pg_text(c, PG_FONT_MONO, 7.5f, x + 2, my + mh - 3, n, PG_DIM, PG_LEFT);
    }
    int nz = e->api.zones(e->api.ctx), hit = -1;
    for (int pass = 0; pass < 2; pass++)
        for (int i = 0; i < nz; i++) {
            prismo_sampler_zone z;
            if (!e->api.zone(e->api.ctx, i, &z)) continue;
            float x0 = mx + z.key_lo * kw, x1 = mx + (z.key_hi + 1) * kw;
            float y0 = my + mh - (z.vel_hi * 127 + 1) / 128 * mh, y1 = my + mh - z.vel_lo * 127 / 128 * mh;
            bool sel = i == e->zone;
            if (pass == 0) {
                bool on = false;
                for (int k = 0; k < e->disp.nsounding; k++) on |= e->disp.sounding[k] == i;
                uint32_t col = zone_colors[z.sample % 6];
                pg_round(c, x0 + 0.5f, y0 + 0.5f, x1 - x0 - 1, y1 - y0 - 1, 3, pg_alpha(col, on ? 0.55f : 0.16f));
                pg_round_line(c, x0 + 0.5f, y0 + 0.5f, x1 - x0 - 1, y1 - y0 - 1, 3, 1, pg_alpha(col, 0.6f));
                if (e->ui.menu < 0 && pg_hit(&e->ui, x0, y0, x1 - x0, y1 - y0)) hit = i; /* the last drawn is on top */
            } else if (sel) {
                pg_round_line(c, x0 - 1, y0 - 1, x1 - x0 + 2, y1 - y0 + 2, 4, 2, PG_BRIGHT);
                pg_rect(c, mx + (z.root + 0.5f) * kw - 0.5f, y0, 1, y1 - y0, PG_BRIGHT);
            }
        }
    if (pg_clicked(&e->ui, mx, my, mw, mh)) {
        e->zone = hit;
        e->ui.redraw = true;
    }
    /* the keyboard under it, to play */
    float ky = my + mh + 6, kh = 18;
    int over = -1;
    for (int k = 0; k < 128; k++) {
        static const bool black[12] = {0, 1, 0, 1, 0, 0, 1, 0, 1, 0, 1, 0};
        float x = mx + (float)k * kw;
        bool b = black[k % 12];
        pg_rect(c, x + 0.5f, ky, kw - 1, kh, k == e->key_down ? PG_BLUE : b ? 0xff1b1e26u : 0xffcfd3dcu);
        if (pg_hit(&e->ui, x, ky, kw, kh)) over = k;
    }
    int want = e->ui.in.down && e->ui.menu < 0 && e->ui.active < 0 && (e->key_down >= 0 || e->ui.pressed) ? over : -1;
    if (want != e->key_down) {
        if (e->key_down >= 0) e->api.note(e->api.ctx, e->key_down, 0);
        if (want >= 0) e->api.note(e->api.ctx, want, 0.8f);
        e->key_down = want;
        e->ui.redraw = true;
    }
}

static void zone_panel(sm_ed *e) {
    pg_canvas *c = e->ui.c;
    prismo_sampler_zone z;
    bool have = e->zone >= 0 && e->api.zone(e->api.ctx, e->zone, &z);
    char title[96];
    if (have) snprintf(title, sizeof title, "ZONE %d   %s", e->zone + 1, e->api.sample_name(e->api.ctx, z.sample));
    else snprintf(title, sizeof title, "ZONE");
    pg_panel(&e->ui, 16, 314, 470, 316, title, PG_LILAC);
    if (!have) {
        pg_text(c, PG_FONT_UI, 12, 251, 470, "Pick a zone on the map, or add a sample.", PG_DIM, PG_CENTER);
        return;
    }
    /* the waveform, with the start, end and loop */
    float wx = 28, wy = 342, ww = 446, wh = 74;
    pg_round(c, wx, wy, ww, wh, 6, PG_BG);
    int frames = e->api.sample_frames(e->api.ctx, z.sample), cols = 223;
    float mins[223], maxs[223];
    e->api.sample_peaks(e->api.ctx, z.sample, 0, frames, mins, maxs, cols);
    uint32_t col = zone_colors[z.sample % 6];
    for (int k = 0; k < cols; k++) {
        float x = wx + 4 + (float)k * (ww - 8) / (float)cols, a = wy + wh / 2 - maxs[k] * (wh / 2 - 4), b = wy + wh / 2 - mins[k] * (wh / 2 - 4);
        pg_rect(c, x, a, 1.4f, fmaxf(b - a, 1), pg_alpha(col, 0.8f));
    }
    float fx = (ww - 8) / (float)(frames > 1 ? frames : 1);
    int end = z.end > 0 ? z.end : frames;
    pg_rect(c, wx + 4, wy, (float)z.start * fx, wh, pg_alpha(PG_BG, 0.7f));
    pg_rect(c, wx + 4 + (float)end * fx, wy, (float)(frames - end) * fx, wh, pg_alpha(PG_BG, 0.7f));
    if (z.loop_mode) {
        int le = z.loop_end > 0 ? z.loop_end : end;
        pg_rect(c, wx + 4 + (float)z.loop_start * fx, wy + 2, (float)(le - z.loop_start) * fx, 3, PG_AMBER);
        pg_rect(c, wx + 4 + (float)z.loop_start * fx, wy, 1, wh, PG_AMBER);
        pg_rect(c, wx + 4 + (float)le * fx, wy, 1, wh, PG_AMBER);
    }
    /* the settings */
    const pg_host *keep = e->ui.host;
    e->ui.host = &e->zone_host;
    for (int f = 0; f < F_COUNT; f++)
        pg_control(&e->ui, ZF + f, 24 + (float)(f % 7) * 65.6f, 424 + (float)(f / 7) * 62, 65.6f, PG_LILAC);
    e->ui.host = keep;
}

static int find(sm_ed *e, const char *id) {
    for (int i = 0; i < e->count; i++)
        if (e->info[i].id && !strcmp(e->info[i].id, id)) return i;
    return -1;
}

static void params(sm_ed *e) {
    static const char *const voice[] = {"volume", "pan", "tune", "fine", "glide", "polyphony", "quality", "round_robin",
                                        "vel_amp", "start", "vel_start", "amp_attack", "amp_hold", "amp_decay",
                                        "amp_sustain", "amp_release"};
    static const char *const filt[] = {"filter", "cutoff", "resonance", "key_track", "vel_cutoff", "fenv_amount",
                                       "fenv_attack", "fenv_decay", "fenv_sustain", "fenv_release"};
    pg_panel(&e->ui, 496, 314, 468, 192, "VOICE", PG_MINT);
    for (int k = 0; k < 16; k++) {
        int i = find(e, voice[k]);
        if (i >= 0) pg_control(&e->ui, i, 504 + (float)(k % 8) * 57, 340 + (float)(k / 8) * 80, 57, PG_MINT);
    }
    pg_panel(&e->ui, 496, 514, 468, 116, "FILTER", PG_AMBER);
    for (int k = 0; k < 10; k++) {
        int i = find(e, filt[k]);
        if (i >= 0) pg_control(&e->ui, i, 504 + (float)k * 45.6f, 544, 45.6f, PG_AMBER);
    }
}

static void frame(void *self, pg_canvas *c, const pg_input *in) {
    sm_ed *e = self;
    e->api.display(e->api.ctx, &e->disp);
    pg_ui_begin(&e->ui, c, in);
    e->ui.redraw = false;
    if (e->zone >= e->api.zones(e->api.ctx)) e->zone = -1;
    pg_clear(c, PG_BG);
    header(e);
    zone_map(e);
    zone_panel(e);
    params(e);
    pg_ui_end(&e->ui);
    e->last_version = e->disp.version;
    e->drawn = true;
}

static bool tick(void *self) {
    sm_ed *e = self;
    sm_display d;
    e->api.display(e->api.ctx, &d);
    return !e->drawn || e->ui.redraw || d.version != e->last_version;
}

static void destroy(void *self) {
    sm_ed *e = self;
    if (e->key_down >= 0) e->api.note(e->api.ctx, e->key_down, 0);
    free(e->info);
    free(e);
}

pg_editor *sm_editor_new(const sm_editor_api *api) {
    sm_ed *e = calloc(1, sizeof *e);
    if (!e) return NULL;
    e->api = *api;
    e->count = api->params.count(api->params.ctx);
    e->info = calloc((size_t)e->count + 1, sizeof *e->info);
    if (!e->info) {
        free(e);
        return NULL;
    }
    for (int i = 0; i < e->count; i++) api->params.info(api->params.ctx, i, &e->info[i]);
    e->zone_host = (pg_host){e, z_count, z_info, z_get, z_noop, z_set, z_noop, z_text, NULL};
    pg_ui_init(&e->ui, &e->api.params);
    e->zone = 0;
    e->key_down = -1;
    e->base.self = e;
    e->base.w = W, e->base.h = H;
    e->base.frame = frame;
    e->base.tick = tick;
    e->base.destroy = destroy;
    return &e->base;
}
