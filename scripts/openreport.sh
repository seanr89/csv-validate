#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
REPORT="$REPO_ROOT/target/llvm-cov/html/index.html"

if [[ ! -f "$REPORT" ]]; then
  echo "Coverage report not found at $REPORT. Run ./scripts/test-and-report.sh first." >&2
  exit 1
fi

if command -v open >/dev/null 2>&1; then
  open "$REPORT"
elif command -v xdg-open >/dev/null 2>&1; then
  xdg-open "$REPORT"
else
  echo "Coverage report available at: $REPORT"
fi
