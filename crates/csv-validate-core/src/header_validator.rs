use crate::models::{FileConfig, RecordResult};

/// Splits a delimited line into fields, matching `string.Split(delimiter)` in .NET.
pub fn split_fields<'a>(line: &'a str, delimiter: &str) -> Vec<&'a str> {
    if delimiter.is_empty() {
        vec![line]
    } else {
        line.split(delimiter).collect()
    }
}

/// Scans header fields against `expected_count`, adding a line-level [`RecordResult`]
/// when columns are missing or extra.
pub fn scan_for_null_or_extra_columns(
    line_count: u64,
    file_config: &FileConfig,
    results: &mut Vec<RecordResult>,
    fields: &[&str],
    expected_count: usize,
) {
    if fields.len() < expected_count {
        let missing = expected_count - fields.len();
        results.push(RecordResult::line(
            line_count,
            fields.join(&file_config.delimiter),
            false,
            Some(format!("Header is missing {missing} column(s)")),
        ));
    } else if fields.len() > expected_count {
        let extra = fields.len() - expected_count;
        results.push(RecordResult::line(
            line_count,
            fields.join(&file_config.delimiter),
            false,
            Some(format!("Header has {extra} extra column(s)")),
        ));
    }
}

/// Abstraction for header line validation.
pub trait HeaderValidatorTrait: Send + Sync {
    fn validate(&self, line_count: u64, line: &str, file_config: &FileConfig) -> Vec<RecordResult>;

    /// Validates pre-split header fields (e.g., from an RFC-4180 CSV parser).
    fn validate_fields(
        &self,
        line_count: u64,
        fields: &[&str],
        file_config: &FileConfig,
    ) -> Vec<RecordResult> {
        let joined = fields.join(&file_config.delimiter);
        self.validate(line_count, &joined, file_config)
    }
}

/// Validates delimited header lines against a [`FileConfig`] specification.
#[derive(Debug, Default, Clone, Copy)]
pub struct HeaderValidator;

impl HeaderValidator {
    pub fn new() -> Self {
        Self
    }

    pub fn validate(
        &self,
        line_count: u64,
        line: &str,
        file_config: &FileConfig,
    ) -> Vec<RecordResult> {
        let fields = split_fields(line, &file_config.delimiter);
        self.validate_fields(line_count, &fields, file_config)
    }

    /// Validates pre-split header field slices without re-splitting on delimiters.
    pub fn validate_fields(
        &self,
        line_count: u64,
        fields: &[&str],
        file_config: &FileConfig,
    ) -> Vec<RecordResult> {
        let mut results = Vec::new();

        scan_for_null_or_extra_columns(
            line_count,
            file_config,
            &mut results,
            fields,
            file_config.validation_configs.len(),
        );

        for (field_index, field) in fields.iter().enumerate() {
            let found = file_config.validation_configs.iter().any(|v| {
                v.name.eq_ignore_ascii_case(field) || v.name.to_lowercase() == field.to_lowercase()
            });
            if !found {
                results.push(RecordResult::field(
                    line_count,
                    field_index as i32,
                    *field,
                    *field,
                    false,
                    Some(format!(
                        "Header field '{field}' not found in validation config (at index {field_index})"
                    )),
                ));
            }
        }

        results
    }
}

impl HeaderValidatorTrait for HeaderValidator {
    fn validate(&self, line_count: u64, line: &str, file_config: &FileConfig) -> Vec<RecordResult> {
        HeaderValidator::validate(self, line_count, line, file_config)
    }

    fn validate_fields(
        &self,
        line_count: u64,
        fields: &[&str],
        file_config: &FileConfig,
    ) -> Vec<RecordResult> {
        HeaderValidator::validate_fields(self, line_count, fields, file_config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ValidationConfig;

    fn sample_config(delimiter: &str) -> FileConfig {
        FileConfig::new(
            "test",
            delimiter,
            true,
            vec![
                ValidationConfig::new("Id", "int").with_index(0),
                ValidationConfig::new("Name", "string").with_index(1),
                ValidationConfig::new("Age", "int").with_index(2),
            ],
        )
    }

    #[test]
    fn scan_missing_columns_adds_correct_error() {
        let cfg = FileConfig::new("test", ",", true, vec![]);
        let mut results = Vec::new();
        scan_for_null_or_extra_columns(10, &cfg, &mut results, &["Col1"], 3);
        assert_eq!(results.len(), 1);
        assert!(!results[0].valid);
        assert_eq!(results[0].line_count, 10);
        assert_eq!(results[0].key, "Col1");
        assert_eq!(
            results[0].error_message.as_deref(),
            Some("Header is missing 2 column(s)")
        );
    }

    #[test]
    fn scan_extra_columns_adds_correct_error() {
        let cfg = FileConfig::new("test", ",", true, vec![]);
        let mut results = Vec::new();
        scan_for_null_or_extra_columns(15, &cfg, &mut results, &["Col1", "Col2", "Col3"], 2);
        assert_eq!(results.len(), 1);
        assert!(!results[0].valid);
        assert_eq!(
            results[0].error_message.as_deref(),
            Some("Header has 1 extra column(s)")
        );
    }

    #[test]
    fn scan_exact_columns_produces_no_errors() {
        let cfg = FileConfig::new("test", ",", true, vec![]);
        let mut results = Vec::new();
        scan_for_null_or_extra_columns(20, &cfg, &mut results, &["Col1", "Col2", "Col3"], 3);
        assert!(results.is_empty());
    }

    #[test]
    fn scan_uses_delimiter_from_file_config() {
        for delim in [",", ";", "|", "\t"] {
            let cfg = FileConfig::new("test", delim, true, vec![]);
            let mut results = Vec::new();
            scan_for_null_or_extra_columns(1, &cfg, &mut results, &["Col1", "Col2"], 3);
            assert_eq!(results[0].key, format!("Col1{delim}Col2"));
        }
    }

    #[test]
    fn validate_header_with_missing_extra_and_mismatched_columns() {
        let hv = HeaderValidator::new();
        let cfg = sample_config(",");

        let missing = hv.validate(1, "Id,Name", &cfg);
        assert!(missing.iter().any(|r| {
            r.error_message
                .as_deref()
                .unwrap_or("")
                .contains("Header is missing 1 column(s)")
        }));

        let extra = hv.validate(1, "Id,Name,Age,Extra", &cfg);
        assert!(extra.iter().any(|r| {
            r.error_message
                .as_deref()
                .unwrap_or("")
                .contains("Header has 1 extra column(s)")
        }));

        let mismatch = hv.validate(1, "Id,FullName,Age", &cfg);
        assert!(mismatch.iter().any(|r| {
            r.error_message
                .as_deref()
                .unwrap_or("")
                .contains("Header field 'FullName' not found in validation config")
        }));
    }

    #[test]
    fn validate_valid_and_empty_headers() {
        let hv = HeaderValidator::new();
        let cfg = sample_config(",");

        assert!(hv.validate(1, "Id,Name,Age", &cfg).is_empty());
        assert!(hv.validate(1, "id,NAME,age", &cfg).is_empty());

        let empty = hv.validate(1, "", &cfg);
        assert!(empty.iter().any(|r| {
            r.error_message
                .as_deref()
                .unwrap_or("")
                .contains("Header is missing 2 column(s)")
        }));
    }
}
