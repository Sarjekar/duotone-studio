//! Main Frutiger Aero Duotone Studio UI state, layout engine, input handling,
//! live re-dither, background export, and smoke-test automation.

use crate::playback::MediaState;
use crate::sdf_render::{AeroCanvas, ButtonStyle};
use crate::theme::{AeroTheme, RgbaF, ThemeKind};
use crate::win32::{
    BitBlt, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DibSurface,
    FontCache, HDC, HWND, InvalidateRect, ReleaseCapture, SRCCOPY, SetCapture, SetWindowTextW,
    apply_dwm_chrome, choose_color_dialog, draw_text_cleartype, open_file_dialog, save_file_dialog,
    to_wide_z,
};
use duotone_core::color::Rgb;
use duotone_core::config::{
    Algorithm, AlphaMode, BayerSize, ColorMode, DUOTONE_PRESETS, DitherConfig, GridMode,
    HalftoneSize, OutputFormat, OutputSizing, PALETTE_PRESETS, PhotoAdjustments, PixelShape,
    VideoQuality,
};
use duotone_core::dither::{DitherScratch, dither_rgba_frame};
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
    ToggleSection(u8), // 0=Color, 1=Algo, 2=Photo, 3=Export
    ResetSection(u8),
    ColorModeTab(u8),
    DuotonePreset(usize),
    PalettePreset(usize),
    PickInk,
    PickPaper,
    SwapColors,
    PickPaletteStop(usize),
    AddPaletteStop,
    RemovePaletteStop,
    ReversePalette,
    OpenAlgoPicker,
    SelectAlgo(Algorithm),
    CloseAlgoPicker,
    BayerSize(BayerSize),
    HalftoneSize(HalftoneSize),
    ToggleSerpentine,
    ToggleAnimateNoise,
    GridModeTab(u8),
    PixelShape(PixelShape),
    ToggleChannelMix,
    ToggleLinearLight,
    ToggleInvert,
    OutputScale(u8), // 0=Native, 1=0.5x, 2=1x, 3=2x, 4=4x
    ToggleAlpha,
    VideoQuality(u8),    // 0=lossless, 1=archive, 2=high444, 3=compat, 4=gif
    OutputFormatBtn(u8), // 0=auto, 1=match, 2=png, 3=gif
    Export,
    CancelExport,
    Slider(SliderId),
}

#[derive(Clone, Debug)]
struct HitRegion {
    rect: RectI,
    action: Action,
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
    pub stress: bool,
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
                "--smoke-stress" => s.stress = true,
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
}

struct ExportStatus {
    running: bool,
    frac: f32,
    message: String,
    done_error: Option<String>,
    done_path: Option<PathBuf>,
}

pub(crate) struct StudioApp {
    pub hwnd: HWND,
    pub surface: DibSurface,
    pub fonts: FontCache,
    pub dpi: u32,
    pub theme: AeroTheme,
    pub win_w: i32,
    pub win_h: i32,

    pub media: Option<MediaState>,
    pub cfg: DitherConfig,
    pub scratch: DitherScratch,
    pub dither_rgba: Vec<u8>,
    pub dither_w: u32,
    pub dither_h: u32,
    pub dirty_dither: bool,
    pub last_dither_ms: f32,

    // Viewport
    pub view_mode: u8, // 0=Before, 1=Split, 2=After
    pub split_pos: f32,
    pub zoom: f32,
    pub fit_mode: bool,
    pub pan_x: f32,
    pub pan_y: f32,
    pub vp_rect: RectI,

    // Accordion & scroll
    pub sec_open: [bool; 4], // Color, Algo, Photo, Export
    pub rail_rect: RectI,
    pub rail_scroll: i32,
    pub rail_max_scroll: i32,
    pub algo_picker_open: bool,

    // Interaction
    hits: Vec<HitRegion>,
    pub hover_pos: (i32, i32),
    active_slider: Option<(SliderId, RectI)>,
    dragging_split: bool,
    dragging_pan: bool,
    dragging_scrubber: bool,
    pan_anchor: (i32, i32, f32, f32),
    scrubber_rect: RectI,
    last_slider_click: Option<(SliderId, Instant)>,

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
            media: None,
            cfg: DitherConfig::default(),
            scratch: DitherScratch::new(),
            dither_rgba: Vec::new(),
            dither_w: 0,
            dither_h: 0,
            dirty_dither: true,
            last_dither_ms: 0.0,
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
            algo_picker_open: false,
            hits: Vec::with_capacity(96),
            hover_pos: (-1, -1),
            active_slider: None,
            dragging_split: false,
            dragging_pan: false,
            dragging_scrubber: false,
            pan_anchor: (0, 0, 0.0, 0.0),
            scrubber_rect: RectI::new(0, 0, 1, 1),
            last_slider_click: None,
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
            should_close: false,
        }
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

    pub(crate) fn open_media(&mut self, path: &Path) {
        let kind = detect_media_kind(path);
        let loaded = match kind {
            MediaKind::Gif => {
                load_gif(path).map(|anim| MediaState::from_gif(path.to_path_buf(), anim))
            }
            MediaKind::Video => MediaState::from_video(path),
            MediaKind::Image => load_image(path).map(|img| {
                MediaState::from_image(path.to_path_buf(), img.width, img.height, img.rgba)
            }),
        };

        match loaded {
            Ok(state) => {
                let w = state.width;
                let h = state.height;
                self.media = Some(state);
                self.cfg = DitherConfig::recommended_for(w, h);
                self.fit_mode = true;
                self.pan_x = 0.0;
                self.pan_y = 0.0;
                self.dirty_dither = true;
                self.algo_picker_open = false;
                if !self.hwnd.is_null() {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let title = to_wide_z(&format!("{name} — Duotone Studio v1.0.0"));
                    unsafe { SetWindowTextW(self.hwnd, title.as_ptr()) };
                }
                self.recompute_dither();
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
            self.cfg = DitherConfig::recommended_for(m.width, m.height);
        } else {
            self.cfg = DitherConfig::default();
        }
        self.fit_mode = true;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.dirty_dither = true;
        self.set_toast("Reset all settings to recommended defaults".into());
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
    }

    fn recompute_dither(&mut self) {
        let Some(ref m) = self.media else {
            return;
        };
        let t0 = Instant::now();
        let out_w = m.width;
        let out_h = m.height;
        let need = (out_w as usize) * (out_h as usize) * 4;
        if self.dither_rgba.len() != need {
            self.dither_rgba.resize(need, 255);
        }
        let cfg = self.cfg.sanitized();
        dither_rgba_frame(
            &m.orig_rgba,
            m.width,
            m.height,
            &cfg,
            m.current_frame,
            &mut self.scratch,
            &mut self.dither_rgba,
            out_w,
            out_h,
        );
        self.dither_w = out_w;
        self.dither_h = out_h;
        self.dirty_dither = false;
        self.last_dither_ms = t0.elapsed().as_secs_f32() * 1000.0;
    }

    pub(crate) fn on_timer(&mut self) {
        let mut need_paint = false;

        if let Some(ref mut m) = self.media
            && m.tick()
        {
            self.dirty_dither = true;
            need_paint = true;
        }

        // Export progress refresh.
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

        if need_paint {
            self.invalidate();
        }

        // Smoke automation hooks.
        let elapsed_ms = self.start_time.elapsed().as_millis() as u64;
        if self.smoke.stress && !self.smoke_stress_done && elapsed_ms >= 350 {
            self.run_smoke_stress();
            self.smoke_stress_done = true;
        }
        if let Some(exit_ms) = self.smoke.exit_after_ms
            && elapsed_ms >= exit_ms
            && (self.smoke.screenshot.is_none() || self.smoke_shot_taken)
        {
            self.cancel_export();
            self.should_close = true;
            unsafe {
                crate::win32::DestroyWindow(self.hwnd);
            }
        }
    }

    fn run_smoke_stress(&mut self) {
        let before = ProcessMetrics::snapshot();
        // Cycle playback, live parameter tweaks, scrubbing, theme toggle, Reset All, export + cancel.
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
            self.recompute_dither();
        }
        self.toggle_theme();
        self.toggle_theme();
        self.reset_all();
        // Verify Reset All restored exact recommended defaults!
        let rec = if let Some(ref m) = self.media {
            DitherConfig::recommended_for(m.width, m.height)
        } else {
            DitherConfig::default()
        };
        let reset_ok = self.cfg == rec;
        self.recompute_dither();
        let after = ProcessMetrics::snapshot();
        // Write concise stress summary to stdout only if a console is attached (safe no-op under GUI).
        println!(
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
    }

    pub(crate) fn paint(&mut self, dest_hdc: HDC) {
        if self.win_w <= 0 || self.win_h <= 0 {
            return;
        }
        if self.dirty_dither {
            self.recompute_dither();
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
        self.rail_rect = RectI::new(rail_x, vp_y, rail_w, self.win_h - vp_y - pad);

        if self.fit_mode
            && let Some(ref m) = self.media
        {
            let zw = (vp_w - self.s(28)).max(32) as f32 / m.width.max(1) as f32;
            let zh = (vp_h - self.s(28)).max(32) as f32 / m.height.max(1) as f32;
            self.zoom = zw.min(zh).clamp(0.05, 8.0);
        }

        let mut labels: Vec<(RectI, &str, Rgb, u32, u8)> = Vec::with_capacity(64);
        let mut owned_labels: Vec<(RectI, String, Rgb, u32, u8)> = Vec::with_capacity(64);
        let t = self.theme;
        let hover = self.hover_pos;
        let is_hover = |r: RectI| r.contains(hover.0, hover.1);
        let s = |v: i32| (v * self.dpi as i32 + 48) / 96;

        // Pass 1: Pure-Rust Frutiger Aero SDF glass rendering.
        {
            let mut c = AeroCanvas::new(self.surface.pixels_mut(), self.win_w, self.win_h);
            c.draw_aurora_backdrop(&t);

            // Top Glass Bar.
            let bar = RectI::new(pad, pad / 2, self.win_w - pad * 2, top_h - pad / 2);
            c.draw_glass_card(bar.x, bar.y, bar.w, bar.h, s(14) as f32, true, &t);

            // Brand Orb + DUOTONE title.
            let orb_r = s(13) as f32;
            let orb_cx = bar.x + s(24);
            let orb_cy = bar.y + bar.h / 2;
            c.draw_brand_orb(orb_cx as f32, orb_cy as f32, orb_r);
            labels.push((
                RectI::new(bar.x + s(44), bar.y, s(100), bar.h),
                "DUOTONE",
                t.text_primary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                0, // brand font
            ));

            // Right-side Top Bar controls (laid out FIRST so filename & badge NEVER overlap).
            let btn_h = s(30);
            let btn_y = bar.y + (bar.h - btn_h) / 2;
            let mut rx = bar.x + bar.w - s(12);

            // Open... (Aqua glossy)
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
            labels.push((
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

            // Sky / Dark Aero theme toggle.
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
            labels.push((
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

            // Reset All button (Ctrl+R).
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
            labels.push((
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

            // Fit & 1:1 buttons.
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
            labels.push((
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
            labels.push((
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

            // Segmented Before / Split / After pill.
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
            let seg_names = ["Before", "Split", "After"];
            let each_w = seg_r.w / 3;
            for (idx, name) in seg_names.iter().enumerate() {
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
                labels.push((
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

            // Loaded filename & crystal media badge placed cleanly in exact gap [info_x .. seg_r.x - s(12)].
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
                let badge = format!("{kind_lbl} · {}×{}", m.width, m.height);
                let badge_w = s(132);
                let badge_h = s(22);
                let badge_y = bar.y + (bar.h - badge_h) / 2;
                let total_gap = (avail_right - info_x).max(0);
                if total_gap > badge_w + s(70) {
                    let name_w = (total_gap - badge_w - s(10)).max(s(60));
                    owned_labels.push((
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
                    owned_labels.push((
                        RectI::new(bx, badge_y, badge_w, badge_h),
                        badge,
                        t.badge_text,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        5,
                    ));
                } else if total_gap > s(50) {
                    owned_labels.push((
                        RectI::new(info_x, bar.y, total_gap, bar.h),
                        fname,
                        t.text_secondary,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        2,
                    ));
                }
            } else if avail_right > info_x + s(80) {
                labels.push((
                    RectI::new(info_x, bar.y, avail_right - info_x, bar.h),
                    "Drop Image, GIF, or Video",
                    t.text_secondary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    2,
                ));
            }

            // Neutral frosted viewport canvas surround.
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
            if let Some(ref m) = self.media {
                c.with_clip(vp_x + 2, vp_y + 2, vp_w - 4, vp_h - 4, |cv| {
                    cv.blit_viewport_compare(
                        (vp_x + 4, vp_y + 4, vp_w - 8, vp_h - 8),
                        &m.orig_rgba,
                        &self.dither_rgba,
                        m.width,
                        m.height,
                        self.zoom,
                        self.pan_x,
                        self.pan_y,
                        self.view_mode,
                        self.split_pos,
                        &t,
                    );
                });
                // Zoom & render-time glass pill overlay in bottom-right of canvas.
                let z_txt = format!(
                    "{:.0}% · {} · {:.1} ms",
                    self.zoom * 100.0,
                    self.cfg.algorithm.display_name(),
                    self.last_dither_ms
                );
                let pill_w = s(250).min(vp_w - s(24));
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
                owned_labels.push((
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
                    labels.push((
                        br,
                        "Before",
                        t.text_primary,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        5,
                    ));
                    labels.push((
                        ar,
                        "After",
                        t.text_primary,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        5,
                    ));
                }
            } else {
                // Empty state prompt card.
                let ew = s(360);
                let eh = s(120);
                let ex = vp_x + (vp_w - ew) / 2;
                let ey = vp_y + (vp_h - eh) / 2;
                c.draw_glass_card(ex, ey, ew, eh, s(18) as f32, true, &t);
                labels.push((
                    RectI::new(ex, ey + s(24), ew, s(28)),
                    "Welcome to Duotone Studio",
                    t.text_primary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    1,
                ));
                labels.push((
                    RectI::new(ex + s(20), ey + s(58), ew - s(40), s(36)),
                    "Drag & drop an Image, GIF, or Video — or click Open...",
                    t.text_secondary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    2,
                ));
            }

            // Status toast overlay.
            if let Some((ref msg, _)) = self.status_toast {
                let tw = s(330).min(vp_w - s(24));
                let th = s(28);
                let tr = RectI::new(vp_x + s(12), vp_y + vp_h - th - s(10), tw, th);
                c.draw_glass_card(tr.x, tr.y, tr.w, tr.h, s(14) as f32, true, &t);
                owned_labels.push((
                    tr,
                    msg.clone(),
                    t.badge_text,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    5,
                ));
            }

            // Docked Live Video & Animated GIF Transport Bar.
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
                labels.push((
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
                labels.push((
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

                owned_labels.push((
                    RectI::new(scrub_x, ty + s(32), scrub_w, s(18)),
                    m.timecode_text(),
                    t.text_secondary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    6,
                ));
            }

            // Right Frosted Glass Control Rail (Scrollable Accordion Cards).
            let rr = self.rail_rect;
            c.with_clip(rr.x - 4, rr.y - 2, rr.w + 8, rr.h + 4, |rc| {
                let mut cy = rr.y - self.rail_scroll;
                let cw = rr.w;
                let inner_pad = s(12);
                let iw = cw - inner_pad * 2;
                let row_gap = s(6);
                let hit_min_y = rr.y;
                let hit_max_y = rr.y + rr.h;
                let push_hit = |hits: &mut Vec<HitRegion>, r: RectI, action: Action| {
                    if r.y + r.h > hit_min_y && r.y < hit_max_y {
                        hits.push(HitRegion { rect: r, action });
                    }
                };

                // --- CARD 0: COLOR & PALETTE ---
                let c0_h = if self.sec_open[0] {
                    match self.cfg.color_mode {
                        ColorMode::Duotone { .. } => s(182),
                        ColorMode::Palette { .. } => s(212),
                        ColorMode::RgbChannels { .. } => s(156),
                    }
                } else {
                    s(38)
                };
                rc.draw_glass_card(rr.x, cy, cw, c0_h, s(14) as f32, false, &t);
                let hdr0 = RectI::new(rr.x, cy, cw - s(36), s(38));
                let rst0 = RectI::new(rr.x + cw - s(32), cy + s(7), s(24), s(24));
                owned_labels.push((
                    RectI::new(rr.x + inner_pad, cy, iw - s(30), s(38)),
                    format!(
                        "{}  Color & Palette",
                        if self.sec_open[0] { "▾" } else { "▸" }
                    ),
                    t.text_primary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    1,
                ));
                labels.push((
                    rst0,
                    "↺",
                    t.text_secondary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    3,
                ));
                push_hit(&mut self.hits, hdr0, Action::ToggleSection(0));
                push_hit(&mut self.hits, rst0, Action::ResetSection(0));

                if self.sec_open[0] {
                    let mut py = cy + s(40);
                    let px = rr.x + inner_pad;
                    // Mode segmented pill.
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
                        labels.push((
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
                        push_hit(&mut self.hits, mr, Action::ColorModeTab(i as u8));
                    }
                    py += s(34);

                    match self.cfg.color_mode.clone() {
                        ColorMode::Duotone { ink, paper } => {
                            // Swatches + Hex + Swap.
                            let sw_w = s(36);
                            let sw_h = s(28);
                            let ink_r = RectI::new(px, py, sw_w, sw_h);
                            rc.draw_swatch(ink_r.x, ink_r.y, ink_r.w, ink_r.h, ink, false, &t);
                            push_hit(&mut self.hits, ink_r, Action::PickInk);
                            owned_labels.push((
                                RectI::new(px + sw_w + s(8), py - s(1), s(74), s(14)),
                                "Ink".into(),
                                t.text_secondary,
                                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                                5,
                            ));
                            owned_labels.push((
                                RectI::new(px + sw_w + s(8), py + s(13), s(74), s(16)),
                                ink.to_hex(),
                                t.text_primary,
                                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                                6,
                            ));
                            let swap_r = RectI::new(px + iw / 2 - s(24), py + s(2), s(48), s(24));
                            rc.draw_gloss_button(
                                swap_r.x,
                                swap_r.y,
                                swap_r.w,
                                swap_r.h,
                                s(8) as f32,
                                ButtonStyle::Neutral,
                                is_hover(swap_r),
                                false,
                                &t,
                            );
                            labels.push((
                                swap_r,
                                "⇄",
                                t.text_primary,
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                                3,
                            ));
                            push_hit(&mut self.hits, swap_r, Action::SwapColors);

                            let pap_r = RectI::new(px + iw - sw_w, py, sw_w, sw_h);
                            rc.draw_swatch(pap_r.x, pap_r.y, pap_r.w, pap_r.h, paper, false, &t);
                            push_hit(&mut self.hits, pap_r, Action::PickPaper);
                            owned_labels.push((
                                RectI::new(pap_r.x - s(82), py - s(1), s(74), s(14)),
                                "Paper".into(),
                                t.text_secondary,
                                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                                5,
                            ));
                            owned_labels.push((
                                RectI::new(pap_r.x - s(82), py + s(13), s(74), s(16)),
                                paper.to_hex(),
                                t.text_primary,
                                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                                6,
                            ));
                            py += s(36);

                            // 6 Duotone preset chips (3 × 2).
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
                                    is_hover(pr),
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
                                labels.push((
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
                                push_hit(&mut self.hits, pr, Action::DuotonePreset(i));
                            }
                        }
                        ColorMode::Palette { colors } => {
                            // Editable swatches grid (up to 16 stops).
                            let sw_sz = s(24);
                            let per_row = (iw / (sw_sz + s(5))).max(4);
                            for (i, &col) in colors.iter().enumerate() {
                                let cx_s = px + (i as i32 % per_row) * (sw_sz + s(5));
                                let cy_s = py + (i as i32 / per_row) * (sw_sz + s(5));
                                let sr = RectI::new(cx_s, cy_s, sw_sz, sw_sz);
                                rc.draw_swatch(sr.x, sr.y, sr.w, sr.h, col, false, &t);
                                push_hit(&mut self.hits, sr, Action::PickPaletteStop(i));
                            }
                            let rows_used = (colors.len().div_ceil(per_row as usize) as i32).max(1);
                            py += rows_used * (sw_sz + s(5)) + s(4);

                            // + / - / Reverse buttons.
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
                                    is_hover(br),
                                    false,
                                    &t,
                                );
                                labels.push((
                                    br,
                                    lbl,
                                    t.text_primary,
                                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                                    5,
                                ));
                                push_hit(&mut self.hits, br, *act);
                            }
                            py += s(30);

                            // 4 Palette presets (2×2).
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
                                    is_hover(pr),
                                    false,
                                    &t,
                                );
                                labels.push((
                                    pr,
                                    p.name,
                                    t.text_primary,
                                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                                    5,
                                ));
                                push_hit(&mut self.hits, pr, Action::PalettePreset(i));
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
                                &mut owned_labels,
                                &mut self.hits,
                                hit_min_y,
                                hit_max_y,
                                hover,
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
                                &mut owned_labels,
                                &mut self.hits,
                                hit_min_y,
                                hit_max_y,
                                hover,
                            );
                        }
                    }
                }
                cy += c0_h + s(10);

                // --- CARD 1: ALGORITHM & PIXELS ---
                let c1_h = if self.sec_open[1] { s(274) } else { s(38) };
                rc.draw_glass_card(rr.x, cy, cw, c1_h, s(14) as f32, false, &t);
                let hdr1 = RectI::new(rr.x, cy, cw - s(36), s(38));
                let rst1 = RectI::new(rr.x + cw - s(32), cy + s(7), s(24), s(24));
                owned_labels.push((
                    RectI::new(rr.x + inner_pad, cy, iw - s(30), s(38)),
                    format!(
                        "{}  Algorithm & Pixels",
                        if self.sec_open[1] { "▾" } else { "▸" }
                    ),
                    t.text_primary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    1,
                ));
                labels.push((
                    rst1,
                    "↺",
                    t.text_secondary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    3,
                ));
                push_hit(&mut self.hits, hdr1, Action::ToggleSection(1));
                push_hit(&mut self.hits, rst1, Action::ResetSection(1));

                if self.sec_open[1] {
                    let mut py = cy + s(40);
                    let px = rr.x + inner_pad;

                    // Grouped 18-algorithm picker button.
                    let algo_r = RectI::new(px, py, iw, s(30));
                    rc.draw_gloss_button(
                        algo_r.x,
                        algo_r.y,
                        algo_r.w,
                        algo_r.h,
                        s(9) as f32,
                        ButtonStyle::Neutral,
                        is_hover(algo_r),
                        false,
                        &t,
                    );
                    owned_labels.push((
                        RectI::new(algo_r.x + s(10), algo_r.y, algo_r.w - s(28), algo_r.h),
                        self.cfg.algorithm.display_name().to_string(),
                        t.text_primary,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                        3,
                    ));
                    labels.push((
                        RectI::new(algo_r.x + algo_r.w - s(22), algo_r.y, s(18), algo_r.h),
                        "▾",
                        t.text_secondary,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        3,
                    ));
                    push_hit(&mut self.hits, algo_r, Action::OpenAlgoPicker);
                    py += s(36);

                    // Contextual sub-controls row.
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
                                    is_hover(br),
                                    false,
                                    &t,
                                );
                                owned_labels.push((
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
                                push_hit(&mut self.hits, br, Action::BayerSize(*bs));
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
                                    is_hover(br),
                                    false,
                                    &t,
                                );
                                owned_labels.push((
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
                                push_hit(&mut self.hits, br, Action::HalftoneSize(*hs));
                            }
                            py += s(30);
                        }
                        Algorithm::WhiteNoise => {
                            let half = (iw - s(48)) / 2;
                            let tg = RectI::new(px + iw - s(38), py + s(4), s(38), s(19));
                            rc.draw_toggle(tg.x, tg.y, tg.w, tg.h, self.cfg.animate_noise, &t);
                            push_hit(&mut self.hits, tg, Action::ToggleAnimateNoise);
                            py = draw_slider_row(
                                rc,
                                px,
                                py,
                                half + s(48) - s(46),
                                s(28),
                                "Seed · Grain",
                                format!("{}", self.cfg.seed),
                                (self.cfg.seed % 1000) as f32 / 999.0,
                                SliderId::Seed,
                                &t,
                                &mut owned_labels,
                                &mut self.hits,
                                hit_min_y,
                                hit_max_y,
                                hover,
                            );
                        }
                        a if a.is_error_diffusion() => {
                            let tg = RectI::new(px + iw - s(40), py + s(2), s(40), s(20));
                            labels.push((
                                RectI::new(px, py, iw - s(46), s(24)),
                                "Serpentine Scan",
                                t.text_primary,
                                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                                2,
                            ));
                            rc.draw_toggle(tg.x, tg.y, tg.w, tg.h, self.cfg.serpentine, &t);
                            push_hit(&mut self.hits, tg, Action::ToggleSerpentine);
                            py += s(28);
                        }
                        _ => {
                            labels.push((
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

                    // Universal Dither Strength (0..200%).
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
                        &mut owned_labels,
                        &mut self.hits,
                        hit_min_y,
                        hit_max_y,
                        hover,
                    );

                    // Grid Mode tabs (Pixel Size vs Exact Width).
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
                        labels.push((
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
                        push_hit(&mut self.hits, tr, Action::GridModeTab(ti as u8));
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
                                &mut owned_labels,
                                &mut self.hits,
                                hit_min_y,
                                hit_max_y,
                                hover,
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
                                &mut owned_labels,
                                &mut self.hits,
                                hit_min_y,
                                hit_max_y,
                                hover,
                            );
                        }
                    }

                    // Pixel Shape segmented buttons.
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
                            is_hover(sr),
                            false,
                            &t,
                        );
                        labels.push((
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
                        push_hit(&mut self.hits, sr, Action::PixelShape(*sh));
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
                        &mut owned_labels,
                        &mut self.hits,
                        hit_min_y,
                        hit_max_y,
                        hover,
                    );
                }
                cy += c1_h + s(10);

                // --- CARD 2: PHOTO ADJUSTMENTS ---
                let p_cfg = &self.cfg.photo;
                let mix_extra = if p_cfg.use_channel_mix { s(96) } else { 0 };
                let c2_h = if self.sec_open[2] {
                    s(468) + mix_extra
                } else {
                    s(38)
                };
                rc.draw_glass_card(rr.x, cy, cw, c2_h, s(14) as f32, false, &t);
                let hdr2 = RectI::new(rr.x, cy, cw - s(36), s(38));
                let rst2 = RectI::new(rr.x + cw - s(32), cy + s(7), s(24), s(24));
                owned_labels.push((
                    RectI::new(rr.x + inner_pad, cy, iw - s(30), s(38)),
                    format!(
                        "{}  Photo Adjustments",
                        if self.sec_open[2] { "▾" } else { "▸" }
                    ),
                    t.text_primary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    1,
                ));
                labels.push((
                    rst2,
                    "↺",
                    t.text_secondary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    3,
                ));
                push_hit(&mut self.hits, hdr2, Action::ToggleSection(2));
                push_hit(&mut self.hits, rst2, Action::ResetSection(2));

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
                            &mut owned_labels,
                            &mut self.hits,
                            hit_min_y,
                            hit_max_y,
                            hover,
                        );
                    }

                    // Toggle rows: Channel Mixer, Linear Light, Invert Tones.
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
                        labels.push((
                            RectI::new(px, py, iw - s(44), s(25)),
                            lbl,
                            t.text_primary,
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                            2,
                        ));
                        rc.draw_toggle(tg.x, tg.y, tg.w, tg.h, on, &t);
                        push_hit(&mut self.hits, tg, act);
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
                            &mut owned_labels,
                            &mut self.hits,
                            hit_min_y,
                            hit_max_y,
                            hover,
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
                            &mut owned_labels,
                            &mut self.hits,
                            hit_min_y,
                            hit_max_y,
                            hover,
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
                            &mut owned_labels,
                            &mut self.hits,
                            hit_min_y,
                            hit_max_y,
                            hover,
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
                let c3_h = if self.sec_open[3] { s(212) } else { s(38) };
                rc.draw_glass_card(rr.x, cy, cw, c3_h, s(14) as f32, false, &t);
                let hdr3 = RectI::new(rr.x, cy, cw - s(36), s(38));
                let rst3 = RectI::new(rr.x + cw - s(32), cy + s(7), s(24), s(24));
                owned_labels.push((
                    RectI::new(rr.x + inner_pad, cy, iw - s(30), s(38)),
                    format!(
                        "{}  Output & Export",
                        if self.sec_open[3] { "▾" } else { "▸" }
                    ),
                    t.text_primary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    1,
                ));
                labels.push((
                    rst3,
                    "↺",
                    t.text_secondary,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    3,
                ));
                push_hit(&mut self.hits, hdr3, Action::ToggleSection(3));
                push_hit(&mut self.hits, rst3, Action::ResetSection(3));

                if self.sec_open[3] {
                    let mut py = cy + s(40);
                    let px = rr.x + inner_pad;

                    // Output Scale presets.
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
                            is_hover(br),
                            false,
                            &t,
                        );
                        labels.push((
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
                        push_hit(&mut self.hits, br, Action::OutputScale(i as u8));
                    }
                    py += s(30);

                    // Context-aware Format / Video tier.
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
                                is_hover(br),
                                false,
                                &t,
                            );
                            labels.push((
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
                            push_hit(&mut self.hits, br, Action::VideoQuality(*idx));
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
                                is_hover(br),
                                false,
                                &t,
                            );
                            labels.push((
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
                            push_hit(&mut self.hits, br, Action::OutputFormatBtn(*idx));
                        }
                    }
                    py += s(30);

                    // Preserve Alpha toggle.
                    let tg = RectI::new(px + iw - s(38), py + s(2), s(38), s(19));
                    labels.push((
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
                    push_hit(&mut self.hits, tg, Action::ToggleAlpha);
                    py += s(28);

                    // Resolved output path preview.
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
                    owned_labels.push((
                        RectI::new(px, py, iw, s(18)),
                        format!("Output: {preview_out}"),
                        t.text_secondary,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        5,
                    ));
                    py += s(22);

                    // Glossy Eco-Emerald Export CTA or live glass progress bar + Cancel.
                    if exp_running.0 {
                        let pb = RectI::new(px, py, iw - s(76), s(16));
                        rc.draw_progress_bar(pb.x, pb.y + s(9), pb.w, pb.h, exp_running.1, &t);
                        let cn = RectI::new(px + iw - s(68), py, s(68), s(34));
                        rc.draw_gloss_button(
                            cn.x,
                            cn.y,
                            cn.w,
                            cn.h,
                            s(10) as f32,
                            ButtonStyle::Neutral,
                            is_hover(cn),
                            false,
                            &t,
                        );
                        labels.push((
                            cn,
                            "Cancel",
                            t.text_primary,
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            3,
                        ));
                        push_hit(&mut self.hits, cn, Action::CancelExport);
                    } else {
                        let exp_r = RectI::new(px, py, iw, s(36));
                        rc.draw_gloss_button(
                            exp_r.x,
                            exp_r.y,
                            exp_r.w,
                            exp_r.h,
                            s(12) as f32,
                            ButtonStyle::Emerald,
                            is_hover(exp_r),
                            false,
                            &t,
                        );
                        labels.push((
                            exp_r,
                            "Export Lossless Output  (Ctrl+E)",
                            t.text_on_accent,
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            3,
                        ));
                        push_hit(&mut self.hits, exp_r, Action::Export);
                    }
                }
                cy += c3_h + s(12);

                let content_h = (cy + self.rail_scroll) - rr.y;
                self.rail_max_scroll = (content_h - rr.h).max(0);
                self.rail_scroll = self.rail_scroll.clamp(0, self.rail_max_scroll);
                let _ = row_gap;
            });

            // Grouped 18-Algorithm Picker Modal Overlay.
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
                labels.push((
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
                    is_hover(cl_r),
                    false,
                    &t,
                );
                labels.push((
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
                    labels.push((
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
                            is_hover(ar),
                            false,
                            &t,
                        );
                        labels.push((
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

        // Pass 2: Crisp ClearType Segoe UI typography overlay onto DIBSection DC.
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
        for (r, txt, col, flags, fid) in labels {
            draw_text_cleartype(hdc, pick_font(fid), txt, r.x, r.y, r.w, r.h, col, flags);
        }
        for (r, txt, col, flags, fid) in owned_labels {
            draw_text_cleartype(hdc, pick_font(fid), &txt, r.x, r.y, r.w, r.h, col, flags);
        }

        // Present to window DC.
        unsafe {
            BitBlt(dest_hdc, 0, 0, self.win_w, self.win_h, hdc, 0, 0, SRCCOPY);
        }

        // Optional smoke screenshot capture (after ClearType text is drawn!).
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
            rgb.push(px[2]); // R
            rgb.push(px[1]); // G
            rgb.push(px[0]); // B
        }
        if let Ok(png) = encode_rgb_png(self.win_w as u32, self.win_h as u32, &rgb) {
            let _ = write_png_file(path, &png);
        }
    }

    pub(crate) fn on_mouse_down(&mut self, x: i32, y: i32) {
        // Check topmost hit region first (so modal overlay captures clicks).
        for hr in self.hits.iter().rev() {
            if hr.rect.contains(x, y) {
                let action = hr.action;
                let rect = hr.rect;
                self.handle_action(action, rect, x, y);
                return;
            }
        }
        // Viewport drag: Split handle or Pan.
        if self.vp_rect.contains(x, y)
            && let Some(ref m) = self.media
        {
            let draw_w = m.width as f32 * self.zoom;
            let left = self.vp_rect.x as f32 + (self.vp_rect.w as f32 - draw_w) * 0.5 + self.pan_x;
            let split_x = (left + draw_w * self.split_pos).round() as i32;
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
        if let Some((sid, rect)) = self.active_slider {
            let norm = ((x - rect.x) as f32 / rect.w.max(1) as f32).clamp(0.0, 1.0);
            self.apply_slider(sid, norm);
            return;
        }
        if self.dragging_scrubber {
            let norm = ((x - self.scrubber_rect.x) as f32 / self.scrubber_rect.w.max(1) as f32)
                .clamp(0.0, 1.0);
            if let Some(ref mut m) = self.media {
                m.seek_fraction(norm);
                self.dirty_dither = true;
                self.invalidate();
            }
            return;
        }
        if self.dragging_split
            && let Some(ref m) = self.media
        {
            let draw_w = (m.width as f32 * self.zoom).max(1.0);
            let left = self.vp_rect.x as f32 + (self.vp_rect.w as f32 - draw_w) * 0.5 + self.pan_x;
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
        self.invalidate();
    }

    pub(crate) fn on_mouse_up(&mut self) {
        self.active_slider = None;
        self.dragging_split = false;
        self.dragging_pan = false;
        self.dragging_scrubber = false;
        unsafe { ReleaseCapture() };
    }

    pub(crate) fn on_dblclick(&mut self, x: i32, y: i32) {
        if self.vp_rect.contains(x, y) {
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
        let steps = delta as f32 / 120.0;
        if self.rail_rect.contains(x, y) {
            self.rail_scroll = (self.rail_scroll - (steps * self.s(42) as f32) as i32)
                .clamp(0, self.rail_max_scroll);
            self.invalidate();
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
            let draw_w = m.width as f32 * self.zoom;
            let left = self.vp_rect.x as f32 + (self.vp_rect.w as f32 - draw_w) * 0.5 + self.pan_x;
            let split_x = (left + draw_w * self.split_pos).round() as i32;
            return (x - split_x).abs() <= self.s(14);
        }
        false
    }

    fn handle_action(&mut self, action: Action, rect: RectI, x: i32, _y: i32) {
        match action {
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
            Action::ZoomFit => {
                self.fit_mode = true;
                self.pan_x = 0.0;
                self.pan_y = 0.0;
                self.invalidate();
            }
            Action::Zoom1to1 => {
                self.fit_mode = false;
                self.zoom = 1.0;
                self.pan_x = 0.0;
                self.pan_y = 0.0;
                self.invalidate();
            }
            Action::PlayPause => {
                if let Some(ref mut m) = self.media {
                    m.toggle_play();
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
                let norm = ((x - rect.x) as f32 / rect.w.max(1) as f32).clamp(0.0, 1.0);
                if let Some(ref mut m) = self.media {
                    m.seek_fraction(norm);
                    self.dirty_dither = true;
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
                            .map(|m| DitherConfig::recommended_scale(m.width, m.height))
                            .unwrap_or(1);
                        self.cfg.algorithm = Algorithm::Bayer;
                        self.cfg.bayer_size = BayerSize::B8;
                        self.cfg.halftone_size = HalftoneSize::H8;
                        self.cfg.serpentine = true;
                        self.cfg.strength = 100.0;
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
                self.dirty_dither = true;
                self.invalidate();
            }
            Action::ColorModeTab(idx) => {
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
                self.dirty_dither = true;
                self.invalidate();
            }
            Action::DuotonePreset(i) => {
                if let Some(p) = DUOTONE_PRESETS.get(i) {
                    self.cfg.color_mode = ColorMode::Duotone {
                        ink: p.ink,
                        paper: p.paper,
                    };
                    self.dirty_dither = true;
                    self.invalidate();
                }
            }
            Action::PalettePreset(i) => {
                if let Some(p) = PALETTE_PRESETS.get(i) {
                    self.cfg.color_mode = ColorMode::Palette {
                        colors: p.colors.to_vec(),
                    };
                    self.dirty_dither = true;
                    self.invalidate();
                }
            }
            Action::PickInk => {
                if let ColorMode::Duotone { ink, paper } = self.cfg.color_mode
                    && let Some(c) = choose_color_dialog(self.hwnd, ink)
                {
                    self.cfg.color_mode = ColorMode::Duotone { ink: c, paper };
                    self.dirty_dither = true;
                    self.invalidate();
                }
            }
            Action::PickPaper => {
                if let ColorMode::Duotone { ink, paper } = self.cfg.color_mode
                    && let Some(c) = choose_color_dialog(self.hwnd, paper)
                {
                    self.cfg.color_mode = ColorMode::Duotone { ink, paper: c };
                    self.dirty_dither = true;
                    self.invalidate();
                }
            }
            Action::SwapColors => {
                if let ColorMode::Duotone { ink, paper } = self.cfg.color_mode {
                    self.cfg.color_mode = ColorMode::Duotone {
                        ink: paper,
                        paper: ink,
                    };
                    self.dirty_dither = true;
                    self.invalidate();
                }
            }
            Action::PickPaletteStop(idx) => {
                if let ColorMode::Palette { ref mut colors } = self.cfg.color_mode
                    && let Some(&cur) = colors.get(idx)
                    && let Some(c) = choose_color_dialog(self.hwnd, cur)
                {
                    colors[idx] = c;
                    self.dirty_dither = true;
                    self.invalidate();
                }
            }
            Action::AddPaletteStop => {
                if let ColorMode::Palette { ref mut colors } = self.cfg.color_mode
                    && colors.len() < 16
                {
                    colors.push(Rgb::new(0x80, 0xB8, 0xDC));
                    self.dirty_dither = true;
                    self.invalidate();
                }
            }
            Action::RemovePaletteStop => {
                if let ColorMode::Palette { ref mut colors } = self.cfg.color_mode
                    && colors.len() > 2
                {
                    colors.pop();
                    self.dirty_dither = true;
                    self.invalidate();
                }
            }
            Action::ReversePalette => {
                if let ColorMode::Palette { ref mut colors } = self.cfg.color_mode {
                    colors.reverse();
                    self.dirty_dither = true;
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
                self.dirty_dither = true;
                self.invalidate();
            }
            Action::BayerSize(bs) => {
                self.cfg.bayer_size = bs;
                self.dirty_dither = true;
                self.invalidate();
            }
            Action::HalftoneSize(hs) => {
                self.cfg.halftone_size = hs;
                self.dirty_dither = true;
                self.invalidate();
            }
            Action::ToggleSerpentine => {
                self.cfg.serpentine = !self.cfg.serpentine;
                self.dirty_dither = true;
                self.invalidate();
            }
            Action::ToggleAnimateNoise => {
                self.cfg.animate_noise = !self.cfg.animate_noise;
                self.dirty_dither = true;
                self.invalidate();
            }
            Action::GridModeTab(ti) => {
                let cur_w = self.media.as_ref().map(|m| m.width).unwrap_or(640);
                self.cfg.grid_mode = if ti == 0 {
                    GridMode::PixelSize(
                        self.media
                            .as_ref()
                            .map(|m| DitherConfig::recommended_scale(m.width, m.height))
                            .unwrap_or(1),
                    )
                } else {
                    GridMode::TargetWidth((cur_w / 2).clamp(16, 4096))
                };
                self.dirty_dither = true;
                self.invalidate();
            }
            Action::PixelShape(ps) => {
                self.cfg.pixel_shape = ps;
                self.dirty_dither = true;
                self.invalidate();
            }
            Action::ToggleChannelMix => {
                self.cfg.photo.use_channel_mix = !self.cfg.photo.use_channel_mix;
                self.dirty_dither = true;
                self.invalidate();
            }
            Action::ToggleLinearLight => {
                self.cfg.photo.linear_light = !self.cfg.photo.linear_light;
                self.dirty_dither = true;
                self.invalidate();
            }
            Action::ToggleInvert => {
                self.cfg.photo.invert = !self.cfg.photo.invert;
                self.dirty_dither = true;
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
                self.dirty_dither = true;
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
                // Double-click resets individual slider to recommended default!
                let now = Instant::now();
                if let Some((prev_id, prev_t)) = self.last_slider_click
                    && prev_id == sid
                    && now.duration_since(prev_t) < Duration::from_millis(360)
                {
                    self.reset_slider(sid);
                    self.last_slider_click = None;
                    return;
                }
                self.last_slider_click = Some((sid, now));
                self.active_slider = Some((sid, rect));
                unsafe { SetCapture(self.hwnd) };
                let norm = ((x - rect.x) as f32 / rect.w.max(1) as f32).clamp(0.0, 1.0);
                self.apply_slider(sid, norm);
            }
        }
    }

    fn reset_slider(&mut self, sid: SliderId) {
        match sid {
            SliderId::Strength => self.cfg.strength = 100.0,
            SliderId::PixelSize => {
                let s = self
                    .media
                    .as_ref()
                    .map(|m| DitherConfig::recommended_scale(m.width, m.height))
                    .unwrap_or(1);
                self.cfg.grid_mode = GridMode::PixelSize(s);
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
        self.dirty_dither = true;
        self.invalidate();
    }

    fn apply_slider(&mut self, sid: SliderId, norm: f32) {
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
        self.dirty_dither = true;
        self.invalidate();
    }

    pub(crate) fn start_export(&mut self) {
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
            st.frac = 0.05;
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
        self.invalidate();
    }

    pub(crate) fn cancel_export(&mut self) {
        self.export_cancel.store(true, Ordering::SeqCst);
        if let Some(j) = self.export_join.take() {
            let _ = j.join();
        }
    }
}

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
    owned_labels: &mut Vec<(RectI, String, Rgb, u32, u8)>,
    hits: &mut Vec<HitRegion>,
    min_y: i32,
    max_y: i32,
    hover: (i32, i32),
) -> i32 {
    let lbl_h = (h as f32 * 0.44) as i32;
    let sld_y = y + lbl_h;
    let sld_h = h - lbl_h;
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
    c.draw_liquid_slider(
        track_r.x + 2,
        track_r.y,
        track_r.w - 4,
        track_r.h,
        norm,
        track_r.contains(hover.0, hover.1),
        t,
    );
    if track_r.y + track_r.h > min_y && track_r.y < max_y {
        hits.push(HitRegion {
            rect: track_r,
            action: Action::Slider(id),
        });
    }
    y + h + 2
}
