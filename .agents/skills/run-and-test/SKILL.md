---
name: run-and-test
description: >-
  Procedures for compiling the Rust workspace, running unit and integration tests, running Clippy and rustfmt checks, generating code coverage reports via cargo-llvm-cov, and packaging the macOS app bundle in csv-validate. Use this skill whenever building code, running tests, checking code coverage, or investigating test failures.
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

## 5. Packaging macOS Bundle

```bash
make bundle-macos
# Or build universal .app + .dmg:
./scripts/bundle-macos.sh --arch universal --dmg
```
