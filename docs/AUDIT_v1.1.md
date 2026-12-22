# Duotone Studio v1.1.0 — Deep Code Audit, Bug Extermination & Performance Report

Copyright (c) 2026 Sarjekar — <https://github.com/Sarjekar/duotone-studio>

This document records the complete Phase 1 read-only audit of **Duotone Studio v1.0.0** (`3010bdc`), every bug and bottleneck identified across `duotone-core`, `duotone-cli`, and `duotone-gui`, and the reproducible **BEFORE** baselines captured prior to any optimization.

*(Phase 3 optimizations and Phase 4 AFTER benchmark comparisons are recorded in Section 4 below.)*

---

## 1. Phase 1 Bug Catalog

### A. GUI Rendering, Clipping & Interaction Bugs (`crates/duotone-gui`)

| ID | Severity | Location | Description & Root Cause |
| :--- | :--- | :--- | :--- |
| `BUG-GUI-01` | **Critical** | `win32.rs:570`, `app.rs:1126,2408` | **Right rail overlaps top bar when scrolled (user-reported).** Pass 1 clipped SDF shapes to `rr.y - 2..rr.y + rr.h + 4`, but Pass 2 (`draw_text_cleartype`) applied **zero GDI clipping region (`SaveDC`/`IntersectClipRect`/`RestoreDC`)**, painting scrolled rail text directly over the top bar and below the window bottom. Also rail hits were pushed without intersecting `rail_rect` and top bar was painted before rail. |
| `BUG-GUI-02` | **Critical** | `main.rs:247`, `app.rs:2522,2850` | **Double-click slider reset broken (user-reported).** Because `CS_DBLCLKS` is enabled, Windows sends `WM_LBUTTONDOWN` → `WM_LBUTTONUP` → `WM_LBUTTONDBLCLK` → `WM_LBUTTONUP`. `on_dblclick` only handled viewport Fit↔1:1, while the double-click check lived inside `Action::Slider` dispatched from `WM_LBUTTONDOWN` (which never fires on the second click!). |
| `BUG-GUI-03` | High | `main.rs:122` | Permanent `SetTimer(hwnd, 1, 16, null)` fires 62.5×/sec forever even when completely idle on a still image, causing avoidable timer wakeups. |
| `BUG-GUI-04` | High | `app.rs:2511` | `on_mouse_move` calls `self.invalidate()` unconditionally on every single mouse move pixel, triggering full 41 ms repaints even over empty space. |
| `BUG-GUI-05` | Medium | `app.rs:1125-2280` | Right rail lacks a visible, draggable glass scrollbar indicator when `rail_max_scroll > 0`. |
| `BUG-GUI-06` | Medium | `app.rs:2276-2278` | `rail_scroll` clamping happens *after* drawing cards using the previous frame's `rail_max_scroll`, causing a 1-frame stuck scroll offset when collapsing accordions or switching color modes. |
| `BUG-GUI-07` | Medium | `main.rs:253-256` | `WM_MOUSEWHEEL` reads stale `app.hover_pos` instead of converting `lParam` screen coords via `ScreenToClient`, and still scrolls background while modal picker is open. |
| `BUG-GUI-08` | Medium | `main.rs:180,197` | `WM_DPICHANGED` ignores the Windows-suggested `RECT` in `lParam` (Per-Monitor V2 DPI requirement); `WM_GETMINMAXINFO` hardcodes `920×600` unscaled by DPI. |
| `BUG-GUI-09` | Low | `app.rs:2298-2301` | Clicking whitespace inside the open 18-algorithm picker modal closes it instead of consuming the click; background controls remain hover-highlighted underneath modal. |
| `BUG-GUI-10` | Low | `main.rs:264-284` | Missing keyboard shortcuts `0` / `F` (Fit), `1` (1:1), and `Esc` canceling active drag / hex edit in addition to closing the modal. |
| `BUG-GUI-11` | Medium | `app.rs:1239,1277`, `win32.rs:797` | Ink/Paper hex labels are static read-only text (no inline hex editing or clipboard paste); `ChooseColorW` discards custom color palette across invocations. |
| `BUG-GUI-12` | Low | `sdf_render.rs:713` vs `app.rs:2467` | Split divider draw clamps `split_x` to `[vx+2, vx+vw-2]`, while hit testing uses unclamped `split_x`. |
| `BUG-GUI-13` | Medium | `app.rs:2482,3054` | Slider drag/click maps `norm` against outer row width instead of the exact inset track `[tx..tx+tw]` (`pad = 8px`), causing thumb misalignment near ends. |
| `BUG-GUI-14` | Medium | `app.rs:1347,1596` | Fixed card heights (`c0_h = 212`, `c1_h = 274`) risk overflow at 16 palette stops or high DPI; `WhiteNoise` shares one row awkwardly between `Seed` slider and `Animate Grain` toggle. |
| `BUG-GUI-15` | Low | `app.rs:2228,2967`, `win32.rs:753` | `start_export` lacks concurrent-export guard; progress bar hides `%` and `fps` readout; `save_file_dialog` doesn't pre-select `nFilterIndex` or `lpstrDefExt`. |
| `BUG-GUI-16` | High | `playback.rs:73,82,240,313,380` | Allocates a new 3.7 MB `Vec<u8>` per video frame; polls backpressure with `sleep(6ms)` instead of `Condvar`; `seek_fraction` synchronously `join()`s old decoder thread on UI thread; `tick()` doesn't drop stale queued frames; preview decode dims overwrite native dims in UI badge. |
| `BUG-GUI-17` | Low | `win32.rs:608,636,665` | Calls `LoadLibraryW` + `GetProcAddress` repeatedly on every theme toggle / DPI query without caching in `OnceLock`. |
| `BUG-GUI-18` | Low | `main.rs:36`, `app.rs:379` | Window title hardcodes `"v1.0.0"` instead of `env!("CARGO_PKG_VERSION")`. |

### B. Core DSP, Algorithm, Codec & CLI Bugs (`crates/duotone-core`, `crates/duotone-cli`)

| ID | Severity | Location | Description & Root Cause |
| :--- | :--- | :--- | :--- |
| `BUG-CORE-01` | **High** | `dither.rs:551,618-630`, `media.rs:261` | `sort_palette_by_luma` silently re-sorts Multi-Tone palettes (>2 colors) by luminance on every render, completely undoing `ReversePalette` and custom user stop orderings! |
| `BUG-CORE-02` | **Critical** | `media.rs:303-307`, `win_job.rs:772-776` | In **RGB Per-Channel animated GIF / Video→GIF** export, frame 0 defines `gif_pal`, then frames 1..N call `quantize_rgb_palette_exact` producing **different** palettes, discarding each frame's palette `p` while keeping indices `i` that reference the **wrong colors** in frame 0's GCT! |
| `BUG-CORE-03` | **High** | `win_job.rs:360,473-480` | `run_video_pipe_pass` decoder omits `-fps_mode passthrough` (can drop/dup frames on VFR clips), AND both decoder and encoder pipe `stderr` without draining it on a background thread (risk of 4 KB OS pipe deadlock on warnings). |
| `BUG-CORE-04` | Medium | `color.rs:180-186` | `normalize_channel_mix` divides by signed `sum` even when `sum < 0`, flipping the polarity of all RGB weights instead of normalizing by `sum.abs()`. |
| `BUG-CORE-05` | Medium | `dither.rs:716,756` | Error Diffusion & Riemersma allow neighbor diffused error to bleed into pixels flat-locked to `0.0` (Ink) or `1.0` (Paper) by Black Point / White Point, creating stray dots in solid cut regions. |
| `BUG-CORE-06` | Low | `gif_codec.rs:356`, `media.rs:309`, `win_job.rs:710` | Valid `10 ms` (`1 cs`) GIF delays are bumped to `20 ms` (`2 cs`) even though only `0 ms` should be clamped safely. |
| `BUG-CORE-07` | Low | `raster.rs:69,152` | Diamond shape check uses `dx + dy <= half_active * 1.15`, clipping corners into an octagon rather than a crisp exact diamond (`dx + dy <= half_active`). |
| `BUG-CORE-08` | Medium | `duotone-cli/src/main.rs:83`, `args.rs:420` | CLI help documents `--scale` as `(default: auto)` yet defaults to `1` without calling `DitherConfig::recommended_scale`; passing only `--out-width` or only `--out-height` is silently ignored instead of aspect-locking the companion dimension. |
| `BUG-CORE-09` | Low | `win_wic.rs:299-309` | `total as u32` cast passed to `CopyPixels` lacks an explicit `total <= u32::MAX as usize` / sane safety cap check. |

---

## 2. Phase 1 Performance Bottlenecks

| ID | Area | Impact | Root Cause |
| :--- | :--- | :--- | :--- |
| `PERF-CORE-01` | `preprocess.rs:240-277` | **Extreme** | Single-threaded loop calls `apply_tone_curve` (with `2.0.powf`, `v.powf`, `l.powf`) **4× per pixel** (luma + R + G + B) even when `grid_rgb` is unused in 1-Bit Duotone / Multi-Tone! |
| `PERF-CORE-02` | `preprocess.rs:317-348` | **Extreme** | `scale=1` RGBA→grid path is single-threaded and writes 20 bytes/px (`grid_rgb` + `grid_alpha` + `grid_luma`) instead of fusing directly into luma or final dither! |
| `PERF-CORE-03` | `preprocess.rs:522-567` | **Extreme** | `separable_box_blur` is single-threaded, O(W×H×R) inner loop instead of O(1) sliding window, runs on 3-channel RGB even for scalar modes, and allocates a fresh `w * h * 3` float buffer (100 MB at 4K) every pass! |
| `PERF-CORE-04` | `dither.rs`, `preprocess.rs` | **High** | Spawns brand-new OS threads via `std::thread::scope` twice per frame instead of reusing a persistent zero-overhead worker pool (`Condvar`/atomics). |
| `PERF-CORE-05` | `dither.rs:633,813-842` | **Extreme** | Ordered dithering dispatches `match algo` + `OnceLock` + `% dim` inside the inner pixel loop and writes unused `out_grid_rgb` for every pixel in indexed mode; `dither_rgb_channels` is completely single-threaded. |
| `PERF-CORE-06` | `dither.rs:566,704` | **High** | `dither_rgba_frame` allocates a fresh `out_w * out_h` `idx_buf` (8.3 MB at 4K) even when callers (GUI preview, video pipe) immediately drop it; error diffusion allocates a full-frame `f32` buffer (33 MB at 4K) instead of a compact 4-row ring buffer. |
| `PERF-CORE-07` | `matrices.rs:254`, `dither.rs:742` | **High** | Riemersma stores `Vec<(usize, usize)>` (16 bytes/px, 133 MB at 4K) and evaluates `d2xy` over `side²` (16.7M iterations at 4K) instead of pruned Hilbert recursion emitting compact `Vec<u32>`. |
| `PERF-CORE-08` | `raster.rs:25-46` | **High** | Single-threaded, allocates `x_map`, performs byte-by-byte writes instead of parallel pre-packed `u32` palette writes + row `copy_from_slice` replication. |
| `PERF-CORE-09` | `png_codec.rs`, `gif_codec.rs` | **Medium** | Bit-by-bit `crc32` (8 iterations/byte), loop-based bit reversal in `write_huff_msb`, per-frame LZW table allocations in `encode_gif`. |
| `PERF-GUI-01` | `sdf_render.rs`, `app.rs` | **Extreme** | Full-window aurora bokeh backdrop recomputed per paint (1M+ pixels, 4 radial tests/px); `draw_rounded_rect`/`draw_glass_card`/`draw_gloss_button` evaluate `sqrt()` on every interior pixel instead of flat span fills + corner SDF bands; viewport compare resamples every paint even on split-divider drag; dithering runs synchronously on Win32 UI thread! |

---

## 3. Phase 2 — Measured Unmodified v1.0.0 BEFORE Baselines

*Hardware: Windows 11 x64, 28 logical cores, `rustc 1.100.1` (`x86_64-pc-windows-gnullvm`, `--release`, `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`).*

### DSP Engine (median of 9 runs, 2 warmup)

| Workload | `500×500` | `720p (1280×720)` | `1080p (1920×1080)` | `4K (3840×2160)` |
| :--- | ---: | ---: | ---: | ---: |
| **Bayer 8×8 (`scale=1`)** | 12.48 ms (80.1 fps) | 41.93 ms (23.8 fps) | **96.74 ms (10.3 fps)** | **383.86 ms (2.6 fps)** |
| **Bayer 8×8 (`auto-scale`)** | 12.51 ms (80.0 fps) | 14.01 ms (71.4 fps) | 19.01 ms (52.6 fps) | 58.43 ms (17.1 fps) |
| **Blue Noise 64×64 (`scale=1`)** | 12.92 ms (77.4 fps) | 43.43 ms (23.0 fps) | 102.89 ms (9.7 fps) | 386.40 ms (2.6 fps) |
| **Blue Noise 64×64 (`auto-scale`)** | 12.63 ms (79.2 fps) | 14.59 ms (68.5 fps) | 20.30 ms (49.3 fps) | 59.47 ms (16.8 fps) |
| **Floyd–Steinberg (`scale=1`, serp.)** | 16.21 ms (61.7 fps) | 59.46 ms (16.8 fps) | 139.43 ms (7.2 fps) | 549.45 ms (1.8 fps) |
| **Floyd–Steinberg (`auto-scale`, serp.)** | 9.22 ms (108.4 fps) | 18.20 ms (55.0 fps) | 24.06 ms (41.6 fps) | 66.58 ms (15.0 fps) |
| **Riemersma (`auto-scale`)** | 17.48 ms (57.2 fps) | 19.40 ms (51.5 fps) | 24.69 ms (40.5 fps) | 71.61 ms (14.0 fps) |
| **Multi-Tone 4-Color (`scale=1`)** | 12.46 ms (80.3 fps) | 41.92 ms (23.9 fps) | 96.20 ms (10.4 fps) | 379.59 ms (2.6 fps) |
| **RGB Per-Channel (`scale=1`)** | 17.39 ms (57.5 fps) | 63.25 ms (15.8 fps) | 154.48 ms (6.5 fps) | 587.54 ms (1.7 fps) |
| **Full Photo Stack (`scale=1`)** | 78.44 ms (12.7 fps) | 284.26 ms (3.5 fps) | **655.28 ms (1.5 fps)** | **2,610.22 ms (0.4 fps)** |

*Peak RSS at 4K Full Photo Stack: **584.4 MB** (`342.8 MB` at 4K Bayer `scale=1`, `108.9 MB` at 1080p Bayer `scale=1`).*

### Codecs (1080p `1920×1080`, median of 9 runs)

| Codec | Median Time | Output Size |
| :--- | ---: | ---: |
| **PNG 1-bit `PLTE` encode** | 3.23 ms | 19,094 bytes |
| **GIF89a 2-color frame encode** | 8.33 ms | 30,725 bytes |

### GUI Frame Time & Resource Metrics (`1314×769`, `bench_1080p.png`, all 4 cards expanded)

| Scenario | Avg `WM_PAINT` | p99 `WM_PAINT` | Notes |
| :--- | ---: | ---: | :--- |
| **Idle Hover (30 moves)** | **41.91 ms** | 44.63 ms | ~23.9 fps max just moving cursor! |
| **Right Rail Scroll (30 steps)** | **40.67 ms** | 45.53 ms | Unclipped text overlaps top bar |
| **Split-Divider Drag (30 steps)** | **41.26 ms** | 42.20 ms | Full SDF + resample every frame |
| **Rapid Slider Drag (20 steps)** | **53.72 ms** | 56.26 ms | Synchronous UI-thread dithering |

- **Idle CPU (3s, no input):** `0.00 ms` delta (`0.0%`, 28 logical cores; permanent 16 ms timer still armed).
- **Working Set RSS:** `43.51 MB` | **GDI:** `22` | **USER:** `15` | **Kernel Handles:** `201`

---

## 4. Phase 4 — v1.0.0 BEFORE vs. v1.1.0 AFTER Comparison

*Hardware: Windows 11 x64, 28 logical cores, `rustc 1.100.1` (`x86_64-pc-windows-gnullvm`, `--release`, `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`). Total `bench_v11` suite runtime dropped from **80.61 s** → **8.22 s** (**9.8×** overall).*

### DSP Engine (`dither_rgba_frame`, median of 9 runs, 2 warmup)

| Workload | Resolution | v1.0.0 BEFORE | v1.1.0 AFTER | Speedup |
| :--- | :--- | ---: | ---: | ---: |
| **Bayer 8×8 (`scale=1`)** | `500×500` | 12.48 ms (80.1 fps) | **0.32 ms** | **39.0×** |
| **Bayer 8×8 (`auto-scale`)** | `500×500` | 12.51 ms (80.0 fps) | **0.35 ms** | **35.7×** |
| **Blue Noise 64×64 (`scale=1`)** | `500×500` | 12.92 ms (77.4 fps) | **0.64 ms** | **20.2×** |
| **Blue Noise 64×64 (`auto-scale`)** | `500×500` | 12.63 ms (79.2 fps) | **0.62 ms** | **20.4×** |
| **Floyd–Steinberg (`scale=1`, serp.)** | `500×500` | 16.21 ms (61.7 fps) | **5.34 ms** | **3.0×** |
| **Floyd–Steinberg (`auto-scale`, serp.)** | `500×500` | 9.22 ms (108.4 fps) | **5.34 ms** | **1.7×** |
| **Riemersma (`auto-scale`)** | `500×500` | 17.48 ms (57.2 fps) | **5.90 ms** | **3.0×** |
| **Multi-Tone 4-Color (`scale=1`)** | `500×500` | 12.46 ms (80.3 fps) | **0.42 ms** | **29.7×** |
| **RGB Per-Channel (`scale=1`)** | `500×500` | 17.39 ms (57.5 fps) | **0.70 ms** | **24.8×** |
| **Full Photo Stack (`scale=1`)** | `500×500` | 78.44 ms (12.7 fps) | **1.75 ms** | **44.8×** |
| **Bayer 8×8 (`scale=1`)** | `720p` | 41.93 ms (23.8 fps) | **0.69 ms** | **60.8×** |
| **Bayer 8×8 (`auto-scale`)** | `720p` | 14.01 ms (71.4 fps) | **2.23 ms** | **6.3×** |
| **Blue Noise 64×64 (`scale=1`)** | `720p` | 43.43 ms (23.0 fps) | **1.09 ms** | **39.8×** |
| **Blue Noise 64×64 (`auto-scale`)** | `720p` | 14.59 ms (68.5 fps) | **2.30 ms** | **6.3×** |
| **Floyd–Steinberg (`scale=1`, serp.)** | `720p` | 59.46 ms (16.8 fps) | **17.61 ms** | **3.4×** |
| **Floyd–Steinberg (`auto-scale`, serp.)** | `720p` | 18.20 ms (55.0 fps) | **6.30 ms** | **2.9×** |
| **Riemersma (`auto-scale`)** | `720p` | 19.40 ms (51.5 fps) | **6.87 ms** | **2.8×** |
| **Multi-Tone 4-Color (`scale=1`)** | `720p` | 41.92 ms (23.9 fps) | **1.17 ms** | **35.8×** |
| **RGB Per-Channel (`scale=1`)** | `720p` | 63.25 ms (15.8 fps) | **1.82 ms** | **34.8×** |
| **Full Photo Stack (`scale=1`)** | `720p` | 284.26 ms (3.5 fps) | **4.37 ms** | **65.0×** |
| **Bayer 8×8 (`scale=1`)** | `1080p` | 96.74 ms (10.3 fps) | **1.68 ms (594.0 fps)** | **57.6×** |
| **Bayer 8×8 (`auto-scale`)** | `1080p` | 19.01 ms (52.6 fps) | **4.23 ms (236.1 fps)** | **4.5×** |
| **Blue Noise 64×64 (`scale=1`)** | `1080p` | 102.89 ms (9.7 fps) | **1.52 ms (660.1 fps)** | **67.7×** |
| **Blue Noise 64×64 (`auto-scale`)** | `1080p` | 20.30 ms (49.3 fps) | **4.51 ms** | **4.5×** |
| **Floyd–Steinberg (`scale=1`, serp.)** | `1080p` | 139.43 ms (7.2 fps) | **39.72 ms** | **3.5×** |
| **Floyd–Steinberg (`auto-scale`, serp.)** | `1080p` | 24.06 ms (41.6 fps) | **8.13 ms** | **3.0×** |
| **Riemersma (`auto-scale`)** | `1080p` | 24.69 ms (40.5 fps) | **8.77 ms** | **2.8×** |
| **Multi-Tone 4-Color (`scale=1`)** | `1080p` | 96.20 ms (10.4 fps) | **2.22 ms** | **43.3×** |
| **RGB Per-Channel (`scale=1`)** | `1080p` | 154.48 ms (6.5 fps) | **3.34 ms** | **46.3×** |
| **Full Photo Stack (`scale=1`)** | `1080p` | 655.28 ms (1.5 fps) | **7.96 ms (125.6 fps)** | **82.3×** |
| **Bayer 8×8 (`scale=1`)** | `4K` | 383.86 ms (2.6 fps) | **3.79 ms (263.9 fps)** | **101.3×** |
| **Bayer 8×8 (`auto-scale`)** | `4K` | 58.43 ms (17.1 fps) | **14.11 ms (70.9 fps)** | **4.1×** |
| **Blue Noise 64×64 (`scale=1`)** | `4K` | 386.40 ms (2.6 fps) | **4.08 ms (245.2 fps)** | **94.7×** |
| **Blue Noise 64×64 (`auto-scale`)** | `4K` | 59.47 ms (16.8 fps) | **14.74 ms** | **4.0×** |
| **Floyd–Steinberg (`scale=1`, serp.)** | `4K` | 549.45 ms (1.8 fps) | **155.97 ms** | **3.5×** |
| **Floyd–Steinberg (`auto-scale`, serp.)** | `4K` | 66.58 ms (15.0 fps) | **23.84 ms** | **2.8×** |
| **Riemersma (`auto-scale`)** | `4K` | 71.61 ms (14.0 fps) | **24.74 ms** | **2.9×** |
| **Multi-Tone 4-Color (`scale=1`)** | `4K` | 379.59 ms (2.6 fps) | **7.90 ms** | **48.0×** |
| **RGB Per-Channel (`scale=1`)** | `4K` | 587.54 ms (1.7 fps) | **13.43 ms** | **43.7×** |
| **Full Photo Stack (`scale=1`)** | `4K` | 2,610.22 ms (0.4 fps) | **30.21 ms (33.1 fps)** | **86.4×** |

### Zero-Alloc Preview Path (`dither_rgba_frame_preview`)

| Resolution & Scale | Median Time | Throughput |
| :--- | ---: | ---: |
| `1080p` Bayer 8×8 (`scale=1`) | **1.01 ms** | **991.9 fps** |
| `1080p` Bayer 8×8 (`auto-scale`) | **1.88 ms** | **530.7 fps** |
| `4K` Bayer 8×8 (`scale=1`) | **2.48 ms** | **403.8 fps** |
| `4K` Bayer 8×8 (`auto-scale`) | **3.89 ms** | **257.3 fps** |

### Peak RSS Memory Savings

| Workload | v1.0.0 BEFORE | v1.1.0 AFTER | Reduction |
| :--- | ---: | ---: | ---: |
| `1080p` Bayer `scale=1` | 108.9 MB | **42.5 MB** | **−61%** |
| `4K` Bayer `scale=1` | 342.8 MB | **113.1 MB** | **−67%** |
| `4K` Full Photo Stack | 584.4 MB | **239.0 MB** | **−59%** |

### Codecs (1080p `1920×1080`, median of 9 runs)

| Codec | v1.0.0 BEFORE | v1.1.0 AFTER | Output Size |
| :--- | ---: | ---: | ---: |
| **PNG 1-bit `PLTE` encode** | 3.23 ms | **2.58 ms** | 19,062 bytes |
| **GIF89a 2-color frame encode** | 8.33 ms | **8.11 ms** | 30,803 bytes |

### GUI Frame Time & Resource Metrics (`1314×769`, `bench_1080p.png`, all 4 cards expanded)

| Scenario | v1.0.0 Avg / p99 | v1.1.0 Avg / p99 | Speedup |
| :--- | ---: | ---: | ---: |
| **Idle Hover (30 moves)** | 41.91 / 44.63 ms | **3.17 / 5.68 ms** | **13.2×** |
| **Right Rail Scroll (30 steps)** | 40.67 / 45.53 ms | **2.93 / 3.85 ms** | **13.9×** |
| **Split-Divider Drag (30 steps)** | 41.26 / 42.20 ms | **3.05 / 3.92 ms** | **13.5×** |
| **Rapid Slider Drag (20 steps)** | 53.72 / 56.26 ms | **3.42 / 4.56 ms** | **15.7×** |

- **Unnecessary dithers during hover / scroll / split:** **`0`** (100% cached viewport BGRA compare).
- **Idle CPU (3s, no input):** `0.00 ms` delta (`0.0%`, strictly event-driven — no idle timer!).
- **Working Set RSS:** `44.84 MB` idle (`56.70 MB` / `60.21 MB` peak under 1080p bench) | **GDI:** `22` | **USER:** `16` | **Kernel Handles:** `204`.
- **Right-rail clipping check (`--smoke-verify-clip`):** **`pass`** — `changed_pixels_in_top_bar: 0` (`scroll_px: 869 / 1739`, `top_bar_h: 108`).
- **Double-click slider reset check (`--smoke-verify-dblclick`):** **`pass`** — `Exposure` `1.800 → 0.000`.
