# Contributing to Periscope

Thank you for your interest in contributing!

## Development Setup

You'll need Rust, GTK4, Libadwaita, GStreamer (`gtk4paintablesink`), `blueprint-compiler`, `glib-compile-resources`, `adb`, and `scrcpy-server` v5.1. See the [README](README.md#build-from-source) for per-distro package commands.

## Checks Before Opening a PR

```bash
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Project Layout

- `crates/scrcpy-proto` — keep free of GUI and async-runtime dependencies. Every protocol change must match upstream `scrcpy-server` v5.1 and include unit tests.
- `crates/adb` — async CLI wrapper around `adb`. Keep parsers pure and unit-tested.
- `crates/app` — GTK4 + Libadwaita UI (Blueprint `.blp` templates in `data/ui/`), GStreamer media pipelines, and Tokio session orchestration.

## Issues & PRs

- Keep pull requests focused and concise.
- Include your distro, desktop session (Wayland/X11), `scrcpy-server` version, and Android version when filing bugs.
