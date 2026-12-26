# Duotone Studio v1.1.0 — Architecture & System Design

Copyright (c) 2026 Sarjekar — <https://github.com/Sarjekar/duotone-studio>

## Verified Build Toolchain

| Component | Target / Tool |
| :--- | :--- |
| Supported OS | Windows 10 / Windows 11 (`x86_64`) |
| Rust Edition | `2024` (`rustc 1.100.1` / `cargo 1.100.1` verified) |
| CI & Release Target | `x86_64-pc-windows-msvc` (`windows-latest`, `-C target-feature=+crt-static`) |
| Self-Contained Local Target | `x86_64-pc-windows-gnullvm` (sysroot `rust-lld.exe`, `-C link-self-contained=yes`) |
| Optional Media Tools | Local `ffmpeg.exe` & `ffprobe.exe` (discovered passively; not required for images/GIFs) |
| External Crates | **0** across all `Cargo.toml` files and `Cargo.lock` |

Both targets produce portable executables that link only to built-in Windows 10/11 system DLLs — no `VCRUNTIME140.dll`, `libwinpthread`, `libgcc`, `libstdc++`, `libc++`, or `libunwind` runtime dependencies.

## Workspace Layout

```text
duotone-studio/
├── Cargo.toml                  # Zero-dependency workspace root (v1.1.0)
├── .cargo/config.toml          # Target-scoped MSVC static CRT config
├── rustfmt.toml                # Formatting rules (Unix LF)
├── .gitattributes              # Consistent LF/CRLF rules
├── LICENSE                     # MIT (Copyright (c) 2026 Sarjekar)
├── crates/
│   ├── duotone-core/           # Pure-Rust DSP, worker pool, 18 dithers, codecs, WIC/Job/PE audit
│   │   └── src/
│   │       ├── lib.rs          # Crate exports & #[forbid(unsafe_code)] boundaries
│   │       ├── color.rs        # sRGB/linear LUTs, hex parsing, Rec. 709 & channel mix
│   │       ├── config.rs       # Presets, 18 algorithms, grid/pixel/output/video config
│   │       ├── dither.rs       # Fused ordered fast paths, rolling ED ring buffers, Riemersma
│   │       ├── gif_codec.rs    # Streaming GIF89a/LZW decoder & reusable-table encoder
│   │       ├── matrices.rs     # Bayer, Halftone, Void-and-Cluster 64x64, IGN, Hilbert
│   │       ├── media.rs        # File dispatch, format rules, lossless export orchestration
│   │       ├── pe_audit.rs     # Pure-Rust PE64 subsystem, .rsrc & import table auditor
│   │       ├── png_codec.rs    # RFC 1950/1951 Zlib/Deflate, compile-time CRC/Huffman LUTs
│   │       ├── pool.rs         # Persistent Condvar worker thread pool (0% idle CPU)
│   │       ├── preprocess.rs   # 4096-entry ToneLut, parallel O(1) sliding blur & unsharp
│   │       ├── raster.rs       # Parallel u32 fixed-point NN & Square/Round/Diamond rasterizer
│   │       ├── win_job.rs      # Job Object & CREATE_NO_WINDOW FFmpeg pipe runner
│   │       ├── win_metrics.rs  # Process RSS, CPU time, GDI/USER/kernel handle counters
│   │       └── win_wic.rs      # WIC COM image decoder with EXIF orientation & size cap
│   ├── duotone-cli/            # Console CLI (duotone-cli.exe) + pure-Rust .rsrc build.rs
│   └── duotone-gui/            # Frutiger Aero Win32 GUI (duotone.exe) + pure-Rust .rsrc build.rs
│       └── src/
│           ├── main.rs         # Win32 message loop, shortcuts, HiDPI & DWM wiring
│           ├── app.rs          # Studio state, clipped rail, double-click reset, smoke flags
│           ├── preview.rs      # Non-blocking async PreviewWorker with request coalescing
│           ├── playback.rs     # Recycled ring-buffer GIF/video player & non-blocking seek
│           ├── sdf_render.rs   # Cached backdrop, split-band SDF glass & viewport blitter
│           ├── theme.rs        # Crystal Sky & Dark Aero Midnight palettes
│           └── win32.rs        # RAII Win32/GDI/DWM/clipboard wrappers & OnceLock loaders
├── docs/                       # ARCHITECTURE.md, BUILDING.md, AUDIT_v1.1.md, assets/, shots/
├── scripts/                    # build-release.ps1, sign-release.ps1
└── .github/workflows/          # ci.yml, release.yml (windows-latest / MSVC)
```

## Safety & `unsafe` Isolation

- **`crates/duotone-core`:**
  - `#[forbid(unsafe_code)]` is enforced on `color`, `config`, `dither`, `gif_codec`, `matrices`, `media`, `pe_audit`, `png_codec`, `preprocess`, and `raster`.
  - Audited `unsafe` is strictly isolated in four modules:
    - `pool.rs`: Scoped completion-barrier task dispatch bridge and `Send`/`Sync` for the `OnceLock` singleton worker pool.
    - `win_wic.rs`: COM `IWICImagingFactory` decoding (`windowscodecs.dll`, `ole32.dll`) wrapped in RAII `ComPtr<T>` with explicit allocation caps (`512 MB` / `u32::MAX`).
    - `win_job.rs`: Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) and `CREATE_NO_WINDOW` FFmpeg process containment with concurrent `stderr` draining.
    - `win_metrics.rs`: Read-only process RSS, peak RSS, CPU time, and GDI/USER/kernel handle counters.
- **`crates/duotone-cli`:** Minimal `SetConsoleCtrlHandler` registration for clean `Ctrl+C` cancellation (exit code `130`).
- **`crates/duotone-gui`:** Pure-Rust SDF renderer into a 32-bit premultiplied DIBSection; Win32 windowing, GDI `DcClipGuard` (`SaveDC`/`IntersectClipRect`/`RestoreDC`), `OnceLock`-cached dynamic loaders for newer Windows 10/11 APIs (`SetProcessDpiAwarenessContext`, `GetDpiForWindow`, `DwmSetWindowAttribute`), and strict RAII `Drop` wrappers on GDI/Win32 handles.

## Pure-Rust COFF `.rsrc` Embedding (No `rc.exe`)

Both `duotone-cli/build.rs` and `duotone-gui/build.rs` emit a valid x86_64 COFF object (`$OUT_DIR/duotone_res.o`, Machine `0x8664`) containing a `.rsrc` section with `IMAGE_REL_AMD64_ADDR32NB` (type `3`) relocations:

- `RT_ICON` (3) IDs `1, 2, 3` — `32×32`, `48×48`, `64×64` procedurally rendered Frutiger Aero glossy orbs
- `RT_GROUP_ICON` (14) ID `1`
- `RT_VERSION` (16) ID `1` — `VS_VERSIONINFO`, `1.1.0.0`, `Sarjekar`, `Copyright (c) 2026 Sarjekar`
- `RT_MANIFEST` (24) ID `1` — Per-Monitor V2 DPI awareness, `asInvoker`, Windows 10/11 compatibility

## Processing Pipeline

```text
Input Image / GIF Frame / Video Frame (RGBA8)
  │
  ├─ Fast Path (scale=1, no blur/sharpen, Square gap=0, ordered algo):
  │    Single-pass RGBA -> ChannelLuts + 4096-entry ToneLut
  │    -> pre-scaled threshold -> packed u32 RGBA (parallel worker pool)
  │
  └─ General Path (blur/sharpen, scale>1, shapes/gap, ED, Riemersma):
       Parallel O(1) sliding-window Pre-Blur (0..100)
       -> Area/box downsample (PixelSize 1..64 OR TargetWidth 16..4096)
       -> 3×3 unsharp Detail Sharpen (0..100)
       -> ChannelLuts / linear-light LUT + 4096-entry ToneLut
       -> 18-algorithm engine (rolling 4-row ED buffers / pruned Hilbert vec)
       -> Parallel fixed-point u32 rasterizer (Square / Round Dot / Diamond + Gap)
  │
  ▼
Lossless Output:
  1/2/4/8-bit PLTE PNG · 24/32-bit PNG · GIF89a (LZW min_code_size>=2) · FFmpeg pipe
```

For full GUI frame-time architecture and v1.0.0 → v1.1.0 measurements, see [AUDIT_v1.1.md](AUDIT_v1.1.md).
