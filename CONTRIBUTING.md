# Contributing to Duotone Studio

Thank you for your interest in contributing to **Duotone Studio** (<https://github.com/Sarjekar/duotone-studio>).

## Non-Negotiable Principles

1. **Zero External Dependencies:** Keep `[dependencies]`, `[dev-dependencies]`, and `[build-dependencies]` empty across all `Cargo.toml` files (aside from workspace-internal `duotone-core` path dependencies).
2. **Original Code Only:** All contributions must be original work licensed under MIT.
3. **`unsafe` Discipline:** Keep `#![forbid(unsafe_code)]` on all DSP, dithering, codec, and auditing modules. Isolate Windows FFI strictly inside `win_*.rs` modules with RAII `Drop` wrappers.
4. **Offline Verification:** Verify everything passes cleanly with zero warnings:
   ```powershell
   cargo fmt --all -- --check
   cargo clippy --offline --workspace --all-targets -- -D warnings
   cargo test --offline --workspace
   ```
5. **No Personal Data or Local Paths:** Never commit absolute local paths, test photos containing personal data, certificates, or keys.

## Pull Request Checklist

- [ ] Formatting passes (`cargo fmt --all -- --check`)
- [ ] Clippy passes with `-D warnings`
- [ ] All unit & invariant tests pass (`cargo test --offline --workspace`)
- [ ] Zero external crates added
- [ ] Docs updated if CLI flags or UI controls changed
