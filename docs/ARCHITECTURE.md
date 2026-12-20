# Duotone Studio v1.0.0 — Architecture & Phase 0 Preflight

Copyright (c) 2026 Sarjekar — <https://github.com/Sarjekar/duotone-studio>

## Phase 0 Verified Local Toolchain

| Component | Detected Value |
| :--- | :--- |
| Host OS | Windows 11 (`Microsoft Windows [Version 10.0.26300.10251]`) |
| Rust Compiler | `rustc 1.100.1 (20ddd0171 2026-11-25)` |
| Cargo | `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| Clippy | `clippy 0.1.100 (20ddd01716 2026-11-25)` |
| Rustfmt | `rustfmt 1.11.0-stable (20ddd01716 2026-11-25)` |
| Active Target | `x86_64-pc-windows-gnullvm` (self-contained `rust-lld` / `ld.lld`) |
| Optional Local Media Tools | `ffmpeg 9.1` & `ffprobe 9.1` (full local build) |
| Version Control | `git` available |
| External Crates | **0** (all `Cargo.toml` files remain strictly empty of external crates) |

> Note: `x86_64-pc-windows-msvc` and `rc.exe`/`link.exe` are not installed on the local build machine, so local builds use the installed `x86_64-pc-windows-gnullvm` target strictly `--offline`, with pure-Rust COFF `.rsrc` embedding in `build.rs` and a pure-Rust PE64 auditor in `duotone-core`. GitHub Actions CI and Release workflows target `x86_64-pc-windows-msvc` on `windows-latest` with `-C target-feature=+crt-static`.

## Workspace Layout

```text
duotone-studio/
├── Cargo.toml                  # Zero-dependency workspace root
├── .cargo/config.toml          # Target-scoped MSVC static CRT config
├── rustfmt.toml                # Formatting rules
├── LICENSE                     # MIT (Copyright (c) 2026 Sarjekar)
├── crates/
│   ├── duotone-core/           # Pure-Rust DSP, 18 dithers, PNG/GIF codecs, WIC/Job/PE audit
│   ├── duotone-cli/            # Console CLI (duotone-cli.exe) + pure-Rust .rsrc build.rs
│   └── duotone-gui/            # Frutiger Aero Win32 GUI (duotone.exe) + pure-Rust .rsrc build.rs
├── docs/                       # ARCHITECTURE.md, BUILDING.md, shots/
├── scripts/                    # build-release.ps1, sign-release.ps1
└── .github/workflows/          # ci.yml, release.yml (windows-latest / MSVC)
```

## Safety & `unsafe` Isolation

- `crates/duotone-core`:
  - `#![forbid(unsafe_code)]` enforced on all DSP, dithering, matrix, raster, PNG, GIF, color, config, preprocess, media, and PE64 audit modules.
  - Audited `unsafe` is strictly isolated in:
    - `win_wic.rs`: COM `IWICImagingFactory` image decoding (`windowscodecs.dll`, `ole32.dll`) wrapped in RAII `ComPtr<T>`.
    - `win_job.rs`: Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) and `CREATE_NO_WINDOW` FFmpeg process containment.
    - `win_metrics.rs`: Read-only process RSS, Private Bytes, GDI/USER/Kernel handle counters for leak auditing.
- `crates/duotone-cli`:
  - Minimal `SetConsoleCtrlHandler` registration for clean `Ctrl+C` cancellation (exit code `130`).
- `crates/duotone-gui`:
  - Pure-Rust Frutiger Aero SDF software renderer into a 32-bit premultiplied DIBSection.
  - Win32 windowing, DWM Acrylic/Mica/rounded-corner chrome, DPI queries, `ChooseColorW`, `WM_DROPFILES`, and ClearType `Segoe UI` text drawing with strict RAII `Drop` wrappers on every GDI/Win32 handle.
  - Newer Windows 10/11 APIs (`SetProcessDpiAwarenessContext`, `GetDpiForWindow`, `AdjustWindowRectExForDpi`, `DwmSetWindowAttribute`, `DwmExtendFrameIntoClientArea`) are resolved dynamically via `LoadLibraryW` + `GetProcAddress` with clean fallbacks.

## Pure-Rust COFF `.rsrc` Embedding (No `rc.exe`)

Both `duotone-cli/build.rs` and `duotone-gui/build.rs` emit a valid x86_64 COFF object (`$OUT_DIR/duotone_res.o`, Machine `0x8664`) containing a `.rsrc` section with `IMAGE_REL_AMD64_ADDR32NB` (type `3`) relocations:
- `RT_ICON` (3) IDs 1, 2, 3 (32×32, 48×48, 64×64 procedurally rendered Frutiger Aero glossy orbs)
- `RT_GROUP_ICON` (14) ID 1
- `RT_VERSION` (16) ID 1 (`VS_VERSIONINFO`, `1.0.0.0`, `Sarjekar`, `Copyright (c) 2026 Sarjekar`)
- `RT_MANIFEST` (24) ID 1 (Per-Monitor V2 DPI awareness, `asInvoker`, Windows 10/11 compatibility)

## Processing Pipeline

```text
Input Image / GIF Frame / Video Frame (RGBA8)
  -> Pre-Blur / Denoise (separable filter, 0..100)
  -> Grid Downsample (area/box average: PixelSize 1..64 OR TargetWidth 16..4096)
  -> Detail Sharpen (3x3 unsharp mask, 0..100)
  -> Color / Luminance Prep (Rec.709 or RGB Channel Mixer, Linear Light LUT option, Saturation)
  -> Tone Curve (Exposure EV, Shadows, Highlights, Brightness, Contrast, Gamma, Low/High Cut, Bias, Invert)
  -> Dithering Engine (18 algorithms, Universal Strength 0..200%, Serpentine option, 3 color modes)
  -> Pixel Geometry Rasterizer (Square NN / Round Dot / Diamond + Pixel Gap 0..50%, Output Sizing)
  -> Lossless Output (1/2/4-bit PLTE PNG, 24/32-bit PNG, GIF89a LZW min_code_size>=2, or FFmpeg pipe)
```
