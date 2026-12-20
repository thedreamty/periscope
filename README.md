<p align="center">
  <img src="crates/app/data/io.github.thedreamty.Periscope.svg" width="104" height="104" alt="Periscope logo" />
</p>

<h1 align="center">Periscope</h1>

<p align="center">
  <strong>Native GNOME Android screen mirroring and control, written in Rust.</strong><br />
  GTK4 &middot; Libadwaita &middot; GStreamer &middot; Direct <code>scrcpy-server v5.1</code> protocol
</p>

<p align="center">
  <a href="https://github.com/thedreamty/periscope/actions/workflows/ci.yml"><img src="https://github.com/thedreamty/periscope/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/thedreamty/periscope/releases"><img src="https://img.shields.io/github/v/release/thedreamty/periscope?include_prereleases&label=release" alt="Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT" /></a>
  <img src="https://img.shields.io/badge/scrcpy--server-v5.1-2ec27e.svg" alt="scrcpy-server v5.1" />
  <img src="https://img.shields.io/badge/UI-GTK4%20%2B%20Libadwaita-3584e4.svg" alt="GTK4 + Libadwaita" />
</p>

<p align="center">
  <a href="#installation">Installation</a> &bull;
  <a href="#features">Features</a> &bull;
  <a href="#presets">Presets</a> &bull;
  <a href="#shortcuts">Shortcuts</a> &bull;
  <a href="#troubleshooting">Troubleshooting</a> &bull;
  <a href="#roadmap">Roadmap</a>
</p>

---

## Why Periscope?

Most Linux GUIs for `scrcpy` are thin flag launchers that still spawn a separate SDL window. **Periscope** takes a different approach:

- It talks **directly** to the unmodified upstream `scrcpy-server` binary (v5.1) over TCP sockets.
- It renders the video stream **inside the native GNOME window** via GStreamer's `gtk4paintablesink` with hardware-accelerated decoding (`decodebin3`) and Wayland-first integration.
- It routes device audio (Opus) straight to **PipeWire**.
- It keeps the interface calm and minimal — following GNOME Human Interface Guidelines with GTK4, Libadwaita, and Blueprint (`.blp`).

---

## Features

- **Embedded Video Stage** — Zero pop-out SDL windows. Supports `H.264`, `H.265 (HEVC)`, `AV1`, `VP8`, and `VP9`.
- **Audio Forwarding** — Low-latency Opus audio to PipeWire with a one-click mute toggle.
- **Accurate Input Control** — Aspect-ratio-aware pointer mapping (letterboxing safe) for click, drag, hover, scroll, and keyboard input, including Unicode/Cyrillic text injection.
- **Quick Presets** — Switch between *Balanced*, *Gaming*, *Screen Off*, *Presentation*, and *Camera* profiles in one click.
- **Wireless ADB** — Connect via `IP:port` and pair Android 11+ devices with a 6-digit pairing code right inside the app.
- **Floating Control Bar** — Back, Home, Recents, physical screen off/on, rotate, volume up/down, notification shade, and clipboard sync.
- **Utilities** — Instant PNG screenshots (saved to `~/Pictures/Periscope-*.png`), fullscreen (`F11`), and persistent settings (`~/.config/periscope/settings.json`).

---

## Presets

| Preset | Resolution | Bitrate | FPS | Audio | Screen Off | Notes |
| --- | :---: | :---: | :---: | :---: | :---: | --- |
| **Balanced** | 1600 px | 8 Mbps | 60 | Yes | No | Good everyday default |
| **Gaming** | 1280 px | 16 Mbps | 120 | Yes | Yes | Low latency, stays awake |
| **Screen Off** | 1600 px | 8 Mbps | 60 | Yes | Yes | Saves battery while mirroring |
| **Presentation** | 1920 px | 12 Mbps | 60 | No | No | Shows touches, stays awake |
| **Camera** | 1280 px | 10 Mbps | 30 | No | No | Mirrors device camera feed |

Every setting can be fine-tuned in **Preferences**.

---

## Installation

### Option 1: AppImage

Download the latest `Periscope-*-x86_64.AppImage` from the [Releases](https://github.com/thedreamty/periscope/releases) page:

```bash
chmod +x Periscope-*-x86_64.AppImage
./Periscope-*-x86_64.AppImage
```

The AppImage bundles `periscope`, `scrcpy-server v5.1`, and `adb`. Your desktop still needs the host runtime libraries (`gtk4`, `libadwaita`, and GStreamer with `gtk4paintablesink`).

To build the AppImage locally:

```bash
APPIMAGETOOL=/path/to/appimagetool-x86_64.AppImage ./packaging/appimage/build-appimage.sh
```

The output binary and its SHA-256 checksum are written to `dist/`.

### Option 2: Build from Source

#### Dependencies

**Arch Linux / CachyOS**

```bash
sudo pacman -S --needed rust gtk4 libadwaita gstreamer gst-plugin-gtk4 \
  gst-plugins-good gst-plugins-bad blueprint-compiler glib2 android-tools scrcpy
```

**Fedora**

```bash
sudo dnf install rust cargo gtk4-devel libadwaita-devel \
  gstreamer1-devel gstreamer1-plugins-base-devel gstreamer1-plugin-gtk4 \
  blueprint-compiler glib2-devel android-tools scrcpy
```

**Ubuntu / Debian (24.04+)**

```bash
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-gtk4 \
  blueprint-compiler libglib2.0-dev-bin adb
```

*(If your distribution packages an older `scrcpy`, download `scrcpy-server-v5.1` from [Genymobile/scrcpy releases](https://github.com/Genymobile/scrcpy/releases/tag/v5.1) and set its path in Preferences.)*

#### Build & Run

```bash
git clone https://github.com/thedreamty/periscope.git
cd periscope
cargo run --release
```

Run tests and lints:

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

---

## Shortcuts

| Shortcut / Action | Description |
| --- | --- |
| `F11` | Toggle fullscreen during a session |
| Left click / drag | Touch down, move, and release |
| Mouse wheel | Vertical & horizontal scroll |
| `Ctrl` + `C` / `V` / `X` | Forwarded directly as Android key events |
| Printable Unicode keys | Injected cleanly via `INJECT_TEXT` |

---

## Troubleshooting

- **Device shows `Unauthorized`:** Unlock your phone and accept the *Allow USB debugging* prompt, then press Refresh.
- **No devices detected over USB:** Make sure Developer Options → *USB Debugging* is enabled and you're using a data-capable cable. On some distros, installing `android-udev` rules avoids permission errors.
- **`scrcpy-server` not found:** Install `scrcpy`, use the AppImage, or point **Preferences → Paths → scrcpy-server path** to a `scrcpy-server` v5.1 binary.
- **Video stays black:** Confirm `gst-plugin-gtk4` (`gtk4paintablesink`) and the corresponding parser/decoder plugins (`h264parse`, `h265parse`, `decodebin3`) are installed.

---

## Architecture

```text
periscope/
├── crates/
│   ├── scrcpy-proto/     # Pure Rust scrcpy-server v5.1 wire protocol (zero GUI deps)
│   ├── adb/              # Async Tokio wrapper around the adb executable
│   └── app/              # GTK4 + Libadwaita UI, GStreamer pipelines, session manager
├── packaging/
│   └── appimage/         # AppRun entrypoint and AppImage packaging script
└── .github/workflows/    # CI tests/clippy + automated AppImage release workflow
```

`crates/scrcpy-proto` is intentionally decoupled from GTK and Tokio so packet headers, control messages, and server options can be unit-tested cleanly on any machine.

---

## Roadmap

- [ ] Automatic mDNS discovery & QR code pairing for Wireless Debugging
- [ ] Built-in screen recording (MP4 / MKV) from the session bar
- [ ] Per-device profiles and live battery percentage in the device list
- [ ] Virtual display support (`new_display`)
- [ ] Flatpak manifest and Flathub release
- [ ] Drag-and-drop APK install and file transfer

---

## Contributing

Contributions, bug reports, and ideas are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) for development setup and guidelines.

## Credits

Periscope builds on the incredible protocol and Android server from [Genymobile/scrcpy](https://github.com/Genymobile/scrcpy) (Apache-2.0). Periscope does not fork `scrcpy`'s C client; it speaks the wire protocol of the unmodified upstream `scrcpy-server`.

## License

MIT &copy; [Dreamty](LICENSE)
