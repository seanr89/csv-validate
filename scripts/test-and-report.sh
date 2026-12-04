#!/usr/bin/env bash
set -euo pipefail

export PATH="$PATH:$HOME/.cargo/bin"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
OUT_DIR="$REPO_ROOT/target/llvm-cov"

if ! command -v cargo-llvm-cov >/dev/null 2>&1; then
  echo "cargo-llvm-cov is not installed." >&2
  echo "Install it with:" >&2
  echo "  rustup component add llvm-tools-preview" >&2
  echo "  cargo install cargo-llvm-cov" >&2
  exit 1
fi

rm -rf "$OUT_DIR"
mkdir -p "$OUT_DIR"
cargo llvm-cov --manifest-path "$REPO_ROOT/Cargo.toml" --workspace --no-report
cargo llvm-cov report --manifest-path "$REPO_ROOT/Cargo.toml" --lcov --output-path "$OUT_DIR/lcov.info"
cargo llvm-cov report --manifest-path "$REPO_ROOT/Cargo.toml" --html --output-dir "$OUT_DIR"
cargo llvm-cov report --manifest-path "$REPO_ROOT/Cargo.toml" --summary-only
echo "Code coverage HTML report generated at: $OUT_DIR/html/index.html"
echo "Code coverage LCOV report generated at: $OUT_DIR/lcov.info"
