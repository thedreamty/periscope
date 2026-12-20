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
  <a href="#screenshots">Screenshots</a> &bull;
  <a href="#features">Features</a> &bull;
  <a href="#installation">Installation</a> &bull;
  <a href="#first-connection">First Connection</a> &bull;
  <a href="#presets">Presets</a> &bull;
  <a href="#troubleshooting">Troubleshooting</a>
</p>

<details>
<summary><strong>🇷🇺 Русская версия (нажмите, чтобы развернуть)</strong></summary>

<br />

# Periscope

**Нативное GNOME-приложение для зеркалирования и управления Android, написанное на Rust.**  
GTK4 · Libadwaita · GStreamer · прямой протокол `scrcpy-server v5.1`

## Скриншоты

<p align="center">
  <img src="docs/screenshots/devices.png" width="49%" alt="Экран устройств Periscope" />
  <img src="docs/screenshots/session.png" width="36%" alt="Окно трансляции с нижней панелью управления" />
</p>

<p align="center">
  <img src="docs/screenshots/wireless-qr.png" width="34%" alt="Сопряжение по QR-коду" />
  <img src="docs/screenshots/preferences.png" width="43%" alt="Настройки и профили устройств" />
</p>

## Почему Periscope?

Вместо запуска отдельного SDL-окна Periscope общается напрямую с оригинальным `scrcpy-server` (v5.1) по TCP-сокетам и выводит видеопоток прямо внутри нативного GTK4 / Libadwaita окна через GStreamer `gtk4paintablesink` — с аппаратным декодированием, передачей звука в PipeWire и нормальной интеграцией с Wayland.

## Возможности

- **Встроенный видеопоток** — без отдельного SDL-окна; поддержка `H.264`, `H.265 (HEVC)`, `AV1`, `VP8` и `VP9`.
- **Звук через PipeWire** — низколатентный Opus, кнопка mute и выбор источника (**Только ПК**, **Телефон и ПК** через `audio_dup` для Android 13+, **Микрофон**).
- **Запись экрана со звуком** — запись в `MP4` или `MKV` без перекодирования, дорожка Opus 48 kHz, живой таймер `MM:SS`, автоматический запрос ключевого кадра при старте и быстрое открытие папки записей (`xdg-user-dir VIDEOS`).
- **Панель управления под экраном** — не перекрывает изображение телефона: Назад, Домой, Недавние, Экран выкл/вкл, Поворот, Громкость, Уведомления, Буфер обмена, Запись, Папка записей.
- **Точный ввод** — клики, драг, ховер и скролл с учётом пропорций видео (letterboxing) + ввод с клавиатуры, включая кириллицу и Unicode.
- **Два режима подключения** — USB и Wi-Fi (`adb tcpip` с автопоиском IP, прямое подключение `IP:порт`, сопряжение Android 11+ по **QR-коду** через `adb mdns` с автоподключением).
- **Автопереподключение по Wi-Fi** — до 3 автоматических попыток при обрыве беспроводной сессии.
- **Drag-and-Drop** — перетащите `.apk` на окно трансляции для установки (`adb install -r`) или любой другой файл для отправки в `/sdcard/Download/`.
- **Профили под каждое устройство и батарея** — бейдж заряда `%` в списке устройств и отдельные настройки в **Настройки → Профиль**.
- **Виртуальный дисплей** — запуск отдельного виртуального экрана (`new_display`) пресетом или через **Настройки → Дисплей**.
- **Пресеты** — *Баланс*, *Игры*, *Экран выкл*, *Презентация*, *Камера*, *Вирт. экран*.
- **RU / EN и обновления** — автоопределение системного языка (переключение в Настройках), проверка релизов GitHub и кнопка GitHub с иконкой в верхней панели.

## Пресеты

| Пресет | Разрешение | Битрейт | FPS | Звук | Особенности |
| --- | :---: | :---: | :---: | :---: | --- |
| **Баланс** | 1600 px | 8 Мбит/с | 60 | Да | На каждый день |
| **Игры** | 1280 px | 16 Мбит/с | 120 | Да | Экран выкл, не засыпает |
| **Экран выкл** | 1600 px | 8 Мбит/с | 60 | Да | Экономия батареи |
| **Презентация** | 1920 px | 12 Мбит/с | 60 | Нет | Показывать касания |
| **Камера** | 1280 px | 10 Мбит/с | 30 | Нет | Поток с камеры |
| **Вирт. экран** | 1920 px | 12 Мбит/с | 60 | Да | Отдельный `new_display` (`1280x720/240`) |

## Установка

### Быстрая установка (рекомендуется)

Скачает последний **AppImage** с GitHub Releases, проверит SHA-256 и добавит ярлык в меню приложений (`~/.local`, без `sudo`):

```bash
curl -fsSL https://raw.githubusercontent.com/thedreamty/periscope/main/scripts/install.sh | bash
```

### Вариант 1: AppImage вручную

1. Скачайте `Periscope-*-x86_64.AppImage` со страницы [Releases](https://github.com/thedreamty/periscope/releases).
2. Дайте права на запуск и откройте:

```bash
chmod +x Periscope-*-x86_64.AppImage
./Periscope-*-x86_64.AppImage
```

Внутри AppImage уже лежат `periscope`, `scrcpy-server v5.1` и `adb`. В системе нужны только базовые библиотеки (`gtk4`, `libadwaita`, GStreamer с `gst-plugin-gtk4`).

Локальная сборка AppImage:

```bash
APPIMAGETOOL=/path/to/appimagetool-x86_64.AppImage ./packaging/appimage/build-appimage.sh
```

### Вариант 2: Сборка из исходников

#### 1. Установите зависимости

**Arch Linux / CachyOS**

```bash
sudo pacman -S --needed rust gtk4 libadwaita gstreamer gst-plugin-gtk4 \
  gst-plugins-good gst-plugins-bad blueprint-compiler glib2 android-tools scrcpy android-udev
```

**Fedora**

```bash
sudo dnf install rust cargo gtk4-devel libadwaita-devel \
  gstreamer1-devel gstreamer1-plugins-base-devel gstreamer1-plugin-gtk4 \
  blueprint-compiler glib2-devel android-tools scrcpy
```

**Ubuntu / Debian (24.04+)**

```bash
sudo apt install build-essential pkg-config cargo rustc libgtk-4-dev libadwaita-1-dev \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-gtk4 \
  blueprint-compiler libglib2.0-dev-bin adb
```

> Если в репозитории вашего дистрибутива старый `scrcpy`, скачайте `scrcpy-server-v5.1` из [релизов Genymobile/scrcpy](https://github.com/Genymobile/scrcpy/releases/tag/v5.1) и укажите путь к нему в **Настройки → Пути → scrcpy-server**.

#### 2. Склонируйте и запустите

```bash
git clone https://github.com/thedreamty/periscope.git
cd periscope
cargo run --release
```

#### 3. (Опционально) Установка в `~/.local` (меню приложений + иконка)

```bash
./scripts/install.sh --source
```

### Удаление

```bash
# Через скрипт из репозитория (настройки сохранятся):
./scripts/uninstall.sh

# Полное удаление вместе с настройками (~/.config/periscope):
./scripts/uninstall.sh --purge

# Или без клона репозитория:
curl -fsSL https://raw.githubusercontent.com/thedreamty/periscope/main/scripts/uninstall.sh | bash
```

### Вариант 3: Flatpak

Манифест лежит в [`packaging/flatpak/io.github.thedreamty.Periscope.yml`](packaging/flatpak/io.github.thedreamty.Periscope.yml). Перед офлайн-сборкой сгенерируйте `cargo-sources.json` через `flatpak-cargo-generator`.

## Первое подключение

### По USB
1. На телефоне: **Настройки → О телефоне** → нажмите 7 раз на **Номер сборки**.
2. Включите **Настройки → Для разработчиков → Отладка по USB**.
3. Подключите кабель с передачей данных и подтвердите запрос **«Разрешить отладку по USB?»** на экране.
4. Нажмите **Открыть** в разделе **USB** внутри Periscope.

### По Wi-Fi (через порт `adb tcpip`)
1. Подключите телефон по USB.
2. В блоке **Wi-Fi** на главном экране проверьте порт (по умолчанию `5555`) и IP (подставится автоматически).
3. Нажмите **Открыть порт** — после подключения кабель можно отключать.

### По QR-коду (Android 11+, без кабеля)
1. В Periscope нажмите **IP / QR…**.
2. На телефоне: **Для разработчиков → Беспроводная отладка → Подключить устройство с помощью QR-кода** *(телефон и ПК должны быть в одной Wi-Fi сети)*.
3. Отсканируйте код — Periscope выполнит `adb pair` и сам подключится через `adb mdns services`.

## Горячие клавиши и действия

| Действие | Результат |
| --- | --- |
| `F11` | Полноэкранный режим |
| ЛКМ / перетаскивание | Касание и свайп |
| Колесо мыши | Вертикальная и горизонтальная прокрутка |
| Перетащить `.apk` | Установка APK (`adb install -r`) |
| Перетащить файл | Отправка в `/sdcard/Download/` |

## Решение проблем

- **Статус `Нет прав` (Arch / CachyOS):** установите `android-udev` и переподключите кабель.
- **Статус `Нет доступа`:** разблокируйте телефон и разрешите отладку по USB.
- **Телефон не появляется:** проверьте, что кабель поддерживает передачу данных, или нажмите иконку перезапуска ADB в верхней панели.
- **Не найден `scrcpy-server`:** установите `scrcpy` или задайте путь в **Настройки → Пути → scrcpy-server**.
- **Чёрный экран вместо видео:** убедитесь, что установлены `gst-plugin-gtk4` (`gtk4paintablesink`), `h264parse` / `h265parse` и `decodebin3`.

## Архитектура

```text
periscope/
├── crates/
│   ├── scrcpy-proto/     # Протокол scrcpy-server v5.1 на чистом Rust (без GUI)
│   ├── adb/              # Асинхронная обёртка над adb (устройства, tcpip, mdns, install)
│   └── app/              # GTK4 + Libadwaita UI, GStreamer видео/аудио/запись, QR, обновления
├── docs/screenshots/     # Скриншоты для README
├── packaging/
│   ├── appimage/         # Скрипт сборки AppImage и AppRun
│   └── flatpak/          # Flatpak-манифест
└── .github/workflows/    # CI и автосборка AppImage при релизах
```

## Проверки

```bash
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Участие, благодарности и лицензия

- Рекомендации по вкладу: [CONTRIBUTING.md](CONTRIBUTING.md).
- Спасибо [Genymobile/scrcpy](https://github.com/Genymobile/scrcpy) (Apache-2.0) за протокол и оригинальный `scrcpy-server`.
- Лицензия: MIT &copy; [Dreamty](LICENSE).

</details>

---

## Screenshots

<p align="center">
  <img src="docs/screenshots/devices.png" width="49%" alt="Periscope devices view" />
  <img src="docs/screenshots/session.png" width="36%" alt="Periscope mirroring session with bottom control bar" />
</p>

<p align="center">
  <img src="docs/screenshots/wireless-qr.png" width="34%" alt="Periscope QR pairing dialog" />
  <img src="docs/screenshots/preferences.png" width="43%" alt="Periscope preferences and per-device profiles" />
</p>

## Why Periscope?

Instead of spawning a separate SDL window, Periscope talks directly to the unmodified upstream `scrcpy-server` (v5.1) over TCP sockets and renders the video stream inside a native GTK4 / Libadwaita window via GStreamer's `gtk4paintablesink` — with hardware-accelerated decoding, PipeWire audio forwarding, and Wayland-first integration.

## Features

- **Embedded Video Stage** — Zero pop-out SDL windows. Supports `H.264`, `H.265 (HEVC)`, `AV1`, `VP8`, and `VP9`.
- **Audio Forwarding** — Low-latency Opus audio routed to PipeWire with mute toggle and selectable source (**PC only**, **Phone & PC** via `audio_dup` on Android 13+, or **Microphone**).
- **Screen Recording (Video + Audio)** — Zero-reencode `MP4` or `MKV` recording with Opus 48 kHz audio track, live `MM:SS` timer, automatic keyframe request on start, and quick access to the recordings folder (`xdg-user-dir VIDEOS`).
- **Unobstructed Controls** — Dedicated bottom toolbar outside the video frame: Back, Home, Recents, Screen Off/On, Rotate, Volume, Notifications, Clipboard sync, Record, and Recordings folder.
- **Accurate Input** — Aspect-ratio-aware click, drag, hover, scroll, and keyboard input (including Unicode/UTF-8 text injection).
- **USB & Wireless Modes** — Wired USB mirroring, inline `adb tcpip` port opening with auto-detected Wi-Fi IP, direct `IP:port` connect, and Android 11+ **QR code pairing** via `adb mdns` with automatic connect.
- **Auto-Reconnect on Wi-Fi** — Up to 3 automatic reconnect attempts if a wireless session drops.
- **Drag-and-Drop** — Drop `.apk` files onto the stream to install (`adb install -r`), or any other file to push to `/sdcard/Download/`.
- **Per-Device Profiles & Battery** — Battery percentage badges in the device list and per-device overrides right in **Preferences → Profile**.
- **Virtual Display** — Mirror a separate Android virtual display (`new_display`) as a preset or in **Preferences → Display**.
- **Presets** — *Balanced*, *Gaming*, *Screen Off*, *Presentation*, *Camera*, and *Virtual Display*.
- **Localized & Update-Aware** — Automatic English / Russian UI (switchable in Preferences), GitHub Releases update checker, and one-click GitHub icon in the header bar.

## Presets

| Preset | Resolution | Bitrate | FPS | Audio | Notes |
| --- | :---: | :---: | :---: | :---: | --- |
| **Balanced** | 1600 px | 8 Mbps | 60 | Yes | Everyday default |
| **Gaming** | 1280 px | 16 Mbps | 120 | Yes | Screen off, stays awake |
| **Screen Off** | 1600 px | 8 Mbps | 60 | Yes | Saves battery |
| **Presentation** | 1920 px | 12 Mbps | 60 | No | Shows touches, stays awake |
| **Camera** | 1280 px | 10 Mbps | 30 | No | Device camera feed |
| **Virtual Display** | 1920 px | 12 Mbps | 60 | Yes | Launches `new_display` (`1280x720/240`) |

## Installation

### Quick Install (Recommended)

Downloads the latest **AppImage** from GitHub Releases, verifies its SHA-256 checksum, and installs a desktop entry into `~/.local` (no `sudo` required):

```bash
curl -fsSL https://raw.githubusercontent.com/thedreamty/periscope/main/scripts/install.sh | bash
```

### Option 1: AppImage (Manual)

1. Download `Periscope-*-x86_64.AppImage` from [Releases](https://github.com/thedreamty/periscope/releases).
2. Make it executable and launch:

```bash
chmod +x Periscope-*-x86_64.AppImage
./Periscope-*-x86_64.AppImage
```

The AppImage bundles `periscope`, `scrcpy-server v5.1`, and `adb`. Host runtime libraries (`gtk4`, `libadwaita`, and GStreamer with `gst-plugin-gtk4`) are required on the desktop.

Build an AppImage locally:

```bash
APPIMAGETOOL=/path/to/appimagetool-x86_64.AppImage ./packaging/appimage/build-appimage.sh
```

### Option 2: Build from Source

#### 1. Install Dependencies

**Arch Linux / CachyOS**

```bash
sudo pacman -S --needed rust gtk4 libadwaita gstreamer gst-plugin-gtk4 \
  gst-plugins-good gst-plugins-bad blueprint-compiler glib2 android-tools scrcpy android-udev
```

**Fedora**

```bash
sudo dnf install rust cargo gtk4-devel libadwaita-devel \
  gstreamer1-devel gstreamer1-plugins-base-devel gstreamer1-plugin-gtk4 \
  blueprint-compiler glib2-devel android-tools scrcpy
```

**Ubuntu / Debian (24.04+)**

```bash
sudo apt install build-essential pkg-config cargo rustc libgtk-4-dev libadwaita-1-dev \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-gtk4 \
  blueprint-compiler libglib2.0-dev-bin adb
```

> If your distribution ships an older `scrcpy`, download `scrcpy-server-v5.1` from [Genymobile/scrcpy releases](https://github.com/Genymobile/scrcpy/releases/tag/v5.1) and set its path in **Preferences → Paths → scrcpy-server**.

#### 2. Clone and Run

```bash
git clone https://github.com/thedreamty/periscope.git
cd periscope
cargo run --release
```

#### 3. (Optional) Install to `~/.local` (app menu + icon)

```bash
./scripts/install.sh --source
```

### Uninstall

```bash
# From a cloned repository (keeps saved settings):
./scripts/uninstall.sh

# Full removal including ~/.config/periscope:
./scripts/uninstall.sh --purge

# Or standalone without cloning:
curl -fsSL https://raw.githubusercontent.com/thedreamty/periscope/main/scripts/uninstall.sh | bash
```

### Option 3: Flatpak

A manifest is available at [`packaging/flatpak/io.github.thedreamty.Periscope.yml`](packaging/flatpak/io.github.thedreamty.Periscope.yml). Generate `cargo-sources.json` via `flatpak-cargo-generator` before offline builds.

## First Connection

### USB
1. On your phone: **Settings → About phone** → tap **Build number** 7 times.
2. Enable **Settings → Developer options → USB debugging**.
3. Connect a data-capable USB cable and tap **Allow USB debugging** on the phone screen.
4. Click **Mirror** under the **USB** section in Periscope.

### Wi-Fi (`adb tcpip`)
1. Connect your phone over USB.
2. In the **Wi-Fi** card on the main screen, verify the port (default `5555`) and auto-detected IP.
3. Click **Open Port** — once connected, you can unplug the cable.

### QR Code (Android 11+, no cable)
1. Click **IP / QR…** in Periscope.
2. On your phone: **Developer options → Wireless debugging → Pair device with QR code** *(same Wi-Fi network)*.
3. Scan the code — Periscope runs `adb pair` and connects automatically via `adb mdns services`.

## Shortcuts & Actions

| Action | Result |
| --- | --- |
| `F11` | Toggle fullscreen |
| Left click / drag | Touch down, move, and release |
| Mouse wheel | Vertical & horizontal scroll |
| Drop `.apk` | Install APK (`adb install -r`) |
| Drop file | Push to `/sdcard/Download/` |

## Troubleshooting

- **Device shows `No permissions` (Arch / CachyOS):** Install `android-udev` and replug the USB cable.
- **Device shows `Unauthorized`:** Unlock the phone and confirm *Allow USB debugging*.
- **No device over USB:** Make sure the cable supports data transfer, or click the Restart ADB icon in the header bar.
- **`scrcpy-server` not found:** Install `scrcpy` or set **Preferences → Paths → scrcpy-server**.
- **Video stays black:** Confirm `gst-plugin-gtk4` (`gtk4paintablesink`), `h264parse` / `h265parse`, and `decodebin3` are installed.

## Architecture

```text
periscope/
├── crates/
│   ├── scrcpy-proto/     # Pure Rust scrcpy-server v5.1 wire protocol (zero GUI deps)
│   ├── adb/              # Async Tokio wrapper around adb (devices, tcpip, mdns, install)
│   └── app/              # GTK4 + Libadwaita UI, GStreamer playback/recording, QR, updater
├── docs/screenshots/     # Screenshots used in README
├── packaging/
│   ├── appimage/         # AppRun entrypoint and AppImage packaging script
│   └── flatpak/          # GNOME Flatpak manifest
└── .github/workflows/    # CI tests/clippy + automated AppImage release workflow
```

## Checks

```bash
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## Credits

Built on the protocol and unmodified upstream `scrcpy-server` from [Genymobile/scrcpy](https://github.com/Genymobile/scrcpy) (Apache-2.0).

## License

MIT &copy; [Dreamty](LICENSE)
