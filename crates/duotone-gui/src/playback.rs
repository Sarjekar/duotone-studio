//! Real-time Animated GIF & streaming Video playback engine with recycled frame buffers,
//! `Condvar` backpressure (zero polling sleep), stale-frame drop, non-blocking seek teardown,
//! and instant Win32 Job Object cleanup (`BUG-GUI-16`).

use duotone_core::gif_codec::GifAnimation;
use duotone_core::media::MediaKind;
use duotone_core::win_job::{
    FfmpegTools, JobObject, VideoInfo, discover_ffmpeg, probe_video, spawn_video_decoder,
};
use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const RING_CAPACITY: usize = 6;

struct StreamBuffers {
    queue: VecDeque<(u64, Vec<u8>)>,
    free: VecDeque<Vec<u8>>,
    ended: bool,
    stopped: bool,
}

type SharedRing = Arc<(Mutex<StreamBuffers>, Condvar)>;

pub(crate) struct VideoStreamHandle {
    ring: SharedRing,
    stop_flag: Arc<AtomicBool>,
    job_slot: Arc<Mutex<Option<JobObject>>>,
    join: Option<JoinHandle<()>>,
}

impl VideoStreamHandle {
    fn start(
        tools: FfmpegTools,
        path: PathBuf,
        w: u32,
        h: u32,
        start_secs: f64,
        start_frame: u64,
    ) -> Self {
        let ring = Arc::new((
            Mutex::new(StreamBuffers {
                queue: VecDeque::with_capacity(RING_CAPACITY),
                free: VecDeque::with_capacity(RING_CAPACITY + 2),
                ended: false,
                stopped: false,
            }),
            Condvar::new(),
        ));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let job_slot: Arc<Mutex<Option<JobObject>>> = Arc::new(Mutex::new(None));

        let r_bg = Arc::clone(&ring);
        let s_bg = Arc::clone(&stop_flag);
        let j_bg = Arc::clone(&job_slot);

        let join = thread::Builder::new()
            .name("duotone-video-dec".into())
            .spawn(move || {
                let Ok((mut child, job)) =
                    spawn_video_decoder(&tools, &path, w, h, Some(start_secs), None)
                else {
                    if let Ok(mut st) = r_bg.0.lock() {
                        st.ended = true;
                        r_bg.1.notify_all();
                    }
                    return;
                };
                if let Ok(mut slot) = j_bg.lock() {
                    *slot = job;
                }
                let Some(mut stdout) = child.stdout.take() else {
                    if let Ok(mut st) = r_bg.0.lock() {
                        st.ended = true;
                        r_bg.1.notify_all();
                    }
                    return;
                };

                let rgb_len = (w as usize) * (h as usize) * 3;
                let rgba_len = (w as usize) * (h as usize) * 4;
                let mut rgb = vec![0u8; rgb_len];
                let mut frame_no = start_frame;

                loop {
                    // Wait via Condvar when ring buffer is full (zero CPU polling!).
                    let mut rgba = {
                        let mut st = r_bg.0.lock().unwrap_or_else(|e| e.into_inner());
                        while !st.stopped
                            && !s_bg.load(Ordering::Relaxed)
                            && st.queue.len() >= RING_CAPACITY
                        {
                            st = r_bg.1.wait(st).unwrap_or_else(|e| e.into_inner());
                        }
                        if st.stopped || s_bg.load(Ordering::Relaxed) {
                            break;
                        }
                        let mut b = st.free.pop_front().unwrap_or_else(|| vec![255u8; rgba_len]);
                        if b.len() != rgba_len {
                            b.resize(rgba_len, 255);
                        }
                        b
                    };

                    if !read_exact_rgb(&mut stdout, &mut rgb) {
                        break;
                    }

                    for (dst, src) in rgba
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(rgb.as_chunks::<3>().0)
                    {
                        dst[0] = src[0];
                        dst[1] = src[1];
                        dst[2] = src[2];
                        dst[3] = 255;
                    }

                    if let Ok(mut st) = r_bg.0.lock() {
                        st.queue.push_back((frame_no, rgba));
                        r_bg.1.notify_one();
                    }
                    frame_no += 1;
                }

                if let Ok(mut slot) = j_bg.lock()
                    && let Some(j) = slot.take()
                {
                    j.terminate();
                }
                let _ = child.wait();
                if let Ok(mut st) = r_bg.0.lock() {
                    st.ended = true;
                    r_bg.1.notify_all();
                }
            })
            .ok();

        Self {
            ring,
            stop_flag,
            job_slot,
            join,
        }
    }

    /// Pops the newest ready frame (dropping stale queued frames when UI fell behind),
    /// returning replaced buffers to the recycle pool.
    pub(crate) fn pop_latest_frame(&self, recycle: Option<Vec<u8>>) -> Option<(u64, Vec<u8>)> {
        let mut st = self.ring.0.lock().ok()?;
        if let Some(old) = recycle
            && st.free.len() < RING_CAPACITY + 2
        {
            st.free.push_back(old);
        }
        let mut latest = st.queue.pop_front()?;
        while let Some(newer) = st.queue.pop_front() {
            if st.free.len() < RING_CAPACITY + 2 {
                st.free.push_back(latest.1);
            }
            latest = newer;
        }
        self.ring.1.notify_one();
        Some(latest)
    }

    pub(crate) fn is_ended(&self) -> bool {
        self.ring.0.lock().map(|st| st.ended).unwrap_or(true)
    }

    pub(crate) fn signal_terminate(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Ok(mut st) = self.ring.0.lock() {
            st.stopped = true;
            self.ring.1.notify_all();
        }
        if let Ok(mut slot) = self.job_slot.lock()
            && let Some(j) = slot.take()
        {
            j.terminate();
        }
    }

    pub(crate) fn stop_blocking(&mut self) {
        self.signal_terminate();
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }

    /// Non-blocking stop for responsive timeline scrubbing (terminates Job Object immediately,
    /// joins handle on a short-lived cleanup thread).
    pub(crate) fn stop_async(mut self) {
        self.signal_terminate();
        if let Some(j) = self.join.take() {
            let _ = thread::Builder::new()
                .name("duotone-vid-reap".into())
                .spawn(move || {
                    let _ = j.join();
                });
        }
    }
}

impl Drop for VideoStreamHandle {
    fn drop(&mut self) {
        if self.join.is_some() {
            self.stop_blocking();
        }
    }
}

fn read_exact_rgb(reader: &mut impl Read, buf: &mut [u8]) -> bool {
    let mut filled = 0usize;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => return false,
            Ok(n) => filled += n,
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return false,
        }
    }
    true
}

/// Unified playback controller for Image / Animated GIF / Video.
pub(crate) struct MediaState {
    pub path: PathBuf,
    pub kind: MediaKind,
    /// Preview/decoded dimensions (`<= 1280px` wide for live video preview).
    pub width: u32,
    pub height: u32,
    /// True source media dimensions (shown in UI badge & used for `recommended_scale`).
    pub native_width: u32,
    pub native_height: u32,
    /// `Arc`-wrapped current RGBA frame so preview worker borrows zero-copy!
    pub orig_rgba: Arc<Vec<u8>>,
    pub media_gen: u64,
    pub playing: bool,
    pub looping: bool,
    pub current_frame: u64,
    pub total_frames: u64,
    pub fps: f64,
    pub duration_secs: f64,
    pub live_fps: f64,
    // GIF state
    pub gif: Option<GifAnimation>,
    last_tick: Instant,
    accum_ms: f64,
    // Video state
    ffmpeg: Option<FfmpegTools>,
    video_info: Option<VideoInfo>,
    video_stream: Option<VideoStreamHandle>,
    pub decode_w: u32,
    pub decode_h: u32,
}

impl MediaState {
    pub(crate) fn from_image(
        path: PathBuf,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        media_gen: u64,
    ) -> Self {
        Self {
            path,
            kind: MediaKind::Image,
            width,
            height,
            native_width: width,
            native_height: height,
            orig_rgba: Arc::new(rgba),
            media_gen,
            playing: false,
            looping: true,
            current_frame: 0,
            total_frames: 1,
            fps: 0.0,
            duration_secs: 0.0,
            live_fps: 0.0,
            gif: None,
            last_tick: Instant::now(),
            accum_ms: 0.0,
            ffmpeg: None,
            video_info: None,
            video_stream: None,
            decode_w: width,
            decode_h: height,
        }
    }

    pub(crate) fn from_gif(path: PathBuf, anim: GifAnimation, media_gen: u64) -> Self {
        let total = anim.frames.len() as u64;
        let dur_ms: u64 = anim.frames.iter().map(|f| f.delay_ms as u64).sum();
        let fps = if dur_ms > 0 {
            total as f64 / (dur_ms as f64 / 1000.0)
        } else {
            10.0
        };
        let first = anim.frames[0].rgba.clone();
        let aw = anim.width;
        let ah = anim.height;
        Self {
            path,
            kind: MediaKind::Gif,
            width: aw,
            height: ah,
            native_width: aw,
            native_height: ah,
            orig_rgba: Arc::new(first),
            media_gen,
            playing: total > 1,
            looping: true,
            current_frame: 0,
            total_frames: total,
            fps,
            duration_secs: dur_ms as f64 / 1000.0,
            live_fps: fps,
            gif: Some(anim),
            last_tick: Instant::now(),
            accum_ms: 0.0,
            ffmpeg: None,
            video_info: None,
            video_stream: None,
            decode_w: aw,
            decode_h: ah,
        }
    }

    pub(crate) fn from_video(path: &Path, media_gen: u64) -> Result<Self, String> {
        let tools = discover_ffmpeg().ok_or_else(|| {
            "Optional ffmpeg.exe/ffprobe.exe not found locally for video preview.".to_string()
        })?;
        let info = probe_video(&tools, path)?;
        let (dw, dh) = if info.width > 1280 {
            let s = 1280.0 / info.width as f64;
            (1280, ((info.height as f64 * s).round() as u32).max(2))
        } else {
            (info.width, info.height)
        };
        let handle = VideoStreamHandle::start(tools.clone(), path.to_path_buf(), dw, dh, 0.0, 0);
        // Wait briefly for initial frame via Condvar so canvas isn't blank on open.
        let mut first_rgba = vec![20u8; (dw as usize) * (dh as usize) * 4];
        {
            let (lock, cv) = &*handle.ring;
            let deadline = Instant::now() + Duration::from_millis(600);
            if let Ok(mut st) = lock.lock() {
                while st.queue.is_empty() && !st.ended {
                    let now = Instant::now();
                    if now >= deadline {
                        break;
                    }
                    let (next, _) = cv
                        .wait_timeout(st, deadline - now)
                        .unwrap_or_else(|e| e.into_inner());
                    st = next;
                }
                if let Some((_, f)) = st.queue.pop_front() {
                    first_rgba = f;
                    cv.notify_one();
                }
            }
        }

        let total = info.frame_count.unwrap_or(1);
        Ok(Self {
            path: path.to_path_buf(),
            kind: MediaKind::Video,
            width: dw,
            height: dh,
            native_width: info.width,
            native_height: info.height,
            orig_rgba: Arc::new(first_rgba),
            media_gen,
            playing: true,
            looping: true,
            current_frame: 0,
            total_frames: total,
            fps: info.fps,
            duration_secs: info.duration_secs,
            live_fps: info.fps,
            gif: None,
            last_tick: Instant::now(),
            accum_ms: 0.0,
            ffmpeg: Some(tools),
            video_info: Some(info),
            video_stream: Some(handle),
            decode_w: dw,
            decode_h: dh,
        })
    }

    pub(crate) fn is_animated(&self) -> bool {
        matches!(self.kind, MediaKind::Gif | MediaKind::Video) && self.total_frames > 1
    }

    pub(crate) fn toggle_play(&mut self) {
        if !self.is_animated() {
            return;
        }
        self.playing = !self.playing;
        self.last_tick = Instant::now();
        self.accum_ms = 0.0;
    }

    pub(crate) fn seek_fraction(&mut self, frac: f32) {
        let f = frac.clamp(0.0, 1.0) as f64;
        match self.kind {
            MediaKind::Gif => {
                if let Some(ref anim) = self.gif {
                    let idx = ((f * (anim.frames.len().saturating_sub(1)) as f64).round() as usize)
                        .min(anim.frames.len() - 1);
                    self.current_frame = idx as u64;
                    let mut buf = Arc::try_unwrap(std::mem::replace(
                        &mut self.orig_rgba,
                        Arc::new(Vec::new()),
                    ))
                    .unwrap_or_else(|a| (*a).clone());
                    if buf.len() != anim.frames[idx].rgba.len() {
                        buf = anim.frames[idx].rgba.clone();
                    } else {
                        buf.copy_from_slice(&anim.frames[idx].rgba);
                    }
                    self.orig_rgba = Arc::new(buf);
                    self.accum_ms = 0.0;
                    self.last_tick = Instant::now();
                }
            }
            MediaKind::Video => {
                if let (Some(tools), Some(info)) = (self.ffmpeg.clone(), self.video_info.clone()) {
                    // Non-blocking teardown so scrubber dragging never freezes the UI thread!
                    if let Some(vs) = self.video_stream.take() {
                        vs.stop_async();
                    }
                    let ss = f * info.duration_secs;
                    let start_frame = (ss * info.fps).round() as u64;
                    let handle = VideoStreamHandle::start(
                        tools,
                        self.path.clone(),
                        self.decode_w,
                        self.decode_h,
                        ss,
                        start_frame,
                    );
                    self.current_frame = start_frame;
                    self.video_stream = Some(handle);
                    self.last_tick = Instant::now();
                    self.accum_ms = 0.0;
                }
            }
            MediaKind::Image => {}
        }
    }

    /// Advances playback clock; returns `true` when `orig_rgba` updated with a new frame.
    pub(crate) fn tick(&mut self) -> bool {
        if !self.playing || !self.is_animated() {
            self.last_tick = Instant::now();
            return false;
        }
        let now = Instant::now();
        let dt_ms = now.duration_since(self.last_tick).as_secs_f64() * 1000.0;
        self.last_tick = now;

        match self.kind {
            MediaKind::Gif => {
                let Some(ref anim) = self.gif else {
                    return false;
                };
                // Preserve valid 10 ms (1 cs) delays!
                let cur_delay = anim.frames[self.current_frame as usize].delay_ms.max(10) as f64;
                self.accum_ms += dt_ms;
                if self.accum_ms >= cur_delay {
                    self.accum_ms = (self.accum_ms - cur_delay).min(cur_delay);
                    let mut next = self.current_frame + 1;
                    if next >= self.total_frames {
                        if self.looping {
                            next = 0;
                        } else {
                            self.playing = false;
                            return false;
                        }
                    }
                    self.current_frame = next;
                    self.orig_rgba = Arc::new(anim.frames[next as usize].rgba.clone());
                    self.live_fps = 1000.0 / dt_ms.max(1.0);
                    return true;
                }
                false
            }
            MediaKind::Video => {
                let frame_ms = 1000.0 / self.fps.max(1.0);
                self.accum_ms += dt_ms;
                if self.accum_ms < frame_ms * 0.9 {
                    return false;
                }
                let mut updated = false;
                if let Some(ref vs) = self.video_stream {
                    let old_buf = Arc::try_unwrap(self.orig_rgba.clone()).ok();
                    if let Some((fno, rgba)) = vs.pop_latest_frame(old_buf) {
                        self.current_frame = fno;
                        self.orig_rgba = Arc::new(rgba);
                        self.accum_ms = 0.0;
                        self.live_fps = 1000.0 / dt_ms.max(1.0);
                        updated = true;
                    } else if vs.is_ended() {
                        if self.looping {
                            self.seek_fraction(0.0);
                        } else {
                            self.playing = false;
                        }
                    }
                }
                updated
            }
            MediaKind::Image => false,
        }
    }

    pub(crate) fn progress_fraction(&self) -> f32 {
        if self.total_frames <= 1 {
            return 0.0;
        }
        (self.current_frame as f32 / (self.total_frames - 1) as f32).clamp(0.0, 1.0)
    }

    pub(crate) fn timecode_text(&self) -> String {
        let secs = if self.fps > 0.1 {
            self.current_frame as f64 / self.fps
        } else {
            0.0
        };
        let dur = self.duration_secs;
        format!(
            "{}:{:04.1} / {}:{:04.1}  ·  F{}/{}  ·  {:.0} fps",
            (secs / 60.0) as u32,
            secs % 60.0,
            (dur / 60.0) as u32,
            dur % 60.0,
            self.current_frame + 1,
            self.total_frames,
            self.fps
        )
    }
}

impl Drop for MediaState {
    fn drop(&mut self) {
        if let Some(mut vs) = self.video_stream.take() {
            vs.stop_blocking();
        }
    }
}
