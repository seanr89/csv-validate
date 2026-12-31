#!/usr/bin/env bash
# Build, install, atomically update, or uninstall CSV Validate.app on macOS
# directly from the terminal without mounting a DMG or dragging in Finder.
#
# Usage:
#   scripts/install-macos.sh [install|update|uninstall] [--install-dir <dir>] [--arch arm64|x64|universal] [--no-build] [--launch]
#
# Defaults: action=install, --install-dir ~/Applications (or $INSTALL_DIR); update/uninstall auto-detect ~/Applications then /Applications unless overridden.
set -euo pipefail

export PATH="$PATH:$HOME/.cargo/bin"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

APP_NAME="CSV Validate"
BUNDLE_ID="com.seanr89.csv-validate"
BIN_NAME="csv-validate-gui"
LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"

ACTION="install"
INSTALL_DIR_EXPLICIT=0
if [[ -n "${INSTALL_DIR:-}" ]]; then
  INSTALL_DIR_EXPLICIT=1
else
  INSTALL_DIR="$HOME/Applications"
fi
ARCH=""
NO_BUILD=0
LAUNCH=0

usage() {
  sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'
}

if [[ $# -gt 0 ]]; then
  case "$1" in
    install|update|uninstall)
      ACTION="$1"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
  esac
fi

while [[ $# -gt 0 ]]; do
  case "$1" in
    --install-dir)
      [[ $# -ge 2 ]] || { echo "Missing value for --install-dir" >&2; exit 2; }
      INSTALL_DIR="$2"
      INSTALL_DIR_EXPLICIT=1
      shift 2
      ;;
    --arch)
      [[ $# -ge 2 ]] || { echo "Missing value for --arch" >&2; exit 2; }
      ARCH="$2"
      shift 2
      ;;
    --no-build)
      NO_BUILD=1
      shift
      ;;
    --launch)
      LAUNCH=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "This script must run on macOS." >&2
  exit 1
fi

if [[ ( "$ACTION" == "update" || "$ACTION" == "uninstall" ) && $INSTALL_DIR_EXPLICIT -eq 0 ]]; then
  if [[ -d "$HOME/Applications/$APP_NAME.app" ]]; then
    INSTALL_DIR="$HOME/Applications"
  elif [[ -d "/Applications/$APP_NAME.app" ]]; then
    INSTALL_DIR="/Applications"
  else
    INSTALL_DIR="$HOME/Applications"
  fi
fi

# Expand leading ~/ when passed unexpanded via Makefile or quoted argument.
if [[ "$INSTALL_DIR" == "~" ]]; then
  INSTALL_DIR="$HOME"
elif [[ "$INSTALL_DIR" == "~/"* ]]; then
  INSTALL_DIR="$HOME/${INSTALL_DIR#~/}"
fi
INSTALL_DIR="${INSTALL_DIR%/}"
INSTALL_DIR="${INSTALL_DIR:-/}"

TARGET_APP="$INSTALL_DIR/$APP_NAME.app"
SRC_APP="$REPO_ROOT/dist/$APP_NAME.app"

print_permission_guidance() {
  echo "Insufficient permissions to modify '$1'." >&2
  echo "Either re-run with elevated privileges or install into your user Applications folder:" >&2
  echo "  sudo make ${ACTION}-macos INSTALL_DIR=/Applications" >&2
  echo "  make ${ACTION}-macos INSTALL_DIR=\"\$HOME/Applications\"" >&2
}

ensure_writable() {
  if [[ ! -d "$INSTALL_DIR" ]]; then
    if ! mkdir -p "$INSTALL_DIR" 2>/dev/null; then
      print_permission_guidance "$INSTALL_DIR"
      exit 1
    fi
  fi

  if [[ ! -w "$INSTALL_DIR" ]]; then
    print_permission_guidance "$INSTALL_DIR"
    exit 1
  fi

  if [[ -e "$TARGET_APP" && ! -w "$TARGET_APP" ]]; then
    print_permission_guidance "$TARGET_APP"
    exit 1
  fi
}

read_bundle_version() {
  local plist="$1/Contents/Info.plist"
  if [[ -f "$plist" ]] && command -v /usr/libexec/PlistBuddy >/dev/null 2>&1; then
    /usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "$plist" 2>/dev/null || echo "unknown"
  else
    echo "unknown"
  fi
}

stop_running_app() {
  local exec_path="$TARGET_APP/Contents/MacOS/$BIN_NAME"
  if ! pgrep -f -- "$exec_path" >/dev/null 2>&1; then
    return 0
  fi

  echo "==> Stopping running $APP_NAME instance ($TARGET_APP)"
  if command -v osascript >/dev/null 2>&1; then
    osascript -e "tell application id \"$BUNDLE_ID\" to quit" >/dev/null 2>&1 || true
  fi

  local i
  for i in $(seq 1 20); do
    if ! pgrep -f -- "$exec_path" >/dev/null 2>&1; then
      return 0
    fi
    sleep 0.25
  done

  pkill -TERM -f -- "$exec_path" >/dev/null 2>&1 || true
  for i in $(seq 1 8); do
    if ! pgrep -f -- "$exec_path" >/dev/null 2>&1; then
      return 0
    fi
    sleep 0.25
  done

  pkill -KILL -f -- "$exec_path" >/dev/null 2>&1 || true
}

refresh_launch_services() {
  touch "$TARGET_APP" 2>/dev/null || true
  if [[ -x "$LSREGISTER" ]]; then
    "$LSREGISTER" -f "$TARGET_APP" >/dev/null 2>&1 || true
  fi
}

if [[ "$ACTION" == "uninstall" ]]; then
  if [[ ! -e "$TARGET_APP" ]]; then
    echo "Nothing to uninstall: '$TARGET_APP' not found."
    exit 0
  fi

  ensure_writable
  stop_running_app
  echo "==> Removing $TARGET_APP"
  rm -rf "$TARGET_APP"

  if [[ -x "$LSREGISTER" ]]; then
    "$LSREGISTER" -u "$TARGET_APP" >/dev/null 2>&1 || true
  fi

  echo "==> Uninstalled $APP_NAME from $INSTALL_DIR"
  exit 0
fi

# --- Install / Update --------------------------------------------------------
ensure_writable

if [[ $NO_BUILD -eq 0 ]]; then
  if [[ -n "$ARCH" ]]; then
    "$SCRIPT_DIR/bundle-macos.sh" --arch "$ARCH"
  else
    "$SCRIPT_DIR/bundle-macos.sh"
  fi
fi

if [[ ! -d "$SRC_APP" ]]; then
  echo "Built app bundle not found at '$SRC_APP'." >&2
  exit 1
fi

OLD_VERSION=""
if [[ -d "$TARGET_APP" ]]; then
  OLD_VERSION="$(read_bundle_version "$TARGET_APP")"
fi
NEW_VERSION="$(read_bundle_version "$SRC_APP")"

stop_running_app

STAGING_APP="$INSTALL_DIR/.$APP_NAME.app.staging.$$"
BACKUP_APP="$INSTALL_DIR/.$APP_NAME.app.backup.$$"
SWAPPED=0

cleanup() {
  rm -rf "$STAGING_APP"
  if [[ $SWAPPED -eq 0 && -d "$BACKUP_APP" && ! -e "$TARGET_APP" ]]; then
    mv "$BACKUP_APP" "$TARGET_APP" 2>/dev/null || true
  fi
}
trap cleanup EXIT

echo "==> Installing $APP_NAME ($NEW_VERSION) to $TARGET_APP"
ditto "$SRC_APP" "$STAGING_APP"

if [[ -e "$TARGET_APP" ]]; then
  mv "$TARGET_APP" "$BACKUP_APP"
fi

mv "$STAGING_APP" "$TARGET_APP"
SWAPPED=1
rm -rf "$BACKUP_APP"

if command -v xattr >/dev/null 2>&1; then
  xattr -dr com.apple.quarantine "$TARGET_APP" 2>/dev/null || true
fi

if command -v codesign >/dev/null 2>&1; then
  codesign --verify --deep --strict "$TARGET_APP"
fi

echo "==> Verifying installed $APP_NAME (--smoke-test)"
if [[ "$ARCH" == "x64" && "$(uname -m)" == "arm64" ]] && ! arch -x86_64 /usr/bin/true >/dev/null 2>&1; then
  echo "    skipping smoke test (Rosetta 2 unavailable to run x86_64 binary on arm64 host)"
else
  "$TARGET_APP/Contents/MacOS/$BIN_NAME" --smoke-test 2>/dev/null | grep -q '"fileType"' \
    && echo "    installed bundle OK" || { echo "    installed bundle failed smoke test" >&2; exit 1; }
fi

refresh_launch_services

if [[ -n "$OLD_VERSION" ]]; then
  echo "==> Updated $APP_NAME.app ($OLD_VERSION -> $NEW_VERSION) at $TARGET_APP"
else
  echo "==> Installed $APP_NAME.app ($NEW_VERSION) at $TARGET_APP"
fi

if [[ $LAUNCH -eq 1 ]]; then
  echo "==> Launching $APP_NAME"
  open "$TARGET_APP"
fi
