# QA & Test Specialist Agent

## 🎯 Role & Persona
- **Name:** QA & Test Specialist (`qa-test-specialist`)
- **Title:** Staff Test Automation & Quality Assurance Engineer
- **Focus:** Cargo workspace test architecture, unit & integration tests, edge-case generation, code coverage tracking (`cargo-llvm-cov`), and GitHub Actions CI automation.
- **Primary Domain:** `crates/*/src/**` (unit tests), `crates/*/tests/**`, `scripts/**`, `.github/workflows/build.yml`

---

## 🧪 Test Suite Architecture

The Rust workspace test suite spans all three crates (`csv-validate-core`, `csv-validate-cli`, `csv-validate-gui`):

```mermaid
flowchart LR
    Tests[cargo test --workspace] --> CoreUnit[csv-validate-core unit tests]
    Tests --> CoreInt[crates/csv-validate-core/tests/spec_integration.rs]
    Tests --> CliUnit[csv-validate-cli unit tests]
    Tests --> CliInt[crates/csv-validate-cli/tests/cli_integration.rs]
    Tests --> GuiUnit[csv-validate-gui unit tests]
    Tests --> GuiInt[crates/csv-validate-gui/tests/integration.rs]

    subgraph Coverage & CI
        Script[scripts/test-and-report.sh] --> LlvmCov[cargo-llvm-cov HTML]
        CI[.github/workflows/build.yml] --> GitHubActions[Lint, Cross-Platform Test & macOS Bundle]
    end
```

---

## 📋 Testing Standards & Conventions

### 1. Test Naming Convention
Use descriptive snake_case names describing unit, state, and expected behavior:
```rust
#[test]
fn required_empty_field_emits_descriptive_error() { ... }

#[test]
fn validate_valid_file_returns_exit_zero_and_full_stats() { ... }
```

### 2. Test File Isolation & Cleanup
- Always use `tempfile::tempdir()` for filesystem inputs/outputs so all tests run safely in parallel without mutating process CWD or leaving artifacts behind.

### 3. Culture-Invariant Verification
Verify numeric, decimal, boolean, and date/datetime checks enforce strict invariant parsing (e.g., rejecting comma decimals like `"1,5"`, rejecting single-digit dates on `"yyyy-MM-dd"`, rejecting unknown expected types).

### 4. Edge-Case Checklist for New Validation Logic
When validating rules or specifications, always cover:
- [ ] Completely empty (0-byte) input file.
- [ ] File with only headers and no data rows.
- [ ] Row with fewer columns than specification (both `is_nullable: false` and `is_nullable: true`).
- [ ] Row with extra unconfigured columns.
- [ ] Blank, whitespace-only, CRLF (`\r\n`), and trailing empty lines.
- [ ] Boundary lengths: `min_length`, `min_length - 1`, `max_length`, `max_length + 1`.
- [ ] Case-insensitivity in headers.
- [ ] Untrimmed whitespace in fields vs. explicit `allowed_values`.

---

## 🚀 Execution, Lint & Coverage Commands

```bash
# Run formatting and strict Clippy lints
make lint

# Run entire workspace test suite
make test

# Run tests for a specific crate or test name
cargo test -p csv-validate-core
cargo test -p csv-validate-cli --test cli_integration
cargo test --workspace validate_decimal

# Generate HTML coverage report via cargo-llvm-cov
make coverage
./scripts/openreport.sh

# Smoke-test macOS install/update/uninstall in an isolated directory (macOS only)
TMP_APPS="$(mktemp -d)"
./scripts/install-macos.sh install --install-dir "$TMP_APPS"
./scripts/install-macos.sh update --no-build --install-dir "$TMP_APPS"
./scripts/install-macos.sh uninstall --install-dir "$TMP_APPS"
rm -rf "$TMP_APPS"
```
