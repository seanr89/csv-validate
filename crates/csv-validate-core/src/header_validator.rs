use std::collections::HashMap;

use crate::models::{FileConfig, RecordResult};

fn names_match(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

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

    /// Validates pre-split header fields using the specified header-mapping mode.
    fn validate_fields_with_mode(
        &self,
        line_count: u64,
        fields: &[&str],
        file_config: &FileConfig,
        _map_by_header: bool,
    ) -> Vec<RecordResult> {
        self.validate_fields(line_count, fields, file_config)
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
        self.validate_fields_with_mode(line_count, fields, file_config, file_config.map_by_header)
    }

    /// Validates pre-split header field slices with explicit `map_by_header` mode.
    pub fn validate_fields_with_mode(
        &self,
        line_count: u64,
        fields: &[&str],
        file_config: &FileConfig,
        map_by_header: bool,
    ) -> Vec<RecordResult> {
        let mut results = Vec::new();

        scan_for_null_or_extra_columns(
            line_count,
            file_config,
            &mut results,
            fields,
            file_config.validation_configs.len(),
        );

        let mut seen: HashMap<String, usize> = HashMap::new();

        for (field_index, field) in fields.iter().enumerate() {
            let expected_cfg = file_config
                .validation_configs
                .iter()
                .find(|v| v.index == field_index as i32);

            if !field.is_empty() {
                let norm = field.to_lowercase();
                if let Some(&first_index) = seen.get(&norm) {
                    let mut msg = format!(
                        "Duplicate header field '{field}' at index {field_index} (first seen at index {first_index})"
                    );
                    if !map_by_header
                        && let Some(exp) = expected_cfg
                        && !names_match(&exp.name, field)
                    {
                        msg.push_str(&format!("; expected '{}'", exp.name));
                    }
                    results.push(RecordResult::field(
                        line_count,
                        field_index as i32,
                        *field,
                        *field,
                        false,
                        Some(msg),
                    ));
                    continue;
                }
                seen.insert(norm, field_index);
            }

            if map_by_header {
                let found = file_config
                    .validation_configs
                    .iter()
                    .any(|v| names_match(&v.name, field));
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
            } else if let Some(exp) = expected_cfg {
                if !names_match(&exp.name, field) {
                    let msg = if let Some(other) = file_config
                        .validation_configs
                        .iter()
                        .find(|v| names_match(&v.name, field))
                    {
                        format!(
                            "Header field '{field}' at index {field_index} does not match expected column '{}' (defined at index {})",
                            exp.name, other.index
                        )
                    } else {
                        format!(
                            "Header field '{field}' not found in validation config (at index {field_index}; expected '{}')",
                            exp.name
                        )
                    };
                    results.push(RecordResult::field(
                        line_count,
                        field_index as i32,
                        *field,
                        *field,
                        false,
                        Some(msg),
                    ));
                }
            } else {
                let msg = if let Some(other) = file_config
                    .validation_configs
                    .iter()
                    .find(|v| names_match(&v.name, field))
                {
                    format!(
                        "Header field '{field}' at index {field_index} is an extra column (defined at index {})",
                        other.index
                    )
                } else {
                    format!(
                        "Header field '{field}' not found in validation config (at index {field_index})"
                    )
                };
                results.push(RecordResult::field(
                    line_count,
                    field_index as i32,
                    *field,
                    *field,
                    false,
                    Some(msg),
                ));
            }
        }

        if map_by_header {
            let mut sorted_cfgs: Vec<_> = file_config.validation_configs.iter().collect();
            sorted_cfgs.sort_by_key(|c| c.index);
            for cfg in sorted_cfgs {
                if !seen.contains_key(&cfg.name.to_lowercase()) {
                    results.push(RecordResult::field(
                        line_count,
                        cfg.index,
                        cfg.name.clone(),
                        "",
                        false,
                        Some(format!(
                            "Required header column '{}' (spec index {}) is missing from header",
                            cfg.name, cfg.index
                        )),
                    ));
                }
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

    fn validate_fields_with_mode(
        &self,
        line_count: u64,
        fields: &[&str],
        file_config: &FileConfig,
        map_by_header: bool,
    ) -> Vec<RecordResult> {
        HeaderValidator::validate_fields_with_mode(
            self,
            line_count,
            fields,
            file_config,
            map_by_header,
        )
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

    #[test]
    fn positional_mode_rejects_reordered_headers() {
        let hv = HeaderValidator::new();
        let cfg = sample_config(",");

        let errs = hv.validate(1, "Name,Id,Age", &cfg);
        assert_eq!(errs.len(), 2);
        assert!(errs.iter().any(|r| {
            r.field_index == Some(0)
                && r.field_name.as_deref() == Some("Name")
                && r.error_message
                    .as_deref()
                    .unwrap_or("")
                    .contains("does not match expected column 'Id' (defined at index 1)")
        }));
        assert!(errs.iter().any(|r| {
            r.field_index == Some(1)
                && r.field_name.as_deref() == Some("Id")
                && r.error_message
                    .as_deref()
                    .unwrap_or("")
                    .contains("does not match expected column 'Name' (defined at index 0)")
        }));
    }

    #[test]
    fn duplicate_headers_are_flagged_in_positional_and_mapped_modes() {
        let hv = HeaderValidator::new();
        let cfg = sample_config(",");

        // Same column count, duplicate header (mixed case)
        let dup_pos = hv.validate(1, "Id,id,Age", &cfg);
        assert!(dup_pos.iter().any(|r| {
            r.field_index == Some(1)
                && r.error_message
                    .as_deref()
                    .unwrap_or("")
                    .contains("Duplicate header field 'id' at index 1 (first seen at index 0)")
        }));

        // Extra duplicate column
        let dup_extra = hv.validate(1, "Id,Name,Age,Id", &cfg);
        assert!(dup_extra.iter().any(|r| {
            r.field_index == Some(3)
                && r.error_message
                    .as_deref()
                    .unwrap_or("")
                    .contains("Duplicate header field 'Id' at index 3 (first seen at index 0)")
        }));

        // Mapped mode also flags duplicates and missing required column
        let mut mapped_cfg = sample_config(",");
        mapped_cfg.map_by_header = true;
        let dup_mapped = hv.validate(1, "Id,id,Age", &mapped_cfg);
        assert!(dup_mapped.iter().any(|r| {
            r.error_message
                .as_deref()
                .unwrap_or("")
                .contains("Duplicate header field 'id' at index 1")
        }));
        assert!(dup_mapped.iter().any(|r| {
            r.field_name.as_deref() == Some("Name")
                && r.error_message
                    .as_deref()
                    .unwrap_or("")
                    .contains("Required header column 'Name' (spec index 1) is missing from header")
        }));
    }

    #[test]
    fn mapped_mode_allows_reordered_headers_and_rejects_unknown_or_missing() {
        let hv = HeaderValidator::new();
        let mut cfg = sample_config(",");
        cfg.map_by_header = true;

        assert!(hv.validate(1, "Age,Id,Name", &cfg).is_empty());
        assert!(hv.validate(1, "age,ID,name", &cfg).is_empty());

        let unknown = hv.validate(1, "Age,Id,Unknown", &cfg);
        assert!(unknown.iter().any(|r| {
            r.field_index == Some(2)
                && r.error_message
                    .as_deref()
                    .unwrap_or("")
                    .contains("Header field 'Unknown' not found in validation config (at index 2)")
        }));
        assert!(unknown.iter().any(|r| {
            r.field_name.as_deref() == Some("Name")
                && r.error_message
                    .as_deref()
                    .unwrap_or("")
                    .contains("Required header column 'Name' (spec index 1) is missing from header")
        }));
    }
}
