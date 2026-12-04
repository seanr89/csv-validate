#!/usr/bin/env bash
# Generate macOS AppIcon.icns (and optionally the 256x256 runtime PNG) from the
# canonical 1024x1024 master PNG in assets/icon-1024.png using macOS sips & iconutil.
#
# Usage:
#   scripts/generate-icons.sh [--src <1024-png>] [--out <AppIcon.icns>] [--runtime-png [<path>]]
#
# Defaults:
#   --src defaults to assets/icon-1024.png
#   If neither --out nor --runtime-png is given, writes dist/AppIcon.icns.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

SRC_PNG="$REPO_ROOT/assets/icon-1024.png"
OUT_ICNS=""
RUNTIME_PNG=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --src)
      SRC_PNG="$2"
      shift 2
      ;;
    --out)
      OUT_ICNS="$2"
      shift 2
      ;;
    --runtime-png)
      if [[ $# -gt 1 && "$2" != --* ]]; then
        RUNTIME_PNG="$2"
        shift 2
      else
        RUNTIME_PNG="$REPO_ROOT/assets/icon-256.png"
        shift
      fi
      ;;
    -h|--help)
      sed -n '2,10p' "$0"
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

if [[ -z "$OUT_ICNS" && -z "$RUNTIME_PNG" ]]; then
  OUT_ICNS="$REPO_ROOT/dist/AppIcon.icns"
fi

if [[ ! -f "$SRC_PNG" ]]; then
  echo "Source icon PNG not found: $SRC_PNG" >&2
  exit 1
fi

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "This script requires macOS (sips and iconutil)." >&2
  exit 1
fi

for cmd in sips iconutil; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "Required macOS tool not found: $cmd" >&2
    exit 1
  fi
done

if [[ -n "$RUNTIME_PNG" ]]; then
  mkdir -p "$(dirname "$RUNTIME_PNG")"
  sips -z 256 256 "$SRC_PNG" --out "$RUNTIME_PNG" >/dev/null
fi

if [[ -n "$OUT_ICNS" ]]; then
  TMP_DIR="$(mktemp -d)"
  trap 'rm -rf "$TMP_DIR"' EXIT

  ICONSET_DIR="$TMP_DIR/AppIcon.iconset"
  mkdir -p "$ICONSET_DIR" "$(dirname "$OUT_ICNS")"

  sips -z 16 16     "$SRC_PNG" --out "$ICONSET_DIR/icon_16x16.png" >/dev/null
  sips -z 32 32     "$SRC_PNG" --out "$ICONSET_DIR/icon_16x16@2x.png" >/dev/null
  sips -z 32 32     "$SRC_PNG" --out "$ICONSET_DIR/icon_32x32.png" >/dev/null
  sips -z 64 64     "$SRC_PNG" --out "$ICONSET_DIR/icon_32x32@2x.png" >/dev/null
  sips -z 128 128   "$SRC_PNG" --out "$ICONSET_DIR/icon_128x128.png" >/dev/null
  sips -z 256 256   "$SRC_PNG" --out "$ICONSET_DIR/icon_128x128@2x.png" >/dev/null
  sips -z 256 256   "$SRC_PNG" --out "$ICONSET_DIR/icon_256x256.png" >/dev/null
  sips -z 512 512   "$SRC_PNG" --out "$ICONSET_DIR/icon_256x256@2x.png" >/dev/null
  sips -z 512 512   "$SRC_PNG" --out "$ICONSET_DIR/icon_512x512.png" >/dev/null
  cp "$SRC_PNG"                     "$ICONSET_DIR/icon_512x512@2x.png"

  iconutil -c icns "$ICONSET_DIR" -o "$OUT_ICNS"
fi
