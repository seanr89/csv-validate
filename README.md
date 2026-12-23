# csv-validate

High-performance, pure-Rust tooling to validate delimited files (CSV, TSV, pipe-delimited) against declarative JSON specifications.

## Status Badges (Actions)
[![Build & Test](https://github.com/seanr89/csv-validate/actions/workflows/build.yml/badge.svg)](https://github.com/seanr89/csv-validate/actions/workflows/build.yml)

---

## About
`csv-validate` is a 100% native Rust Cargo workspace (`csv-validate-core`, `csv-validate-cli`, and `csv-validate-gui`) that validates delimited files against JSON specifications (`specifications/*.json`). It verifies header integrity, column counts, nullable vs. required constraints, length bounds, allowed enum values, and culture-invariant data types (`int`, `string`, `bool`, `date`, `datetime`, `double`, and exact `decimal`).

---

## Workspace Crates

| Crate | Purpose |
| :--- | :--- |
| `crates/csv-validate-core` | Pure-Rust validation engine, `.NET`-compatible date/time format parser, extensible `FieldRule` pipeline, specification loader, report models, and CSV/JSON writers |
| `crates/csv-validate-cli` | CLI binary (`csv-validate`) supporting both headless JSON reporting and an interactive terminal workflow |
| `crates/csv-validate-gui` | Cross-platform desktop `egui`/`eframe` GUI (`csv-validate-gui`) calling `csv-validate-core` directly in-process |

---

## Build and Run Instructions

### 1. Interactive Terminal CLI
```bash
make run
# Or directly:
cargo run -p csv-validate-cli
```

### 2. Headless CLI Engine
Run non-interactively to emit `schemaVersion: 1` JSON payloads to `stdout` (or `--output`):
```bash
# List available specifications
cargo run -p csv-validate-cli -- --list-specs

# Validate a file and emit JSON to stdout
cargo run -p csv-validate-cli -- --spec account --file files/account.csv

# Output to a specific JSON file
cargo run -p csv-validate-cli -- --spec account --file files/account.csv --output report.json
```
Exit codes: `0` = all lines valid, `1` = validation errors found, `2` = usage or runtime error.

### 3. Desktop Frontend Client (`egui` / `eframe`)
Native cross-platform GUI with drag-and-drop, specification picker, summary dashboard, interactive error inspector, and CSV/JSON exports:
```bash
make run-gui
# Or directly:
cargo run -p csv-validate-gui
```

### 4. Standalone macOS Bundle (`.app` / `.dmg`)
Packages a self-contained universal or host-architecture `.app` bundle embedding `specifications/*.json` and `AppIcon.icns` (generated from `assets/icon-1024.png` via `scripts/generate-icons.sh`) inside `Contents/Resources/` with ad-hoc signing and zero external runtime dependencies. Passing `--dmg` builds a verified `.dmg` installer containing `CSV Validate.app`, a custom volume icon, and an `/Applications` drag-to-install link:
```bash
make bundle-macos
# Or build the .app + .dmg installer:
make bundle-macos-dmg
# Or build a universal .app + .dmg:
./scripts/bundle-macos.sh --arch universal --dmg
# Generated at dist/CSV Validate.app (and dist/csv-validate-<version>-macos-<arch>.dmg)
```

Or install, atomically update, and uninstall `/Applications/CSV Validate.app` directly from the terminal (no DMG mounting or Finder drag-and-drop required):
```bash
# Build and install directly into /Applications (or pass INSTALL_DIR="$HOME/Applications" without sudo)
make install-macos

# Quit any running instance, rebuild, and atomically replace the installed app
make update-macos

# Install a universal build and launch immediately
make install-macos MACOS_ARCH=universal LAUNCH=1

# Remove the installed app
make uninstall-macos
```
`scripts/install-macos.sh` checks write permissions upfront (guiding toward `sudo` or `INSTALL_DIR="$HOME/Applications"`), gracefully quits any running instance of the target bundle, performs an atomic `ditto` swap with automatic rollback on failure, clears quarantine attributes, verifies the ad-hoc code signature and `--smoke-test`, and refreshes LaunchServices so Spotlight and the Dock pick up updated metadata and icons.

---

## Testing, Linting & Coverage

```bash
# Build all crates
make build

# Run all unit and integration tests across the workspace
make test

# Check rustfmt and clippy (-D warnings)
make lint

# Collect HTML coverage via cargo-llvm-cov
make coverage
./scripts/openreport.sh
```

---

## Specifications
JSON specifications live in `specifications/`:
- `specifications/Account_Spec.json`
- `specifications/Card_Spec.json`
- `specifications/Customer_Spec.json`
- `specifications/Transaction_Spec.json`

Override the discovery directory via `--spec-dir <dir>` (CLI) or `CSV_VALIDATE_SPEC_DIR`.

---

## Versioning & Changelog

This repository uses [Semantic Versioning](https://semver.org/) tracked in `[workspace.package]` inside `Cargo.toml` and summarized in [`CHANGELOG.md`](CHANGELOG.md) (also viewable offline inside the desktop GUI under **About**, `⌘5`).

On every merge to `main`, `.github/workflows/version.yml` runs `scripts/bump_version.py` to:
1. Bump the workspace version in `Cargo.toml` and matching workspace entries in `Cargo.lock`.
2. Prepend a new dated release section to `CHANGELOG.md`.
3. Commit the update with `[skip ci]` and push an annotated `vX.Y.Z` tag.

Control the bump level by including a hashtag in the PR/commit message (case-insensitive; precedence `#major` > `#minor` > `#patch`):

| Tag | Bump | Example (`0.1.0` →) |
| :--- | :--- | :--- |
| `#major` | Major | `1.0.0` |
| `#minor` *(default)* | Minor | `0.2.0` |
| `#patch` | Patch | `0.1.1` |

When no tag is present, merges default to a **`minor`** bump.

> **Note:** Tags pushed using the default `GITHUB_TOKEN` do not automatically trigger `on: push: tags:` workflows (such as `.github/workflows/release.yml`). Trigger `release.yml` via `workflow_dispatch` or configure a PAT/GitHub App token if automatic tag-triggered runs are desired.
