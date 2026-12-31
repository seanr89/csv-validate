# GEMINI.md

This file provides system instructions, architectural context, and development guidelines for Gemini and AI pair programmers working in the `csv-validate` repository.

---

## 🎯 Project Overview & Purpose

`csv-validate` is a pure-Rust Cargo workspace (Rust 2024 edition) designed to validate delimited files (CSV, TSV, pipe-delimited) against declarative JSON specifications. It verifies header integrity, column counts, nullable vs. required rules, string length bounds, allowed enum values, and culture-invariant data types across a core library, headless/interactive CLI, and native `egui` desktop application.

### Key Technologies
- **Workspace & Language:** Rust (Edition 2024), Cargo workspace (`crates/csv-validate-core`, `crates/csv-validate-cli`, `crates/csv-validate-gui`)
- **Serialization & Types:** `serde`, `serde_json`, `csv`, `chrono`, `rust_decimal`, `indexmap`, `thiserror`, `anyhow`
- **CLI & Terminal UI:** `clap` (derive), `dialoguer`, `console`
- **Desktop GUI:** `eframe` / `egui`, `rfd`
- **Testing & Coverage:** `cargo test --workspace`, `tempfile`, `cargo-llvm-cov`

---

## ⚙️ Environment & Tooling

Ensure Rust (`cargo`, `rustc`, `clippy`, `rustfmt`) is installed and available on `PATH` (typically `$HOME/.cargo/bin`).

### Primary Commands

| Command | Action | Description |
| :--- | :--- | :--- |
| `make build` | Build | Compiles all crates in the Cargo workspace (`cargo build --workspace`) |
| `make release` | Release | Builds optimized Release binaries (`cargo build --workspace --release`) |
| `make run` | Run CLI | Launches the interactive / headless `csv-validate` CLI |
| `make run-gui` | Run GUI | Launches the native `egui` desktop app (`csv-validate-gui`) |
| `make test` | Test | Runs all unit and integration tests (`cargo test --workspace`) |
| `make lint` | Lint | Checks `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` |
| `make bundle-macos` | Package | Packages `dist/CSV Validate.app` with embedded `specifications/` and runs `--smoke-test` |
| `make bundle-macos-dmg` | Package DMG | Packages `dist/CSV Validate.app` and creates a verified `.dmg` installer |
| `make install-macos` | Install | Builds and installs `CSV Validate.app` into `$(INSTALL_DIR)` (defaults to `~/Applications`) |
| `make update-macos` | Update | Quits any running app, rebuilds, and atomically updates `CSV Validate.app` (auto-detects `~/Applications` then `/Applications`) |
| `make uninstall-macos` | Uninstall | Quits any running app and removes `CSV Validate.app` (auto-detects `~/Applications` then `/Applications`) |
| `make coverage` | Coverage | Generates HTML coverage report in `target/llvm-cov/html` via `cargo-llvm-cov` |

> **macOS Direct Install Overrides:** Defaults to `~/Applications` on fresh installs (no `sudo` required) and auto-detects `~/Applications` then `/Applications` on `update-macos` / `uninstall-macos`. Override with `INSTALL_DIR=/Applications`, `MACOS_ARCH=universal`, or `LAUNCH=1` / `RELAUNCH=1`. `scripts/install-macos.sh` handles permission checks, graceful `osascript` quit (`TERM`/`KILL` fallback), atomic `ditto` staging/rollback, LaunchServices refresh, and post-install `--smoke-test` verification.

### Targeted Test Execution

```bash
# Run tests for a single crate
cargo test -p csv-validate-core
cargo test -p csv-validate-cli
cargo test -p csv-validate-gui

# Run tests matching a filter
cargo test --workspace header_validator
```

---

## 🏗️ Architecture & Component Map

```mermaid
flowchart TD
    Core[csv-validate-core: Library Crate] --> Selector[SpecificationSelector]
    Core --> Service[ValidatorService]
    Core --> Writer[FileWriter]
    Selector --> Specs[specifications/*.json]

    Service --> HeaderVal[HeaderValidator]
    Service --> Pipeline[FieldRule Pipeline]

    subgraph Rule Pipeline
        Pipeline --> Required[RequiredFieldRule]
        Pipeline --> Length[LengthFieldRule]
        Pipeline --> Allowed[AllowedValuesFieldRule]
        Pipeline --> TypeRule[TypeFieldRule]
        TypeRule --> TypeVal[TypeValidator & date_format]
    end

    Service --> Models[Models: LineResult, RecordResult, Summary, ValidationReport]
    CLI[crates/csv-validate-cli: Headless & Interactive CLI] --> Core
    GUI[crates/csv-validate-gui: egui Desktop App] --> Core
```

### Core Components

1. **Core Library (`crates/csv-validate-core`)**
   - `models.rs`: `FileConfig`, `ValidationConfig`, `LineResult`, `RecordResult`, `Summary`, `ReportStats`, `ValidationReport`, `SpecListReport`, `SpecDescriptor` (`CURRENT_SCHEMA_VERSION = 1`).
   - `selector.rs`: Discovers and validates `*.json` specifications in `specifications/` (with `CSV_VALIDATE_SPEC_DIR` and bundle resource resolution); excludes 0-column specs from `get_available_file_types()`.
   - `header_validator.rs`: Case-insensitive header name matching and missing/extra column checks (`scan_for_null_or_extra_columns`).
   - `rules.rs`: `FieldRule` trait (`FieldRuleResult`), `RequiredFieldRule`, `LengthFieldRule`, `AllowedValuesFieldRule`, `TypeFieldRule`, and `RuleMessageFormatter`.
   - `type_validator.rs` & `date_format.rs`: Culture-invariant validation for `int`, `string`, `bool`, `date`, `datetime`, `double`, and exact `decimal` (`rust_decimal`), with a strict `.NET`-compatible date/time format token parser.
   - `service.rs`: `ValidatorService::process_file_with_config` and `validate_file_report`.
   - `writer.rs`: `FileWriter` for CSV create/append (`LineCount|FieldIndex|FieldName|Key|Valid|ErrorMessage`) and 4-space indented JSON export.

2. **CLI (`crates/csv-validate-cli`)**
   - `headless.rs`: `--list-specs`, `--spec <fileType> --file <path>`, `--spec-dir <dir>`, `--output <path>`, `--help-headless`, and `clap`-generated `--help`/`--version`. Reserves `stdout` for JSON and emits diagnostics to `stderr` with exit codes `0` (valid), `1` (validation errors), and `2` (usage/runtime errors).
   - `interactive.rs` & `settings.rs`: Interactive terminal workflow using `dialoguer` and `console`, reading optional `appsettings.json` (`RunSettings`) and environment variable overrides (`CSV_VALIDATE_INBOX_DIR`, `CSV_VALIDATE_OUTBOX_DIR`).

3. **Desktop GUI (`crates/csv-validate-gui`)**
   - `engine.rs`: In-process engine adapter calling `csv_validate_core` directly on a background worker thread.
   - `app.rs`, `inspector.rs`, `export.rs`, `main.rs`: `egui`/`eframe` drag-and-drop workflow, summary dashboard, virtualized error inspector, CSV/JSON exports, and `--smoke-test` entrypoint for macOS bundle verification.

4. **Specifications (`specifications/*.json`)**
   - Deserialized into `FileConfig` (`fileType`, `delimiter`, `headerLine`, `validationConfigs`). Supports both camelCase and PascalCase field keys.

---

## ⚠️ Gotchas & Non-Negotiable Directives

1. **Path Resolution & Symlinks:**
   - `resolve_specifications_directory` uses `std::path::absolute` (not `fs::canonicalize`) so symlinked paths (e.g., `/var/folders` on macOS) are preserved cleanly.
   - Inside macOS `.app` bundles, specifications live at `Contents/Resources/specifications/`.
2. **CSV vs. JSON Header Results:**
   - In CLI CSV export, line 1 (the header result) is skipped when `headerLine == true` before flattening `record_results`.
   - JSON export (`FileWriter::write_to_json` and headless `ValidationReport`) includes the full `lines` collection including the header validation entry.
3. **Short Rows vs. Nullable Columns:**
   - If a delimited row has fewer fields than configured columns, missing columns produce invalid `RecordResult` entries **even if `isNullable: true`**. Nullability applies only when the column delimiter exists and the value is `""`.
4. **Extra Columns:**
   - Rows with more fields than configured in `validationConfigs` yield a line-level failure (`Field index {i} not found in validation configs`).
5. **Surgical Changes & Comment Integrity:**
   - Preserve existing doc comments and test coverage; verify all changes with `make lint` and `make test` before concluding any task.

---

## 🤖 Agent Framework & Specialized Personas

- [**`AGENTS.md`**](file:///Users/seanrafferty/Documents/development/repos/csv-validate/AGENTS.md): Master agent registry and collaboration protocol.
- [**`.agents/agents/rust-validator-specialist/agent.md`**](file:///Users/seanrafferty/Documents/development/repos/csv-validate/.agents/agents/rust-validator-specialist/agent.md): Rust workspace, engine & GUI specialist.
- [**`.agents/agents/spec-schema-specialist/agent.md`**](file:///Users/seanrafferty/Documents/development/repos/csv-validate/.agents/agents/spec-schema-specialist/agent.md): Specification & CSV schema specialist.
- [**`.agents/agents/qa-test-specialist/agent.md`**](file:///Users/seanrafferty/Documents/development/repos/csv-validate/.agents/agents/qa-test-specialist/agent.md): Rust testing, coverage & CI specialist.
- [**`.agents/agents/code-reviewer/agent.md`**](file:///Users/seanrafferty/Documents/development/repos/csv-validate/.agents/agents/code-reviewer/agent.md): Quality gatekeeper & PR auditor.

---

## 🛠️ Progressive-Disclosure Skills (`.agents/skills/`)

- `run-and-test`: Building, linting, running workspace tests, and inspecting `cargo-llvm-cov` coverage reports.
- `spec-authoring`: Creating, registering, and testing JSON file specifications in `specifications/`.
- `field-rule-creation`: Implementing and testing new `FieldRule` implementations in `crates/csv-validate-core`.
- `cli-runner`: Running interactive/headless CLI modes and verifying generated output files.
