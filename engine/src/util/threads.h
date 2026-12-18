/* SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 River Gleichsner and the Prismo contributors */
/* util/threads.h -- what the engine needs to spread voices over cores and build tables off the
 * audio thread: start and join a thread, a mutex, a condition to sleep on. POSIX threads or
 * Windows' own; none on the web (PRISMO_NO_THREADS, automatic under Emscripten and WASI), where
 * everything happens on the calling thread.
 *
 * A worker should run at the audio thread's priority where it may (pe_thread_rt): it is part of
 * the audio thread's work, just elsewhere. */
#ifndef PRISMO_UTIL_THREADS_H
#define PRISMO_UTIL_THREADS_H

#if (defined(__EMSCRIPTEN__) || defined(__wasi__) || defined(__wasm__)) && !defined(PRISMO_NO_THREADS)
#define PRISMO_NO_THREADS 1
#endif

#if defined(PRISMO_NO_THREADS)
typedef int pe_thread;
typedef int pe_mutex;
typedef int pe_cond;
static inline int pe_thread_start(pe_thread *t, void *(*fn)(void *), void *arg) { (void)t, (void)fn, (void)arg; return -1; }
static inline void pe_thread_join(pe_thread t) { (void)t; }
static inline void pe_thread_rt(void) {}
static inline void pe_mutex_init(pe_mutex *m) { (void)m; }
static inline void pe_mutex_free(pe_mutex *m) { (void)m; }
static inline void pe_lock(pe_mutex *m) { (void)m; }
static inline void pe_unlock(pe_mutex *m) { (void)m; }
static inline void pe_cond_init(pe_cond *c) { (void)c; }
static inline void pe_cond_free(pe_cond *c) { (void)c; }
static inline void pe_cond_wait(pe_cond *c, pe_mutex *m) { (void)c, (void)m; }
static inline void pe_cond_wake_all(pe_cond *c) { (void)c; }
#elif defined(_WIN32)
#include <windows.h>
typedef HANDLE pe_thread;
typedef SRWLOCK pe_mutex;
typedef CONDITION_VARIABLE pe_cond;
typedef struct { void *(*fn)(void *); void *arg; } pe__start;
static DWORD WINAPI pe__thunk(LPVOID p) {
    pe__start s = *(pe__start *)p;
    HeapFree(GetProcessHeap(), 0, p);
    s.fn(s.arg);
    return 0;
}
static inline int pe_thread_start(pe_thread *t, void *(*fn)(void *), void *arg) {
    pe__start *s = (pe__start *)HeapAlloc(GetProcessHeap(), 0, sizeof(pe__start));
    if (!s) return -1;
    s->fn = fn, s->arg = arg;
    *t = CreateThread(NULL, 0, pe__thunk, s, 0, NULL);
    if (!*t) {
        HeapFree(GetProcessHeap(), 0, s);
        return -1;
    }
    return 0;
}
static inline void pe_thread_join(pe_thread t) {
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
}
static inline void pe_thread_rt(void) { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL); }
static inline void pe_mutex_init(pe_mutex *m) { InitializeSRWLock(m); }
static inline void pe_mutex_free(pe_mutex *m) { (void)m; }
static inline void pe_lock(pe_mutex *m) { AcquireSRWLockExclusive(m); }
static inline void pe_unlock(pe_mutex *m) { ReleaseSRWLockExclusive(m); }
static inline void pe_cond_init(pe_cond *c) { InitializeConditionVariable(c); }
static inline void pe_cond_free(pe_cond *c) { (void)c; }
static inline void pe_cond_wait(pe_cond *c, pe_mutex *m) { SleepConditionVariableSRW(c, m, INFINITE, 0); }
static inline void pe_cond_wake_all(pe_cond *c) { WakeAllConditionVariable(c); }
#else
#include <pthread.h>
#include <sched.h>
typedef pthread_t pe_thread;
typedef pthread_mutex_t pe_mutex;
typedef pthread_cond_t pe_cond;
static inline int pe_thread_start(pe_thread *t, void *(*fn)(void *), void *arg) { return pthread_create(t, NULL, fn, arg); }
static inline void pe_thread_join(pe_thread t) { pthread_join(t, NULL); }
static inline void pe_thread_rt(void) { /* real-time where allowed (as root on a handheld); else as it is */
    struct sched_param sp;
    sp.sched_priority = sched_get_priority_max(SCHED_FIFO) - 2;
    pthread_setschedparam(pthread_self(), SCHED_FIFO, &sp);
}
static inline void pe_mutex_init(pe_mutex *m) { pthread_mutex_init(m, NULL); }
static inline void pe_mutex_free(pe_mutex *m) { pthread_mutex_destroy(m); }
static inline void pe_lock(pe_mutex *m) { pthread_mutex_lock(m); }
static inline void pe_unlock(pe_mutex *m) { pthread_mutex_unlock(m); }
static inline void pe_cond_init(pe_cond *c) { pthread_cond_init(c, NULL); }
static inline void pe_cond_free(pe_cond *c) { pthread_cond_destroy(c); }
static inline void pe_cond_wait(pe_cond *c, pe_mutex *m) { pthread_cond_wait(c, m); }
static inline void pe_cond_wake_all(pe_cond *c) { pthread_cond_broadcast(c); }
#endif

#endif
