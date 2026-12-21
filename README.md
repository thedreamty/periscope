<p align="center">
  <img src="crates/app/data/io.github.thedreamty.Periscope.svg" width="104" height="104" alt="Periscope logo" />
</p>

<h1 align="center">Periscope</h1>

<p align="center">
  <strong>View and control your Android phone right inside a clean GNOME window.</strong>
</p>

<p align="center">
  <a href="https://github.com/thedreamty/periscope/actions/workflows/ci.yml"><img src="https://github.com/thedreamty/periscope/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/thedreamty/periscope/releases"><img src="https://img.shields.io/github/v/release/thedreamty/periscope?include_prereleases&label=release" alt="Release" /></a>
  <a href="CHANGELOG.md"><img src="https://img.shields.io/badge/changelog-view-3584e4.svg" alt="Changelog" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT" /></a>
</p>

<p align="center">
  <a href="#screenshots">Screenshots</a> &bull;
  <a href="#features">Features</a> &bull;
  <a href="#installation">Installation</a> &bull;
  <a href="#getting-started">Getting Started</a> &bull;
  <a href="#troubleshooting">Troubleshooting</a>
</p>

<details>
<summary><strong>🇷🇺 Русская версия (нажмите, чтобы развернуть)</strong></summary>

<br />

# Periscope

**Удобный экран и управление телефоном Android прямо в одном окне для GNOME.**  
Без команд в терминале, без лишних всплывающих окон и со встроенной поддержкой USB и Wi-Fi.

## Скриншоты

<p align="center">
  <img src="docs/screenshots/devices.png" width="49%" alt="Экран устройств Periscope" />
  <img src="docs/screenshots/session.png" width="36%" alt="Окно трансляции с нижней панелью управления" />
</p>

<p align="center">
  <img src="docs/screenshots/wireless-qr.png" width="34%" alt="Сопряжение по QR-коду" />
  <img src="docs/screenshots/preferences.png" width="43%" alt="Настройки и профили устройств" />
</p>

## Возможности

- **Всё в одном окне** — экран телефона открывается прямо внутри приложения, а кнопки управления вынесены вниз и ничего не перекрывают.
- **USB и Wi-Fi без боли** — подключение по кабелю, перевод на Wi-Fi одной кнопкой или сопряжение по QR-коду. При обрыве Wi-Fi приложение само пробует переподключиться.
- **Удобная мышь и клавиатура** — клики, свайпы, прокрутка там, где стоит курсор, ПКМ работает как «Назад», СКМ как «Домой» (можно отключить в настройках). Печатать можно сразу с клавиатуры, включая русский язык.
- **Звук на выбор** — передача звука только на ПК, одновременно на телефон и ПК (Android 13+) или с микрофона телефона. Есть кнопка отключения звука.
- **Запись и скриншоты** — запись экрана со звуком в `MP4` или `MKV` с таймером, скриншоты в один клик и быстрое открытие папки с записями.
- **Перетаскивание файлов** — перетащите `.apk` на экран, чтобы установить приложение, или любой другой файл, чтобы отправить его в «Загрузки» на телефоне.
- **Кнопка в верхнем меню GNOME** — включается в настройках за один клик: запускает последний телефон или даёт выбрать из недавних.
- **Пресеты и отдельные настройки** — готовые режимы (*Баланс*, *Игры*, *Экран выкл*, *Презентация*, *Камера*, *Вирт. экран*), заряд батареи в списке и свои настройки под каждый телефон.
- **Автопроверка и обновления** — если не хватает компонентов для работы, приложение само предложит скачать их одной кнопкой. В AppImage обновления тоже ставятся прямо из приложения в один клик, есть русский и английский интерфейс.

## Установка

### Быстрая установка (рекомендуется)

Скачает готовую версию, проверит файл и добавит Periscope в меню приложений (пароль администратора не нужен):

```bash
curl -fsSL https://raw.githubusercontent.com/thedreamty/periscope/main/scripts/install.sh | bash
```

### AppImage вручную

1. Скачайте последний `Periscope-*-x86_64.AppImage` со страницы [Releases](https://github.com/thedreamty/periscope/releases).
2. Разрешите запуск и откройте файл:

```bash
chmod +x Periscope-*-x86_64.AppImage
./Periscope-*-x86_64.AppImage
```

### Сборка из исходников

Установите зависимости для вашего дистрибутива:

- **Arch / CachyOS:**
  ```bash
  sudo pacman -S --needed rust gtk4 libadwaita gstreamer gst-plugin-gtk4 gst-plugins-good gst-plugins-bad blueprint-compiler glib2 android-tools scrcpy android-udev
  ```
- **Fedora:**
  ```bash
  sudo dnf install rust cargo gtk4-devel libadwaita-devel gstreamer1-devel gstreamer1-plugins-base-devel gstreamer1-plugin-gtk4 blueprint-compiler glib2-devel android-tools scrcpy
  ```
- **Ubuntu / Debian (24.04+):**
  ```bash
  sudo apt install build-essential pkg-config cargo rustc libgtk-4-dev libadwaita-1-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-gtk4 blueprint-compiler libglib2.0-dev-bin adb
  ```

Затем склонируйте и установите:

```bash
git clone https://github.com/thedreamty/periscope.git
cd periscope
./scripts/install.sh --source
```

> Если чего-то из инструментов телефона (`adb` или `scrcpy-server`) не хватит, Periscope сам покажет кнопку **Скачать** при первом запуске.

### Удаление

```bash
# Удалить приложение (настройки останутся):
./scripts/uninstall.sh

# Удалить вместе с настройками:
./scripts/uninstall.sh --purge

# Без клонирования репозитория:
curl -fsSL https://raw.githubusercontent.com/thedreamty/periscope/main/scripts/uninstall.sh | bash
```

## Как подключить телефон

### По кабелю (USB)
1. На телефоне откройте **Настройки → О телефоне** и нажмите 7 раз на **Номер сборки**.
2. Включите **Настройки → Для разработчиков → Отладка по USB**.
3. Подключите кабель с передачей данных и подтвердите запрос на экране телефона.
4. Нажмите **Открыть** в Periscope.

### По Wi-Fi (через кабель один раз)
1. Подключите телефон по USB.
2. В блоке **Wi-Fi** на главном экране нажмите **Открыть порт**.
3. После подключения кабель можно убрать.

### По QR-коду (Android 11+, без кабеля)
1. Нажмите **IP / QR…** в Periscope.
2. На телефоне: **Для разработчиков → Беспроводная отладка → Подключить с помощью QR-кода** *(оба устройства должны быть в одной Wi-Fi сети)*.
3. Наведите камеру — телефон подключится сам.

## Кнопка в меню GNOME

Откройте **Настройки → Общие → Меню GNOME (сверху справа) → Добавить**.  
После этого рядом с Wi-Fi и Bluetooth появится плитка Periscope: нажатие сразу открывает последний телефон, а стрелка показывает список недавних. *(На Wayland после первого добавления может понадобиться один раз перезайти в систему.)*

## Если что-то не работает

- **Статус `Нет прав` (Arch / CachyOS):** установите пакет `android-udev` и переподключите кабель.
- **Статус `Нет доступа`:** разблокируйте телефон и нажмите «Разрешить отладку по USB».
- **Телефон не виден:** проверьте, что кабель не только для зарядки, и попробуйте кнопку перезапуска сверху.
- **Чёрный экран:** убедитесь, что установлены плагины видео (`gst-plugin-gtk4` и стандартные кодеки GStreamer).

## Прочее

- Список изменений: [CHANGELOG.md](CHANGELOG.md)
- Как помочь проекту: [CONTRIBUTING.md](CONTRIBUTING.md)
- Работает поверх проекта [Genymobile/scrcpy](https://github.com/Genymobile/scrcpy)
- Лицензия: MIT &copy; [Dreamty](LICENSE)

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

## Features

- **Everything in one window** — your phone screen opens straight inside Periscope, with controls tucked neatly in a bottom bar so nothing covers the screen.
- **Easy USB and Wi-Fi** — mirror over a cable, switch to Wi-Fi in one click, or pair by scanning a QR code. Wireless sessions automatically try to reconnect if the signal drops.
- **Smooth mouse & keyboard** — click, drag, and scroll right under the cursor. Right-click acts as Back and middle-click acts as Home (toggleable in Preferences), and typing works with any language.
- **Flexible audio** — listen on your PC only, keep sound on both phone and PC (Android 13+), or stream the microphone. Mute anytime from the header bar.
- **Recording & screenshots** — record video with sound (`MP4` or `MKV`) with a live timer, snap screenshots, and open your recordings folder in one click.
- **Drag and drop** — drop an `.apk` onto the phone screen to install it, or drop any other file to send it to `Downloads`.
- **GNOME Quick Settings button** — add a toggle to the top-right system menu in one click to jump straight to your last phone or pick from recent devices.
- **Presets & per-device settings** — pick from *Balanced*, *Gaming*, *Screen Off*, *Presentation*, *Camera*, or *Virtual Display*, see battery percentage, and save separate settings per phone.
- **Automatic setup & updates** — if phone helper tools are missing or broken, Periscope offers to download them in one click. AppImage installs can also update themselves right inside the app, with English and Russian languages.

## Installation

### Quick Install (Recommended)

Downloads the latest release, verifies it, and adds Periscope to your app menu (no `sudo` required):

```bash
curl -fsSL https://raw.githubusercontent.com/thedreamty/periscope/main/scripts/install.sh | bash
```

### AppImage (Manual)

1. Download the latest `Periscope-*-x86_64.AppImage` from [Releases](https://github.com/thedreamty/periscope/releases).
2. Make it executable and launch:

```bash
chmod +x Periscope-*-x86_64.AppImage
./Periscope-*-x86_64.AppImage
```

### Build from Source

Install dependencies for your distribution:

- **Arch / CachyOS:**
  ```bash
  sudo pacman -S --needed rust gtk4 libadwaita gstreamer gst-plugin-gtk4 gst-plugins-good gst-plugins-bad blueprint-compiler glib2 android-tools scrcpy android-udev
  ```
- **Fedora:**
  ```bash
  sudo dnf install rust cargo gtk4-devel libadwaita-devel gstreamer1-devel gstreamer1-plugins-base-devel gstreamer1-plugin-gtk4 blueprint-compiler glib2-devel android-tools scrcpy
  ```
- **Ubuntu / Debian (24.04+):**
  ```bash
  sudo apt install build-essential pkg-config cargo rustc libgtk-4-dev libadwaita-1-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-gtk4 blueprint-compiler libglib2.0-dev-bin adb
  ```

Then clone and install:

```bash
git clone https://github.com/thedreamty/periscope.git
cd periscope
./scripts/install.sh --source
```

> If `adb` or `scrcpy-server` is missing, Periscope will show a **Download** button automatically on startup.

### Uninstall

```bash
# Remove app (keep settings):
./scripts/uninstall.sh

# Remove everything including settings:
./scripts/uninstall.sh --purge

# Without cloning the repository:
curl -fsSL https://raw.githubusercontent.com/thedreamty/periscope/main/scripts/uninstall.sh | bash
```

## Getting Started

### USB
1. On your phone, open **Settings → About phone** and tap **Build number** 7 times.
2. Turn on **Settings → Developer options → USB debugging**.
3. Plug in a data-capable cable and approve the prompt on your phone.
4. Click **Mirror** in Periscope.

### Wi-Fi (one-time cable setup)
1. Connect your phone over USB.
2. Click **Open Port** in the **Wi-Fi** section on the main screen.
3. Once connected, you can unplug the cable.

### QR Code (Android 11+, no cable)
1. Click **IP / QR…** in Periscope.
2. On your phone: **Developer options → Wireless debugging → Pair device with QR code** *(same Wi-Fi network)*.
3. Scan the code — your phone connects automatically.

## GNOME Quick Settings

Open **Preferences → General → GNOME Quick Settings → Add**.  
A Periscope tile appears next to Wi-Fi and Bluetooth: click it to connect to your last phone, or open its arrow menu to choose a saved device. *(On Wayland, you may need to log out and back in once after adding it.)*

## Troubleshooting

- **`No permissions` (Arch / CachyOS):** install `android-udev` and replug the cable.
- **`Unauthorized`:** unlock your phone and approve USB debugging.
- **Phone not showing up:** make sure the cable supports data transfer, then try the restart icon in the top bar.
- **Black screen:** verify `gst-plugin-gtk4` and standard GStreamer video plugins are installed.

## More

- Release history: [CHANGELOG.md](CHANGELOG.md)
- Contributing: [CONTRIBUTING.md](CONTRIBUTING.md)
- Powered by [Genymobile/scrcpy](https://github.com/Genymobile/scrcpy)
- License: MIT &copy; [Dreamty](LICENSE)
