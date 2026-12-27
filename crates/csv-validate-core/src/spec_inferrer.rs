use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;

use serde::Serialize;
use serde_json::Serializer;
use serde_json::ser::PrettyFormatter;

use crate::date_format::parse_dotnet_datetime_exact;
use crate::header_validator::split_fields;
use crate::models::{FileConfig, ValidationConfig};
use crate::type_validator::TypeValidator;

const DELIMITER_CANDIDATES: [&str; 4] = [",", "|", "\t", ";"];
const SAMPLE_PROBE_LINES: usize = 50;

const DATE_CANDIDATES: [&str; 5] = [
    "yyyy-MM-dd",
    "MM/dd/yyyy",
    "dd/MM/yyyy",
    "yyyy/MM/dd",
    "dd-MMM-yyyy",
];

const DATETIME_CANDIDATES: [&str; 8] = [
    "yyyy-MM-dd HH:mm:ss",
    "MM/dd/yyyy HH:mm:ss",
    "dd/MM/yyyy HH:mm:ss",
    "yyyy-MM-ddTHH:mm:ss",
    "yyyy-MM-ddTHH:mm:ssZ",
    "yyyy-MM-ddTHH:mm:ssK",
    "yyyy-MM-ddTHH:mm:ss.fffZ",
    "yyyy-MM-ddTHH:mm:ss.fffzzz",
];

/// Options controlling starter specification inference from a sample delimited file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecInferOptions {
    /// Override `fileType` (defaults to a sanitized lowercase version of the input file stem).
    pub file_type: Option<String>,
    /// Override field delimiter (auto-detected from `,`, `|`, `\t`, `;` when `None`).
    pub delimiter: Option<String>,
    /// Whether the first record is a header row (defaults to `true`).
    pub header_line: bool,
    /// Override RFC-4180 CSV quoting detection (`None` auto-detects).
    pub quoting: Option<bool>,
    /// Maximum number of data rows to inspect (`None` inspects all rows).
    pub max_rows: Option<usize>,
    /// Emit observed `minLength`/`maxLength` bounds on inferred columns (defaults to `true`).
    pub include_length_bounds: bool,
    /// Default `isNullable` for columns even when no empty values were observed,
    /// including header-only CSVs (defaults to `false`).
    pub default_nullable: bool,
    /// When `Some(max_distinct)`, infer `allowedValues` for string columns having
    /// `1..=max_distinct` distinct non-empty values (defaults to `None`).
    pub infer_allowed_values_max_distinct: Option<usize>,
    /// Set `mapByHeader: true` on the generated specification (requires `header_line: true`; defaults to `false`).
    pub map_by_header: bool,
    /// Set `hasFooter: true` on the generated specification (defaults to `false`).
    pub has_footer: bool,
}

impl Default for SpecInferOptions {
    fn default() -> Self {
        Self {
            file_type: None,
            delimiter: None,
            header_line: true,
            quoting: None,
            max_rows: None,
            include_length_bounds: true,
            default_nullable: false,
            infer_allowed_values_max_distinct: None,
            map_by_header: false,
            has_footer: false,
        }
    }
}

/// Infers a starter [`FileConfig`] specification by inspecting a sample delimited file.
pub fn infer_spec_from_file(
    path: impl AsRef<Path>,
    options: &SpecInferOptions,
) -> io::Result<FileConfig> {
    if options.max_rows == Some(0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "max_rows must be >= 1",
        ));
    }
    if options.infer_allowed_values_max_distinct == Some(0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "infer_allowed_values_max_distinct must be >= 1",
        ));
    }
    if options.map_by_header && !options.header_line {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "map_by_header requires header_line to be true",
        ));
    }

    let path = path.as_ref();
    let sample_lines = read_sample_lines(path, SAMPLE_PROBE_LINES)?;
    if sample_lines.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Input file is empty",
        ));
    }

    let delimiter = match options.delimiter.as_deref() {
        Some(d) => {
            if d.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Delimiter cannot be empty",
                ));
            }
            d.to_string()
        }
        None => detect_delimiter(&sample_lines),
    };

    let quoting = options.quoting.unwrap_or_else(|| {
        delimiter.len() == 1
            && sample_lines
                .iter()
                .any(|line| line_uses_rfc4180_quoting(line, delimiter.as_bytes()[0]))
    });

    if quoting && delimiter.len() != 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("RFC-4180 quoting requires a single-byte ASCII delimiter, got '{delimiter}'"),
        ));
    }

    let file = File::open(path)?;
    let reader = BomReader::new(file);

    let (raw_names, stats) = if quoting {
        scan_quoted_records(reader, delimiter.as_bytes()[0], options)?
    } else {
        scan_unquoted_records(reader, &delimiter, options)?
    };

    let col_count = raw_names.len().max(stats.len());
    if col_count == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Input file contains no columns",
        ));
    }

    let resolved_names = resolve_unique_column_names(&raw_names, col_count);
    let validation_configs: Vec<ValidationConfig> = resolved_names
        .into_iter()
        .enumerate()
        .map(|(idx, name)| {
            let col_stats = stats.get(idx).cloned().unwrap_or_default();
            col_stats.into_validation_config(idx as i32, name, options)
        })
        .collect();

    let file_type = resolve_file_type(path, options.file_type.as_deref());
    let mut config = FileConfig::new(
        file_type,
        delimiter,
        options.header_line,
        validation_configs,
    );
    config.quoting = quoting;
    config.map_by_header = options.map_by_header;
    config.has_footer = options.has_footer;
    Ok(config)
}

/// Formats an inferred [`FileConfig`] as 4-space indented JSON matching repository spec style.
pub fn format_inferred_spec_json(
    config: &FileConfig,
    schema_ref: Option<&str>,
) -> Result<String, serde_json::Error> {
    let serializable = SerializableFileConfig {
        schema: schema_ref,
        file_type: &config.file_type,
        delimiter: &config.delimiter,
        header_line: config.header_line,
        has_footer: config.has_footer,
        footer_config: config.footer_config.as_ref(),
        quoting: config.quoting,
        map_by_header: config.map_by_header,
        unique_keys: config.unique_keys.as_deref().filter(|g| !g.is_empty()),
        cross_field_rules: config
            .cross_field_rules
            .as_deref()
            .filter(|r| !r.is_empty()),
        validation_configs: config
            .validation_configs
            .iter()
            .map(|c| SerializableValidationConfig {
                name: &c.name,
                kind: &c.kind,
                index: c.index,
                is_nullable: c.is_nullable,
                min_length: c.min_length,
                max_length: c.max_length,
                allowed_values: c.allowed_values.as_deref().filter(|v| !v.is_empty()),
                formats: c.formats.as_deref().filter(|f| !f.is_empty()),
                pattern: c.pattern.as_deref().filter(|p| !p.is_empty()),
                min: c.min.as_deref(),
                max: c.max.as_deref(),
                unique: c.unique,
                error_message: c.error_message.as_deref().filter(|m| !m.trim().is_empty()),
            })
            .collect(),
    };

    let mut buf = Vec::new();
    let formatter = PrettyFormatter::with_indent(b"    ");
    let mut serializer = Serializer::with_formatter(&mut buf, formatter);
    serializable.serialize(&mut serializer)?;
    buf.push(b'\n');
    Ok(String::from_utf8(buf).expect("serde_json always emits valid UTF-8"))
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SerializableFileConfig<'a> {
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    schema: Option<&'a str>,
    file_type: &'a str,
    delimiter: &'a str,
    header_line: bool,
    #[serde(skip_serializing_if = "is_false")]
    has_footer: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    footer_config: Option<&'a crate::models::FooterConfig>,
    #[serde(skip_serializing_if = "is_false")]
    quoting: bool,
    #[serde(skip_serializing_if = "is_false")]
    map_by_header: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    unique_keys: Option<&'a [Vec<String>]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cross_field_rules: Option<&'a [crate::models::CrossFieldRuleConfig]>,
    validation_configs: Vec<SerializableValidationConfig<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SerializableValidationConfig<'a> {
    name: &'a str,
    #[serde(rename = "type")]
    kind: &'a str,
    index: i32,
    is_nullable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_length: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_length: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    allowed_values: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    formats: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pattern: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<&'a str>,
    #[serde(skip_serializing_if = "is_false")]
    unique: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_message: Option<&'a str>,
}

fn read_sample_lines(path: &Path, limit: usize) -> io::Result<Vec<String>> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(BomReader::new(file));
    let mut lines = Vec::new();
    let mut buf = String::new();

    while lines.len() < limit {
        buf.clear();
        if reader.read_line(&mut buf)? == 0 {
            break;
        }
        let trimmed = buf.trim_end_matches('\n').trim_end_matches('\r');
        if trimmed.trim().is_empty() {
            continue;
        }
        lines.push(trimmed.to_string());
    }

    Ok(lines)
}

fn detect_delimiter(sample_lines: &[String]) -> String {
    let mut best_consistent: Option<(usize, &str)> = None;
    let mut best_fallback: Option<(usize, usize, &str)> = None;

    for &cand in &DELIMITER_CANDIDATES {
        let counts: Vec<usize> = sample_lines
            .iter()
            .map(|l| count_unquoted_fields(l, cand))
            .collect();
        let first = counts[0];
        if first > 1 && counts.iter().all(|&c| c == first) {
            let replace = match best_consistent {
                None => true,
                Some((best_cols, _)) => first > best_cols,
            };
            if replace {
                best_consistent = Some((first, cand));
            }
        } else {
            let multi_col_lines = counts.iter().filter(|&&c| c > 1).count();
            let total_cols: usize = counts.iter().sum();
            if multi_col_lines > 0 {
                let replace = match best_fallback {
                    None => true,
                    Some((best_lines, best_total, _)) => {
                        (multi_col_lines, total_cols) > (best_lines, best_total)
                    }
                };
                if replace {
                    best_fallback = Some((multi_col_lines, total_cols, cand));
                }
            }
        }
    }

    best_consistent
        .map(|(_, d)| d)
        .or_else(|| best_fallback.map(|(_, _, d)| d))
        .unwrap_or(",")
        .to_string()
}

fn count_unquoted_fields(line: &str, delimiter: &str) -> usize {
    if delimiter.len() != 1 {
        return split_fields(line, delimiter).len();
    }
    let delim = delimiter.as_bytes()[0];
    let bytes = line.as_bytes();
    let mut count = 1usize;
    let mut in_quotes = false;
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'"' {
            if in_quotes && i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                i += 2;
                continue;
            }
            in_quotes = !in_quotes;
        } else if !in_quotes && bytes[i] == delim {
            count += 1;
        }
        i += 1;
    }

    count
}

fn line_uses_rfc4180_quoting(line: &str, delim: u8) -> bool {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut at_field_start = true;

    while i < bytes.len() {
        if at_field_start && bytes[i] == b'"' {
            let mut j = i + 1;
            while j < bytes.len() {
                if bytes[j] == b'"' {
                    if j + 1 < bytes.len() && bytes[j + 1] == b'"' {
                        j += 2;
                        continue;
                    }
                    if j + 1 == bytes.len() || bytes[j + 1] == delim {
                        return true;
                    }
                    break;
                }
                j += 1;
            }
        }
        at_field_start = bytes[i] == delim;
        i += 1;
    }

    false
}

fn scan_unquoted_records<R: Read>(
    reader: BomReader<R>,
    delimiter: &str,
    options: &SpecInferOptions,
) -> io::Result<(Vec<String>, Vec<ColumnStats>)> {
    let mut buf_reader = BufReader::with_capacity(64 * 1024, reader);
    let mut line_buf = String::with_capacity(256);
    let tv = TypeValidator::new();

    let mut raw_names: Option<Vec<String>> = None;
    let mut stats: Vec<ColumnStats> = Vec::new();
    let mut data_rows_seen = 0usize;

    loop {
        line_buf.clear();
        if buf_reader.read_line(&mut line_buf)? == 0 {
            break;
        }
        let trimmed = line_buf.trim_end_matches('\n').trim_end_matches('\r');
        if trimmed.trim().is_empty() {
            continue;
        }

        let fields = split_fields(trimmed, delimiter);
        if options.header_line && raw_names.is_none() {
            raw_names = Some(fields.iter().map(|s| (*s).to_string()).collect());
            stats.resize_with(fields.len(), ColumnStats::default);
            continue;
        }

        if raw_names.is_none() {
            raw_names = Some(Vec::new());
        }

        if let Some(max) = options.max_rows
            && data_rows_seen >= max
        {
            break;
        }

        if fields.len() > stats.len() {
            stats.resize_with(fields.len(), ColumnStats::default);
        }
        for (idx, field) in fields.iter().enumerate() {
            stats[idx].observe(field, &tv, options.infer_allowed_values_max_distinct);
        }
        data_rows_seen += 1;
    }

    Ok((raw_names.unwrap_or_default(), stats))
}

fn scan_quoted_records<R: Read>(
    reader: BomReader<R>,
    delimiter_byte: u8,
    options: &SpecInferOptions,
) -> io::Result<(Vec<String>, Vec<ColumnStats>)> {
    let mut csv_reader = csv::ReaderBuilder::new()
        .delimiter(delimiter_byte)
        .has_headers(false)
        .flexible(true)
        .quoting(true)
        .from_reader(BufReader::with_capacity(64 * 1024, reader));

    let tv = TypeValidator::new();
    let mut record = csv::StringRecord::new();
    let mut raw_names: Option<Vec<String>> = None;
    let mut stats: Vec<ColumnStats> = Vec::new();
    let mut data_rows_seen = 0usize;

    loop {
        match csv_reader.read_record(&mut record) {
            Ok(false) => break,
            Ok(true) => {
                let fields: Vec<&str> = record.iter().collect();
                let is_header = options.header_line && raw_names.is_none();
                if !is_header
                    && (fields.is_empty() || (fields.len() == 1 && fields[0].trim().is_empty()))
                {
                    continue;
                }

                if is_header {
                    raw_names = Some(fields.iter().map(|s| (*s).to_string()).collect());
                    stats.resize_with(fields.len(), ColumnStats::default);
                    continue;
                }

                if raw_names.is_none() {
                    raw_names = Some(Vec::new());
                }

                if let Some(max) = options.max_rows
                    && data_rows_seen >= max
                {
                    break;
                }

                if fields.len() > stats.len() {
                    stats.resize_with(fields.len(), ColumnStats::default);
                }
                for (idx, field) in fields.iter().enumerate() {
                    stats[idx].observe(field, &tv, options.infer_allowed_values_max_distinct);
                }
                data_rows_seen += 1;
            }
            Err(err) => {
                if let csv::ErrorKind::Io(io_err) = err.kind() {
                    return Err(io::Error::new(io_err.kind(), io_err.to_string()));
                }
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("CSV parse error: {err}"),
                ));
            }
        }
    }

    Ok((raw_names.unwrap_or_default(), stats))
}

fn resolve_unique_column_names(raw_names: &[String], col_count: usize) -> Vec<String> {
    let mut seen = HashSet::with_capacity(col_count);
    let mut out = Vec::with_capacity(col_count);

    for i in 0..col_count {
        let base = raw_names
            .get(i)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Column{i}"));

        let mut candidate = base.clone();
        if !seen.insert(candidate.to_lowercase()) {
            candidate = format!("{base}_{i}");
            let mut suffix = 2usize;
            while !seen.insert(candidate.to_lowercase()) {
                candidate = format!("{base}_{i}_{suffix}");
                suffix += 1;
            }
        }
        out.push(candidate);
    }

    out
}

fn resolve_file_type(path: &Path, override_name: Option<&str>) -> String {
    if let Some(name) = override_name.map(str::trim).filter(|s| !s.is_empty()) {
        return name.to_string();
    }

    let raw_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("sample")
        .trim()
        .to_ascii_lowercase();

    let sanitized: String = raw_stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();

    if sanitized.trim_matches('_').is_empty() {
        "sample".to_string()
    } else {
        sanitized
    }
}

#[derive(Debug, Clone)]
struct ColumnStats {
    saw_empty: bool,
    non_empty_count: usize,
    min_len: Option<usize>,
    max_len: Option<usize>,
    all_bool: bool,
    all_int: bool,
    all_decimal: bool,
    all_date: bool,
    all_datetime: bool,
    date_matches: [usize; DATE_CANDIDATES.len()],
    datetime_matches: [usize; DATETIME_CANDIDATES.len()],
    distinct_values: BTreeSet<String>,
    distinct_overflow: bool,
}

impl Default for ColumnStats {
    fn default() -> Self {
        Self {
            saw_empty: false,
            non_empty_count: 0,
            min_len: None,
            max_len: None,
            all_bool: true,
            all_int: true,
            all_decimal: true,
            all_date: true,
            all_datetime: true,
            date_matches: [0; DATE_CANDIDATES.len()],
            datetime_matches: [0; DATETIME_CANDIDATES.len()],
            distinct_values: BTreeSet::new(),
            distinct_overflow: false,
        }
    }
}

impl ColumnStats {
    fn observe(&mut self, field: &str, tv: &TypeValidator, allowed_values_limit: Option<usize>) {
        if field.is_empty() {
            self.saw_empty = true;
            return;
        }

        self.non_empty_count += 1;
        let char_len = field.chars().count();
        self.min_len = Some(self.min_len.map_or(char_len, |m| m.min(char_len)));
        self.max_len = Some(self.max_len.map_or(char_len, |m| m.max(char_len)));

        if let Some(limit) = allowed_values_limit
            && !self.distinct_overflow
        {
            self.distinct_values.insert(field.to_string());
            if self.distinct_values.len() > limit {
                self.distinct_overflow = true;
                self.distinct_values.clear();
            }
        }

        if self.all_bool && !tv.validate_bool(field) {
            self.all_bool = false;
        }
        if self.all_int && !tv.validate_int(field) {
            self.all_int = false;
        }
        if self.all_decimal && !tv.validate_decimal(field) {
            self.all_decimal = false;
        }

        if self.all_date {
            let mut matched_any = false;
            for (i, fmt) in DATE_CANDIDATES.iter().enumerate() {
                if parse_dotnet_datetime_exact(field, fmt) {
                    self.date_matches[i] += 1;
                    matched_any = true;
                }
            }
            if !matched_any {
                self.all_date = false;
            }
        }

        if self.all_datetime {
            let mut matched_any = false;
            for (i, fmt) in DATETIME_CANDIDATES.iter().enumerate() {
                if parse_dotnet_datetime_exact(field, fmt) {
                    self.datetime_matches[i] += 1;
                    matched_any = true;
                }
            }
            if !matched_any {
                self.all_datetime = false;
            }
        }
    }

    fn into_validation_config(
        self,
        index: i32,
        name: String,
        options: &SpecInferOptions,
    ) -> ValidationConfig {
        let (kind, formats) = if self.non_empty_count == 0 {
            ("string".to_string(), None)
        } else if self.all_bool {
            ("bool".to_string(), None)
        } else if self.all_int {
            ("int".to_string(), None)
        } else if self.all_decimal {
            ("decimal".to_string(), None)
        } else if self.all_date {
            (
                "date".to_string(),
                Some(select_formats(
                    &DATE_CANDIDATES,
                    &self.date_matches,
                    self.non_empty_count,
                )),
            )
        } else if self.all_datetime {
            (
                "datetime".to_string(),
                Some(select_formats(
                    &DATETIME_CANDIDATES,
                    &self.datetime_matches,
                    self.non_empty_count,
                )),
            )
        } else {
            ("string".to_string(), None)
        };

        let is_nullable = self.saw_empty || options.default_nullable;
        let (min_length, max_length) =
            if self.non_empty_count == 0 || !options.include_length_bounds {
                (None, None)
            } else {
                (
                    self.min_len.map(|v| v as i32),
                    self.max_len.map(|v| v as i32),
                )
            };

        let mut cfg = ValidationConfig::new(name.clone(), kind.clone())
            .with_index(index)
            .with_nullable(is_nullable)
            .with_min_length(min_length)
            .with_max_length(max_length)
            .with_error_message(format!("{name} must be a valid {kind}."));

        if let Some(fmts) = formats {
            cfg = cfg.with_formats(fmts);
        }

        if kind == "string"
            && options.infer_allowed_values_max_distinct.is_some()
            && self.non_empty_count > 0
            && !self.distinct_overflow
            && !self.distinct_values.is_empty()
        {
            cfg = cfg.with_allowed_values(self.distinct_values.into_iter().collect());
        }

        cfg
    }
}

fn select_formats(candidates: &[&str], counts: &[usize], total: usize) -> Vec<String> {
    if let Some((idx, _)) = counts
        .iter()
        .enumerate()
        .find(|(_, count)| **count == total)
    {
        return vec![candidates[idx].to_string()];
    }
    candidates
        .iter()
        .zip(counts.iter())
        .filter(|(_, count)| **count > 0)
        .map(|(fmt, _)| (*fmt).to_string())
        .collect()
}

const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

struct BomReader<R> {
    inner: R,
    probed: bool,
    pending: [u8; 3],
    pending_len: usize,
    pending_pos: usize,
}

impl<R: Read> BomReader<R> {
    fn new(inner: R) -> Self {
        Self {
            inner,
            probed: false,
            pending: [0; 3],
            pending_len: 0,
            pending_pos: 0,
        }
    }
}

impl<R: Read> Read for BomReader<R> {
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

        self.inner.read(buf)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::selector::SpecificationSelector;
    use crate::service::ValidatorService;

    fn write_sample(dir: &tempfile::TempDir, name: &str, body: &str) -> std::path::PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, body).unwrap();
        path
    }

    #[test]
    fn infers_all_supported_types_nullability_and_length_bounds() {
        let dir = tempfile::tempdir().unwrap();
        let csv = write_sample(
            &dir,
            "Sample_Data.csv",
            "\u{FEFF}Flag,Count,Amount,DueDate,CreatedAt,Notes\n\
             true,10,12.50,2025-01-15,2025-01-15T10:30:00Z,first\n\
             false,250,-4.75,2025-02-20,2025-02-20T08:00:00Z,\n",
        );

        let cfg = infer_spec_from_file(&csv, &SpecInferOptions::default()).unwrap();
        assert_eq!(cfg.file_type, "sample_data");
        assert_eq!(cfg.delimiter, ",");
        assert!(cfg.header_line);
        assert!(!cfg.quoting);
        assert_eq!(cfg.validation_configs.len(), 6);

        let flag = &cfg.validation_configs[0];
        assert_eq!(flag.kind, "bool");
        assert!(!flag.is_nullable);
        assert_eq!(flag.min_length, Some(4));
        assert_eq!(flag.max_length, Some(5));

        let count = &cfg.validation_configs[1];
        assert_eq!(count.kind, "int");
        assert_eq!(count.min_length, Some(2));
        assert_eq!(count.max_length, Some(3));

        let amount = &cfg.validation_configs[2];
        assert_eq!(amount.kind, "decimal");
        assert_eq!(amount.min_length, Some(5));
        assert_eq!(amount.max_length, Some(5));

        let due = &cfg.validation_configs[3];
        assert_eq!(due.kind, "date");
        assert_eq!(
            due.formats.as_deref(),
            Some(&["yyyy-MM-dd".to_string()][..])
        );

        let created = &cfg.validation_configs[4];
        assert_eq!(created.kind, "datetime");
        assert_eq!(
            created.formats.as_deref(),
            Some(&["yyyy-MM-ddTHH:mm:ssZ".to_string()][..])
        );

        let notes = &cfg.validation_configs[5];
        assert_eq!(notes.kind, "string");
        assert!(notes.is_nullable);
        assert_eq!(notes.min_length, Some(5));
        assert_eq!(notes.max_length, Some(5));

        // Round-trip through JSON formatting, SpecificationSelector, and ValidatorService.
        let json = format_inferred_spec_json(&cfg, Some("./spec.schema.json")).unwrap();
        let spec_dir = dir.path().join("specs");
        fs::create_dir_all(&spec_dir).unwrap();
        fs::write(spec_dir.join("Sample_Spec.json"), &json).unwrap();

        let selector = SpecificationSelector::from_directory(&spec_dir);
        assert!(
            selector.load_errors().is_empty(),
            "load errors: {:?}",
            selector.load_errors()
        );
        let loaded = selector.get_file_config("sample_data").unwrap();
        let report = ValidatorService::new()
            .validate_file_report(&csv, loaded)
            .unwrap();
        let stats = report.stats.unwrap();
        assert!(stats.header_valid);
        assert_eq!(stats.invalid_lines, 0);
    }

    #[test]
    fn detects_pipe_tab_semicolon_and_single_column_delimiters() {
        let dir = tempfile::tempdir().unwrap();

        let psv = write_sample(&dir, "pipe.psv", "A|B\n1|x\n2|yy\n");
        let tsv = write_sample(&dir, "tab.tsv", "A\tB\n1\tx\n2\tyy\n");
        let ssv = write_sample(&dir, "semi.csv", "A;B\n1;x\n2;yy\n");
        let single = write_sample(&dir, "single.csv", "OnlyCol\n1\n2\n");

        assert_eq!(
            infer_spec_from_file(&psv, &SpecInferOptions::default())
                .unwrap()
                .delimiter,
            "|"
        );
        assert_eq!(
            infer_spec_from_file(&tsv, &SpecInferOptions::default())
                .unwrap()
                .delimiter,
            "\t"
        );
        assert_eq!(
            infer_spec_from_file(&ssv, &SpecInferOptions::default())
                .unwrap()
                .delimiter,
            ";"
        );
        assert_eq!(
            infer_spec_from_file(&single, &SpecInferOptions::default())
                .unwrap()
                .delimiter,
            ","
        );
    }

    #[test]
    fn infers_quoted_csv_headerless_duplicates_mixed_dates_and_max_rows() {
        let dir = tempfile::tempdir().unwrap();

        // Quoted CSV with embedded commas and duplicate/blank headers
        let quoted = write_sample(
            &dir,
            "quoted.csv",
            "\"Id\",\"Name\",\"\",\"Name\"\n1,\"Doe, Jane\",x,y\n2,\"Plain\",z,w\n",
        );
        let q_cfg = infer_spec_from_file(&quoted, &SpecInferOptions::default()).unwrap();
        assert!(q_cfg.quoting);
        assert_eq!(q_cfg.validation_configs[0].kind, "int");
        assert_eq!(q_cfg.validation_configs[2].name, "Column2");
        assert_eq!(q_cfg.validation_configs[3].name, "Name_3");

        // Headerless + mixed date formats + max_rows
        let headerless = write_sample(&dir, "nohdr.csv", "2025-01-01\n01/15/2025\nnot_a_date\n");
        let opts = SpecInferOptions {
            file_type: Some("dates".into()),
            header_line: false,
            max_rows: Some(2),
            ..Default::default()
        };
        let d_cfg = infer_spec_from_file(&headerless, &opts).unwrap();
        assert!(!d_cfg.header_line);
        assert_eq!(d_cfg.file_type, "dates");
        assert_eq!(d_cfg.validation_configs[0].name, "Column0");
        assert_eq!(d_cfg.validation_configs[0].kind, "date");
        assert_eq!(
            d_cfg.validation_configs[0].formats.as_deref(),
            Some(&["yyyy-MM-dd".to_string(), "MM/dd/yyyy".to_string()][..])
        );
    }

    #[test]
    fn rejects_empty_files_and_invalid_options() {
        let dir = tempfile::tempdir().unwrap();
        let empty = write_sample(&dir, "empty.csv", "\u{FEFF}\n  \n");
        let err = infer_spec_from_file(&empty, &SpecInferOptions::default()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);

        let valid = write_sample(&dir, "ok.csv", "A\n1\n");
        let zero_rows = SpecInferOptions {
            max_rows: Some(0),
            ..Default::default()
        };
        assert_eq!(
            infer_spec_from_file(&valid, &zero_rows).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );

        let empty_delim = SpecInferOptions {
            delimiter: Some(String::new()),
            ..Default::default()
        };
        assert_eq!(
            infer_spec_from_file(&valid, &empty_delim)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );

        let zero_allowed = SpecInferOptions {
            infer_allowed_values_max_distinct: Some(0),
            ..Default::default()
        };
        assert_eq!(
            infer_spec_from_file(&valid, &zero_allowed)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );

        let map_no_header = SpecInferOptions {
            header_line: false,
            map_by_header: true,
            ..Default::default()
        };
        assert_eq!(
            infer_spec_from_file(&valid, &map_no_header)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn infers_header_only_csv_with_defaults_and_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let header_only = write_sample(&dir, "header_only.csv", "Id|Status|Notes\n");

        let default_cfg = infer_spec_from_file(&header_only, &SpecInferOptions::default()).unwrap();
        assert_eq!(default_cfg.file_type, "header_only");
        assert_eq!(default_cfg.delimiter, "|");
        assert!(default_cfg.header_line);
        assert!(!default_cfg.map_by_header);
        assert!(!default_cfg.has_footer);
        assert_eq!(default_cfg.validation_configs.len(), 3);
        for col in &default_cfg.validation_configs {
            assert_eq!(col.kind, "string");
            assert!(!col.is_nullable);
            assert!(col.min_length.is_none());
            assert!(col.max_length.is_none());
            assert!(col.allowed_values.is_none());
        }

        let custom_opts = SpecInferOptions {
            default_nullable: true,
            map_by_header: true,
            has_footer: true,
            ..Default::default()
        };
        let custom_cfg = infer_spec_from_file(&header_only, &custom_opts).unwrap();
        assert!(custom_cfg.map_by_header);
        assert!(custom_cfg.has_footer);
        assert!(
            custom_cfg
                .validation_configs
                .iter()
                .all(|c| c.is_nullable && c.min_length.is_none() && c.max_length.is_none())
        );

        let json = format_inferred_spec_json(&custom_cfg, Some("./spec.schema.json")).unwrap();
        let spec_dir = dir.path().join("specs");
        fs::create_dir_all(&spec_dir).unwrap();
        fs::write(spec_dir.join("HeaderOnly_Spec.json"), &json).unwrap();
        let selector = SpecificationSelector::from_directory(&spec_dir);
        assert!(selector.load_errors().is_empty());
        let data = write_sample(&dir, "data.csv", "Status|Id|Notes\nOpen|1|\n");
        let loaded = selector.get_file_config("header_only").unwrap();
        let report = ValidatorService::new()
            .validate_file_report(&data, loaded)
            .unwrap();
        assert_eq!(report.stats.unwrap().invalid_lines, 0);
    }

    #[test]
    fn infers_with_no_length_bounds_default_nullable_and_allowed_values() {
        let dir = tempfile::tempdir().unwrap();
        let csv = write_sample(
            &dir,
            "events.csv",
            "Status,Detail,Code\n\
             Open,first,10\n\
             Closed,second,20\n\
             Open,third,10\n\
             Pending,fourth,30\n",
        );

        let opts = SpecInferOptions {
            include_length_bounds: false,
            default_nullable: true,
            infer_allowed_values_max_distinct: Some(3),
            map_by_header: true,
            has_footer: true,
            ..Default::default()
        };
        let cfg = infer_spec_from_file(&csv, &opts).unwrap();
        assert!(cfg.map_by_header);
        assert!(cfg.has_footer);

        let status = &cfg.validation_configs[0];
        assert_eq!(status.kind, "string");
        assert!(status.is_nullable);
        assert!(status.min_length.is_none());
        assert!(status.max_length.is_none());
        assert_eq!(
            status.allowed_values.as_deref(),
            Some(
                &[
                    "Closed".to_string(),
                    "Open".to_string(),
                    "Pending".to_string()
                ][..]
            )
        );

        // 4 distinct values exceeds limit of 3 -> omitted
        let detail = &cfg.validation_configs[1];
        assert_eq!(detail.kind, "string");
        assert!(detail.allowed_values.is_none());

        // Non-string column (int) -> allowed_values omitted even though <= 3 distinct
        let code = &cfg.validation_configs[2];
        assert_eq!(code.kind, "int");
        assert!(code.allowed_values.is_none());
        assert!(code.min_length.is_none());
        assert!(code.max_length.is_none());
    }

    #[test]
    fn format_inferred_spec_json_omits_empty_optional_fields_and_round_trips_edits() {
        let dir = tempfile::tempdir().unwrap();
        let csv = write_sample(&dir, "items.csv", "Id,Name\n1,Alpha\n2,Beta\n");
        let mut cfg = infer_spec_from_file(&csv, &SpecInferOptions::default()).unwrap();

        cfg.file_type = "items_edited".into();
        cfg.map_by_header = true;
        cfg.validation_configs[1].allowed_values = Some(Vec::new());
        cfg.validation_configs[1].formats = Some(Vec::new());
        cfg.validation_configs[1].error_message = Some("   ".into());

        let json = format_inferred_spec_json(&cfg, Some("./spec.schema.json")).unwrap();
        assert!(json.contains("\"$schema\": \"./spec.schema.json\""));
        assert!(json.contains("    \"fileType\": \"items_edited\""));
        assert!(!json.contains("hasFooter"));
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(
            parsed["validationConfigs"][1]
                .get("allowedValues")
                .is_none()
        );
        assert!(parsed["validationConfigs"][1].get("formats").is_none());
        assert!(parsed["validationConfigs"][1].get("errorMessage").is_none());

        let spec_dir = dir.path().join("specs");
        fs::create_dir_all(&spec_dir).unwrap();
        fs::write(spec_dir.join("ItemsEdited_Spec.json"), &json).unwrap();
        let selector = SpecificationSelector::from_directory(&spec_dir);
        assert!(selector.load_errors().is_empty());
        let loaded = selector.get_file_config("items_edited").unwrap();
        let report = ValidatorService::new()
            .validate_file_report(&csv, loaded)
            .unwrap();
        assert_eq!(report.stats.unwrap().invalid_lines, 0);
    }
}
