<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/hero-dark.svg">
  <img alt="Duotone Studio v1.1.0 — 1-Bit & Multi-Tone Dither Studio" src="docs/assets/hero-light.svg" width="100%">
</picture>

<br>

<p>
  <a href="https://github.com/Sarjekar/duotone-studio/releases/tag/v1.1.0"><img src="docs/assets/pills/download-v1.1.0.svg" alt="Download v1.1.0 (.exe)" height="27"></a>
  <a href="#features"><img src="docs/assets/pills/pure-rust.svg" alt="Pure Rust · 0 Crates" height="27"></a>
  <a href="#reference"><img src="docs/assets/pills/algorithms-18.svg" alt="18 Algorithms" height="27"></a>
  <a href="#performance"><img src="docs/assets/pills/speed-800fps.svg" alt="800+ FPS @ 1080p" height="27"></a>
  <a href="#quick-start"><img src="docs/assets/pills/windows-portable.svg" alt="Windows 10/11 Portable" height="27"></a>
  <a href="LICENSE"><img src="docs/assets/pills/license-mit.svg" alt="MIT License" height="27"></a>
</p>

<p>
  <strong>A native, zero-dependency Rust dithering workstation for Windows 10/11.</strong><br>
  Drop in any image, animated GIF, or video to apply 18 dithering algorithms across 1-Bit Duotone, Multi-Tone (2–16 colors), or RGB Per-Channel modes — with live real-time playback, lossless indexed PNG &amp; GIF89a codecs, and a crisp <strong>Frutiger Aero</strong> glass interface in a single sub-1 MB portable executable.
</p>

<p>
  <a href="#quick-start">Quick Start</a> ·
  <a href="#features">Features</a> ·
  <a href="#performance">Performance</a> ·
  <a href="#reference">Reference</a> ·
  <a href="#documentation">Docs</a>
</p>

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/divider-dark.svg">
  <img alt="" src="docs/assets/divider-light.svg" width="100%">
</picture>

<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/shots/dark-aero.png">
  <img alt="Duotone Studio Frutiger Aero Interface" src="docs/shots/sky-studio.png" width="96%">
</picture>

<p><sub>Automatically switches between <strong>Crystal Sky</strong> (GitHub Light) and <strong>Dark Aero Midnight</strong> (GitHub Dark).</sub></p>

| Photo Adjustments & Liquid Sliders | Live GIF & Video Playback | High-DPI Scaling (150%) |
| :---: | :---: | :---: |
| <img src="docs/shots/sky-adjustments.png" alt="Photo Adjustments card with liquid droplet sliders" width="100%"> | <img src="docs/shots/playback-mode.png" alt="Live animated GIF playback bar and timeline scrubber" width="100%"> | <img src="docs/shots/hidpi-150.png" alt="Per-Monitor V2 HiDPI scaling at 150 percent" width="100%"> |

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/divider-dark.svg">
  <img alt="" src="docs/assets/divider-light.svg" width="100%">
</picture>

## Quick Start

### 1. Direct Download (Recommended)

Grab the standalone Windows x64 binaries directly from **[Releases → v1.1.0](https://github.com/Sarjekar/duotone-studio/releases/tag/v1.1.0)** — no installer, no zip extraction required, and no `VCRUNTIME140.dll` needed:

| File | Size | Purpose |
| :--- | ---: | :--- |
| **`duotone.exe`** | `962 KB` | Standalone Frutiger Aero GUI — double-click to launch |
| **`duotone-cli.exe`** | `812 KB` | Standalone Console CLI & interactive drag-and-drop mode |
| **`duotone-v1.1.0-windows-x64.zip`** | `871 KB` | Optional portable bundle with `README.md`, `LICENSE`, and checksums |
| **`SHA256SUMS.txt`** | `412 B` | SHA-256 hashes for verifying every release artifact |

> [!NOTE]
> **Images (PNG, JPEG, BMP, TIFF, WebP) and Animated GIFs work 100% natively with zero external tools.** To play or export video files, place `ffmpeg.exe` and `ffprobe.exe` next to `duotone.exe`, point `DUOTONE_FFMPEG` / `DUOTONE_FFPROBE` at them, or add them to `PATH`.

> [!TIP]
> Unsigned open-source builds may show a Windows SmartScreen prompt on first launch. Verify downloads against `SHA256SUMS.txt` using `Get-FileHash -Algorithm SHA256 .\duotone.exe`.

### 2. 10-Second CLI Examples

```powershell
# Launch interactive drag-and-drop mode
.\duotone-cli.exe

# 1-Bit Duotone Bayer 8×8 -> lossless 1-bit PLTE PNG (smart auto-scale)
.\duotone-cli.exe -i photo.jpg -o photo_dither.png --algo bayer --matrix 8

# Multi-Tone 4-Color Aero Glass with round dots and 25% Paper gap
.\duotone-cli.exe -i photo.png -o dots.png --palette aero-glass-4 `
  --scale 6 --pixel-shape round --pixel-gap 25

# Bit-exact 1080p video -> lossless x264rgb MKV (requires local ffmpeg/ffprobe)
.\duotone-cli.exe -i clip.mp4 -o clip_duotone.mkv --algo blue-noise --quality lossless
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/divider-dark.svg">
  <img alt="" src="docs/assets/divider-light.svg" width="100%">
</picture>

## Features

| Area | Capabilities |
| :--- | :--- |
| **3 Color Modes** | **1-Bit Duotone** (6 presets, custom `ChooseColorW` picker, inline hex edit + `Ctrl+V`, Swap), **Multi-Tone Palette** (`2–16` custom luminance stops, 4 presets, add/remove/reverse preserving user order), and **RGB Per-Channel** (`2–16` levels/ch + `0–200%` saturation). |
| **18 Dithering Algorithms** | **6 Ordered / Video-Stable** (zero frame boiling), **11 Error Diffusion** (toggleable serpentine scan + `0–200%` strength), and **Riemersma** (Hilbert curve). |
| **Photo Pre-Processing** | Exposure (`-3..+3 EV`), Brightness, Contrast, Gamma (`0.10..5.00`), Highlights, Shadows, Black/White Point flat-cut lock, Threshold Bias, Pre-Blur/Denoise, 3×3 unsharp Sharpen, normalized R/G/B Channel Mixer (`-100..+200%`), Linear Light IEC 61966-2-1 LUT, and Invert Tones. |
| **Grid & Dot Geometry** | `Pixel Size` (`1–64 px`, resolution-aware auto default) or `Exact Grid Width` (`16–4096 px`), `Square` / `Round Dot` / `Diamond` shapes, `Pixel Gap` (`0–50%` filled with Paper color), and flexible output scaling (`Native`, `0.5×`–`4×`, or custom `W×H`). |
| **Live Playback Studio** | Real-time GIF and video playback at native FPS / per-frame delays with live parameter tweaking, timeline scrubber, loop toggle, and recycled frame ring buffer for flat RAM usage. |
| **Lossless Native Codecs** | Original pure-Rust RFC 1950/1951 Zlib+Deflate PNG encoder (`1/2/4/8-bit PLTE` and `24/32-bit RGB/RGBA`), streaming GIF89a LZW codec (`min_code_size >= 2`, all 4 disposal methods), WIC image decoder with EXIF orientation, and Job-Object-contained FFmpeg video pipes. |
| **Frutiger Aero Native GUI** | Pure-Rust SDF frosted glass cards, cached sky-aurora bokeh backdrop, glossy Aqua & Eco-Emerald controls, liquid droplet sliders, ClearType `Segoe UI`, **Crystal Sky / Dark Aero** toggle, DWM Acrylic/rounded corners, and Per-Monitor V2 DPI scaling. |
| **Zero Dependencies** | Empty `[dependencies]`, `[dev-dependencies]`, and `[build-dependencies]` across the entire workspace — only Rust `std` and built-in Windows 10/11 system DLLs. |

### What's New in v1.1.0

- **57×–101× faster ordered dithering** via a persistent `Condvar` worker pool, fused single-pass LUT preprocessing, unrolled 8-pixel inner loops, and parallel `u32` rasterization.
- **13×–16× faster Frutiger Aero GUI** (`~3 ms` `WM_PAINT`, `0%` idle CPU) with cached aurora backdrop, pre-scaled viewport buffers (`0` extra re-dithers on hover/scroll/split), and a non-blocking async preview worker.
- **30 bugs fixed**, including right-rail scroll clipping behind the top bar, double-click slider reset, shared multi-frame RGB GIF palettes, preserved custom palette order, and deadlock-free FFmpeg pipes.
- **Direct standalone `.exe` downloads** published directly alongside checksums and the optional `.zip` bundle. See [CHANGELOG.md](CHANGELOG.md) and [docs/AUDIT_v1.1.md](docs/AUDIT_v1.1.md).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/divider-dark.svg">
  <img alt="" src="docs/assets/divider-light.svg" width="100%">
</picture>

## Performance

Measured in release mode (`opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, Windows 11 x64, 28 cores, 1-Bit Duotone, median of 9 runs via `bench_v11`):

| Workload | `500×500` | `720p` | `1080p` | `4K` |
| :--- | ---: | ---: | ---: | ---: |
| **Bayer 8×8 (`scale=1`)** | `0.32 ms` | `0.69 ms` | **`1.68 ms`** (`57.6×` faster) | **`3.79 ms`** (`101.3×` faster) |
| **Blue Noise 64×64 (`scale=1`)** | `0.64 ms` | `1.09 ms` | **`1.52 ms`** (`67.7×` faster) | **`4.08 ms`** (`94.7×` faster) |
| **Floyd–Steinberg (`scale=1`, serp.)** | `5.34 ms` | `17.61 ms` | `39.72 ms` (`3.5×` faster) | `155.97 ms` (`3.5×` faster) |
| **Multi-Tone 4-Color (`scale=1`)** | `0.42 ms` | `1.17 ms` | `2.22 ms` (`43.3×` faster) | `7.90 ms` (`48.0×` faster) |
| **Full Photo Stack (`scale=1`)** | `1.75 ms` | `4.37 ms` | **`7.96 ms`** (`82.3×` faster) | **`30.21 ms`** (`86.4×` faster) |

- **Zero-alloc preview path (`dither_rgba_frame_preview`, Bayer 8×8):** **`1.01 ms` (`991.9 fps`)** at 1080p · **`2.48 ms` (`403.8 fps`)** at 4K. *(Gate 2 sustained multicore loop reached **`1.25 ms` / `802.6 fps`** at 1080p and **`3.71 ms` / `269.4 fps`** at 4K.)*
- **Memory & codecs:** Peak RSS dropped **59%–67%** (`342.8 → 113.1 MB` at 4K Bayer `scale=1`). 1080p PNG 1-bit `PLTE` encodes in **`2.58 ms`**; GIF89a 2-color frame in **`8.11 ms`**.
- **GUI responsiveness (`1314×769`, all 4 cards open):** hover **`3.17 ms`**, rail scroll **`2.93 ms`**, split-divider drag **`3.05 ms`**, async slider drag **`3.42 ms`** — **`0`** unnecessary re-dithers on nav, **`0%`** idle CPU.

Full v1.0.0 BEFORE vs. v1.1.0 AFTER tables live in [docs/AUDIT_v1.1.md](docs/AUDIT_v1.1.md).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/divider-dark.svg">
  <img alt="" src="docs/assets/divider-light.svg" width="100%">
</picture>

## Reference

<details>
<summary><strong>All 18 Dithering Algorithms (<code>--algo</code>)</strong></summary>

#### Ordered / Point-Wise *(100% Temporally Stable for Video & GIF)*
| CLI Slug | Algorithm | Details |
| :--- | :--- | :--- |
| `bayer` *(default)* | Bayer Ordered | Recursive `2×2`, `4×4`, `8×8` *(default)*, `16×16`; `(M + 0.5) / n²` |
| `halftone` | Halftone Clustered | Classical 45° print screen (`4×4` & Ulichney `8×8` *(default)*) |
| `blue-noise` | Blue Noise (64×64) | Pure-Rust 4-phase Void-and-Cluster toroidal Gaussian (`σ = 1.9`) |
| `ign` | Interleaved Grad. Noise | Jimenez formula evaluated strictly in `f64` |
| `white-noise` | White Noise | Deterministic spatial integer hash, `--seed` & `--animate-noise` |
| `threshold` | Hard Threshold | Crisp constant `0.5` stencil cut |

#### Error Diffusion *(Toggleable Serpentine Scan + `0–200%` Strength + Rolling 4-Row Buffer)*
| CLI Slug | Algorithm | Divisor |
| :--- | :--- | :--- |
| `floyd-steinberg` | Floyd–Steinberg | `/16` |
| `false-floyd-steinberg` | False Floyd–Steinberg | `/8` |
| `atkinson` | Atkinson | `/8` *(6/8 non-conserving)* |
| `jarvis-judice-ninke` | Jarvis–Judice–Ninke | `/48` |
| `stucki` | Stucki | `/42` |
| `burkes` | Burkes | `/32` |
| `sierra3` | Sierra-3 (Full) | `/32` |
| `sierra2` | Two-Row Sierra | `/16` |
| `sierra-lite` | Sierra Lite | `/4` |
| `shiau-fan` | Shiau–Fan | `/16` *(worm-suppressing)* |
| `stevenson-arce` | Stevenson–Arce | `/200` *(sparse blue-noise-like)* |

#### Space-Filling Curve
| CLI Slug | Algorithm | Details |
| :--- | :--- | :--- |
| `riemersma` | Riemersma (Hilbert) | Quadrant-pruned 2D Hilbert traversal, `q = 16` exponential decay (`1/16`) |

</details>

<details>
<summary><strong>Color Modes &amp; Built-in Presets (<code>--preset</code> / <code>--palette</code>)</strong></summary>

#### 1-Bit Duotone *(Default — Strict 2 Colors)*
| Preset ID | Name | Ink | Paper |
| :--- | :--- | :--- | :--- |
| `cobalt-mint` *(default)* | Cobalt Mint | `#0825D8` | `#E2FBE8` |
| `aero-cyan` | Aero Cyan | `#0052A3` | `#E5FAFF` |
| `classic-1bit` | Classic 1-Bit | `#000000` | `#FFFFFF` |
| `crimson-cream` | Crimson Cream | `#C41E3A` | `#F7F1E1` |
| `emerald-paper` | Emerald Paper | `#046A38` | `#F4F1E8` |
| `amber-obsidian` | Amber Obsidian | `#141009` | `#FFC24B` |

#### Multi-Tone Palette *(2–16 Custom Stops)*
| Preset ID | Name | Colors |
| :--- | :--- | :--- |
| `risograph-3` | 3-Color Risograph | `#0B2A6F`, `#E83F6F`, `#FBF6E9` |
| `gameboy-4` | 4-Tone Game Boy | `#0F380F`, `#306230`, `#8BAC0F`, `#9BBC0F` |
| `aero-glass-4` | 4-Tone Aero Glass | `#0A2E6E`, `#0B7AC8`, `#5BD2A8`, `#EEFAFF` |
| `mono-8` | 8-Tone Monochrome | `#000000` → `#FFFFFF` *(8 evenly spaced steps)* |

#### RGB Per-Channel
Applies the active dithering algorithm independently to R, G, and B channels with `--rgb-levels <2..16>` *(default `2`)* and `--saturation <0..200>` *(default `100`)*.

</details>

<details>
<summary><strong>Complete CLI Flag &amp; Exit Code Reference (<code>duotone-cli.exe</code>)</strong></summary>

| Group | Flags |
| :--- | :--- |
| **Input / Output** | `-i, --input <PATH>`, `-o, --output <PATH>` *(positional input/output also accepted)*, `--interactive`, `--format <auto\|match\|png\|gif>`, `--alpha <flatten\|preserve>`, `--json`, `-q, --quiet`, `-h, --help`, `-V, --version` |
| **Color & Palette** | `--color-mode <duotone\|palette\|rgb>`, `--preset <NAME>`, `--ink, --fg <#RRGGBB>`, `--paper, --bg <#RRGGBB>`, `--palette <#c1,#c2,...\|preset>`, `--swap` *(swaps Ink/Paper or reverses palette)*, `--rgb-levels <2..16>`, `--saturation <0..200>` |
| **Algorithm & Grid** | `--algo <SLUG>`, `--matrix <2\|4\|8\|16>` *(default `8`)*, `--dot-size <4\|8>` *(default `8`)*, `--serpentine [true\|false]` *(default `true`)*, `--no-serpentine`, `--strength <0..200>` *(default `100`)*, `--seed <u64>` *(default `42`)*, `--animate-noise`, `--scale <1..64>` *(default: auto)*, `--grid-width <16..4096>`, `--pixel-shape <square\|round\|diamond>` *(default `square`)*, `--pixel-gap <0..50>` *(default `0`)*, `--out-width <PX>`, `--out-height <PX>` *(single flag aspect-locks)* |
| **Photo Adjustments** | `--exposure <-3..+3>`, `--brightness <-100..+100>`, `--contrast <-100..+100>`, `--gamma <0.1..5.0>`, `--highlights <-100..+100>`, `--shadows <-100..+100>`, `--black-point <0..95>`, `--white-point <5..100>`, `--bias <-100..+100>`, `--blur <0..100>`, `--sharpen <0..100>`, `--channel-mix <R,G,B>` *(`-100..+200`)*, `--linear-light`, `--invert` |
| **Video & GIF** | `--quality <lossless\|archive\|high444\|compat\|gif>` *(default `lossless`)*, `--gif-fps <original\|1..60>` |

**Exit codes:** `0` success · `1` error · `2` usage · `130` cancelled (`Ctrl+C`).

Auto-scale defaults: `1 px` (`≤ 700 px`), `2 px` (`< 1600 px`), `3 px` (`< 2600 px`), `4 px` (`4K+`). With `--format match`, lossy `.jpg`/`.jpeg` outputs automatically redirect to lossless `.png` with a notice.

</details>

<details>
<summary><strong>GUI Shortcuts, Controls &amp; Output / Video Tiers</strong></summary>

#### Keyboard & Mouse (`duotone.exe`)
| Input | Action |
| :--- | :--- |
| `Ctrl+O` / drag-and-drop | Open image, animated GIF, or video |
| `Ctrl+E` | Export lossless output |
| `Ctrl+R` | Reset All to recommended defaults for current media |
| `Space` | Play / Pause animated GIF or video |
| `0` / `F` · `1` | Fit to viewport · Zoom `1:1` |
| `Esc` | Close picker modal, cancel inline hex edit, or cancel active drag |
| Double-click slider | Reset that individual slider to its recommended default |
| Click hex label | Inline edit Ink/Paper hex (`Enter` commit, `Esc` cancel, `Ctrl+V` paste) |
| Double-click canvas | Toggle Fit ↔ `1:1` |
| Mouse wheel / drag | Zoom canvas / pan (or scroll right rail cleanly behind top bar) |
| Card header `↺` icon | Reset that individual section to recommended defaults |

#### Video Export Tiers (`--quality`)
| Tier | Container & Encoder | Notes |
| :--- | :--- | :--- |
| `lossless` *(default)* | `.mkv` — `libx264rgb -crf 0 -preset medium -pix_fmt rgb24` | Mathematically bit-exact |
| `archive` | `.mkv` — `ffv1 -level 3 -pix_fmt gbrp` | Mathematically bit-exact archival |
| `high444` | `.mkv` — `libx264 -crf 12 -pix_fmt yuv444p` (Rec. 709) | Near-lossless full chroma |
| `compat` | `.mp4` — `libx264 -crf 14 -pix_fmt yuv420p` (Rec. 709, `+faststart`) | Auto-pads odd dims with Paper color |
| `gif` | `.gif` — Pure-Rust lossless GIF89a (`min_code_size >= 2`) | Optional `--gif-fps` cap |

Audio streams copy verbatim (`-c:a copy`) with automatic AAC (`192k`) fallback if the target container rejects the source codec.

</details>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/divider-dark.svg">
  <img alt="" src="docs/assets/divider-light.svg" width="100%">
</picture>

## Documentation

| Document | Description |
| :--- | :--- |
| [docs/BUILDING.md](docs/BUILDING.md) | Offline build instructions (`msvc` & `gnullvm`), checks, and Authenticode signing |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Workspace design, `unsafe` isolation, COFF `.rsrc` embedding, and DSP pipeline |
| [docs/AUDIT_v1.1.md](docs/AUDIT_v1.1.md) | Full v1.1.0 bug audit and BEFORE vs. AFTER benchmark report |
| [CHANGELOG.md](CHANGELOG.md) | Release history for v1.1.0 and v1.0.0 |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Zero-dependency guidelines and PR checklist |
| [SECURITY.md](SECURITY.md) | Security model, child-process containment, and vulnerability reporting |

### Troubleshooting

- **Video says FFmpeg not found:** Images and GIFs run natively without FFmpeg. Place `ffmpeg.exe` and `ffprobe.exe` beside `duotone.exe`, set `DUOTONE_FFMPEG` / `DUOTONE_FFPROBE`, or add them to `PATH`.
- **`.jpg` saved as `.png`:** Under `--format match`, lossy `.jpg`/`.jpeg` targets automatically redirect to lossless `.png` so chroma subsampling never blurs crisp dither dots.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/divider-dark.svg">
  <img alt="" src="docs/assets/divider-light.svg" width="100%">
</picture>

<div align="center">

<sub>MIT License · Copyright © 2026 <a href="https://github.com/Sarjekar"><strong>Sarjekar</strong></a> · <a href="https://github.com/Sarjekar/duotone-studio">github.com/Sarjekar/duotone-studio</a></sub>

</div>
