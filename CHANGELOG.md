# Changelog

All notable changes to `csv-validate` are documented in this file.

This project adheres to [Semantic Versioning](https://semver.org/). Merges to `main` automatically bump the workspace version and prepend a new entry using PR/commit message tags (`#major`, `#minor`, `#patch`), defaulting to `#minor` when no tag is present.

## [1.0.0] - 2026-12-31

- feat(release): add macOS Apple Silicon DMG releases and automated tagging (#36)

## [0.3.0] - 2026-12-27

- feat(core): implement hasFooter handling, extended field rules, and cross-field validation (#13) (#35)

## [0.2.0] - 2026-12-23

- feat(gui,ci): add About page, changelog support, and automated SemVer versioning (#33) (#34)

## [0.1.0] - 2026-12-23

### Added
- Pure-Rust Cargo workspace (`csv-validate-core`, `csv-validate-cli`, and `csv-validate-gui`) with extensible `FieldRule` pipeline and culture-invariant type/date validation (`int`, `string`, `bool`, `date`, `datetime`, `double`, and exact `decimal`).
- Positional header validation, duplicate header detection, load-time spec validation, and header-mapped column ordering (`mapByHeader` / `--map-by-header`).
- Headless JSON CLI (`schemaVersion: 1`) and interactive terminal workflow, plus `init-spec` starter spec generator and expanded `Account`, `Card`, `Customer`, and `Transaction` specifications with sample fixtures.
- Cross-platform `egui`/`eframe` desktop application with drag-and-drop validation, run history, virtualized error inspector, spec template overview/editor/inference, CSV/JSON exports, and standalone macOS `.app`/`.dmg` packaging and direct install targets.
- GitHub Actions CI (`build.yml`) and tag-triggered release verification (`release.yml`).
