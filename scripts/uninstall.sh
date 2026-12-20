#!/usr/bin/env bash
set -euo pipefail

APP_ID="io.github.thedreamty.Periscope"
INSTALL_PREFIX="${HOME}/.local"
BIN_PATH="${INSTALL_PREFIX}/bin/periscope"
OPT_DIR="${INSTALL_PREFIX}/opt/periscope"
APPS_DIR="${INSTALL_PREFIX}/share/applications"
ICON_PATH="${INSTALL_PREFIX}/share/icons/hicolor/scalable/apps/${APP_ID}.svg"
METAINFO_PATH="${INSTALL_PREFIX}/share/metainfo/${APP_ID}.metainfo.xml"
CONFIG_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/periscope"

PURGE=0
for arg in "$@"; do
  case "$arg" in
    --purge) PURGE=1 ;;
    -h|--help)
      cat <<'EOF'
Usage: uninstall.sh [--purge]

  --purge  Also remove saved settings (~/.config/periscope)
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 1
      ;;
  esac
done

rm -f "$BIN_PATH" "${APPS_DIR}/${APP_ID}.desktop" "$ICON_PATH" "$METAINFO_PATH"
rm -rf "$OPT_DIR"

if [ "$PURGE" -eq 1 ]; then
  rm -rf "$CONFIG_DIR"
  echo "==> Removed Periscope and its settings (${CONFIG_DIR})."
else
  echo "==> Removed Periscope. Settings kept at ${CONFIG_DIR} (pass --purge to remove)."
fi

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APPS_DIR" >/dev/null 2>&1 || true
fi
if command -v gtk4-update-icon-cache >/dev/null 2>&1; then
  gtk4-update-icon-cache -f -t "${INSTALL_PREFIX}/share/icons/hicolor" >/dev/null 2>&1 || true
fi
