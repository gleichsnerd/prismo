/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* gui.c -- the CLAP gui extension, shared by Prismo and Prismo Kit. The editor is embedded in
 * the window the host gives it, at a fixed size; on Linux it runs on the host's timer and the X
 * connection's file descriptor, elsewhere on the platform's own timer. */
#include "gui.h"

#include <string.h>

static pg_gui *gui_of(const clap_plugin_t *plugin) { return ((const pg_plugin_head *)plugin->plugin_data)->gui; }

void pg_gui_init(pg_gui *g, const clap_host_t *host, void *plugin, pg_editor *(*make)(void *plugin)) {
    memset(g, 0, sizeof *g);
    g->host = host;
    g->plugin = plugin;
    g->make = make;
    g->scale = 1;
    g->timer = CLAP_INVALID_ID;
}

static void close_window(pg_gui *g) {
    if (g->timer != CLAP_INVALID_ID && g->timers) g->timers->unregister_timer(g->host, g->timer);
    g->timer = CLAP_INVALID_ID;
    if (g->win && g->fds && pg_window_fd(g->win) >= 0) g->fds->unregister_fd(g->host, pg_window_fd(g->win));
    if (g->win) pg_window_close(g->win);
    g->win = NULL;
}

void pg_gui_free(pg_gui *g) {
    close_window(g);
    if (g->ed) g->ed->destroy(g->ed->self);
    g->ed = NULL;
}

static bool is_api_supported(const clap_plugin_t *plugin, const char *api, bool floating) {
    return !floating && api && !strcmp(api, pg_window_api());
}

static bool preferred_api(const clap_plugin_t *plugin, const char **api, bool *floating) {
    *api = pg_window_api();
    *floating = false;
    return true;
}

static bool create(const clap_plugin_t *plugin, const char *api, bool floating) {
    pg_gui *g = gui_of(plugin);
    if (!is_api_supported(plugin, api, floating) || g->ed) return false;
    if (!pg_fonts_init()) return false;
    g->ed = g->make(g->plugin);
    if (!g->ed) return false;
    g->timers = (const clap_host_timer_support_t *)g->host->get_extension(g->host, CLAP_EXT_TIMER_SUPPORT);
    g->fds = (const clap_host_posix_fd_support_t *)g->host->get_extension(g->host, CLAP_EXT_POSIX_FD_SUPPORT);
    return true;
}

static void destroy(const clap_plugin_t *plugin) { pg_gui_free(gui_of(plugin)); }

static bool set_scale(const clap_plugin_t *plugin, double scale) {
    if (!strcmp(pg_window_api(), CLAP_WINDOW_API_COCOA)) return false; /* a Mac speaks in points */
    pg_gui *g = gui_of(plugin);
    if (scale < 0.5 || scale > 8) return false;
    g->scale = scale;
    return true;
}

static bool get_size(const clap_plugin_t *plugin, uint32_t *w, uint32_t *h) {
    pg_gui *g = gui_of(plugin);
    if (!g->ed) return false;
    pg_window_size(g, w, h);
    return true;
}

static bool can_resize(const clap_plugin_t *plugin) { return false; }
static bool resize_hints(const clap_plugin_t *plugin, clap_gui_resize_hints_t *hints) { return false; }

static bool adjust_size(const clap_plugin_t *plugin, uint32_t *w, uint32_t *h) {
    return get_size(plugin, w, h);
}

static bool set_size(const clap_plugin_t *plugin, uint32_t w, uint32_t h) {
    uint32_t mw, mh;
    return get_size(plugin, &mw, &mh) && mw == w && mh == h;
}

static bool set_parent(const clap_plugin_t *plugin, const clap_window_t *window) {
    pg_gui *g = gui_of(plugin);
    if (!g->ed || !window || strcmp(window->api, pg_window_api())) return false;
    close_window(g);
    g->win = pg_window_open(g, window);
    if (!g->win) return false;
    if (!strcmp(pg_window_api(), CLAP_WINDOW_API_X11)) {
        /* Linux: the host runs us */
        if (!g->timers || !g->timers->register_timer(g->host, 33, &g->timer)) g->timer = CLAP_INVALID_ID;
        if (g->fds && pg_window_fd(g->win) >= 0)
            g->fds->register_fd(g->host, pg_window_fd(g->win), CLAP_POSIX_FD_READ | CLAP_POSIX_FD_ERROR);
    }
    return true;
}

static bool set_transient(const clap_plugin_t *plugin, const clap_window_t *window) { return false; }
static void suggest_title(const clap_plugin_t *plugin, const char *title) {}

static bool show(const clap_plugin_t *plugin) {
    pg_gui *g = gui_of(plugin);
    if (!g->win) return false;
    pg_window_show(g->win, true);
    g->visible = true;
    return true;
}

static bool hide(const clap_plugin_t *plugin) {
    pg_gui *g = gui_of(plugin);
    if (!g->win) return false;
    pg_window_show(g->win, false);
    g->visible = false;
    return true;
}

const clap_plugin_gui_t pg_gui_ext = {
    is_api_supported, preferred_api, create, destroy, set_scale, get_size, can_resize, resize_hints,
    adjust_size, set_size, set_parent, set_transient, suggest_title, show, hide,
};

static void on_timer(const clap_plugin_t *plugin, clap_id id) {
    pg_gui *g = gui_of(plugin);
    if (g->win && id == g->timer) pg_window_tick(g->win);
}

const clap_plugin_timer_support_t pg_timer_ext = {on_timer};

static void on_fd(const clap_plugin_t *plugin, int fd, clap_posix_fd_flags_t flags) {
    pg_gui *g = gui_of(plugin);
    if (g->win && fd == pg_window_fd(g->win)) pg_window_events(g->win);
}

const clap_plugin_posix_fd_support_t pg_fd_ext = {on_fd};
