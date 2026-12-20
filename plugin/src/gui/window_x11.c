/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* window_x11.c -- the editor on Linux: a child X window holding an image of the editor's pixels.
 * Its own X connection, whose file descriptor and a timer the host watches for us. */
#define _POSIX_C_SOURCE 200809L
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "gui.h"

struct pg_window {
    pg_gui *g;
    Display *d;
    Window w;
    GC gc;
    XImage *img;
    pg_canvas c;
    pg_input in;
    int pw, ph;
};

const char *pg_window_api(void) { return CLAP_WINDOW_API_X11; }

double pg_now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + (double)t.tv_nsec * 1e-9;
}

void pg_window_size(pg_gui *g, uint32_t *w, uint32_t *h) {
    *w = (uint32_t)ceil(g->ed->w * g->scale);
    *h = (uint32_t)ceil(g->ed->h * g->scale);
}

static void blit(pg_window *w) {
    XPutImage(w->d, w->w, w->gc, w->img, 0, 0, 0, 0, (unsigned)w->pw, (unsigned)w->ph);
    XFlush(w->d);
}

static void draw(pg_window *w) {
    pg_editor *ed = w->g->ed;
    w->in.time = pg_now();
    ed->frame(ed->self, &w->c, &w->in);
    w->in.wheel = 0;
    /* a press shows its own frame; one more makes the controls see the button held */
    blit(w);
}

pg_window *pg_window_open(pg_gui *g, const clap_window_t *parent) {
    pg_window *w = calloc(1, sizeof *w);
    if (!w) return NULL;
    w->g = g;
    w->d = XOpenDisplay(NULL);
    if (!w->d) goto fail;
    int screen = DefaultScreen(w->d);
    Visual *vis = DefaultVisual(w->d, screen);
    int depth = DefaultDepth(w->d, screen);
    if (depth < 24 || vis->red_mask != 0xff0000 || vis->blue_mask != 0xff) goto fail; /* 32-bit pixels only */
    if (!pg_canvas_init(&w->c, g->ed->w, g->ed->h, (float)g->scale)) goto fail;
    w->pw = w->c.w, w->ph = w->c.h;
    w->w = XCreateSimpleWindow(w->d, (Window)parent->x11, 0, 0, (unsigned)w->pw, (unsigned)w->ph, 0, 0, 0x06070a);
    XSelectInput(w->d, w->w,
                 ExposureMask | ButtonPressMask | ButtonReleaseMask | PointerMotionMask | EnterWindowMask | LeaveWindowMask);
    w->gc = XCreateGC(w->d, w->w, 0, NULL);
    w->img = XCreateImage(w->d, vis, (unsigned)depth, ZPixmap, 0, (char *)w->c.px, (unsigned)w->pw, (unsigned)w->ph, 32, 0);
    if (!w->img) goto fail;
    w->in.x = w->in.y = -100;
    draw(w);
    return w;
fail:
    pg_window_close(w);
    return NULL;
}

void pg_window_close(pg_window *w) {
    if (!w) return;
    if (w->img) {
        w->img->data = NULL; /* the canvas's */
        XDestroyImage(w->img);
    }
    if (w->d) {
        if (w->gc) XFreeGC(w->d, w->gc);
        if (w->w) XDestroyWindow(w->d, w->w);
        XCloseDisplay(w->d);
    }
    pg_canvas_free(&w->c);
    free(w);
}

void pg_window_show(pg_window *w, bool show) {
    if (show) XMapRaised(w->d, w->w);
    else XUnmapWindow(w->d, w->w);
    XFlush(w->d);
}

int pg_window_fd(pg_window *w) { return w && w->d ? ConnectionNumber(w->d) : -1; }

void pg_window_events(pg_window *w) {
    bool moved = false;
    while (XPending(w->d)) {
        XEvent ev;
        XNextEvent(w->d, &ev);
        float s = (float)w->g->scale;
        switch (ev.type) {
        case Expose:
            if (ev.xexpose.count == 0) blit(w);
            break;
        case ButtonPress:
            w->in.x = (float)ev.xbutton.x / s, w->in.y = (float)ev.xbutton.y / s, w->in.inside = true;
            w->in.shift = (ev.xbutton.state & ShiftMask) != 0;
            if (ev.xbutton.button == Button4 || ev.xbutton.button == Button5) {
                w->in.wheel += ev.xbutton.button == Button4 ? 1.f : -1.f;
            } else if (ev.xbutton.button == Button1 || ev.xbutton.button == Button3) {
                w->in.right = ev.xbutton.button == Button3 || (ev.xbutton.state & ControlMask);
                w->in.down = true;
            }
            draw(w);
            break;
        case ButtonRelease:
            if (ev.xbutton.button == Button1 || ev.xbutton.button == Button3) {
                w->in.down = false;
                draw(w);
            }
            break;
        case MotionNotify:
            w->in.x = (float)ev.xmotion.x / s, w->in.y = (float)ev.xmotion.y / s, w->in.inside = true;
            w->in.shift = (ev.xmotion.state & ShiftMask) != 0;
            moved = true;
            break;
        case EnterNotify:
            w->in.inside = true;
            break;
        case LeaveNotify:
            if (!w->in.down) w->in.inside = false, moved = true;
            break;
        default:
            break;
        }
    }
    if (moved) draw(w); /* one frame for a burst of motion */
}

char *pg_open_file(pg_gui *g, const char *title) {
    /* the desktop's own dialog: zenity (GNOME and most others), else kdialog */
    static const char *const cmds[] = {
        "zenity --file-selection --title='%s' --file-filter='WAV files | *.wav *.WAV' 2>/dev/null",
        "kdialog --title '%s' --getopenfilename . '*.wav *.WAV' 2>/dev/null",
    };
    for (int k = 0; k < 2; k++) {
        char cmd[512];
        snprintf(cmd, sizeof cmd, cmds[k], title);
        FILE *p = popen(cmd, "r");
        if (!p) continue;
        char path[4096] = {0};
        bool got = fgets(path, sizeof path, p) != NULL;
        int status = pclose(p);
        if (!got || status != 0) continue;
        path[strcspn(path, "\r\n")] = 0;
        if (!path[0]) continue;
        char *out = malloc(strlen(path) + 1);
        if (out) strcpy(out, path);
        return out;
    }
    return NULL;
}

void pg_window_tick(pg_window *w) {
    pg_window_events(w); /* in case the host doesn't watch the descriptor */
    pg_editor *ed = w->g->ed;
    if (ed->tick(ed->self)) draw(w);
}
