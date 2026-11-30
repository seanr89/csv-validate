use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use crate::header_validator::{HeaderValidator, HeaderValidatorTrait, split_fields};
use crate::models::{
    CURRENT_SCHEMA_VERSION, FileConfig, LineResult, RecordResult, ReportStats, Summary,
    ValidationConfig, ValidationReport,
};
use crate::rules::{
    AllowedValuesFieldRule, FieldRule, LengthFieldRule, RequiredFieldRule, RuleMessageFormatter,
    TypeFieldRule,
};
use crate::type_validator::{TypeValidator, TypeValidatorTrait};

/// Core validation engine orchestrating header checks and the [`FieldRule`] pipeline.
pub struct ValidatorService {
    header_validator: Arc<dyn HeaderValidatorTrait>,
    field_rules: Vec<Box<dyn FieldRule>>,
}

impl Default for ValidatorService {
    fn default() -> Self {
        Self::new()
    }
}

impl ValidatorService {
    /// Creates a [`ValidatorService`] wired with the standard [`TypeValidator`],
    /// [`HeaderValidator`], and default 4-stage field rule pipeline.
    pub fn new() -> Self {
        Self::with_validators(
            Arc::new(TypeValidator::new()),
            Arc::new(HeaderValidator::new()),
        )
    }

    /// Creates a [`ValidatorService`] with injected type and header validators.
    pub fn with_validators(
        type_validator: Arc<dyn TypeValidatorTrait>,
        header_validator: Arc<dyn HeaderValidatorTrait>,
    ) -> Self {
        Self::with_custom_rules(type_validator, header_validator, Vec::new())
    }

    /// Creates a [`ValidatorService`] with custom field rules; falls back to the
    /// standard 4-stage pipeline if `custom_rules` is empty.
    pub fn with_custom_rules(
        type_validator: Arc<dyn TypeValidatorTrait>,
        header_validator: Arc<dyn HeaderValidatorTrait>,
        custom_rules: Vec<Box<dyn FieldRule>>,
    ) -> Self {
        let field_rules: Vec<Box<dyn FieldRule>> = if custom_rules.is_empty() {
            vec![
                Box::new(RequiredFieldRule),
                Box::new(LengthFieldRule),
                Box::new(AllowedValuesFieldRule),
                Box::new(TypeFieldRule::new(type_validator)),
            ]
        } else {
            custom_rules
        };

        Self {
            header_validator,
            field_rules,
        }
    }

    /// Validates `file_path` against `file_config`, optionally populating `summary`.
    pub fn process_file_with_config(
        &self,
        file_path: impl AsRef<Path>,
        file_config: &FileConfig,
        summary: Option<&mut Summary>,
    ) -> std::io::Result<Vec<LineResult>> {
        let path = file_path.as_ref();
        let content = fs::read_to_string(path)?;
        let lines: Vec<&str> = content.lines().collect();

        let mut results = Vec::new();
        if lines.is_empty() {
            results.push(LineResult::new(0, false, Some("File is empty".to_string())));
            populate_summary(summary, path, &results);
            return Ok(results);
        }

        if file_config.header_line {
            results.push(self.process_header(1, lines[0], file_config));
        }

        for (i, line) in lines.iter().enumerate() {
            if !should_process_line(file_config, i) {
                continue;
            }
            // Blank lines (e.g. trailing newline or blank spacer lines) carry no record.
            if line.trim().is_empty() {
                continue;
            }
            results.push(self.process_line((i + 1) as u64, line, file_config));
        }

        populate_summary(summary, path, &results);
        Ok(results)
    }

    /// Validates `file_path` and constructs a complete [`ValidationReport`] with timing,
    /// file size, [`Summary`], and [`ReportStats`].
    pub fn validate_file_report(
        &self,
        file_path: impl AsRef<Path>,
        file_config: &FileConfig,
    ) -> std::io::Result<ValidationReport> {
        let path = file_path.as_ref();
        let file_size_bytes = fs::metadata(path)?.len();
        let mut summary = Summary::new(0, 0, 0, extract_file_name(path));

        let started = Instant::now();
        let lines = self.process_file_with_config(path, file_config, Some(&mut summary))?;
        let duration_ms = started.elapsed().as_millis() as u64;

        let stats = ReportStats::from_lines(&lines, file_config.header_line);
        Ok(ValidationReport {
            schema_version: CURRENT_SCHEMA_VERSION,
            success: true,
            error: None,
            spec: Some(file_config.file_type.clone()),
            file_path: Some(path.display().to_string()),
            file_size_bytes,
            duration_ms,
            stats: Some(stats),
            summary: Some(summary),
            lines,
        })
    }

    fn process_header(&self, line_count: u64, line: &str, file_config: &FileConfig) -> LineResult {
        let header_errors = self
            .header_validator
            .validate(line_count, line, file_config);
        if header_errors.is_empty() {
            LineResult::new(line_count, true, Some(String::new()))
        } else {
            let mut result =
                LineResult::new(line_count, false, Some("Header line is invalid".into()));
            result.add_record_results(header_errors);
            result
        }
    }

    fn process_line(&self, line_count: u64, line: &str, file_config: &FileConfig) -> LineResult {
        if line.trim().is_empty() {
            return LineResult::new(line_count, false, Some("No fields found".into()));
        }

        let fields = split_fields(line, &file_config.delimiter);
        let mut result = LineResult::new(line_count, false, Some(String::new()));

        for (field_index, field) in fields.iter().enumerate() {
            let idx_i32 = field_index as i32;
            let Some(validation_config) = file_config
                .validation_configs
                .iter()
                .find(|v| v.index == idx_i32)
            else {
                return LineResult::new(
                    line_count,
                    false,
                    Some(format!(
                        "Field index {field_index} not found in validation configs"
                    )),
                );
            };

            self.validate_field(line_count, idx_i32, field, validation_config, &mut result);
        }

        // Flag missing columns on short rows regardless of `is_nullable`.
        for missing_cfg in file_config
            .validation_configs
            .iter()
            .filter(|v| v.index >= 0 && (v.index as usize) >= fields.len())
        {
            let detail = format!(
                "Column is missing - row has {} column(s) but the specification expects at least {}",
                fields.len(),
                missing_cfg.index + 1
            );
            let msg = RuleMessageFormatter::format_error_message(
                missing_cfg.index,
                &missing_cfg.name,
                "",
                &detail,
                missing_cfg.error_message.as_deref(),
            );
            result.add_record_result(Some(RecordResult::field(
                line_count,
                missing_cfg.index,
                missing_cfg.name.clone(),
                "",
                false,
                Some(msg),
            )));
        }

        // Passing record results (e.g. empty nullable fields) do not fail the line.
        if result.records().iter().all(|r| r.valid) {
            result.valid = true;
            result.message = Some("Line is valid".into());
        }

        result
    }

    fn validate_field(
        &self,
        line_count: u64,
        field_index: i32,
        field: &str,
        config: &ValidationConfig,
        result: &mut LineResult,
    ) {
        for rule in &self.field_rules {
            let rule_result = rule.validate(line_count, field_index, field, config);
            if rule_result.record_result.is_some() {
                result.add_record_result(rule_result.record_result);
            }
            if !rule_result.should_continue {
                break;
            }
        }
    }
}

fn should_process_line(file_config: &FileConfig, line_index: usize) -> bool {
    !(line_index == 0 && file_config.header_line)
}

fn extract_file_name(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    Path::new(&raw)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or(raw)
}

fn populate_summary(summary: Option<&mut Summary>, file_path: &Path, results: &[LineResult]) {
    let Some(summary) = summary else { return };
    summary.file_name = extract_file_name(file_path);
    summary.total_records = results.len() as u64;
    summary.valid_records = results.iter().filter(|r| r.valid).count() as u64;
    summary.invalid_records = results.iter().filter(|r| !r.valid).count() as u64;
    summary.processed_at = Some(chrono::Local::now().to_rfc3339());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::FieldRuleResult;

    fn write_temp_csv(contents: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.csv");
        fs::write(&path, contents).unwrap();
        (dir, path)
    }

    #[test]
    fn empty_file_produces_single_invalid_line() {
        let (_dir, path) = write_temp_csv("");
        let cfg = FileConfig::new(
            "test",
            ",",
            true,
            vec![ValidationConfig::new("Id", "string").with_index(0)],
        );
        let svc = ValidatorService::new();
        let mut summary = Summary::default();
        let results = svc
            .process_file_with_config(&path, &cfg, Some(&mut summary))
            .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].line_count, 0);
        assert!(!results[0].valid);
        assert_eq!(results[0].message.as_deref(), Some("File is empty"));
    }

    #[test]
    fn required_empty_field_emits_descriptive_error() {
        let (_dir, path) = write_temp_csv(",\n");
        let cfg = FileConfig::new(
            "test",
            ",",
            false,
            vec![
                ValidationConfig::new("CustomerId", "string")
                    .with_index(0)
                    .with_nullable(false)
                    .with_error_message("Customer ID required."),
                ValidationConfig::new("Notes", "string")
                    .with_index(1)
                    .with_nullable(true),
            ],
        );
        let svc = ValidatorService::new();
        let results = svc.process_file_with_config(&path, &cfg, None).unwrap();
        assert_eq!(results.len(), 1);
        assert!(!results[0].valid);
        let failed: Vec<_> = results[0].records().iter().filter(|r| !r.valid).collect();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].field_index, Some(0));
        assert_eq!(failed[0].field_name.as_deref(), Some("CustomerId"));
        let msg = failed[0].error_message.as_deref().unwrap();
        assert!(
            msg.contains("Field 'CustomerId' at index 0: Field is required and cannot be empty")
        );
        assert!(msg.contains("Customer ID required."));
    }

    #[test]
    fn skips_blank_and_trailing_empty_lines() {
        let (_dir, path) = write_temp_csv("ABC\n\n  \nDEF\n\n\n");
        let cfg = FileConfig::new(
            "test",
            ",",
            false,
            vec![ValidationConfig::new("CustomerId", "string").with_index(0)],
        );
        let svc = ValidatorService::new();
        let results = svc.process_file_with_config(&path, &cfg, None).unwrap();
        let line_nums: Vec<u64> = results.iter().map(|r| r.line_count).collect();
        assert_eq!(line_nums, vec![1, 4]);
    }

    #[test]
    fn length_out_of_range_and_allowed_values_errors() {
        let (_dir, path) = write_temp_csv("AB\n");
        let cfg = FileConfig::new(
            "test",
            ",",
            false,
            vec![
                ValidationConfig::new("Currency", "string")
                    .with_index(0)
                    .with_min_length(Some(3))
                    .with_max_length(Some(3))
                    .with_error_message("Currency must be 3 characters."),
            ],
        );
        let svc = ValidatorService::new();
        let results = svc.process_file_with_config(&path, &cfg, None).unwrap();
        let rr = &results[0].records()[0];
        assert!(!rr.valid);
        assert_eq!(rr.key, "AB");
        assert!(rr.error_message.as_deref().unwrap().contains(
            "Field 'Currency' at index 0: Value 'AB' length (2) is less than minimum length (3)"
        ));

        let (_dir2, path2) = write_temp_csv("TOOLONG\n");
        let res2 = svc.process_file_with_config(&path2, &cfg, None).unwrap();
        assert!(
            res2[0].records()[0]
                .error_message
                .as_deref()
                .unwrap()
                .contains("exceeds maximum length (3)")
        );
    }

    #[test]
    fn nullable_empty_field_passes_and_short_row_always_fails() {
        let (_dir, path) = write_temp_csv("ABC,\n");
        let cfg = FileConfig::new(
            "test",
            ",",
            false,
            vec![
                ValidationConfig::new("Id", "string").with_index(0),
                ValidationConfig::new("Note", "string")
                    .with_index(1)
                    .with_nullable(true),
            ],
        );
        let svc = ValidatorService::new();
        let ok = svc.process_file_with_config(&path, &cfg, None).unwrap();
        assert!(ok[0].valid);
        assert_eq!(ok[0].message.as_deref(), Some("Line is valid"));

        for nullable in [false, true] {
            let (_d, short_path) = write_temp_csv("ABC\n");
            let short_cfg = FileConfig::new(
                "test",
                ",",
                false,
                vec![
                    ValidationConfig::new("Id", "string").with_index(0),
                    ValidationConfig::new("Note", "string")
                        .with_index(1)
                        .with_nullable(nullable),
                ],
            );
            let res = svc
                .process_file_with_config(&short_path, &short_cfg, None)
                .unwrap();
            assert!(!res[0].valid);
            let missing = res[0].records().iter().find(|r| !r.valid).unwrap();
            assert_eq!(missing.field_index, Some(1));
            assert_eq!(missing.field_name.as_deref(), Some("Note"));
            assert!(
                missing
                    .error_message
                    .as_deref()
                    .unwrap()
                    .to_lowercase()
                    .contains("missing")
            );
        }
    }

    #[test]
    fn extra_unconfigured_columns_fail_line() {
        let (_dir, path) = write_temp_csv("A,B,EXTRA\n");
        let cfg = FileConfig::new(
            "test",
            ",",
            false,
            vec![
                ValidationConfig::new("Col1", "string").with_index(0),
                ValidationConfig::new("Col2", "string").with_index(1),
            ],
        );
        let svc = ValidatorService::new();
        let results = svc.process_file_with_config(&path, &cfg, None).unwrap();
        assert!(!results[0].valid);
        assert!(
            results[0]
                .message
                .as_deref()
                .unwrap()
                .contains("Field index 2 not found in validation configs")
        );
    }

    #[test]
    fn custom_field_rule_injection_works() {
        struct AlwaysFailRule;
        impl FieldRule for AlwaysFailRule {
            fn validate(
                &self,
                line_count: u64,
                field_index: i32,
                field: &str,
                config: &ValidationConfig,
            ) -> FieldRuleResult {
                FieldRuleResult::stop(RecordResult::field(
                    line_count,
                    field_index,
                    config.name.clone(),
                    field,
                    false,
                    Some("Custom rule failure".into()),
                ))
            }
        }

        let svc = ValidatorService::with_custom_rules(
            Arc::new(TypeValidator::new()),
            Arc::new(HeaderValidator::new()),
            vec![Box::new(AlwaysFailRule)],
        );
        let (_dir, path) = write_temp_csv("VAL\n");
        let cfg = FileConfig::new(
            "test",
            ",",
            false,
            vec![ValidationConfig::new("CustomCol", "string").with_index(0)],
        );
        let results = svc.process_file_with_config(&path, &cfg, None).unwrap();
        assert!(!results[0].valid);
        assert_eq!(
            results[0].records()[0].error_message.as_deref(),
            Some("Custom rule failure")
        );
    }
}
