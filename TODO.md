# TODO & Task List
Project backlog and completed milestones for `csv-validate`.

## Completed
- [x] Pure-Rust Cargo workspace migration (`csv-validate-core`, `csv-validate-cli`, `csv-validate-gui`) (#8)
- [x] Extensible `FieldRule` pipeline (`RequiredFieldRule`, `LengthFieldRule`, `AllowedValuesFieldRule`, `TypeFieldRule`)
- [x] Culture-invariant type checks including exact `decimal` (`rust_decimal`) and `.NET`-compatible custom date/datetime formats
- [x] Summary statistics (`ReportStats`, `Summary`) and headless JSON schema (`schemaVersion: 1`)
- [x] Interactive terminal mode (`dialoguer` / `console`) and headless CLI (`clap`) with JSON/CSV export
- [x] Cross-platform `egui` desktop client calling `csv-validate-core` in-process with drag-and-drop, error inspector, and standalone macOS `.app`/`.dmg` packaging
- [x] Differential parity verification and Release throughput benchmarks against the former `.NET` engine
- [x] Pure-Rust GitHub Actions CI matrix (`ubuntu-latest`, `macos-latest`, `windows-latest`)
- [x] Enforce positional header validation, duplicate header detection, load-time spec validation, and variable column order (`mapByHeader` / `--map-by-header`) (#12)
- [x] CI `cargo-llvm-cov` line-coverage gate, tag-triggered cross-platform GitHub Release workflow, unit test edge-case coverage, and retirement of legacy `feature.html` (#16)
- [x] Expanded `Card_Spec.json` & `Customer_Spec.json` with matching sample fixtures (`files/card.csv`, `files/customer.csv`) and `csv-validate init-spec` starter spec generator (#14)
- [x] Automated macOS direct install, atomic in-place update, and uninstall Makefile targets (`make install-macos`, `make update-macos`, `make uninstall-macos`) (#22)

## Features & Enhancements
- [ ] Add support for custom field validation rules (e.g., regex, numeric range bounds)
- [ ] Add streaming line reader (`BufReader`) optimization for multi-gigabyte files in `ValidatorService`
- [ ] Add configuration for default date/datetime formats in `appsettings.json` / TOML config
- [ ] Add structured logging configuration (`tracing` / `RUST_LOG`) and optional log file output

## Bugs (Resolved)
- [x] Empty file handling (`File is empty` line result)
- [x] Header missing/extra column checks and case-insensitive header matching
- [x] Unknown expected types return `false` in `TypeValidator`
- [x] Descriptive error formatting with field index, field name, value, and configured error message
- [x] Short rows flag missing columns even when `isNullable: true`
- [x] `Transaction_Spec.json` uses `"Visa"` instead of `"Vasa"` for `CardType`
