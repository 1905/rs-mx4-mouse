#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
ICON_DIR="${DATA_DIR}/icons/hicolor/512x512/apps"
APP_DIR="${DATA_DIR}/applications"

mkdir -p "$BIN_DIR" "$ICON_DIR" "$APP_DIR"

install -m 0755 "${DIR}/rs-mx4" "${BIN_DIR}/rs-mx4"
if [[ -f "${DIR}/rs-mx4-cli" ]]; then
  install -m 0755 "${DIR}/rs-mx4-cli" "${BIN_DIR}/rs-mx4-cli"
fi
install -m 0644 "${DIR}/rs-mx4.png" "${ICON_DIR}/rs-mx4.png"
sed "s|^Exec=rs-mx4 gui$|Exec=${BIN_DIR}/rs-mx4 gui|" "${DIR}/rs-mx4.desktop" > "${APP_DIR}/rs-mx4.desktop"
chmod 0644 "${APP_DIR}/rs-mx4.desktop"

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "${DATA_DIR}/icons/hicolor" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "${APP_DIR}" >/dev/null 2>&1 || true
fi

echo "Installed RMX4:"
echo "  Binary:   ${BIN_DIR}/rs-mx4"
echo "  Icon:     ${ICON_DIR}/rs-mx4.png"
echo "  Launcher: ${APP_DIR}/rs-mx4.desktop"
echo ""
echo "To allow non-root access to Logitech HID++ devices, install the udev rule once:"
echo "  sudo install -m 0644 \"${DIR}/70-rs-mx4.rules\" /etc/udev/rules.d/"
echo "  sudo udevadm control --reload-rules && sudo udevadm trigger"
