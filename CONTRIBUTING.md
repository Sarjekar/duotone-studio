# Contributing to Duotone Studio

Thank you for your interest in contributing to **Duotone Studio** (<https://github.com/Sarjekar/duotone-studio>).

## Core Principles

1. **Zero External Dependencies:** Keep `[dependencies]`, `[dev-dependencies]`, and `[build-dependencies]` empty across all `Cargo.toml` files (aside from workspace-internal `duotone-core` path dependencies).
2. **Original Code & Assets Only:** All code and documentation assets (including local SVGs under `docs/assets/`) must be original work licensed under MIT. Do not add external badge servers or CDN dependencies to documentation.
3. **`unsafe` Discipline:** Keep `#[forbid(unsafe_code)]` on all DSP, dithering, codec, and auditing modules. Isolate `unsafe` strictly inside `pool.rs` and `win_*.rs` modules with RAII `Drop` wrappers.
4. **Line Endings:** Follow `.gitattributes` (LF for `.rs`, `.toml`, `.yml`, `.md`, `.svg`, `.lock`; CRLF for `.ps1`).
5. **No Personal Data or Local Paths:** Never commit absolute local paths, test photos containing personal data, certificates, or keys.

## Verification

```powershell
cargo fmt --all -- --check
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo test --offline --workspace
```

## Pull Request Checklist

- [ ] Formatting passes (`cargo fmt --all -- --check`)
- [ ] Clippy passes with `-D warnings`
- [ ] All unit and invariant tests pass (`cargo test --offline --workspace`)
- [ ] Zero external crates added
- [ ] Documentation updated if CLI flags, presets, or UI controls changed
