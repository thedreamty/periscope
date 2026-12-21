# Changelog

## v0.1.4 — 2026-12-21

- **One-click app updates** — when running the AppImage, Periscope can now download, verify, replace itself, and restart right from the notification or Preferences (no more manual downloading).
- **More reliable helper downloads** — downloading `adb` and `scrcpy-server` now shows progress, keeps errors visible, works across more Linux setups, and resets an old background `adb` automatically.
- **Fixed quick-connect button** — GNOME Quick Settings now remembers where your AppImage lives and notifies you if launching fails, and connecting over Wi-Fi checks and reports errors clearly.
- **Fixed notifications in Preferences** — download messages inside Preferences now appear right on screen instead of behind the dialog.

## v0.1.3 — 2026-12-21

- **Better mouse control** — right-click goes Back, middle-click goes Home (can be turned off in Preferences), scrolling follows the cursor, and drags no longer get stuck when moving past the window edge.
- **GNOME Quick Settings button** — add Periscope to the top-right system menu in one click from Preferences to jump straight into your last phone or pick from recent devices.
- **Fixed update check** — clicking *Check* inside Preferences now actually shows the notification instead of hiding it behind the dialog.

## v0.1.2 — 2026-12-21

- **Automatic setup** — if `adb` or `scrcpy-server` is missing or broken, Periscope offers to download them in one click right inside the app.
- **Fixed AppImage** — now ships a portable `adb` that works across Linux distributions without missing library errors.

## v0.1.1 — 2026-12-20

- **Install & uninstall scripts** — added one-command scripts to install or remove Periscope in `~/.local`.
- **Fixed AppImage checksum** — download verification no longer fails on CI paths.

## v0.1.0 — 2026-12-20

- **First release** — Android screen mirroring inside a native GNOME window over USB and Wi-Fi.
- Sound forwarding with source choice (PC only, Phone & PC, or Microphone).
- Screen recording with sound and a live timer, plus screenshots and drag-and-drop file/APK sending.
- Wireless QR code pairing, auto-reconnect, per-device settings, battery indicator, presets, virtual display, and English / Russian UI.
