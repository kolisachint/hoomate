# Contributing to hoomate

The process is the same as hoocode's.

## A pull request

1. Branch from `main`: `git switch -c short-name`.
2. Make the change, with a test where it fixes a bug.
3. Run the three checks:

   ```bash
   cargo fmt --all
   cargo clippy --workspace --all-targets -- -D warnings
   cargo nextest run -p <each crate you touched>
   ```

4. Push and open a pull request against `main`. The template asks for what changed, why, and
   how you checked it.

## CI

`ci.yml` runs on every pull request: fmt, clippy, the full test suite on Linux (plus a demo-host
smoke test), docs, the test layout and the repo guards. `ci-ok` is the one required check: it
passes when every gate passed or was skipped. A PR that touches only docs skips the compile jobs.

macOS and the iPhone app (`test-macos`) run nightly, in release gates, and on a PR only with the
label `ci:macos`. Adding the label re-runs CI (`ci-macos-label.yml`). That job builds the desktop
app on macOS, runs the platform tests, builds the Rust core for the simulator, builds the SwiftUI
app and walks every screen against a demo host. The screenshots are uploaded as the
`ios-screenshots` artifact, pass or fail. Add the label when a change touches `ios/`,
`hoomate-ffi` or macOS-only code. This repo is private, so a macOS minute costs ten Linux minutes.

`android.yml` runs when a change touches `android/`, the crates the phones use or its scripts. It
builds the core for arm64 and x86_64 and the release app, then walks every screen on an emulator
against a demo host (`android/walk`). The screenshots are the `android-screenshots` artifact.

## Releases

Maintainers label a PR `release:patch`, `release:minor` or `release:major`. When it merges,
`merge-release.yml` calls `release.yml`: it bumps the version (`scripts/bump_versions.py`, which
also sets the iPhone app's version), tags, makes the GitHub release, and `binaries.yml` attaches
the CLI and the desktop app for Linux x86_64 and arm64 and macOS arm64, the iPhone app and the
Android app, with SHA256SUMS. The Android version follows `Cargo.toml` by itself. The label
`release:gates` runs the CI gates first. Don't bump versions by hand.

## Rules

- MIT only. Never copy code from non-MIT projects.
- Integration tests go in `crates/<crate>/tests/it/<name>.rs`, registered in `tests/it/main.rs`.
- Add, rename or remove a crate: run `python3 scripts/ci/packages_map.py` in the same commit.
- Errors are hand-written enums; no `anyhow` or `thiserror`. The host and the client use std
  threads, no async runtime.
- Everything is named hoomate: crates `hoomate-*`, data in `~/.hoomate`, `HOOMATE_` env only.
