#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="$(grep -m1 '^version' "$ROOT/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')"
ARCH="$(uname -m)"
APPDIR="$ROOT/target/AppDir"
DIST_DIR="$ROOT/dist"
APP_ID="io.github.thedreamty.Periscope"
SCRCPY_VERSION="v5.1"

echo "==> Building Periscope v${VERSION} (${ARCH})..."
(cd "$ROOT" && cargo build --release --bin periscope)

echo "==> Assembling AppDir at ${APPDIR}..."
rm -rf "$APPDIR"
mkdir -p \
  "$APPDIR/usr/bin" \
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

# Bundle adb if available on the build host.
if command -v adb >/dev/null 2>&1; then
  echo "==> Bundling adb: $(command -v adb)"
  cp "$(command -v adb)" "$APPDIR/usr/bin/adb"
fi

# Bundle scrcpy-server (prefer local host copy, otherwise allow SCRCPY_SERVER_PATH).
SERVER_SRC="${SCRCPY_SERVER_PATH:-/usr/share/scrcpy/scrcpy-server}"
if [ -f "$SERVER_SRC" ]; then
  echo "==> Bundling scrcpy-server: ${SERVER_SRC}"
  cp "$SERVER_SRC" "$APPDIR/usr/share/scrcpy/scrcpy-server"
else
  echo "==> Downloading scrcpy-server ${SCRCPY_VERSION}..."
  curl -fsSL \
    "https://github.com/Genymobile/scrcpy/releases/download/${SCRCPY_VERSION}/scrcpy-server-${SCRCPY_VERSION}" \
    -o "$APPDIR/usr/share/scrcpy/scrcpy-server"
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
