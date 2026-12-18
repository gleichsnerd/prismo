/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* workers.c -- worker threads that render voices beside the audio thread */
#include "internal.h"

/* Take voices of round `gen` while there are any; each into buf (cleared first if it held an older round). */
static int take_voices(prism *m, unsigned gen, float *buf, float *sbuf, unsigned *buf_gen, float *loud) {
    int took = 0;
    for (;;) {
        unsigned t = atomic_load_explicit(&m->ticket, memory_order_acquire);
        /* the ticket holds the round, how many voices it has and the next to take: a worker late
         * from an earlier round sees its own round's count, never the next round's */
        if ((t >> 16) != (gen & 0xffffu) || (t & 0xffu) >= ((t >> 8) & 0xffu)) return took;
        if (!atomic_compare_exchange_weak_explicit(&m->ticket, &t, t + 1u, memory_order_acq_rel, memory_order_relaxed))
            continue;
        if (*buf_gen != gen) {
            memset(buf, 0, sizeof(float) * 2 * (size_t)m->job_frames);
            if (m->src_sends) memset(sbuf, 0, sizeof(float) * 4 * CHUNK);
            *buf_gen = gen;
        }
        pe_voice_render(m, m->job_list[t & 0xffu], buf, sbuf, m->job_frames, m->job_routes, m->job_nr, m->job_free, loud);
        atomic_fetch_add_explicit(&m->finished, 1u, memory_order_acq_rel);
        took++;
    }
}
static void *worker_main(void *arg) {
    pworker *w = (pworker *)arg;
    prism *m = w->m;
    pk_thread_rt();
    unsigned seen = 0;
    for (;;) {
        pk_lock(&m->mu);
        while (!m->quit && m->gen == seen) pk_cond_wait(&m->go, &m->mu);
        if (m->quit) {
            pk_unlock(&m->mu);
            return NULL;
        }
        seen = m->gen;
        pk_unlock(&m->mu);
        take_voices(m, seen, w->buf, w->sbuf, &w->buf_gen, &w->loud);
    }
}
void pe_workers_stop(prism *m) {
    if (!m->nworkers) return;
    pk_lock(&m->mu);
    m->quit = 1;
    pk_cond_wake_all(&m->go);
    pk_unlock(&m->mu);
    for (int i = 0; i < m->nworkers; i++) pk_thread_join(m->wk[i].th);
    m->nworkers = 0;
    m->quit = 0;
}
void pe_workers_start(prism *m, int n) {
    pe_workers_stop(m);
    if (n > MAX_WORKERS) n = MAX_WORKERS;
    for (int i = 0; i < n; i++) {
        pworker *w = &m->wk[i];
        w->m = m, w->id = i, w->buf_gen = 0;
        if (pk_thread_start(&w->th, worker_main, w) != 0) break;
        m->nworkers = i + 1;
    }
}
/* Every playing voice into io: on the workers too when there are some and more than one voice. */
void pe_play_voices(prism *m, float *io, int frames, const route_t *routes, int nr, const float *free_now, float *loud) {
    int list[PK_POLY_VOICES], nv = 0;
    for (int vi = 0; vi < PK_POLY_VOICES; vi++)
        if (!pk_voice_idle(&m->poly.v[vi])) list[nv++] = vi;
    /* waking a worker costs more than a light voice: share only when there's work worth it
     * (the copies the voices play, a sample's read counting double) */
    int copies = 0;
    for (int w = 0; w < NOSC; w++) {
        const float *q = m->p + prism_A + w * OSC_N;
        if (q[OSC_LEVEL] > 0.f) copies += ((int)(q[OSC_UNISON] + 0.5f) < m->max_uni ? (int)(q[OSC_UNISON] + 0.5f) : m->max_uni) *
                                         ((int)(q[OSC_TYPE] + 0.5f) == T_SAMPLE ? 2 : 1) +
                                         ((int)(q[OSC_TYPE] + 0.5f) == T_GRAIN ? 8 : 0);
    }
    if (m->nworkers == 0 || nv < 2 || nv * (copies + 2) < SHARE_FROM) {
        for (int k = 0; k < nv; k++) pe_voice_render(m, list[k], io, m->sendbuf, frames, routes, nr, free_now, loud);
        return;
    }
    memcpy(m->job_list, list, sizeof(list));
    m->job_n = nv, m->job_frames = frames, m->job_routes = routes, m->job_nr = nr, m->job_free = free_now;
    pk_lock(&m->mu);
    unsigned gen = (m->gen + 1u) & 0xffffu;
    if (gen == 0) gen = 1;
    atomic_store_explicit(&m->finished, 0u, memory_order_relaxed);
    atomic_store_explicit(&m->ticket, gen << 16 | (unsigned)nv << 8, memory_order_release);
    m->gen = gen;
    pk_cond_wake_all(&m->go);
    pk_unlock(&m->mu);
    unsigned mine = gen; /* io is the audio thread's own, already cleared: it's this round's */
    take_voices(m, gen, io, m->sendbuf, &mine, loud);
    while ((int)atomic_load_explicit(&m->finished, memory_order_acquire) < nv) { /* only voices under way */
    }
    for (int i = 0; i < m->nworkers; i++) {
        pworker *w = &m->wk[i];
        if (w->buf_gen != gen) continue;
        for (int j = 0; j < 2 * frames; j++) io[j] += w->buf[j];
        if (m->src_sends)
            for (int b = 0; b < 2; b++)
                for (int j = 0; j < 2 * frames; j++) m->sendbuf[b * 2 * CHUNK + j] += w->sbuf[b * 2 * CHUNK + j];
        if (w->loud > *loud) *loud = w->loud;
        w->loud = 0.f;
    }
}
