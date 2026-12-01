---
name: cli-runner
description: >-
  Procedures for running, testing, and debugging the csv-validate CLI (interactive terminal mode and headless JSON mode), managing runtime configuration via appsettings.json or environment variables, and inspecting generated output files. Use this skill when launching the CLI app, testing prompts, or validating generated CSV/JSON outputs.
---

# CLI Runner Skill

This skill provides operational procedures for executing and testing the `csv-validate` CLI (`crates/csv-validate-cli`).

---

## 1. Launching the CLI

### Interactive Terminal Mode
Run without headless flags from the repository root (or any directory):

```bash
make run
# Or directly:
cargo run -p csv-validate-cli
# With an explicit appsettings.json config:
cargo run -p csv-validate-cli -- --config path/to/appsettings.json
```

### Headless JSON Mode
Emit `schemaVersion: 1` JSON payloads to `stdout` (or `--output <path>`), with exit codes `0` (valid), `1` (validation errors), or `2` (usage/runtime error):

```bash
cargo run -p csv-validate-cli -- --list-specs
cargo run -p csv-validate-cli -- --spec account --file files/account.csv
cargo run -p csv-validate-cli -- --spec account --file files/account.csv --output report.json
```

---

## 2. Configuration Settings (`appsettings.json` & Env Vars)

Interactive mode resolves `RunSettings` from `--config <path>`, `appsettings.json` (if present), and environment variables (`CSV_VALIDATE_INBOX_DIR`, `CSV_VALIDATE_OUTBOX_DIR`, `RunSettings__InboxPrefix`, `RunSettings__OutboxPrefix`):

```json
{
  "RunSettings": {
    "InboxPrefix": "files",
    "OutboxPrefix": "files/outputs",
    "StorageType": "File"
  }
}
```

- **`InboxPrefix`**: Directory where `{fileType}.csv` input files are discovered (defaults to `files`).
- **`OutboxPrefix`**: Directory where interactive export files (`{fileType}_results.csv` or `{input}.json`) are written (defaults to `files/outputs`).

---

## 3. Interactive Execution Walkthrough

1. **Specification Discovery:** `SpecificationSelector` discovers populated specs in `specifications/` (or `CSV_VALIDATE_SPEC_DIR`). `dialoguer::Select` prompts `Select file type`.
2. **File Discovery & Processing:** Finds matching `{fileType}.csv` files in the resolved inbox directory and runs `ValidatorService::process_file_with_config`.
3. **Export Prompt:** Prompts `Do you want to write the results to file?` and `Select file type to write` (`csv` or `json`):
   - `csv`: Skips line 1 when `header_line == true` and writes/appends `RecordResult`s to `{OutboxPrefix}/{fileType}_results.csv`.
   - `json`: Serializes all `LineResult` entries (including line 1) to `{OutboxPrefix}/{stem}.json`.
4. **Summary:** Prints `Summary of results: Total Records: ..., Valid Records: ..., Invalid Records: ...`.

---

## 4. Verifying Generated Output & Tests

```bash
# Run interactive & headless CLI unit + binary integration tests
cargo test -p csv-validate-cli
```
