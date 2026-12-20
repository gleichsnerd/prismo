/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* gui.h -- an editor in a host's window: the CLAP gui extension (shared by the plugins) over a
 * small platform layer (window_x11.c, window_cocoa.m, window_win32.c) that only opens a child
 * window, puts the editor's pixels in it, and passes on the mouse and a timer. */
#ifndef PG_GUI_H
#define PG_GUI_H

#include <clap/clap.h>

#include "editor.h"

typedef struct pg_window pg_window;

typedef struct pg_gui {
    const clap_host_t *host;
    void *plugin;                          /* the plugin's instance */
    pg_editor *(*make)(void *plugin);      /* its editor */
    pg_editor *ed;
    pg_window *win;
    double scale;                          /* the host's, on Windows and Linux */
    bool visible;
    /* Linux: the host's timer and file-descriptor support, which run the editor */
    const clap_host_timer_support_t *timers;
    const clap_host_posix_fd_support_t *fds;
    clap_id timer;
} pg_gui;

/* Each plugin's instance starts with these two, so the shared extension finds its gui. */
typedef struct pg_plugin_head {
    clap_plugin_t plugin;
    pg_gui *gui;
} pg_plugin_head;

extern const clap_plugin_gui_t pg_gui_ext;
extern const clap_plugin_timer_support_t pg_timer_ext;
extern const clap_plugin_posix_fd_support_t pg_fd_ext;

void pg_gui_init(pg_gui *g, const clap_host_t *host, void *plugin, pg_editor *(*make)(void *plugin));
void pg_gui_free(pg_gui *g); /* closes the editor if it's open */

/* ---- the platform layer -------------------------------------------------------------------- */

/* the API this build's windows speak: CLAP_WINDOW_API_X11, _COCOA or _WIN32 */
const char *pg_window_api(void);
/* a child window in `parent` showing g->ed; NULL on failure */
pg_window *pg_window_open(pg_gui *g, const clap_window_t *parent);
void pg_window_close(pg_window *w);
void pg_window_show(pg_window *w, bool show);
/* the editor's size in the units the host speaks (pixels, or points on a Mac) */
void pg_window_size(pg_gui *g, uint32_t *w, uint32_t *h);
/* draw a frame if the editor wants one (the timer) */
void pg_window_tick(pg_window *w);
/* Linux: the X connection's events */
void pg_window_events(pg_window *w);
int pg_window_fd(pg_window *w);

/* ask for a WAV file to open (a dialog the platform gives); a malloc'd path, or NULL */
char *pg_open_file(pg_gui *g, const char *title);

/* seconds since some moment: for double clicks */
double pg_now(void);

#endif
