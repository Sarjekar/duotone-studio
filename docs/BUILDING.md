# Building & Signing Duotone Studio v1.1.0

Copyright (c) 2026 Sarjekar — <https://github.com/Sarjekar/duotone-studio>

Duotone Studio has **zero external crate dependencies**, so every build works 100% offline once a supported Rust Windows toolchain is installed.

## Prerequisites

Choose **either** supported Windows x64 toolchain:

1. **MSVC (`x86_64-pc-windows-msvc` — used by GitHub Actions & static CRT releases)**
   - Rust stable with `x86_64-pc-windows-msvc`
   - Visual Studio Build Tools (*Desktop development with C++*)
   - Enables `-C target-feature=+crt-static` automatically via `.cargo/config.toml` (zero `VCRUNTIME140.dll` dependency).
2. **GNU LLVM (`x86_64-pc-windows-gnullvm` — zero Visual Studio install required)**
   - Rust stable with `x86_64-pc-windows-gnullvm`
   - Uses the self-contained `rust-lld.exe` bundled in the Rust sysroot (`-C link-self-contained=yes`).
   - Uses Rust's native `#[link(name = "...", kind = "raw-dylib")]` and pure-Rust COFF `.rsrc` emission in `build.rs` (no `rc.exe` needed).
   - Links only to built-in Windows 10/11 system DLLs (zero `libwinpthread`, `libgcc`, `libunwind`, or `VCRUNTIME140.dll`).

## Portable Release Build

```powershell
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

The script detects the active host target, applies `--remap-path-prefix` to strip local paths from compiled binaries, builds with `--offline --release`, and packages `dist/duotone-v1.1.0-windows-x64/` alongside the standalone release archive `dist/duotone-v1.1.0-windows-x64.zip`:

- `duotone.exe` (`WINDOWS_GUI` subsystem, embedded `.ico`, `VS_VERSIONINFO` `1.1.0`, Per-Monitor V2 DPI manifest)
- `duotone-cli.exe` (`WINDOWS_CUI` subsystem, embedded `.ico`, `VS_VERSIONINFO` `1.1.0`, Per-Monitor V2 DPI manifest)
- `README.md`
- `LICENSE`
- `SHA256SUMS.txt` (unified SHA-256 hashes covering both `.exe` binaries, `.zip`, `README.md`, and `LICENSE`)

To target MSVC explicitly:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1 -Target x86_64-pc-windows-msvc
```

## Verification Checks

```powershell
cargo fmt --all -- --check
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo test --offline --workspace
```

On `gnullvm`, set `RUSTFLAGS` to the sysroot `rust-lld.exe` before running Cargo directly (for example, `"-C linker=<sysroot>\lib\rustlib\x86_64-pc-windows-gnullvm\bin\rust-lld.exe -C link-self-contained=yes"` — `scripts/build-release.ps1` does this automatically).

## Code Signing (Optional)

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

`.github/workflows/release.yml` publishes `duotone.exe`, `duotone-cli.exe`, `SHA256SUMS.txt`, and `duotone-v1.1.0-windows-x64.zip` directly on tagged releases, and optionally signs them when these repository secrets are configured:

- `SIGNING_PFX_BASE64` (base64-encoded `.pfx`)
- `SIGNING_PFX_PASSWORD`
- `TIMESTAMP_URL` (optional; defaults to DigiCert RFC 3161)

Without those secrets, clean unsigned artifacts and checksums are published transparently.

See also [README.md](../README.md), [ARCHITECTURE.md](ARCHITECTURE.md), and [SECURITY.md](../SECURITY.md).
