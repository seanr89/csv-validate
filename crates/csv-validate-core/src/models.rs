use std::cmp::Reverse;
use std::fmt;

use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, Serialize};

/// The engine JSON schema version emitted and expected across CLI/GUI contracts.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;
/// Alias for [`CURRENT_SCHEMA_VERSION`].
pub const SUPPORTED_SCHEMA_VERSION: u32 = CURRENT_SCHEMA_VERSION;

fn is_false(v: &bool) -> bool {
    !*v
}

fn default_true() -> bool {
    true
}

/// Deserializes an optional JSON string or number (integer/float) into `Option<String>`.
pub(crate) fn deserialize_opt_string_or_number<'de, D>(
    deserializer: D,
) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StringOrNumber {
        String(String),
        Number(serde_json::Number),
    }

    let opt = Option::<StringOrNumber>::deserialize(deserializer)?;
    Ok(opt.map(|v| match v {
        StringOrNumber::String(s) => s,
        StringOrNumber::Number(n) => n.to_string(),
    }))
}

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
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "Pattern")]
    pub pattern: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "Min",
        deserialize_with = "deserialize_opt_string_or_number"
    )]
    pub min: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "Max",
        deserialize_with = "deserialize_opt_string_or_number"
    )]
    pub max: Option<String>,
    #[serde(default, skip_serializing_if = "is_false", alias = "Unique")]
    pub unique: bool,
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

    pub fn with_pattern(mut self, pattern: impl Into<String>) -> Self {
        self.pattern = Some(pattern.into());
        self
    }

    pub fn with_min(mut self, min: impl Into<String>) -> Self {
        self.min = Some(min.into());
        self
    }

    pub fn with_max(mut self, max: impl Into<String>) -> Self {
        self.max = Some(max.into());
        self
    }

    pub fn with_unique(mut self, unique: bool) -> Self {
        self.unique = unique;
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
        if self.unique {
            parts.push("unique".into());
        }
        match (self.min_length, self.max_length) {
            (Some(min), Some(max)) => parts.push(format!("length {min}..={max}")),
            (Some(min), None) => parts.push(format!("length >= {min}")),
            (None, Some(max)) => parts.push(format!("length <= {max}")),
            (None, None) => {}
        }
        match (
            self.min.as_deref().filter(|s| !s.trim().is_empty()),
            self.max.as_deref().filter(|s| !s.trim().is_empty()),
        ) {
            (Some(min), Some(max)) => parts.push(format!("range {min}..={max}")),
            (Some(min), None) => parts.push(format!("range >= {min}")),
            (None, Some(max)) => parts.push(format!("range <= {max}")),
            (None, None) => {}
        }
        if let Some(pattern) = self.pattern.as_deref().filter(|p| !p.is_empty()) {
            parts.push(format!("pattern: /{pattern}/"));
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

/// Optional validation constraints applied to the trailer/footer line when `hasFooter: true`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FooterConfig {
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "Prefix")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "Pattern")]
    pub pattern: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "RecordCountFieldIndex"
    )]
    pub record_count_field_index: Option<i32>,
    #[serde(
        default,
        skip_serializing_if = "is_false",
        alias = "CountIncludesHeader"
    )]
    pub count_includes_header: bool,
    #[serde(
        default,
        skip_serializing_if = "is_false",
        alias = "CountIncludesFooter"
    )]
    pub count_includes_footer: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "ExpectedFieldCount"
    )]
    pub expected_field_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "Fields")]
    pub fields: Option<Vec<ValidationConfig>>,
}

/// Comparison operator used in a [`CrossFieldRuleConfig`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CrossFieldOperator {
    #[serde(alias = "==", alias = "Eq")]
    Eq,
    #[serde(alias = "!=", alias = "Ne")]
    Ne,
    #[serde(alias = "<", alias = "Lt")]
    Lt,
    #[serde(alias = "<=", alias = "Lte")]
    Lte,
    #[serde(alias = ">", alias = "Gt")]
    Gt,
    #[serde(alias = ">=", alias = "Gte")]
    Gte,
}

impl CrossFieldOperator {
    /// Returns the symbolic representation of this operator (e.g. `<=`, `==`).
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Eq => "==",
            Self::Ne => "!=",
            Self::Lt => "<",
            Self::Lte => "<=",
            Self::Gt => ">",
            Self::Gte => ">=",
        }
    }
}

/// Cross-column comparison invariant evaluated on each data row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossFieldRuleConfig {
    #[serde(alias = "LeftColumn")]
    pub left_column: String,
    #[serde(alias = "Operator")]
    pub operator: CrossFieldOperator,
    #[serde(alias = "RightColumn")]
    pub right_column: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "ErrorMessage"
    )]
    pub error_message: Option<String>,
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
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "FooterConfig"
    )]
    pub footer_config: Option<FooterConfig>,
    #[serde(default, alias = "Quoting")]
    pub quoting: bool,
    #[serde(default, alias = "MapByHeader")]
    pub map_by_header: bool,
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "UniqueKeys")]
    pub unique_keys: Option<Vec<Vec<String>>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "CrossFieldRules"
    )]
    pub cross_field_rules: Option<Vec<CrossFieldRuleConfig>>,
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
            footer_config: None,
            quoting: false,
            map_by_header: false,
            unique_keys: None,
            cross_field_rules: None,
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportStats {
    pub total_lines: u64,
    pub data_lines: u64,
    pub valid_lines: u64,
    pub invalid_lines: u64,
    pub field_errors: u64,
    pub header_valid: bool,
    #[serde(default = "default_true")]
    pub footer_valid: bool,
    pub pass_rate: f64,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub errors_by_field: IndexMap<String, u64>,
}

impl Default for ReportStats {
    fn default() -> Self {
        Self {
            total_lines: 0,
            data_lines: 0,
            valid_lines: 0,
            invalid_lines: 0,
            field_errors: 0,
            header_valid: false,
            footer_valid: true,
            pass_rate: 0.0,
            truncated: false,
            errors_by_field: IndexMap::new(),
        }
    }
}

impl ReportStats {
    /// Derives aggregate statistics from line validation results assuming no footer line.
    pub fn from_lines(lines: &[LineResult], header_line: bool) -> Self {
        Self::from_lines_with_footer(lines, header_line, false)
    }

    /// Derives aggregate statistics from line validation results, optionally excluding
    /// header and/or trailer/footer lines from `data_lines` and `pass_rate`.
    pub fn from_lines_with_footer(
        lines: &[LineResult],
        header_line: bool,
        has_footer: bool,
    ) -> Self {
        let physical: Vec<&LineResult> = lines.iter().filter(|l| l.line_count > 0).collect();

        let header_count = usize::from(header_line && !physical.is_empty());
        let footer_count = usize::from(has_footer && physical.len() > header_count);
        let data_lines_slice = &physical[header_count..physical.len() - footer_count];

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
        let header_valid = !header_line || (!physical.is_empty() && physical[0].valid);
        let footer_valid =
            !has_footer || (physical.len() > header_count && physical[physical.len() - 1].valid);

        Self {
            total_lines: lines.len() as u64,
            data_lines: data_count as u64,
            valid_lines,
            invalid_lines,
            field_errors: failed_records.len() as u64,
            header_valid,
            footer_valid,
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
    pub has_footer: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer_config: Option<FooterConfig>,
    #[serde(default)]
    pub quoting: bool,
    #[serde(default)]
    pub map_by_header: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unique_keys: Option<Vec<Vec<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cross_field_rules: Option<Vec<CrossFieldRuleConfig>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(default)]
    pub columns: Vec<ColumnSpec>,
}

impl SpecDescriptor {
    /// Builds a [`SpecDescriptor`] from a loaded [`FileConfig`] and optional source file path,
    /// sorting columns by `index`.
    pub fn from_file_config(cfg: &FileConfig, source_path: Option<&std::path::Path>) -> Self {
        let mut columns = cfg.validation_configs.clone();
        columns.sort_by_key(|c| c.index);
        let source_file = source_path.and_then(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
        });
        let source_path = source_path.map(|p| p.display().to_string());
        Self {
            file_type: cfg.file_type.clone(),
            delimiter: cfg.delimiter.clone(),
            header_line: cfg.header_line,
            has_footer: cfg.has_footer,
            footer_config: cfg.footer_config.clone(),
            quoting: cfg.quoting,
            map_by_header: cfg.map_by_header,
            unique_keys: cfg.unique_keys.clone(),
            cross_field_rules: cfg.cross_field_rules.clone(),
            source_file,
            source_path,
            columns,
        }
    }
}

/// Load and completeness status for a discovered specification template file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TemplateStatus {
    /// Parsed cleanly, passed load-time validation, and defines at least one column.
    Valid,
    /// Parsed cleanly and passed load-time validation, but defines zero columns.
    Empty,
    /// Failed to read, parse, validate, or collided on duplicate `fileType`.
    Invalid,
}

impl fmt::Display for TemplateStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Valid => f.write_str("valid"),
            Self::Empty => f.write_str("empty"),
            Self::Invalid => f.write_str("invalid"),
        }
    }
}

/// Aggregate rule and type statistics for a specification template's columns.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateSummary {
    pub column_count: usize,
    pub required_count: usize,
    pub nullable_count: usize,
    pub length_constrained_count: usize,
    pub enum_constrained_count: usize,
    pub format_constrained_count: usize,
    #[serde(default)]
    pub pattern_constrained_count: usize,
    #[serde(default)]
    pub range_constrained_count: usize,
    #[serde(default)]
    pub unique_constrained_count: usize,
    pub custom_error_message_count: usize,
    pub types_breakdown: IndexMap<String, usize>,
}

impl TemplateSummary {
    /// Computes column, nullability, constraint, and type-distribution counts from `columns`.
    pub fn from_columns(columns: &[ValidationConfig]) -> Self {
        let mut required_count = 0usize;
        let mut nullable_count = 0usize;
        let mut length_constrained_count = 0usize;
        let mut enum_constrained_count = 0usize;
        let mut format_constrained_count = 0usize;
        let mut pattern_constrained_count = 0usize;
        let mut range_constrained_count = 0usize;
        let mut unique_constrained_count = 0usize;
        let mut custom_error_message_count = 0usize;
        let mut raw_types: IndexMap<String, usize> = IndexMap::new();

        for col in columns {
            if col.is_nullable {
                nullable_count += 1;
            } else {
                required_count += 1;
            }
            if col.min_length.is_some() || col.max_length.is_some() {
                length_constrained_count += 1;
            }
            if col.allowed_values.as_ref().is_some_and(|v| !v.is_empty()) {
                enum_constrained_count += 1;
            }
            if col.formats.as_ref().is_some_and(|f| !f.is_empty()) {
                format_constrained_count += 1;
            }
            if col.pattern.as_deref().is_some_and(|p| !p.is_empty()) {
                pattern_constrained_count += 1;
            }
            if col.min.is_some() || col.max.is_some() {
                range_constrained_count += 1;
            }
            if col.unique {
                unique_constrained_count += 1;
            }
            if col
                .error_message
                .as_ref()
                .is_some_and(|m| !m.trim().is_empty())
            {
                custom_error_message_count += 1;
            }
            let kind_key = col.kind.trim().to_ascii_lowercase();
            *raw_types.entry(kind_key).or_insert(0) += 1;
        }

        let mut sorted_types: Vec<(String, usize)> = raw_types.into_iter().collect();
        sorted_types.sort_by_key(|(name, count)| (Reverse(*count), name.clone()));
        let types_breakdown: IndexMap<String, usize> = sorted_types.into_iter().collect();

        Self {
            column_count: columns.len(),
            required_count,
            nullable_count,
            length_constrained_count,
            enum_constrained_count,
            format_constrained_count,
            pattern_constrained_count,
            range_constrained_count,
            unique_constrained_count,
            custom_error_message_count,
            types_breakdown,
        }
    }

    /// Total number of columns carrying length, enum, format, pattern, range, or unique constraints.
    pub fn total_constrained_rules(&self) -> usize {
        self.length_constrained_count
            + self.enum_constrained_count
            + self.format_constrained_count
            + self.pattern_constrained_count
            + self.range_constrained_count
            + self.unique_constrained_count
    }
}

/// Complete record for any discovered `*.json` template file (valid, empty, or invalid).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateEntry {
    pub id: String,
    pub display_name: String,
    pub status: TemplateStatus,
    pub source_file: String,
    pub source_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descriptor: Option<SpecDescriptor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<TemplateSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_content: Option<String>,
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

    #[test]
    fn spec_descriptor_and_template_summary_capture_full_metadata() {
        let mut cfg = FileConfig::new(
            "orders",
            ",",
            true,
            vec![
                ValidationConfig::new("Status", "String")
                    .with_index(2)
                    .with_nullable(false)
                    .with_allowed_values(vec!["OPEN".into(), "CLOSED".into()]),
                ValidationConfig::new("OrderId", "int")
                    .with_index(0)
                    .with_nullable(false)
                    .with_min_length(Some(1))
                    .with_max_length(Some(10))
                    .with_error_message("Must be integer"),
                ValidationConfig::new("OrderDate", "Date")
                    .with_index(1)
                    .with_nullable(true)
                    .with_formats(vec!["yyyy-MM-dd".into()]),
                ValidationConfig::new("Notes", "string")
                    .with_index(3)
                    .with_nullable(true)
                    .with_max_length(Some(100))
                    .with_error_message("   "),
            ],
        );
        cfg.has_footer = true;
        cfg.quoting = true;
        cfg.map_by_header = true;

        let path = std::path::Path::new("/tmp/specs/Orders_Spec.json");
        let desc = SpecDescriptor::from_file_config(&cfg, Some(path));
        assert!(desc.has_footer);
        assert!(desc.quoting);
        assert!(desc.map_by_header);
        assert_eq!(desc.source_file.as_deref(), Some("Orders_Spec.json"));
        assert_eq!(
            desc.source_path.as_deref(),
            Some("/tmp/specs/Orders_Spec.json")
        );
        assert_eq!(
            desc.columns.iter().map(|c| c.index).collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );

        let summary = TemplateSummary::from_columns(&desc.columns);
        assert_eq!(summary.column_count, 4);
        assert_eq!(summary.required_count, 2);
        assert_eq!(summary.nullable_count, 2);
        assert_eq!(summary.length_constrained_count, 2);
        assert_eq!(summary.enum_constrained_count, 1);
        assert_eq!(summary.format_constrained_count, 1);
        assert_eq!(summary.custom_error_message_count, 1);
        assert_eq!(summary.total_constrained_rules(), 4);
        assert_eq!(
            summary
                .types_breakdown
                .iter()
                .map(|(k, v)| (k.as_str(), *v))
                .collect::<Vec<_>>(),
            vec![("string", 2), ("date", 1), ("int", 1)]
        );
    }

    #[test]
    fn spec_descriptor_deserializes_legacy_json_without_new_fields() {
        let legacy = r#"{
            "fileType": "account",
            "delimiter": "|",
            "headerLine": true,
            "columns": []
        }"#;
        let desc: SpecDescriptor = serde_json::from_str(legacy).unwrap();
        assert!(!desc.has_footer);
        assert!(desc.source_file.is_none());
        assert!(desc.source_path.is_none());
    }
}
