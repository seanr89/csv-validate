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

## Download & Install (macOS Release DMG)

Pre-built **Apple Silicon (`aarch64` / M1–M4) macOS `.dmg`** installers are produced by the [Release](.github/workflows/release.yml) GitHub Actions workflow:

- **From GitHub Releases (recommended):** Open the latest release on the repository's **Releases** page and download `csv-validate-<version>-macos-arm64.dmg` (and optionally its `.sha256` checksum).
- **From GitHub Actions artifacts (manual / pre-release builds):** Run **Release** via `workflow_dispatch` and download the `csv-validate-macOS-arm64-DMG` workflow artifact.

> **Note:** CI builds and publishes Apple Silicon (`aarch64-apple-darwin`) `.dmg` installers only.

### Installing or Updating on Another Mac

1. Download `csv-validate-<version>-macos-arm64.dmg` (and optionally verify it):
   ```bash
   shasum -a 256 -c csv-validate-*.dmg.sha256
   ```
2. Open the `.dmg` and drag **CSV Validate.app** into **Applications** (choose **Replace** when updating an existing installation).
3. **Unsigned build note:** Until Apple code-signing and notarization secrets are configured in the repository, macOS Gatekeeper may block the first launch. Right-click **CSV Validate.app** → **Open**, or clear the quarantine attribute:
   ```bash
   xattr -cr "/Applications/CSV Validate.app"
   ```

> **Maintainer note (code signing & notarization):** `.github/workflows/release.yml` automatically uses the following optional GitHub Actions secrets when present and falls back to ad-hoc signed builds when omitted: `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD`, and `APPLE_TEAM_ID`.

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

### 4. Standalone macOS Bundle & Local Installation (`.app` / `.dmg`)
Packages a self-contained Apple Silicon, Intel, or universal `.app` bundle embedding `specifications/*.json` and `AppIcon.icns` (generated from `assets/icon-1024.png` via `scripts/generate-icons.sh`) inside `Contents/Resources/` with ad-hoc signing (or Developer ID signing/notarization when `APPLE_SIGNING_IDENTITY` and notarization env vars are set) and zero external runtime dependencies. Passing `--dmg` builds a verified `.dmg` installer containing `CSV Validate.app`, a custom volume icon, and an `/Applications` drag-to-install link:
```bash
make bundle-macos
# Or build the .app + .dmg installer:
make bundle-macos-dmg
# Or build an Apple Silicon / universal .app + .dmg:
./scripts/bundle-macos.sh --arch arm64 --dmg
./scripts/bundle-macos.sh --arch universal --dmg
# Generated at dist/CSV Validate.app (and dist/csv-validate-<version>-macos-<arch>.dmg)
```

Or install, atomically update, and uninstall `CSV Validate.app` directly from the terminal (no DMG mounting or Finder drag-and-drop required):
```bash
# Build and install directly into ~/Applications (no sudo required; or pass INSTALL_DIR=/Applications)
make install-macos

# Quit any running instance, rebuild, and atomically replace an existing install
# (auto-detects ~/Applications then /Applications unless INSTALL_DIR is specified)
make update-macos

# Install a universal build and launch immediately (LAUNCH=1 or RELAUNCH=1)
make install-macos MACOS_ARCH=universal LAUNCH=1
make update-macos RELAUNCH=1

# Remove the installed app (auto-detects ~/Applications then /Applications unless INSTALL_DIR is specified)
make uninstall-macos
```
`scripts/install-macos.sh` defaults to `~/Applications` on fresh installs, auto-detects existing installs in `~/Applications` then `/Applications` on `update`/`uninstall`, checks write permissions upfront (guiding toward `sudo make ... INSTALL_DIR=/Applications` or `INSTALL_DIR="$HOME/Applications"`), gracefully quits any running instance of the target bundle, performs an atomic `ditto` swap with automatic rollback on failure, clears quarantine attributes, verifies the code signature and `--smoke-test`, and refreshes LaunchServices so Spotlight and the Dock pick up updated metadata and icons.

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
4. Automatically chain into `.github/workflows/release.yml` via `workflow_call` to run verification checks, build the Apple Silicon `.dmg` + `.sha256`, upload the workflow artifact (`csv-validate-macOS-arm64-DMG`), and publish the GitHub Release.

Control the bump level by including a hashtag in the PR/commit message (case-insensitive; precedence `#major` > `#minor` > `#patch`):

| Tag | Bump | Example (`0.1.0` →) |
| :--- | :--- | :--- |
| `#major` | Major | `1.0.0` |
| `#minor` *(default)* | Minor | `0.2.0` |
| `#patch` | Patch | `0.1.1` |

When no tag is present, merges default to a **`minor`** bump.

You can also trigger either workflow manually via `workflow_dispatch`:
- **Auto Version & Changelog (`version.yml`):** Override the bump level with `bump` (`auto`, `patch`, `minor`, `major`) or specify an explicit `version` (e.g. `1.2.0`).
- **Release (`release.yml`):** Specify a `tag_ref` (e.g. `v0.4.0`) and toggle `publish_release` (off by default to build and upload the `.dmg` artifact only).
