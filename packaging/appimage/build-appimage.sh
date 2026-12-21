#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="$(grep -m1 '^version' "$ROOT/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')"
ARCH="$(uname -m)"
APPDIR="$ROOT/target/AppDir"
DIST_DIR="$ROOT/dist"
APP_ID="io.github.thedreamty.Periscope"

PLATFORM_TOOLS_URL="https://dl.google.com/android/repository/platform-tools_r37.0.4-linux.zip"
PLATFORM_TOOLS_SHA256="dc3b78d8707b2163a510bc6a4715315e7735df71282d5112544fceeb96ad9ec8"

SCRCPY_VERSION="v5.1"
SCRCPY_SERVER_URL="https://github.com/Genymobile/scrcpy/releases/download/${SCRCPY_VERSION}/scrcpy-server-${SCRCPY_VERSION}"
SCRCPY_SERVER_SHA256="7adb82c9634e015df3b34d7eef44a2a0fde4cd2a5d302a886e438e47f15c1739"

echo "==> Building Periscope v${VERSION} (${ARCH})..."
(cd "$ROOT" && cargo build --release --bin periscope)

echo "==> Assembling AppDir at ${APPDIR}..."
rm -rf "$APPDIR"
mkdir -p \
  "$APPDIR/usr/bin" \
  "$APPDIR/usr/lib64" \
  "$APPDIR/usr/share/applications" \
  "$APPDIR/usr/share/metainfo" \
  "$APPDIR/usr/share/icons/hicolor/scalable/apps" \
  "$APPDIR/usr/share/scrcpy" \
  "$DIST_DIR"

cp "$ROOT/target/release/periscope" "$APPDIR/usr/bin/periscope"
cp "$ROOT/packaging/appimage/AppRun" "$APPDIR/AppRun"
chmod +x "$APPDIR/AppRun"

# Copy desktop file (strip .in suffix), metainfo, and icon.
cp "$ROOT/crates/app/data/${APP_ID}.desktop.in" \
  "$APPDIR/usr/share/applications/${APP_ID}.desktop"
cp "$ROOT/crates/app/data/${APP_ID}.desktop.in" \
  "$APPDIR/${APP_ID}.desktop"
cp "$ROOT/crates/app/data/${APP_ID}.metainfo.xml" \
  "$APPDIR/usr/share/metainfo/${APP_ID}.metainfo.xml"
cp "$ROOT/crates/app/data/${APP_ID}.svg" \
  "$APPDIR/usr/share/icons/hicolor/scalable/apps/${APP_ID}.svg"
cp "$ROOT/crates/app/data/${APP_ID}.svg" \
  "$APPDIR/${APP_ID}.svg"
ln -sf "${APP_ID}.svg" "$APPDIR/.DirIcon"

# Bundle Google's standalone platform-tools adb (avoids distro libprotobuf/libabsl mismatches).
TMP_DEPS="$(mktemp -d)"
trap 'rm -rf "$TMP_DEPS"' EXIT

echo "==> Downloading portable Android platform-tools adb..."
curl -fsSL "$PLATFORM_TOOLS_URL" -o "$TMP_DEPS/platform-tools.zip"
(cd "$TMP_DEPS" && printf '%s  %s\n' "$PLATFORM_TOOLS_SHA256" "platform-tools.zip" | sha256sum -c -)
python3 - <<PY
import zipfile
with zipfile.ZipFile("${TMP_DEPS}/platform-tools.zip") as z:
    for name in ("platform-tools/adb", "platform-tools/lib64/libc++.so"):
        if name in z.namelist():
            z.extract(name, "${TMP_DEPS}")
PY
install -m 755 "$TMP_DEPS/platform-tools/adb" "$APPDIR/usr/bin/adb"
if [ -f "$TMP_DEPS/platform-tools/lib64/libc++.so" ]; then
  install -m 644 "$TMP_DEPS/platform-tools/lib64/libc++.so" "$APPDIR/usr/lib64/libc++.so"
fi

# Bundle scrcpy-server v5.1 with SHA-256 verification.
SERVER_SRC="${SCRCPY_SERVER_PATH:-/usr/share/scrcpy/scrcpy-server}"
if [ -f "$SERVER_SRC" ] && printf '%s  %s\n' "$SCRCPY_SERVER_SHA256" "$SERVER_SRC" | sha256sum -c - >/dev/null 2>&1; then
  echo "==> Bundling verified host scrcpy-server: ${SERVER_SRC}"
  cp "$SERVER_SRC" "$APPDIR/usr/share/scrcpy/scrcpy-server"
else
  echo "==> Downloading scrcpy-server ${SCRCPY_VERSION}..."
  curl -fsSL "$SCRCPY_SERVER_URL" -o "$APPDIR/usr/share/scrcpy/scrcpy-server"
  printf '%s  %s\n' "$SCRCPY_SERVER_SHA256" "$APPDIR/usr/share/scrcpy/scrcpy-server" | sha256sum -c -
fi

OUT_IMAGE="${DIST_DIR}/Periscope-${VERSION}-${ARCH}.AppImage"

if [ -n "${APPIMAGETOOL:-}" ] && [ -x "${APPIMAGETOOL}" ]; then
  TOOL="$APPIMAGETOOL"
elif command -v appimagetool >/dev/null 2>&1; then
  TOOL="$(command -v appimagetool)"
else
  echo "ERROR: appimagetool not found."
  echo "Install it or pass APPIMAGETOOL=/path/to/appimagetool-${ARCH}.AppImage"
  echo "Download: https://github.com/AppImage/appimagetool/releases"
  exit 1
fi

echo "==> Packaging ${OUT_IMAGE}..."
ARCH="$ARCH" "$TOOL" "$APPDIR" "$OUT_IMAGE"
chmod +x "$OUT_IMAGE"
(cd "$DIST_DIR" && sha256sum "$(basename "$OUT_IMAGE")" > "$(basename "$OUT_IMAGE").sha256")

echo "==> Done: ${OUT_IMAGE}"
