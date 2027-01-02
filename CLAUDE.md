# hoomate

One person and a swarm of agents on their own laptop: a host daemon drives hoocode (one
coordinator per channel, one hoocode session per task) and serves native apps on macOS, Linux,
iPhone and Android that share one Rust core.

- Design, decisions and what is deferred: `docs/design/README.md`. Record a decision as a dated
  row in its Decisions table.
- Where the code is: `docs/maps/packages.md`. Update it (`python3 scripts/ci/packages_map.py`)
  in the same commit as any crate change.
- Done = `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, and
  `cargo nextest run -p <touched crates>`. CI runs the whole workspace; macOS and the iPhone app
  run with the PR label `ci:macos`.
- The shared core is `hoomate-protocol`, `hoomate-core` and `hoomate-client`. Logic the apps need
  (tree rows, counts, folding, keys) goes there with a test, never into Swift or GPUI code. The
  phone apps reach it through `hoomate-ffi`; add a function there, then draw it in `ios/` and `android/`.
- MIT only. Inkuno and hoocode are the same author's MIT code and may be reused with a note.
- Errors: hand-written enums, no `anyhow`/`thiserror`. Std threads, no async runtime in the host
  or the client.
- GPUI (`gpui` 0.3.0, Zed's own release, the same pin as Inkuno): key strings use `cmd-` on macOS and `ctrl-` elsewhere (no
  `secondary-`); the binding test in `hoomate-desktop` catches a bad one.

Commands:

```bash
cargo nextest run --workspace
cargo clippy --workspace --all-targets -- -D warnings
scripts/demo-host.sh                       # a seeded demo host; prints the pairing line and the pid
scripts/build-ios-core.sh                  # macOS: the Rust core for the iPhone app
scripts/build-android-core.sh              # the Rust core for the Android app (needs the NDK)
```
