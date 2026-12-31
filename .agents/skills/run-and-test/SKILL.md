---
name: run-and-test
description: >-
  Procedures for compiling the Rust workspace, running unit and integration tests, running Clippy and rustfmt checks, generating code coverage reports via cargo-llvm-cov, and packaging, installing, updating, or uninstalling the macOS app bundle in csv-validate. Use this skill whenever building code, running tests, checking code coverage, investigating test failures, or managing the macOS .app bundle.
---

# Run and Test Skill

This skill provides step-by-step procedures for building, linting, testing, and measuring coverage in the `csv-validate` Rust workspace.

---

## 1. Environment & Tooling Prerequisites

Ensure the Rust toolchain (`cargo`, `rustc`, `clippy`, `rustfmt`) is on `PATH`:

```bash
rustc --version
cargo --version
```

---

## 2. Building & Linting the Workspace

### Incremental & Release Builds
```bash
make build
# Or optimized release binaries:
make release
```

### Formatting & Clippy Gate
```bash
make lint
# Runs:
#   cargo fmt --all -- --check
#   cargo clippy --workspace --all-targets -- -D warnings
```

---

## 3. Running Tests

### Run Full Workspace Test Suite
```bash
make test
# Or directly:
cargo test --workspace
```

### Run Tests for a Specific Crate or Filter
```bash
cargo test -p csv-validate-core
cargo test -p csv-validate-cli
cargo test -p csv-validate-gui

# Filter by test name substring
cargo test --workspace header_validator
```

---

## 4. Code Coverage Generation

To generate an HTML coverage report with `cargo-llvm-cov`:

```bash
make coverage
# View report:
./scripts/openreport.sh
```

If `cargo-llvm-cov` is not yet installed:
```bash
rustup component add llvm-tools-preview
cargo install cargo-llvm-cov
```

---

## 5. Packaging & Installing the macOS Bundle

```bash
# Build dist/CSV Validate.app (and optional .dmg installer)
make bundle-macos
make bundle-macos-dmg
./scripts/bundle-macos.sh --arch universal --dmg

# Install, atomically update, or uninstall directly (defaults to ~/Applications; update/uninstall auto-detect ~/Applications then /Applications)
make install-macos
make update-macos
make uninstall-macos

# Optional overrides:
make install-macos INSTALL_DIR=/Applications MACOS_ARCH=universal LAUNCH=1
make update-macos RELAUNCH=1

# Isolated lifecycle verification without modifying /Applications:
TMP_APPS="$(mktemp -d)"
./scripts/install-macos.sh install --no-build --install-dir "$TMP_APPS"
./scripts/install-macos.sh update --no-build --install-dir "$TMP_APPS"
./scripts/install-macos.sh uninstall --install-dir "$TMP_APPS"
rm -rf "$TMP_APPS"
```
