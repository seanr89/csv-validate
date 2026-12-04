use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use crate::header_validator::{HeaderValidator, HeaderValidatorTrait, split_fields};
use crate::models::{
    CURRENT_SCHEMA_VERSION, FileConfig, LineResult, RecordResult, ReportStats, Summary,
    ValidationConfig, ValidationOptions, ValidationProgress, ValidationReport,
};
use crate::rules::{
    AllowedValuesFieldRule, FieldRule, LengthFieldRule, RequiredFieldRule, RuleMessageFormatter,
    TypeFieldRule,
};
use crate::type_validator::{TypeValidator, TypeValidatorTrait};

const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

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
    ) -> io::Result<Vec<LineResult>> {
        let (results, truncated) = self.process_file_with_options(
            file_path.as_ref(),
            file_config,
            &ValidationOptions::default(),
            None,
            None,
        )?;
        populate_summary(summary, file_path.as_ref(), &results, truncated);
        Ok(results)
    }

    /// Streams and validates `file_path` against `file_config` using `options`,
    /// cooperative `cancel` flag, and optional incremental `on_progress` callback.
    ///
    /// Returns `(results, truncated)` where `truncated` is `true` if validation stopped
    /// early due to [`ValidationOptions::max_errors`] or cancellation.
    pub fn process_file_with_options(
        &self,
        file_path: impl AsRef<Path>,
        file_config: &FileConfig,
        options: &ValidationOptions,
        cancel: Option<&AtomicBool>,
        on_progress: Option<&mut dyn FnMut(ValidationProgress)>,
    ) -> io::Result<(Vec<LineResult>, bool)> {
        let path = file_path.as_ref();
        let use_quoting = options.quoting_override.unwrap_or(file_config.quoting);
        if use_quoting && file_config.delimiter.len() != 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "RFC-4180 quoting requires a single-byte ASCII delimiter, got '{}'",
                    file_config.delimiter
                ),
            ));
        }

        let use_map_by_header = options
            .map_by_header_override
            .unwrap_or(file_config.map_by_header);
        if use_map_by_header && !file_config.header_line {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Header-mapped column order requires headerLine: true",
            ));
        }

        let file = File::open(path)?;
        let total_bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
        let bytes_read = Arc::new(AtomicU64::new(0));
        let bom_reader = BomStrippingReader::new(file, Arc::clone(&bytes_read));

        let mut ctx = StreamContext {
            results: Vec::new(),
            lines_processed: 0,
            invalid_lines: 0,
            truncated: false,
            options,
            cancel,
            on_progress,
            bytes_read,
            total_bytes,
        };

        if ctx.is_cancelled() {
            ctx.truncated = true;
            ctx.emit_progress();
            return Ok((ctx.results, ctx.truncated));
        }

        if use_quoting {
            self.process_quoted_stream(bom_reader, file_config, use_map_by_header, &mut ctx)?;
        } else {
            self.process_unquoted_stream(bom_reader, file_config, use_map_by_header, &mut ctx)?;
        }

        if ctx.results.is_empty() && !ctx.truncated {
            ctx.results
                .push(LineResult::new(0, false, Some("File is empty".to_string())));
        } else {
            ctx.emit_progress();
        }

        Ok((ctx.results, ctx.truncated))
    }

    /// Validates `file_path` and constructs a complete [`ValidationReport`] with timing,
    /// file size, [`Summary`], and [`ReportStats`].
    pub fn validate_file_report(
        &self,
        file_path: impl AsRef<Path>,
        file_config: &FileConfig,
    ) -> io::Result<ValidationReport> {
        self.validate_file_report_with_options(
            file_path,
            file_config,
            &ValidationOptions::default(),
            None,
            None,
        )
    }

    /// Validates `file_path` with explicit [`ValidationOptions`], cancellation flag,
    /// and progress callback, returning a complete [`ValidationReport`].
    pub fn validate_file_report_with_options(
        &self,
        file_path: impl AsRef<Path>,
        file_config: &FileConfig,
        options: &ValidationOptions,
        cancel: Option<&AtomicBool>,
        on_progress: Option<&mut dyn FnMut(ValidationProgress)>,
    ) -> io::Result<ValidationReport> {
        let path = file_path.as_ref();
        let file_size_bytes = fs::metadata(path)?.len();
        let mut summary = Summary::new(0, 0, 0, extract_file_name(path));

        let started = Instant::now();
        let (lines, truncated) =
            self.process_file_with_options(path, file_config, options, cancel, on_progress)?;
        let duration_ms = started.elapsed().as_millis() as u64;

        populate_summary(Some(&mut summary), path, &lines, truncated);
        let mut stats = ReportStats::from_lines(&lines, file_config.header_line);
        stats.truncated = truncated;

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

    fn process_unquoted_stream<R: Read>(
        &self,
        reader: BomStrippingReader<R>,
        file_config: &FileConfig,
        use_map_by_header: bool,
        ctx: &mut StreamContext<'_, '_>,
    ) -> io::Result<()> {
        let mut buf_reader = BufReader::with_capacity(64 * 1024, reader);
        let mut line_buf = String::with_capacity(256);
        let mut line_count: u64 = 0;
        let mut column_mapping: Option<ColumnMapping> = None;

        loop {
            if ctx.is_cancelled() {
                ctx.truncated = true;
                break;
            }

            line_buf.clear();
            let read = buf_reader.read_line(&mut line_buf)?;
            if read == 0 {
                break;
            }

            line_count += 1;
            let trimmed_eol = line_buf.trim_end_matches('\n').trim_end_matches('\r');
            let is_header = file_config.header_line && line_count == 1;

            if !is_header && trimmed_eol.trim().is_empty() {
                // Blank lines (e.g. trailing newline or spacer lines) carry no record.
                continue;
            }

            if ctx.reached_max_errors() {
                ctx.truncated = true;
                break;
            }

            let line_result = if is_header {
                let fields = split_fields(trimmed_eol, &file_config.delimiter);
                if use_map_by_header {
                    column_mapping = Some(ColumnMapping::from_header_fields(&fields, file_config));
                }
                self.process_header_fields_with_mode(1, &fields, file_config, use_map_by_header)
            } else {
                self.process_line(
                    line_count,
                    trimmed_eol,
                    file_config,
                    column_mapping.as_ref(),
                )
            };
            ctx.push_result(line_result);

            ctx.lines_processed += 1;
            ctx.emit_progress();

            if ctx.is_cancelled() {
                ctx.truncated = true;
                break;
            }
        }

        Ok(())
    }

    fn process_quoted_stream<R: Read>(
        &self,
        reader: BomStrippingReader<R>,
        file_config: &FileConfig,
        use_map_by_header: bool,
        ctx: &mut StreamContext<'_, '_>,
    ) -> io::Result<()> {
        let delimiter_byte = file_config.delimiter.as_bytes()[0];
        let mut csv_reader = csv::ReaderBuilder::new()
            .delimiter(delimiter_byte)
            .has_headers(false)
            .flexible(true)
            .quoting(true)
            .from_reader(BufReader::with_capacity(64 * 1024, reader));

        let mut record = csv::StringRecord::new();
        let mut header_seen = false;
        let mut column_mapping: Option<ColumnMapping> = None;
        let mut any_record = false;
        let mut last_line: u64 = 0;
        let mut last_err_byte: Option<u64> = None;

        loop {
            if ctx.is_cancelled() {
                ctx.truncated = true;
                break;
            }

            match csv_reader.read_record(&mut record) {
                Ok(false) => break,
                Ok(true) => {
                    any_record = true;
                    let phys_line = record.position().map(|p| p.line()).unwrap_or(last_line + 1);
                    last_line = phys_line;

                    let fields: Vec<&str> = record.iter().collect();
                    let is_header = file_config.header_line && !header_seen;
                    if !is_header
                        && (fields.is_empty()
                            || (fields.len() == 1
                                && fields[0].trim().is_empty()
                                && file_config.validation_configs.len() > 1))
                    {
                        continue;
                    }

                    if ctx.reached_max_errors() {
                        ctx.truncated = true;
                        break;
                    }

                    let line_result = if is_header {
                        header_seen = true;
                        if use_map_by_header {
                            column_mapping =
                                Some(ColumnMapping::from_header_fields(&fields, file_config));
                        }
                        self.process_header_fields_with_mode(
                            phys_line,
                            &fields,
                            file_config,
                            use_map_by_header,
                        )
                    } else {
                        self.process_fields(
                            phys_line,
                            &fields,
                            file_config,
                            column_mapping.as_ref(),
                        )
                    };
                    ctx.push_result(line_result);

                    ctx.lines_processed += 1;
                    ctx.emit_progress();

                    if ctx.is_cancelled() {
                        ctx.truncated = true;
                        break;
                    }
                }
                Err(err) => {
                    if let csv::ErrorKind::Io(io_err) = err.kind() {
                        return Err(io::Error::new(io_err.kind(), io_err.to_string()));
                    }
                    any_record = true;
                    if ctx.reached_max_errors() {
                        ctx.truncated = true;
                        break;
                    }
                    let pos = err.position();
                    let line_num = pos.map(|p| p.line()).unwrap_or(last_line + 1);
                    last_line = line_num;
                    ctx.push_result(LineResult::new(
                        line_num,
                        false,
                        Some(format!("CSV parse error: {err}")),
                    ));
                    ctx.lines_processed += 1;
                    ctx.emit_progress();

                    let byte_pos = pos.map(|p| p.byte());
                    if byte_pos.is_some() && byte_pos == last_err_byte {
                        break;
                    }
                    last_err_byte = byte_pos;

                    if ctx.is_cancelled() {
                        ctx.truncated = true;
                        break;
                    }
                }
            }
        }

        if !any_record && !ctx.truncated {
            ctx.results
                .push(LineResult::new(0, false, Some("File is empty".to_string())));
        }

        Ok(())
    }

    fn process_header_fields_with_mode(
        &self,
        line_count: u64,
        fields: &[&str],
        file_config: &FileConfig,
        map_by_header: bool,
    ) -> LineResult {
        let header_errors = self.header_validator.validate_fields_with_mode(
            line_count,
            fields,
            file_config,
            map_by_header,
        );
        Self::wrap_header_result(line_count, header_errors)
    }

    fn wrap_header_result(line_count: u64, header_errors: Vec<RecordResult>) -> LineResult {
        if header_errors.is_empty() {
            LineResult::new(line_count, true, Some(String::new()))
        } else {
            let mut result =
                LineResult::new(line_count, false, Some("Header line is invalid".into()));
            result.add_record_results(header_errors);
            result
        }
    }

    fn process_line(
        &self,
        line_count: u64,
        line: &str,
        file_config: &FileConfig,
        column_mapping: Option<&ColumnMapping>,
    ) -> LineResult {
        if line.trim().is_empty() {
            return LineResult::new(line_count, false, Some("No fields found".into()));
        }

        let fields = split_fields(line, &file_config.delimiter);
        self.process_fields(line_count, &fields, file_config, column_mapping)
    }

    fn process_fields(
        &self,
        line_count: u64,
        fields: &[&str],
        file_config: &FileConfig,
        column_mapping: Option<&ColumnMapping>,
    ) -> LineResult {
        if fields.is_empty() {
            return LineResult::new(line_count, false, Some("No fields found".into()));
        }

        let mut result = LineResult::new(line_count, false, Some(String::new()));
        let mut extra_messages: Vec<String> = Vec::new();

        for (field_index, field) in fields.iter().enumerate() {
            let idx_i32 = field_index as i32;
            if let Some(mapping) = column_mapping {
                if field_index < mapping.by_file_index.len() {
                    if let Some(cfg_idx) = mapping.by_file_index[field_index] {
                        self.validate_field(
                            line_count,
                            idx_i32,
                            field,
                            &file_config.validation_configs[cfg_idx],
                            &mut result,
                        );
                    }
                } else {
                    let msg = format!("Field index {field_index} not found in validation configs");
                    extra_messages.push(msg.clone());
                    result.add_record_result(Some(RecordResult {
                        line_count,
                        field_index: Some(idx_i32),
                        field_name: None,
                        key: (*field).to_string(),
                        valid: false,
                        error_message: Some(msg),
                    }));
                }
            } else if let Some(validation_config) = file_config
                .validation_configs
                .iter()
                .find(|v| v.index == idx_i32)
            {
                self.validate_field(line_count, idx_i32, field, validation_config, &mut result);
            } else {
                let msg = format!("Field index {field_index} not found in validation configs");
                extra_messages.push(msg.clone());
                result.add_record_result(Some(RecordResult {
                    line_count,
                    field_index: Some(idx_i32),
                    field_name: None,
                    key: (*field).to_string(),
                    valid: false,
                    error_message: Some(msg),
                }));
            }
        }

        // Flag missing columns on short rows regardless of `is_nullable`.
        if let Some(mapping) = column_mapping {
            for (mapped_idx, maybe_cfg_idx) in mapping.by_file_index.iter().enumerate() {
                if mapped_idx >= fields.len()
                    && let Some(cfg_idx) = maybe_cfg_idx
                {
                    let missing_cfg = &file_config.validation_configs[*cfg_idx];
                    let mapped_i32 = mapped_idx as i32;
                    let detail = format!(
                        "Column is missing - row has {} column(s) but the specification expects at least {}",
                        fields.len(),
                        mapped_idx + 1
                    );
                    let msg = RuleMessageFormatter::format_error_message(
                        mapped_i32,
                        &missing_cfg.name,
                        "",
                        &detail,
                        missing_cfg.error_message.as_deref(),
                    );
                    result.add_record_result(Some(RecordResult::field(
                        line_count,
                        mapped_i32,
                        missing_cfg.name.clone(),
                        "",
                        false,
                        Some(msg),
                    )));
                }
            }
        } else {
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
        }

        if !extra_messages.is_empty() {
            result.message = Some(extra_messages.join("; "));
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

struct ColumnMapping {
    by_file_index: Vec<Option<usize>>,
}

impl ColumnMapping {
    fn from_header_fields(fields: &[&str], file_config: &FileConfig) -> Self {
        let mut seen = HashSet::new();
        let mut by_file_index = Vec::with_capacity(fields.len());
        for field in fields {
            let norm = field.to_lowercase();
            if !field.is_empty() && !seen.insert(norm) {
                by_file_index.push(None);
                continue;
            }
            let matched = file_config.validation_configs.iter().position(|cfg| {
                cfg.name.eq_ignore_ascii_case(field)
                    || cfg.name.to_lowercase() == field.to_lowercase()
            });
            by_file_index.push(matched);
        }
        Self { by_file_index }
    }
}

struct StreamContext<'a, 'b> {
    results: Vec<LineResult>,
    lines_processed: u64,
    invalid_lines: u64,
    truncated: bool,
    options: &'a ValidationOptions,
    cancel: Option<&'a AtomicBool>,
    on_progress: Option<&'b mut (dyn FnMut(ValidationProgress) + 'b)>,
    bytes_read: Arc<AtomicU64>,
    total_bytes: u64,
}

impl StreamContext<'_, '_> {
    fn is_cancelled(&self) -> bool {
        self.cancel.is_some_and(|c| c.load(Ordering::Relaxed))
    }

    fn reached_max_errors(&self) -> bool {
        self.options
            .max_errors
            .is_some_and(|max| self.invalid_lines >= max as u64)
    }

    fn push_result(&mut self, result: LineResult) {
        if !result.valid {
            self.invalid_lines += 1;
        }
        self.results.push(result);
    }

    fn emit_progress(&mut self) {
        if let Some(cb) = self.on_progress.as_deref_mut() {
            cb(ValidationProgress {
                lines_processed: self.lines_processed,
                bytes_read: self.bytes_read.load(Ordering::Relaxed),
                total_bytes: self.total_bytes,
                invalid_lines: self.invalid_lines,
                truncated: self.truncated,
            });
        }
    }
}

/// Streaming `Read` adapter that strips a leading UTF-8 BOM (`0xEF 0xBB 0xBF`)
/// once at stream start while tracking total raw bytes read from the source.
struct BomStrippingReader<R> {
    inner: R,
    probed: bool,
    pending: [u8; 3],
    pending_len: usize,
    pending_pos: usize,
    bytes_read: Arc<AtomicU64>,
}

impl<R: Read> BomStrippingReader<R> {
    fn new(inner: R, bytes_read: Arc<AtomicU64>) -> Self {
        Self {
            inner,
            probed: false,
            pending: [0; 3],
            pending_len: 0,
            pending_pos: 0,
            bytes_read,
        }
    }
}

impl<R: Read> Read for BomStrippingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }

        if !self.probed {
            let mut filled = 0;
            while filled < UTF8_BOM.len() {
                match self.inner.read(&mut self.pending[filled..]) {
                    Ok(0) => break,
                    Ok(n) => filled += n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            }
            self.bytes_read.fetch_add(filled as u64, Ordering::Relaxed);
            self.probed = true;
            if filled == UTF8_BOM.len() && self.pending == UTF8_BOM {
                self.pending_pos = UTF8_BOM.len();
                self.pending_len = UTF8_BOM.len();
            } else {
                self.pending_pos = 0;
                self.pending_len = filled;
            }
        }

        if self.pending_pos < self.pending_len {
            let avail = self.pending_len - self.pending_pos;
            let count = avail.min(buf.len());
            buf[..count].copy_from_slice(&self.pending[self.pending_pos..self.pending_pos + count]);
            self.pending_pos += count;
            return Ok(count);
        }

        let n = self.inner.read(buf)?;
        self.bytes_read.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

fn extract_file_name(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    Path::new(&raw)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or(raw)
}

fn populate_summary(
    summary: Option<&mut Summary>,
    file_path: &Path,
    results: &[LineResult],
    truncated: bool,
) {
    let Some(summary) = summary else { return };
    summary.file_name = extract_file_name(file_path);
    summary.total_records = results.len() as u64;
    summary.valid_records = results.iter().filter(|r| r.valid).count() as u64;
    summary.invalid_records = results.iter().filter(|r| !r.valid).count() as u64;
    summary.processed_at = Some(chrono::Local::now().to_rfc3339());
    summary.truncated = truncated;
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

    #[test]
    fn utf8_bom_stripped_on_header_and_headerless_and_bom_only_is_empty() {
        let svc = ValidatorService::new();

        // BOM before header row
        let (_d1, bom_header) = write_temp_csv("\u{FEFF}Id,Name\n1,Alice\n");
        let mut cfg = FileConfig::new(
            "test",
            ",",
            true,
            vec![
                ValidationConfig::new("Id", "int").with_index(0),
                ValidationConfig::new("Name", "string").with_index(1),
            ],
        );
        let rep1 = svc.validate_file_report(&bom_header, &cfg).unwrap();
        let stats1 = rep1.stats.unwrap();
        assert!(stats1.header_valid);
        assert_eq!(stats1.invalid_lines, 0);

        // BOM before first data row (headerLine: false)
        cfg.header_line = false;
        let (_d2, bom_data) = write_temp_csv("\u{FEFF}42,Bob\n");
        let rep2 = svc.validate_file_report(&bom_data, &cfg).unwrap();
        let stats2 = rep2.stats.unwrap();
        assert_eq!(stats2.data_lines, 1);
        assert_eq!(stats2.invalid_lines, 0);

        // BOM-only file behaves as empty
        let (_d3, bom_only) = write_temp_csv("\u{FEFF}");
        let res3 = svc.process_file_with_config(&bom_only, &cfg, None).unwrap();
        assert_eq!(res3.len(), 1);
        assert_eq!(res3[0].line_count, 0);
        assert!(!res3[0].valid);
        assert_eq!(res3[0].message.as_deref(), Some("File is empty"));

        // BOM works with RFC-4180 quoting enabled too
        cfg.header_line = true;
        cfg.quoting = true;
        let rep4 = svc.validate_file_report(&bom_header, &cfg).unwrap();
        assert_eq!(rep4.stats.unwrap().invalid_lines, 0);
    }

    #[test]
    fn rfc4180_quoting_handles_delimiters_escaped_quotes_multiline_and_headers() {
        let csv_data = "\
\"Id\",\"Name, Title\",\"Notes\"
1,\"Doe, \"\"Jane\"\"\",\"first line
second line\"
2,Plain,bad_int_next
";
        let (_dir, path) = write_temp_csv(csv_data);
        let mut cfg = FileConfig::new(
            "test",
            ",",
            true,
            vec![
                ValidationConfig::new("Id", "int").with_index(0),
                ValidationConfig::new("Name, Title", "string").with_index(1),
                ValidationConfig::new("Notes", "string").with_index(2),
            ],
        );
        cfg.quoting = true;

        let svc = ValidatorService::new();
        let rep = svc.validate_file_report(&path, &cfg).unwrap();
        let stats = rep.stats.unwrap();
        assert!(stats.header_valid);
        assert_eq!(stats.data_lines, 2);
        assert_eq!(stats.invalid_lines, 0);
        // Header is line 1, multiline record starts at physical line 2 (spans lines 2..=3),
        // third record starts at physical line 4.
        let line_nums: Vec<u64> = rep.lines.iter().map(|l| l.line_count).collect();
        assert_eq!(line_nums, vec![1, 2, 4]);

        // Also test quoting_override when spec quoting == false
        cfg.quoting = false;
        let opts = ValidationOptions {
            quoting_override: Some(true),
            ..Default::default()
        };
        let rep_override = svc
            .validate_file_report_with_options(&path, &cfg, &opts, None, None)
            .unwrap();
        assert_eq!(rep_override.stats.unwrap().invalid_lines, 0);
    }

    #[test]
    fn rfc4180_quoting_preserves_short_row_and_blank_line_rules() {
        // Both empty blank lines (\n) and whitespace-only lines are skipped;
        // short rows still fail even when trailing columns are nullable.
        let csv_data = "Id,Note\n1,\"\"\n\n   \n2\n";
        let (_dir, path) = write_temp_csv(csv_data);
        let mut cfg = FileConfig::new(
            "test",
            ",",
            true,
            vec![
                ValidationConfig::new("Id", "int").with_index(0),
                ValidationConfig::new("Note", "string")
                    .with_index(1)
                    .with_nullable(true),
            ],
        );
        cfg.quoting = true;

        let svc = ValidatorService::new();
        let rep = svc.validate_file_report(&path, &cfg).unwrap();
        assert_eq!(rep.lines.len(), 3); // header + 2 data rows
        assert!(rep.lines[0].valid);
        assert!(rep.lines[1].valid); // explicit "" empty nullable field passes
        assert!(!rep.lines[2].valid); // short row fails even though Note is nullable
    }

    #[test]
    fn rfc4180_quoting_rejects_multibyte_delimiter() {
        let (_dir, path) = write_temp_csv("A§B\n1§2\n");
        let mut cfg = FileConfig::new(
            "test",
            "§",
            true,
            vec![
                ValidationConfig::new("A", "int").with_index(0),
                ValidationConfig::new("B", "int").with_index(1),
            ],
        );
        cfg.quoting = true;

        let err = ValidatorService::new()
            .validate_file_report(&path, &cfg)
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(err.to_string().contains("single-byte ASCII delimiter"));
    }

    #[test]
    fn max_errors_truncates_only_when_more_rows_remain() {
        let (_dir, path) = write_temp_csv("Id\nbad1\n10\nbad2\nbad3\n20\n");
        let cfg = FileConfig::new(
            "test",
            ",",
            true,
            vec![ValidationConfig::new("Id", "int").with_index(0)],
        );
        let svc = ValidatorService::new();

        // Stop after 2 errors while more rows remain -> truncated = true
        let opts = ValidationOptions {
            max_errors: Some(2),
            ..Default::default()
        };
        let rep = svc
            .validate_file_report_with_options(&path, &cfg, &opts, None, None)
            .unwrap();
        let stats = rep.stats.unwrap();
        assert!(stats.truncated);
        assert_eq!(stats.invalid_lines, 2);
        assert!(rep.summary.unwrap().truncated);

        // Error cap equal to total errors with no further data rows -> truncated = false
        let (_d_exact, exact_path) = write_temp_csv("Id\nbad1\n10\nbad2\nbad3\n\n");
        let opts_exact = ValidationOptions {
            max_errors: Some(3),
            ..Default::default()
        };
        let rep_exact = svc
            .validate_file_report_with_options(&exact_path, &cfg, &opts_exact, None, None)
            .unwrap();
        let stats_exact = rep_exact.stats.unwrap();
        assert!(!stats_exact.truncated);
        assert_eq!(stats_exact.invalid_lines, 3);
    }

    #[test]
    fn cancellation_stops_streaming_and_marks_truncated() {
        use std::io::Write as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("many.csv");
        {
            let mut f = io::BufWriter::new(File::create(&path).unwrap());
            writeln!(f, "Id").unwrap();
            for i in 1..=500 {
                writeln!(f, "{i}").unwrap();
            }
        }
        let cfg = FileConfig::new(
            "test",
            ",",
            true,
            vec![ValidationConfig::new("Id", "int").with_index(0)],
        );
        let cancel = AtomicBool::new(false);
        let mut seen = 0u64;
        let rep = ValidatorService::new()
            .validate_file_report_with_options(
                &path,
                &cfg,
                &ValidationOptions::default(),
                Some(&cancel),
                Some(&mut |p| {
                    seen = p.lines_processed;
                    if p.lines_processed >= 25 {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }),
            )
            .unwrap();
        let stats = rep.stats.unwrap();
        assert!(stats.truncated);
        assert!(seen >= 25);
        assert!(stats.total_lines < 501);
    }

    #[test]
    fn streaming_large_file_reports_monotonic_progress() {
        use std::io::Write as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("large_100k.csv");
        {
            let mut f = io::BufWriter::new(File::create(&path).unwrap());
            writeln!(f, "Id,Code").unwrap();
            for i in 0..100_000u64 {
                writeln!(f, "{i},ABC").unwrap();
            }
        }
        let cfg = FileConfig::new(
            "test",
            ",",
            true,
            vec![
                ValidationConfig::new("Id", "int").with_index(0),
                ValidationConfig::new("Code", "string")
                    .with_index(1)
                    .with_min_length(Some(3))
                    .with_max_length(Some(3)),
            ],
        );

        let cancel = AtomicBool::new(false);
        let mut last_lines = 0u64;
        let mut last_bytes = 0u64;
        let mut callbacks = 0u64;
        let rep = ValidatorService::new()
            .validate_file_report_with_options(
                &path,
                &cfg,
                &ValidationOptions::default(),
                Some(&cancel),
                Some(&mut |p| {
                    assert!(p.lines_processed >= last_lines);
                    assert!(p.bytes_read >= last_bytes);
                    last_lines = p.lines_processed;
                    last_bytes = p.bytes_read;
                    callbacks += 1;
                }),
            )
            .unwrap();

        let stats = rep.stats.unwrap();
        assert!(!stats.truncated);
        assert_eq!(stats.data_lines, 100_000);
        assert_eq!(stats.invalid_lines, 0);
        assert_eq!(last_lines, 100_001);
        assert_eq!(last_bytes, rep.file_size_bytes);
        assert!(callbacks > 100_000);
    }

    #[test]
    fn extra_columns_preserve_earlier_field_errors_and_report_all_extra_columns() {
        let (_dir, path) = write_temp_csv("not_an_int,B,EXTRA1,EXTRA2\n");
        let cfg = FileConfig::new(
            "test",
            ",",
            false,
            vec![
                ValidationConfig::new("Col1", "int").with_index(0),
                ValidationConfig::new("Col2", "string").with_index(1),
            ],
        );
        let svc = ValidatorService::new();
        let results = svc.process_file_with_config(&path, &cfg, None).unwrap();
        assert!(!results[0].valid);

        let line_msg = results[0].message.as_deref().unwrap();
        assert!(line_msg.contains("Field index 2 not found in validation configs"));
        assert!(line_msg.contains("Field index 3 not found in validation configs"));

        let failing: Vec<_> = results[0].records().iter().filter(|r| !r.valid).collect();
        assert_eq!(failing.len(), 3);
        assert_eq!(failing[0].field_index, Some(0));
        assert_eq!(failing[0].field_name.as_deref(), Some("Col1"));
        assert_eq!(failing[1].field_index, Some(2));
        assert_eq!(failing[1].key, "EXTRA1");
        assert_eq!(failing[2].field_index, Some(3));
        assert_eq!(failing[2].key, "EXTRA2");
    }

    #[test]
    fn header_mapped_mode_validates_reordered_unquoted_and_quoted_csvs() {
        let csv_data =
            "Amount,Id,Note\n12.50,101,ok\nbad_dec,102,fine\n9.99,103\n1.00,104,ok,EXTRA\n";
        let (_dir, path) = write_temp_csv(csv_data);

        let mut cfg = FileConfig::new(
            "test",
            ",",
            true,
            vec![
                ValidationConfig::new("Id", "int").with_index(0),
                ValidationConfig::new("Note", "string")
                    .with_index(1)
                    .with_nullable(true),
                ValidationConfig::new("Amount", "decimal").with_index(2),
            ],
        );
        cfg.map_by_header = true;

        let svc = ValidatorService::new();
        let rep = svc.validate_file_report(&path, &cfg).unwrap();
        let stats = rep.stats.as_ref().unwrap();
        assert!(stats.header_valid);
        assert_eq!(stats.data_lines, 4);
        assert_eq!(stats.invalid_lines, 3);

        // Row 1 (line 2): valid reordered row
        assert!(rep.lines[1].valid);

        // Row 2 (line 3): invalid decimal on Amount at file index 0
        let bad_amount = rep.lines[2].records().iter().find(|r| !r.valid).unwrap();
        assert_eq!(bad_amount.field_index, Some(0));
        assert_eq!(bad_amount.field_name.as_deref(), Some("Amount"));
        assert_eq!(bad_amount.key, "bad_dec");

        // Row 3 (line 4): short row missing Note at mapped file index 2
        let short_rec = rep.lines[3].records().iter().find(|r| !r.valid).unwrap();
        assert_eq!(short_rec.field_index, Some(2));
        assert_eq!(short_rec.field_name.as_deref(), Some("Note"));
        assert!(
            short_rec
                .error_message
                .as_deref()
                .unwrap()
                .to_lowercase()
                .contains("missing")
        );

        // Row 4 (line 5): extra column at index 3
        let extra_rec = rep.lines[4].records().iter().find(|r| !r.valid).unwrap();
        assert_eq!(extra_rec.field_index, Some(3));
        assert_eq!(extra_rec.key, "EXTRA");

        // Also test via quoting + map_by_header_override
        cfg.map_by_header = false;
        let (_dir_q, quoted_path) = write_temp_csv(
            "\"Amount\",\"Id\",\"Note\"\n12.50,101,\"hello, world\"\n\"bad\",102,\"ok\"\n",
        );
        let opts = ValidationOptions {
            quoting_override: Some(true),
            map_by_header_override: Some(true),
            ..Default::default()
        };
        let rep_q = svc
            .validate_file_report_with_options(&quoted_path, &cfg, &opts, None, None)
            .unwrap();
        let stats_q = rep_q.stats.unwrap();
        assert!(stats_q.header_valid);
        assert_eq!(stats_q.invalid_lines, 1);
        let q_err = rep_q.lines[2].records().iter().find(|r| !r.valid).unwrap();
        assert_eq!(q_err.field_index, Some(0));
        assert_eq!(q_err.field_name.as_deref(), Some("Amount"));
    }

    #[test]
    fn header_mapped_mode_rejects_headerless_spec() {
        let (_dir, path) = write_temp_csv("1,abc\n");
        let mut cfg = FileConfig::new(
            "test",
            ",",
            false,
            vec![
                ValidationConfig::new("Id", "int").with_index(0),
                ValidationConfig::new("Name", "string").with_index(1),
            ],
        );
        cfg.map_by_header = true;

        let err = ValidatorService::new()
            .validate_file_report(&path, &cfg)
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(err.to_string().contains("headerLine: true"));
    }
}
