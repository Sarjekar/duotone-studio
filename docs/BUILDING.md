# Building & Signing Duotone Studio v1.1.0

Copyright (c) 2026 Sarjekar — <https://github.com/Sarjekar/duotone-studio>

Duotone Studio has **zero external crate dependencies**, so every build works 100% offline once a Rust Windows toolchain is installed.

## Prerequisites

Choose **either** supported Windows x64 toolchain:

1. **MSVC (`x86_64-pc-windows-msvc` — recommended for GitHub Actions & static CRT)**
   - Rust stable with `x86_64-pc-windows-msvc`
   - Visual Studio Build Tools (*Desktop development with C++*)
   - Automatically enables `-C target-feature=+crt-static` via `.cargo/config.toml` (zero `VCRUNTIME140.dll` dependency).
2. **GNU LLVM (`x86_64-pc-windows-gnullvm` — zero Visual Studio install required)**
   - Rust stable with `x86_64-pc-windows-gnullvm`
   - Uses the self-contained `rust-lld.exe` bundled inside the Rust sysroot (`-C link-self-contained=yes`).
   - Uses Rust's native `#[link(name = "...", kind = "raw-dylib")]` and a 100% pure-Rust COFF `.rsrc` emitter in `build.rs` (no `rc.exe` needed).
   - Links only to built-in Windows 10/11 system DLLs (zero `libwinpthread`, `libgcc`, `libunwind.dll`, or `VCRUNTIME140.dll`).

## Portable Release Build

```powershell
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

The script automatically detects the active host target, applies `--remap-path-prefix` to strip local paths from the compiled binaries, builds with `--offline --release`, and packages `dist/duotone-v1.1.0-windows-x64/` alongside direct standalone downloads and `dist/duotone-v1.1.0-windows-x64.zip`:

- `duotone.exe` (`WINDOWS_GUI` subsystem, embedded `.ico`, `VS_VERSIONINFO` `1.1.0`, Per-Monitor V2 DPI manifest)
- `duotone-cli.exe` (`WINDOWS_CUI` subsystem, embedded `.ico`, `VS_VERSIONINFO` `1.1.0`, Per-Monitor V2 DPI manifest)
- `README.md`
- `LICENSE`
- `SHA256SUMS.txt` (unified checksums covering both `.exe` binaries, `.zip`, `README.md`, and `LICENSE`)

To explicitly build for MSVC:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1 -Target x86_64-pc-windows-msvc
```

## Verification Checks

```powershell
cargo fmt --all -- --check
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo test --offline --workspace
```

On `gnullvm`, point `RUSTFLAGS` at the sysroot `rust-lld.exe` with `-C link-self-contained=yes`.

## Code Signing (Optional, Honest Setup)

Duotone Studio never fabricates fake certificates or commits private keys.

### Local Authenticode (`signtool.exe`)

```powershell
# Using a Windows Certificate Store thumbprint (EV/OV/HSM)
.\scripts\sign-release.ps1 -Thumbprint "<SHA1_THUMBPRINT>"

# Or using a PFX file
.\scripts\sign-release.ps1 -PfxPath "C:\path\to\codesign.pfx" -PfxPassword "<PASSWORD>"
```

`sign-release.ps1` signs with SHA-256 + RFC 3161 timestamp, verifies via `signtool verify /pa /all`, and refreshes `SHA256SUMS.txt`.

### GitHub Actions Release Signing

`.github/workflows/release.yml` supports optional Authenticode signing when these repository secrets are configured:
- `SIGNING_PFX_BASE64` (base64-encoded `.pfx`)
- `SIGNING_PFX_PASSWORD`
- `TIMESTAMP_URL` (optional; defaults to DigiCert RFC 3161)

Without those secrets, the release workflow still builds, audits, checksums, and packages clean unsigned artifacts transparently.
