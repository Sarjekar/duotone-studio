# Security Policy

## Scope & Security Model

- **Zero Third-Party Dependencies:** Duotone Studio ships with zero external Rust crates, eliminating third-party crate supply-chain exposure.
- **Native System DLLs Only:** Compiled Windows executables import only built-in Windows 10/11 system DLLs.
- **Strict Memory & Image Bounds:** `duotone-core` enforces `#[forbid(unsafe_code)]` across all DSP, dithering, codec, and PE auditing modules; `win_wic.rs` enforces explicit `512 MB` / `u32::MAX` allocation caps before pixel decoding.
- **Passive Media Handling:** EXIF metadata, GIF comments, and video container tags are never executed or interpreted as commands.
- **Contained Child Processes:** When local FFmpeg/FFprobe binaries are used for video processing, they are launched with `CREATE_NO_WINDOW` inside a Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) with concurrent `stderr` draining to guarantee immediate teardown and prevent pipe deadlocks.
- **No Network Calls:** Duotone Studio makes zero outbound network connections.
- **Release Integrity:** Every release publishes unified `SHA256SUMS.txt` covering `duotone.exe`, `duotone-cli.exe`, `duotone-v1.1.0-windows-x64.zip`, `README.md`, and `LICENSE`. Verify checksums before running downloaded binaries.

## Reporting a Vulnerability

Please report security issues privately through GitHub Security Advisories at <https://github.com/Sarjekar/duotone-studio/security/advisories>.
