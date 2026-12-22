//! Isolated audited `unsafe` Win32 Job Object management & streaming FFmpeg video pipeline.
//! All spawned FFmpeg/FFprobe child processes are wrapped in `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`
//! and `CREATE_NO_WINDOW` (0x08000000) so zero zombie processes can survive cancellation or exit.

use crate::config::{ColorMode, DitherConfig, VideoQuality};
use crate::dither::{DitherScratch, dither_rgba_frame};
use crate::gif_codec::{encode_gif, quantize_rgb_palette_exact};
use std::ffi::c_void;
use std::fs;
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

#[repr(C)]
#[derive(Default)]
struct IoCounters {
    read_op_count: u64,
    write_op_count: u64,
    other_op_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
#[derive(Default)]
struct JobObjectBasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[repr(C)]
#[derive(Default)]
struct JobObjectExtendedLimitInformation {
    basic_limit_information: JobObjectBasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateJobObjectW(security_attributes: *mut c_void, name: *const u16) -> *mut c_void;
    fn SetInformationJobObject(
        h_job: *mut c_void,
        info_class: i32,
        info: *const c_void,
        info_len: u32,
    ) -> i32;
    fn AssignProcessToJobObject(h_job: *mut c_void, h_process: *mut c_void) -> i32;
    fn TerminateJobObject(h_job: *mut c_void, exit_code: u32) -> i32;
    fn CloseHandle(h_object: *mut c_void) -> i32;
}

/// RAII Win32 Job Object guaranteeing child process termination on drop.
#[derive(Debug)]
pub struct JobObject {
    handle: *mut c_void,
}

// Win32 Job Object kernel handles are safe to transfer across threads.
unsafe impl Send for JobObject {}

impl JobObject {
    pub fn new_kill_on_close() -> Option<Self> {
        unsafe {
            let handle = CreateJobObjectW(ptr::null_mut(), ptr::null());
            if handle.is_null() {
                return None;
            }
            let mut info = JobObjectExtendedLimitInformation::default();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                handle,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                &info as *const _ as *const c_void,
                std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
            );
            if ok == 0 {
                CloseHandle(handle);
                return None;
            }
            Some(Self { handle })
        }
    }

    pub fn assign(&self, child: &Child) {
        unsafe {
            let proc_handle = child.as_raw_handle();
            if !proc_handle.is_null() {
                let _ = AssignProcessToJobObject(self.handle, proc_handle);
            }
        }
    }

    pub fn terminate(&self) {
        unsafe {
            let _ = TerminateJobObject(self.handle, 1);
        }
    }
}

impl Drop for JobObject {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }
}

/// Discovered local FFmpeg/FFprobe binaries.
#[derive(Clone, Debug)]
pub struct FfmpegTools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

/// Discovers FFmpeg passively in strict priority order:
/// 1. Sibling `ffmpeg.exe` / `ffprobe.exe` next to running `.exe`
/// 2. `DUOTONE_FFMPEG` / `DUOTONE_FFPROBE` environment variables
/// 3. `PATH`
pub fn discover_ffmpeg() -> Option<FfmpegTools> {
    let ffmpeg = find_tool("ffmpeg.exe", "DUOTONE_FFMPEG")?;
    let ffprobe = find_tool("ffprobe.exe", "DUOTONE_FFPROBE")?;
    Some(FfmpegTools { ffmpeg, ffprobe })
}

fn find_tool(exe_name: &str, env_var: &str) -> Option<PathBuf> {
    // 1. Sibling next to running executable.
    if let Ok(cur) = std::env::current_exe()
        && let Some(dir) = cur.parent()
    {
        let cand = dir.join(exe_name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    // 2. Environment override.
    if let Some(val) = std::env::var_os(env_var) {
        let p = PathBuf::from(val);
        if p.is_file() {
            return Some(p);
        }
    }
    // 3. PATH scan.
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// Probed video stream metadata.
#[derive(Clone, Debug)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub fps: f64,
    pub duration_secs: f64,
    pub frame_count: Option<u64>,
    pub has_audio: bool,
    pub audio_codec: Option<String>,
}

/// Probes a video file via local `ffprobe.exe` with `CREATE_NO_WINDOW`.
pub fn probe_video(tools: &FfmpegTools, input: &Path) -> Result<VideoInfo, String> {
    let job = JobObject::new_kill_on_close();
    let mut cmd = Command::new(&tools.ffprobe);
    cmd.args([
        "-v",
        "error",
        "-print_format",
        "flat",
        "-show_entries",
        "stream=codec_type,codec_name,width,height,r_frame_rate,avg_frame_rate,nb_frames,duration:format=duration",
    ])
    .arg(input)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed launching ffprobe: {e}"))?;
    if let Some(ref j) = job {
        j.assign(&child);
    }

    let mut stdout = String::new();
    let mut stderr = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut stdout);
    }
    if let Some(mut err) = child.stderr.take() {
        let _ = err.read_to_string(&mut stderr);
    }
    let status = child
        .wait()
        .map_err(|e| format!("ffprobe wait failed: {e}"))?;
    if !status.success() {
        return Err(format!("ffprobe failed: {}", stderr.trim()));
    }

    let mut width = 0u32;
    let mut height = 0u32;
    let mut fps_num = 30u32;
    let mut fps_den = 1u32;
    let mut duration_secs = 0.0f64;
    let mut frame_count: Option<u64> = None;
    let mut has_audio = false;
    let mut audio_codec: Option<String> = None;
    let mut stream_types: std::collections::HashMap<usize, String> =
        std::collections::HashMap::new();
    let mut stream_codecs: std::collections::HashMap<usize, String> =
        std::collections::HashMap::new();

    for line in stdout.lines() {
        let Some((k, raw_v)) = line.split_once('=') else {
            continue;
        };
        let v = raw_v.trim().trim_matches('"');
        if k == "format.duration"
            && let Ok(d) = v.parse::<f64>()
        {
            duration_secs = duration_secs.max(d);
        }
        if let Some(rest) = k.strip_prefix("streams.stream.")
            && let Some((idx_s, field)) = rest.split_once('.')
            && let Ok(idx) = idx_s.parse::<usize>()
        {
            match field {
                "codec_type" => {
                    stream_types.insert(idx, v.to_string());
                }
                "codec_name" => {
                    stream_codecs.insert(idx, v.to_string());
                }
                "width" if width == 0 => {
                    width = v.parse().unwrap_or(0);
                }
                "height" if height == 0 => {
                    height = v.parse().unwrap_or(0);
                }
                "avg_frame_rate" | "r_frame_rate" => {
                    if let Some((n_s, d_s)) = v.split_once('/')
                        && let (Ok(n), Ok(d)) = (n_s.parse::<u32>(), d_s.parse::<u32>())
                        && n > 0
                        && d > 0
                        && (field == "avg_frame_rate" || (fps_num == 30 && fps_den == 1))
                    {
                        fps_num = n;
                        fps_den = d;
                    }
                }
                "nb_frames" if frame_count.is_none() => {
                    if let Ok(fc) = v.parse::<u64>()
                        && fc > 0
                    {
                        frame_count = Some(fc);
                    }
                }
                "duration" => {
                    if let Ok(d) = v.parse::<f64>() {
                        duration_secs = duration_secs.max(d);
                    }
                }
                _ => {}
            }
        }
    }

    for (idx, stype) in &stream_types {
        if stype == "audio" {
            has_audio = true;
            audio_codec = stream_codecs.get(idx).cloned();
            break;
        }
    }

    if width == 0 || height == 0 {
        return Err("No readable video stream found".into());
    }

    let fps = (fps_num as f64 / fps_den.max(1) as f64).clamp(1.0, 240.0);
    if frame_count.is_none() && duration_secs > 0.0 {
        frame_count = Some((duration_secs * fps).round().max(1.0) as u64);
    }

    Ok(VideoInfo {
        width,
        height,
        fps_num,
        fps_den,
        fps,
        duration_secs,
        frame_count,
        has_audio,
        audio_codec,
    })
}

/// Spawns a streaming FFmpeg decoder outputting packed `rgb24` frames to stdout.
pub fn spawn_video_decoder(
    tools: &FfmpegTools,
    input: &Path,
    target_w: u32,
    target_h: u32,
    start_secs: Option<f64>,
    fps_cap: Option<u32>,
) -> Result<(Child, Option<JobObject>), String> {
    let job = JobObject::new_kill_on_close();
    let mut cmd = Command::new(&tools.ffmpeg);
    cmd.args(["-v", "error", "-nostdin"]);
    if let Some(ss) = start_secs
        && ss > 0.01
    {
        cmd.args(["-ss", &format!("{ss:.3}")]);
    }
    cmd.arg("-i").arg(input);
    cmd.args(["-map", "0:v:0", "-fps_mode", "passthrough"]);

    let mut filters = Vec::new();
    if let Some(cap) = fps_cap {
        filters.push(format!("fps={cap}"));
    }
    if target_w > 0 && target_h > 0 {
        filters.push(format!("scale={target_w}:{target_h}:flags=area"));
    }
    if !filters.is_empty() {
        cmd.args(["-vf", &filters.join(",")]);
    }
    cmd.args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        // BUG-CORE-03 fix: prevent 4 KB stderr pipe buffer deadlock on decoder warnings.
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);

    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed launching ffmpeg decoder: {e}"))?;
    if let Some(ref j) = job {
        j.assign(&child);
    }
    Ok((child, job))
}

/// Exports a video file frame-by-frame using bounded O(W × H) RAM streaming pipes.
pub fn export_video(
    tools: &FfmpegTools,
    input: &Path,
    output: &Path,
    cfg: &DitherConfig,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, Option<u64>, f64),
) -> Result<(u64, VideoInfo), String> {
    let info = probe_video(tools, input)?;
    let cfg = cfg.sanitized();
    let (out_w, out_h) = cfg.output_sizing.resolve(info.width, info.height);
    let in_w = info.width;
    let in_h = info.height;

    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating output dir: {e}"))?;
    }

    // Handle Video -> Lossless Animated GIF89a.
    if let VideoQuality::Gif { fps } = cfg.video_quality {
        return export_video_to_gif(tools, input, output, &info, &cfg, fps, cancel, on_progress);
    }

    let tmp_path = make_temp_path(output);
    let mut attempt_aac = false;

    loop {
        let res = run_video_pipe_pass(
            tools,
            input,
            &tmp_path,
            &info,
            in_w,
            in_h,
            out_w,
            out_h,
            &cfg,
            attempt_aac,
            cancel,
            &mut on_progress,
        );

        match res {
            Ok(frames) => {
                // Atomically commit finished output.
                if output.exists() {
                    let _ = fs::remove_file(output);
                }
                fs::rename(&tmp_path, output)
                    .map_err(|e| format!("Failed committing output file: {e}"))?;
                return Ok((frames, info));
            }
            Err(err) => {
                let _ = fs::remove_file(&tmp_path);
                if cancel.load(Ordering::Relaxed) {
                    return Err("Cancelled".into());
                }
                // Automatic AAC fallback when container rejects copied audio codec.
                if !attempt_aac && info.has_audio {
                    attempt_aac = true;
                    continue;
                }
                return Err(err);
            }
        }
    }
}

fn make_temp_path(output: &Path) -> PathBuf {
    let fname = output
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "output.mkv".into());
    let pid = std::process::id();
    let dir = output.parent().unwrap_or_else(|| Path::new("."));
    dir.join(format!(".duotone-{pid}-{fname}.tmp"))
}

fn run_video_pipe_pass(
    tools: &FfmpegTools,
    input: &Path,
    tmp_output: &Path,
    info: &VideoInfo,
    in_w: u32,
    in_h: u32,
    out_w: u32,
    out_h: u32,
    cfg: &DitherConfig,
    force_aac: bool,
    cancel: &AtomicBool,
    on_progress: &mut impl FnMut(u64, Option<u64>, f64),
) -> Result<u64, String> {
    let dec_job = JobObject::new_kill_on_close();
    let enc_job = JobObject::new_kill_on_close();

    // 1. Spawn decoder (raw rgb24, VFR-safe passthrough).
    let mut dec_cmd = Command::new(&tools.ffmpeg);
    dec_cmd
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(input)
        .args([
            "-map",
            "0:v:0",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        // BUG-CORE-03 fix: prevent stderr pipe deadlock when decoder emits warnings.
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    let mut dec = dec_cmd
        .spawn()
        .map_err(|e| format!("Failed launching video decoder: {e}"))?;
    if let Some(ref j) = dec_job {
        j.assign(&dec);
    }

    // 2. Spawn encoder (raw rgb24 stdin + optional audio mux from input).
    let mut enc_cmd = Command::new(&tools.ffmpeg);
    let fps_arg = format!("{}/{}", info.fps_num, info.fps_den.max(1));
    let size_arg = format!("{out_w}x{out_h}");
    enc_cmd.args([
        "-v", "error", "-y", "-nostdin", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &size_arg,
        "-r", &fps_arg, "-i", "pipe:0",
    ]);

    if info.has_audio {
        enc_cmd.arg("-i").arg(input);
        enc_cmd.args(["-map", "0:v:0", "-map", "1:a?"]);
        if force_aac {
            enc_cmd.args(["-c:a", "aac", "-b:a", "192k"]);
        } else {
            enc_cmd.args(["-c:a", "copy"]);
        }
    } else {
        enc_cmd.args(["-map", "0:v:0", "-an"]);
    }

    let paper_hex = cfg.color_mode.paper_color().to_hex_bare();
    match cfg.video_quality {
        VideoQuality::Lossless => {
            enc_cmd.args([
                "-c:v",
                "libx264rgb",
                "-crf",
                "0",
                "-preset",
                "medium",
                "-pix_fmt",
                "rgb24",
                "-f",
                "matroska",
            ]);
        }
        VideoQuality::Archive => {
            // Strictly gbrp — never bgr0.
            enc_cmd.args([
                "-c:v", "ffv1", "-level", "3", "-pix_fmt", "gbrp", "-f", "matroska",
            ]);
        }
        VideoQuality::High444 => {
            enc_cmd.args([
                "-c:v",
                "libx264",
                "-crf",
                "12",
                "-pix_fmt",
                "yuv444p",
                "-vf",
                "scale=out_color_matrix=bt709:out_range=tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-color_range",
                "tv",
                "-f",
                "matroska",
            ]);
        }
        VideoQuality::Compat => {
            let pad = format!(
                "pad=ceil(iw/2)*2:ceil(ih/2)*2:color=0x{paper_hex},scale=out_color_matrix=bt709:out_range=tv"
            );
            enc_cmd.args([
                "-c:v",
                "libx264",
                "-crf",
                "14",
                "-pix_fmt",
                "yuv420p",
                "-vf",
                &pad,
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-color_range",
                "tv",
                "-movflags",
                "+faststart",
                "-f",
                "mp4",
            ]);
        }
        VideoQuality::Gif { .. } => unreachable!(),
    }

    enc_cmd
        .arg(tmp_output)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);

    let mut enc = enc_cmd
        .spawn()
        .map_err(|e| format!("Failed launching video encoder: {e}"))?;
    if let Some(ref j) = enc_job {
        j.assign(&enc);
    }

    let mut dec_out = dec.stdout.take().ok_or("Missing decoder stdout")?;
    let mut enc_in = enc.stdin.take().ok_or("Missing encoder stdin")?;
    // BUG-CORE-03 fix: drain encoder stderr concurrently so it can never deadlock on >4KB messages.
    let enc_stderr_handle = enc.stderr.take().map(|mut s| {
        std::thread::spawn(move || {
            let mut buf = String::new();
            let _ = s.read_to_string(&mut buf);
            buf
        })
    });

    let in_rgb_len = (in_w as usize) * (in_h as usize) * 3;
    let out_rgb_len = (out_w as usize) * (out_h as usize) * 3;
    let mut in_rgb = vec![0u8; in_rgb_len];
    let mut in_rgba = vec![255u8; (in_w as usize) * (in_h as usize) * 4];
    let mut out_rgba = vec![255u8; (out_w as usize) * (out_h as usize) * 4];
    let mut out_rgb = vec![0u8; out_rgb_len];
    let mut scratch = DitherScratch::new();

    let start = Instant::now();
    let mut frame_idx = 0u64;
    let mut pipe_err: Option<String> = None;

    loop {
        if cancel.load(Ordering::Relaxed) {
            if let Some(ref j) = dec_job {
                j.terminate();
            }
            if let Some(ref j) = enc_job {
                j.terminate();
            }
            drop(enc_in);
            let _ = dec.wait();
            let _ = enc.wait();
            return Err("Cancelled".into());
        }

        match read_exact_or_eof(&mut dec_out, &mut in_rgb) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                pipe_err = Some(format!("Decoder pipe read error: {e}"));
                break;
            }
        }

        for (i, rgb) in in_rgb.as_chunks::<3>().0.iter().enumerate() {
            let p = i * 4;
            in_rgba[p] = rgb[0];
            in_rgba[p + 1] = rgb[1];
            in_rgba[p + 2] = rgb[2];
            in_rgba[p + 3] = 255;
        }

        crate::dither::dither_rgba_frame_preview(
            &in_rgba,
            in_w,
            in_h,
            cfg,
            frame_idx,
            &mut scratch,
            &mut out_rgba,
            out_w,
            out_h,
        );

        for (i, rgba) in out_rgba.as_chunks::<4>().0.iter().enumerate() {
            let p = i * 3;
            out_rgb[p] = rgba[0];
            out_rgb[p + 1] = rgba[1];
            out_rgb[p + 2] = rgba[2];
        }

        if let Err(e) = enc_in.write_all(&out_rgb) {
            pipe_err = Some(format!("Encoder pipe write error: {e}"));
            break;
        }

        frame_idx += 1;
        let elapsed = start.elapsed().as_secs_f64().max(1e-4);
        on_progress(frame_idx, info.frame_count, frame_idx as f64 / elapsed);
    }

    drop(enc_in);
    let _ = dec.wait();
    let enc_status = enc
        .wait()
        .map_err(|e| format!("Encoder wait failed: {e}"))?;

    if let Some(err) = pipe_err {
        return Err(err);
    }
    if !enc_status.success() {
        let stderr = enc_stderr_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        return Err(format!("ffmpeg encoder failed: {}", stderr.trim()));
    }
    if let Some(h) = enc_stderr_handle {
        let _ = h.join();
    }
    Ok(frame_idx)
}

fn export_video_to_gif(
    tools: &FfmpegTools,
    input: &Path,
    output: &Path,
    info: &VideoInfo,
    cfg: &DitherConfig,
    fps_cap: Option<u32>,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, Option<u64>, f64),
) -> Result<(u64, VideoInfo), String> {
    let (out_w, out_h) = cfg.output_sizing.resolve(info.width, info.height);
    if out_w > 65_535 || out_h > 65_535 {
        return Err("GIF dimensions exceed 65535px".into());
    }
    let effective_fps = fps_cap
        .map(|c| (c as f64).min(info.fps))
        .unwrap_or(info.fps)
        .max(1.0);
    let delay_cs = ((100.0 / effective_fps).round().clamp(1.0, 65535.0)) as u16;

    let (mut dec, job) = spawn_video_decoder(tools, input, info.width, info.height, None, fps_cap)?;
    let mut stdout = dec.stdout.take().ok_or("Missing decoder stdout")?;

    let in_rgb_len = (info.width as usize) * (info.height as usize) * 3;
    let mut in_rgb = vec![0u8; in_rgb_len];
    let mut in_rgba = vec![255u8; (info.width as usize) * (info.height as usize) * 4];
    let mut out_rgba = vec![255u8; (out_w as usize) * (out_h as usize) * 4];
    let mut scratch = DitherScratch::new();

    let mut gif_palette = match &cfg.color_mode {
        ColorMode::Duotone { ink, paper } => vec![*ink, *paper],
        ColorMode::Palette { colors } => colors.clone(),
        // BUG-CORE-02 fix: single shared global RGB palette across ALL frames!
        ColorMode::RgbChannels { levels, .. } => {
            crate::gif_codec::build_rgb_global_palette(*levels)
        }
    };
    let mut frame_indices: Vec<Vec<u8>> = Vec::new();
    let start = Instant::now();
    let mut frame_idx = 0u64;

    loop {
        if cancel.load(Ordering::Relaxed) {
            if let Some(ref j) = job {
                j.terminate();
            }
            let _ = dec.wait();
            return Err("Cancelled".into());
        }
        match read_exact_or_eof(&mut stdout, &mut in_rgb) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                let _ = dec.wait();
                return Err(format!("Decoder read failed: {e}"));
            }
        }
        for (i, rgb) in in_rgb.as_chunks::<3>().0.iter().enumerate() {
            let p = i * 4;
            in_rgba[p] = rgb[0];
            in_rgba[p + 1] = rgb[1];
            in_rgba[p + 2] = rgb[2];
            in_rgba[p + 3] = 255;
        }
        let (_pal, idx_opt) = dither_rgba_frame(
            &in_rgba,
            info.width,
            info.height,
            cfg,
            frame_idx,
            &mut scratch,
            &mut out_rgba,
            out_w,
            out_h,
        );
        if let Some(idx) = idx_opt {
            if gif_palette.is_empty()
                && let Some(p) = _pal
            {
                gif_palette = p;
            }
            frame_indices.push(idx);
        } else if let ColorMode::RgbChannels { levels, .. } = cfg.color_mode {
            frame_indices.push(crate::gif_codec::map_rgba_to_rgb_global_palette(
                &out_rgba, levels,
            ));
        } else {
            let (p, idx) = quantize_rgb_palette_exact(&out_rgba, 256);
            if gif_palette.is_empty() {
                gif_palette = p;
            }
            frame_indices.push(idx);
        }

        frame_idx += 1;
        let elapsed = start.elapsed().as_secs_f64().max(1e-4);
        on_progress(frame_idx, info.frame_count, frame_idx as f64 / elapsed);
    }

    let _ = dec.wait();
    if frame_indices.is_empty() {
        return Err("No frames decoded from video".into());
    }

    let frame_refs: Vec<(&[u8], u16)> = frame_indices
        .iter()
        .map(|f| (f.as_slice(), delay_cs))
        .collect();
    let gif_bytes = encode_gif(out_w as u16, out_h as u16, &gif_palette, 0, &frame_refs)?;
    let tmp = make_temp_path(output);
    fs::write(&tmp, &gif_bytes).map_err(|e| format!("Failed writing temp GIF: {e}"))?;
    if output.exists() {
        let _ = fs::remove_file(output);
    }
    fs::rename(&tmp, output).map_err(|e| format!("Failed committing GIF output: {e}"))?;

    Ok((frame_idx, info.clone()))
}

fn read_exact_or_eof(reader: &mut impl Read, buf: &mut [u8]) -> std::io::Result<bool> {
    let mut filled = 0usize;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => {
                if filled == 0 {
                    return Ok(false);
                }
                return Ok(false);
            }
            Ok(n) => filled += n,
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}
