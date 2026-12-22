use crate::config::{AlphaMode, ColorMode, DitherConfig, OutputFormat, VideoQuality};
use crate::dither::{DitherOutput, DitherScratch, dither_image, dither_rgba_frame};
use crate::gif_codec::{
    GifAnimation, decode_gif, encode_gif, quantize_rgb_palette_exact, write_gif_file,
};
use crate::png_codec::{encode_indexed_png, encode_rgba_auto_png, write_png_file};
use crate::win_job::{discover_ffmpeg, export_video, probe_video};
use crate::win_wic::decode_image_wic;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

/// High-level media category detected from extension & magic bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Gif,
    Video,
}

/// Loaded RGBA8 image frame.
#[derive(Clone, Debug)]
pub struct ImageFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Live progress update emitted during export.
#[derive(Clone, Debug)]
pub struct ProgressUpdate {
    pub done: u64,
    pub total: Option<u64>,
    pub fps: f64,
}

/// Summary returned after rendering an input file.
#[derive(Clone, Debug)]
pub struct RenderSummary {
    pub input: PathBuf,
    pub output: PathBuf,
    pub kind: MediaKind,
    pub in_width: u32,
    pub in_height: u32,
    pub out_width: u32,
    pub out_height: u32,
    pub frames: u64,
    pub elapsed_ms: f64,
    pub redirected_from_lossy: bool,
    pub notice: Option<String>,
}

/// Detects whether a file is an Image, Animated GIF, or Video.
pub fn detect_media_kind(path: &Path) -> MediaKind {
    // Check magic bytes first for GIF.
    if let Ok(mut f) = fs::File::open(path) {
        use std::io::Read;
        let mut head = [0u8; 6];
        if f.read_exact(&mut head).is_ok() && (&head == b"GIF89a" || &head == b"GIF87a") {
            return MediaKind::Gif;
        }
    }

    let ext = path
        .extension()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "gif" => MediaKind::Gif,
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv" | "m4v" | "ts" | "mts" | "mpg"
        | "mpeg" | "3gp" => MediaKind::Video,
        _ => MediaKind::Image,
    }
}

/// Loads any supported still image (PNG, JPEG, BMP, TIFF, WebP) via Windows WIC.
pub fn load_image(path: &Path) -> Result<ImageFrame, String> {
    let (width, height, rgba) = decode_image_wic(path)?;
    Ok(ImageFrame {
        width,
        height,
        rgba,
    })
}

/// Loads an animated GIF using our pure-Rust GIF89a decoder.
pub fn load_gif(path: &Path) -> Result<GifAnimation, String> {
    let bytes =
        fs::read(path).map_err(|e| format!("Failed reading GIF '{}': {e}", path.display()))?;
    decode_gif(&bytes)
}

/// Resolves output path & whether a lossy `.jpg`/`.jpeg` extension was redirected to `.png`.
pub fn resolve_output_path(
    input: &Path,
    explicit_output: Option<&Path>,
    kind: MediaKind,
    cfg: &DitherConfig,
) -> (PathBuf, bool) {
    if let Some(out) = explicit_output {
        let ext = out
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(cfg.output_format, OutputFormat::Match) && (ext == "jpg" || ext == "jpeg") {
            return (out.with_extension("png"), true);
        }
        return (out.to_path_buf(), false);
    }

    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "duotone".into());
    let dir = input.parent().unwrap_or_else(|| Path::new("."));
    let in_ext = input
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let (ext, redirected) = match kind {
        MediaKind::Image => match cfg.output_format {
            OutputFormat::Gif => ("gif", false),
            OutputFormat::Match => {
                if in_ext == "jpg" || in_ext == "jpeg" {
                    ("png", true)
                } else {
                    ("png", false)
                }
            }
            OutputFormat::Auto | OutputFormat::Png => ("png", false),
        },
        MediaKind::Gif => match cfg.output_format {
            OutputFormat::Png => ("png", false),
            OutputFormat::Auto | OutputFormat::Match | OutputFormat::Gif => ("gif", false),
        },
        MediaKind::Video => (cfg.video_quality.extension(), false),
    };

    let candidate = dir.join(format!("{stem}_duotone.{ext}"));
    (candidate, redirected)
}

/// Encodes a `DitherOutput` as lossless PNG (1/2/4/8-bit `PLTE` when indexed, else 24/32-bit).
pub fn encode_dither_output_png(out: &DitherOutput) -> Result<Vec<u8>, String> {
    if let (Some(pal), Some(idx)) = (&out.palette, &out.indices)
        && !out.has_alpha
    {
        return encode_indexed_png(out.width, out.height, pal, idx);
    }
    encode_rgba_auto_png(out.width, out.height, &out.rgba, out.has_alpha)
}

/// Renders an input file (Image, Animated GIF, or Video) cleanly to disk.
pub fn render_file(
    input: &Path,
    explicit_output: Option<&Path>,
    cfg: &DitherConfig,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(ProgressUpdate),
) -> Result<RenderSummary, String> {
    let start = Instant::now();
    let kind = detect_media_kind(input);
    let cfg = cfg.sanitized();
    let (output, redirected) = resolve_output_path(input, explicit_output, kind, &cfg);
    let notice = if redirected {
        Some(
            "Redirected lossy .jpg/.jpeg output to lossless .png to preserve crisp dither dots."
                .into(),
        )
    } else {
        None
    };

    match kind {
        MediaKind::Image => {
            let img = load_image(input)?;
            let mut scratch = DitherScratch::new();
            let out = dither_image(&img.rgba, img.width, img.height, &cfg, 0, &mut scratch);
            if matches!(cfg.output_format, OutputFormat::Gif)
                || output
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("gif"))
            {
                let (pal, idx) = if let (Some(p), Some(i)) = (out.palette, out.indices) {
                    (p, i)
                } else {
                    quantize_rgb_palette_exact(&out.rgba, 256)
                };
                let gif = encode_gif(out.width as u16, out.height as u16, &pal, 0, &[(&idx, 10)])?;
                write_gif_file(&output, &gif)?;
            } else {
                let png = encode_dither_output_png(&out)?;
                write_png_file(&output, &png)?;
            }
            let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
            on_progress(ProgressUpdate {
                done: 1,
                total: Some(1),
                fps: 1000.0 / elapsed_ms.max(0.01),
            });
            Ok(RenderSummary {
                input: input.to_path_buf(),
                output,
                kind,
                in_width: img.width,
                in_height: img.height,
                out_width: out.width,
                out_height: out.height,
                frames: 1,
                elapsed_ms,
                redirected_from_lossy: redirected,
                notice,
            })
        }
        MediaKind::Gif => {
            let anim = load_gif(input)?;
            let mut scratch = DitherScratch::new();
            let (out_w, out_h) = cfg.output_sizing.resolve(anim.width, anim.height);
            let want_png = matches!(cfg.output_format, OutputFormat::Png)
                || output
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("png"));

            if want_png {
                let first = &anim.frames[0];
                let out = dither_image(&first.rgba, anim.width, anim.height, &cfg, 0, &mut scratch);
                let png = encode_dither_output_png(&out)?;
                write_png_file(&output, &png)?;
                let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
                on_progress(ProgressUpdate {
                    done: 1,
                    total: Some(1),
                    fps: 1000.0 / elapsed_ms.max(0.01),
                });
                return Ok(RenderSummary {
                    input: input.to_path_buf(),
                    output,
                    kind,
                    in_width: anim.width,
                    in_height: anim.height,
                    out_width: out_w,
                    out_height: out_h,
                    frames: 1,
                    elapsed_ms,
                    redirected_from_lossy: redirected,
                    notice,
                });
            }

            if out_w > 65_535 || out_h > 65_535 {
                return Err("GIF output dimensions exceed 65535px".into());
            }

            let mut out_rgba = vec![255u8; (out_w as usize) * (out_h as usize) * 4];
            let mut gif_pal = match &cfg.color_mode {
                ColorMode::Duotone { ink, paper } => vec![*ink, *paper],
                // BUG-CORE-01 fix: preserve exact user-ordered palette stops.
                ColorMode::Palette { colors } => colors.clone(),
                // BUG-CORE-02 fix: single deterministic global RGB palette across ALL frames!
                ColorMode::RgbChannels { levels, .. } => {
                    crate::gif_codec::build_rgb_global_palette(*levels)
                }
            };

            let mut frame_data: Vec<(Vec<u8>, u16)> = Vec::with_capacity(anim.frames.len());
            let total = anim.frames.len() as u64;
            let cfg_gif = DitherConfig {
                alpha_mode: AlphaMode::FlattenToPaper,
                ..cfg.clone()
            };

            for (fi, frame) in anim.frames.iter().enumerate() {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err("Cancelled".into());
                }
                let (pal_opt, idx_opt) = dither_rgba_frame(
                    &frame.rgba,
                    anim.width,
                    anim.height,
                    &cfg_gif,
                    fi as u64,
                    &mut scratch,
                    &mut out_rgba,
                    out_w,
                    out_h,
                );
                let idx = if let Some(i) = idx_opt {
                    if gif_pal.is_empty()
                        && let Some(p) = pal_opt
                    {
                        gif_pal = p;
                    }
                    i
                } else if let ColorMode::RgbChannels { levels, .. } = cfg_gif.color_mode {
                    crate::gif_codec::map_rgba_to_rgb_global_palette(&out_rgba, levels)
                } else {
                    let (p, i) = quantize_rgb_palette_exact(&out_rgba, 256);
                    if gif_pal.is_empty() {
                        gif_pal = p;
                    }
                    i
                };
                // BUG-CORE-06 fix: preserve valid 10 ms (1 cs) delays (decode_gif already clamps 0 ms -> 20 ms).
                let delay_cs = ((frame.delay_ms.max(10) + 5) / 10).clamp(1, 65_535) as u16;
                frame_data.push((idx, delay_cs));
                let elapsed = start.elapsed().as_secs_f64().max(1e-4);
                on_progress(ProgressUpdate {
                    done: (fi + 1) as u64,
                    total: Some(total),
                    fps: (fi + 1) as f64 / elapsed,
                });
            }

            let refs: Vec<(&[u8], u16)> =
                frame_data.iter().map(|(i, d)| (i.as_slice(), *d)).collect();
            let gif_bytes =
                encode_gif(out_w as u16, out_h as u16, &gif_pal, anim.loop_count, &refs)?;
            write_gif_file(&output, &gif_bytes)?;

            let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
            Ok(RenderSummary {
                input: input.to_path_buf(),
                output,
                kind,
                in_width: anim.width,
                in_height: anim.height,
                out_width: out_w,
                out_height: out_h,
                frames: total,
                elapsed_ms,
                redirected_from_lossy: redirected,
                notice,
            })
        }
        MediaKind::Video => {
            let tools = discover_ffmpeg().ok_or_else(|| {
                "Optional ffmpeg.exe / ffprobe.exe not found locally. Images and GIFs work natively; place ffmpeg.exe + ffprobe.exe next to the executable or on PATH to process video.".to_string()
            })?;
            let (frames, info) =
                export_video(&tools, input, &output, &cfg, cancel, |done, total, fps| {
                    on_progress(ProgressUpdate { done, total, fps });
                })?;
            let (out_w, out_h) = cfg.output_sizing.resolve(info.width, info.height);
            let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
            Ok(RenderSummary {
                input: input.to_path_buf(),
                output,
                kind,
                in_width: info.width,
                in_height: info.height,
                out_width: out_w,
                out_height: out_h,
                frames,
                elapsed_ms,
                redirected_from_lossy: redirected,
                notice,
            })
        }
    }
}

/// Convenience helper for probing video metadata if local FFmpeg exists.
pub fn try_probe_video(path: &Path) -> Result<crate::win_job::VideoInfo, String> {
    let tools = discover_ffmpeg()
        .ok_or_else(|| "ffmpeg.exe / ffprobe.exe not found locally".to_string())?;
    probe_video(&tools, path)
}

/// Convenience helper returning true if `VideoQuality` is a GIF output.
pub const fn is_gif_video_quality(q: VideoQuality) -> bool {
    matches!(q, VideoQuality::Gif { .. })
}
