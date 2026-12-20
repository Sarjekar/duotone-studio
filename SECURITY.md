# Security Policy

## Scope & Security Model

- **Zero Third-Party Dependencies:** Duotone Studio ships with zero external crates, eliminating supply-chain exposure from third-party Rust packages.
- **Native System DLLs Only:** Compiled Windows executables import only built-in Windows 10/11 system DLLs.
- **Passive Media Handling:** EXIF metadata, GIF comments, and video container tags are never executed or interpreted as commands.
- **Contained Child Processes:** When local FFmpeg/FFprobe binaries are used for video processing, they are launched with `CREATE_NO_WINDOW` inside a Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) to guarantee immediate teardown on cancel or exit.
- **No Network Calls:** Duotone Studio makes zero outbound network connections.
- **Release Integrity:** Every release bundle includes `SHA256SUMS.txt`. Verify hashes before running downloaded binaries.

## Reporting a Vulnerability

Please report security issues privately through GitHub Security Advisories at <https://github.com/Sarjekar/duotone-studio/security/advisories>.
