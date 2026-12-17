/* pk_threads.h -- the little a module needs to spread its work over cores:
 * start and join a thread, a mutex and a condition to sleep on. POSIX
 * threads, or Windows' own; none at all on the web (PK_NO_THREADS), where a
 * module simply does everything on the audio thread.
 *
 * A worker should try to run at the audio thread's priority (pk_thread_rt):
 * it is part of the audio thread's work, just elsewhere. */
#ifndef PK_THREADS_H
#define PK_THREADS_H

#if (defined(__EMSCRIPTEN__) || defined(__wasi__) || defined(__wasm__)) && !defined(PK_NO_THREADS)
#define PK_NO_THREADS 1
#endif

#if defined(PK_NO_THREADS)
typedef int pk_thread;
typedef int pk_mutex;
typedef int pk_cond;
static inline int pk_thread_start(pk_thread *t, void *(*fn)(void *), void *arg) { (void)t, (void)fn, (void)arg; return -1; }
static inline void pk_thread_join(pk_thread t) { (void)t; }
static inline void pk_thread_rt(void) {}
static inline void pk_mutex_init(pk_mutex *m) { (void)m; }
static inline void pk_mutex_free(pk_mutex *m) { (void)m; }
static inline void pk_lock(pk_mutex *m) { (void)m; }
static inline void pk_unlock(pk_mutex *m) { (void)m; }
static inline void pk_cond_init(pk_cond *c) { (void)c; }
static inline void pk_cond_free(pk_cond *c) { (void)c; }
static inline void pk_cond_wait(pk_cond *c, pk_mutex *m) { (void)c, (void)m; }
static inline void pk_cond_wake_all(pk_cond *c) { (void)c; }
#elif defined(_WIN32)
#include <windows.h>
typedef HANDLE pk_thread;
typedef SRWLOCK pk_mutex;
typedef CONDITION_VARIABLE pk_cond;
typedef struct { void *(*fn)(void *); void *arg; } pk__start;
static DWORD WINAPI pk__thunk(LPVOID p) {
    pk__start s = *(pk__start *)p;
    HeapFree(GetProcessHeap(), 0, p);
    s.fn(s.arg);
    return 0;
}
static inline int pk_thread_start(pk_thread *t, void *(*fn)(void *), void *arg) {
    pk__start *s = (pk__start *)HeapAlloc(GetProcessHeap(), 0, sizeof(pk__start));
    if (!s) return -1;
    s->fn = fn, s->arg = arg;
    *t = CreateThread(NULL, 0, pk__thunk, s, 0, NULL);
    if (!*t) {
        HeapFree(GetProcessHeap(), 0, s);
        return -1;
    }
    return 0;
}
static inline void pk_thread_join(pk_thread t) {
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
}
static inline void pk_thread_rt(void) { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL); }
static inline void pk_mutex_init(pk_mutex *m) { InitializeSRWLock(m); }
static inline void pk_mutex_free(pk_mutex *m) { (void)m; }
static inline void pk_lock(pk_mutex *m) { AcquireSRWLockExclusive(m); }
static inline void pk_unlock(pk_mutex *m) { ReleaseSRWLockExclusive(m); }
static inline void pk_cond_init(pk_cond *c) { InitializeConditionVariable(c); }
static inline void pk_cond_free(pk_cond *c) { (void)c; }
static inline void pk_cond_wait(pk_cond *c, pk_mutex *m) { SleepConditionVariableSRW(c, m, INFINITE, 0); }
static inline void pk_cond_wake_all(pk_cond *c) { WakeAllConditionVariable(c); }
#else
#include <pthread.h>
#include <sched.h>
typedef pthread_t pk_thread;
typedef pthread_mutex_t pk_mutex;
typedef pthread_cond_t pk_cond;
static inline int pk_thread_start(pk_thread *t, void *(*fn)(void *), void *arg) { return pthread_create(t, NULL, fn, arg); }
static inline void pk_thread_join(pk_thread t) { pthread_join(t, NULL); }
static inline void pk_thread_rt(void) { /* real-time where allowed (as root on a handheld); else as it is */
    struct sched_param sp;
    sp.sched_priority = sched_get_priority_max(SCHED_FIFO) - 2;
    pthread_setschedparam(pthread_self(), SCHED_FIFO, &sp);
}
static inline void pk_mutex_init(pk_mutex *m) { pthread_mutex_init(m, NULL); }
static inline void pk_mutex_free(pk_mutex *m) { pthread_mutex_destroy(m); }
static inline void pk_lock(pk_mutex *m) { pthread_mutex_lock(m); }
static inline void pk_unlock(pk_mutex *m) { pthread_mutex_unlock(m); }
static inline void pk_cond_init(pk_cond *c) { pthread_cond_init(c, NULL); }
static inline void pk_cond_free(pk_cond *c) { pthread_cond_destroy(c); }
static inline void pk_cond_wait(pk_cond *c, pk_mutex *m) { pthread_cond_wait(c, m); }
static inline void pk_cond_wake_all(pk_cond *c) { pthread_cond_broadcast(c); }
#endif

#endif
