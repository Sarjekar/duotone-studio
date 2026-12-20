# Changelog

All notable changes to **Duotone Studio** (<https://github.com/Sarjekar/duotone-studio>) are documented in this file.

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
