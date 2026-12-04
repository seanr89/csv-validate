//! In-process native Rust validation engine adapter for the `egui` desktop GUI.
//!
//! Calls [`csv_validate_core`] directly on a worker thread, eliminating external
//! sidecar process discovery, runtime dependencies, and JSON IPC overhead.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context as _, Result, bail};
use csv_validate_core::{
    CURRENT_SCHEMA_VERSION, SPEC_DIR_ENV, SpecDescriptor, SpecListReport, SpecificationSelector,
    ValidationOptions, ValidationProgress, ValidationReport, ValidatorService,
    resolve_specifications_directory,
};

/// In-process validation engine backed by [`csv_validate_core`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Engine {
    spec_dir: PathBuf,
}

impl Engine {
    /// Discover the specifications directory (`CSV_VALIDATE_SPEC_DIR`, bundle resources,
    /// executable directory, CWD, or parent repository paths) and construct the engine.
    pub fn discover() -> Result<Self> {
        let spec_dir = resolve_specifications_directory(None);
        if !spec_dir.is_dir() {
            bail!(
                "Specifications directory not found at '{}' (set {SPEC_DIR_ENV} to override).",
                spec_dir.display()
            );
        }
        Ok(Self { spec_dir })
    }

    /// Construct an engine pointing at an explicit specifications directory.
    pub fn from_spec_dir(spec_dir: impl Into<PathBuf>) -> Result<Self> {
        let spec_dir = spec_dir.into();
        if !spec_dir.is_dir() {
            bail!(
                "Specifications directory does not exist: {}",
                spec_dir.display()
            );
        }
        Ok(Self { spec_dir })
    }

    /// Resolved specifications directory.
    pub fn spec_dir(&self) -> &Path {
        &self.spec_dir
    }

    /// Human-readable description of the native engine and specifications directory.
    pub fn describe(&self) -> String {
        format!(
            "Native Rust engine (in-process) · specs: {}",
            self.spec_dir.display()
        )
    }

    /// Load and list all populated specifications in-process.
    pub fn list_specs(&self) -> Result<SpecListReport> {
        let selector = SpecificationSelector::from_directory(&self.spec_dir);
        let mut specs: Vec<SpecDescriptor> = selector
            .get_available_file_types()
            .into_iter()
            .filter_map(|ft| selector.get_file_config(&ft))
            .map(|cfg| {
                let mut columns = cfg.validation_configs.clone();
                columns.sort_by_key(|c| c.index);
                SpecDescriptor {
                    file_type: cfg.file_type.clone(),
                    delimiter: cfg.delimiter.clone(),
                    header_line: cfg.header_line,
                    quoting: cfg.quoting,
                    map_by_header: cfg.map_by_header,
                    columns,
                }
            })
            .collect();

        specs.sort_by(|a, b| {
            a.file_type
                .to_lowercase()
                .cmp(&b.file_type.to_lowercase())
                .then_with(|| a.file_type.cmp(&b.file_type))
        });

        Ok(SpecListReport {
            schema_version: CURRENT_SCHEMA_VERSION,
            spec_directory: Some(self.spec_dir.display().to_string()),
            specs,
        })
    }

    /// Validate `file` against `spec` in-process, returning the structured [`ValidationReport`].
    pub fn validate(&self, spec: &str, file: &Path) -> Result<ValidationReport> {
        let cancel = AtomicBool::new(false);
        self.validate_with_progress(spec, file, &ValidationOptions::default(), &cancel, |_| {})
    }

    /// Validate `file` against `spec` in-process with options, cooperative cancellation,
    /// and an incremental progress callback.
    pub fn validate_with_progress(
        &self,
        spec: &str,
        file: &Path,
        options: &ValidationOptions,
        cancel: &AtomicBool,
        mut on_progress: impl FnMut(ValidationProgress),
    ) -> Result<ValidationReport> {
        if !file.is_file() {
            bail!("File not found: {}", file.display());
        }

        let selector = SpecificationSelector::from_directory(&self.spec_dir);
        let Some(config) = selector.get_file_config(spec) else {
            let available = selector.get_available_file_types().join(", ");
            bail!("Unknown specification '{spec}'. Available: {available}");
        };

        if config.validation_configs.is_empty() {
            bail!("Specification '{spec}' has no column definitions.");
        }

        ValidatorService::new()
            .validate_file_report_with_options(
                file,
                config,
                options,
                Some(cancel),
                Some(&mut on_progress),
            )
            .with_context(|| format!("Unable to validate '{}'", file.display()))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn create_temp_specs_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("Account_Spec.json"),
            r#"{
                "fileType": "account",
                "delimiter": "|",
                "headerLine": true,
                "validationConfigs": [
                    { "name": "AccountId", "type": "string", "index": 0, "isNullable": false },
                    { "name": "Balance", "type": "decimal", "index": 1, "isNullable": false }
                ]
            }"#,
        )
        .unwrap();
        dir
    }

    #[test]
    fn from_spec_dir_rejects_missing_directory() {
        let err = Engine::from_spec_dir("/definitely/not/a/spec/dir").unwrap_err();
        assert!(err.to_string().contains("does not exist"));
    }

    #[test]
    fn list_specs_and_validate_in_process() {
        let specs = create_temp_specs_dir();
        let engine = Engine::from_spec_dir(specs.path()).unwrap();
        assert!(engine.describe().contains("Native Rust engine"));

        let list = engine.list_specs().unwrap();
        assert_eq!(list.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(list.specs.len(), 1);
        assert_eq!(list.specs[0].file_type, "account");

        let csv_path = specs.path().join("sample.csv");
        fs::write(
            &csv_path,
            "AccountId|Balance\nacc-1|125.50\nacc-2|not_a_decimal\n",
        )
        .unwrap();

        let report = engine.validate("account", &csv_path).unwrap();
        assert!(report.success);
        let stats = report.stats.unwrap();
        assert_eq!(stats.data_lines, 2);
        assert_eq!(stats.invalid_lines, 1);
        assert_eq!(stats.errors_by_field.get("Balance"), Some(&1));
    }

    #[test]
    fn validate_rejects_missing_file_and_unknown_spec() {
        let specs = create_temp_specs_dir();
        let engine = Engine::from_spec_dir(specs.path()).unwrap();

        let missing_err = engine
            .validate("account", &specs.path().join("missing.csv"))
            .unwrap_err();
        assert!(missing_err.to_string().contains("File not found"));

        let csv_path = specs.path().join("ok.csv");
        fs::write(&csv_path, "AccountId|Balance\na|1.0\n").unwrap();
        let spec_err = engine.validate("nope", &csv_path).unwrap_err();
        assert!(
            spec_err
                .to_string()
                .contains("Unknown specification 'nope'")
        );
    }

    #[test]
    fn validate_with_progress_reports_and_supports_cancellation() {
        let specs = create_temp_specs_dir();
        let engine = Engine::from_spec_dir(specs.path()).unwrap();

        let csv_path = specs.path().join("bulk.csv");
        let mut body = String::from("AccountId|Balance\n");
        for i in 0..100 {
            body.push_str(&format!("acc-{i}|10.00\n"));
        }
        fs::write(&csv_path, body).unwrap();

        let cancel = AtomicBool::new(false);
        let mut updates = 0usize;
        let report = engine
            .validate_with_progress(
                "account",
                &csv_path,
                &ValidationOptions::default(),
                &cancel,
                |p| {
                    updates += 1;
                    if p.lines_processed >= 10 {
                        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                },
            )
            .unwrap();

        assert!(updates >= 10);
        let stats = report.stats.unwrap();
        assert!(stats.truncated);
        assert!(stats.data_lines < 100);
    }
}
