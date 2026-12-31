# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

Prefer the `makefile` targets (pure-Rust Cargo workspace, Edition 2024):

- `make build` — compile all crates (`cargo build --workspace`)
- `make release` — compile optimized release binaries (`cargo build --workspace --release`)
- `make test` — run all unit and integration tests (`cargo test --workspace`)
- `make lint` — verify formatting (`cargo fmt --all -- --check`) and strict Clippy lints (`cargo clippy --workspace --all-targets -- -D warnings`)
- `make run` — launch the interactive terminal CLI (`cargo run -p csv-validate-cli`)
- `make run-gui` — launch the desktop `egui` GUI (`cargo run -p csv-validate-gui`)
- `make bundle-macos` — build and smoke-test `dist/CSV Validate.app` via `./scripts/bundle-macos.sh`
- `make bundle-macos-dmg` — build `dist/CSV Validate.app` and `.dmg` installer via `./scripts/bundle-macos.sh --dmg`
- `make install-macos` — build and install `CSV Validate.app` directly into `$(INSTALL_DIR)` (default `~/Applications`; override with `INSTALL_DIR=/Applications`, `MACOS_ARCH=universal`, `LAUNCH=1` / `RELAUNCH=1`) via `./scripts/install-macos.sh`
- `make update-macos` — gracefully quit any running instance, rebuild, atomically swap `CSV Validate.app` (auto-detects `~/Applications` then `/Applications` unless `INSTALL_DIR` is overridden), refresh LaunchServices, and verify via `--smoke-test`
- `make uninstall-macos` — quit any running instance and remove `CSV Validate.app` (auto-detects `~/Applications` then `/Applications` unless `INSTALL_DIR` is overridden)

Targeted test execution:

```bash
cargo test -p csv-validate-core
cargo test -p csv-validate-cli -- --nocapture
cargo test --workspace header_validator
```

Headless CLI mode:

```bash
cargo run -p csv-validate-cli -- --list-specs
cargo run -p csv-validate-cli -- --spec account --file files/account.csv
```

Coverage: `scripts/test-and-report.sh` runs `cargo llvm-cov --workspace --html --output-dir target/llvm-cov` (requires `cargo-llvm-cov` + `llvm-tools-preview`). `scripts/openreport.sh` opens the generated HTML report.

CI (`.github/workflows/build.yml`) runs `cargo fmt`/`clippy`, cross-platform `cargo test --workspace` + release builds (`ubuntu-latest`, `macos-latest`, `windows-latest` on pushes; `macos-latest` on PRs), `coverage` (`cargo-llvm-cov`), and `./scripts/bundle-macos.sh --dmg` plus isolated `./scripts/install-macos.sh` install/update/uninstall verification on pushes and PRs to `main`/`master`.

## Architecture

`csv-validate` is a 3-crate Cargo workspace validating delimited files against JSON specifications:

- **`crates/csv-validate-core`**: Core validation library (`models.rs`, `selector.rs`, `header_validator.rs`, `rules.rs`, `type_validator.rs`, `date_format.rs`, `service.rs`, `writer.rs`).
- **`crates/csv-validate-cli`**: Binary `csv-validate` supporting both headless JSON output (`--list-specs`, `--spec`/`--file`, exit codes `0`/`1`/`2`) and an interactive `dialoguer` terminal flow (`appsettings.json` / `RunSettings` env overrides).
- **`crates/csv-validate-gui`**: Desktop `egui`/`eframe` binary `csv-validate-gui` calling `csv-validate-core` directly in-process, with drag-and-drop, summary statistics, error inspector, CSV/JSON export, and `--smoke-test` bundle check.
- **`specifications/*.json`**: One JSON file per file type (`fileType`, `delimiter`, `headerLine`, `validationConfigs`). Adding a new specification file with non-empty `validationConfigs` enables automatic discovery in `SpecificationSelector`.

**Per-line validation (`crates/csv-validate-core/src/service.rs`)**: Each row is split by the spec delimiter (`split_fields`) and checked via the `FieldRule` pipeline (`RequiredFieldRule`, `LengthFieldRule`, `AllowedValuesFieldRule`, `TypeFieldRule`). Extra unconfigured columns fail the line; missing columns on short rows fail as `RecordResult`s even when `is_nullable: true`. When `header_line` is true, line 1 is validated by `HeaderValidator` and skipped from data rows.

**Type & date checks (`type_validator.rs`, `date_format.rs`)**: Supports `int`, `string`, `bool`, `date`, `datetime`, `double`, and exact `decimal` (`rust_decimal`). Date and datetime patterns support `.NET`-style custom format tokens (`yyyy-MM-dd`, `dd/MM/yyyy`, `yyyy-MM-ddTHH:mm:ss.fffzzz`, etc.) evaluated culture-invariantly.

## Gotchas

- `resolve_specifications_directory` uses `std::path::absolute` (not `fs::canonicalize`) to preserve symlinked paths and check `CSV_VALIDATE_SPEC_DIR`, executable/bundle `Resources/specifications`, CWD, and ancestor directories.
- Skipping the header line result happens only during CSV export when `header_line == true`; JSON outputs retain all line entries including line 1.
- `TODO.md` tracks remaining backlog items for the pure-Rust workspace.
