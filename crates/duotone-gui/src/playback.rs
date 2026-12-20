//! Real-time Animated GIF & streaming Video playback engine with bounded ring buffer,
//! monotonic clock pacing, stale-frame drop, and instant Win32 Job Object teardown.

use duotone_core::gif_codec::GifAnimation;
use duotone_core::media::MediaKind;
use duotone_core::win_job::{
    FfmpegTools, JobObject, VideoInfo, discover_ffmpeg, probe_video, spawn_video_decoder,
};
use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const RING_CAPACITY: usize = 6;

type FrameQueue = Arc<Mutex<VecDeque<(u64, Vec<u8>)>>>;

pub(crate) struct VideoStreamHandle {
    queue: FrameQueue,
    stop_flag: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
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
        let queue = Arc::new(Mutex::new(VecDeque::with_capacity(RING_CAPACITY)));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let ended = Arc::new(AtomicBool::new(false));

        let q_bg = Arc::clone(&queue);
        let s_bg = Arc::clone(&stop_flag);
        let e_bg = Arc::clone(&ended);

        let join = thread::spawn(move || {
            let Ok((mut child, job)) =
                spawn_video_decoder(&tools, &path, w, h, Some(start_secs), None)
            else {
                e_bg.store(true, Ordering::Release);
                return;
            };
            let Some(mut stdout) = child.stdout.take() else {
                e_bg.store(true, Ordering::Release);
                return;
            };

            let rgb_len = (w as usize) * (h as usize) * 3;
            let mut rgb = vec![0u8; rgb_len];
            let mut frame_no = start_frame;

            loop {
                if s_bg.load(Ordering::Relaxed) {
                    if let Some(ref j) = job {
                        j.terminate();
                    }
                    break;
                }

                // Backpressure: keep bounded ring buffer strictly <= 6 frames.
                {
                    let len = q_bg.lock().map(|q| q.len()).unwrap_or(0);
                    if len >= RING_CAPACITY {
                        thread::sleep(Duration::from_millis(6));
                        continue;
                    }
                }

                if !read_exact_rgb(&mut stdout, &mut rgb) {
                    break;
                }

                let mut rgba = vec![255u8; (w as usize) * (h as usize) * 4];
                for (i, c) in rgb.as_chunks::<3>().0.iter().enumerate() {
                    let p = i * 4;
                    rgba[p] = c[0];
                    rgba[p + 1] = c[1];
                    rgba[p + 2] = c[2];
                }
                if let Ok(mut q) = q_bg.lock() {
                    q.push_back((frame_no, rgba));
                }
                frame_no += 1;
            }

            if let Some(ref j) = job {
                terminate_job(j);
            }
            let _ = child.wait();
            e_bg.store(true, Ordering::Release);
        });

        Self {
            queue,
            stop_flag,
            ended,
            join: Some(join),
        }
    }

    pub(crate) fn pop_frame(&self) -> Option<(u64, Vec<u8>)> {
        self.queue.lock().ok()?.pop_front()
    }

    pub(crate) fn is_ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    pub(crate) fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for VideoStreamHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

fn terminate_job(j: &JobObject) {
    j.terminate();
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
    pub width: u32,
    pub height: u32,
    pub orig_rgba: Vec<u8>,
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
    pub(crate) fn from_image(path: PathBuf, width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Self {
            path,
            kind: MediaKind::Image,
            width,
            height,
            orig_rgba: rgba,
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

    pub(crate) fn from_gif(path: PathBuf, anim: GifAnimation) -> Self {
        let total = anim.frames.len() as u64;
        let dur_ms: u64 = anim.frames.iter().map(|f| f.delay_ms as u64).sum();
        let fps = if dur_ms > 0 {
            total as f64 / (dur_ms as f64 / 1000.0)
        } else {
            10.0
        };
        let first = anim.frames[0].rgba.clone();
        Self {
            path,
            kind: MediaKind::Gif,
            width: anim.width,
            height: anim.height,
            orig_rgba: first,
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
            decode_w: 0,
            decode_h: 0,
        }
    }

    pub(crate) fn from_video(path: &Path) -> Result<Self, String> {
        let tools = discover_ffmpeg().ok_or_else(|| {
            "Optional ffmpeg.exe/ffprobe.exe not found locally for video preview.".to_string()
        })?;
        let info = probe_video(&tools, path)?;
        // Cap live preview decode width at 1280 for silky 60fps UI responsiveness (export uses full native resolution).
        let (dw, dh) = if info.width > 1280 {
            let s = 1280.0 / info.width as f64;
            (1280, ((info.height as f64 * s).round() as u32).max(2))
        } else {
            (info.width, info.height)
        };
        let handle = VideoStreamHandle::start(tools.clone(), path.to_path_buf(), dw, dh, 0.0, 0);
        // Wait briefly for initial frame so canvas isn't blank on open.
        let mut first_rgba = vec![20u8; (dw as usize) * (dh as usize) * 4];
        for _ in 0..120 {
            if let Some((_, f)) = handle.pop_frame() {
                first_rgba = f;
                break;
            }
            if handle.is_ended() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }

        let total = info.frame_count.unwrap_or(1);
        Ok(Self {
            path: path.to_path_buf(),
            kind: MediaKind::Video,
            width: dw,
            height: dh,
            orig_rgba: first_rgba,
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
                    self.orig_rgba.copy_from_slice(&anim.frames[idx].rgba);
                    self.accum_ms = 0.0;
                    self.last_tick = Instant::now();
                }
            }
            MediaKind::Video => {
                if let (Some(tools), Some(info)) = (self.ffmpeg.clone(), self.video_info.clone()) {
                    if let Some(mut vs) = self.video_stream.take() {
                        vs.stop();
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
                let cur_delay = anim.frames[self.current_frame as usize].delay_ms.max(20) as f64;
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
                    self.orig_rgba
                        .copy_from_slice(&anim.frames[next as usize].rgba);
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
                    if let Some((fno, rgba)) = vs.pop_frame() {
                        self.current_frame = fno;
                        self.orig_rgba = rgba;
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
            vs.stop();
        }
    }
}
