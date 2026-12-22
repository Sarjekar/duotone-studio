//! Non-blocking background preview dithering worker with atomic latest-request coalescing.
//!
//! Ensures the Win32 UI thread NEVER stalls running dithering kernels. When the user drags
//! a slider rapidly, stale queued requests are discarded and only the latest configuration runs.
//! On completion, posts `WM_APP_PREVIEW_READY` to wake the event-driven UI loop immediately.

use crate::win32::{HWND, PostMessageW, WM_APP_PREVIEW_READY};
use duotone_core::config::{DitherConfig, GridMode};
use duotone_core::dither::{DitherScratch, dither_rgba_frame_preview};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub(crate) struct PreviewRequest {
    pub seq: u64,
    pub src_rgba: Arc<Vec<u8>>,
    pub src_w: u32,
    pub src_h: u32,
    pub cfg: DitherConfig,
    pub frame_idx: u64,
    /// Optional draft cap during active slider drags on 4K+ images (snaps to 1:1 on release).
    pub draft_max_dim: Option<u32>,
}

pub(crate) struct PreviewResult {
    pub seq: u64,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub dither_ms: f32,
    pub is_draft: bool,
}

struct Shared {
    pending: Option<PreviewRequest>,
    completed: Option<PreviewResult>,
    /// Recycled output buffer to avoid 8 MB allocations per preview frame.
    free_rgba: Option<Vec<u8>>,
    notify_hwnd: usize,
    shutdown: bool,
    completed_gen: u64,
}

pub(crate) struct PreviewWorker {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    join: Option<JoinHandle<()>>,
    next_gen: u64,
}

impl PreviewWorker {
    pub(crate) fn new() -> Self {
        let shared = Arc::new((
            Mutex::new(Shared {
                pending: None,
                completed: None,
                free_rgba: None,
                notify_hwnd: 0,
                shutdown: false,
                completed_gen: 0,
            }),
            Condvar::new(),
        ));
        let bg = Arc::clone(&shared);
        let join = thread::Builder::new()
            .name("duotone-preview".into())
            .spawn(move || worker_loop(bg))
            .ok();
        Self {
            shared,
            join,
            next_gen: 1,
        }
    }

    pub(crate) fn set_hwnd(&self, hwnd: HWND) {
        if let Ok(mut st) = self.shared.0.lock() {
            st.notify_hwnd = hwnd as usize;
        }
    }

    /// Submits a preview job, discarding any unstarted stale request. Returns its generation ID.
    pub(crate) fn submit(&mut self, mut req: PreviewRequest) -> u64 {
        let seq = self.next_gen;
        self.next_gen = self.next_gen.wrapping_add(1).max(1);
        req.seq = seq;
        let (lock, cv) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.pending = Some(req);
            cv.notify_one();
        }
        seq
    }

    /// Takes the latest finished preview result, swapping `recycle` into the pool ONLY if ready.
    pub(crate) fn take_result(&self, recycle: &mut Vec<u8>) -> Option<PreviewResult> {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().ok()?;
        let res = st.completed.take()?;
        let old = std::mem::take(recycle);
        if !old.is_empty() {
            st.free_rgba = Some(old);
        }
        Some(res)
    }

    /// Waits briefly for a specific generation (used ONLY by deterministic `--smoke-*` captures).
    pub(crate) fn wait_for_gen(&self, target_gen: u64, timeout: Duration) -> bool {
        let (lock, cv) = &*self.shared;
        let deadline = Instant::now() + timeout;
        let Ok(mut st) = lock.lock() else {
            return false;
        };
        while st.completed_gen < target_gen && !st.shutdown {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let wait_dur = deadline - now;
            let (next_st, _) = cv
                .wait_timeout(st, wait_dur)
                .unwrap_or_else(|e| e.into_inner());
            st = next_st;
        }
        st.completed_gen >= target_gen
    }

    pub(crate) fn stop(&mut self) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.shutdown = true;
            st.notify_hwnd = 0;
            cv.notify_all();
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for PreviewWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn worker_loop(shared: Arc<(Mutex<Shared>, Condvar)>) {
    let (lock, cv) = &*shared;
    let mut scratch = DitherScratch::new();
    let mut draft_src = Vec::<u8>::new();

    loop {
        let (req, recycled) = {
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            while !st.shutdown && st.pending.is_none() {
                st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
            }
            if st.shutdown {
                return;
            }
            let req = st.pending.take().unwrap();
            let rec = st.free_rgba.take();
            (req, rec)
        };

        let t0 = Instant::now();
        let (work_w, work_h, is_draft, work_cfg) = if let Some(max_d) = req.draft_max_dim
            && req.src_w.max(req.src_h) > max_d
        {
            let scale = max_d as f32 / req.src_w.max(req.src_h) as f32;
            let dw = ((req.src_w as f32 * scale).round() as u32).max(16);
            let dh = ((req.src_h as f32 * scale).round() as u32).max(16);
            downsample_preview_rgba(
                &req.src_rgba,
                req.src_w as usize,
                req.src_h as usize,
                &mut draft_src,
                dw as usize,
                dh as usize,
            );
            let mut dc = req.cfg.sanitized();
            dc.grid_mode = match dc.grid_mode {
                GridMode::PixelSize(px) => {
                    GridMode::PixelSize(((px as f32 * scale).round() as u32).max(1))
                }
                GridMode::TargetWidth(tw) => GridMode::TargetWidth(tw.min(dw)),
            };
            (dw, dh, true, dc)
        } else {
            (req.src_w, req.src_h, false, req.cfg.sanitized())
        };

        let need = (work_w as usize) * (work_h as usize) * 4;
        let mut out_rgba = recycled.unwrap_or_default();
        if out_rgba.len() != need {
            out_rgba.resize(need, 255);
        }

        let src_slice: &[u8] = if is_draft {
            &draft_src[..need]
        } else {
            req.src_rgba.as_slice()
        };

        dither_rgba_frame_preview(
            src_slice,
            work_w,
            work_h,
            &work_cfg,
            req.frame_idx,
            &mut scratch,
            &mut out_rgba,
            work_w,
            work_h,
        );
        let dither_ms = t0.elapsed().as_secs_f32() * 1000.0;

        let hwnd_raw = {
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            if req.seq >= st.completed_gen {
                // Recycle displaced result buffer immediately if UI hasn't popped it yet.
                if let Some(old) = st.completed.replace(PreviewResult {
                    seq: req.seq,
                    w: work_w,
                    h: work_h,
                    rgba: out_rgba,
                    dither_ms,
                    is_draft,
                }) {
                    st.free_rgba = Some(old.rgba);
                }
                st.completed_gen = req.seq;
                cv.notify_all();
            }
            st.notify_hwnd
        };

        if hwnd_raw != 0 {
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_APP_PREVIEW_READY, req.seq as usize, 0);
            }
        }
    }
}

fn downsample_preview_rgba(
    src: &[u8],
    sw: usize,
    sh: usize,
    dst: &mut Vec<u8>,
    dw: usize,
    dh: usize,
) {
    dst.resize(dw * dh * 4, 255);
    let step_x = ((sw as u64) << 16) / dw as u64;
    let step_y = ((sh as u64) << 16) / dh as u64;
    let mut fy = 0u64;
    for y in 0..dh {
        let sy = ((fy >> 16) as usize).min(sh - 1);
        let s_row = &src[sy * sw * 4..(sy + 1) * sw * 4];
        let d_row = &mut dst[y * dw * 4..(y + 1) * dw * 4];
        let mut fx = 0u64;
        for px in d_row.as_chunks_mut::<4>().0.iter_mut() {
            let sx = ((fx >> 16) as usize).min(sw - 1);
            let p = sx * 4;
            px.copy_from_slice(&s_row[p..p + 4]);
            fx += step_x;
        }
        fy += step_y;
    }
}
