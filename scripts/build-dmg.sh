#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

usage() {
  cat >&2 <<USAGE
Usage: $0 [--skip-build] [--rebuild-icon] [--target <TRIPLE>] [--arch-label <LABEL>] [--out-name <FILE.dmg>]

  --target <TRIPLE>      Rust target to build and package (aarch64-apple-darwin, x86_64-apple-darwin).
                         Default: host target (cargo build --release).
  --arch-label <LABEL>   Architecture label in the default DMG name (arm64, x86_64).
                         Default: derived from --target, else \$(uname -m).
  --out-name <FILE.dmg>  DMG file name inside dist/. Default: RMX4-v<version>-macos-<arch>.dmg
  --skip-build           Package an existing release binary without running cargo build.
  --rebuild-icon         Regenerate assets/AppIcon.icns (needs swift + iconutil).
USAGE
}

SKIP_BUILD=0
REBUILD_ICON=0
TARGET=""
ARCH=""
OUT_NAME=""

need_value() {
  if [[ $# -lt 2 || -z "$2" || "$2" == --* ]]; then
    echo "Option $1 needs a value" >&2
    usage
    exit 2
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1; shift ;;
    --rebuild-icon) REBUILD_ICON=1; shift ;;
    --target) need_value "$@"; TARGET="$2"; shift 2 ;;
    --target=*) TARGET="${1#*=}"; shift ;;
    --arch-label) need_value "$@"; ARCH="$2"; shift 2 ;;
    --arch-label=*) ARCH="${1#*=}"; shift ;;
    --out-name) need_value "$@"; OUT_NAME="$2"; shift 2 ;;
    --out-name=*) OUT_NAME="${1#*=}"; shift ;;
    -h|--help) usage; exit 0 ;;
    *)
      echo "Unknown option: $1" >&2
      usage
      exit 2
      ;;
  esac
done

if [[ -n "$OUT_NAME" && ( "$OUT_NAME" == */* || "$OUT_NAME" != *.dmg ) ]]; then
  echo "--out-name must be a plain file name ending in .dmg (got: $OUT_NAME)" >&2
  exit 2
fi

VERSION="$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)"
if [[ -z "$VERSION" ]]; then
  echo "Could not detect version from Cargo.toml" >&2
  exit 1
fi

if [[ -z "$ARCH" ]]; then
  case "$TARGET" in
    aarch64-apple-darwin) ARCH="arm64" ;;
    x86_64-apple-darwin) ARCH="x86_64" ;;
    "") ARCH="$(uname -m)" ;;
    *) ARCH="${TARGET%%-*}" ;;
  esac
fi
APP_NAME="RMX4"
BIN_NAME="rs-mx4"
BUNDLE_ID="io.github.1905.rsmx4"
DIST_DIR="$ROOT/dist"
APP_DIR="$DIST_DIR/${APP_NAME}.app"
ICON_ICNS="$ROOT/assets/AppIcon.icns"
DMG_NAME="${OUT_NAME:-${APP_NAME}-v${VERSION}-macos-${ARCH}.dmg}"
DMG_PATH="$DIST_DIR/$DMG_NAME"

mkdir -p "$ROOT/assets" "$DIST_DIR"

if [[ "$REBUILD_ICON" -eq 1 || ! -f "$ICON_ICNS" ]]; then
  echo "==> Generating ${APP_NAME} app icon (${ICON_ICNS})..."
  TMP_ICONSET="$(mktemp -d /tmp/mx4-icon.XXXXXX)/AppIcon.iconset"
  swift "$ROOT/scripts/generate-icon.swift" "$TMP_ICONSET"
  iconutil -c icns "$TMP_ICONSET" -o "$ICON_ICNS"
  rm -rf "$(dirname "$TMP_ICONSET")"
fi

CARGO_ARGS=(build --release --locked)
if [[ -n "$TARGET" ]]; then
  CARGO_ARGS+=(--target "$TARGET")
fi

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  echo "==> Building release binary (${BIN_NAME} + GPUI${TARGET:+, $TARGET})..."
  cargo "${CARGO_ARGS[@]}"
fi

# Respect CARGO_TARGET_DIR / build.target-dir instead of assuming ./target.
TARGET_DIR="$(cargo metadata --format-version 1 --no-deps 2>/dev/null \
  | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
TARGET_DIR="${TARGET_DIR:-$ROOT/target}"
if [[ -n "$TARGET" ]]; then
  BIN_PATH="$TARGET_DIR/$TARGET/release/${BIN_NAME}"
else
  BIN_PATH="$TARGET_DIR/release/${BIN_NAME}"
fi
if [[ ! -x "$BIN_PATH" ]]; then
  echo "Release binary not found at $BIN_PATH" >&2
  exit 1
fi

echo "==> Assembling ${APP_DIR} (v${VERSION}, ${ARCH})..."
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

cp "$BIN_PATH" "$APP_DIR/Contents/MacOS/${BIN_NAME}"
chmod 755 "$APP_DIR/Contents/MacOS/${BIN_NAME}"
cp "$ICON_ICNS" "$APP_DIR/Contents/Resources/AppIcon.icns"
printf 'APPL????' > "$APP_DIR/Contents/PkgInfo"

cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleExecutable</key>
    <string>${BIN_NAME}</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>${APP_NAME}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.utilities</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSInputMonitoringUsageDescription</key>
    <string>RMX4 reads Logitech HID++ 2.0 button events from your MX Master 4 mouse.</string>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
</dict>
</plist>
EOF

if [[ -n "${CODESIGN_IDENTITY:-}" ]]; then
  echo "==> Developer ID codesigning ${APP_DIR} (${CODESIGN_IDENTITY})..."
  codesign --force --deep --options runtime --timestamp --sign "$CODESIGN_IDENTITY" "$APP_DIR"
  codesign --verify --deep --strict "$APP_DIR"
  spctl --assess --type execute --verbose "$APP_DIR"
else
  echo "==> Ad-hoc codesigning ${APP_DIR} (local use only; set CODESIGN_IDENTITY for Gatekeeper distribution)..."
  codesign --force --deep --sign - "$APP_DIR"
  codesign --verify --deep --strict "$APP_DIR"
fi

echo "==> Creating DMG ${DMG_PATH}..."
STAGE_DIR="$(mktemp -d /tmp/mx4-dmg-stage.XXXXXX)"
trap 'rm -rf "$STAGE_DIR"' EXIT
cp -R "$APP_DIR" "$STAGE_DIR/${APP_NAME}.app"
ln -s /Applications "$STAGE_DIR/Applications"
cp "$ICON_ICNS" "$STAGE_DIR/.VolumeIcon.icns"
if command -v SetFile >/dev/null 2>&1; then
  SetFile -a C "$STAGE_DIR" || true
fi

rm -f "$DMG_PATH" "${DMG_PATH}.sha256"
# hdiutil sometimes fails with "Resource busy" on CI runners: retry a few times.
for attempt in 1 2 3 4 5; do
  if hdiutil create \
    -volname "${APP_NAME} ${VERSION}" \
    -srcfolder "$STAGE_DIR" \
    -ov \
    -format UDZO \
    -imagekey zlib-level=9 \
    "$DMG_PATH"; then
    break
  fi
  if [[ "$attempt" -eq 5 ]]; then
    echo "hdiutil create failed after ${attempt} attempts" >&2
    exit 1
  fi
  echo "hdiutil create failed (attempt ${attempt}); retrying in 5s..." >&2
  sleep 5
done

if [[ -n "${CODESIGN_IDENTITY:-}" ]]; then
  codesign --force --timestamp --sign "$CODESIGN_IDENTITY" "$DMG_PATH"
  if [[ -n "${NOTARY_PROFILE:-}" ]]; then
    echo "==> Submitting ${DMG_PATH} for Apple notarization (profile: ${NOTARY_PROFILE})..."
    xcrun notarytool submit "$DMG_PATH" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$DMG_PATH"
    spctl --assess --type open --context context:primary-signature --verbose "$DMG_PATH"
  fi
fi

(cd "$DIST_DIR" && shasum -a 256 "$DMG_NAME" > "${DMG_NAME}.sha256")

echo ""
echo "Built successfully:"
echo "  App:  $APP_DIR"
echo "  DMG:  $DMG_PATH ($(du -h "$DMG_PATH" | awk '{print $1}'))"
echo "  SHA:  $(cat "${DMG_PATH}.sha256")"
