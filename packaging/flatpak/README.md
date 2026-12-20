# Flathub & Bazaar Submission Guide

Apps published on **Flathub** automatically appear in **Bazaar**, GNOME Software, and KDE Discover.

## Files in this folder

- `io.github.thedreamty.Periscope.yml` — Flathub-ready manifest targeting `org.gnome.Platform` `50` (which already includes `gtk4paintablesink` / `libgstgtk4.so`), bundling:
  - `adb` (`platform-tools_r37.0.4-linux.zip`, pinned SHA-256)
  - `scrcpy-server` (`v5.1`, pinned SHA-256, installed at `/app/share/scrcpy/scrcpy-server`)
  - `periscope` (offline Cargo build)
- `cargo-sources.json` — vendored crates.io sources generated directly from `Cargo.lock`.

## Submitting to Flathub

1. Fork [`flathub/flathub`](https://github.com/flathub/flathub) on GitHub.
2. Create a branch named `io.github.thedreamty.Periscope` from `new-pr`.
3. Copy `io.github.thedreamty.Periscope.yml` and `cargo-sources.json` into the repo root.
4. Open a Pull Request against `flathub/flathub` (`new-pr` branch).
5. Flathub CI builds and checks the package; once approved and merged, Periscope goes live on Flathub and Bazaar.

## Notes before submitting

- After making a new release tag (e.g. `v0.1.1`), update `tag` and `commit` in the manifest (to the full 40-char commit SHA) and regenerate `cargo-sources.json` if `Cargo.lock` changed.
- Install `flatpak-builder` locally to test-build before opening the PR:
  ```bash
  flatpak-builder --user --install --force-clean builddir packaging/flatpak/io.github.thedreamty.Periscope.yml
  ```
- Regenerate `cargo-sources.json` anytime with:
  ```bash
  flatpak-cargo-generator Cargo.lock -o packaging/flatpak/cargo-sources.json
  ```
