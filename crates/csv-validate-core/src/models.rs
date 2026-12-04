use std::cmp::Reverse;
use std::fmt;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

/// The engine JSON schema version emitted and expected across CLI/GUI contracts.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;
/// Alias for [`CURRENT_SCHEMA_VERSION`].
pub const SUPPORTED_SCHEMA_VERSION: u32 = CURRENT_SCHEMA_VERSION;

/// Validation configuration for a single column in a delimited file specification.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationConfig {
    #[serde(alias = "Name")]
    pub name: String,
    #[serde(rename = "type", alias = "Type")]
    pub kind: String,
    #[serde(default, alias = "Index")]
    pub index: i32,
    #[serde(default, alias = "IsNullable")]
    pub is_nullable: bool,
    #[serde(default, alias = "MinLength")]
    pub min_length: Option<i32>,
    #[serde(default, alias = "MaxLength")]
    pub max_length: Option<i32>,
    #[serde(default, alias = "AllowedValues")]
    pub allowed_values: Option<Vec<String>>,
    #[serde(default, alias = "Formats")]
    pub formats: Option<Vec<String>>,
    #[serde(default, alias = "ErrorMessage")]
    pub error_message: Option<String>,
}

/// Alias matching the desktop client descriptor terminology.
pub type ColumnSpec = ValidationConfig;

impl ValidationConfig {
    /// Creates a required, non-nullable column configuration at index 0.
    pub fn new(name: impl Into<String>, kind: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: kind.into(),
            ..Default::default()
        }
    }

    pub fn with_index(mut self, index: i32) -> Self {
        self.index = index;
        self
    }

    pub fn with_nullable(mut self, is_nullable: bool) -> Self {
        self.is_nullable = is_nullable;
        self
    }

    pub fn with_min_length(mut self, min_length: Option<i32>) -> Self {
        self.min_length = min_length;
        self
    }

    pub fn with_max_length(mut self, max_length: Option<i32>) -> Self {
        self.max_length = max_length;
        self
    }

    pub fn with_allowed_values(mut self, allowed_values: Vec<String>) -> Self {
        self.allowed_values = Some(allowed_values);
        self
    }

    pub fn with_formats(mut self, formats: Vec<String>) -> Self {
        self.formats = Some(formats);
        self
    }

    pub fn with_error_message(mut self, error_message: impl Into<String>) -> Self {
        self.error_message = Some(error_message.into());
        self
    }

    /// Human readable one-line description of the column rules, used in the error inspector.
    pub fn rule_summary(&self) -> String {
        let mut parts = vec![format!("type: {}", self.kind)];
        parts.push(if self.is_nullable {
            "nullable".into()
        } else {
            "required".into()
        });
        match (self.min_length, self.max_length) {
            (Some(min), Some(max)) => parts.push(format!("length {min}..={max}")),
            (Some(min), None) => parts.push(format!("length >= {min}")),
            (None, Some(max)) => parts.push(format!("length <= {max}")),
            (None, None) => {}
        }
        if let Some(values) = self.allowed_values.as_ref().filter(|v| !v.is_empty()) {
            parts.push(format!("allowed: {}", values.join(", ")));
        }
        if let Some(formats) = self.formats.as_ref().filter(|f| !f.is_empty()) {
            parts.push(format!("formats: {}", formats.join(", ")));
        }
        parts.join(" · ")
    }
}

/// Top-level file specification loaded from `*_Spec.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileConfig {
    #[serde(alias = "FileType")]
    pub file_type: String,
    #[serde(alias = "Delimiter")]
    pub delimiter: String,
    #[serde(default, alias = "HeaderLine")]
    pub header_line: bool,
    #[serde(default, alias = "HasFooter")]
    pub has_footer: bool,
    #[serde(default, alias = "Quoting")]
    pub quoting: bool,
    #[serde(default, alias = "MapByHeader")]
    pub map_by_header: bool,
    #[serde(default, alias = "ValidationConfigs")]
    pub validation_configs: Vec<ValidationConfig>,
}

impl FileConfig {
    pub fn new(
        file_type: impl Into<String>,
        delimiter: impl Into<String>,
        header_line: bool,
        validation_configs: Vec<ValidationConfig>,
    ) -> Self {
        Self {
            file_type: file_type.into(),
            delimiter: delimiter.into(),
            header_line,
            has_footer: false,
            quoting: false,
            map_by_header: false,
            validation_configs,
        }
    }
}

/// Optional runtime overrides and limits applied during file validation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ValidationOptions {
    /// Stop validation once this many invalid lines have been recorded.
    pub max_errors: Option<usize>,
    /// Override `FileConfig::quoting` (`Some(true)` forces RFC-4180 CSV parsing).
    pub quoting_override: Option<bool>,
    /// Override `FileConfig::map_by_header` (`Some(true)` enables header-to-column mapping).
    pub map_by_header_override: Option<bool>,
}

/// Incremental progress snapshot reported during streaming file validation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ValidationProgress {
    pub lines_processed: u64,
    pub bytes_read: u64,
    pub total_bytes: u64,
    pub invalid_lines: u64,
    pub truncated: bool,
}

/// Validation result for an individual field or line-level check.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordResult {
    pub line_count: u64,
    pub field_index: Option<i32>,
    pub field_name: Option<String>,
    pub key: String,
    pub valid: bool,
    pub error_message: Option<String>,
}

impl RecordResult {
    /// Creates a line-level record result (no field index or field name).
    pub fn line(
        line_count: u64,
        key: impl Into<String>,
        valid: bool,
        error_message: Option<String>,
    ) -> Self {
        Self {
            line_count,
            field_index: None,
            field_name: None,
            key: key.into(),
            valid,
            error_message,
        }
    }

    /// Creates a field-level record result.
    pub fn field(
        line_count: u64,
        field_index: i32,
        field_name: impl Into<String>,
        key: impl Into<String>,
        valid: bool,
        error_message: Option<String>,
    ) -> Self {
        Self {
            line_count,
            field_index: Some(field_index),
            field_name: Some(field_name.into()),
            key: key.into(),
            valid,
            error_message,
        }
    }
}

/// Validation result for a single line in an input file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineResult {
    pub line_count: u64,
    pub valid: bool,
    pub message: Option<String>,
    pub record_results: Option<Vec<RecordResult>>,
}

impl LineResult {
    /// Creates a new line result with an initialized empty `record_results` list.
    pub fn new(line_count: u64, valid: bool, message: Option<String>) -> Self {
        Self {
            line_count,
            valid,
            message,
            record_results: Some(Vec::new()),
        }
    }

    /// Appends a single `RecordResult` to this line result.
    pub fn add_record_result(&mut self, record_result: Option<RecordResult>) {
        if let Some(rr) = record_result {
            self.record_results.get_or_insert_with(Vec::new).push(rr);
        }
    }

    /// Appends multiple `RecordResult` entries to this line result.
    pub fn add_record_results(&mut self, record_results: Vec<RecordResult>) {
        if !record_results.is_empty() {
            self.record_results
                .get_or_insert_with(Vec::new)
                .extend(record_results);
        }
    }

    /// Returns a slice of record results (or empty if `None`).
    pub fn records(&self) -> &[RecordResult] {
        self.record_results.as_deref().unwrap_or_default()
    }
}

/// Summary counters and metadata for a validation run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub total_records: u64,
    pub valid_records: u64,
    pub invalid_records: u64,
    pub file_name: String,
    pub processed_at: Option<String>,
    #[serde(default)]
    pub truncated: bool,
}

impl Summary {
    pub fn new(
        total_records: u64,
        valid_records: u64,
        invalid_records: u64,
        file_name: impl Into<String>,
    ) -> Self {
        Self {
            total_records,
            valid_records,
            invalid_records,
            file_name: file_name.into(),
            processed_at: Some(chrono::Local::now().to_rfc3339()),
            truncated: false,
        }
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Total Records: {}, Valid Records: {}, Invalid Records: {}, File Name: {}, Processed At: {}",
            self.total_records,
            self.valid_records,
            self.invalid_records,
            self.file_name,
            self.processed_at.as_deref().unwrap_or("")
        )
    }
}

/// Pre-computed validation statistics emitted inside [`ValidationReport`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportStats {
    pub total_lines: u64,
    pub data_lines: u64,
    pub valid_lines: u64,
    pub invalid_lines: u64,
    pub field_errors: u64,
    pub header_valid: bool,
    pub pass_rate: f64,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub errors_by_field: IndexMap<String, u64>,
}

impl ReportStats {
    /// Derives aggregate statistics from line validation results.
    pub fn from_lines(lines: &[LineResult], header_line: bool) -> Self {
        let data_lines_slice = if header_line && !lines.is_empty() {
            &lines[1..]
        } else {
            lines
        };

        let valid_data = data_lines_slice.iter().filter(|l| l.valid).count();

        let failed_records: Vec<&RecordResult> = lines
            .iter()
            .flat_map(|l| l.records().iter())
            .filter(|r| !r.valid)
            .collect();

        let mut counts: IndexMap<String, u64> = IndexMap::new();
        for record in &failed_records {
            let key = record
                .field_name
                .as_deref()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or("(line)")
                .to_string();
            *counts.entry(key).or_insert(0) += 1;
        }

        let mut entries: Vec<(String, u64)> = counts.into_iter().collect();
        entries.sort_by(|a, b| Reverse(a.1).cmp(&Reverse(b.1)).then_with(|| a.0.cmp(&b.0)));

        let mut errors_by_field = IndexMap::with_capacity(entries.len());
        for (k, v) in entries {
            errors_by_field.insert(k, v);
        }

        let data_count = data_lines_slice.len();
        let pass_rate = if data_count == 0 {
            0.0
        } else {
            let raw = (valid_data as f64) * 100.0 / (data_count as f64);
            (raw * 100.0).round() / 100.0
        };

        let valid_lines = lines.iter().filter(|l| l.valid).count() as u64;
        let invalid_lines = lines.iter().filter(|l| !l.valid).count() as u64;
        let header_valid = !header_line || (!lines.is_empty() && lines[0].valid);

        Self {
            total_lines: lines.len() as u64,
            data_lines: data_count as u64,
            valid_lines,
            invalid_lines,
            field_errors: failed_records.len() as u64,
            header_valid,
            pass_rate,
            truncated: false,
            errors_by_field,
        }
    }

    /// Field error counts sorted by count (descending) then name (ascending).
    pub fn errors_by_field_sorted(&self) -> Vec<(&str, u64)> {
        let mut entries: Vec<(&str, u64)> = self
            .errors_by_field
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
            .collect();
        entries.sort_by(|a, b| Reverse(a.1).cmp(&Reverse(b.1)).then_with(|| a.0.cmp(b.0)));
        entries
    }
}

/// JSON contract emitted by `validator --spec <type> --file <path>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationReport {
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default)]
    pub success: bool,
    pub error: Option<String>,
    pub spec: Option<String>,
    pub file_path: Option<String>,
    #[serde(default)]
    pub file_size_bytes: u64,
    #[serde(default)]
    pub duration_ms: u64,
    pub stats: Option<ReportStats>,
    pub summary: Option<Summary>,
    #[serde(default)]
    pub lines: Vec<LineResult>,
}

impl Default for ValidationReport {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            success: false,
            error: None,
            spec: None,
            file_path: None,
            file_size_bytes: 0,
            duration_ms: 0,
            stats: None,
            summary: None,
            lines: Vec::new(),
        }
    }
}

impl ValidationReport {
    /// Rows processed per second, based on the engine-reported duration.
    pub fn throughput(&self) -> Option<f64> {
        let stats = self.stats.as_ref()?;
        if self.duration_ms == 0 {
            return None;
        }
        Some(stats.data_lines as f64 / (self.duration_ms as f64 / 1000.0))
    }
}

/// JSON contract emitted by `validator --list-specs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecListReport {
    #[serde(default)]
    pub schema_version: u32,
    pub spec_directory: Option<String>,
    #[serde(default)]
    pub specs: Vec<SpecDescriptor>,
}

impl Default for SpecListReport {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            spec_directory: None,
            specs: Vec::new(),
        }
    }
}

/// Descriptor for a single specification returned in [`SpecListReport`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecDescriptor {
    pub file_type: String,
    pub delimiter: String,
    #[serde(default)]
    pub header_line: bool,
    #[serde(default)]
    pub quoting: bool,
    #[serde(default)]
    pub map_by_header: bool,
    #[serde(default)]
    pub columns: Vec<ColumnSpec>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_config_deserializes_camel_case_and_pascal_case() {
        let camel = r#"{
            "name": "TransactionDate",
            "type": "DateTime",
            "index": 3,
            "isNullable": false,
            "minLength": 10,
            "maxLength": 10,
            "allowedValues": [],
            "formats": ["yyyy-MM-dd", "dd/MM/yyyy"],
            "errorMessage": "Invalid date"
        }"#;
        let cfg: ValidationConfig = serde_json::from_str(camel).unwrap();
        assert_eq!(cfg.name, "TransactionDate");
        assert_eq!(cfg.kind, "DateTime");
        assert_eq!(cfg.index, 3);
        assert!(!cfg.is_nullable);
        assert_eq!(cfg.min_length, Some(10));
        assert_eq!(cfg.max_length, Some(10));
        assert_eq!(cfg.allowed_values.as_deref(), Some(&[][..]));
        assert_eq!(
            cfg.formats.as_deref(),
            Some(&["yyyy-MM-dd".to_string(), "dd/MM/yyyy".to_string()][..])
        );
        assert_eq!(cfg.error_message.as_deref(), Some("Invalid date"));

        let pascal = r#"{
            "Name": "Amount",
            "Type": "decimal",
            "Index": 2,
            "IsNullable": true,
            "MinLength": 1,
            "MaxLength": 10,
            "AllowedValues": ["10.00", "20.00"],
            "Formats": [],
            "ErrorMessage": "Invalid amount"
        }"#;
        let cfg_p: ValidationConfig = serde_json::from_str(pascal).unwrap();
        assert_eq!(cfg_p.name, "Amount");
        assert_eq!(cfg_p.kind, "decimal");
        assert_eq!(cfg_p.index, 2);
        assert!(cfg_p.is_nullable);
        assert_eq!(cfg_p.error_message.as_deref(), Some("Invalid amount"));
    }

    #[test]
    fn validation_config_builder_and_rule_summary() {
        let cfg = ValidationConfig::new("Currency", "string")
            .with_index(5)
            .with_nullable(false)
            .with_min_length(Some(3))
            .with_max_length(Some(3))
            .with_allowed_values(vec!["GBP".into(), "EUR".into()]);
        assert_eq!(
            cfg.rule_summary(),
            "type: string · required · length 3..=3 · allowed: GBP, EUR"
        );

        let cfg2 = ValidationConfig::new("OpenDate", "date")
            .with_nullable(true)
            .with_min_length(Some(8))
            .with_formats(vec!["yyyy-MM-dd".into()]);
        assert_eq!(
            cfg2.rule_summary(),
            "type: date · nullable · length >= 8 · formats: yyyy-MM-dd"
        );
    }

    #[test]
    fn report_stats_and_throughput_match_headless_contract() {
        let lines = vec![
            LineResult::new(1, true, Some(String::new())),
            LineResult::new(2, true, Some("Line is valid".into())),
            LineResult {
                line_count: 3,
                valid: false,
                message: None,
                record_results: Some(vec![RecordResult::field(
                    3,
                    6,
                    "Balance",
                    "abc",
                    false,
                    Some("Field 'Balance' at index 6: invalid decimal.".into()),
                )]),
            },
        ];

        let stats = ReportStats::from_lines(&lines, true);
        assert_eq!(stats.total_lines, 3);
        assert_eq!(stats.data_lines, 2);
        assert_eq!(stats.valid_lines, 2);
        assert_eq!(stats.invalid_lines, 1);
        assert_eq!(stats.field_errors, 1);
        assert!(stats.header_valid);
        assert_eq!(stats.pass_rate, 50.0);
        assert_eq!(stats.errors_by_field.get("Balance"), Some(&1));

        let report = ValidationReport {
            schema_version: CURRENT_SCHEMA_VERSION,
            success: true,
            spec: Some("account".into()),
            duration_ms: 4,
            stats: Some(stats),
            lines,
            ..Default::default()
        };
        assert_eq!(report.throughput(), Some(500.0));
    }

    #[test]
    fn report_stats_sorts_errors_by_count_then_name() {
        let mut line = LineResult::new(2, false, None);
        line.add_record_result(Some(RecordResult::field(2, 0, "A", "x", false, None)));
        line.add_record_result(Some(RecordResult::field(2, 1, "C", "x", false, None)));
        line.add_record_result(Some(RecordResult::field(2, 1, "C", "x", false, None)));
        line.add_record_result(Some(RecordResult::field(2, 2, "B", "x", false, None)));
        line.add_record_result(Some(RecordResult::field(2, 2, "B", "x", false, None)));
        line.add_record_result(Some(RecordResult::line(
            2,
            "line",
            false,
            Some("err".into()),
        )));

        let stats = ReportStats::from_lines(&[line], false);
        assert_eq!(
            stats.errors_by_field_sorted(),
            vec![("B", 2), ("C", 2), ("(line)", 1), ("A", 1)]
        );
    }

    #[test]
    fn report_serializes_nullable_fields_explicitly() {
        let report = ValidationReport::default();
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["schemaVersion"], 1);
        assert_eq!(json["success"], false);
        assert!(json.get("error").unwrap().is_null());
        assert!(json.get("stats").unwrap().is_null());
    }

    #[test]
    fn summary_display_formats_with_and_without_timestamp() {
        let mut summary = Summary {
            total_records: 10,
            valid_records: 8,
            invalid_records: 2,
            file_name: "sample.csv".into(),
            processed_at: Some("2025-01-01T00:00:00Z".into()),
            truncated: false,
        };
        assert_eq!(
            summary.to_string(),
            "Total Records: 10, Valid Records: 8, Invalid Records: 2, File Name: sample.csv, Processed At: 2025-01-01T00:00:00Z"
        );

        summary.processed_at = None;
        assert_eq!(
            summary.to_string(),
            "Total Records: 10, Valid Records: 8, Invalid Records: 2, File Name: sample.csv, Processed At: "
        );
    }

    #[test]
    fn report_stats_and_throughput_handle_empty_and_zero_duration_cases() {
        let empty_with_header = ReportStats::from_lines(&[], true);
        assert!(!empty_with_header.header_valid);
        assert_eq!(empty_with_header.data_lines, 0);
        assert_eq!(empty_with_header.pass_rate, 0.0);

        let empty_headerless = ReportStats::from_lines(&[], false);
        assert!(empty_headerless.header_valid);
        assert_eq!(empty_headerless.data_lines, 0);
        assert_eq!(empty_headerless.pass_rate, 0.0);

        let header_only =
            ReportStats::from_lines(&[LineResult::new(1, true, Some(String::new()))], true);
        assert!(header_only.header_valid);
        assert_eq!(header_only.data_lines, 0);
        assert_eq!(header_only.pass_rate, 0.0);

        let mut report = ValidationReport::default();
        assert_eq!(report.throughput(), None);

        report.stats = Some(header_only);
        report.duration_ms = 0;
        assert_eq!(report.throughput(), None);
    }
}
