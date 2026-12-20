/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* ui.h -- the editors' controls, immediate mode: each frame the editor draws its controls and
 * they answer the mouse as they're drawn. Knobs, choices (with a pop-up list), toggles, buttons
 * and tabs, in the DAW's look (docs: the design canvas). */
#ifndef PG_UI_H
#define PG_UI_H

#include <stdbool.h>
#include <stdint.h>

#include "canvas.h"

/* the DAW's palette */
#define PG_BG 0xff06070au
#define PG_PANEL 0xff0d0f14u
#define PG_PANEL2 0xff13161du
#define PG_LINE 0xff1f232cu
#define PG_DIM 0xff5b6170u
#define PG_TEXT 0xffc9cdd8u
#define PG_BRIGHT 0xffeef0f6u
#define PG_LILAC 0xffb69cffu
#define PG_BLUE 0xff7aa2ffu
#define PG_AMBER 0xffffc06bu
#define PG_ROSE 0xffff7a8au
#define PG_MINT 0xff6fe0b8u

/* what an editor knows of its plugin's parameters */
typedef struct pg_param {
    const char *id;
    char label[48];
    float min, max, def;
    bool stepped, log;
    int choices; /* named choices (0: none) */
} pg_param;

typedef struct pg_host {
    void *ctx;
    int (*count)(void *ctx);
    bool (*info)(void *ctx, int i, pg_param *out);
    float (*get)(void *ctx, int i);
    /* a change from the editor: begin, any number of sets, end (the host records it) */
    void (*begin)(void *ctx, int i);
    void (*set)(void *ctx, int i, float v);
    void (*end)(void *ctx, int i);
    void (*text)(void *ctx, int i, float v, char *buf, int size);
    const char *(*choice)(void *ctx, int i, int c);
} pg_host;

/* one mouse event (or none, for a frame drawn on a timer) */
typedef struct pg_input {
    float x, y;        /* logical */
    bool down;         /* the left button is down */
    bool right;        /* this press was the right button (or a control-click) */
    bool shift;        /* fine adjustment */
    float wheel;       /* steps, + up */
    double time;       /* seconds, any origin: for double clicks */
    bool inside;       /* the pointer is over the editor */
} pg_input;

typedef struct pg_ui {
    pg_canvas *c;
    const pg_host *host;
    pg_input in;
    bool was_down, pressed, released, dbl;
    double last_press;
    float press_x, press_y;
    int active;          /* the control being dragged (-1: none) */
    float drag_y, drag_v;
    int edited;          /* the parameter mid-gesture (-1: none) */
    /* the pop-up list of a choice */
    int menu;            /* its parameter (-1: closed) */
    const pg_host *menu_host;
    const pg_host *edited_host;
    float menu_x, menu_y;
    int menu_hover;
    bool menu_eaten;     /* this frame's press went to the menu */
    bool menu_new;       /* it opened this frame */
    bool redraw;         /* something changed: draw again */
    char tip[96];        /* a value to show by the pointer while dragging */
    float tip_x, tip_y;
} pg_ui;

void pg_ui_init(pg_ui *ui, const pg_host *host);
/* start a frame with the latest input (pressed/released/dbl worked out from the last one) */
void pg_ui_begin(pg_ui *ui, pg_canvas *c, const pg_input *in);
/* draw the overlays (the open menu, the drag tip) */
void pg_ui_end(pg_ui *ui);

bool pg_hit(const pg_ui *ui, float x, float y, float w, float h);
/* a press inside, not taken by the menu */
bool pg_clicked(pg_ui *ui, float x, float y, float w, float h);

/* parameter `i`: a knob in a cell w wide (knob, label under it), a choice, a toggle; each picks
 * by the parameter's kind if `pg_control` is used */
void pg_knob(pg_ui *ui, int i, float x, float y, float w, uint32_t accent);
void pg_choice(pg_ui *ui, int i, float x, float y, float w, float h, uint32_t accent);
void pg_toggle(pg_ui *ui, int i, float x, float y, float w, uint32_t accent);
/* a labelled control in a cell (w x 58): knob, or a choice / toggle with its label above */
void pg_control(pg_ui *ui, int i, float x, float y, float w, uint32_t accent);
/* a horizontal bar for a bipolar or plain value (a mod matrix amount) */
void pg_slider(pg_ui *ui, int i, float x, float y, float w, float h, uint32_t accent);

bool pg_button(pg_ui *ui, const char *label, float x, float y, float w, float h, bool on, uint32_t accent);
/* a row of tabs; returns the one picked (or `cur`) */
int pg_tabs(pg_ui *ui, const char *const *names, int n, int cur, float x, float y, float h, uint32_t accent);
/* a titled panel */
void pg_panel(pg_ui *ui, float x, float y, float w, float h, const char *title, uint32_t accent);

/* a parameter's value as 0..1 along its control, and back */
float pg_norm(const pg_param *p, float v);
float pg_denorm(const pg_param *p, float t);

#endif
