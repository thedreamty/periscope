# Changelog

## v0.1.5 — 2026-12-21

- **One phone, one row** — Periscope now merges duplicate USB and Wi-Fi entries for the same phone into a single row, with a `USB | Wi-Fi` toggle whenever both are available.
- **Cleaner Wi-Fi setup** — replaced the extra inline Wi-Fi form with a single Wi-Fi button (with a proper `+` icon) opening a clean two-tab dialog (**QR / Code** and **Via USB**).
- **Instant Wi-Fi reconnect** — disconnecting Wi-Fi now offers a **Reconnect** button right in the notification, and nearby wireless phones appear inside the Wi-Fi dialog for one-click connecting.
- **Dedicated per-phone settings** — clicking the gear icon next to a phone opens only that phone's settings (preset, reset, video, display, audio/control) without app-wide options in the way.
- **Better preset cards** — switched to a clean `2×3` card grid aligned with the Devices list, showing icons, short parameter hints, and a checkmark on the active preset.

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
