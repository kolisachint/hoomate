# Package map

What each crate does and who uses it. **Keep this current**: add, delete or rename a
crate and run `python3 scripts/ci/packages_map.py` in the same commit (CI checks it).

## Top down

```
hoomate (bin, crates/hoomate-cli)           hoomate-desktop (bin, GPUI)     ios/ (SwiftUI)
  host ─ hoomate-host                           │                               │
           ├─ coordinator, store, alerts        │                          hoomate-ffi (UniFFI)
           └─ hoomate-engine ── hoocode app-server (one session per task)   │
  pair / ask / tree / watch ─┐                  │                               │
                             └──────── hoomate-client ───────────────────────────┘
                                         └─ hoomate-core (workspace, sidebar rows, keys)
                                              └─ hoomate-protocol (model + wire)
```

The shared core is everything under `hoomate-client`: the desktop app and the iPhone app run
the same connection, workspace and sidebar code. Only drawing differs.

## Where to make a change

- A new thing on the wire: `hoomate-protocol` (`wire.rs`), then the host (`coordinator.rs`)
  and `hoomate-client`.
- How the sidebar folds, counts or moves: `hoomate-core` (`sidebar.rs`), with a test there.
  Both apps draw its rows, so a change shows on the Mac and the iPhone alike.
- How a task's worker runs: `hoomate-engine` (`hoocode.rs` for real, `scripted.rs` for the demo).
- Something the iPhone needs: add it to `hoomate-ffi`, then use it in `ios/Hoomate`.

## All crates

<!-- BEGIN generated: packages -->
| Crate | Does | Used by |
|---|---|---|
| `hoomate-cli` | The hoomate command: run the host, pair devices, add channels, ask from the terminal | — |
| `hoomate-client` | A client connection to hoomate host: pairing, reconnecting, and the workspace kept current (blocking, std threads) | `hoomate-cli`, `hoomate-desktop`, `hoomate-ffi` |
| `hoomate-core` | The client core shared by the desktop and iOS apps: the workspace a client holds, the sidebar rows both apps draw and their keyboard moves (no window, no network) | `hoomate-cli`, `hoomate-client`, `hoomate-desktop`, `hoomate-ffi`, `hoomate-host` |
| `hoomate-desktop` | The hoomate app for macOS and Linux: the sidebar tree, channels and tasks, drawn with GPUI | — |
| `hoomate-engine` | Workers for hoomate tasks: drives hoocode's app-server (one per channel folder, one thread per task), plus a scripted engine for demos and tests | `hoomate-cli`, `hoomate-host` |
| `hoomate-ffi` | UniFFI bridge for the iPhone app: the client and the shared sidebar, exported to Swift | — |
| `hoomate-host` | The hoomate host: keeps the workspace, runs a coordinator per channel and a hoocode worker per task, and serves clients | `hoomate-cli` |
| `hoomate-protocol` | The hoomate model (workstation, group, channel, task) and the wire protocol between the host and its clients | `hoomate-cli`, `hoomate-client`, `hoomate-core`, `hoomate-desktop`, `hoomate-engine`, `hoomate-ffi`, `hoomate-host` |
<!-- END generated -->
