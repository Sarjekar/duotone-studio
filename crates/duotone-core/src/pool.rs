//! Persistent zero-overhead pure-Rust worker thread pool.
//!
//! Workers park on a `Condvar` at 0% CPU when idle and wake in microseconds with
//! zero per-frame OS thread creation. A strict completion barrier (`Condvar`)
//! runs before `parallel_for` / `parallel_rows_mut` returns, guaranteeing that
//! all borrowed references remain valid for the entire worker execution—the
//! exact same scoped lifetime contract as `std::thread::scope`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;

type TaskFn<'a> = dyn Fn(usize, usize) + Sync + 'a;

struct SharedState {
    generation: u64,
    total: usize,
    chunk: usize,
    next_item: AtomicUsize,
    task_ptr: usize,
    task_meta: usize,
    active_workers: usize,
    shutdown: bool,
}

impl SharedState {}

struct PoolInner {
    state: Mutex<SharedState>,
    work_cv: Condvar,
    done_cv: Condvar,
    // Serializes concurrent callers entering the single global pool so `state` is never clobbered.
    call_lock: Mutex<()>,
}

pub struct WorkerPool {
    inner: Arc<PoolInner>,
    worker_count: usize,
}

impl std::fmt::Debug for WorkerPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerPool")
            .field("worker_count", &self.worker_count)
            .finish()
    }
}

// `WorkerPool` uses a global `OnceLock` singleton; `state` is synchronized via `Mutex` + `Condvar`.
unsafe impl Sync for WorkerPool {}
unsafe impl Send for WorkerPool {}

impl WorkerPool {
    fn new(max_workers: usize) -> Self {
        let hw = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let worker_count = hw.clamp(1, max_workers.max(1));
        let spawn_count = worker_count.saturating_sub(1);

        let inner = Arc::new(PoolInner {
            state: Mutex::new(SharedState {
                generation: 0,
                total: 0,
                chunk: 1,
                next_item: AtomicUsize::new(0),
                task_ptr: 0,
                task_meta: 0,
                active_workers: 0,
                shutdown: false,
            }),
            work_cv: Condvar::new(),
            done_cv: Condvar::new(),
            call_lock: Mutex::new(()),
        });

        for _ in 0..spawn_count {
            let shared = Arc::clone(&inner);
            let _ = thread::Builder::new()
                .name("duotone-dsp".into())
                .spawn(move || worker_loop(shared));
        }

        Self {
            inner,
            worker_count,
        }
    }

    #[inline]
    pub fn worker_count(&self) -> usize {
        self.worker_count
    }

    /// Executes `f(start, end)` covering `[0, total)` in chunks of size `chunk` across
    /// the persistent worker pool (including the calling thread).
    pub fn parallel_for<F>(&self, total: usize, chunk: usize, f: &F)
    where
        F: Fn(usize, usize) + Sync,
    {
        if total == 0 {
            return;
        }
        let chunk = chunk.max(1);
        if self.worker_count <= 1 || total <= chunk {
            f(0, total);
            return;
        }

        let _call_guard = self
            .inner
            .call_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let task_ref: &TaskFn<'_> = f;
        // Safety: decompose trait-object fat pointer; lifetime is strictly bounded by the
        // `active_workers == 0` barrier below before this function returns.
        let (task_ptr, task_meta): (usize, usize) = unsafe { std::mem::transmute(task_ref) };
        let helper_workers = self.worker_count - 1;
        if helper_workers == 0 || total <= chunk {
            f(0, total);
            return;
        }

        let next_ref = {
            let mut st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            st.generation = st.generation.wrapping_add(1);
            st.total = total;
            st.chunk = chunk;
            st.next_item.store(0, Ordering::Release);
            st.task_ptr = task_ptr;
            st.task_meta = task_meta;
            // Every spawned helper wakes on `generation` change and decrements exactly once.
            st.active_workers = helper_workers;
            let nr = &st.next_item as *const AtomicUsize;
            self.inner.work_cv.notify_all();
            nr
        };

        // Calling thread also executes chunks concurrently!
        loop {
            let start = unsafe { (*next_ref).fetch_add(chunk, Ordering::Relaxed) };
            if start >= total {
                break;
            }
            let end = (start + chunk).min(total);
            f(start, end);
        }

        // Strict join barrier: wait until ALL woken workers complete this generation.
        let mut st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        while st.active_workers > 0 {
            st = self
                .inner
                .done_cv
                .wait(st)
                .unwrap_or_else(|e| e.into_inner());
        }
        st.task_ptr = 0;
        st.task_meta = 0;
    }
}

impl Drop for WorkerPool {
    fn drop(&mut self) {
        let mut st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        st.shutdown = true;
        self.inner.work_cv.notify_all();
    }
}

fn worker_loop(inner: Arc<PoolInner>) {
    let mut seen_gen = 0u64;
    loop {
        let (total, chunk, task_ptr, task_meta, next_ref) = {
            let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
            while !st.shutdown && st.generation == seen_gen {
                st = inner.work_cv.wait(st).unwrap_or_else(|e| e.into_inner());
            }
            if st.shutdown {
                return;
            }
            seen_gen = st.generation;
            let next_ref = &st.next_item as *const AtomicUsize;
            (st.total, st.chunk, st.task_ptr, st.task_meta, next_ref)
        };

        // Work-stealing chunk loop with zero lock contention.
        loop {
            let start = unsafe { (*next_ref).fetch_add(chunk, Ordering::Relaxed) };
            if start >= total {
                break;
            }
            let end = (start + chunk).min(total);
            let task: &TaskFn<'_> = unsafe { std::mem::transmute((task_ptr, task_meta)) };
            task(start, end);
        }

        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        st.active_workers = st.active_workers.saturating_sub(1);
        if st.active_workers == 0 {
            inner.done_cv.notify_one();
        }
    }
}

/// Returns the shared persistent DSP worker pool (up to 16 workers, 0% CPU when idle).
pub fn global_pool() -> &'static WorkerPool {
    static POOL: OnceLock<WorkerPool> = OnceLock::new();
    POOL.get_or_init(|| WorkerPool::new(16))
}

/// Number of threads in the global DSP worker pool.
#[inline]
pub fn worker_count() -> usize {
    global_pool().worker_count()
}

/// Convenience helper invoking `f(start_row, end_row)` across horizontal row ranges `[0, rows)`.
#[inline]
pub fn parallel_for(total: usize, chunk: usize, f: impl Fn(usize, usize) + Sync) {
    global_pool().parallel_for(total, chunk, &f);
}

/// Partitions a mutable slice into contiguous row-aligned disjoint chunks and invokes
/// `f(start_row, chunk_slice)` in parallel across the persistent worker pool.
pub fn parallel_rows_mut<T: Send>(
    slice: &mut [T],
    row_stride: usize,
    min_rows_per_chunk: usize,
    f: impl Fn(usize, &mut [T]) + Sync,
) {
    if row_stride == 0 || slice.is_empty() {
        return;
    }
    let total_rows = slice.len() / row_stride;
    if total_rows == 0 {
        return;
    }
    let workers = worker_count();
    let chunk_rows = (total_rows / (workers * 2)).max(min_rows_per_chunk.max(1));
    if workers <= 1 || total_rows <= chunk_rows {
        f(0, slice);
        return;
    }
    let base_addr = slice.as_mut_ptr() as usize;
    let total_len = slice.len();
    // Safety: each `(start_row, end_row)` range assigned by `parallel_for` is strictly disjoint,
    // and the caller slice remains exclusively borrowed until `parallel_for` completes its barrier.
    global_pool().parallel_for(total_rows, chunk_rows, &|r0, r1| {
        let elem_off = r0 * row_stride;
        let elem_len = ((r1 - r0) * row_stride).min(total_len - elem_off);
        let chunk_slice = unsafe {
            let ptr = (base_addr as *mut T).add(elem_off);
            std::slice::from_raw_parts_mut(ptr, elem_len)
        };
        f(r0, chunk_slice);
    });
}

/// Partitions two row-aligned mutable slices together into strictly disjoint horizontal strips.
pub fn parallel_rows_2mut<A: Send, B: Send>(
    a: &mut [A],
    stride_a: usize,
    b: &mut [B],
    stride_b: usize,
    min_rows_per_chunk: usize,
    f: impl Fn(usize, &mut [A], &mut [B]) + Sync,
) {
    if stride_a == 0 || stride_b == 0 || a.is_empty() || b.is_empty() {
        return;
    }
    let total_rows = (a.len() / stride_a).min(b.len() / stride_b);
    if total_rows == 0 {
        return;
    }
    let workers = worker_count();
    let chunk_rows = (total_rows / (workers * 2)).max(min_rows_per_chunk.max(1));
    if workers <= 1 || total_rows <= chunk_rows {
        f(0, a, b);
        return;
    }
    let addr_a = a.as_mut_ptr() as usize;
    let addr_b = b.as_mut_ptr() as usize;
    let len_a = a.len();
    let len_b = b.len();
    global_pool().parallel_for(total_rows, chunk_rows, &|r0, r1| {
        let off_a = r0 * stride_a;
        let off_b = r0 * stride_b;
        let n_a = ((r1 - r0) * stride_a).min(len_a - off_a);
        let n_b = ((r1 - r0) * stride_b).min(len_b - off_b);
        let (sa, sb) = unsafe {
            (
                std::slice::from_raw_parts_mut((addr_a as *mut A).add(off_a), n_a),
                std::slice::from_raw_parts_mut((addr_b as *mut B).add(off_b), n_b),
            )
        };
        f(r0, sa, sb);
    });
}

/// Runs three mutually disjoint closures concurrently (used for parallel R/G/B error diffusion).
pub fn join3<F0, F1, F2>(f0: F0, f1: F1, f2: F2)
where
    F0: FnOnce() + Send,
    F1: FnOnce() + Send,
    F2: FnOnce() + Send,
{
    let m0 = std::sync::Mutex::new(Some(f0));
    let m1 = std::sync::Mutex::new(Some(f1));
    let m2 = std::sync::Mutex::new(Some(f2));
    global_pool().parallel_for(3, 1, &|s, e| {
        for idx in s..e {
            match idx {
                0 => {
                    if let Some(f) = m0.lock().ok().and_then(|mut g| g.take()) {
                        f();
                    }
                }
                1 => {
                    if let Some(f) = m1.lock().ok().and_then(|mut g| g.take()) {
                        f();
                    }
                }
                _ => {
                    if let Some(f) = m2.lock().ok().and_then(|mut g| g.take()) {
                        f();
                    }
                }
            }
        }
    });
}
