# Changelog

All notable changes to **Duotone Studio** (<https://github.com/Sarjekar/duotone-studio>) are documented in this file.

## [1.1.0] — 2026-12-22

### Performance Overhaul (Zero External Dependencies — Pure Rust)
- **Persistent zero-overhead DSP worker pool** (`duotone-core::pool`): Eliminates per-frame OS thread creation (`std::thread::scope`), parking workers via `Condvar` at 0% CPU when idle.
- **Fused single-pass LUT preprocessing**: Precomputed 4096-entry `ToneLut` + 256-entry fixed-point `ChannelLuts` eliminate all per-pixel `powf()`/`exp()`/`log()` calls; scalar-only mode skips `grid_rgb` completely for Duotone & Multi-Tone.
- **Fused 1:1 ordered dithering fast paths**: Single-pass RGBA → LUT → pre-scaled threshold → packed `u32` RGBA output with unrolled 8-pixel inner loops (`Bayer 8×8`, `Halftone 8×8`). **57× faster 1080p Bayer 8×8** (`96.74 ms → 1.68 ms`, preview `1.01 ms` / `992 fps`) and **101× faster 4K Bayer 8×8** (`383.86 ms → 3.79 ms`, preview `2.48 ms` / `404 fps`).
- **Parallel O(1) sliding-window separable box blur & unsharp mask**: Reuses scratch buffers (zero per-pass allocation), running 1-channel for Duotone/Multi-Tone. **86× faster 4K Full Photo Stack** (`2,610 ms → 30.2 ms`) with **59% lower Peak RSS**.
- **Rolling 4-row padded error-diffusion ring buffers** + unrolled Floyd–Steinberg fast path + parallel 3-channel RGB error diffusion (`join3`) + cached compact `Vec<u32>` bounding-box-pruned Hilbert indices for Riemersma.
- **Parallel `u32` rasterizer**: Eliminates per-pixel division with fixed-point stepping and row `copy_from_slice` replication.
- **Codec speedups**: Compile-time 256-entry CRC-32 LUT, compile-time LSB-reversed fixed Huffman LUTs, unrolled 1/2/4-bit PNG byte packing, and reusable `LzwEncoder` across GIF frames.
- **120+ FPS Frutiger Aero GUI overhaul**:
  - Cached sky-aurora + bokeh backdrop DIB (rebuilt only on resize/theme change).
  - Split-band SDF rounded rects, glass cards, and gloss buttons (zero `sqrt()` on interior spans) + perimeter-only drop shadows + exact `/255` fixed-point integer alpha blending.
  - Pre-scaled cached viewport buffers (`vp_orig_bgra` / `vp_dither_bgra`) so Before/Split/After divider drags composite via `copy_from_slice` with zero dithering or resampling.
  - Non-blocking background `PreviewWorker` thread with atomic latest-request coalescing and draft preview during active 4K+ slider drags (snapping cleanly to exact 1:1 on mouse release).
  - Strictly event-driven timer (0% idle CPU when paused/idle).
  - Recycled buffer pools, `Condvar` backpressure, stale-frame drop, and non-blocking seek teardown in `playback.rs`.

### Fixed
- **Right control rail scroll overlap (`BUG-GUI-01`):** Added strict RAII GDI `DcClipGuard` (`SaveDC`/`IntersectClipRect`/`RestoreDC`) on rail text, painted Top Glass Bar *after* the clipped right rail, and intersected every rail hit rect with `rail_rect` so scrolled controls/text can never bleed over or click through the top bar.
- **Double-click slider reset (`BUG-GUI-02`):** Handled `WM_LBUTTONDBLCLK` on sliders *before* viewport Fit↔1:1 toggle so double-clicking any slider immediately resets it to its recommended default.
- **UI & interaction polish (`BUG-GUI-03..18`):** Added draggable inset glass scrollbar, immediate dynamic scroll clamping, hover-change-only repaints + `WM_MOUSELEAVE`, `ScreenToClient` on `WM_MOUSEWHEEL`, modal click-consume & wheel blocking, DPI-scaled `WM_GETMINMAXINFO` & `WM_DPICHANGED` suggested rect, keyboard shortcuts (`0`/`F`/`1`/`Esc`), inline clickable Ink/Paper hex editor with clipboard paste (`Ctrl+V`) + persistent `ChooseColorW` custom colors, shared clamped split divider coordinates, exact inset slider track mapping, dedicated White Noise `Seed` + `Animate Grain` row, concurrent export guard with live `%`/`fps` readout, `OnceLock`-cached DLL loaders, and dynamic version window titles.
- **Core, codec & CLI fixes (`BUG-CORE-01..09`):** Preserved user Multi-Tone palette order (`ReversePalette` no longer silently re-sorted); fixed shared deterministic Global Color Table across multi-frame RGB Per-Channel GIF / Video→GIF exports; added `-fps_mode passthrough` + deadlock-free stderr handling in FFmpeg video pipes; fixed negative-sum `normalize_channel_mix` polarity; flat-locked Black/White Point cuts in Error Diffusion & Riemersma (zero stray dots); preserved valid `10 ms` (`1 cs`) GIF delays; fixed exact Diamond dot geometry; implemented CLI auto-scale default & aspect-locked `FitWidth`/`FitHeight`; added 512 MB / `u32::MAX` WIC allocation guard.

### Packaging & Releases
- GitHub Releases now attach **direct standalone one-click runnable `duotone.exe` and `duotone-cli.exe`** alongside `duotone-v1.1.0-windows-x64.zip` and unified `SHA256SUMS.txt`.

## [1.0.0] — 2026-12-20

### Added
- **Zero-dependency pure-Rust workspace** (`duotone-core`, `duotone-cli`, `duotone-gui`).
- **18 dithering algorithms**: Bayer (`2×2`–`16×16`), Halftone Clustered Dot (`4×4` & Ulichney `8×8`), Void-and-Cluster `64×64` Blue Noise ($\sigma = 1.9$), Interleaved Gradient Noise (`f64`), White Noise (seed + optional per-frame grain), Hard Threshold, Floyd–Steinberg, False Floyd–Steinberg, Atkinson, Jarvis–Judice–Ninke, Stucki, Burkes, Sierra-3, Two-Row Sierra, Sierra Lite, Shiau–Fan, Stevenson–Arce, and Riemersma (Hilbert curve).
- **3 color modes**: 1-Bit Duotone (6 built-in presets including Cobalt Mint default), Multi-Tone Palette (`2..=16` custom stops + 4 presets), and RGB Per-Channel (`2..=16` levels/ch + saturation).
- **Complete photo pre-processing**: Exposure, Brightness, Contrast, Gamma, Highlights, Shadows, Black/White Point flat-cut lock, Threshold Bias, Pre-Blur/Denoise, 3×3 unsharp Sharpen, normalized R/G/B Channel Mixer, Linear Light IEC 61966-2-1 LUTs, and Invert Tones.
- **Pixel geometry & grid modes**: `Pixel Size` (`1..64 px`) and `Exact Grid Width` (`16..4096 px`), `Square` / `Round Dot` / `Diamond` shapes, `Pixel Gap` (`0..50%`), and flexible output sizing.
- **Pure-Rust lossless codecs**: RFC 1950/1951 Zlib+Deflate PNG encoder (`1-bit`, `2-bit`, `4-bit`, `8-bit` `PLTE`, 24-bit RGB, 32-bit RGBA), GIF89a streaming LZW codec (`min_code_size >= 2`, all 4 disposal methods, transparency, `0 ms` delay clamping, loop count).
- **Native Windows integration**: WIC COM decoder (`windowscodecs.dll`) with EXIF orientation correction; streaming Job Object FFmpeg video pipeline (`lossless`, `archive` `ffv1`/`gbrp`, `high444`, `compat` even-dim padded MP4, and `video -> GIF`) with audio copy + AAC fallback and FFmpeg 9+ `-fps_mode passthrough`.
- **Frutiger Aero native Win32 studio GUI (`duotone.exe`)**: Pure-Rust anti-aliased SDF glass renderer, Crystal Sky & Dark Aero Midnight themes, live animated GIF & video playback bar, glowing Before/Split/After divider, Reset All (`Ctrl+R`), section reset & double-click slider reset, `ChooseColorW`, Per-Monitor V2 DPI scaling, and DWM Acrylic/Rounded-Corner chrome.
- **Pure-Rust COFF `.rsrc` embedding & PE64 auditor**: Procedural Frutiger Aero orb `.ico` (32/48/64), `VS_VERSIONINFO` (`1.0.0.0`, `Sarjekar`), and Per-Monitor V2 DPI manifest without requiring `rc.exe` or `dumpbin.exe`.
- **GitHub packaging**: CI & Release workflows (`windows-latest` / `x86_64-pc-windows-msvc`), honest Authenticode signing script (`scripts/sign-release.ps1`), MIT license.
