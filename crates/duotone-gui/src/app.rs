//! Main Frutiger Aero Duotone Studio UI state, layout engine, async preview worker,
//! ironclad scroll clipping, double-click slider reset, inline hex input, and smoke verification.

use crate::TIMER_ID;
use crate::playback::MediaState;
use crate::preview::{PreviewRequest, PreviewWorker};
use crate::sdf_render::{
    AeroCanvas, ButtonStyle, build_scaled_viewport_bgra, compute_split_x,
    render_aurora_backdrop_buf,
};
use crate::theme::{AeroTheme, RgbaF, ThemeKind};
use crate::win32::{
    BitBlt, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DcClipGuard,
    DibSurface, FontCache, HDC, HWND, InvalidateRect, KillTimer, ReleaseCapture, SRCCOPY,
    SendMessageW, SetCapture, SetTimer, SetWindowTextW, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, WM_LBUTTONDBLCLK, apply_dwm_chrome, choose_color_dialog, draw_text_cleartype,
    open_file_dialog, read_clipboard_text, save_file_dialog, to_wide_z,
};
use duotone_core::color::Rgb;
use duotone_core::config::{
    Algorithm, AlphaMode, BayerSize, ColorMode, DUOTONE_PRESETS, DitherConfig, GridMode,
    HalftoneSize, OutputFormat, OutputSizing, PALETTE_PRESETS, PhotoAdjustments, PixelShape,
    VideoQuality,
};
use duotone_core::media::{
    MediaKind, detect_media_kind, load_gif, load_image, render_file, resolve_output_path,
};
use duotone_core::png_codec::{encode_rgb_png, write_png_file};
use duotone_core::win_metrics::ProcessMetrics;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const SLIDER_TRACK_PAD: i32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RectI {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl RectI {
    pub(crate) const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub(crate) const fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
    pub(crate) fn intersect(self, other: Self) -> Option<Self> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = (self.x + self.w).min(other.x + other.w);
        let y1 = (self.y + self.h).min(other.y + other.h);
        if x1 > x0 && y1 > y0 {
            Some(Self::new(x0, y0, x1 - x0, y1 - y0))
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SliderId {
    Strength,
    PixelSize,
    GridWidth,
    PixelGap,
    Seed,
    RgbLevels,
    Saturation,
    Exposure,
    Brightness,
    Contrast,
    Gamma,
    Highlights,
    Shadows,
    BlackPoint,
    WhitePoint,
    Bias,
    Blur,
    Sharpen,
    MixR,
    MixG,
    MixB,
}

impl SliderId {
    fn display_name(self) -> &'static str {
        match self {
            Self::Strength => "Strength",
            Self::PixelSize => "Pixel Size",
            Self::GridWidth => "Grid Width",
            Self::PixelGap => "Pixel Gap",
            Self::Seed => "Seed",
            Self::RgbLevels => "Levels / Ch",
            Self::Saturation => "Saturation",
            Self::Exposure => "Exposure",
            Self::Brightness => "Brightness",
            Self::Contrast => "Contrast",
            Self::Gamma => "Gamma",
            Self::Highlights => "Highlights",
            Self::Shadows => "Shadows",
            Self::BlackPoint => "Black Point",
            Self::WhitePoint => "White Point",
            Self::Bias => "Threshold Bias",
            Self::Blur => "Pre-Blur",
            Self::Sharpen => "Sharpen",
            Self::MixR => "Red Mix",
            Self::MixG => "Green Mix",
            Self::MixB => "Blue Mix",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Open,
    ResetAll,
    ToggleTheme,
    ViewMode(u8),
    ZoomFit,
    Zoom1to1,
    PlayPause,
    ToggleLoop,
    Scrubber,
    ToggleSection(u8),
    ResetSection(u8),
    ColorModeTab(u8),
    DuotonePreset(usize),
    PalettePreset(usize),
    PickInk,
    PickPaper,
    EditInkHex,
    EditPaperHex,
    SwapColors,
    PickPaletteStop(usize),
    AddPaletteStop,
    RemovePaletteStop,
    ReversePalette,
    OpenAlgoPicker,
    SelectAlgo(Algorithm),
    CloseAlgoPicker,
    ModalConsume,
    BayerSize(BayerSize),
    HalftoneSize(HalftoneSize),
    ToggleSerpentine,
    ToggleAnimateNoise,
    GridModeTab(u8),
    PixelShape(PixelShape),
    ToggleChannelMix,
    ToggleLinearLight,
    ToggleInvert,
    OutputScale(u8),
    ToggleAlpha,
    VideoQuality(u8),
    OutputFormatBtn(u8),
    Export,
    CancelExport,
    ScrollbarTrack,
    Slider(SliderId),
}

#[derive(Clone, Debug)]
struct HitRegion {
    rect: RectI,
    action: Action,
}

#[derive(Clone, Debug)]
pub(crate) struct HexEditState {
    pub is_ink: bool,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SmokeOptions {
    pub open_path: Option<PathBuf>,
    pub play: bool,
    pub theme: Option<ThemeKind>,
    pub expand: Option<String>,
    pub scroll: Option<i32>,
    pub dpi_override: Option<u32>,
    pub split: Option<f32>,
    pub screenshot: Option<PathBuf>,
    pub gui_bench_out: Option<PathBuf>,
    pub verify_clip_out: Option<PathBuf>,
    pub verify_dblclick_out: Option<PathBuf>,
    pub stress: bool,
    pub stress_out: Option<PathBuf>,
    pub exit_after_ms: Option<u64>,
}

impl SmokeOptions {
    pub(crate) fn from_args(args: &[String]) -> Self {
        let mut s = Self::default();
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--smoke-open" if i + 1 < args.len() => {
                    s.open_path = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
                "--smoke-play" => s.play = true,
                "--smoke-theme" if i + 1 < args.len() => {
                    s.theme = match args[i + 1].to_ascii_lowercase().as_str() {
                        "dark" | "dark-aero" => Some(ThemeKind::DarkAero),
                        _ => Some(ThemeKind::CrystalSky),
                    };
                    i += 1;
                }
                "--smoke-expand" if i + 1 < args.len() => {
                    s.expand = Some(args[i + 1].to_ascii_lowercase());
                    i += 1;
                }
                "--smoke-scroll" if i + 1 < args.len() => {
                    s.scroll = args[i + 1].parse().ok();
                    i += 1;
                }
                "--smoke-dpi" if i + 1 < args.len() => {
                    if let Ok(scale) = args[i + 1].parse::<f32>() {
                        s.dpi_override = Some((scale.clamp(0.75, 2.5) * 96.0).round() as u32);
                    }
                    i += 1;
                }
                "--smoke-split" if i + 1 < args.len() => {
                    s.split = args[i + 1].parse::<f32>().ok().map(|v| v.clamp(0.05, 0.95));
                    i += 1;
                }
                "--smoke-screenshot" if i + 1 < args.len() => {
                    s.screenshot = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
                "--smoke-gui-bench" if i + 1 < args.len() => {
                    s.gui_bench_out = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
                "--smoke-verify-clip" if i + 1 < args.len() => {
                    s.verify_clip_out = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
                "--smoke-verify-dblclick" if i + 1 < args.len() => {
                    s.verify_dblclick_out = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
                "--smoke-stress" => s.stress = true,
                "--smoke-stress-out" if i + 1 < args.len() => {
                    s.stress = true;
                    s.stress_out = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
                "--smoke-exit-after-ms" if i + 1 < args.len() => {
                    s.exit_after_ms = args[i + 1].parse().ok();
                    i += 1;
                }
                _ => {}
            }
            i += 1;
        }
        s
    }

    pub(crate) fn any_active(&self) -> bool {
        self.screenshot.is_some()
            || self.gui_bench_out.is_some()
            || self.verify_clip_out.is_some()
            || self.verify_dblclick_out.is_some()
            || self.stress
            || self.stress_out.is_some()
            || self.exit_after_ms.is_some()
    }
}

struct ExportStatus {
    running: bool,
    frac: f32,
    message: String,
    done_error: Option<String>,
    done_path: Option<PathBuf>,
}

type LabelItem<'a> = (RectI, &'a str, Rgb, u32, u8);
type OwnedLabelItem = (RectI, String, Rgb, u32, u8);

#[derive(Clone, Copy, PartialEq, Eq)]
struct VpCacheKey {
    seq: u64,
    frame: u64,
    zoom_bits: u32,
    pan_x_bits: u32,
    pan_y_bits: u32,
    ix0: i32,
    iy0: i32,
    rw: i32,
    rh: i32,
}

pub(crate) struct StudioApp {
    pub hwnd: HWND,
    pub surface: DibSurface,
    pub fonts: FontCache,
    pub dpi: u32,
    pub theme: AeroTheme,
    pub win_w: i32,
    pub win_h: i32,

    // Cached aurora backdrop layer (rebuilt ONLY on resize or theme switch).
    backdrop_key: (i32, i32, ThemeKind),
    backdrop_buf: Vec<u8>,

    // Media & async preview worker.
    pub media: Option<MediaState>,
    media_gen_counter: u64,
    pub cfg: DitherConfig,
    preview_worker: PreviewWorker,
    pending_preview_gen: u64,
    dither_gen: u64,
    pub dither_rgba: Vec<u8>,
    pub dither_w: u32,
    pub dither_h: u32,
    pub dither_is_draft: bool,
    pub last_dither_ms: f32,
    dither_submit_count: u64,

    // Cached viewport-scaled BGRA buffers (instant <0.15ms split drags!).
    vp_orig_key: Option<VpCacheKey>,
    vp_orig_bgra: Vec<u8>,
    vp_dither_key: Option<VpCacheKey>,
    vp_dither_bgra: Vec<u8>,

    // Viewport
    pub view_mode: u8,
    pub split_pos: f32,
    pub zoom: f32,
    pub fit_mode: bool,
    pub pan_x: f32,
    pub pan_y: f32,
    pub vp_rect: RectI,

    // Accordion & scroll
    pub sec_open: [bool; 4],
    pub rail_rect: RectI,
    pub rail_scroll: i32,
    pub rail_max_scroll: i32,
    scrollbar_rect: RectI,
    scrollbar_thumb_rect: RectI,
    pub algo_picker_open: bool,

    // Interaction
    hits: Vec<HitRegion>,
    pub hover_pos: (i32, i32),
    hovered_action: Option<Action>,
    hovered_split: bool,
    tracking_leave: bool,
    active_slider: Option<(SliderId, RectI)>,
    dragging_split: bool,
    dragging_pan: bool,
    dragging_scrubber: bool,
    dragging_scrollbar: Option<(i32, i32)>, // (start_y, start_scroll)
    pan_anchor: (i32, i32, f32, f32),
    scrubber_rect: RectI,
    pub hex_edit: Option<HexEditState>,
    custom_colors: [u32; 16],

    // Timer state (BUG-GUI-03: 0% idle CPU).
    timer_active: bool,

    // Export thread
    export_cancel: Arc<AtomicBool>,
    export_status: Arc<Mutex<ExportStatus>>,
    export_join: Option<JoinHandle<()>>,
    status_toast: Option<(String, Instant)>,

    // Smoke test
    pub smoke: SmokeOptions,
    pub start_time: Instant,
    smoke_shot_taken: bool,
    smoke_stress_done: bool,
    smoke_bench_done: bool,
    smoke_clip_done: bool,
    smoke_dbl_done: bool,
    pub should_close: bool,
}

impl StudioApp {
    pub(crate) fn new(smoke: SmokeOptions) -> Self {
        let dpi = smoke.dpi_override.unwrap_or(96);
        let theme_kind = smoke.theme.unwrap_or(ThemeKind::CrystalSky);
        let mut sec_open = [true, true, false, true];
        if let Some(ref exp) = smoke.expand {
            sec_open = [
                exp.contains("color") || exp.contains("all"),
                exp.contains("algo") || exp.contains("all"),
                exp.contains("photo") || exp.contains("all"),
                exp.contains("export") || exp.contains("all"),
            ];
            if !sec_open.iter().any(|&v| v) {
                sec_open = [true, true, true, true];
            }
        }
        Self {
            hwnd: std::ptr::null_mut(),
            surface: DibSurface::new(),
            fonts: FontCache::new(dpi),
            dpi,
            theme: AeroTheme::for_kind(theme_kind),
            win_w: 1320,
            win_h: 820,
            backdrop_key: (0, 0, theme_kind),
            backdrop_buf: Vec::new(),
            media: None,
            media_gen_counter: 1,
            cfg: DitherConfig::default(),
            preview_worker: PreviewWorker::new(),
            pending_preview_gen: 0,
            dither_gen: 0,
            dither_rgba: Vec::new(),
            dither_w: 0,
            dither_h: 0,
            dither_is_draft: false,
            last_dither_ms: 0.0,
            dither_submit_count: 0,
            vp_orig_key: None,
            vp_orig_bgra: Vec::new(),
            vp_dither_key: None,
            vp_dither_bgra: Vec::new(),
            view_mode: 1,
            split_pos: smoke.split.unwrap_or(0.5),
            zoom: 1.0,
            fit_mode: true,
            pan_x: 0.0,
            pan_y: 0.0,
            vp_rect: RectI::new(12, 68, 920, 700),
            sec_open,
            rail_rect: RectI::new(944, 68, 364, 740),
            rail_scroll: smoke.scroll.unwrap_or(0),
            rail_max_scroll: 0,
            scrollbar_rect: RectI::new(0, 0, 0, 0),
            scrollbar_thumb_rect: RectI::new(0, 0, 0, 0),
            algo_picker_open: false,
            hits: Vec::with_capacity(128),
            hover_pos: (-1, -1),
            hovered_action: None,
            hovered_split: false,
            tracking_leave: false,
            active_slider: None,
            dragging_split: false,
            dragging_pan: false,
            dragging_scrubber: false,
            dragging_scrollbar: None,
            pan_anchor: (0, 0, 0.0, 0.0),
            scrubber_rect: RectI::new(0, 0, 1, 1),
            hex_edit: None,
            custom_colors: [0x00FF_FFFFu32; 16],
            timer_active: false,
            export_cancel: Arc::new(AtomicBool::new(false)),
            export_status: Arc::new(Mutex::new(ExportStatus {
                running: false,
                frac: 0.0,
                message: String::new(),
                done_error: None,
                done_path: None,
            })),
            export_join: None,
            status_toast: None,
            smoke,
            start_time: Instant::now(),
            smoke_shot_taken: false,
            smoke_stress_done: false,
            smoke_bench_done: false,
            smoke_clip_done: false,
            smoke_dbl_done: false,
            should_close: false,
        }
    }

    pub(crate) fn attach_hwnd(&mut self, hwnd: HWND) {
        self.hwnd = hwnd;
        self.preview_worker.set_hwnd(hwnd);
    }

    pub(crate) fn shutdown_workers(&mut self) {
        self.preview_worker.stop();
        self.cancel_export();
        self.media = None;
    }

    #[inline]
    fn s(&self, px: i32) -> i32 {
        (px * self.dpi as i32 + 48) / 96
    }

    pub(crate) fn set_dpi(&mut self, dpi: u32) {
        if self.smoke.dpi_override.is_some() {
            return;
        }
        let d = dpi.clamp(72, 288);
        if d != self.dpi {
            self.dpi = d;
            self.fonts.ensure_dpi(d);
            self.invalidate();
        }
    }

    pub(crate) fn invalidate(&self) {
        if !self.hwnd.is_null() {
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
        }
    }

    /// BUG-GUI-03 fix: event-driven timer management (0% CPU when completely idle!).
    pub(crate) fn sync_timer(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        let playing = self.media.as_ref().is_some_and(|m| m.playing);
        let exporting = self
            .export_status
            .lock()
            .map(|s| s.running)
            .unwrap_or(false)
            || self.export_join.is_some();
        let has_toast = self.status_toast.is_some();
        let smoke_need = self.smoke.any_active();
        let need = playing || exporting || has_toast || smoke_need;

        if need && !self.timer_active {
            unsafe { SetTimer(self.hwnd, TIMER_ID, 16, std::ptr::null_mut()) };
            self.timer_active = true;
        } else if !need && self.timer_active {
            unsafe { KillTimer(self.hwnd, TIMER_ID) };
            self.timer_active = false;
        }
    }

    fn request_dither(&mut self, draft: bool) {
        let Some(ref m) = self.media else {
            return;
        };
        let draft_max_dim = if draft && m.width.max(m.height) > 1400 {
            Some(1280)
        } else {
            None
        };
        let seq = self.preview_worker.submit(PreviewRequest {
            seq: 0,
            src_rgba: Arc::clone(&m.orig_rgba),
            src_w: m.width,
            src_h: m.height,
            cfg: self.cfg.sanitized(),
            frame_idx: m.current_frame,
            draft_max_dim,
        });
        self.pending_preview_gen = seq;
        self.dither_submit_count += 1;
    }

    fn request_dither_sync(&mut self) {
        self.request_dither(false);
        let target = self.pending_preview_gen;
        if target > 0 {
            let _ = self
                .preview_worker
                .wait_for_gen(target, Duration::from_secs(5));
            self.on_preview_ready_no_invalidate();
        }
    }

    fn on_preview_ready_no_invalidate(&mut self) -> bool {
        if let Some(res) = self.preview_worker.take_result(&mut self.dither_rgba) {
            self.dither_rgba = res.rgba;
            self.dither_w = res.w;
            self.dither_h = res.h;
            self.dither_is_draft = res.is_draft;
            self.dither_gen = res.seq;
            self.last_dither_ms = res.dither_ms;
            self.vp_dither_key = None;
            true
        } else {
            false
        }
    }

    pub(crate) fn on_preview_ready(&mut self) {
        if self.on_preview_ready_no_invalidate() {
            self.invalidate();
        }
    }

    pub(crate) fn open_media(&mut self, path: &Path) {
        let kind = detect_media_kind(path);
        let next_gen = self.media_gen_counter;
        self.media_gen_counter = self.media_gen_counter.wrapping_add(1).max(1);

        let loaded = match kind {
            MediaKind::Gif => {
                load_gif(path).map(|anim| MediaState::from_gif(path.to_path_buf(), anim, next_gen))
            }
            MediaKind::Video => MediaState::from_video(path, next_gen),
            MediaKind::Image => load_image(path).map(|img| {
                MediaState::from_image(
                    path.to_path_buf(),
                    img.width,
                    img.height,
                    img.rgba,
                    next_gen,
                )
            }),
        };

        match loaded {
            Ok(state) => {
                let nw = state.native_width;
                let nh = state.native_height;
                self.media = Some(state);
                self.cfg = DitherConfig::recommended_for(nw, nh);
                self.fit_mode = true;
                self.pan_x = 0.0;
                self.pan_y = 0.0;
                self.algo_picker_open = false;
                self.hex_edit = None;
                self.vp_orig_key = None;
                self.vp_dither_key = None;
                if !self.hwnd.is_null() {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let title = to_wide_z(&format!(
                        "{name} — Duotone Studio v{}",
                        env!("CARGO_PKG_VERSION")
                    ));
                    unsafe { SetWindowTextW(self.hwnd, title.as_ptr()) };
                }
                // Wait synchronously once on file open so first displayed frame is immediately crisp.
                self.request_dither_sync();
                self.sync_timer();
                self.invalidate();
            }
            Err(err) => {
                self.set_toast(format!("Open failed: {err}"));
                self.invalidate();
            }
        }
    }

    pub(crate) fn reset_all(&mut self) {
        if let Some(ref m) = self.media {
            self.cfg = DitherConfig::recommended_for(m.native_width, m.native_height);
        } else {
            self.cfg = DitherConfig::default();
        }
        self.fit_mode = true;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.hex_edit = None;
        self.request_dither(false);
        self.set_toast("Reset all settings to recommended defaults".into());
        self.invalidate();
    }

    pub(crate) fn zoom_fit(&mut self) {
        self.fit_mode = true;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.invalidate();
    }

    pub(crate) fn zoom_1to1(&mut self) {
        self.fit_mode = false;
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.invalidate();
    }

    pub(crate) fn toggle_theme(&mut self) {
        let next = match self.theme.kind {
            ThemeKind::CrystalSky => ThemeKind::DarkAero,
            ThemeKind::DarkAero => ThemeKind::CrystalSky,
        };
        self.theme = AeroTheme::for_kind(next);
        if !self.hwnd.is_null() {
            apply_dwm_chrome(
                self.hwnd,
                next == ThemeKind::DarkAero,
                self.theme.dwm_border,
            );
        }
        self.invalidate();
    }

    fn set_toast(&mut self, msg: String) {
        self.status_toast = Some((msg, Instant::now()));
        self.sync_timer();
    }

    pub(crate) fn on_timer(&mut self) {
        let mut need_paint = false;

        if let Some(ref mut m) = self.media
            && m.tick()
        {
            self.vp_orig_key = None;
            self.request_dither(false);
            need_paint = true;
        }

        let running = self
            .export_status
            .lock()
            .map(|s| s.running)
            .unwrap_or(false);
        if running {
            need_paint = true;
        } else if self.export_join.is_some() {
            if let Some(j) = self.export_join.take() {
                let _ = j.join();
            }
            if let Ok(mut st) = self.export_status.lock() {
                if let Some(err) = st.done_error.take() {
                    self.status_toast = Some((format!("Export: {err}"), Instant::now()));
                } else if let Some(p) = st.done_path.take() {
                    let fname = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    self.status_toast = Some((format!("Exported -> {fname}"), Instant::now()));
                }
            }
            need_paint = true;
        }

        if let Some((_, t)) = self.status_toast
            && t.elapsed() > Duration::from_secs(4)
        {
            self.status_toast = None;
            need_paint = true;
        }

        if !self.smoke_shot_taken && self.smoke.screenshot.is_some() {
            let delay = if self.smoke.play { 260 } else { 120 };
            if self.start_time.elapsed().as_millis() as u64 >= delay {
                need_paint = true;
            }
        }

        self.sync_timer();

        if need_paint {
            self.invalidate();
        }

        // Smoke verification hooks.
        let elapsed_ms = self.start_time.elapsed().as_millis() as u64;
        if self.smoke.stress && !self.smoke_stress_done && elapsed_ms >= 350 {
            self.run_smoke_stress();
            self.smoke_stress_done = true;
        }
        if !self.smoke_clip_done
            && let Some(ref out_p) = self.smoke.verify_clip_out.clone()
            && elapsed_ms >= 220
        {
            self.run_verify_clip(out_p);
            self.smoke_clip_done = true;
        }
        if !self.smoke_dbl_done
            && let Some(ref out_p) = self.smoke.verify_dblclick_out.clone()
            && elapsed_ms >= 240
        {
            self.run_verify_dblclick(out_p);
            self.smoke_dbl_done = true;
        }
        if !self.smoke_bench_done
            && let Some(ref out_p) = self.smoke.gui_bench_out.clone()
            && elapsed_ms >= 260
        {
            self.run_gui_bench(out_p);
            self.smoke_bench_done = true;
        }
        if let Some(exit_ms) = self.smoke.exit_after_ms
            && elapsed_ms >= exit_ms
            && (self.smoke.screenshot.is_none() || self.smoke_shot_taken)
            && (self.smoke.gui_bench_out.is_none() || self.smoke_bench_done)
            && (self.smoke.verify_clip_out.is_none() || self.smoke_clip_done)
            && (self.smoke.verify_dblclick_out.is_none() || self.smoke_dbl_done)
            && (!self.smoke.stress || self.smoke_stress_done)
        {
            self.cancel_export();
            self.should_close = true;
            unsafe {
                crate::win32::DestroyWindow(self.hwnd);
            }
        }
    }

    fn run_verify_clip(&mut self, out_path: &Path) {
        let hdc = unsafe { crate::win32::GetDC(self.hwnd) };
        if hdc.is_null() {
            return;
        }
        self.sec_open = [true, true, true, true];
        self.rail_scroll = 0;
        self.paint(hdc);
        let top_h = self.s(54) as usize;
        let w = self.win_w as usize;
        let top_bytes = top_h * w * 4;
        let baseline_top =
            self.surface.pixels()[..top_bytes.min(self.surface.pixels().len())].to_vec();

        // Scroll halfway down through expanded Photo Adjustments card!
        let mid_scroll = (self.rail_max_scroll / 2)
            .max(120)
            .min(self.rail_max_scroll);
        self.rail_scroll = mid_scroll;
        self.paint(hdc);
        let scrolled_top = &self.surface.pixels()[..top_bytes.min(self.surface.pixels().len())];

        let mut changed_px = 0usize;
        for (a, b) in baseline_top
            .as_chunks::<4>()
            .0
            .iter()
            .zip(scrolled_top.as_chunks::<4>().0.iter())
        {
            if a != b {
                changed_px += 1;
            }
        }
        // Save dedicated scrolled-rail screenshot inside .verify-tmp/ if requested.
        if let Some(dir) = out_path.parent() {
            let _ = std::fs::create_dir_all(dir);
            self.capture_screenshot(&dir.join("scrolled_rail_check.png"));
        }
        unsafe { crate::win32::ReleaseDC(self.hwnd, hdc) };

        let json = format!(
            r#"{{"verify_clip":"{}","scroll_px":{mid_scroll},"max_scroll":{},"top_bar_h":{top_h},"changed_pixels_in_top_bar":{changed_px}}}"#,
            if changed_px == 0 { "pass" } else { "fail" },
            self.rail_max_scroll
        );
        let _ = std::fs::write(out_path, json);
    }

    fn run_verify_dblclick(&mut self, out_path: &Path) {
        let hdc = unsafe { crate::win32::GetDC(self.hwnd) };
        if hdc.is_null() {
            return;
        }
        self.sec_open = [false, false, true, false];
        self.rail_scroll = 0;
        self.cfg.photo.exposure = 1.8;
        self.paint(hdc);
        unsafe { crate::win32::ReleaseDC(self.hwnd, hdc) };

        let exp_rect = self
            .hits
            .iter()
            .find(|h| matches!(h.action, Action::Slider(SliderId::Exposure)))
            .map(|h| h.rect);

        let (dispatched, before_ev, after_ev) = if let Some(r) = exp_rect {
            let cx = r.x + r.w / 2;
            let cy = r.y + r.h / 2;
            let before = self.cfg.photo.exposure;
            let lp = ((cx as u16) as isize) | (((cy as u16) as isize) << 16);
            unsafe {
                SendMessageW(self.hwnd, WM_LBUTTONDBLCLK, 1, lp);
            }
            (true, before, self.cfg.photo.exposure)
        } else {
            (false, self.cfg.photo.exposure, self.cfg.photo.exposure)
        };

        let passed = dispatched && after_ev.abs() < 1e-4;
        let json = format!(
            r#"{{"verify_dblclick":"{}","slider":"Exposure","dispatched":{dispatched},"before":{before_ev:.3},"after":{after_ev:.3}}}"#,
            if passed { "pass" } else { "fail" }
        );
        if let Some(dir) = out_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(out_path, json);
    }

    fn run_smoke_stress(&mut self) {
        let before = ProcessMetrics::snapshot();
        if let Some(ref mut m) = self.media
            && m.is_animated()
        {
            m.playing = true;
            let _ = m.tick();
            m.seek_fraction(0.5);
            m.playing = false;
        }
        for algo in [
            Algorithm::FloydSteinberg,
            Algorithm::BlueNoise,
            Algorithm::Atkinson,
            Algorithm::HalftoneClustered,
            Algorithm::Riemersma,
        ] {
            self.cfg.algorithm = algo;
            self.cfg.photo.exposure = 0.5;
            self.cfg.photo.contrast = 20.0;
            self.cfg.pixel_shape = PixelShape::Round;
            self.cfg.pixel_gap = 15.0;
            self.request_dither_sync();
        }
        self.toggle_theme();
        self.toggle_theme();
        self.reset_all();
        let rec = if let Some(ref m) = self.media {
            DitherConfig::recommended_for(m.native_width, m.native_height)
        } else {
            DitherConfig::default()
        };
        let reset_ok = self.cfg == rec;
        self.request_dither_sync();
        let after = ProcessMetrics::snapshot();
        let _ = (before, after, reset_ok);
        let json = format!(
            r#"{{"stress":"ok","reset_ok":{reset_ok},"rss_before_mb":{:.2},"rss_after_mb":{:.2},"gdi_before":{},"gdi_after":{},"user_before":{},"user_after":{},"handles_before":{},"handles_after":{}}}"#,
            before.rss_mb(),
            after.rss_mb(),
            before.gdi_handles,
            after.gdi_handles,
            before.user_handles,
            after.user_handles,
            before.kernel_handles,
            after.kernel_handles
        );
        println!("{json}");
        if let Some(ref out_p) = self.smoke.stress_out {
            if let Some(dir) = out_p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(out_p, &json);
        }
    }

    fn run_gui_bench(&mut self, out_path: &Path) {
        let hdc = unsafe { crate::win32::GetDC(self.hwnd) };
        if hdc.is_null() {
            return;
        }
        self.sec_open = [true, true, true, true];
        self.paint(hdc);
        let stats = |mut v: Vec<f64>| -> (f64, f64) {
            v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let avg = v.iter().sum::<f64>() / v.len().max(1) as f64;
            let p99_i = ((v.len() as f64 * 0.99).ceil() as usize)
                .saturating_sub(1)
                .min(v.len().saturating_sub(1));
            (avg, v[p99_i])
        };

        let dithers_before_non = self.dither_submit_count;
        // 1. Idle hover moves (30)
        let mut hover_ms = Vec::with_capacity(30);
        for i in 0..30 {
            self.hover_pos = (100 + i * 10, 120 + (i % 5) * 20);
            let t0 = Instant::now();
            self.paint(hdc);
            hover_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        // 2. Rail scrolls (30)
        let mut scroll_ms = Vec::with_capacity(30);
        for i in 0..30 {
            let max_s = self.rail_max_scroll.max(1);
            self.rail_scroll = (i * max_s / 29).clamp(0, self.rail_max_scroll);
            let t0 = Instant::now();
            self.paint(hdc);
            scroll_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        // 3. Split-divider drags (30)
        let mut split_ms = Vec::with_capacity(30);
        for i in 0..30 {
            self.split_pos = 0.1 + 0.8 * (i as f32 / 29.0);
            let t0 = Instant::now();
            self.paint(hdc);
            split_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        let extra_dithers_during_nav = self.dither_submit_count - dithers_before_non;

        // 4. Rapid slider drags (20) — async non-blocking UI paint + background worker!
        let mut slider_ms = Vec::with_capacity(20);
        for i in 0..20 {
            self.cfg.photo.exposure = -1.5 + 3.0 * (i as f32 / 19.0);
            self.request_dither(true);
            let t0 = Instant::now();
            self.paint(hdc);
            slider_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        self.cfg.photo.exposure = 0.0;
        self.request_dither_sync();
        self.paint(hdc);
        unsafe { crate::win32::ReleaseDC(self.hwnd, hdc) };

        let (h_avg, h_p99) = stats(hover_ms);
        let (sc_avg, sc_p99) = stats(scroll_ms);
        let (sp_avg, sp_p99) = stats(split_ms);
        let (sl_avg, sl_p99) = stats(slider_ms);
        let m = ProcessMetrics::snapshot();
        let json = format!(
            r#"{{"version":"v{}-after","win_w":{},"win_h":{},"hover_avg_ms":{h_avg:.2},"hover_p99_ms":{h_p99:.2},"scroll_avg_ms":{sc_avg:.2},"scroll_p99_ms":{sc_p99:.2},"split_avg_ms":{sp_avg:.2},"split_p99_ms":{sp_p99:.2},"slider_avg_ms":{sl_avg:.2},"slider_p99_ms":{sl_p99:.2},"extra_dithers_nav":{extra_dithers_during_nav},"rss_mb":{:.2},"peak_rss_mb":{:.2},"gdi":{},"user":{},"handles":{}}}"#,
            env!("CARGO_PKG_VERSION"),
            self.win_w,
            self.win_h,
            m.rss_mb(),
            m.peak_rss_mb(),
            m.gdi_handles,
            m.user_handles,
            m.kernel_handles
        );
        if let Some(p) = out_path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let _ = std::fs::write(out_path, json);
    }

    /// Computes exact dynamic card heights so nothing ever overflows at any stop count or DPI (`BUG-GUI-14`).
    fn compute_rail_heights(&self, iw: i32) -> [i32; 4] {
        let s = |v: i32| (v * self.dpi as i32 + 48) / 96;
        let c0 = if self.sec_open[0] {
            match &self.cfg.color_mode {
                ColorMode::Duotone { .. } => s(182),
                ColorMode::Palette { colors } => {
                    let sw_sz = s(24);
                    let per_row = (iw / (sw_sz + s(5))).max(4) as usize;
                    let rows_used = colors.len().div_ceil(per_row).max(1) as i32;
                    s(40) + s(34) + rows_used * (sw_sz + s(5)) + s(4) + s(30) + s(54) + s(14)
                }
                ColorMode::RgbChannels { .. } => s(156),
            }
        } else {
            s(38)
        };
        let c1 = if self.sec_open[1] {
            let sub_h = match self.cfg.algorithm {
                Algorithm::WhiteNoise => s(58), // dedicated Seed slider + Animate Grain toggle row!
                Algorithm::Bayer | Algorithm::HalftoneClustered => s(30),
                a if a.is_error_diffusion() => s(28),
                _ => s(26),
            };
            s(40) + s(36) + sub_h + s(32) + s(28) + s(32) + s(28) + s(32) + s(10)
        } else {
            s(38)
        };
        let c2 = if self.sec_open[2] {
            let mix_extra = if self.cfg.photo.use_channel_mix {
                s(96)
            } else {
                0
            };
            s(468) + mix_extra
        } else {
            s(38)
        };
        let c3 = if self.sec_open[3] { s(216) } else { s(38) };
        [c0, c1, c2, c3]
    }

    pub(crate) fn paint(&mut self, dest_hdc: HDC) {
        if self.win_w <= 0 || self.win_h <= 0 {
            return;
        }

        self.surface.ensure_size(self.win_w, self.win_h);
        self.hits.clear();

        let pad = self.s(12);
        let top_h = self.s(54);
        let rail_w = self
            .s(360)
            .min((self.win_w as f32 * 0.36) as i32)
            .max(self.s(280));
        let rail_x = self.win_w - rail_w - pad;
        let has_transport = self.media.as_ref().is_some_and(MediaState::is_animated);
        let trans_h = if has_transport { self.s(56) } else { 0 };
        let trans_gap = if has_transport { self.s(10) } else { 0 };

        let vp_x = pad;
        let vp_y = top_h + pad;
        let vp_w = (rail_x - pad - vp_x).max(100);
        let vp_h = (self.win_h - vp_y - pad - trans_h - trans_gap).max(100);
        self.vp_rect = RectI::new(vp_x, vp_y, vp_w, vp_h);
        self.rail_rect = RectI::new(rail_x, vp_y, rail_w, (self.win_h - vp_y - pad).max(40));

        // Rebuild cached aurora backdrop ONLY when window size or theme changes!
        let bkey = (self.win_w, self.win_h, self.theme.kind);
        if self.backdrop_key != bkey
            || self.backdrop_buf.len() != (self.win_w * self.win_h * 4) as usize
        {
            self.backdrop_buf = render_aurora_backdrop_buf(self.win_w, self.win_h, &self.theme);
            self.backdrop_key = bkey;
        }

        // BUG-GUI-06 fix: precompute dynamic rail heights & clamp rail_scroll BEFORE drawing!
        let inner_pad = self.s(12);
        let iw_full = rail_w - inner_pad * 2;
        let card_heights = self.compute_rail_heights(iw_full);
        let content_h = card_heights.iter().sum::<i32>() + self.s(10) * 3 + self.s(12);
        self.rail_max_scroll = (content_h - self.rail_rect.h).max(0);
        self.rail_scroll = self.rail_scroll.clamp(0, self.rail_max_scroll);

        let show_scrollbar = self.rail_max_scroll > 0;
        let sb_gutter = if show_scrollbar { self.s(10) } else { 0 };
        let card_w = rail_w - sb_gutter;
        let iw = card_w - inner_pad * 2;

        if self.fit_mode
            && let Some(ref m) = self.media
        {
            let zw = (vp_w - self.s(28)).max(32) as f32 / m.width.max(1) as f32;
            let zh = (vp_h - self.s(28)).max(32) as f32 / m.height.max(1) as f32;
            self.zoom = zw.min(zh).clamp(0.05, 8.0);
        }

        // Refresh cached viewport-scaled BGRA buffers ONLY when media/dither/zoom/pan/vp changed!
        let mut vp_draw_geom = None;
        if let Some(ref m) = self.media {
            let (vx, vy, vw, vh) = (vp_x + 4, vp_y + 4, vp_w - 8, vp_h - 8);
            let draw_w = (m.width as f32 * self.zoom).round().max(1.0);
            let draw_h = (m.height as f32 * self.zoom).round().max(1.0);
            let left = vx as f32 + (vw as f32 - draw_w) * 0.5 + self.pan_x;
            let top = vy as f32 + (vh as f32 - draw_h) * 0.5 + self.pan_y;

            let ix0 = (left.floor() as i32).max(vx).max(vp_x + 2);
            let iy0 = (top.floor() as i32).max(vy).max(vp_y + 2);
            let ix1 = ((left + draw_w).ceil() as i32)
                .min(vx + vw)
                .min(vp_x + vp_w - 2);
            let iy1 = ((top + draw_h).ceil() as i32)
                .min(vy + vh)
                .min(vp_y + vp_h - 2);
            let rw = (ix1 - ix0).max(0);
            let rh = (iy1 - iy0).max(0);

            if rw > 0 && rh > 0 {
                let src_off_x = ix0 as f32 - left;
                let src_off_y = iy0 as f32 - top;
                let orig_key = VpCacheKey {
                    seq: m.media_gen,
                    frame: m.current_frame,
                    zoom_bits: self.zoom.to_bits(),
                    pan_x_bits: self.pan_x.to_bits(),
                    pan_y_bits: self.pan_y.to_bits(),
                    ix0,
                    iy0,
                    rw,
                    rh,
                };
                if self.vp_orig_key != Some(orig_key) {
                    build_scaled_viewport_bgra(
                        &m.orig_rgba,
                        m.width,
                        m.height,
                        &mut self.vp_orig_bgra,
                        rw,
                        rh,
                        src_off_x,
                        src_off_y,
                        draw_w,
                        draw_h,
                        self.zoom,
                    );
                    self.vp_orig_key = Some(orig_key);
                }

                let d_key = VpCacheKey {
                    seq: self.dither_gen,
                    frame: 0,
                    ..orig_key
                };
                if self.vp_dither_key != Some(d_key) && self.dither_w > 0 && self.dither_h > 0 {
                    build_scaled_viewport_bgra(
                        &self.dither_rgba,
                        self.dither_w,
                        self.dither_h,
                        &mut self.vp_dither_bgra,
                        rw,
                        rh,
                        src_off_x,
                        src_off_y,
                        draw_w,
                        draw_h,
                        self.zoom,
                    );
                    self.vp_dither_key = Some(d_key);
                }
                vp_draw_geom = Some((vx, vy, vw, vh, ix0, iy0, rw, rh, left, top, draw_w, draw_h));
            }
        }

        // Split text into 3 strict z-order layers (`BUG-GUI-01` fix!).
        let mut rail_labels: Vec<LabelItem<'_>> = Vec::with_capacity(48);
        let mut rail_owned: Vec<OwnedLabelItem> = Vec::with_capacity(64);
        let mut chrome_labels: Vec<LabelItem<'_>> = Vec::with_capacity(32);
        let mut chrome_owned: Vec<OwnedLabelItem> = Vec::with_capacity(16);
        let mut modal_labels: Vec<LabelItem<'_>> = Vec::with_capacity(28);

        let t = self.theme;
        let hover = self.hover_pos;
        let modal_open = self.algo_picker_open;
        let is_hover = |r: RectI| !modal_open && r.contains(hover.0, hover.1);
        let s = |v: i32| (v * self.dpi as i32 + 48) / 96;
        let rr = self.rail_rect;

        // Pass 1: Pure-Rust Frutiger Aero SDF glass rendering.
        {
            let mut c = AeroCanvas::new(self.surface.pixels_mut(), self.win_w, self.win_h);
            // Instant cached backdrop copy (<0.25 ms!).
            c.blit_backdrop(&self.backdrop_buf);

            // ---- 1. RIGHT FROSTED GLASS CONTROL RAIL (drawn BEFORE Top Bar & strictly clipped!) ----
            c.with_clip(rr.x, rr.y, rr.w, rr.h, |rc| {
                let mut cy = rr.y - self.rail_scroll;
                let push_rail_hit = |hits: &mut Vec<HitRegion>, r: RectI, action: Action| {
                    if let Some(clipped) = r.intersect(rr) {
                        hits.push(HitRegion {
                            rect: clipped,
                            action,
                        });
                    }
                };
                let is_rail_hover = |r: RectI| {
                    !modal_open && rr.contains(hover.0, hover.1) && r.contains(hover.0, hover.1)
                };

                // --- CARD 0: COLOR & PALETTE ---
                let c0_h = card_heights[0];
                rc.draw_glass_card(rr.x, cy, card_w, c0_h, s(14) as f32, false, &t);
                let hdr0 = RectI::new(rr.x, cy, card_w - s(36), s(38));
                let rst0 = RectI::new(rr.x + card_w - s(32), cy + s(7), s(24), s(24));
                rail_owned.push((
                    RectI::new(rr.x + inner_pad, cy, iw - s(30), s(38)),
                    format!(
                        "{}  Color & Palette",
                        if self.sec_open[0] { "▾" } else { "▸" }
                    ),
                    t.text_primary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    1,
                ));
                rail_labels.push((
                    rst0,
                    "↺",
                    t.text_secondary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    3,
                ));
                push_rail_hit(&mut self.hits, hdr0, Action::ToggleSection(0));
                push_rail_hit(&mut self.hits, rst0, Action::ResetSection(0));

                if self.sec_open[0] {
                    let mut py = cy + s(40);
                    let px = rr.x + inner_pad;
                    let mode_idx = match self.cfg.color_mode {
                        ColorMode::Duotone { .. } => 0,
                        ColorMode::Palette { .. } => 1,
                        ColorMode::RgbChannels { .. } => 2,
                    };
                    rc.draw_rounded_rect(
                        px,
                        py,
                        iw,
                        s(26),
                        s(13) as f32,
                        t.pill_track,
                        Some(t.glass_border),
                        1.0,
                    );
                    let mt = ["1-Bit Duotone", "Multi-Tone", "RGB"];
                    let mw = iw / 3;
                    for (i, name) in mt.iter().enumerate() {
                        let mr = RectI::new(px + i as i32 * mw + 2, py + 2, mw - 4, s(22));
                        if mode_idx == i {
                            rc.draw_gloss_button(
                                mr.x,
                                mr.y,
                                mr.w,
                                mr.h,
                                s(10) as f32,
                                ButtonStyle::Aqua,
                                false,
                                false,
                                &t,
                            );
                        }
                        rail_labels.push((
                            mr,
                            name,
                            if mode_idx == i {
                                t.text_on_accent
                            } else {
                                t.text_secondary
                            },
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            5,
                        ));
                        push_rail_hit(&mut self.hits, mr, Action::ColorModeTab(i as u8));
                    }
                    py += s(34);

                    match self.cfg.color_mode.clone() {
                        ColorMode::Duotone { ink, paper } => {
                            let sw_w = s(36);
                            let sw_h = s(28);
                            let ink_r = RectI::new(px, py, sw_w, sw_h);
                            rc.draw_swatch(ink_r.x, ink_r.y, ink_r.w, ink_r.h, ink, false, &t);
                            push_rail_hit(&mut self.hits, ink_r, Action::PickInk);

                            let ink_hex_r = RectI::new(px + sw_w + s(8), py + s(12), s(74), s(18));
                            let editing_ink = self.hex_edit.as_ref().is_some_and(|h| h.is_ink);
                            if editing_ink {
                                rc.draw_rounded_rect(
                                    ink_hex_r.x - 2,
                                    ink_hex_r.y,
                                    ink_hex_r.w + 4,
                                    ink_hex_r.h,
                                    4.0,
                                    t.glass_fill_strong,
                                    Some(t.aqua_border),
                                    1.0,
                                );
                            }
                            rail_owned.push((
                                RectI::new(px + sw_w + s(8), py - s(1), s(74), s(14)),
                                "Ink".into(),
                                t.text_secondary,
                                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                                5,
                            ));
                            let ink_txt = if let Some(ref he) = self.hex_edit
                                && he.is_ink
                            {
                                format!("{}|", he.text)
                            } else {
                                ink.to_hex()
                            };
                            rail_owned.push((
                                ink_hex_r,
                                ink_txt,
                                t.text_primary,
                                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                                6,
                            ));
                            push_rail_hit(&mut self.hits, ink_hex_r, Action::EditInkHex);

                            let swap_r = RectI::new(px + iw / 2 - s(24), py + s(2), s(48), s(24));
                            rc.draw_gloss_button(
                                swap_r.x,
                                swap_r.y,
                                swap_r.w,
                                swap_r.h,
                                s(8) as f32,
                                ButtonStyle::Neutral,
                                is_rail_hover(swap_r),
                                false,
                                &t,
                            );
                            rail_labels.push((
                                swap_r,
                                "⇄",
                                t.text_primary,
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                                3,
                            ));
                            push_rail_hit(&mut self.hits, swap_r, Action::SwapColors);

                            let pap_r = RectI::new(px + iw - sw_w, py, sw_w, sw_h);
                            rc.draw_swatch(pap_r.x, pap_r.y, pap_r.w, pap_r.h, paper, false, &t);
                            push_rail_hit(&mut self.hits, pap_r, Action::PickPaper);

                            let pap_hex_r = RectI::new(pap_r.x - s(82), py + s(12), s(74), s(18));
                            let editing_pap = self.hex_edit.as_ref().is_some_and(|h| !h.is_ink);
                            if editing_pap {
                                rc.draw_rounded_rect(
                                    pap_hex_r.x - 2,
                                    pap_hex_r.y,
                                    pap_hex_r.w + 4,
                                    pap_hex_r.h,
                                    4.0,
                                    t.glass_fill_strong,
                                    Some(t.aqua_border),
                                    1.0,
                                );
                            }
                            rail_owned.push((
                                RectI::new(pap_r.x - s(82), py - s(1), s(74), s(14)),
                                "Paper".into(),
                                t.text_secondary,
                                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                                5,
                            ));
                            let pap_txt = if let Some(ref he) = self.hex_edit
                                && !he.is_ink
                            {
                                format!("{}|", he.text)
                            } else {
                                paper.to_hex()
                            };
                            rail_owned.push((
                                pap_hex_r,
                                pap_txt,
                                t.text_primary,
                                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                                6,
                            ));
                            push_rail_hit(&mut self.hits, pap_hex_r, Action::EditPaperHex);
                            py += s(36);

                            let cols = 3usize;
                            let cw_chip = (iw - s(8)) / cols as i32;
                            let ch_chip = s(26);
                            for (i, p) in DUOTONE_PRESETS.iter().enumerate() {
                                let col = (i % cols) as i32;
                                let row = (i / cols) as i32;
                                let pr = RectI::new(
                                    px + col * (cw_chip + s(4)),
                                    py + row * (ch_chip + s(5)),
                                    cw_chip,
                                    ch_chip,
                                );
                                let sel = p.ink == ink && p.paper == paper;
                                rc.draw_gloss_button(
                                    pr.x,
                                    pr.y,
                                    pr.w,
                                    pr.h,
                                    s(8) as f32,
                                    if sel {
                                        ButtonStyle::Aqua
                                    } else {
                                        ButtonStyle::Neutral
                                    },
                                    is_rail_hover(pr),
                                    false,
                                    &t,
                                );
                                rc.draw_swatch(
                                    pr.x + s(4),
                                    pr.y + s(6),
                                    s(10),
                                    s(14),
                                    p.ink,
                                    false,
                                    &t,
                                );
                                rc.draw_swatch(
                                    pr.x + s(13),
                                    pr.y + s(6),
                                    s(10),
                                    s(14),
                                    p.paper,
                                    false,
                                    &t,
                                );
                                rail_labels.push((
                                    RectI::new(pr.x + s(25), pr.y, pr.w - s(27), pr.h),
                                    p.name.split(' ').next().unwrap_or(p.name),
                                    if sel {
                                        t.text_on_accent
                                    } else {
                                        t.text_primary
                                    },
                                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                                    5,
                                ));
                                push_rail_hit(&mut self.hits, pr, Action::DuotonePreset(i));
                            }
                        }
                        ColorMode::Palette { colors } => {
                            let sw_sz = s(24);
                            let per_row = (iw / (sw_sz + s(5))).max(4);
                            for (i, &col) in colors.iter().enumerate() {
                                let cx_s = px + (i as i32 % per_row) * (sw_sz + s(5));
                                let cy_s = py + (i as i32 / per_row) * (sw_sz + s(5));
                                let sr = RectI::new(cx_s, cy_s, sw_sz, sw_sz);
                                rc.draw_swatch(sr.x, sr.y, sr.w, sr.h, col, false, &t);
                                push_rail_hit(&mut self.hits, sr, Action::PickPaletteStop(i));
                            }
                            let rows_used = (colors.len().div_ceil(per_row as usize) as i32).max(1);
                            py += rows_used * (sw_sz + s(5)) + s(4);

                            let bw = (iw - s(8)) / 3;
                            for (bi, (lbl, act)) in [
                                ("+ Stop", Action::AddPaletteStop),
                                ("− Stop", Action::RemovePaletteStop),
                                ("⇄ Reverse", Action::ReversePalette),
                            ]
                            .iter()
                            .enumerate()
                            {
                                let br = RectI::new(px + bi as i32 * (bw + s(4)), py, bw, s(24));
                                rc.draw_gloss_button(
                                    br.x,
                                    br.y,
                                    br.w,
                                    br.h,
                                    s(7) as f32,
                                    ButtonStyle::Neutral,
                                    is_rail_hover(br),
                                    false,
                                    &t,
                                );
                                rail_labels.push((
                                    br,
                                    lbl,
                                    t.text_primary,
                                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                                    5,
                                ));
                                push_rail_hit(&mut self.hits, br, *act);
                            }
                            py += s(30);

                            let pw = (iw - s(6)) / 2;
                            for (i, p) in PALETTE_PRESETS.iter().enumerate() {
                                let pr = RectI::new(
                                    px + (i as i32 % 2) * (pw + s(6)),
                                    py + (i as i32 / 2) * s(27),
                                    pw,
                                    s(23),
                                );
                                rc.draw_gloss_button(
                                    pr.x,
                                    pr.y,
                                    pr.w,
                                    pr.h,
                                    s(7) as f32,
                                    ButtonStyle::Neutral,
                                    is_rail_hover(pr),
                                    false,
                                    &t,
                                );
                                rail_labels.push((
                                    pr,
                                    p.name,
                                    t.text_primary,
                                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                                    5,
                                ));
                                push_rail_hit(&mut self.hits, pr, Action::PalettePreset(i));
                            }
                        }
                        ColorMode::RgbChannels { levels, saturation } => {
                            py = draw_slider_row(
                                rc,
                                px,
                                py,
                                iw,
                                s(30),
                                "Levels / Ch",
                                format!("{levels}"),
                                (levels as f32 - 2.0) / 14.0,
                                SliderId::RgbLevels,
                                &t,
                                &mut rail_owned,
                                &mut self.hits,
                                rr,
                                hover,
                                modal_open,
                            );
                            let _ = draw_slider_row(
                                rc,
                                px,
                                py,
                                iw,
                                s(30),
                                "Saturation",
                                format!("{saturation:.0}%"),
                                saturation / 200.0,
                                SliderId::Saturation,
                                &t,
                                &mut rail_owned,
                                &mut self.hits,
                                rr,
                                hover,
                                modal_open,
                            );
                        }
                    }
                }
                cy += c0_h + s(10);

                // --- CARD 1: ALGORITHM & PIXELS ---
                let c1_h = card_heights[1];
                rc.draw_glass_card(rr.x, cy, card_w, c1_h, s(14) as f32, false, &t);
                let hdr1 = RectI::new(rr.x, cy, card_w - s(36), s(38));
                let rst1 = RectI::new(rr.x + card_w - s(32), cy + s(7), s(24), s(24));
                rail_owned.push((
                    RectI::new(rr.x + inner_pad, cy, iw - s(30), s(38)),
                    format!(
                        "{}  Algorithm & Pixels",
                        if self.sec_open[1] { "▾" } else { "▸" }
                    ),
                    t.text_primary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    1,
                ));
                rail_labels.push((
                    rst1,
                    "↺",
                    t.text_secondary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    3,
                ));
                push_rail_hit(&mut self.hits, hdr1, Action::ToggleSection(1));
                push_rail_hit(&mut self.hits, rst1, Action::ResetSection(1));

                if self.sec_open[1] {
                    let mut py = cy + s(40);
                    let px = rr.x + inner_pad;

                    let algo_r = RectI::new(px, py, iw, s(30));
                    rc.draw_gloss_button(
                        algo_r.x,
                        algo_r.y,
                        algo_r.w,
                        algo_r.h,
                        s(9) as f32,
                        ButtonStyle::Neutral,
                        is_rail_hover(algo_r),
                        false,
                        &t,
                    );
                    rail_owned.push((
                        RectI::new(algo_r.x + s(10), algo_r.y, algo_r.w - s(28), algo_r.h),
                        self.cfg.algorithm.display_name().to_string(),
                        t.text_primary,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                        3,
                    ));
                    rail_labels.push((
                        RectI::new(algo_r.x + algo_r.w - s(22), algo_r.y, s(18), algo_r.h),
                        "▾",
                        t.text_secondary,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        3,
                    ));
                    push_rail_hit(&mut self.hits, algo_r, Action::OpenAlgoPicker);
                    py += s(36);

                    match self.cfg.algorithm {
                        Algorithm::Bayer => {
                            let szs = [BayerSize::B2, BayerSize::B4, BayerSize::B8, BayerSize::B16];
                            let bw = (iw - s(12)) / 4;
                            for (i, bs) in szs.iter().enumerate() {
                                let br = RectI::new(px + i as i32 * (bw + s(4)), py, bw, s(24));
                                let active = self.cfg.bayer_size == *bs;
                                rc.draw_gloss_button(
                                    br.x,
                                    br.y,
                                    br.w,
                                    br.h,
                                    s(7) as f32,
                                    if active {
                                        ButtonStyle::Aqua
                                    } else {
                                        ButtonStyle::Neutral
                                    },
                                    is_rail_hover(br),
                                    false,
                                    &t,
                                );
                                rail_owned.push((
                                    br,
                                    format!("{}×{}", bs.dim(), bs.dim()),
                                    if active {
                                        t.text_on_accent
                                    } else {
                                        t.text_primary
                                    },
                                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                                    5,
                                ));
                                push_rail_hit(&mut self.hits, br, Action::BayerSize(*bs));
                            }
                            py += s(30);
                        }
                        Algorithm::HalftoneClustered => {
                            let bw = (iw - s(6)) / 2;
                            for (i, hs) in [HalftoneSize::H4, HalftoneSize::H8].iter().enumerate() {
                                let br = RectI::new(px + i as i32 * (bw + s(6)), py, bw, s(24));
                                let active = self.cfg.halftone_size == *hs;
                                rc.draw_gloss_button(
                                    br.x,
                                    br.y,
                                    br.w,
                                    br.h,
                                    s(7) as f32,
                                    if active {
                                        ButtonStyle::Aqua
                                    } else {
                                        ButtonStyle::Neutral
                                    },
                                    is_rail_hover(br),
                                    false,
                                    &t,
                                );
                                rail_owned.push((
                                    br,
                                    format!("{}×{} Screen", hs.dim(), hs.dim()),
                                    if active {
                                        t.text_on_accent
                                    } else {
                                        t.text_primary
                                    },
                                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                                    5,
                                ));
                                push_rail_hit(&mut self.hits, br, Action::HalftoneSize(*hs));
                            }
                            py += s(30);
                        }
                        Algorithm::WhiteNoise => {
                            // BUG-GUI-14 fix: clean dedicated Seed slider + Animate Grain toggle row!
                            py = draw_slider_row(
                                rc,
                                px,
                                py,
                                iw,
                                s(28),
                                "Noise Seed",
                                format!("{}", self.cfg.seed),
                                (self.cfg.seed % 1000) as f32 / 999.0,
                                SliderId::Seed,
                                &t,
                                &mut rail_owned,
                                &mut self.hits,
                                rr,
                                hover,
                                modal_open,
                            );
                            let tg = RectI::new(px + iw - s(38), py + s(3), s(38), s(19));
                            rail_labels.push((
                                RectI::new(px, py, iw - s(46), s(24)),
                                "Animate Grain (Video)",
                                t.text_primary,
                                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                                2,
                            ));
                            rc.draw_toggle(tg.x, tg.y, tg.w, tg.h, self.cfg.animate_noise, &t);
                            push_rail_hit(&mut self.hits, tg, Action::ToggleAnimateNoise);
                            py += s(28);
                        }
                        a if a.is_error_diffusion() => {
                            let tg = RectI::new(px + iw - s(40), py + s(2), s(40), s(20));
                            rail_labels.push((
                                RectI::new(px, py, iw - s(46), s(24)),
                                "Serpentine Scan",
                                t.text_primary,
                                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                                2,
                            ));
                            rc.draw_toggle(tg.x, tg.y, tg.w, tg.h, self.cfg.serpentine, &t);
                            push_rail_hit(&mut self.hits, tg, Action::ToggleSerpentine);
                            py += s(28);
                        }
                        _ => {
                            rail_labels.push((
                                RectI::new(px, py, iw, s(22)),
                                if self.cfg.algorithm.is_video_stable() {
                                    "✓ 100% temporally stable for video & GIF"
                                } else {
                                    "Space-filling Hilbert error diffusion"
                                },
                                t.text_secondary,
                                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                                5,
                            ));
                            py += s(26);
                        }
                    }

                    py = draw_slider_row(
                        rc,
                        px,
                        py,
                        iw,
                        s(30),
                        "Strength",
                        format!("{:.0}%", self.cfg.strength),
                        self.cfg.strength / 200.0,
                        SliderId::Strength,
                        &t,
                        &mut rail_owned,
                        &mut self.hits,
                        rr,
                        hover,
                        modal_open,
                    );

                    let is_tw = matches!(self.cfg.grid_mode, GridMode::TargetWidth(_));
                    rc.draw_rounded_rect(
                        px,
                        py,
                        iw,
                        s(24),
                        s(12) as f32,
                        t.pill_track,
                        Some(t.glass_border),
                        1.0,
                    );
                    let gw_tab = iw / 2;
                    for (ti, lbl) in ["Pixel Size (px)", "Exact Grid Width"].iter().enumerate() {
                        let tr = RectI::new(px + ti as i32 * gw_tab + 2, py + 2, gw_tab - 4, s(20));
                        let act = (ti == 1) == is_tw;
                        if act {
                            rc.draw_gloss_button(
                                tr.x,
                                tr.y,
                                tr.w,
                                tr.h,
                                s(9) as f32,
                                ButtonStyle::Aqua,
                                false,
                                false,
                                &t,
                            );
                        }
                        rail_labels.push((
                            tr,
                            lbl,
                            if act {
                                t.text_on_accent
                            } else {
                                t.text_secondary
                            },
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            5,
                        ));
                        push_rail_hit(&mut self.hits, tr, Action::GridModeTab(ti as u8));
                    }
                    py += s(28);

                    match self.cfg.grid_mode {
                        GridMode::PixelSize(px_sz) => {
                            py = draw_slider_row(
                                rc,
                                px,
                                py,
                                iw,
                                s(30),
                                "Pixel Size",
                                format!("{px_sz} px"),
                                (px_sz as f32 - 1.0) / 63.0,
                                SliderId::PixelSize,
                                &t,
                                &mut rail_owned,
                                &mut self.hits,
                                rr,
                                hover,
                                modal_open,
                            );
                        }
                        GridMode::TargetWidth(tw) => {
                            py = draw_slider_row(
                                rc,
                                px,
                                py,
                                iw,
                                s(30),
                                "Grid Width",
                                format!("{tw} px"),
                                (tw as f32 - 16.0) / (4096.0 - 16.0),
                                SliderId::GridWidth,
                                &t,
                                &mut rail_owned,
                                &mut self.hits,
                                rr,
                                hover,
                                modal_open,
                            );
                        }
                    }

                    let sw = (iw - s(8)) / 3;
                    for (i, sh) in [PixelShape::Square, PixelShape::Round, PixelShape::Diamond]
                        .iter()
                        .enumerate()
                    {
                        let sr = RectI::new(px + i as i32 * (sw + s(4)), py, sw, s(24));
                        let act = self.cfg.pixel_shape == *sh;
                        rc.draw_gloss_button(
                            sr.x,
                            sr.y,
                            sr.w,
                            sr.h,
                            s(7) as f32,
                            if act {
                                ButtonStyle::Aqua
                            } else {
                                ButtonStyle::Neutral
                            },
                            is_rail_hover(sr),
                            false,
                            &t,
                        );
                        rail_labels.push((
                            sr,
                            sh.display_name(),
                            if act {
                                t.text_on_accent
                            } else {
                                t.text_primary
                            },
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            5,
                        ));
                        push_rail_hit(&mut self.hits, sr, Action::PixelShape(*sh));
                    }
                    py += s(28);

                    let _ = draw_slider_row(
                        rc,
                        px,
                        py,
                        iw,
                        s(30),
                        "Pixel Gap",
                        format!("{:.0}%", self.cfg.pixel_gap),
                        self.cfg.pixel_gap / 50.0,
                        SliderId::PixelGap,
                        &t,
                        &mut rail_owned,
                        &mut self.hits,
                        rr,
                        hover,
                        modal_open,
                    );
                }
                cy += c1_h + s(10);

                // --- CARD 2: PHOTO ADJUSTMENTS ---
                let p_cfg = &self.cfg.photo;
                let c2_h = card_heights[2];
                rc.draw_glass_card(rr.x, cy, card_w, c2_h, s(14) as f32, false, &t);
                let hdr2 = RectI::new(rr.x, cy, card_w - s(36), s(38));
                let rst2 = RectI::new(rr.x + card_w - s(32), cy + s(7), s(24), s(24));
                rail_owned.push((
                    RectI::new(rr.x + inner_pad, cy, iw - s(30), s(38)),
                    format!(
                        "{}  Photo Adjustments",
                        if self.sec_open[2] { "▾" } else { "▸" }
                    ),
                    t.text_primary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    1,
                ));
                rail_labels.push((
                    rst2,
                    "↺",
                    t.text_secondary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    3,
                ));
                push_rail_hit(&mut self.hits, hdr2, Action::ToggleSection(2));
                push_rail_hit(&mut self.hits, rst2, Action::ResetSection(2));

                if self.sec_open[2] {
                    let mut py = cy + s(40);
                    let px = rr.x + inner_pad;
                    let rh = s(29);
                    let sliders = [
                        (
                            "Exposure",
                            format!("{:+.2} EV", p_cfg.exposure),
                            (p_cfg.exposure + 3.0) / 6.0,
                            SliderId::Exposure,
                        ),
                        (
                            "Brightness",
                            format!("{:+.0}", p_cfg.brightness),
                            (p_cfg.brightness + 100.0) / 200.0,
                            SliderId::Brightness,
                        ),
                        (
                            "Contrast",
                            format!("{:+.0}", p_cfg.contrast),
                            (p_cfg.contrast + 100.0) / 200.0,
                            SliderId::Contrast,
                        ),
                        (
                            "Gamma",
                            format!("{:.2}", p_cfg.gamma),
                            (p_cfg.gamma - 0.1) / 4.9,
                            SliderId::Gamma,
                        ),
                        (
                            "Highlights",
                            format!("{:+.0}", p_cfg.highlights),
                            (p_cfg.highlights + 100.0) / 200.0,
                            SliderId::Highlights,
                        ),
                        (
                            "Shadows",
                            format!("{:+.0}", p_cfg.shadows),
                            (p_cfg.shadows + 100.0) / 200.0,
                            SliderId::Shadows,
                        ),
                        (
                            "Black Point",
                            format!("{:.0}%", p_cfg.black_point),
                            p_cfg.black_point / 95.0,
                            SliderId::BlackPoint,
                        ),
                        (
                            "White Point",
                            format!("{:.0}%", p_cfg.white_point),
                            (p_cfg.white_point - 5.0) / 95.0,
                            SliderId::WhitePoint,
                        ),
                        (
                            "Threshold Bias",
                            format!("{:+.0}", p_cfg.bias),
                            (p_cfg.bias + 100.0) / 200.0,
                            SliderId::Bias,
                        ),
                        (
                            "Pre-Blur",
                            format!("{:.0}", p_cfg.blur),
                            p_cfg.blur / 100.0,
                            SliderId::Blur,
                        ),
                        (
                            "Sharpen",
                            format!("{:.0}", p_cfg.sharpen),
                            p_cfg.sharpen / 100.0,
                            SliderId::Sharpen,
                        ),
                    ];
                    for (name, val, norm, id) in sliders {
                        py = draw_slider_row(
                            rc,
                            px,
                            py,
                            iw,
                            rh,
                            name,
                            val,
                            norm,
                            id,
                            &t,
                            &mut rail_owned,
                            &mut self.hits,
                            rr,
                            hover,
                            modal_open,
                        );
                    }

                    for (lbl, on, act) in [
                        (
                            "R/G/B Channel Mixer",
                            p_cfg.use_channel_mix,
                            Action::ToggleChannelMix,
                        ),
                        (
                            "Linear Light LUT",
                            p_cfg.linear_light,
                            Action::ToggleLinearLight,
                        ),
                        ("Invert Tones", p_cfg.invert, Action::ToggleInvert),
                    ] {
                        let tg = RectI::new(px + iw - s(38), py + s(3), s(38), s(19));
                        rail_labels.push((
                            RectI::new(px, py, iw - s(44), s(25)),
                            lbl,
                            t.text_primary,
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                            2,
                        ));
                        rc.draw_toggle(tg.x, tg.y, tg.w, tg.h, on, &t);
                        push_rail_hit(&mut self.hits, tg, act);
                        py += s(26);
                    }
                    if p_cfg.use_channel_mix {
                        py = draw_slider_row(
                            rc,
                            px,
                            py,
                            iw,
                            s(28),
                            "Red Mix",
                            format!("{:.0}%", p_cfg.channel_mix[0]),
                            (p_cfg.channel_mix[0] + 100.0) / 300.0,
                            SliderId::MixR,
                            &t,
                            &mut rail_owned,
                            &mut self.hits,
                            rr,
                            hover,
                            modal_open,
                        );
                        py = draw_slider_row(
                            rc,
                            px,
                            py,
                            iw,
                            s(28),
                            "Green Mix",
                            format!("{:.0}%", p_cfg.channel_mix[1]),
                            (p_cfg.channel_mix[1] + 100.0) / 300.0,
                            SliderId::MixG,
                            &t,
                            &mut rail_owned,
                            &mut self.hits,
                            rr,
                            hover,
                            modal_open,
                        );
                        let _ = draw_slider_row(
                            rc,
                            px,
                            py,
                            iw,
                            s(28),
                            "Blue Mix",
                            format!("{:.0}%", p_cfg.channel_mix[2]),
                            (p_cfg.channel_mix[2] + 100.0) / 300.0,
                            SliderId::MixB,
                            &t,
                            &mut rail_owned,
                            &mut self.hits,
                            rr,
                            hover,
                            modal_open,
                        );
                    }
                }
                cy += c2_h + s(10);

                // --- CARD 3: OUTPUT & EXPORT ---
                let exp_running = self
                    .export_status
                    .lock()
                    .map(|st| (st.running, st.frac, st.message.clone()))
                    .unwrap_or((false, 0.0, String::new()));
                let c3_h = card_heights[3];
                rc.draw_glass_card(rr.x, cy, card_w, c3_h, s(14) as f32, false, &t);
                let hdr3 = RectI::new(rr.x, cy, card_w - s(36), s(38));
                let rst3 = RectI::new(rr.x + card_w - s(32), cy + s(7), s(24), s(24));
                rail_owned.push((
                    RectI::new(rr.x + inner_pad, cy, iw - s(30), s(38)),
                    format!(
                        "{}  Output & Export",
                        if self.sec_open[3] { "▾" } else { "▸" }
                    ),
                    t.text_primary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    1,
                ));
                rail_labels.push((
                    rst3,
                    "↺",
                    t.text_secondary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    3,
                ));
                push_rail_hit(&mut self.hits, hdr3, Action::ToggleSection(3));
                push_rail_hit(&mut self.hits, rst3, Action::ResetSection(3));

                if self.sec_open[3] {
                    let mut py = cy + s(40);
                    let px = rr.x + inner_pad;

                    let s_w = (iw - s(16)) / 5;
                    let active_s = match self.cfg.output_sizing {
                        OutputSizing::Native => 0,
                        OutputSizing::Scale(m) if (m - 0.5).abs() < 0.05 => 1,
                        OutputSizing::Scale(m) if (m - 1.0).abs() < 0.05 => 2,
                        OutputSizing::Scale(m) if (m - 2.0).abs() < 0.05 => 3,
                        OutputSizing::Scale(m) if (m - 4.0).abs() < 0.05 => 4,
                        _ => 0,
                    };
                    for (i, lbl) in ["Native", "0.5×", "1×", "2×", "4×"].iter().enumerate() {
                        let br = RectI::new(px + i as i32 * (s_w + s(4)), py, s_w, s(23));
                        let act = active_s == i;
                        rc.draw_gloss_button(
                            br.x,
                            br.y,
                            br.w,
                            br.h,
                            s(7) as f32,
                            if act {
                                ButtonStyle::Aqua
                            } else {
                                ButtonStyle::Neutral
                            },
                            is_rail_hover(br),
                            false,
                            &t,
                        );
                        rail_labels.push((
                            br,
                            lbl,
                            if act {
                                t.text_on_accent
                            } else {
                                t.text_primary
                            },
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            5,
                        ));
                        push_rail_hit(&mut self.hits, br, Action::OutputScale(i as u8));
                    }
                    py += s(30);

                    let is_video = self
                        .media
                        .as_ref()
                        .is_some_and(|m| m.kind == MediaKind::Video);
                    if is_video {
                        let vq = [
                            ("Lossless", 0u8),
                            ("FFV1", 1),
                            ("4:4:4", 2),
                            ("MP4", 3),
                            ("GIF", 4),
                        ];
                        let active_q = match self.cfg.video_quality {
                            VideoQuality::Lossless => 0,
                            VideoQuality::Archive => 1,
                            VideoQuality::High444 => 2,
                            VideoQuality::Compat => 3,
                            VideoQuality::Gif { .. } => 4,
                        };
                        let vw_b = (iw - s(16)) / 5;
                        for (i, (lbl, idx)) in vq.iter().enumerate() {
                            let br = RectI::new(px + i as i32 * (vw_b + s(4)), py, vw_b, s(24));
                            let act = active_q == *idx;
                            rc.draw_gloss_button(
                                br.x,
                                br.y,
                                br.w,
                                br.h,
                                s(7) as f32,
                                if act {
                                    ButtonStyle::Aqua
                                } else {
                                    ButtonStyle::Neutral
                                },
                                is_rail_hover(br),
                                false,
                                &t,
                            );
                            rail_labels.push((
                                br,
                                lbl,
                                if act {
                                    t.text_on_accent
                                } else {
                                    t.text_primary
                                },
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                                5,
                            ));
                            push_rail_hit(&mut self.hits, br, Action::VideoQuality(*idx));
                        }
                    } else {
                        let fmts = [("Auto", 0u8), ("Match", 1), ("PNG", 2), ("GIF", 3)];
                        let active_f = match self.cfg.output_format {
                            OutputFormat::Auto => 0,
                            OutputFormat::Match => 1,
                            OutputFormat::Png => 2,
                            OutputFormat::Gif => 3,
                        };
                        let fw_b = (iw - s(12)) / 4;
                        for (i, (lbl, idx)) in fmts.iter().enumerate() {
                            let br = RectI::new(px + i as i32 * (fw_b + s(4)), py, fw_b, s(24));
                            let act = active_f == *idx;
                            rc.draw_gloss_button(
                                br.x,
                                br.y,
                                br.w,
                                br.h,
                                s(7) as f32,
                                if act {
                                    ButtonStyle::Aqua
                                } else {
                                    ButtonStyle::Neutral
                                },
                                is_rail_hover(br),
                                false,
                                &t,
                            );
                            rail_labels.push((
                                br,
                                lbl,
                                if act {
                                    t.text_on_accent
                                } else {
                                    t.text_primary
                                },
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                                5,
                            ));
                            push_rail_hit(&mut self.hits, br, Action::OutputFormatBtn(*idx));
                        }
                    }
                    py += s(30);

                    let tg = RectI::new(px + iw - s(38), py + s(2), s(38), s(19));
                    rail_labels.push((
                        RectI::new(px, py, iw - s(44), s(24)),
                        "Preserve Alpha (RGBA)",
                        t.text_primary,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                        2,
                    ));
                    rc.draw_toggle(
                        tg.x,
                        tg.y,
                        tg.w,
                        tg.h,
                        matches!(self.cfg.alpha_mode, AlphaMode::PreserveAlpha),
                        &t,
                    );
                    push_rail_hit(&mut self.hits, tg, Action::ToggleAlpha);
                    py += s(28);

                    let preview_out = self
                        .media
                        .as_ref()
                        .map(|m| {
                            let (p, _) = resolve_output_path(&m.path, None, m.kind, &self.cfg);
                            p.file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default()
                        })
                        .unwrap_or_else(|| "Select a file to export".into());
                    rail_owned.push((
                        RectI::new(px, py, iw, s(18)),
                        format!("Output: {preview_out}"),
                        t.text_secondary,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        5,
                    ));
                    py += s(22);

                    if exp_running.0 {
                        let pb = RectI::new(px, py + s(3), iw - s(76), s(14));
                        rc.draw_progress_bar(pb.x, pb.y, pb.w, pb.h, exp_running.1, &t);
                        // BUG-GUI-15 fix: display live % and fps next to progress bar!
                        rail_owned.push((
                            RectI::new(px, py + s(19), iw - s(76), s(16)),
                            format!(
                                "{:.0}%  ·  {}",
                                (exp_running.1 * 100.0).clamp(0.0, 100.0),
                                exp_running.2
                            ),
                            t.text_secondary,
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                            5,
                        ));
                        let cn = RectI::new(px + iw - s(68), py, s(68), s(34));
                        rc.draw_gloss_button(
                            cn.x,
                            cn.y,
                            cn.w,
                            cn.h,
                            s(10) as f32,
                            ButtonStyle::Neutral,
                            is_rail_hover(cn),
                            false,
                            &t,
                        );
                        rail_labels.push((
                            cn,
                            "Cancel",
                            t.text_primary,
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            3,
                        ));
                        push_rail_hit(&mut self.hits, cn, Action::CancelExport);
                    } else {
                        let exp_r = RectI::new(px, py, iw, s(36));
                        rc.draw_gloss_button(
                            exp_r.x,
                            exp_r.y,
                            exp_r.w,
                            exp_r.h,
                            s(12) as f32,
                            ButtonStyle::Emerald,
                            is_rail_hover(exp_r),
                            false,
                            &t,
                        );
                        rail_labels.push((
                            exp_r,
                            "Export Lossless Output  (Ctrl+E)",
                            t.text_on_accent,
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            3,
                        ));
                        push_rail_hit(&mut self.hits, exp_r, Action::Export);
                    }
                }

                // BUG-GUI-05 fix: sleek draggable inset glass scrollbar when scrollable!
                if show_scrollbar {
                    let sb_w = s(6);
                    let sb_x = rr.x + rr.w - sb_w - s(1);
                    let sb_r = RectI::new(sb_x, rr.y + s(4), sb_w, rr.h - s(8));
                    rc.draw_rounded_rect(
                        sb_r.x,
                        sb_r.y,
                        sb_r.w,
                        sb_r.h,
                        (sb_w as f32) * 0.5,
                        t.pill_track,
                        None,
                        0.0,
                    );
                    let vis_ratio = (rr.h as f32 / content_h.max(1) as f32).clamp(0.12, 1.0);
                    let thumb_h = ((sb_r.h as f32 * vis_ratio).round() as i32).max(s(28));
                    let travel = (sb_r.h - thumb_h).max(1);
                    let scroll_frac = self.rail_scroll as f32 / self.rail_max_scroll.max(1) as f32;
                    let thumb_y = sb_r.y + (travel as f32 * scroll_frac).round() as i32;
                    let thumb_r = RectI::new(sb_r.x, thumb_y, sb_r.w, thumb_h);
                    rc.draw_gloss_button(
                        thumb_r.x,
                        thumb_r.y,
                        thumb_r.w,
                        thumb_r.h,
                        (sb_w as f32) * 0.5,
                        ButtonStyle::Aqua,
                        self.dragging_scrollbar.is_some() || is_rail_hover(thumb_r),
                        false,
                        &t,
                    );
                    self.scrollbar_rect = sb_r;
                    self.scrollbar_thumb_rect = thumb_r;
                    self.hits.push(HitRegion {
                        rect: RectI::new(sb_r.x - s(3), sb_r.y, sb_r.w + s(6), sb_r.h),
                        action: Action::ScrollbarTrack,
                    });
                } else {
                    self.scrollbar_rect = RectI::new(0, 0, 0, 0);
                    self.scrollbar_thumb_rect = RectI::new(0, 0, 0, 0);
                }
            });

            // ---- 2. VIEWPORT CANVAS ----
            c.draw_rounded_rect(
                vp_x,
                vp_y,
                vp_w,
                vp_h,
                s(14) as f32,
                RgbaF::rgb(
                    t.canvas_surround.r,
                    t.canvas_surround.g,
                    t.canvas_surround.b,
                ),
                Some(t.canvas_border),
                1.0,
            );
            if self.media.is_some() {
                if let Some((vx, vy, vw, vh, ix0, iy0, rw, rh, left, top, draw_w, draw_h)) =
                    vp_draw_geom
                {
                    c.with_clip(vp_x + 2, vp_y + 2, vp_w - 4, vp_h - 4, |cv| {
                        cv.blit_cached_viewport_compare(
                            (vx, vy, vw, vh),
                            ix0,
                            iy0,
                            rw,
                            rh,
                            &self.vp_orig_bgra,
                            &self.vp_dither_bgra,
                            left,
                            top,
                            draw_w,
                            draw_h,
                            self.view_mode,
                            self.split_pos,
                            &t,
                        );
                    });
                }
                let draft_tag = if self.dither_is_draft { " (draft)" } else { "" };
                let z_txt = format!(
                    "{:.0}% · {} · {:.1} ms{draft_tag}",
                    self.zoom * 100.0,
                    self.cfg.algorithm.display_name(),
                    self.last_dither_ms
                );
                let pill_w = s(272).min(vp_w - s(24));
                let pill_h = s(24);
                let pill_r = RectI::new(
                    vp_x + vp_w - pill_w - s(10),
                    vp_y + vp_h - pill_h - s(10),
                    pill_w,
                    pill_h,
                );
                c.draw_glass_card(
                    pill_r.x,
                    pill_r.y,
                    pill_r.w,
                    pill_r.h,
                    s(12) as f32,
                    true,
                    &t,
                );
                chrome_owned.push((
                    pill_r,
                    z_txt,
                    t.text_primary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    5,
                ));

                if self.view_mode == 1 {
                    let lbl_h = s(20);
                    let br = RectI::new(vp_x + s(12), vp_y + s(12), s(62), lbl_h);
                    let ar = RectI::new(vp_x + vp_w - s(74), vp_y + s(12), s(62), lbl_h);
                    c.draw_glass_card(br.x, br.y, br.w, br.h, s(10) as f32, true, &t);
                    c.draw_glass_card(ar.x, ar.y, ar.w, ar.h, s(10) as f32, true, &t);
                    chrome_labels.push((
                        br,
                        "Before",
                        t.text_primary,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        5,
                    ));
                    chrome_labels.push((
                        ar,
                        "After",
                        t.text_primary,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        5,
                    ));
                }
            } else {
                let ew = s(360);
                let eh = s(120);
                let ex = vp_x + (vp_w - ew) / 2;
                let ey = vp_y + (vp_h - eh) / 2;
                c.draw_glass_card(ex, ey, ew, eh, s(18) as f32, true, &t);
                chrome_labels.push((
                    RectI::new(ex, ey + s(24), ew, s(28)),
                    "Welcome to Duotone Studio",
                    t.text_primary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    1,
                ));
                chrome_labels.push((
                    RectI::new(ex + s(20), ey + s(58), ew - s(40), s(36)),
                    "Drag & drop an Image, GIF, or Video — or click Open...",
                    t.text_secondary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    2,
                ));
            }

            if let Some((ref msg, _)) = self.status_toast {
                let tw = s(330).min(vp_w - s(24));
                let th = s(28);
                let tr = RectI::new(vp_x + s(12), vp_y + vp_h - th - s(10), tw, th);
                c.draw_glass_card(tr.x, tr.y, tr.w, tr.h, s(14) as f32, true, &t);
                chrome_owned.push((
                    tr,
                    msg.clone(),
                    t.badge_text,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    5,
                ));
            }

            // ---- 3. DOCKED TRANSPORT BAR ----
            if has_transport && let Some(ref m) = self.media {
                let ty = vp_y + vp_h + trans_gap;
                c.draw_glass_card(vp_x, ty, vp_w, trans_h, s(14) as f32, true, &t);
                let p_orb = RectI::new(vp_x + s(10), ty + (trans_h - s(38)) / 2, s(38), s(38));
                c.draw_gloss_button(
                    p_orb.x,
                    p_orb.y,
                    p_orb.w,
                    p_orb.h,
                    s(19) as f32,
                    ButtonStyle::Emerald,
                    is_hover(p_orb),
                    false,
                    &t,
                );
                chrome_labels.push((
                    p_orb,
                    if m.playing { "❚❚" } else { "▶" },
                    t.text_on_accent,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    3,
                ));
                self.hits.push(HitRegion {
                    rect: p_orb,
                    action: Action::PlayPause,
                });

                let loop_r = RectI::new(
                    vp_x + vp_w - s(64),
                    ty + (trans_h - s(28)) / 2,
                    s(52),
                    s(28),
                );
                c.draw_gloss_button(
                    loop_r.x,
                    loop_r.y,
                    loop_r.w,
                    loop_r.h,
                    s(10) as f32,
                    if m.looping {
                        ButtonStyle::Aqua
                    } else {
                        ButtonStyle::Neutral
                    },
                    is_hover(loop_r),
                    false,
                    &t,
                );
                chrome_labels.push((
                    loop_r,
                    "Loop",
                    if m.looping {
                        t.text_on_accent
                    } else {
                        t.text_primary
                    },
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    5,
                ));
                self.hits.push(HitRegion {
                    rect: loop_r,
                    action: Action::ToggleLoop,
                });

                let scrub_x = p_orb.x + p_orb.w + s(14);
                let scrub_w = (loop_r.x - s(14) - scrub_x).max(s(80));
                let scrub_r = RectI::new(scrub_x, ty + s(10), scrub_w, s(20));
                c.draw_liquid_slider(
                    scrub_r.x,
                    scrub_r.y,
                    scrub_r.w,
                    scrub_r.h,
                    m.progress_fraction(),
                    is_hover(scrub_r),
                    &t,
                );
                self.scrubber_rect = scrub_r;
                self.hits.push(HitRegion {
                    rect: scrub_r,
                    action: Action::Scrubber,
                });

                chrome_owned.push((
                    RectI::new(scrub_x, ty + s(32), scrub_w, s(18)),
                    m.timecode_text(),
                    t.text_secondary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    6,
                ));
            }

            // ---- 4. TOP GLASS BAR (drawn AFTER right rail so scrolled items NEVER bleed over!) ----
            let bar = RectI::new(pad, pad / 2, self.win_w - pad * 2, top_h - pad / 2);
            c.draw_glass_card(bar.x, bar.y, bar.w, bar.h, s(14) as f32, true, &t);

            let orb_r = s(13) as f32;
            let orb_cx = bar.x + s(24);
            let orb_cy = bar.y + bar.h / 2;
            c.draw_brand_orb(orb_cx as f32, orb_cy as f32, orb_r);

            let btn_h = s(30);
            let btn_y = bar.y + (bar.h - btn_h) / 2;
            let mut rx = bar.x + bar.w - s(12);

            let open_r = RectI::new(rx - s(80), btn_y, s(80), btn_h);
            c.draw_gloss_button(
                open_r.x,
                open_r.y,
                open_r.w,
                open_r.h,
                s(10) as f32,
                ButtonStyle::Aqua,
                is_hover(open_r),
                false,
                &t,
            );
            chrome_labels.push((
                open_r,
                "Open...",
                t.text_on_accent,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                3,
            ));
            self.hits.push(HitRegion {
                rect: open_r,
                action: Action::Open,
            });
            rx = open_r.x - s(8);

            let th_r = RectI::new(rx - s(64), btn_y, s(64), btn_h);
            c.draw_gloss_button(
                th_r.x,
                th_r.y,
                th_r.w,
                th_r.h,
                s(10) as f32,
                ButtonStyle::Neutral,
                is_hover(th_r),
                false,
                &t,
            );
            chrome_labels.push((
                th_r,
                if t.kind == ThemeKind::CrystalSky {
                    "Dark"
                } else {
                    "Sky"
                },
                t.text_primary,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                3,
            ));
            self.hits.push(HitRegion {
                rect: th_r,
                action: Action::ToggleTheme,
            });
            rx = th_r.x - s(8);

            let rst_r = RectI::new(rx - s(76), btn_y, s(76), btn_h);
            c.draw_gloss_button(
                rst_r.x,
                rst_r.y,
                rst_r.w,
                rst_r.h,
                s(10) as f32,
                ButtonStyle::Neutral,
                is_hover(rst_r),
                false,
                &t,
            );
            chrome_labels.push((
                rst_r,
                "↺ Reset",
                t.text_primary,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                3,
            ));
            self.hits.push(HitRegion {
                rect: rst_r,
                action: Action::ResetAll,
            });
            rx = rst_r.x - s(8);

            let fit_r = RectI::new(rx - s(40), btn_y, s(40), btn_h);
            c.draw_gloss_button(
                fit_r.x,
                fit_r.y,
                fit_r.w,
                fit_r.h,
                s(9) as f32,
                if self.fit_mode {
                    ButtonStyle::Aqua
                } else {
                    ButtonStyle::Neutral
                },
                is_hover(fit_r),
                false,
                &t,
            );
            chrome_labels.push((
                fit_r,
                "Fit",
                if self.fit_mode {
                    t.text_on_accent
                } else {
                    t.text_primary
                },
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                5,
            ));
            self.hits.push(HitRegion {
                rect: fit_r,
                action: Action::ZoomFit,
            });
            rx = fit_r.x - s(5);

            let z1_r = RectI::new(rx - s(38), btn_y, s(38), btn_h);
            let is_1to1 = !self.fit_mode && (self.zoom - 1.0).abs() < 0.02;
            c.draw_gloss_button(
                z1_r.x,
                z1_r.y,
                z1_r.w,
                z1_r.h,
                s(9) as f32,
                if is_1to1 {
                    ButtonStyle::Aqua
                } else {
                    ButtonStyle::Neutral
                },
                is_hover(z1_r),
                false,
                &t,
            );
            chrome_labels.push((
                z1_r,
                "1:1",
                if is_1to1 {
                    t.text_on_accent
                } else {
                    t.text_primary
                },
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                5,
            ));
            self.hits.push(HitRegion {
                rect: z1_r,
                action: Action::Zoom1to1,
            });
            rx = z1_r.x - s(10);

            let seg_w = s(174);
            let seg_r = RectI::new(rx - seg_w, btn_y, seg_w, btn_h);
            c.draw_rounded_rect(
                seg_r.x,
                seg_r.y,
                seg_r.w,
                seg_r.h,
                s(15) as f32,
                t.pill_track,
                Some(t.glass_border),
                1.0,
            );
            let each_w = seg_r.w / 3;
            for (idx, name) in ["Before", "Split", "After"].iter().enumerate() {
                let sr = RectI::new(
                    seg_r.x + idx as i32 * each_w + 2,
                    seg_r.y + 2,
                    each_w - 4,
                    seg_r.h - 4,
                );
                let active = self.view_mode == idx as u8;
                if active {
                    c.draw_gloss_button(
                        sr.x,
                        sr.y,
                        sr.w,
                        sr.h,
                        s(12) as f32,
                        ButtonStyle::Aqua,
                        false,
                        false,
                        &t,
                    );
                }
                chrome_labels.push((
                    sr,
                    name,
                    if active {
                        t.text_on_accent
                    } else {
                        t.text_secondary
                    },
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    5,
                ));
                self.hits.push(HitRegion {
                    rect: sr,
                    action: Action::ViewMode(idx as u8),
                });
            }

            let title_x = bar.x + s(44);
            let title_w = (seg_r.x - s(8) - title_x).min(s(92));
            if title_w >= s(40) {
                chrome_labels.push((
                    RectI::new(title_x, bar.y, title_w, bar.h),
                    "DUOTONE",
                    t.text_primary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    0,
                ));
            }

            let info_x = bar.x + s(138);
            let avail_right = seg_r.x - s(14);
            if let Some(ref m) = self.media {
                let fname = m
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let kind_lbl = match m.kind {
                    MediaKind::Image => "IMAGE",
                    MediaKind::Gif => "GIF",
                    MediaKind::Video => "VIDEO",
                };
                // Show TRUE native dimensions in badge (`BUG-GUI-16` fix!).
                let badge = format!("{kind_lbl} · {}×{}", m.native_width, m.native_height);
                let badge_w = s(132);
                let badge_h = s(22);
                let badge_y = bar.y + (bar.h - badge_h) / 2;
                let total_gap = (avail_right - info_x).max(0);
                if total_gap > badge_w + s(70) {
                    let name_w = (total_gap - badge_w - s(10)).max(s(60));
                    chrome_owned.push((
                        RectI::new(info_x, bar.y, name_w, bar.h),
                        fname,
                        t.text_secondary,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        2,
                    ));
                    let bx = avail_right - badge_w;
                    c.draw_rounded_rect(
                        bx,
                        badge_y,
                        badge_w,
                        badge_h,
                        s(11) as f32,
                        t.badge_fill,
                        Some(t.glass_border),
                        1.0,
                    );
                    chrome_owned.push((
                        RectI::new(bx, badge_y, badge_w, badge_h),
                        badge,
                        t.badge_text,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        5,
                    ));
                } else if total_gap > s(50) {
                    chrome_owned.push((
                        RectI::new(info_x, bar.y, total_gap, bar.h),
                        fname,
                        t.text_secondary,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        2,
                    ));
                }
            } else if avail_right > info_x + s(80) {
                chrome_labels.push((
                    RectI::new(info_x, bar.y, avail_right - info_x, bar.h),
                    "Drop Image, GIF, or Video",
                    t.text_secondary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    2,
                ));
            }

            // ---- 5. GROUPED 18-ALGORITHM PICKER MODAL OVERLAY ----
            if self.algo_picker_open {
                let pw = s(580).min(self.win_w - s(40));
                let ph = s(360).min(self.win_h - s(80));
                let px = (self.win_w - pw) / 2;
                let py = (self.win_h - ph) / 2;
                c.draw_rounded_rect(
                    0,
                    0,
                    self.win_w,
                    self.win_h,
                    0.0,
                    RgbaF::new(10, 25, 45, 78),
                    None,
                    0.0,
                );
                self.hits.push(HitRegion {
                    rect: RectI::new(0, 0, self.win_w, self.win_h),
                    action: Action::CloseAlgoPicker,
                });
                c.draw_glass_card(px, py, pw, ph, s(18) as f32, true, &t);
                // BUG-GUI-09 fix: clicking modal whitespace does NOT dismiss modal!
                self.hits.push(HitRegion {
                    rect: RectI::new(px, py, pw, ph),
                    action: Action::ModalConsume,
                });
                modal_labels.push((
                    RectI::new(px + s(18), py + s(10), pw - s(80), s(28)),
                    "Choose Dithering Algorithm (18 Pure-Rust Kernels)",
                    t.text_primary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    1,
                ));
                let cl_r = RectI::new(px + pw - s(40), py + s(10), s(26), s(26));
                c.draw_gloss_button(
                    cl_r.x,
                    cl_r.y,
                    cl_r.w,
                    cl_r.h,
                    s(8) as f32,
                    ButtonStyle::Neutral,
                    cl_r.contains(hover.0, hover.1),
                    false,
                    &t,
                );
                modal_labels.push((
                    cl_r,
                    "×",
                    t.text_primary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    1,
                ));
                self.hits.push(HitRegion {
                    rect: cl_r,
                    action: Action::CloseAlgoPicker,
                });

                let groups: &[(&str, &[Algorithm])] = &[
                    ("Ordered / Video-Stable", &Algorithm::ALL[0..6]),
                    ("Error Diffusion", &Algorithm::ALL[6..17]),
                    ("Space-Filling", &Algorithm::ALL[17..18]),
                ];
                let mut gy = py + s(46);
                let col_n = 3usize;
                let cw_a = (pw - s(44)) / col_n as i32;
                for (gname, list) in groups {
                    modal_labels.push((
                        RectI::new(px + s(18), gy, pw - s(36), s(18)),
                        gname,
                        t.text_secondary,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                        5,
                    ));
                    gy += s(20);
                    for (i, &algo) in list.iter().enumerate() {
                        let col = (i % col_n) as i32;
                        let row = (i / col_n) as i32;
                        let ar = RectI::new(
                            px + s(16) + col * (cw_a + s(6)),
                            gy + row * s(30),
                            cw_a,
                            s(25),
                        );
                        let sel = self.cfg.algorithm == algo;
                        c.draw_gloss_button(
                            ar.x,
                            ar.y,
                            ar.w,
                            ar.h,
                            s(8) as f32,
                            if sel {
                                ButtonStyle::Aqua
                            } else {
                                ButtonStyle::Neutral
                            },
                            ar.contains(hover.0, hover.1),
                            false,
                            &t,
                        );
                        modal_labels.push((
                            ar,
                            algo.display_name(),
                            if sel {
                                t.text_on_accent
                            } else {
                                t.text_primary
                            },
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            5,
                        ));
                        self.hits.push(HitRegion {
                            rect: ar,
                            action: Action::SelectAlgo(algo),
                        });
                    }
                    let rows = list.len().div_ceil(col_n) as i32;
                    gy += rows * s(30) + s(8);
                }
            }
        }

        // Pass 2: Strictly layered ClearType Segoe UI text rendering (`BUG-GUI-01` IRONCLAD FIX!).
        let pick_font = |id: u8| match id {
            0 => self.fonts.brand.0,
            1 => self.fonts.title.0,
            2 => self.fonts.body.0,
            3 => self.fonts.body_bold.0,
            5 => self.fonts.small_bold.0,
            6 => self.fonts.mono.0,
            _ => self.fonts.small.0,
        };
        let hdc = self.surface.dc.0;

        // Layer 1: Right Rail labels STRICTLY clipped to `self.rail_rect` via RAII `DcClipGuard`!
        {
            let _clip = DcClipGuard::new(hdc, rr.x, rr.y, rr.w, rr.h);
            for (r, txt, col, flags, fid) in rail_labels {
                if r.y + r.h > rr.y && r.y < rr.y + rr.h {
                    draw_text_cleartype(hdc, pick_font(fid), txt, r.x, r.y, r.w, r.h, col, flags);
                }
            }
            for (r, txt, col, flags, fid) in rail_owned {
                if r.y + r.h > rr.y && r.y < rr.y + rr.h {
                    draw_text_cleartype(hdc, pick_font(fid), &txt, r.x, r.y, r.w, r.h, col, flags);
                }
            }
        }

        // Layer 2: Top Bar, Viewport & Transport labels (always crisp above clipped rail!).
        for (r, txt, col, flags, fid) in chrome_labels {
            draw_text_cleartype(hdc, pick_font(fid), txt, r.x, r.y, r.w, r.h, col, flags);
        }
        for (r, txt, col, flags, fid) in chrome_owned {
            draw_text_cleartype(hdc, pick_font(fid), &txt, r.x, r.y, r.w, r.h, col, flags);
        }

        // Layer 3: Modal overlay labels on top.
        for (r, txt, col, flags, fid) in modal_labels {
            draw_text_cleartype(hdc, pick_font(fid), txt, r.x, r.y, r.w, r.h, col, flags);
        }

        // Present to window DC.
        unsafe {
            BitBlt(dest_hdc, 0, 0, self.win_w, self.win_h, hdc, 0, 0, SRCCOPY);
        }

        if !self.smoke_shot_taken
            && let Some(ref shot_path) = self.smoke.screenshot.clone()
        {
            let delay = if self.smoke.play { 260 } else { 120 };
            if self.start_time.elapsed().as_millis() as u64 >= delay {
                self.capture_screenshot(shot_path);
                self.smoke_shot_taken = true;
            }
        }
    }

    fn capture_screenshot(&self, path: &Path) {
        let bgra = self.surface.pixels();
        let w = self.win_w as usize;
        let h = self.win_h as usize;
        if bgra.len() < w * h * 4 || w == 0 || h == 0 {
            return;
        }
        let mut rgb = Vec::with_capacity(w * h * 3);
        for px in bgra[..w * h * 4].as_chunks::<4>().0 {
            rgb.push(px[2]);
            rgb.push(px[1]);
            rgb.push(px[0]);
        }
        if let Ok(png) = encode_rgb_png(self.win_w as u32, self.win_h as u32, &rgb) {
            let _ = write_png_file(path, &png);
        }
    }

    pub(crate) fn on_mouse_down(&mut self, x: i32, y: i32) {
        // Cancel active hex edit if clicking elsewhere.
        if self.hex_edit.is_some() {
            let clicked_hex = self
                .hits
                .iter()
                .rev()
                .find(|h| h.rect.contains(x, y))
                .is_some_and(|h| matches!(h.action, Action::EditInkHex | Action::EditPaperHex));
            if !clicked_hex {
                self.commit_hex_edit();
            }
        }

        for hr in self.hits.iter().rev() {
            if hr.rect.contains(x, y) {
                let action = hr.action;
                let rect = hr.rect;
                self.handle_action(action, rect, x, y);
                return;
            }
        }

        if self.vp_rect.contains(x, y)
            && let Some(ref m) = self.media
        {
            let (vx, _vy, vw, _vh) = (
                self.vp_rect.x + 4,
                self.vp_rect.y + 4,
                self.vp_rect.w - 8,
                self.vp_rect.h - 8,
            );
            let draw_w = (m.width as f32 * self.zoom).round().max(1.0);
            let left = vx as f32 + (vw as f32 - draw_w) * 0.5 + self.pan_x;
            let split_x = compute_split_x(left, draw_w, vx, vw, self.split_pos);
            if self.view_mode == 1 && (x - split_x).abs() <= self.s(18) {
                self.dragging_split = true;
                unsafe { SetCapture(self.hwnd) };
                return;
            }
            self.dragging_pan = true;
            self.pan_anchor = (x, y, self.pan_x, self.pan_y);
            unsafe { SetCapture(self.hwnd) };
        }
    }

    pub(crate) fn on_mouse_move(&mut self, x: i32, y: i32) {
        self.hover_pos = (x, y);
        if !self.tracking_leave && !self.hwnd.is_null() {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe { TrackMouseEvent(&mut tme) };
            self.tracking_leave = true;
        }

        if let Some((sid, rect)) = self.active_slider {
            // BUG-GUI-13 fix: map norm against exact inset track `[tx .. tx + tw]`!
            let tx = rect.x + SLIDER_TRACK_PAD;
            let tw = (rect.w - SLIDER_TRACK_PAD * 2).max(1);
            let norm = ((x - tx) as f32 / tw as f32).clamp(0.0, 1.0);
            self.apply_slider(sid, norm, true);
            return;
        }
        if let Some((start_y, start_scroll)) = self.dragging_scrollbar {
            let travel = (self.scrollbar_rect.h - self.scrollbar_thumb_rect.h).max(1);
            let dy = y - start_y;
            let next = start_scroll
                + (dy as f32 * self.rail_max_scroll as f32 / travel as f32).round() as i32;
            let clamped = next.clamp(0, self.rail_max_scroll);
            if clamped != self.rail_scroll {
                self.rail_scroll = clamped;
                self.invalidate();
            }
            return;
        }
        if self.dragging_scrubber {
            let tx = self.scrubber_rect.x + SLIDER_TRACK_PAD;
            let tw = (self.scrubber_rect.w - SLIDER_TRACK_PAD * 2).max(1);
            let norm = ((x - tx) as f32 / tw as f32).clamp(0.0, 1.0);
            if let Some(ref mut m) = self.media {
                m.seek_fraction(norm);
                self.vp_orig_key = None;
                self.request_dither(false);
                self.invalidate();
            }
            return;
        }
        if self.dragging_split
            && let Some(ref m) = self.media
        {
            let draw_w = (m.width as f32 * self.zoom).round().max(1.0);
            let vx = self.vp_rect.x + 4;
            let vw = self.vp_rect.w - 8;
            let left = vx as f32 + (vw as f32 - draw_w) * 0.5 + self.pan_x;
            self.split_pos = ((x as f32 - left) / draw_w).clamp(0.02, 0.98);
            self.invalidate();
            return;
        }
        if self.dragging_pan {
            self.pan_x = self.pan_anchor.2 + (x - self.pan_anchor.0) as f32;
            self.pan_y = self.pan_anchor.3 + (y - self.pan_anchor.1) as f32;
            self.invalidate();
            return;
        }

        // BUG-GUI-04 fix: only repaint when hover target actually changes!
        let next_action = self
            .hits
            .iter()
            .rev()
            .find(|h| h.rect.contains(x, y))
            .map(|h| h.action);
        let next_split = !self.algo_picker_open && self.is_over_split(x, y);
        if next_action != self.hovered_action || next_split != self.hovered_split {
            self.hovered_action = next_action;
            self.hovered_split = next_split;
            self.invalidate();
        }
    }

    pub(crate) fn on_mouse_leave(&mut self) {
        self.tracking_leave = false;
        self.hover_pos = (-1, -1);
        if self.hovered_action.is_some() || self.hovered_split {
            self.hovered_action = None;
            self.hovered_split = false;
            self.invalidate();
        }
    }

    pub(crate) fn on_mouse_up(&mut self) {
        let was_slider_draft = self.active_slider.is_some() && self.dither_is_draft;
        self.active_slider = None;
        self.dragging_split = false;
        self.dragging_pan = false;
        self.dragging_scrubber = false;
        self.dragging_scrollbar = None;
        unsafe { ReleaseCapture() };
        // Snap seamlessly from draft preview back to exact 1:1 full resolution on release!
        if was_slider_draft {
            self.request_dither(false);
        }
    }

    /// BUG-GUI-02 fix: handle `WM_LBUTTONDBLCLK` on sliders FIRST (before viewport Fit↔1:1)!
    pub(crate) fn on_dblclick(&mut self, x: i32, y: i32) {
        for hr in self.hits.iter().rev() {
            if hr.rect.contains(x, y) {
                if let Action::Slider(sid) = hr.action {
                    self.active_slider = None;
                    unsafe { ReleaseCapture() };
                    self.reset_slider(sid);
                    return;
                }
                if self.algo_picker_open {
                    return;
                }
                break;
            }
        }
        if !self.algo_picker_open && self.vp_rect.contains(x, y) {
            self.fit_mode = !self.fit_mode;
            if !self.fit_mode {
                self.zoom = 1.0;
            }
            self.pan_x = 0.0;
            self.pan_y = 0.0;
            self.invalidate();
        }
    }

    pub(crate) fn on_wheel(&mut self, x: i32, y: i32, delta: i16) {
        // BUG-GUI-07 fix: ignore scroll/zoom while algorithm picker modal is open.
        if self.algo_picker_open {
            return;
        }
        let steps = delta as f32 / 120.0;
        if self.rail_rect.contains(x, y) {
            let next = (self.rail_scroll - (steps * self.s(42) as f32) as i32)
                .clamp(0, self.rail_max_scroll);
            if next != self.rail_scroll {
                self.rail_scroll = next;
                self.invalidate();
            }
            return;
        }
        if self.vp_rect.contains(x, y) {
            self.fit_mode = false;
            let mult = if steps > 0.0 { 1.15f32 } else { 1.0 / 1.15 };
            self.zoom = (self.zoom * mult).clamp(0.05, 16.0);
            self.invalidate();
        }
    }

    pub(crate) fn is_over_split(&self, x: i32, y: i32) -> bool {
        if self.view_mode != 1 || !self.vp_rect.contains(x, y) {
            return false;
        }
        if let Some(ref m) = self.media {
            let vx = self.vp_rect.x + 4;
            let vw = self.vp_rect.w - 8;
            let draw_w = (m.width as f32 * self.zoom).round().max(1.0);
            let left = vx as f32 + (vw as f32 - draw_w) * 0.5 + self.pan_x;
            let split_x = compute_split_x(left, draw_w, vx, vw, self.split_pos);
            return (x - split_x).abs() <= self.s(14);
        }
        false
    }

    // ---- Inline hex editing helpers (`BUG-GUI-11`) ----
    pub(crate) fn on_hex_char(&mut self, c: char) {
        if let Some(ref mut he) = self.hex_edit
            && (c.is_ascii_hexdigit() || c == '#')
            && he.text.len() < 7
        {
            he.text.push(c.to_ascii_uppercase());
            self.invalidate();
        }
    }

    pub(crate) fn hex_backspace(&mut self) {
        if let Some(ref mut he) = self.hex_edit {
            he.text.pop();
            self.invalidate();
        }
    }

    pub(crate) fn hex_paste_clipboard(&mut self) {
        if let Some(txt) = read_clipboard_text(self.hwnd)
            && let Some(ref mut he) = self.hex_edit
        {
            let cleaned: String = txt
                .trim()
                .chars()
                .filter(|c| c.is_ascii_hexdigit() || *c == '#')
                .take(7)
                .collect();
            if !cleaned.is_empty() {
                he.text = cleaned.to_ascii_uppercase();
                self.invalidate();
            }
        }
    }

    pub(crate) fn cancel_hex_edit(&mut self) {
        self.hex_edit = None;
        self.invalidate();
    }

    pub(crate) fn commit_hex_edit(&mut self) {
        let Some(he) = self.hex_edit.take() else {
            return;
        };
        if let Ok(parsed) = Rgb::parse_hex(&he.text)
            && let ColorMode::Duotone { ink, paper } = self.cfg.color_mode
        {
            self.cfg.color_mode = if he.is_ink {
                ColorMode::Duotone { ink: parsed, paper }
            } else {
                ColorMode::Duotone { ink, paper: parsed }
            };
            self.request_dither(false);
        } else {
            self.set_toast(format!("Invalid hex color: {}", he.text));
        }
        self.invalidate();
    }

    fn handle_action(&mut self, action: Action, rect: RectI, x: i32, y: i32) {
        match action {
            Action::ModalConsume => {}
            Action::Open => {
                if let Some(p) = open_file_dialog(self.hwnd) {
                    self.open_media(&p);
                }
            }
            Action::ResetAll => self.reset_all(),
            Action::ToggleTheme => self.toggle_theme(),
            Action::ViewMode(m) => {
                self.view_mode = m;
                self.invalidate();
            }
            Action::ZoomFit => self.zoom_fit(),
            Action::Zoom1to1 => self.zoom_1to1(),
            Action::PlayPause => {
                if let Some(ref mut m) = self.media {
                    m.toggle_play();
                    self.sync_timer();
                    self.invalidate();
                }
            }
            Action::ToggleLoop => {
                if let Some(ref mut m) = self.media {
                    m.looping = !m.looping;
                    self.invalidate();
                }
            }
            Action::Scrubber => {
                self.dragging_scrubber = true;
                unsafe { SetCapture(self.hwnd) };
                let tx = rect.x + SLIDER_TRACK_PAD;
                let tw = (rect.w - SLIDER_TRACK_PAD * 2).max(1);
                let norm = ((x - tx) as f32 / tw as f32).clamp(0.0, 1.0);
                if let Some(ref mut m) = self.media {
                    m.seek_fraction(norm);
                    self.vp_orig_key = None;
                    self.request_dither(false);
                    self.invalidate();
                }
            }
            Action::ScrollbarTrack => {
                if self.scrollbar_thumb_rect.contains(x, y) {
                    self.dragging_scrollbar = Some((y, self.rail_scroll));
                    unsafe { SetCapture(self.hwnd) };
                } else {
                    let frac = ((y - self.scrollbar_rect.y) as f32
                        / self.scrollbar_rect.h.max(1) as f32)
                        .clamp(0.0, 1.0);
                    self.rail_scroll = ((frac * self.rail_max_scroll as f32).round() as i32)
                        .clamp(0, self.rail_max_scroll);
                    self.invalidate();
                }
            }
            Action::ToggleSection(i) => {
                self.sec_open[i as usize] = !self.sec_open[i as usize];
                self.invalidate();
            }
            Action::ResetSection(i) => {
                match i {
                    0 => self.cfg.color_mode = ColorMode::default(),
                    1 => {
                        let scale = self
                            .media
                            .as_ref()
                            .map(|m| {
                                DitherConfig::recommended_scale(m.native_width, m.native_height)
                            })
                            .unwrap_or(1);
                        self.cfg.algorithm = Algorithm::Bayer;
                        self.cfg.bayer_size = BayerSize::B8;
                        self.cfg.halftone_size = HalftoneSize::H8;
                        self.cfg.serpentine = true;
                        self.cfg.strength = 100.0;
                        self.cfg.seed = 42;
                        self.cfg.animate_noise = false;
                        self.cfg.grid_mode = GridMode::PixelSize(scale);
                        self.cfg.pixel_shape = PixelShape::Square;
                        self.cfg.pixel_gap = 0.0;
                    }
                    2 => self.cfg.photo = PhotoAdjustments::default(),
                    3 => {
                        self.cfg.output_sizing = OutputSizing::Native;
                        self.cfg.alpha_mode = AlphaMode::FlattenToPaper;
                        self.cfg.output_format = OutputFormat::Auto;
                        self.cfg.video_quality = VideoQuality::Lossless;
                    }
                    _ => {}
                }
                self.request_dither(false);
                self.invalidate();
            }
            Action::ColorModeTab(idx) => {
                self.hex_edit = None;
                self.cfg.color_mode = match idx {
                    0 => ColorMode::default(),
                    1 => ColorMode::Palette {
                        colors: PALETTE_PRESETS[2].colors.to_vec(),
                    },
                    _ => ColorMode::RgbChannels {
                        levels: 2,
                        saturation: 100.0,
                    },
                };
                self.request_dither(false);
                self.invalidate();
            }
            Action::DuotonePreset(i) => {
                if let Some(p) = DUOTONE_PRESETS.get(i) {
                    self.cfg.color_mode = ColorMode::Duotone {
                        ink: p.ink,
                        paper: p.paper,
                    };
                    self.request_dither(false);
                    self.invalidate();
                }
            }
            Action::PalettePreset(i) => {
                if let Some(p) = PALETTE_PRESETS.get(i) {
                    self.cfg.color_mode = ColorMode::Palette {
                        colors: p.colors.to_vec(),
                    };
                    self.request_dither(false);
                    self.invalidate();
                }
            }
            Action::PickInk => {
                if let ColorMode::Duotone { ink, paper } = self.cfg.color_mode
                    && let Some(c) = choose_color_dialog(self.hwnd, ink, &mut self.custom_colors)
                {
                    self.cfg.color_mode = ColorMode::Duotone { ink: c, paper };
                    self.request_dither(false);
                    self.invalidate();
                }
            }
            Action::PickPaper => {
                if let ColorMode::Duotone { ink, paper } = self.cfg.color_mode
                    && let Some(c) = choose_color_dialog(self.hwnd, paper, &mut self.custom_colors)
                {
                    self.cfg.color_mode = ColorMode::Duotone { ink, paper: c };
                    self.request_dither(false);
                    self.invalidate();
                }
            }
            Action::EditInkHex => {
                if let ColorMode::Duotone { ink, .. } = self.cfg.color_mode {
                    self.hex_edit = Some(HexEditState {
                        is_ink: true,
                        text: ink.to_hex(),
                    });
                    self.invalidate();
                }
            }
            Action::EditPaperHex => {
                if let ColorMode::Duotone { paper, .. } = self.cfg.color_mode {
                    self.hex_edit = Some(HexEditState {
                        is_ink: false,
                        text: paper.to_hex(),
                    });
                    self.invalidate();
                }
            }
            Action::SwapColors => {
                if let ColorMode::Duotone { ink, paper } = self.cfg.color_mode {
                    self.cfg.color_mode = ColorMode::Duotone {
                        ink: paper,
                        paper: ink,
                    };
                    self.request_dither(false);
                    self.invalidate();
                }
            }
            Action::PickPaletteStop(idx) => {
                if let ColorMode::Palette { ref mut colors } = self.cfg.color_mode
                    && let Some(&cur) = colors.get(idx)
                    && let Some(c) = choose_color_dialog(self.hwnd, cur, &mut self.custom_colors)
                {
                    colors[idx] = c;
                    self.request_dither(false);
                    self.invalidate();
                }
            }
            Action::AddPaletteStop => {
                if let ColorMode::Palette { ref mut colors } = self.cfg.color_mode
                    && colors.len() < 16
                {
                    colors.push(Rgb::new(0x80, 0xB8, 0xDC));
                    self.request_dither(false);
                    self.invalidate();
                }
            }
            Action::RemovePaletteStop => {
                if let ColorMode::Palette { ref mut colors } = self.cfg.color_mode
                    && colors.len() > 2
                {
                    colors.pop();
                    self.request_dither(false);
                    self.invalidate();
                }
            }
            Action::ReversePalette => {
                if let ColorMode::Palette { ref mut colors } = self.cfg.color_mode {
                    colors.reverse();
                    self.request_dither(false);
                    self.invalidate();
                }
            }
            Action::OpenAlgoPicker => {
                self.algo_picker_open = true;
                self.invalidate();
            }
            Action::CloseAlgoPicker => {
                self.algo_picker_open = false;
                self.invalidate();
            }
            Action::SelectAlgo(a) => {
                self.cfg.algorithm = a;
                self.algo_picker_open = false;
                self.request_dither(false);
                self.invalidate();
            }
            Action::BayerSize(bs) => {
                self.cfg.bayer_size = bs;
                self.request_dither(false);
                self.invalidate();
            }
            Action::HalftoneSize(hs) => {
                self.cfg.halftone_size = hs;
                self.request_dither(false);
                self.invalidate();
            }
            Action::ToggleSerpentine => {
                self.cfg.serpentine = !self.cfg.serpentine;
                self.request_dither(false);
                self.invalidate();
            }
            Action::ToggleAnimateNoise => {
                self.cfg.animate_noise = !self.cfg.animate_noise;
                self.request_dither(false);
                self.invalidate();
            }
            Action::GridModeTab(ti) => {
                let cur_w = self.media.as_ref().map(|m| m.native_width).unwrap_or(640);
                self.cfg.grid_mode = if ti == 0 {
                    GridMode::PixelSize(
                        self.media
                            .as_ref()
                            .map(|m| {
                                DitherConfig::recommended_scale(m.native_width, m.native_height)
                            })
                            .unwrap_or(1),
                    )
                } else {
                    GridMode::TargetWidth((cur_w / 2).clamp(16, 4096))
                };
                self.request_dither(false);
                self.invalidate();
            }
            Action::PixelShape(ps) => {
                self.cfg.pixel_shape = ps;
                self.request_dither(false);
                self.invalidate();
            }
            Action::ToggleChannelMix => {
                self.cfg.photo.use_channel_mix = !self.cfg.photo.use_channel_mix;
                self.request_dither(false);
                self.invalidate();
            }
            Action::ToggleLinearLight => {
                self.cfg.photo.linear_light = !self.cfg.photo.linear_light;
                self.request_dither(false);
                self.invalidate();
            }
            Action::ToggleInvert => {
                self.cfg.photo.invert = !self.cfg.photo.invert;
                self.request_dither(false);
                self.invalidate();
            }
            Action::OutputScale(idx) => {
                self.cfg.output_sizing = match idx {
                    1 => OutputSizing::Scale(0.5),
                    2 => OutputSizing::Scale(1.0),
                    3 => OutputSizing::Scale(2.0),
                    4 => OutputSizing::Scale(4.0),
                    _ => OutputSizing::Native,
                };
                self.invalidate();
            }
            Action::ToggleAlpha => {
                self.cfg.alpha_mode = match self.cfg.alpha_mode {
                    AlphaMode::FlattenToPaper => AlphaMode::PreserveAlpha,
                    AlphaMode::PreserveAlpha => AlphaMode::FlattenToPaper,
                };
                self.request_dither(false);
                self.invalidate();
            }
            Action::VideoQuality(idx) => {
                self.cfg.video_quality = match idx {
                    1 => VideoQuality::Archive,
                    2 => VideoQuality::High444,
                    3 => VideoQuality::Compat,
                    4 => VideoQuality::Gif { fps: Some(24) },
                    _ => VideoQuality::Lossless,
                };
                self.invalidate();
            }
            Action::OutputFormatBtn(idx) => {
                self.cfg.output_format = match idx {
                    1 => OutputFormat::Match,
                    2 => OutputFormat::Png,
                    3 => OutputFormat::Gif,
                    _ => OutputFormat::Auto,
                };
                self.invalidate();
            }
            Action::Export => self.start_export(),
            Action::CancelExport => self.cancel_export(),
            Action::Slider(sid) => {
                self.active_slider = Some((sid, rect));
                unsafe { SetCapture(self.hwnd) };
                let tx = rect.x + SLIDER_TRACK_PAD;
                let tw = (rect.w - SLIDER_TRACK_PAD * 2).max(1);
                let norm = ((x - tx) as f32 / tw as f32).clamp(0.0, 1.0);
                self.apply_slider(sid, norm, false);
            }
        }
    }

    fn reset_slider(&mut self, sid: SliderId) {
        match sid {
            SliderId::Strength => self.cfg.strength = 100.0,
            SliderId::PixelSize => {
                let sc = self
                    .media
                    .as_ref()
                    .map(|m| DitherConfig::recommended_scale(m.native_width, m.native_height))
                    .unwrap_or(1);
                self.cfg.grid_mode = GridMode::PixelSize(sc);
            }
            SliderId::GridWidth => self.cfg.grid_mode = GridMode::TargetWidth(320),
            SliderId::PixelGap => self.cfg.pixel_gap = 0.0,
            SliderId::Seed => self.cfg.seed = 42,
            SliderId::RgbLevels => {
                if let ColorMode::RgbChannels { ref mut levels, .. } = self.cfg.color_mode {
                    *levels = 2;
                }
            }
            SliderId::Saturation => {
                if let ColorMode::RgbChannels {
                    ref mut saturation, ..
                } = self.cfg.color_mode
                {
                    *saturation = 100.0;
                }
            }
            SliderId::Exposure => self.cfg.photo.exposure = 0.0,
            SliderId::Brightness => self.cfg.photo.brightness = 0.0,
            SliderId::Contrast => self.cfg.photo.contrast = 0.0,
            SliderId::Gamma => self.cfg.photo.gamma = 1.0,
            SliderId::Highlights => self.cfg.photo.highlights = 0.0,
            SliderId::Shadows => self.cfg.photo.shadows = 0.0,
            SliderId::BlackPoint => self.cfg.photo.black_point = 0.0,
            SliderId::WhitePoint => self.cfg.photo.white_point = 100.0,
            SliderId::Bias => self.cfg.photo.bias = 0.0,
            SliderId::Blur => self.cfg.photo.blur = 0.0,
            SliderId::Sharpen => self.cfg.photo.sharpen = 0.0,
            SliderId::MixR => self.cfg.photo.channel_mix[0] = 21.26,
            SliderId::MixG => self.cfg.photo.channel_mix[1] = 71.52,
            SliderId::MixB => self.cfg.photo.channel_mix[2] = 7.22,
        }
        self.request_dither(false);
        self.set_toast(format!("Reset {} to default", sid.display_name()));
        self.invalidate();
    }

    fn apply_slider(&mut self, sid: SliderId, norm: f32, draft: bool) {
        let n = norm.clamp(0.0, 1.0);
        match sid {
            SliderId::Strength => self.cfg.strength = (n * 200.0).round(),
            SliderId::PixelSize => {
                self.cfg.grid_mode = GridMode::PixelSize((1.0 + n * 63.0).round() as u32)
            }
            SliderId::GridWidth => {
                self.cfg.grid_mode =
                    GridMode::TargetWidth((16.0 + n * (4096.0 - 16.0)).round() as u32)
            }
            SliderId::PixelGap => self.cfg.pixel_gap = (n * 50.0).round(),
            SliderId::Seed => self.cfg.seed = (n * 999.0).round() as u64,
            SliderId::RgbLevels => {
                if let ColorMode::RgbChannels { ref mut levels, .. } = self.cfg.color_mode {
                    *levels = (2.0 + n * 14.0).round() as u8;
                }
            }
            SliderId::Saturation => {
                if let ColorMode::RgbChannels {
                    ref mut saturation, ..
                } = self.cfg.color_mode
                {
                    *saturation = (n * 200.0).round();
                }
            }
            SliderId::Exposure => self.cfg.photo.exposure = -3.0 + n * 6.0,
            SliderId::Brightness => self.cfg.photo.brightness = -100.0 + n * 200.0,
            SliderId::Contrast => self.cfg.photo.contrast = -100.0 + n * 200.0,
            SliderId::Gamma => self.cfg.photo.gamma = 0.10 + n * 4.90,
            SliderId::Highlights => self.cfg.photo.highlights = -100.0 + n * 200.0,
            SliderId::Shadows => self.cfg.photo.shadows = -100.0 + n * 200.0,
            SliderId::BlackPoint => {
                self.cfg.photo.black_point =
                    (n * 95.0).round().min(self.cfg.photo.white_point - 1.0);
            }
            SliderId::WhitePoint => {
                self.cfg.photo.white_point = (5.0 + n * 95.0)
                    .round()
                    .max(self.cfg.photo.black_point + 1.0);
            }
            SliderId::Bias => self.cfg.photo.bias = -100.0 + n * 200.0,
            SliderId::Blur => self.cfg.photo.blur = (n * 100.0).round(),
            SliderId::Sharpen => self.cfg.photo.sharpen = (n * 100.0).round(),
            SliderId::MixR => self.cfg.photo.channel_mix[0] = -100.0 + n * 300.0,
            SliderId::MixG => self.cfg.photo.channel_mix[1] = -100.0 + n * 300.0,
            SliderId::MixB => self.cfg.photo.channel_mix[2] = -100.0 + n * 300.0,
        }
        self.request_dither(draft);
        self.invalidate();
    }

    pub(crate) fn start_export(&mut self) {
        // BUG-GUI-15 fix: prevent duplicate concurrent exports.
        if self.export_join.is_some()
            || self
                .export_status
                .lock()
                .map(|s| s.running)
                .unwrap_or(false)
        {
            self.set_toast("An export is already in progress".into());
            self.invalidate();
            return;
        }
        let Some(ref m) = self.media else {
            self.set_toast("Open a file before exporting".into());
            self.invalidate();
            return;
        };
        let (default_out, _) = resolve_output_path(&m.path, None, m.kind, &self.cfg);
        let Some(out_path) = save_file_dialog(self.hwnd, &default_out) else {
            return;
        };
        let input = m.path.clone();
        let cfg = self.cfg.clone();
        self.export_cancel = Arc::new(AtomicBool::new(false));
        let cancel = Arc::clone(&self.export_cancel);
        let status = Arc::clone(&self.export_status);
        if let Ok(mut st) = status.lock() {
            st.running = true;
            st.frac = 0.0;
            st.message = "Starting...".into();
            st.done_error = None;
            st.done_path = None;
        }
        self.export_join = Some(thread::spawn(move || {
            let res = render_file(&input, Some(&out_path), &cfg, &cancel, |p| {
                if let Ok(mut st) = status.lock() {
                    if let Some(tot) = p.total {
                        st.frac = (p.done as f32 / tot.max(1) as f32).clamp(0.0, 1.0);
                    } else {
                        st.frac = 0.5;
                    }
                    st.message = format!("{:.1} fps", p.fps);
                }
            });
            if let Ok(mut st) = status.lock() {
                st.running = false;
                st.frac = 1.0;
                match res {
                    Ok(sum) => st.done_path = Some(sum.output),
                    Err(e) => st.done_error = Some(e),
                }
            }
        }));
        self.sync_timer();
        self.invalidate();
    }

    pub(crate) fn cancel_export(&mut self) {
        self.export_cancel.store(true, Ordering::SeqCst);
        if let Some(j) = self.export_join.take() {
            let _ = j.join();
        }
        self.sync_timer();
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_slider_row(
    c: &mut AeroCanvas<'_>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    value_str: String,
    norm: f32,
    id: SliderId,
    t: &AeroTheme,
    owned_labels: &mut Vec<OwnedLabelItem>,
    hits: &mut Vec<HitRegion>,
    clip_rect: RectI,
    hover: (i32, i32),
    modal_open: bool,
) -> i32 {
    let lbl_h = (h as f32 * 0.44) as i32;
    let sld_y = y + lbl_h;
    let sld_h = h - lbl_h;
    let full_row = RectI::new(x, y, w, h);
    let track_r = RectI::new(x, sld_y, w, sld_h);
    owned_labels.push((
        RectI::new(x, y, w * 2 / 3, lbl_h),
        label.to_string(),
        t.text_secondary,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        5,
    ));
    owned_labels.push((
        RectI::new(x + w / 2, y, w - w / 2, lbl_h),
        value_str,
        t.text_primary,
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        6,
    ));
    let hovered =
        !modal_open && clip_rect.contains(hover.0, hover.1) && full_row.contains(hover.0, hover.1);
    c.draw_liquid_slider(track_r.x, track_r.y, track_r.w, track_r.h, norm, hovered, t);
    // Hit rect covers entire slider row (clipped strictly to rail_rect!) so drag AND double-click are effortless!
    if let Some(clipped) = full_row.intersect(clip_rect) {
        hits.push(HitRegion {
            rect: clipped,
            action: Action::Slider(id),
        });
    }
    y + h + 2
}
