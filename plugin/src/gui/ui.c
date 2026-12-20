/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* ui.c -- the controls. A knob is dragged up and down (shift for fine), double-clicked back to
 * its default, and turned with the wheel; a choice opens a list; everything changes its
 * parameter through the host's begin / set / end, so the DAW records it as automation. */
#include "ui.h"

#include <math.h>
#include <stdio.h>
#include <string.h>

#define PI 3.14159265f
#define KNOB_SWEEP (0.75f * PI) /* each side of up */

void pg_ui_init(pg_ui *ui, const pg_host *host) {
    memset(ui, 0, sizeof *ui);
    ui->host = host;
    ui->active = ui->edited = ui->menu = -1;
    ui->last_press = -10;
    ui->redraw = true;
}

void pg_ui_begin(pg_ui *ui, pg_canvas *c, const pg_input *in) {
    ui->c = c;
    ui->in = *in;
    ui->pressed = in->down && !ui->was_down;
    ui->released = !in->down && ui->was_down;
    ui->dbl = false;
    if (ui->pressed) {
        ui->dbl = in->time - ui->last_press < 0.35 && fabsf(in->x - ui->press_x) < 4 && fabsf(in->y - ui->press_y) < 4;
        ui->last_press = ui->dbl ? -10 : in->time;
        ui->press_x = in->x, ui->press_y = in->y;
    }
    ui->was_down = in->down;
    ui->menu_eaten = false;
    ui->menu_new = false;
    ui->tip[0] = 0;
    /* a press anywhere while the menu is open belongs to the menu */
    if (ui->menu >= 0 && ui->pressed) ui->menu_eaten = true;
}

bool pg_hit(const pg_ui *ui, float x, float y, float w, float h) {
    return ui->in.inside && ui->in.x >= x && ui->in.x < x + w && ui->in.y >= y && ui->in.y < y + h;
}

bool pg_clicked(pg_ui *ui, float x, float y, float w, float h) {
    return ui->pressed && !ui->menu_eaten && ui->menu < 0 && pg_hit(ui, x, y, w, h);
}

float pg_norm(const pg_param *p, float v) {
    if (p->max <= p->min) return 0;
    if (p->log && p->min > 0) return logf(v / p->min) / logf(p->max / p->min);
    return (v - p->min) / (p->max - p->min);
}

float pg_denorm(const pg_param *p, float t) {
    t = t < 0 ? 0 : t > 1 ? 1 : t;
    float v = p->log && p->min > 0 ? p->min * powf(p->max / p->min, t) : p->min + t * (p->max - p->min);
    if (p->stepped) v = roundf(v);
    return v;
}

static void change(pg_ui *ui, int i, float v, bool one_shot) {
    const pg_host *h = ui->host;
    if (one_shot || ui->edited != i || ui->edited_host != h) {
        if (ui->edited >= 0 && (ui->edited != i || ui->edited_host != h)) ui->edited_host->end(ui->edited_host->ctx, ui->edited);
        h->begin(h->ctx, i);
    }
    h->set(h->ctx, i, v);
    if (one_shot) h->end(h->ctx, i), ui->edited = -1;
    else ui->edited = i, ui->edited_host = h;
    ui->redraw = true;
}

static void finish(pg_ui *ui) {
    if (ui->edited >= 0) ui->edited_host->end(ui->edited_host->ctx, ui->edited);
    ui->edited = -1;
}

static void tip(pg_ui *ui, int i, float v, float x, float y) {
    char t[64];
    ui->host->text(ui->host->ctx, i, v, t, sizeof t);
    snprintf(ui->tip, sizeof ui->tip, "%s", t);
    ui->tip_x = x, ui->tip_y = y;
}

/* ---- knobs ---------------------------------------------------------------------------------- */

void pg_knob(pg_ui *ui, int i, float x, float y, float w, uint32_t accent) {
    pg_param p;
    if (!ui->host->info(ui->host->ctx, i, &p)) return;
    float v = ui->host->get(ui->host->ctx, i);
    float r = 13, cx = x + w / 2, cy = y + 17;
    bool hot = ui->menu < 0 && pg_hit(ui, cx - r - 4, cy - r - 4, 2 * r + 8, 2 * r + 20);
    /* interaction */
    if (hot && ui->pressed && !ui->menu_eaten && !ui->in.right) {
        if (ui->dbl) {
            change(ui, i, p.def, true);
            ui->active = -1;
        } else {
            ui->active = i;
            ui->drag_y = ui->in.y;
            ui->drag_v = pg_norm(&p, v);
        }
    }
    if (ui->active == i) {
        if (ui->in.down) {
            float dy = ui->drag_y - ui->in.y, t = ui->drag_v + dy / (ui->in.shift ? 1200.f : 220.f);
            if (ui->in.shift) ui->drag_y = ui->in.y, ui->drag_v = t < 0 ? 0 : t > 1 ? 1 : t;
            float nv = pg_denorm(&p, t);
            if (nv != v) change(ui, i, nv, false), v = nv;
            tip(ui, i, v, cx, y - 4);
        } else {
            ui->active = -1;
            finish(ui);
        }
    } else if (hot && ui->in.wheel != 0 && ui->menu < 0) {
        float step = p.stepped ? (float)(ui->in.wheel > 0 ? 1 : -1) : ui->in.wheel * (ui->in.shift ? 0.002f : 0.02f);
        float nv = p.stepped ? fminf(p.max, fmaxf(p.min, v + step)) : pg_denorm(&p, pg_norm(&p, v) + step);
        if (nv != v) change(ui, i, nv, true), v = nv;
    }
    /* drawing: a dark well, the track, the value arc from the default (or the bottom) */
    float t = pg_norm(&p, v), a = -KNOB_SWEEP + t * 2 * KNOB_SWEEP;
    bool bipolar = p.min < 0 && p.max > 0;
    float a0 = bipolar ? -KNOB_SWEEP + pg_norm(&p, 0) * 2 * KNOB_SWEEP : -KNOB_SWEEP;
    pg_circle(ui->c, cx, cy, r + 3, hot || ui->active == i ? PG_PANEL2 : PG_PANEL);
    pg_arc(ui->c, cx, cy, r, 3, -KNOB_SWEEP, KNOB_SWEEP, PG_LINE);
    pg_arc(ui->c, cx, cy, r, 3, fminf(a0, a), fmaxf(a0, a), accent);
    pg_line(ui->c, cx + sinf(a) * (r - 9), cy - cosf(a) * (r - 9), cx + sinf(a) * (r - 2), cy - cosf(a) * (r - 2), 2,
            PG_BRIGHT);
    /* the label, or the value while it's being touched */
    char text[64];
    if (ui->active == i || hot) ui->host->text(ui->host->ctx, i, v, text, sizeof text);
    else snprintf(text, sizeof text, "%s", p.label);
    pg_clip(ui->c, x + 2, y, w - 4, 60);
    pg_text(ui->c, PG_FONT_MONO, 9, cx, y + 46, text, ui->active == i || hot ? PG_BRIGHT : PG_DIM, PG_CENTER);
    pg_unclip(ui->c);
}

/* ---- choices and the pop-up list -------------------------------------------------------------- */

static const char *choice_name(pg_ui *ui, int i, int c, char *buf, int size) {
    const char *n = ui->host->choice ? ui->host->choice(ui->host->ctx, i, c) : NULL;
    if (n) return n;
    ui->host->text(ui->host->ctx, i, (float)c, buf, size);
    return buf;
}

void pg_choice(pg_ui *ui, int i, float x, float y, float w, float h, uint32_t accent) {
    pg_param p;
    if (!ui->host->info(ui->host->ctx, i, &p)) return;
    float v = ui->host->get(ui->host->ctx, i);
    bool hot = ui->menu < 0 && pg_hit(ui, x, y, w, h);
    if (pg_clicked(ui, x, y, w, h)) {
        ui->menu = i;
        ui->menu_host = ui->host;
        ui->menu_x = x, ui->menu_y = y + h + 2;
        ui->menu_hover = -1;
        ui->menu_eaten = true;
        ui->menu_new = true;
        ui->redraw = true;
    } else if (hot && ui->in.wheel != 0) {
        float nv = fminf(p.max, fmaxf(p.min, roundf(v) + (ui->in.wheel > 0 ? -1.f : 1.f)));
        if (nv != v) change(ui, i, nv, true), v = nv;
    }
    bool open = ui->menu == i && ui->menu_host == ui->host;
    pg_round(ui->c, x, y, w, h, 5, hot || open ? PG_PANEL2 : PG_PANEL);
    pg_round_line(ui->c, x, y, w, h, 5, 1, open ? accent : PG_LINE);
    char buf[64];
    const char *n = choice_name(ui, i, (int)lroundf(v), buf, sizeof buf);
    pg_clip(ui->c, x + 6, y, w - 21, h);
    pg_text(ui->c, PG_FONT_MONO, 9.5f, x + 7, y + h / 2 + 3.5f, n, PG_TEXT, PG_LEFT);
    pg_unclip(ui->c);
    float ax = x + w - 9, ay = y + h / 2;
    pg_line(ui->c, ax - 3, ay - 1.5f, ax, ay + 1.5f, 1.2f, PG_DIM);
    pg_line(ui->c, ax, ay + 1.5f, ax + 3, ay - 1.5f, 1.2f, PG_DIM);
}

void pg_toggle(pg_ui *ui, int i, float x, float y, float w, uint32_t accent) {
    float v = ui->host->get(ui->host->ctx, i);
    bool on = v >= 0.5f;
    if (pg_clicked(ui, x, y, w, 20)) change(ui, i, on ? 0.f : 1.f, true), on = !on;
    pg_round(ui->c, x + w / 2 - 15, y + 2, 30, 16, 8, on ? pg_alpha(accent, 0.35f) : PG_PANEL);
    pg_round_line(ui->c, x + w / 2 - 15, y + 2, 30, 16, 8, 1, on ? accent : PG_LINE);
    pg_circle(ui->c, on ? x + w / 2 + 7 : x + w / 2 - 7, y + 10, 5, on ? accent : PG_DIM);
}

void pg_control(pg_ui *ui, int i, float x, float y, float w, uint32_t accent) {
    pg_param p;
    if (!ui->host->info(ui->host->ctx, i, &p)) return;
    if (!p.stepped) {
        pg_knob(ui, i, x, y, w, accent);
        return;
    }
    pg_clip(ui->c, x + 2, y, w - 4, 58);
    pg_text(ui->c, PG_FONT_MONO, 9, x + w / 2, y + 12, p.label, PG_DIM, PG_CENTER);
    pg_unclip(ui->c);
    if (p.choices == 0 && p.min == 0 && p.max == 1) pg_toggle(ui, i, x, y + 20, w, accent);
    else pg_choice(ui, i, x + 3, y + 20, w - 6, 22, accent);
}

void pg_slider(pg_ui *ui, int i, float x, float y, float w, float h, uint32_t accent) {
    pg_param p;
    if (!ui->host->info(ui->host->ctx, i, &p)) return;
    float v = ui->host->get(ui->host->ctx, i);
    bool hot = ui->menu < 0 && pg_hit(ui, x, y, w, h);
    if (hot && ui->pressed && !ui->menu_eaten) {
        if (ui->dbl) change(ui, i, p.def, true);
        else ui->active = 100000 + i, ui->drag_y = ui->in.x, ui->drag_v = pg_norm(&p, v);
    }
    if (ui->active == 100000 + i) {
        if (ui->in.down) {
            float t = ui->drag_v + (ui->in.x - ui->drag_y) / (ui->in.shift ? 4 * w : w);
            float nv = pg_denorm(&p, t);
            if (nv != v) change(ui, i, nv, false), v = nv;
            tip(ui, i, v, x + w / 2, y - 3);
        } else {
            ui->active = -1;
            finish(ui);
        }
    }
    pg_round(ui->c, x, y, w, h, h / 2, hot ? PG_PANEL2 : PG_PANEL);
    float z = p.min < 0 && p.max > 0 ? pg_norm(&p, 0) : 0, t = pg_norm(&p, v);
    float a = fminf(z, t), b = fmaxf(z, t);
    if (b - a > 0.001f) pg_round(ui->c, x + a * w, y + 1, (b - a) * w, h - 2, (h - 2) / 2, pg_alpha(accent, 0.8f));
    pg_rect(ui->c, x + z * w - 0.5f, y, 1, h, PG_DIM);
}

/* ---- buttons, tabs, panels ------------------------------------------------------------------- */

bool pg_button(pg_ui *ui, const char *label, float x, float y, float w, float h, bool on, uint32_t accent) {
    bool hot = ui->menu < 0 && pg_hit(ui, x, y, w, h), hit = pg_clicked(ui, x, y, w, h);
    pg_round(ui->c, x, y, w, h, 6, on ? pg_alpha(accent, 0.22f) : hot ? PG_PANEL2 : PG_PANEL);
    pg_round_line(ui->c, x, y, w, h, 6, 1, on ? accent : PG_LINE);
    pg_text(ui->c, PG_FONT_UI, 11, x + w / 2, y + h / 2 + 4, label, on ? PG_BRIGHT : hot ? PG_TEXT : PG_DIM, PG_CENTER);
    if (hit) ui->redraw = true;
    return hit;
}

int pg_tabs(pg_ui *ui, const char *const *names, int n, int cur, float x, float y, float h, uint32_t accent) {
    for (int k = 0; k < n; k++) {
        float w = pg_text_width(PG_FONT_UI, 12, ui->c->scale, names[k]) + 26;
        bool hot = ui->menu < 0 && pg_hit(ui, x, y, w, h);
        if (pg_clicked(ui, x, y, w, h)) cur = k, ui->redraw = true;
        pg_text(ui->c, PG_FONT_UI, 12, x + w / 2, y + h / 2 + 4, names[k], k == cur ? PG_BRIGHT : hot ? PG_TEXT : PG_DIM,
                PG_CENTER);
        if (k == cur) pg_round(ui->c, x + 10, y + h - 3, w - 20, 2, 1, accent);
        x += w;
    }
    return cur;
}

void pg_panel(pg_ui *ui, float x, float y, float w, float h, const char *title, uint32_t accent) {
    pg_round(ui->c, x, y, w, h, 10, PG_PANEL);
    pg_round_line(ui->c, x, y, w, h, 10, 1, PG_LINE);
    if (title && *title) {
        pg_circle(ui->c, x + 14, y + 15, 3, accent);
        pg_text(ui->c, PG_FONT_UI, 11.5f, x + 23, y + 19, title, PG_TEXT, PG_LEFT);
    }
}

/* ---- the end of a frame: the menu and the tip, over everything ------------------------------- */

void pg_ui_end(pg_ui *ui) {
    if (ui->menu >= 0) {
        int i = ui->menu;
        const pg_host *keep = ui->host;
        ui->host = ui->menu_host ? ui->menu_host : keep;
        pg_param p;
        ui->host->info(ui->host->ctx, i, &p);
        int n = (int)(p.max - p.min) + 1, first = (int)p.min;
        float row = 20, cw = 0;
        char buf[64];
        for (int k = 0; k < n; k++)
            cw = fmaxf(cw, pg_text_width(PG_FONT_MONO, 9.5f, ui->c->scale, choice_name(ui, i, first + k, buf, sizeof buf)));
        cw += 22;
        float W = (float)ui->c->w / ui->c->scale, H = (float)ui->c->h / ui->c->scale;
        int per = (int)((H - 24) / row);
        if (per < 1) per = 1;
        int cols = (n + per - 1) / per, rows = n < per ? n : per;
        float mw = cols * cw + 8, mh = rows * row + 8;
        float mx = ui->menu_x, my = ui->menu_y;
        if (mx + mw > W - 6) mx = W - 6 - mw;
        if (mx < 6) mx = 6;
        if (my + mh > H - 6) my = H - 6 - mh;
        if (my < 6) my = 6;
        pg_round(ui->c, mx + 2, my + 4, mw, mh, 8, 0x80000000u);
        pg_round(ui->c, mx, my, mw, mh, 8, PG_PANEL2);
        pg_round_line(ui->c, mx, my, mw, mh, 8, 1, PG_LINE);
        float v = ui->host->get(ui->host->ctx, i);
        int hover = -1;
        for (int k = 0; k < n; k++) {
            float ix = mx + 4 + (float)(k / per) * cw, iy = my + 4 + (float)(k % per) * row;
            bool h = pg_hit(ui, ix, iy, cw, row);
            if (h) hover = k;
            bool sel = first + k == (int)lroundf(v);
            if (h || sel) pg_round(ui->c, ix, iy, cw - 2, row - 1, 4, sel ? pg_alpha(PG_LILAC, 0.25f) : PG_LINE);
            pg_text(ui->c, PG_FONT_MONO, 9.5f, ix + 8, iy + 13.5f, choice_name(ui, i, first + k, buf, sizeof buf),
                    sel ? PG_BRIGHT : PG_TEXT, PG_LEFT);
        }
        if (hover != ui->menu_hover) ui->menu_hover = hover, ui->redraw = true;
        if (ui->pressed && !ui->menu_new) { /* a press: pick, or close by pressing elsewhere */
            bool inside = pg_hit(ui, mx, my, mw, mh);
            if (inside && hover >= 0) {
                change(ui, i, (float)(first + hover), true);
                ui->menu = -1;
            } else if (!inside) {
                ui->menu = -1;
            }
            ui->redraw = true;
        }
        ui->host = keep;
    }
    if (ui->tip[0]) {
        float w = pg_text_width(PG_FONT_MONO, 10, ui->c->scale, ui->tip) + 14;
        float x = ui->tip_x - w / 2, y = ui->tip_y - 22;
        if (x < 4) x = 4;
        if (y < 4) y = 4;
        pg_round(ui->c, x, y, w, 19, 6, PG_BRIGHT);
        pg_text(ui->c, PG_FONT_MONO, 10, x + w / 2, y + 13.5f, ui->tip, PG_BG, PG_CENTER);
    }
}
