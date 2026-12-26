# Changelog

All notable changes to **Duotone Studio** (<https://github.com/Sarjekar/duotone-studio>) are documented in this file.

## [1.1.0] — 2026-12-22

### Performance Overhaul (Zero External Dependencies — Pure Rust)
- **Persistent worker pool** (`duotone-core::pool`): Replaces per-frame `std::thread::scope` spawning with a reusable `Condvar`-parked pool (`0%` idle CPU).
- **Fused LUT preprocessing**: Precomputed 4096-entry `ToneLut` + 256-entry fixed-point `ChannelLuts` eliminate per-pixel `powf()`/`exp()`/`log()` calls; scalar-only modes skip `grid_rgb` entirely.
- **Fused 1:1 ordered fast paths**: Unrolled 8-pixel inner loops (`Bayer 8×8`, `Halftone 8×8`) achieving **57.6× faster 1080p Bayer 8×8** (`96.74 → 1.68 ms`; preview `1.01 ms` / `991.9 fps`) and **101.3× faster 4K Bayer 8×8** (`383.86 → 3.79 ms`; preview `2.48 ms` / `403.8 fps`).
- **Parallel O(1) sliding-window blur & unsharp mask**: Reuses scratch buffers (1-channel for Duotone/Multi-Tone). **86.4× faster 4K Full Photo Stack** (`2,610.22 → 30.21 ms`) with **59%–67% lower Peak RSS**.
- **Error diffusion, Riemersma & rasterizer**: Rolling 4-row padded ring buffers, unrolled Floyd–Steinberg, parallel 3-channel RGB error diffusion (`join3`), cached quadrant-pruned `Vec<u32>` Hilbert indices, and parallel fixed-point `u32` row-replication rasterizer.
- **Codec optimizations**: Compile-time CRC-32 & LSB-reversed Huffman LUTs, unrolled 1/2/4-bit PNG packing, and reusable `LzwEncoder` across GIF frames.
- **120+ FPS Frutiger Aero GUI**: Cached aurora backdrop DIB, split-band SDF glass rendering (no interior `sqrt()`), perimeter-only drop shadows, pre-scaled viewport BGRA compare buffers (`0` extra re-dithers on hover/scroll/split), non-blocking async `PreviewWorker` with draft drag scaling, strictly event-driven idle timer (`0%` idle CPU), and recycled playback ring buffers with non-blocking seek teardown.

### Fixed
- **Right-rail scroll clipping (`BUG-GUI-01`):** Added RAII GDI `DcClipGuard` (`SaveDC`/`IntersectClipRect`/`RestoreDC`), painted the top glass bar *after* the clipped right rail, and intersected rail hit rects with `rail_rect`.
- **Double-click slider reset (`BUG-GUI-02`):** Dispatched `WM_LBUTTONDBLCLK` on sliders *before* viewport Fit↔`1:1` toggle.
- **GUI & interaction polish (`BUG-GUI-03..18` + HiDPI):** Draggable inset glass scrollbar, dynamic card height clamping, hover-change-only repaints + `WM_MOUSELEAVE`, `ScreenToClient` on `WM_MOUSEWHEEL`, modal click-consume & wheel lock, DPI-scaled `WM_GETMINMAXINFO` & `WM_DPICHANGED` bounds, initial HiDPI window sizing, keyboard shortcuts (`0`/`F`/`1`/`Esc`), clickable inline hex editor (`Ctrl+V` paste) + persistent `ChooseColorW` custom colors, shared clamped split divider coordinates, exact inset slider track mapping, dedicated White Noise `Seed` / `Animate Grain` row, concurrent export guard with `%`/`fps` readout, `OnceLock`-cached DLL loaders, dynamic version titles, and narrow-width top-bar title clamping.
- **Core, codec & CLI fixes (`BUG-CORE-01..09` + RGB fix):** Preserved custom Multi-Tone palette order; shared global RGB palette across multi-frame GIF / Video→GIF exports; added `-fps_mode passthrough` + concurrent `stderr` draining in FFmpeg pipes; fixed negative-sum `normalize_channel_mix` polarity; flat-locked Black/White Point cuts in Error Diffusion & Riemersma; preserved valid `10 ms` GIF delays; fixed exact Diamond geometry; added CLI auto-scale default & aspect-locked `--out-width`/`--out-height`; added WIC `512 MB` / `u32::MAX` allocation guard; fixed RGB general-path `grid_alpha` slicing when `preserve_alpha == false`.

### Packaging
- GitHub Releases now attach direct standalone **`duotone.exe`** and **`duotone-cli.exe`** executables alongside `duotone-v1.1.0-windows-x64.zip` and unified `SHA256SUMS.txt`. Full details in [docs/AUDIT_v1.1.md](docs/AUDIT_v1.1.md).

## [1.0.0] — 2026-12-20

### Added
- Zero-dependency pure-Rust workspace (`duotone-core`, `duotone-cli`, `duotone-gui`).
- 18 dithering algorithms (6 Ordered/Video-Stable, 11 Error Diffusion, Riemersma Hilbert curve).
- 3 color modes: 1-Bit Duotone (6 presets), Multi-Tone Palette (`2..=16` stops, 4 presets), and RGB Per-Channel (`2..=16` levels/ch + saturation).
- Full photo pre-processing suite, dual grid sizing (`Pixel Size` / `Exact Grid Width`), `Square` / `Round Dot` / `Diamond` + `Pixel Gap`, and output sizing.
- Pure-Rust lossless PNG (`1/2/4/8-bit PLTE`, `24/32-bit RGB/RGBA`) and GIF89a LZW (`min_code_size >= 2`, all 4 disposal methods) codecs.
- Native Windows WIC image decoder with EXIF orientation and Job-Object-contained FFmpeg streaming video pipeline (`lossless`, `archive`, `high444`, `compat`, `gif`).
- Frutiger Aero native Win32 GUI (`Crystal Sky` & `Dark Aero Midnight`), live playback bar, Before/Split/After divider, Reset controls, pure-Rust COFF `.rsrc` embedding, PE64 auditor, CI/Release workflows, and MIT license.
