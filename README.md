# Duotone — 1-Bit & Multi-Tone Dither Studio (v1.0.0)

> **100% pure zero-dependency Rust** · Portable native Windows 10/11 executables (`duotone.exe` + `duotone-cli.exe`) · Refined **Frutiger Aero** SDF glass UI · Real-time GIF & video playback · Lossless 1/2/4-bit indexed PNG & GIF89a codecs

[![MIT License](https://img.shields.io/badge/license-MIT-0A7EE6.svg)](LICENSE)
[![Zero Dependencies](https://img.shields.io/badge/dependencies-0_external_crates-16A34A.svg)](#zero-dependency-architecture)
[![Platform](https://img.shields.io/badge/platform-Windows_10%2F11_x64-0078D4.svg)](#building--signing)

Created and maintained by **Sarjekar** — <https://github.com/Sarjekar/duotone-studio>

---

## Screenshots

| Crystal Sky (Default Frutiger Aero Light) | Photo Adjustments & Liquid Sliders |
| :---: | :---: |
| ![Duotone Studio Crystal Sky](docs/shots/sky-studio.png) | ![Photo Adjustments Card](docs/shots/sky-adjustments.png) |

| Dark Aero Midnight Theme | Live Animated GIF / Video Playback |
| :---: | :---: |
| ![Dark Aero Theme](docs/shots/dark-aero.png) | ![Playback Mode](docs/shots/playback-mode.png) |

---

## Highlights

- **Zero External Dependencies:** Every `Cargo.toml` in the workspace has empty `[dependencies]`, `[dev-dependencies]`, and `[build-dependencies]` — only Rust `std` plus hand-written Windows OS DLL FFI bindings (`kernel32`, `user32`, `gdi32`, `ole32`, `shell32`, `comdlg32`, and runtime-loaded `dwmapi`/`windowscodecs`).
- **Compact Portable Binaries:** `duotone.exe` (~780 KB) and `duotone-cli.exe` (~695 KB) with embedded Frutiger Aero glossy orb `.ico`, PE `VS_VERSIONINFO`, and Per-Monitor V2 DPI manifest emitted from pure Rust (`build.rs` COFF `.rsrc`).
- **100%-Original Codecs:**
  - Pure-Rust **RFC 1950/1951 Zlib + Deflate** encoder writing true **1-bit, 2-bit, 4-bit, and 8-bit `PLTE` indexed PNGs** as well as lossless 24-bit RGB / 32-bit RGBA PNGs.
  - Pure-Rust **GIF89a streaming LZW codec** supporting sub-frame rects, interlacing, all 4 disposal methods (`Any`, `Keep`, `Background`, `Previous`), transparency, variable centisecond delays (`0 ms` clamped safely), loop counts, and strict **`LZW Minimum Code Size >= 2`**.
  - Native **Windows Imaging Component (WIC)** COM decoder (`windowscodecs.dll`) for PNG, JPEG, BMP, TIFF, and WebP with EXIF orientation correction.
- **Full Creative Freedom:** 18 dithering algorithms, 3 color modes (`1-Bit Duotone`, `Multi-Tone 2–16`, `RGB Per-Channel`), pixel dot geometry (`Square` / `Round Dot` / `Diamond` + `Pixel Gap 0–50%`), dual grid sizing (`Pixel Size 1–64 px` or `Exact Grid Width 16–4096 px`), and complete darkroom photo pre-processing.
- **Frutiger Aero Studio UI (`duotone.exe`):** Pure-Rust anti-aliased SDF frosted glass cards, luminous sky-aurora bokeh backdrop, glossy Aqua & Eco-Emerald two-stage specular controls, crystal liquid sliders with spherical droplet thumbs, ClearType `Segoe UI`, **Crystal Sky / Dark Aero** theme toggle, glowing **Before / Split / After** divider, and Per-Monitor V2 DPI scaling (100%–200%+).
- **Streaming Video Pipeline (Optional Local FFmpeg):** Constant $O(W \times H)$ RAM pipes wrapped in a Win32 **Job Object** (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) and `CREATE_NO_WINDOW`. Images and Animated GIFs work 100% natively without FFmpeg.

---

## Complete 18-Algorithm Dithering Suite (`--algo`)

### Group 1 — Ordered / Point-Wise *(100% Temporally Stable for Video & GIF)*
| CLI Slug | Algorithm | Notes |
| :--- | :--- | :--- |
| `bayer` *(default)* | Bayer Ordered | Recursive $2\times2, 4\times4, 8\times8, 16\times16$, centered `(M+0.5)/n²` |
| `halftone` | Halftone Clustered Dot | Classical 45° print screen (`4×4` & Ulichney `8×8` dual-cell) |
| `blue-noise` | Blue Noise (Void-and-Cluster `64×64`) | Pure-Rust 4-phase toroidal Gaussian generator ($\sigma = 1.9$) |
| `ign` | Interleaved Gradient Noise | Jimenez formula evaluated strictly in `f64` |
| `white-noise` | White Noise | Deterministic spatial hash with seed + optional animated grain |
| `threshold` | Hard Threshold | Crisp constant `0.5` stencil cut |

### Group 2 — Error Diffusion *(Serpentine Scan + `0–200%` Strength + `[-0.25, 1.25]` Clamping)*
| CLI Slug | Algorithm | Divisor |
| :--- | :--- | :--- |
| `floyd-steinberg` | Floyd–Steinberg | `/16` |
| `false-floyd-steinberg` | False Floyd–Steinberg | `/8` |
| `atkinson` | Atkinson | `/8` (6/8 non-conserving) |
| `jarvis-judice-ninke` | Jarvis–Judice–Ninke | `/48` |
| `stucki` | Stucki | `/42` |
| `burkes` | Burkes | `/32` |
| `sierra3` | Sierra-3 (Full) | `/32` |
| `sierra2` | Two-Row Sierra | `/16` |
| `sierra-lite` | Sierra Lite | `/4` |
| `shiau-fan` | Shiau–Fan | `/16` (worm-suppressing) |
| `stevenson-arce` | Stevenson–Arce | `/200` (sparse blue-noise-like) |

### Group 3 — Space-Filling Curve
| CLI Slug | Algorithm | Notes |
| :--- | :--- | :--- |
| `riemersma` | Riemersma (Hilbert Curve) | Clipped 2D Hilbert traversal, `q = 16` exponential decay |

---

## Full Photo, Color & Pixel Controls

- **Photo Pre-Processing:** Exposure (`-3..+3 EV`), Brightness (`-100..+100`), Contrast (`-100..+100`), Gamma (`0.10..5.00`), Highlights (`-100..+100`), Shadows (`-100..+100`), Black Point / Low Cut (`0..95%`), White Point / High Cut (`5..100%`), Threshold Bias (`-100..+100`), Pre-Blur / Denoise (`0..100`), 3×3 Detail Sharpen (`0..100`), R/G/B Channel Mixer (`-100..+200%`, normalized), Linear Light IEC 61966-2-1 LUT toggle, Invert Tones toggle.
- **Grid & Pixel Geometry:** `Pixel Size` (`1..64 px`, smart auto default) or `Exact Grid Width` (`16..4096 px`), `Square` / `Round Dot` / `Diamond`, `Pixel Gap` (`0..50%` filled with Paper color), Output Sizing (`Native`, `0.5×`, `1×`, `2×`, `4×`, or custom `W×H`).
- **Color Modes:**
  1. **1-Bit Duotone *(Default — 2 Colors)*:** *Cobalt Mint* (`#0825D8`/`#E2FBE8`), *Aero Cyan* (`#0052A3`/`#E5FAFF`), *Classic 1-Bit* (`#000000`/`#FFFFFF`), *Crimson Cream* (`#C41E3A`/`#F7F1E1`), *Emerald Paper* (`#046A38`/`#F4F1E8`), *Amber Obsidian* (`#141009`/`#FFC24B`), plus custom color pickers and Swap.
  2. **Multi-Tone Palette (`2..16` stops):** *3-Color Risograph*, *4-Tone Game Boy*, *4-Tone Aero Glass*, *8-Tone Monochrome*, plus add/remove/reverse/edit stops.
  3. **RGB Per-Channel:** Per-channel dithering with `2..16` levels/channel and `0..200%` saturation.

---

## Measured Pure-Rust Multicore Benchmarks

Measured in release mode (`opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, Bayer `8×8`, 1-Bit Duotone, reusable `DitherScratch` buffers):

| Resolution | Frame Time | Throughput | Peak RSS |
| :--- | ---: | ---: | ---: |
| `500 × 500` | **6.20 ms** | **161.2 fps** | 21.5 MB |
| `720p (1280 × 720)` | **21.49 ms** | **46.5 fps** | 40.9 MB |
| `1080p (1920 × 1080)` | **46.98 ms** | **21.3 fps** | 76.1 MB |
| `4K (3840 × 2160)` | **186.21 ms** | **5.4 fps** | 266.0 MB |

---

## Usage

### GUI (`duotone.exe`)
Double-click `duotone.exe` or drag and drop any image, animated GIF, or video onto the window.
- `Ctrl+O` — Open file
- `Ctrl+E` — Export lossless output
- `Ctrl+R` — Reset All to smart recommended defaults for the current media
- `Space` — Play / Pause live GIF or video playback
- **Double-click slider** — Reset that individual slider
- **Mouse wheel** — Zoom canvas (or scroll right control rail)
- **Double-click canvas** — Toggle Fit ↔ `1:1`

### CLI (`duotone-cli.exe`)
```powershell
# Interactive drag-and-drop prompt
.\duotone-cli.exe

# 1-Bit Duotone Bayer 8x8 -> true 1-bit PLTE PNG
.\duotone-cli.exe -i photo.jpg -o photo_dither.png --algo bayer --matrix 8 --scale 2

# Multi-Tone 4-Color Aero Glass with Round Dots and Gap
.\duotone-cli.exe -i photo.png -o dots.png --color-mode palette --palette aero-glass-4 --scale 6 --pixel-shape round --pixel-gap 25

# Lossless 1080p Video -> x264rgb MKV (requires local ffmpeg.exe + ffprobe.exe)
.\duotone-cli.exe -i clip.mp4 -o clip_duotone.mkv --algo blue-noise --quality lossless

# Odd-dimension Video -> Compatible MP4 (auto-padded with Paper color)
.\duotone-cli.exe -i odd_clip.mkv -o odd_compat.mp4 --quality compat --paper "#E2FBE8"

# Video -> Lossless 2-Color Animated GIF89a
.\duotone-cli.exe -i clip.mp4 -o clip.gif --quality gif --gif-fps 24
```

Video encoding tiers: `lossless` (`libx264rgb -crf 0`), `archive` (`ffv1 -level 3 -pix_fmt gbrp`), `high444` (`libx264 -crf 12 yuv444p` Rec.709), `compat` (`libx264 -crf 14 yuv420p` Rec.709 + even-dim pad), `gif` (lossless GIF89a with optional FPS cap).

---

## Zero-Dependency Architecture

- `crates/duotone-core` — `#![forbid(unsafe_code)]` across DSP, dithering, matrices, rasterizer, PNG/Zlib/Deflate, GIF89a/LZW, and PE64 auditor; isolated audited `unsafe` strictly inside `win_wic.rs`, `win_job.rs`, and `win_metrics.rs`.
- `crates/duotone-cli` — Zero-dep CLI parser, interactive mode, `SetConsoleCtrlHandler`, pure-Rust COFF `.rsrc` builder.
- `crates/duotone-gui` — Native Win32 Frutiger Aero SDF glass studio, dynamic Win10/11 DPI & DWM loaders, pure-Rust COFF `.rsrc` builder.

---

## Building & Signing

See [docs/BUILDING.md](docs/BUILDING.md) for full `x86_64-pc-windows-gnullvm` and `x86_64-pc-windows-msvc` offline build instructions, Authenticode signing via `scripts/sign-release.ps1`, and Azure Trusted Signing CI notes.

## Troubleshooting

- **Video says FFmpeg not found:** Images and GIFs work 100% natively without FFmpeg. For video, place `ffmpeg.exe` and `ffprobe.exe` next to `duotone.exe`, set `DUOTONE_FFMPEG` / `DUOTONE_FFPROBE`, or add them to `PATH`.
- **`.jpg` redirected to `.png`:** With `--format match`, lossy `.jpg`/`.jpeg` targets are automatically redirected to lossless `.png` so JPEG chroma subsampling never blurs crisp dither dots.
- **SmartScreen warning on unsigned builds:** Release binaries ship with SHA-256 checksums (`SHA256SUMS.txt`). See [docs/BUILDING.md](docs/BUILDING.md) to sign your own builds with a trusted certificate.

## License

MIT License — Copyright (c) 2026 **Sarjekar** (<https://github.com/Sarjekar/duotone-studio>).
