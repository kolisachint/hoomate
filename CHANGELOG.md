# Changelog

All notable changes to hoomate are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added: downloads for Mac and iPhone (2026-12-12)
- Releases attach `Hoomate-macos-arm64.zip` (`Hoomate.app` with the CLI inside, signed ad hoc)
  and `Hoomate-ios-unsigned.ipa` (sign it with your Apple ID to install). CI builds both on a
  PR labelled `ci:macos`.

### Fixed
- The host and the first CLI command no longer race when both write the default config and the
  pairing token on a new laptop.

### Added: hoomate v1 (2026-12-12)
- **The host** (`hoomate host`): keeps the workstation, groups, channels and tasks in
  `~/.hoomate`, starts a hoocode session per task through `hoocode app-server`, turns its
  approval requests into questions with answer buttons, and asks you to look over finished work.
  A Markdown copy of each task is written to `~/.hoomate/tasks/`. Phone alerts through ntfy are
  opt-in. `--demo` runs a scripted worker.
- **The CLI**: `pair`, `channel add`, `ask`, `tree`, `watch` and `service` (a launchd or systemd
  unit for the host).
- **The desktop app** for macOS and Linux: the tree with needs-you counts, a channel's feed with
  task cards, the task pane with its question, thread, reply box and session command, and fast
  keys for all of it.
- **The iPhone app**: the same tree, channels and tasks on the same Rust core, with big answer
  buttons.
