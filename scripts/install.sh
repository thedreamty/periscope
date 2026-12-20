#!/usr/bin/env bash
set -euo pipefail

REPO="thedreamty/periscope"
APP_ID="io.github.thedreamty.Periscope"
INSTALL_PREFIX="${HOME}/.local"
BIN_DIR="${INSTALL_PREFIX}/bin"
OPT_DIR="${INSTALL_PREFIX}/opt/periscope"
APPS_DIR="${INSTALL_PREFIX}/share/applications"
ICON_DIR="${INSTALL_PREFIX}/share/icons/hicolor/scalable/apps"
METAINFO_DIR="${INSTALL_PREFIX}/share/metainfo"

MODE="auto"
for arg in "$@"; do
  case "$arg" in
    --source) MODE="source" ;;
    --appimage) MODE="appimage" ;;
    -h|--help)
      cat <<'EOF'
Usage: install.sh [--source | --appimage]

  --source    Build from the local repository and install to ~/.local
  --appimage  Download the latest verified AppImage from GitHub Releases
  (default)   Uses --source inside a cloned repo, otherwise --appimage
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 1
      ;;
  esac
done

SCRIPT_DIR=""
if [ -n "${BASH_SOURCE[0]:-}" ]; then
  SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" 2>/dev/null && pwd || true)"
fi
REPO_ROOT=""
if [ -n "$SCRIPT_DIR" ] && [ -f "$SCRIPT_DIR/../Cargo.toml" ]; then
  REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
fi

if [ "$MODE" = "auto" ]; then
  if [ -n "$REPO_ROOT" ]; then
    MODE="source"
  else
    MODE="appimage"
  fi
fi

mkdir -p "$BIN_DIR" "$APPS_DIR" "$ICON_DIR" "$METAINFO_DIR"

refresh_desktop_caches() {
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APPS_DIR" >/dev/null 2>&1 || true
  fi
  if command -v gtk4-update-icon-cache >/dev/null 2>&1; then
    gtk4-update-icon-cache -f -t "${INSTALL_PREFIX}/share/icons/hicolor" >/dev/null 2>&1 || true
  fi
}

install_metadata_from_repo() {
  local root="$1"
  install -m 644 "$root/crates/app/data/${APP_ID}.desktop.in" "$APPS_DIR/${APP_ID}.desktop"
  install -m 644 "$root/crates/app/data/${APP_ID}.svg" "$ICON_DIR/${APP_ID}.svg"
  install -m 644 "$root/crates/app/data/${APP_ID}.metainfo.xml" "$METAINFO_DIR/${APP_ID}.metainfo.xml"
}

if [ "$MODE" = "source" ]; then
  if [ -z "$REPO_ROOT" ]; then
    echo "ERROR: --source requires running install.sh from inside the cloned Periscope repo." >&2
    exit 1
  fi
  echo "==> Building Periscope (release)..."
  (cd "$REPO_ROOT" && cargo build --release --bin periscope)
  rm -rf "$OPT_DIR"
  install -m 755 "$REPO_ROOT/target/release/periscope" "$BIN_DIR/periscope"
  install_metadata_from_repo "$REPO_ROOT"
else
  ARCH="$(uname -m)"
  if [ "$ARCH" != "x86_64" ]; then
    echo "ERROR: Prebuilt AppImage is currently published for x86_64 only (detected: $ARCH)." >&2
    echo "Clone the repo and run ./scripts/install.sh --source instead." >&2
    exit 1
  fi

  TMP_DIR="$(mktemp -d)"
  trap 'rm -rf "$TMP_DIR"' EXIT

  echo "==> Fetching latest release metadata from GitHub..."
  META_JSON="$(curl -fsSL -H "Accept: application/vnd.github+json" -A "periscope-installer" \
    "https://api.github.com/repos/${REPO}/releases/latest")"

  APPIMAGE_URL="$(python3 -c 'import json,sys; d=json.loads(sys.argv[1]); print(next(a["browser_download_url"] for a in d["assets"] if a["name"].endswith("-x86_64.AppImage")))' "$META_JSON")"
  SHA_URL="$(python3 -c 'import json,sys; d=json.loads(sys.argv[1]); print(next((a["browser_download_url"] for a in d["assets"] if a["name"].endswith("-x86_64.AppImage.sha256")), ""))' "$META_JSON")"
  FILENAME="$(basename "$APPIMAGE_URL")"

  echo "==> Downloading ${FILENAME}..."
  curl -fsSL "$APPIMAGE_URL" -o "$TMP_DIR/$FILENAME"

  if [ -n "$SHA_URL" ]; then
    echo "==> Verifying SHA-256 checksum..."
    curl -fsSL "$SHA_URL" -o "$TMP_DIR/${FILENAME}.sha256"
    EXPECTED_SHA="$(awk '{print $1}' "$TMP_DIR/${FILENAME}.sha256")"
    (cd "$TMP_DIR" && printf '%s  %s\n' "$EXPECTED_SHA" "$FILENAME" | sha256sum -c -)
  fi

  mkdir -p "$OPT_DIR"
  install -m 755 "$TMP_DIR/$FILENAME" "$OPT_DIR/Periscope.AppImage"
  ln -sf "$OPT_DIR/Periscope.AppImage" "$BIN_DIR/periscope"

  if [ -n "$REPO_ROOT" ]; then
    install_metadata_from_repo "$REPO_ROOT"
  else
    curl -fsSL "https://raw.githubusercontent.com/${REPO}/main/crates/app/data/${APP_ID}.desktop.in" \
      -o "$APPS_DIR/${APP_ID}.desktop"
    curl -fsSL "https://raw.githubusercontent.com/${REPO}/main/crates/app/data/${APP_ID}.svg" \
      -o "$ICON_DIR/${APP_ID}.svg"
    curl -fsSL "https://raw.githubusercontent.com/${REPO}/main/crates/app/data/${APP_ID}.metainfo.xml" \
      -o "$METAINFO_DIR/${APP_ID}.metainfo.xml"
  fi
fi

refresh_desktop_caches

echo "==> Periscope installed to ${BIN_DIR}/periscope"
case ":${PATH}:" in
  *":${BIN_DIR}:"*) ;;
  *)
    echo "NOTE: Add ${BIN_DIR} to your PATH to run 'periscope' from the terminal."
    ;;
esac
