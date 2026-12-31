#!/usr/bin/env bash
# Build a self-contained macOS application bundle (and optional DMG) for the pure-Rust
# csv-validate desktop application.
#
# Usage:
#   scripts/bundle-macos.sh [--arch arm64|x64|universal] [--dmg] [--out <dir>]
#
# Defaults: host architecture, no DMG, output to dist/.
set -euo pipefail

export PATH="$PATH:$HOME/.cargo/bin"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

APP_NAME="CSV Validate"
BUNDLE_ID="com.seanr89.csv-validate"
BIN_NAME="csv-validate-gui"
VERSION="$(grep -m1 '^version' "$REPO_ROOT/Cargo.toml" | sed -E 's/version *= *"([^"]+)"/\1/')"

ARCH=""
MAKE_DMG=0
OUT_DIR="$REPO_ROOT/dist"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch) ARCH="$2"; shift 2 ;;
    --dmg) MAKE_DMG=1; shift ;;
    --out) OUT_DIR="$2"; shift 2 ;;
    -h|--help) sed -n '2,9p' "$0"; exit 0 ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "This script must run on macOS." >&2
  exit 1
fi

if [[ -z "$ARCH" ]]; then
  case "$(uname -m)" in
    arm64) ARCH="arm64" ;;
    *) ARCH="x64" ;;
  esac
fi

rust_target() { [[ "$1" == "arm64" ]] && echo "aarch64-apple-darwin" || echo "x86_64-apple-darwin"; }

case "$ARCH" in
  arm64|x64) ARCHES=("$ARCH") ;;
  universal) ARCHES=("arm64" "x64") ;;
  *) echo "Unsupported --arch '$ARCH' (use arm64, x64 or universal)" >&2; exit 2 ;;
esac

SPECS_SRC="$REPO_ROOT/specifications"
if [[ ! -d "$SPECS_SRC" ]]; then
  echo "Unable to locate specifications directory at $SPECS_SRC." >&2
  exit 1
fi

APP_DIR="$OUT_DIR/$APP_NAME.app"
echo "==> Building $APP_NAME $VERSION ($ARCH, pure Rust)"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources/specifications"

# --- Rust GUI binary (in-process engine) -------------------------------------
GUI_BINS=()
for a in "${ARCHES[@]}"; do
  target="$(rust_target "$a")"
  rustup target add "$target" >/dev/null 2>&1 || true
  echo "==> cargo build --release -p csv-validate-gui --target $target"
  cargo build --release --manifest-path "$REPO_ROOT/Cargo.toml" -p csv-validate-gui --target "$target"
  GUI_BINS+=("$REPO_ROOT/target/$target/release/$BIN_NAME")
done

if [[ ${#GUI_BINS[@]} -gt 1 ]]; then
  lipo -create -output "$APP_DIR/Contents/MacOS/$BIN_NAME" "${GUI_BINS[@]}"
else
  cp "${GUI_BINS[0]}" "$APP_DIR/Contents/MacOS/$BIN_NAME"
fi
chmod +x "$APP_DIR/Contents/MacOS/$BIN_NAME"

# --- Specifications ----------------------------------------------------------
cp "$SPECS_SRC"/*.json "$APP_DIR/Contents/Resources/specifications/"

# --- Application Icon (.icns) ------------------------------------------------
echo "==> Generating AppIcon.icns"
"$SCRIPT_DIR/generate-icons.sh" --out "$APP_DIR/Contents/Resources/AppIcon.icns"
if [[ ! -s "$APP_DIR/Contents/Resources/AppIcon.icns" ]]; then
  echo "Failed to generate $APP_DIR/Contents/Resources/AppIcon.icns" >&2
  exit 1
fi

# --- Info.plist --------------------------------------------------------------
cat > "$APP_DIR/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$APP_NAME</string>
  <key>CFBundleDisplayName</key><string>$APP_NAME</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleExecutable</key><string>$BIN_NAME</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Delimited text file</string>
      <key>CFBundleTypeIconFile</key><string>AppIcon</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.comma-separated-values-text</string>
        <string>public.tab-separated-values-text</string>
        <string>public.plain-text</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
PLIST

plutil -lint "$APP_DIR/Contents/Info.plist" >/dev/null

# Sign with Developer ID when configured; otherwise ad-hoc sign for local launches.
if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  echo "==> Signing $APP_DIR with Developer ID identity"
  codesign --force --deep --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$APP_DIR"
  codesign --verify --deep --strict "$APP_DIR"
elif command -v codesign >/dev/null 2>&1; then
  echo "==> Ad-hoc signing $APP_DIR"
  codesign --force --deep --sign - "$APP_DIR"
  codesign --verify --deep --strict "$APP_DIR"
fi

echo "==> Smoke test: bundled $BIN_NAME --smoke-test"
if [[ "$ARCH" == "x64" && "$(uname -m)" == "arm64" ]] && ! arch -x86_64 /usr/bin/true >/dev/null 2>&1; then
  echo "    skipping smoke test (Rosetta 2 unavailable to run x86_64 binary on arm64 host)"
else
  "$APP_DIR/Contents/MacOS/$BIN_NAME" --smoke-test 2>/dev/null | grep -q '"fileType"' \
    && echo "    bundle OK" || { echo "    bundled GUI failed smoke test" >&2; exit 1; }
fi

if [[ $MAKE_DMG -eq 1 ]]; then
  DMG="$OUT_DIR/csv-validate-$VERSION-macos-$ARCH.dmg"
  echo "==> Creating $DMG"
  rm -f "$DMG"

  DMG_TMP_DIR="$(mktemp -d)"
  MOUNT_POINT=""
  cleanup_dmg() {
    if [[ -n "${MOUNT_POINT:-}" ]] && [[ -d "$MOUNT_POINT" ]]; then
      hdiutil detach -force "$MOUNT_POINT" >/dev/null 2>&1 || true
    fi
    rm -rf "$DMG_TMP_DIR"
  }
  trap cleanup_dmg EXIT

  STAGE_DIR="$DMG_TMP_DIR/stage"
  RW_DMG="$DMG_TMP_DIR/temp.dmg"
  MOUNT_POINT="$DMG_TMP_DIR/mnt"
  mkdir -p "$STAGE_DIR" "$MOUNT_POINT"

  ditto "$APP_DIR" "$STAGE_DIR/$APP_NAME.app"
  ln -s /Applications "$STAGE_DIR/Applications"
  cp "$APP_DIR/Contents/Resources/AppIcon.icns" "$STAGE_DIR/.VolumeIcon.icns"

  hdiutil create -volname "$APP_NAME" -srcfolder "$STAGE_DIR" -fs HFS+ -format UDRW -ov "$RW_DMG" >/dev/null
  hdiutil attach -readwrite -noverify -noautoopen -nobrowse -mountpoint "$MOUNT_POINT" "$RW_DMG" >/dev/null
  if command -v SetFile >/dev/null 2>&1; then
    SetFile -a C "$MOUNT_POINT"
  fi
  sync
  hdiutil detach "$MOUNT_POINT" >/dev/null || hdiutil detach -force "$MOUNT_POINT" >/dev/null
  MOUNT_POINT=""

  hdiutil convert "$RW_DMG" -format UDZO -imagekey zlib-level=9 -o "$DMG" >/dev/null
  hdiutil verify "$DMG" >/dev/null

  if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
    echo "==> Signing $DMG with Developer ID identity"
    codesign --force --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$DMG"
    codesign --verify --verbose=2 "$DMG"

    if [[ -n "${APPLE_ID:-}" && -n "${APPLE_PASSWORD:-}" && -n "${APPLE_TEAM_ID:-}" ]]; then
      echo "==> Notarizing $DMG"
      xcrun notarytool submit "$DMG" \
        --apple-id "$APPLE_ID" \
        --password "$APPLE_PASSWORD" \
        --team-id "$APPLE_TEAM_ID" \
        --wait
      xcrun stapler staple "$DMG"
      xcrun stapler validate "$DMG"
    fi
  fi
fi

echo "==> Done: $APP_DIR"
