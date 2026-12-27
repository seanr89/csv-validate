//! In-process native Rust validation engine adapter for the `egui` desktop GUI.
//!
//! Calls [`csv_validate_core`] directly on a worker thread, eliminating external
//! sidecar process discovery, runtime dependencies, and JSON IPC overhead.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context as _, Result, bail};
use csv_validate_core::{
    CURRENT_SCHEMA_VERSION, FileConfig, SPEC_DIR_ENV, SpecDescriptor, SpecInferOptions,
    SpecListReport, SpecificationSelector, TemplateEntry, ValidationOptions, ValidationProgress,
    ValidationReport, ValidatorService, format_inferred_spec_json, infer_spec_from_file,
    parse_and_validate_spec_json, resolve_specifications_directory,
};

/// Result of scanning a specifications directory, including all discovered templates
/// (valid, empty, and invalid) and non-fatal load diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSpecs {
    pub report: SpecListReport,
    pub templates: Vec<TemplateEntry>,
    pub load_errors: Vec<String>,
}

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
        Ok(self.list_specs_with_diagnostics()?.report)
    }

    /// Load and list all populated specifications along with all discovered template entries
    /// (valid, empty, and invalid) and any directory load errors.
    pub fn list_specs_with_diagnostics(&self) -> Result<LoadedSpecs> {
        let selector = SpecificationSelector::from_directory(&self.spec_dir);
        let load_errors = selector.load_errors().to_vec();
        let templates = selector.list_all_templates().to_vec();
        let mut specs: Vec<SpecDescriptor> = selector
            .get_available_file_types()
            .into_iter()
            .filter_map(|ft| selector.get_file_config(&ft))
            .map(|cfg| {
                SpecDescriptor::from_file_config(cfg, selector.source_path_for(&cfg.file_type))
            })
            .collect();

        specs.sort_by(|a, b| {
            a.file_type
                .to_lowercase()
                .cmp(&b.file_type.to_lowercase())
                .then_with(|| a.file_type.cmp(&b.file_type))
        });

        Ok(LoadedSpecs {
            report: SpecListReport {
                schema_version: CURRENT_SCHEMA_VERSION,
                spec_directory: Some(self.spec_dir.display().to_string()),
                specs,
            },
            templates,
            load_errors,
        })
    }

    /// Format a loaded specification as pretty-printed JSON for inspection or export.
    pub fn format_spec_json(&self, file_type: &str) -> Result<String> {
        let selector = SpecificationSelector::from_directory(&self.spec_dir);
        let Some(cfg) = selector.get_file_config(file_type) else {
            bail!("Unknown specification '{file_type}'.");
        };
        format_inferred_spec_json(cfg, Some("./spec.schema.json"))
            .context("Unable to serialize specification to JSON")
    }

    /// Format a discovered template's JSON representation, falling back to raw file content
    /// for invalid templates.
    pub fn format_template_json(&self, template: &TemplateEntry) -> Result<String> {
        if let Some(desc) = &template.descriptor {
            let selector = SpecificationSelector::from_directory(&self.spec_dir);
            if let Some(cfg) = selector.get_file_config(&desc.file_type) {
                return format_inferred_spec_json(cfg, Some("./spec.schema.json"))
                    .context("Unable to serialize specification to JSON");
            }
        }
        if let Some(raw) = &template.raw_content {
            return Ok(raw.clone());
        }
        bail!(
            "No JSON content available for template '{}'.",
            template.display_name
        )
    }

    /// Infer a starter specification from a sample delimited file and format its JSON.
    pub fn infer_spec(
        &self,
        file: &Path,
        options: &SpecInferOptions,
    ) -> Result<(FileConfig, String)> {
        if !file.is_file() {
            bail!("Sample file not found: {}", file.display());
        }
        let cfg = infer_spec_from_file(file, options)
            .with_context(|| format!("Unable to infer specification from '{}'", file.display()))?;
        let json = format_inferred_spec_json(&cfg, Some("./spec.schema.json"))
            .context("Unable to serialize inferred specification")?;
        Ok((cfg, json))
    }

    /// Default target path `<spec_dir>/<FileType>_Spec.json` for a specification.
    pub fn default_spec_path(&self, file_type: &str) -> PathBuf {
        self.spec_dir.join(spec_file_name(file_type))
    }

    /// Validate `json` with [`parse_and_validate_spec_json`] and write it to `path`.
    pub fn save_spec_json(path: &Path, json: &str) -> Result<()> {
        if let Err(errors) = parse_and_validate_spec_json(json) {
            bail!("Invalid specification:\n- {}", errors.join("\n- "));
        }
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)
                .with_context(|| format!("Unable to create directory '{}'", parent.display()))?;
        }
        fs::write(path, json).with_context(|| format!("Unable to write '{}'", path.display()))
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

/// Builds a safe `<FileType>_Spec.json` filename, stripping path separators and traversal segments.
pub fn spec_file_name(file_type: &str) -> String {
    let trimmed = file_type.trim();
    let sanitized: String = trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let clean = sanitized.trim_matches('_');
    let base = if clean.is_empty() { "Custom" } else { clean };
    let mut chars = base.chars();
    let cap = match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => "Custom".into(),
    };
    format!("{cap}_Spec.json")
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

    #[test]
    fn list_specs_with_diagnostics_surfaces_broken_specs() {
        let specs = create_temp_specs_dir();
        fs::write(
            specs.path().join("Empty_Spec.json"),
            r#"{"fileType":"empty","delimiter":",","headerLine":false,"validationConfigs":[]}"#,
        )
        .unwrap();
        fs::write(specs.path().join("Broken_Spec.json"), "{ bad json").unwrap();

        let engine = Engine::from_spec_dir(specs.path()).unwrap();
        let loaded = engine.list_specs_with_diagnostics().unwrap();
        assert_eq!(loaded.report.specs.len(), 1);
        assert_eq!(loaded.load_errors.len(), 1);
        assert!(loaded.load_errors[0].contains("Broken_Spec.json"));
        assert_eq!(loaded.templates.len(), 3);

        let broken = loaded
            .templates
            .iter()
            .find(|t| t.source_file == "Broken_Spec.json")
            .unwrap();
        assert_eq!(broken.status, csv_validate_core::TemplateStatus::Invalid);
        assert_eq!(engine.format_template_json(broken).unwrap(), "{ bad json");

        let valid = loaded.templates.iter().find(|t| t.id == "account").unwrap();
        assert_eq!(valid.status, csv_validate_core::TemplateStatus::Valid);
        assert!(
            engine
                .format_template_json(valid)
                .unwrap()
                .contains("\"fileType\": \"account\"")
        );

        let empty = loaded.templates.iter().find(|t| t.id == "empty").unwrap();
        assert_eq!(empty.status, csv_validate_core::TemplateStatus::Empty);
        assert!(
            engine
                .format_template_json(empty)
                .unwrap()
                .contains("\"fileType\": \"empty\"")
        );
    }

    #[test]
    fn format_infer_and_save_spec_json_work_end_to_end() {
        let specs = create_temp_specs_dir();
        let engine = Engine::from_spec_dir(specs.path()).unwrap();

        let json = engine.format_spec_json("account").unwrap();
        assert!(json.contains("\"fileType\": \"account\""));
        assert!(engine.format_spec_json("missing").is_err());

        let sample_csv = specs.path().join("invoices.csv");
        fs::write(
            &sample_csv,
            "InvoiceId,Amount,Paid\n1001,45.25,true\n1002,10.00,false\n",
        )
        .unwrap();
        let (cfg, inferred_json) = engine
            .infer_spec(&sample_csv, &SpecInferOptions::default())
            .unwrap();
        assert_eq!(cfg.file_type, "invoices");
        assert_eq!(cfg.validation_configs.len(), 3);

        let saved_path = specs.path().join("nested/Invoices_Spec.json");
        Engine::save_spec_json(&saved_path, &inferred_json).unwrap();
        assert!(saved_path.is_file());

        // Reject invalid JSON or missing required fields.
        assert!(Engine::save_spec_json(&saved_path, "{").is_err());
        assert!(
            Engine::save_spec_json(
                &saved_path,
                r#"{"fileType":"","delimiter":",","headerLine":true,"validationConfigs":[]}"#
            )
            .is_err()
        );
    }

    #[test]
    fn save_spec_json_enforces_full_load_time_validation() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Test_Spec.json");
        let invalid_cases = [
            // duplicate index
            r#"{"fileType":"t","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"string","index":0},{"name":"B","type":"string","index":0}]}"#,
            // empty column name
            r#"{"fileType":"t","delimiter":",","headerLine":true,"validationConfigs":[{"name":"  ","type":"string","index":0}]}"#,
            // unsupported type
            r#"{"fileType":"t","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"bogustype","index":0}]}"#,
            // minLength > maxLength
            r#"{"fileType":"t","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"string","index":0,"minLength":10,"maxLength":2}]}"#,
            // invalid date format
            r#"{"fileType":"t","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"date","index":0,"formats":["yyyyy-MM-dd"]}]}"#,
            // mapByHeader without headerLine
            r#"{"fileType":"t","delimiter":",","headerLine":false,"mapByHeader":true,"validationConfigs":[{"name":"A","type":"string","index":0}]}"#,
            // quoting with multi-char delimiter
            r#"{"fileType":"t","delimiter":"::","headerLine":true,"quoting":true,"validationConfigs":[{"name":"A","type":"string","index":0}]}"#,
        ];

        for body in invalid_cases {
            assert!(
                Engine::save_spec_json(&target, body).is_err(),
                "expected rejection for: {body}"
            );
            assert!(!target.exists());
        }

        // Valid spec saves and reloads cleanly.
        let valid = r#"{"fileType":"orders","delimiter":",","headerLine":true,"quoting":true,"mapByHeader":true,"validationConfigs":[{"name":"Id","type":"int","index":0},{"name":"Code","type":"string","index":1,"allowedValues":["A","B"]}]}"#;
        let engine = Engine::from_spec_dir(dir.path()).unwrap();
        let default_path = engine.default_spec_path("orders");
        assert_eq!(default_path, dir.path().join("Orders_Spec.json"));
        Engine::save_spec_json(&default_path, valid).unwrap();
        let loaded = engine.list_specs_with_diagnostics().unwrap();
        assert!(loaded.load_errors.is_empty());
        assert_eq!(loaded.report.specs.len(), 1);
        assert_eq!(loaded.report.specs[0].file_type, "orders");
    }

    #[test]
    fn spec_file_name_sanitizes_path_traversal_and_special_chars() {
        assert_eq!(spec_file_name("invoices"), "Invoices_Spec.json");
        assert_eq!(spec_file_name("../evil/spec"), "Evil_spec_Spec.json");
        assert_eq!(spec_file_name("   "), "Custom_Spec.json");
        assert_eq!(spec_file_name("///"), "Custom_Spec.json");
    }
}
