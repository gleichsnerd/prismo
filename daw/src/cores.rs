// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Playing a block's tracks on several cores at once.
//!
//! A block is a set of jobs (one per track) and which must be done before which. The audio
//! thread puts out the jobs that wait for nothing, wakes helpers, and works through the jobs
//! itself beside them; whoever finishes a job puts out the ones it was the last to hold up.
//! The block is over when every job is done.
//!
//! Nothing here locks or allocates once it's made. The audio thread never waits for a helper to
//! wake: if none does, it plays the whole block itself. It only waits for a job a helper has
//! begun, so helpers run at the audio thread's own priority.

use std::cell::UnsafeCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::thread::{JoinHandle, Thread};
use std::time::{Duration, Instant};

/// The most helpers there can be, whatever the machine has.
pub const MAX_HELPERS: usize = 31;
/// How long a helper looks for work before it sleeps.
const LINGER: Duration = Duration::from_micros(40);

/// The jobs' order: how many jobs each waits for, and which wait for it. Every edge must lead
/// from an earlier job to a later one in some order, or the block never ends.
#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub needs: Vec<u32>,
    pub feeds: Vec<Vec<usize>>,
}

/// One block's work, on the audio thread's stack while it lasts.
#[derive(Clone, Copy)]
struct Block {
    run: unsafe fn(*const (), usize),
    ctx: *const (),
    feeds: *const Vec<usize>,
    float: u64,
}

unsafe fn call<F: Fn(usize) + Sync>(ctx: *const (), job: usize) {
    unsafe { (*(ctx as *const F))(job) }
}

struct Helper {
    asleep: AtomicBool,
    thread: std::sync::OnceLock<Thread>,
}

struct Board {
    block: UnsafeCell<Block>,
    /// Jobs put out, each stamped with its block (high half) so an old one is never taken for
    /// a new one; the low half is the job.
    queue: Vec<AtomicU64>,
    /// The block, and the next place in the queue to take from.
    head: AtomicU64,
    tail: AtomicUsize,
    /// Jobs each still waits for.
    waits: Vec<AtomicU32>,
    /// Jobs not done
    left: AtomicU32,
    helpers: Vec<Helper>,
    quit: AtomicBool,
    /// The audio thread's scheduling, for helpers to follow (see `follow`).
    priority: AtomicU64,
    /// Jobs that panicked
    failed: AtomicU32,
}

// `block` is written only between blocks, when no helper holds a job (so none reads it).
unsafe impl Send for Board {}
unsafe impl Sync for Board {}

impl Board {
    /// A job that's ready, if there is one.
    fn take(&self) -> Option<usize> {
        loop {
            let h = self.head.load(SeqCst);
            let entry = self.queue.get((h & 0xffff_ffff) as usize)?.load(Acquire);
            if entry >> 32 != h >> 32 {
                return None;
            }
            // This fails if another took it, or if the block has moved on since.
            if self.head.compare_exchange(h, h + 1, SeqCst, Relaxed).is_ok() {
                return Some((entry & 0xffff_ffff) as usize);
            }
        }
    }

    fn put(&self, stamp: u64, job: usize) {
        let at = self.tail.fetch_add(1, Relaxed);
        self.queue[at].store(stamp << 32 | job as u64, SeqCst);
    }

    /// Do a job taken from the queue, and put out what waited for it.
    fn work(&self, job: usize) {
        // The block can't end before this job is counted done, so it's safe to read until then.
        let block = unsafe { *self.block.get() };
        let stamp = self.head.load(Relaxed) >> 32;
        if catch_unwind(AssertUnwindSafe(|| unsafe { (block.run)(block.ctx, job) })).is_err() {
            self.failed.fetch_add(1, Relaxed);
        }
        let mut out = 0;
        for &next in unsafe { &*block.feeds.add(job) } {
            if self.waits[next].fetch_sub(1, AcqRel) == 1 {
                self.put(stamp, next);
                out += 1;
            }
        }
        // One of them is this thread's own next job; the rest want others.
        if out > 1 {
            self.wake(out - 1);
        }
        self.left.fetch_sub(1, Release);
    }

    fn wake(&self, mut n: usize) {
        for h in &self.helpers {
            if n == 0 {
                return;
            }
            if h.asleep.load(SeqCst) && h.asleep.swap(false, SeqCst) {
                if let Some(t) = h.thread.get() {
                    t.unpark();
                }
                n -= 1;
            }
        }
    }

    fn help(&self, me: usize) {
        let mut followed = 0;
        let mut since = Instant::now();
        let mut looked = 0u32;
        while !self.quit.load(Acquire) {
            if let Some(job) = self.take() {
                let p = self.priority.load(Relaxed);
                if p != followed {
                    followed = p;
                    follow(p);
                }
                set_float_mode(unsafe { (*self.block.get()).float });
                self.work(job);
                since = Instant::now();
                looked = 0;
                continue;
            }
            std::hint::spin_loop();
            looked += 1;
            if !looked.is_multiple_of(64) || since.elapsed() < LINGER {
                continue;
            }
            // Say it's asleep, then look once more: a job put out before the audio thread could
            // see that is found here, and one after it comes with a wake.
            let h = &self.helpers[me];
            h.asleep.store(true, SeqCst);
            let ready = {
                let at = self.head.load(SeqCst);
                self.queue.get((at & 0xffff_ffff) as usize).is_some_and(|e| e.load(SeqCst) >> 32 == at >> 32)
            };
            if !ready && !self.quit.load(SeqCst) {
                while h.asleep.load(SeqCst) && !self.quit.load(SeqCst) {
                    std::thread::park();
                }
            }
            h.asleep.store(false, SeqCst);
            since = Instant::now();
            looked = 0;
        }
    }
}

/// Helper threads and the board they take jobs from. Dropping it ends them.
pub struct Cores {
    board: Arc<Board>,
    threads: Vec<JoinHandle<()>>,
    stamp: u32,
    asked: bool,
}

impl Cores {
    /// `helpers` threads beside the one that calls `run`, for blocks of at most `jobs` jobs.
    pub fn new(helpers: usize, jobs: usize) -> Cores {
        let helpers = helpers.min(MAX_HELPERS);
        unsafe fn nothing(_: *const (), _: usize) {}
        let board = Arc::new(Board {
            block: UnsafeCell::new(Block { run: nothing, ctx: std::ptr::null(), feeds: std::ptr::null(), float: 0 }),
            queue: (0..jobs).map(|_| AtomicU64::new(0)).collect(),
            // The first block's stamp is 1: nothing in the queue is this one's.
            head: AtomicU64::new(u64::MAX << 32),
            tail: AtomicUsize::new(0),
            waits: (0..jobs).map(|_| AtomicU32::new(0)).collect(),
            left: AtomicU32::new(0),
            helpers: (0..helpers)
                .map(|_| Helper { asleep: AtomicBool::new(false), thread: std::sync::OnceLock::new() })
                .collect(),
            quit: AtomicBool::new(false),
            priority: AtomicU64::new(0),
            failed: AtomicU32::new(0),
        });
        let threads: Vec<_> = (0..helpers)
            .filter_map(|i| {
                let b = board.clone();
                std::thread::Builder::new()
                    .name(format!("prismo audio {}", i + 2))
                    .spawn(move || {
                        let _ = b.helpers[i].thread.set(std::thread::current());
                        b.help(i)
                    })
                    .ok()
            })
            .collect();
        Cores { board, threads, stamp: 0, asked: false }
    }

    pub fn helpers(&self) -> usize {
        self.threads.len()
    }

    /// Jobs that have panicked so far.
    pub fn failed(&self) -> u32 {
        self.board.failed.load(Relaxed)
    }

    /// Do every job of `graph`, each after the ones it needs, on this thread and up to
    /// `helpers` others. `first`: the jobs that need nothing, in the order to begin them.
    pub fn run<F: Fn(usize) + Sync>(&mut self, graph: &Graph, first: &[usize], helpers: usize, job: &F) {
        let jobs = graph.needs.len();
        assert!(jobs <= self.board.queue.len() && graph.feeds.len() == jobs);
        if jobs == 0 {
            return;
        }
        let b = &*self.board;
        if !self.asked {
            self.asked = true;
            b.priority.store(own_priority(), Relaxed);
        }
        unsafe {
            *b.block.get() = Block {
                run: call::<F>,
                ctx: job as *const F as *const (),
                feeds: graph.feeds.as_ptr(),
                float: float_mode(),
            };
        }
        for (w, n) in b.waits.iter().zip(&graph.needs) {
            w.store(*n, Relaxed);
        }
        b.tail.store(0, Relaxed);
        b.left.store(jobs as u32, Relaxed);
        // Stamps 1.. (0 and u32::MAX are never a block's).
        self.stamp = if self.stamp >= u32::MAX - 1 { 1 } else { self.stamp + 1 };
        let stamp = self.stamp as u64;
        // The new block opens here: everything above is seen by whoever takes a job from it.
        b.head.store(stamp << 32, SeqCst);
        for &j in first {
            b.put(stamp, j);
        }
        b.wake(helpers.min(first.len().saturating_sub(1)));
        let mut idle = 0u32;
        while b.left.load(Acquire) > 0 {
            if let Some(j) = b.take() {
                b.work(j);
                idle = 0;
            } else {
                idle += 1;
                if idle < 4096 {
                    std::hint::spin_loop();
                } else {
                    // More threads than free cores: let the one being waited for run.
                    std::thread::yield_now();
                }
            }
        }
    }
}

impl Drop for Cores {
    fn drop(&mut self) {
        self.board.quit.store(true, SeqCst);
        for t in &self.threads {
            t.thread().unpark();
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

thread_local! {
    static GENTLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Cores worth using here: all of them, up to the most helpers (and the audio thread).
pub fn available() -> usize {
    let all = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(MAX_HELPERS + 1);
    if GENTLY.get() { (all / 4).max(1) } else { all }
}

/// Do something long on a thread that's for nothing else, leaving room for the song that's playing: it goes after
/// whatever else wants the computer, and has a quarter of its cores at most.
pub fn gently<T>(f: impl FnOnce() -> T) -> T {
    GENTLY.set(true);
    // SAFETY: they're only about this thread, and it does no harm if they're refused.
    #[cfg(target_os = "macos")]
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
    #[cfg(target_os = "linux")]
    unsafe {
        // It has only what nobody else wants, and gives it up the moment they do.
        let none: libc::sched_param = std::mem::zeroed();
        if libc::sched_setscheduler(0, libc::SCHED_IDLE, &none) != 0 {
            libc::setpriority(libc::PRIO_PROCESS, libc::gettid() as _, 19);
        }
    }
    #[cfg(windows)]
    unsafe {
        SetThreadPriority(GetCurrentThread(), -2);
    }
    let done = f();
    GENTLY.set(false);
    done
}

// ---- the floating-point mode ----------------------------------------------------------------
// Rounding and denormals are set per thread. Helpers take on the audio thread's, so a track
// sounds the same whichever thread plays it.

#[cfg(target_arch = "x86_64")]
fn float_mode() -> u64 {
    let mut v = 0u32;
    unsafe { std::arch::asm!("stmxcsr [{}]", in(reg) &mut v, options(nostack)) };
    (v & !0x3f) as u64
}
#[cfg(target_arch = "x86_64")]
fn set_float_mode(v: u64) {
    let v = v as u32;
    unsafe { std::arch::asm!("ldmxcsr [{}]", in(reg) &v, options(nostack)) };
}
#[cfg(target_arch = "aarch64")]
fn float_mode() -> u64 {
    let v: u64;
    unsafe { std::arch::asm!("mrs {}, fpcr", out(reg) v, options(nomem, nostack)) };
    v
}
#[cfg(target_arch = "aarch64")]
fn set_float_mode(v: u64) {
    unsafe { std::arch::asm!("msr fpcr, {}", in(reg) v, options(nomem, nostack)) };
}
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
fn float_mode() -> u64 {
    0
}
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
fn set_float_mode(_: u64) {}

// ---- priority -------------------------------------------------------------------------------
// `own_priority` says how the calling (audio) thread is scheduled, as a number `follow` can put
// another thread on; 0 is an ordinary thread, and leaves a helper as it is. A system that won't
// allow it leaves the helper ordinary too: it still helps, with less certainty of being on time.

#[cfg(target_os = "linux")]
pub(crate) fn own_priority() -> u64 {
    unsafe {
        let mut policy = 0;
        let mut p: libc::sched_param = std::mem::zeroed();
        if libc::pthread_getschedparam(libc::pthread_self(), &mut policy, &mut p) != 0 || p.sched_priority <= 0 {
            return 0;
        }
        (policy as u64) << 32 | p.sched_priority as u64
    }
}
#[cfg(target_os = "linux")]
pub(crate) fn follow(v: u64) {
    if v == 0 {
        return;
    }
    unsafe {
        let mut p: libc::sched_param = std::mem::zeroed();
        p.sched_priority = (v & 0xffff_ffff) as i32;
        libc::pthread_setschedparam(libc::pthread_self(), (v >> 32) as i32, &p);
    }
}

#[cfg(target_os = "macos")]
mod mach {
    pub const TIME_CONSTRAINT: u32 = 2;
    /// Period, computation, constraint, preemptible.
    pub type Policy = [u32; 4];
    unsafe extern "C" {
        pub fn mach_thread_self() -> u32;
        pub static mach_task_self_: u32;
        pub fn mach_port_deallocate(task: u32, port: u32) -> i32;
        pub fn thread_policy_get(thread: u32, flavor: u32, info: *mut u32, count: *mut u32, default: *mut i32) -> i32;
        pub fn thread_policy_set(thread: u32, flavor: u32, info: *const u32, count: u32) -> i32;
    }
}
/// Core Audio's thread is a real-time one: its period and share of it, packed.
#[cfg(target_os = "macos")]
pub(crate) fn own_priority() -> u64 {
    unsafe {
        let mut p: mach::Policy = [0; 4];
        let (mut count, mut default) = (4u32, 0i32);
        let t = mach::mach_thread_self();
        let r = mach::thread_policy_get(t, mach::TIME_CONSTRAINT, p.as_mut_ptr(), &mut count, &mut default);
        mach::mach_port_deallocate(mach::mach_task_self_, t);
        // `default` set: the thread has no such policy, and these are only the system's defaults.
        if r != 0 || default != 0 || p[2] == 0 { 0 } else { (p[1] as u64) << 32 | p[2] as u64 }
    }
}
#[cfg(target_os = "macos")]
pub(crate) fn follow(v: u64) {
    if v == 0 {
        return;
    }
    unsafe {
        // No period: a helper runs whenever it's woken.
        let p: mach::Policy = [0, (v >> 32) as u32, v as u32, 1];
        let t = mach::mach_thread_self();
        mach::thread_policy_set(t, mach::TIME_CONSTRAINT, p.as_ptr(), 4);
        mach::mach_port_deallocate(mach::mach_task_self_, t);
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThread() -> isize;
    fn GetThreadPriority(thread: isize) -> i32;
    fn SetThreadPriority(thread: isize, priority: i32) -> i32;
}
#[cfg(windows)]
pub(crate) fn own_priority() -> u64 {
    unsafe { GetThreadPriority(GetCurrentThread()) }.clamp(0, 15) as u64
}
#[cfg(windows)]
pub(crate) fn follow(v: u64) {
    if v > 0 {
        unsafe { SetThreadPriority(GetCurrentThread(), v as i32) };
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(crate) fn own_priority() -> u64 {
    0
}
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(crate) fn follow(_: u64) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A graph from (before, after) pairs.
    fn graph(n: usize, edges: &[(usize, usize)]) -> (Graph, Vec<usize>) {
        let mut g = Graph { needs: vec![0; n], feeds: vec![vec![]; n] };
        for &(a, b) in edges {
            g.needs[b] += 1;
            g.feeds[a].push(b);
        }
        let first = (0..n).filter(|&i| g.needs[i] == 0).collect();
        (g, first)
    }

    #[test]
    fn every_job_once_and_in_order() {
        // Graphs of every shape, many blocks each, with pauses long enough for helpers to sleep.
        let mut seed = 7u64;
        let mut roll = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let mut cores = Cores::new(5, 64);
        for round in 0..60 {
            let n = 1 + roll(64) as usize;
            let mut edges = vec![];
            for b in 1..n {
                for _ in 0..roll(4) {
                    let e = (roll(b as u64) as usize, b);
                    if !edges.contains(&e) {
                        edges.push(e);
                    }
                }
            }
            let (g, first) = graph(n, &edges);
            for block in 0..200 {
                let clock = AtomicU32::new(1);
                let done: Vec<AtomicU32> = (0..n).map(|_| AtomicU32::new(0)).collect();
                let times: Vec<AtomicU32> = (0..n).map(|_| AtomicU32::new(0)).collect();
                cores.run(&g, &first, 5, &|j| {
                    for &(a, b) in &edges {
                        assert!(b != j || done[a].load(SeqCst) > 0, "{a} before {b}");
                    }
                    times[j].fetch_add(1, SeqCst);
                    done[j].store(clock.fetch_add(1, SeqCst), SeqCst);
                });
                assert!(times.iter().all(|t| t.load(SeqCst) == 1), "round {round} block {block}");
            }
            if round % 10 == 0 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert_eq!(cores.failed(), 0);
    }

    #[test]
    fn helpers_do_help() {
        // Two jobs that each wait for the other to begin: only two threads can finish them.
        let mut cores = Cores::new(1, 2);
        let (g, first) = graph(2, &[]);
        let begun = AtomicU32::new(0);
        std::thread::sleep(Duration::from_millis(5)); // the helper's asleep
        cores.run(&g, &first, 1, &|_| {
            begun.fetch_add(1, SeqCst);
            while begun.load(SeqCst) < 2 {
                std::thread::yield_now();
            }
        });
    }

    #[test]
    fn a_failing_job_doesnt_hang_the_block() {
        let mut cores = Cores::new(2, 4);
        let (g, first) = graph(4, &[(0, 1), (1, 2), (0, 3)]);
        let ran = AtomicU32::new(0);
        cores.run(&g, &first, 2, &|j| {
            ran.fetch_add(1, SeqCst);
            if j == 1 {
                panic!("on purpose");
            }
        });
        assert_eq!((ran.load(SeqCst), cores.failed()), (4, 1));
        // And none at all, and no helpers.
        let mut alone = Cores::new(0, 4);
        alone.run(&g, &first, 0, &|_| {
            ran.fetch_add(1, SeqCst);
        });
        assert_eq!(ran.load(SeqCst), 8);
    }
}
