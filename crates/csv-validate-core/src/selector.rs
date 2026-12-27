use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use regex::Regex;
use serde::Deserialize;

use crate::date_format::is_valid_dotnet_format;
use crate::models::{
    CrossFieldRuleConfig, FileConfig, FooterConfig, SpecDescriptor, TemplateEntry, TemplateStatus,
    TemplateSummary, ValidationConfig, deserialize_opt_string_or_number,
};
use crate::rules::{is_range_supported_type, parse_comparable_value};
use crate::type_validator::{
    DEFAULT_DATE_FORMATS, DEFAULT_DATETIME_FORMATS, SUPPORTED_TYPES, is_supported_type,
};

/// Environment variable overriding the specifications directory.
pub const SPEC_DIR_ENV: &str = "CSV_VALIDATE_SPEC_DIR";

/// Intermediate permissive schema used during directory scanning so missing/null fields
/// are cleanly reported and rejected without panicking.
#[derive(Debug, Deserialize)]
struct RawFileConfig {
    #[serde(alias = "fileType", alias = "FileType")]
    file_type: Option<String>,
    #[serde(alias = "delimiter", alias = "Delimiter")]
    delimiter: Option<String>,
    #[serde(default, alias = "headerLine", alias = "HeaderLine")]
    header_line: bool,
    #[serde(default, alias = "hasFooter", alias = "HasFooter")]
    has_footer: bool,
    #[serde(default, alias = "footerConfig", alias = "FooterConfig")]
    footer_config: Option<RawFooterConfig>,
    #[serde(default, alias = "quoting", alias = "Quoting")]
    quoting: bool,
    #[serde(default, alias = "mapByHeader", alias = "MapByHeader")]
    map_by_header: bool,
    #[serde(default, alias = "uniqueKeys", alias = "UniqueKeys")]
    unique_keys: Option<Vec<Vec<String>>>,
    #[serde(default, alias = "crossFieldRules", alias = "CrossFieldRules")]
    cross_field_rules: Option<Vec<CrossFieldRuleConfig>>,
    #[serde(alias = "validationConfigs", alias = "ValidationConfigs")]
    validation_configs: Option<Vec<Option<RawValidationConfig>>>,
}

#[derive(Debug, Deserialize)]
struct RawFooterConfig {
    #[serde(default, alias = "prefix", alias = "Prefix")]
    prefix: Option<String>,
    #[serde(default, alias = "pattern", alias = "Pattern")]
    pattern: Option<String>,
    #[serde(
        default,
        alias = "recordCountFieldIndex",
        alias = "RecordCountFieldIndex"
    )]
    record_count_field_index: Option<i32>,
    #[serde(default, alias = "countIncludesHeader", alias = "CountIncludesHeader")]
    count_includes_header: bool,
    #[serde(default, alias = "countIncludesFooter", alias = "CountIncludesFooter")]
    count_includes_footer: bool,
    #[serde(default, alias = "expectedFieldCount", alias = "ExpectedFieldCount")]
    expected_field_count: Option<usize>,
    #[serde(default, alias = "fields", alias = "Fields")]
    fields: Option<Vec<Option<RawValidationConfig>>>,
}

#[derive(Debug, Deserialize)]
struct RawValidationConfig {
    #[serde(alias = "name", alias = "Name")]
    name: Option<String>,
    #[serde(alias = "type", alias = "Type")]
    kind: Option<String>,
    #[serde(default, alias = "index", alias = "Index")]
    index: i32,
    #[serde(default, alias = "isNullable", alias = "IsNullable")]
    is_nullable: bool,
    #[serde(default, alias = "minLength", alias = "MinLength")]
    min_length: Option<i32>,
    #[serde(default, alias = "maxLength", alias = "MaxLength")]
    max_length: Option<i32>,
    #[serde(default, alias = "allowedValues", alias = "AllowedValues")]
    allowed_values: Option<Vec<String>>,
    #[serde(default, alias = "formats", alias = "Formats")]
    formats: Option<Vec<String>>,
    #[serde(default, alias = "pattern", alias = "Pattern")]
    pattern: Option<String>,
    #[serde(
        default,
        alias = "min",
        alias = "Min",
        deserialize_with = "deserialize_opt_string_or_number"
    )]
    min: Option<String>,
    #[serde(
        default,
        alias = "max",
        alias = "Max",
        deserialize_with = "deserialize_opt_string_or_number"
    )]
    max: Option<String>,
    #[serde(default, alias = "unique", alias = "Unique")]
    unique: bool,
    #[serde(default, alias = "errorMessage", alias = "ErrorMessage")]
    error_message: Option<String>,
}

/// Loads, validates, and indexes JSON file specifications from a directory.
#[derive(Debug, Clone)]
pub struct SpecificationSelector {
    directory: PathBuf,
    file_configs: Vec<FileConfig>,
    load_errors: Vec<String>,
    templates: Vec<TemplateEntry>,
}

impl Default for SpecificationSelector {
    fn default() -> Self {
        Self::new()
    }
}

impl SpecificationSelector {
    /// Creates a selector using the auto-resolved specifications directory.
    pub fn new() -> Self {
        Self::from_directory(resolve_specifications_directory(None))
    }

    /// Creates a selector by loading all valid `*.json` specifications from `directory`.
    pub fn from_directory(directory: impl AsRef<Path>) -> Self {
        let dir = directory.as_ref().to_path_buf();
        let (file_configs, load_errors, templates) = load_all_from_directory(&dir);
        Self {
            directory: dir,
            file_configs,
            load_errors,
            templates,
        }
    }

    /// Returns the directory this selector scanned.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Returns all load-time validation or I/O errors encountered when scanning the directory.
    pub fn load_errors(&self) -> &[String] {
        &self.load_errors
    }

    /// Looks up a loaded [`FileConfig`] by `file_type` (case-insensitive).
    pub fn get_file_config(&self, file_type: &str) -> Option<&FileConfig> {
        let needle = file_type.trim();
        if needle.is_empty() {
            return None;
        }
        self.file_configs
            .iter()
            .find(|f| !f.file_type.trim().is_empty() && f.file_type.eq_ignore_ascii_case(needle))
    }

    /// Returns all available file types that have at least one column definition,
    /// deduplicated case-insensitively.
    pub fn get_available_file_types(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for cfg in &self.file_configs {
            if cfg.file_type.trim().is_empty() || cfg.validation_configs.is_empty() {
                continue;
            }
            let lower = cfg.file_type.to_lowercase();
            if seen.insert(lower) {
                out.push(cfg.file_type.clone());
            }
        }
        out
    }

    /// Returns all loaded configurations that have at least one column definition.
    pub fn populated_configs(&self) -> Vec<&FileConfig> {
        self.get_available_file_types()
            .into_iter()
            .filter_map(|ft| self.get_file_config(&ft))
            .collect()
    }

    /// Returns all discovered `*.json` template files (valid, empty, and invalid),
    /// sorted by display name and then source filename.
    pub fn list_all_templates(&self) -> &[TemplateEntry] {
        &self.templates
    }

    /// Looks up a discovered template by `id`, `descriptor.file_type`, `display_name`,
    /// or `source_file` (case-insensitive).
    pub fn get_template(&self, query: &str) -> Option<&TemplateEntry> {
        let needle = query.trim();
        if needle.is_empty() {
            return None;
        }
        self.templates.iter().find(|entry| {
            entry.id.eq_ignore_ascii_case(needle)
                || entry
                    .descriptor
                    .as_ref()
                    .is_some_and(|d| d.file_type.eq_ignore_ascii_case(needle))
                || entry.display_name.eq_ignore_ascii_case(needle)
                || entry.source_file.eq_ignore_ascii_case(needle)
        })
    }

    /// Returns the source file path for a non-invalid loaded `file_type` (case-insensitive).
    pub fn source_path_for(&self, file_type: &str) -> Option<&Path> {
        let needle = file_type.trim();
        if needle.is_empty() {
            return None;
        }
        self.templates
            .iter()
            .find(|entry| {
                entry.status != TemplateStatus::Invalid
                    && entry
                        .descriptor
                        .as_ref()
                        .is_some_and(|d| d.file_type.eq_ignore_ascii_case(needle))
            })
            .map(|entry| Path::new(entry.source_path.as_str()))
    }
}

/// Resolves the specifications directory, checking `preferred_path`, `CSV_VALIDATE_SPEC_DIR`,
/// binary/bundle paths, current working directory, and parent repository paths.
pub fn resolve_specifications_directory(preferred_path: Option<&Path>) -> PathBuf {
    if let Some(p) = preferred_path
        && p.is_dir()
    {
        return std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    }

    if let Some(env_dir) = std::env::var_os(SPEC_DIR_ENV) {
        let p = PathBuf::from(env_dir);
        if p.is_dir() {
            return std::path::absolute(&p).unwrap_or(p);
        }
    }

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    if let Some(exe_dir) = &exe_dir {
        for rel in [
            "specifications",
            "Specifications",
            "../Resources/specifications",
            "../Resources/Specifications",
        ] {
            let candidate = exe_dir.join(rel);
            if candidate.is_dir() {
                return candidate;
            }
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        for rel in ["specifications", "Specifications"] {
            let candidate = cwd.join(rel);
            if candidate.is_dir() {
                return candidate;
            }
        }
    }

    let mut search_roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        search_roots.push(cwd);
    }
    if let Some(exe_dir) = exe_dir {
        search_roots.push(exe_dir);
    }

    for root in search_roots {
        for ancestor in root.ancestors() {
            for rel in ["specifications", "Specifications"] {
                let candidate = ancestor.join(rel);
                if candidate.is_dir() {
                    return candidate;
                }
            }
        }
    }

    PathBuf::from("specifications")
}

fn is_schema_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.to_ascii_lowercase().ends_with(".schema.json"))
}

fn file_name_string(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn file_stem_string(path: &Path) -> String {
    path.file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| file_name_string(path))
}

fn load_all_from_directory(dir: &Path) -> (Vec<FileConfig>, Vec<String>, Vec<TemplateEntry>) {
    if !dir.is_dir() {
        return (Vec::new(), Vec::new(), Vec::new());
    }

    let Ok(entries) = fs::read_dir(dir) else {
        return (Vec::new(), Vec::new(), Vec::new());
    };

    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                && !is_schema_file(p)
        })
        .collect();
    paths.sort();

    let mut load_errors = Vec::new();
    let mut templates = Vec::new();
    let mut by_type: IndexMap<String, Vec<(PathBuf, FileConfig, Option<String>)>> = IndexMap::new();

    for path in paths {
        let raw_content = fs::read_to_string(&path).ok();
        let loaded = match &raw_content {
            Some(contents) => parse_file_config(&path, contents),
            None => load_file_config(&path),
        };
        match loaded {
            Ok(cfg) => {
                let norm = cfg.file_type.trim().to_ascii_lowercase();
                by_type
                    .entry(norm)
                    .or_default()
                    .push((path, cfg, raw_content));
            }
            Err(err) => {
                eprintln!("{err}");
                let source_file = file_name_string(&path);
                let display_name = file_stem_string(&path);
                templates.push(TemplateEntry {
                    id: source_file.clone(),
                    display_name,
                    status: TemplateStatus::Invalid,
                    source_file,
                    source_path: path.display().to_string(),
                    descriptor: None,
                    summary: None,
                    error: Some(err.clone()),
                    raw_content,
                });
                load_errors.push(err);
            }
        }
    }

    let mut configs = Vec::new();
    for (_norm, entries) in by_type {
        if entries.len() > 1 {
            let files: Vec<String> = entries
                .iter()
                .map(|(p, _, _)| p.display().to_string())
                .collect();
            let err = format!(
                "Error loading specifications: duplicate fileType '{}' defined in multiple files: {}",
                entries[0].1.file_type,
                files.join(", ")
            );
            eprintln!("{err}");
            for (path, cfg, raw_content) in entries {
                let source_file = file_name_string(&path);
                templates.push(TemplateEntry {
                    id: source_file.clone(),
                    display_name: cfg.file_type.clone(),
                    status: TemplateStatus::Invalid,
                    source_file,
                    source_path: path.display().to_string(),
                    descriptor: None,
                    summary: None,
                    error: Some(err.clone()),
                    raw_content,
                });
            }
            load_errors.push(err);
        } else if let Some((path, cfg, raw_content)) = entries.into_iter().next() {
            let source_file = file_name_string(&path);
            let descriptor = SpecDescriptor::from_file_config(&cfg, Some(&path));
            let summary = TemplateSummary::from_columns(&descriptor.columns);
            let status = if cfg.validation_configs.is_empty() {
                TemplateStatus::Empty
            } else {
                TemplateStatus::Valid
            };
            templates.push(TemplateEntry {
                id: cfg.file_type.clone(),
                display_name: cfg.file_type.clone(),
                status,
                source_file,
                source_path: path.display().to_string(),
                descriptor: Some(descriptor),
                summary: Some(summary),
                error: None,
                raw_content,
            });
            configs.push(cfg);
        }
    }

    templates.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
            .then_with(|| {
                a.source_file
                    .to_lowercase()
                    .cmp(&b.source_file.to_lowercase())
            })
    });

    (configs, load_errors, templates)
}

fn load_file_config(path: &Path) -> Result<FileConfig, String> {
    let contents = fs::read_to_string(path).map_err(|err| {
        format!(
            "Error loading specification file '{}': {err}",
            path.display()
        )
    })?;

    parse_file_config(path, &contents)
}

/// Validates an in-memory [`FileConfig`] using the same rules enforced at load time by
/// [`SpecificationSelector`], returning all validation errors found (empty when valid).
pub fn validate_file_config(config: &FileConfig) -> Vec<String> {
    let raw = RawFileConfig {
        file_type: Some(config.file_type.clone()),
        delimiter: Some(config.delimiter.clone()),
        header_line: config.header_line,
        has_footer: config.has_footer,
        footer_config: config.footer_config.as_ref().map(|fc| RawFooterConfig {
            prefix: fc.prefix.clone(),
            pattern: fc.pattern.clone(),
            record_count_field_index: fc.record_count_field_index,
            count_includes_header: fc.count_includes_header,
            count_includes_footer: fc.count_includes_footer,
            expected_field_count: fc.expected_field_count,
            fields: fc
                .fields
                .as_ref()
                .map(|cols| cols.iter().map(|c| Some(raw_col_from_config(c))).collect()),
        }),
        quoting: config.quoting,
        map_by_header: config.map_by_header,
        unique_keys: config.unique_keys.clone(),
        cross_field_rules: config.cross_field_rules.clone(),
        validation_configs: Some(
            config
                .validation_configs
                .iter()
                .map(|c| Some(raw_col_from_config(c)))
                .collect(),
        ),
    };

    match validate_raw_file_config_all(raw) {
        Ok(_) => Vec::new(),
        Err(errors) => errors,
    }
}

fn raw_col_from_config(c: &ValidationConfig) -> RawValidationConfig {
    RawValidationConfig {
        name: Some(c.name.clone()),
        kind: Some(c.kind.clone()),
        index: c.index,
        is_nullable: c.is_nullable,
        min_length: c.min_length,
        max_length: c.max_length,
        allowed_values: c.allowed_values.clone(),
        formats: c.formats.clone(),
        pattern: c.pattern.clone(),
        min: c.min.clone(),
        max: c.max.clone(),
        unique: c.unique,
        error_message: c.error_message.clone(),
    }
}

/// Parses specification JSON and validates it using the same rules enforced at load time by
/// [`SpecificationSelector`], returning all validation errors found on failure.
pub fn parse_and_validate_spec_json(json: &str) -> Result<FileConfig, Vec<String>> {
    let raw: RawFileConfig = serde_json::from_str(json).map_err(|err| vec![err.to_string()])?;
    validate_raw_file_config_all(raw)
}

fn parse_file_config(path: &Path, contents: &str) -> Result<FileConfig, String> {
    let raw: RawFileConfig = serde_json::from_str(contents).map_err(|err| {
        format!(
            "Error loading specification file '{}': {err}",
            path.display()
        )
    })?;

    validate_raw_file_config_all(raw).map_err(|errors| {
        format!(
            "Error in specification file '{}': {}",
            path.display(),
            errors[0]
        )
    })
}

fn validate_raw_file_config_all(raw: RawFileConfig) -> Result<FileConfig, Vec<String>> {
    let mut errors = Vec::new();

    let file_type = match raw.file_type {
        Some(ft) if !ft.trim().is_empty() => ft,
        _ => {
            errors.push("'fileType' is required.".to_string());
            String::new()
        }
    };

    // Only reject empty string; "\t" (tab) and " " are valid delimiters.
    let delimiter = match raw.delimiter {
        Some(d) if !d.is_empty() => d,
        _ => {
            errors.push("'delimiter' is required.".to_string());
            String::new()
        }
    };

    if raw.quoting && !delimiter.is_empty() && delimiter.len() != 1 {
        errors.push(format!(
            "'quoting' requires a single-byte ASCII delimiter, got '{delimiter}'."
        ));
    }

    if raw.map_by_header && !raw.header_line {
        errors.push("'mapByHeader' requires 'headerLine' to be true.".to_string());
    }

    if raw.footer_config.is_some() && !raw.has_footer {
        errors.push("'footerConfig' requires 'hasFooter' to be true.".to_string());
    }

    let default_date_formats: Vec<String> = DEFAULT_DATE_FORMATS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let default_datetime_formats: Vec<String> = DEFAULT_DATETIME_FORMATS
        .iter()
        .map(|s| (*s).to_string())
        .collect();

    let mut validation_configs = Vec::new();
    let mut known_column_names = HashSet::new();
    match raw.validation_configs {
        None => errors.push("'validationConfigs' is required.".to_string()),
        Some(raw_cols) => {
            let (cols, col_errors, names) = validate_raw_columns(
                raw_cols,
                true,
                &default_date_formats,
                &default_datetime_formats,
                "",
            );
            validation_configs = cols;
            errors.extend(col_errors);
            known_column_names = names;
        }
    }

    let footer_config = match raw.footer_config {
        None => None,
        Some(fc) => {
            if let Some(ref pat) = fc.pattern {
                if pat.is_empty() {
                    errors.push("'footerConfig.pattern' cannot be empty.".to_string());
                } else if let Err(err) = Regex::new(pat) {
                    errors.push(format!(
                        "'footerConfig.pattern' has invalid regex '{pat}': {err}."
                    ));
                }
            }
            if let Some(idx) = fc.record_count_field_index
                && idx < 0
            {
                errors.push(format!(
                    "'footerConfig.recordCountFieldIndex' cannot be negative ({idx})."
                ));
            }
            let fields = match fc.fields {
                None => None,
                Some(raw_footer_cols) => {
                    let (cols, col_errors, _) = validate_raw_columns(
                        raw_footer_cols,
                        false,
                        &default_date_formats,
                        &default_datetime_formats,
                        "footer ",
                    );
                    errors.extend(col_errors);
                    Some(cols)
                }
            };
            Some(FooterConfig {
                prefix: fc.prefix,
                pattern: fc.pattern,
                record_count_field_index: fc.record_count_field_index,
                count_includes_header: fc.count_includes_header,
                count_includes_footer: fc.count_includes_footer,
                expected_field_count: fc.expected_field_count,
                fields,
            })
        }
    };

    if let Some(ref groups) = raw.unique_keys {
        for (gi, group) in groups.iter().enumerate() {
            if group.is_empty() {
                errors.push(format!("'uniqueKeys[{gi}]' cannot be empty."));
                continue;
            }
            for col_name in group {
                let norm = col_name.trim().to_lowercase();
                if norm.is_empty() || !known_column_names.contains(&norm) {
                    errors.push(format!(
                        "'uniqueKeys[{gi}]' references unknown column '{col_name}'."
                    ));
                }
            }
        }
    }

    if let Some(ref cf_rules) = raw.cross_field_rules {
        for (ri, rule) in cf_rules.iter().enumerate() {
            let left_norm = rule.left_column.trim().to_lowercase();
            let right_norm = rule.right_column.trim().to_lowercase();
            if left_norm.is_empty() {
                errors.push(format!("'crossFieldRules[{ri}].leftColumn' is required."));
            } else if !known_column_names.contains(&left_norm) {
                errors.push(format!(
                    "'crossFieldRules[{ri}].leftColumn' references unknown column '{}'.",
                    rule.left_column
                ));
            }
            if right_norm.is_empty() {
                errors.push(format!("'crossFieldRules[{ri}].rightColumn' is required."));
            } else if !known_column_names.contains(&right_norm) {
                errors.push(format!(
                    "'crossFieldRules[{ri}].rightColumn' references unknown column '{}'.",
                    rule.right_column
                ));
            }
            if !left_norm.is_empty() && left_norm == right_norm {
                errors.push(format!(
                    "'crossFieldRules[{ri}]' cannot compare column '{}' to itself.",
                    rule.left_column
                ));
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(FileConfig {
        file_type,
        delimiter,
        header_line: raw.header_line,
        has_footer: raw.has_footer,
        footer_config,
        quoting: raw.quoting,
        map_by_header: raw.map_by_header,
        unique_keys: raw.unique_keys,
        cross_field_rules: raw.cross_field_rules,
        validation_configs,
    })
}

fn validate_raw_columns(
    raw_cols: Vec<Option<RawValidationConfig>>,
    require_contiguous: bool,
    default_date_formats: &[String],
    default_datetime_formats: &[String],
    scope_prefix: &str,
) -> (Vec<ValidationConfig>, Vec<String>, HashSet<String>) {
    let mut errors = Vec::new();
    let mut validation_configs = Vec::with_capacity(raw_cols.len());
    let mut seen_indices = HashSet::with_capacity(raw_cols.len());
    let mut seen_names = HashSet::with_capacity(raw_cols.len());
    let col_count = raw_cols.len();
    let mut had_null_entry = false;

    for (i, maybe_col) in raw_cols.into_iter().enumerate() {
        let Some(col) = maybe_col else {
            had_null_entry = true;
            errors.push(format!("{scope_prefix}validationConfig entry {i} is null."));
            continue;
        };

        let name = match col.name.filter(|n| !n.trim().is_empty()) {
            Some(n) => {
                let norm_name = n.trim().to_lowercase();
                if !seen_names.insert(norm_name) {
                    errors.push(format!("duplicate {scope_prefix}column name '{n}'."));
                }
                n
            }
            None => {
                errors.push(format!(
                    "{scope_prefix}column at index {} (entry {i}) is missing 'name'.",
                    col.index
                ));
                String::new()
            }
        };
        let label = if name.is_empty() {
            format!("#{i}")
        } else {
            name.clone()
        };

        let kind = match col.kind.filter(|t| !t.trim().is_empty()) {
            Some(t) => {
                if !is_supported_type(&t) {
                    errors.push(format!(
                        "{scope_prefix}column '{label}' has unsupported type '{t}'. Supported types: {}.",
                        SUPPORTED_TYPES.join(", ")
                    ));
                }
                t
            }
            None => {
                errors.push(format!(
                    "{scope_prefix}column '{label}' at index {} is missing 'type'.",
                    col.index
                ));
                String::new()
            }
        };

        if col.index < 0 {
            errors.push(format!(
                "{scope_prefix}column '{label}' has negative index {}.",
                col.index
            ));
        } else if !seen_indices.insert(col.index) {
            errors.push(format!(
                "duplicate {scope_prefix}column index {} on column '{label}'.",
                col.index
            ));
        }

        if let Some(min_len) = col.min_length
            && min_len < 0
        {
            errors.push(format!(
                "{scope_prefix}column '{label}' has negative minLength ({min_len})."
            ));
        }

        if let Some(max_len) = col.max_length
            && max_len < 0
        {
            errors.push(format!(
                "{scope_prefix}column '{label}' has negative maxLength ({max_len})."
            ));
        }

        if let (Some(min_len), Some(max_len)) = (col.min_length, col.max_length)
            && min_len > max_len
        {
            errors.push(format!(
                "{scope_prefix}column '{label}' has minLength ({min_len}) > maxLength ({max_len})."
            ));
        }

        if let Some(ref fmts) = col.formats {
            for fmt in fmts {
                if fmt.trim().is_empty() || !is_valid_dotnet_format(fmt) {
                    errors.push(format!(
                        "{scope_prefix}column '{label}' has invalid date/time format '{fmt}'."
                    ));
                }
            }
        }

        if let Some(ref pat) = col.pattern {
            if pat.is_empty() {
                errors.push(format!(
                    "{scope_prefix}column '{label}' has empty regex pattern."
                ));
            } else if let Err(err) = Regex::new(pat) {
                errors.push(format!(
                    "{scope_prefix}column '{label}' has invalid regex pattern '{pat}': {err}."
                ));
            }
        }

        if (col.min.is_some() || col.max.is_some()) && !kind.is_empty() && is_supported_type(&kind)
        {
            if !is_range_supported_type(&kind) {
                errors.push(format!(
                    "{scope_prefix}column '{label}' of type '{kind}' does not support min/max range bounds."
                ));
            } else {
                let formats = col.formats.as_deref();
                let parsed_min = col.min.as_deref().and_then(|s| {
                    let parsed = parse_comparable_value(
                        s,
                        &kind,
                        formats,
                        default_date_formats,
                        default_datetime_formats,
                        true,
                    );
                    if parsed.is_none() {
                        errors.push(format!(
                            "{scope_prefix}column '{label}' has invalid min bound '{s}' for type '{kind}'."
                        ));
                    }
                    parsed
                });
                let parsed_max = col.max.as_deref().and_then(|s| {
                    let parsed = parse_comparable_value(
                        s,
                        &kind,
                        formats,
                        default_date_formats,
                        default_datetime_formats,
                        true,
                    );
                    if parsed.is_none() {
                        errors.push(format!(
                            "{scope_prefix}column '{label}' has invalid max bound '{s}' for type '{kind}'."
                        ));
                    }
                    parsed
                });
                if let (Some(lo), Some(hi)) = (parsed_min, parsed_max)
                    && matches!(lo.partial_cmp_same(&hi), Some(std::cmp::Ordering::Greater))
                {
                    errors.push(format!(
                        "{scope_prefix}column '{label}' has min ({}) > max ({}).",
                        col.min.as_deref().unwrap_or(""),
                        col.max.as_deref().unwrap_or("")
                    ));
                }
            }
        }

        validation_configs.push(ValidationConfig {
            name,
            kind,
            index: col.index,
            is_nullable: col.is_nullable,
            min_length: col.min_length,
            max_length: col.max_length,
            allowed_values: col.allowed_values,
            formats: col.formats,
            pattern: col.pattern,
            min: col.min,
            max: col.max,
            unique: col.unique,
            error_message: col.error_message,
        });
    }

    if require_contiguous && !had_null_entry && col_count > 0 {
        for expected_idx in 0..(col_count as i32) {
            if !seen_indices.contains(&expected_idx) {
                errors.push(format!(
                    "column indices must be contiguous starting at 0 (expected 0..={}; missing index {expected_idx}).",
                    col_count - 1
                ));
                break;
            }
        }
    }

    (validation_configs, errors, seen_names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_test_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("TestType1.json"),
            r#"{"FileType": "TestType1", "Delimiter": ",", "HeaderLine": true, "ValidationConfigs": []}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("TestType2.json"),
            r#"{"FileType": "TestType2", "Delimiter": ",", "HeaderLine": false, "ValidationConfigs": []}"#,
        )
        .unwrap();
        dir
    }

    #[test]
    fn loads_file_configs_from_directory() {
        let dir = setup_test_dir();
        let selector = SpecificationSelector::from_directory(dir.path());
        let c1 = selector.get_file_config("TestType1").unwrap();
        let c2 = selector.get_file_config("testtype2").unwrap();
        assert_eq!(c1.file_type, "TestType1");
        assert_eq!(c2.file_type, "TestType2");
    }

    #[test]
    fn returns_none_when_file_type_not_found() {
        let dir = setup_test_dir();
        let selector = SpecificationSelector::from_directory(dir.path());
        assert!(selector.get_file_config("NonExistent").is_none());
    }

    #[test]
    fn ignores_non_json_and_skips_broken_json() {
        let dir = setup_test_dir();
        fs::write(dir.path().join("notjson.txt"), "not json").unwrap();
        fs::write(dir.path().join("Broken.json"), "{ not valid json ").unwrap();

        let selector = SpecificationSelector::from_directory(dir.path());
        assert!(selector.get_file_config("TestType1").is_some());
        assert!(selector.get_file_config("Broken").is_none());
    }

    #[test]
    fn skips_spec_when_column_type_or_name_is_missing() {
        let dir = setup_test_dir();
        fs::write(
            dir.path().join("MissingType.json"),
            r#"{"fileType":"MissingType","delimiter":",","headerLine":true,"validationConfigs":[{"name":"FieldA","index":0,"isNullable":false}]}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("MissingName.json"),
            r#"{"fileType":"MissingName","delimiter":",","headerLine":true,"validationConfigs":[{"type":"string","index":0,"isNullable":false}]}"#,
        )
        .unwrap();

        let selector = SpecificationSelector::from_directory(dir.path());
        assert!(selector.get_file_config("MissingType").is_none());
        assert!(selector.get_file_config("MissingName").is_none());
        assert!(selector.get_file_config("TestType1").is_some());
    }

    #[test]
    fn accepts_tab_delimiter_and_excludes_empty_specs_from_available_types() {
        let dir = setup_test_dir();
        fs::write(
            dir.path().join("ValidType.json"),
            r#"{"fileType":"ValidType","delimiter":"\t","headerLine":true,"validationConfigs":[{"name":"Col1","type":"string","index":0}]}"#,
        )
        .unwrap();

        let selector = SpecificationSelector::from_directory(dir.path());
        let available = selector.get_available_file_types();
        assert!(available.contains(&"ValidType".to_string()));
        assert!(!available.contains(&"TestType1".to_string()));
        assert!(!available.contains(&"TestType2".to_string()));
        assert_eq!(
            selector.get_file_config("ValidType").unwrap().delimiter,
            "\t"
        );
        assert!(!selector.get_file_config("ValidType").unwrap().quoting);
    }

    #[test]
    fn loads_optional_quoting_flag_from_spec() {
        let dir = setup_test_dir();
        fs::write(
            dir.path().join("QuotedSpec.json"),
            r#"{"fileType":"QuotedCsv","delimiter":",","headerLine":true,"quoting":true,"validationConfigs":[{"name":"Col1","type":"string","index":0}]}"#,
        )
        .unwrap();

        let selector = SpecificationSelector::from_directory(dir.path());
        let cfg = selector.get_file_config("QuotedCsv").unwrap();
        assert!(cfg.quoting);
    }

    #[test]
    fn ignores_schema_json_and_accepts_out_of_order_contiguous_indices() {
        let dir = setup_test_dir();
        fs::write(
            dir.path().join("spec.schema.json"),
            r#"{"$schema": "https://json-schema.org/draft/2020-12/schema", "type": "object"}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("MappedSpec.json"),
            r#"{
                "fileType": "mapped",
                "delimiter": ",",
                "headerLine": true,
                "mapByHeader": true,
                "validationConfigs": [
                    {"name": "Second", "type": "int", "index": 1},
                    {"name": "First", "type": "string", "index": 0, "minLength": 1, "maxLength": 5},
                    {"name": "Created", "type": "date", "index": 2, "formats": ["yyyy-MM-dd"]}
                ]
            }"#,
        )
        .unwrap();

        let selector = SpecificationSelector::from_directory(dir.path());
        assert!(
            selector.load_errors().is_empty(),
            "unexpected load errors: {:?}",
            selector.load_errors()
        );
        let cfg = selector.get_file_config("mapped").unwrap();
        assert!(cfg.map_by_header);
    }

    #[test]
    fn rejects_invalid_column_definitions_and_duplicate_file_types() {
        let dir = tempfile::tempdir().unwrap();
        let cases: &[(&str, &str)] = &[
            (
                "NegIdx.json",
                r#"{"fileType":"NegIdx","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"string","index":-1}]}"#,
            ),
            (
                "DupIdx.json",
                r#"{"fileType":"DupIdx","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"string","index":0},{"name":"B","type":"string","index":0}]}"#,
            ),
            (
                "GapIdx.json",
                r#"{"fileType":"GapIdx","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"string","index":0},{"name":"B","type":"string","index":2}]}"#,
            ),
            (
                "OneBasedIdx.json",
                r#"{"fileType":"OneBasedIdx","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"string","index":1},{"name":"B","type":"string","index":2}]}"#,
            ),
            (
                "DupName.json",
                r#"{"fileType":"DupName","delimiter":",","headerLine":true,"validationConfigs":[{"name":"Id","type":"string","index":0},{"name":"id","type":"string","index":1}]}"#,
            ),
            (
                "BadType.json",
                r#"{"fileType":"BadType","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"bogustype","index":0}]}"#,
            ),
            (
                "NegLen.json",
                r#"{"fileType":"NegLen","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"string","index":0,"minLength":-1}]}"#,
            ),
            (
                "InvertedLen.json",
                r#"{"fileType":"InvertedLen","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"string","index":0,"minLength":10,"maxLength":5}]}"#,
            ),
            (
                "EmptyFmt.json",
                r#"{"fileType":"EmptyFmt","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"date","index":0,"formats":[""]}]}"#,
            ),
            (
                "InvalidFmt.json",
                r#"{"fileType":"InvalidFmt","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"date","index":0,"formats":["yyyyy-MM-dd"]}]}"#,
            ),
            (
                "MapWithoutHeader.json",
                r#"{"fileType":"MapWithoutHeader","delimiter":",","headerLine":false,"mapByHeader":true,"validationConfigs":[{"name":"A","type":"string","index":0}]}"#,
            ),
            (
                "DupTypeA.json",
                r#"{"fileType":"SharedType","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"string","index":0}]}"#,
            ),
            (
                "DupTypeB.json",
                r#"{"fileType":"sharedtype","delimiter":",","headerLine":true,"validationConfigs":[{"name":"B","type":"string","index":0}]}"#,
            ),
        ];

        for (file, body) in cases {
            fs::write(dir.path().join(file), body).unwrap();
        }

        let selector = SpecificationSelector::from_directory(dir.path());
        for ft in [
            "NegIdx",
            "DupIdx",
            "GapIdx",
            "OneBasedIdx",
            "DupName",
            "BadType",
            "NegLen",
            "InvertedLen",
            "EmptyFmt",
            "InvalidFmt",
            "MapWithoutHeader",
            "SharedType",
        ] {
            assert!(
                selector.get_file_config(ft).is_none(),
                "spec '{ft}' should have been rejected"
            );
        }
        assert!(
            selector
                .load_errors()
                .iter()
                .any(|e| e.contains("duplicate fileType 'SharedType'")),
            "expected duplicate fileType error in {:?}",
            selector.load_errors()
        );
        // 11 single-file errors + 1 duplicate fileType collision error
        assert_eq!(selector.load_errors().len(), 12);
    }

    #[test]
    fn list_all_templates_includes_valid_empty_invalid_and_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("Orders_Spec.json"),
            r#"{
                "fileType": "orders",
                "delimiter": "|",
                "headerLine": true,
                "hasFooter": true,
                "quoting": true,
                "mapByHeader": true,
                "validationConfigs": [
                    {"name": "Id", "type": "int", "index": 0, "isNullable": false},
                    {"name": "Note", "type": "string", "index": 1, "isNullable": true, "maxLength": 50}
                ]
            }"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("Empty_Spec.json"),
            r#"{"fileType": "empty", "delimiter": ",", "headerLine": false, "validationConfigs": []}"#,
        )
        .unwrap();
        fs::write(dir.path().join("Broken_Spec.json"), "{ invalid json").unwrap();
        fs::write(
            dir.path().join("DupA_Spec.json"),
            r#"{"fileType": "dup", "delimiter": ",", "headerLine": true, "validationConfigs": [{"name": "A", "type": "string", "index": 0}]}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("DupB_Spec.json"),
            r#"{"fileType": "DUP", "delimiter": ",", "headerLine": true, "validationConfigs": [{"name": "B", "type": "string", "index": 0}]}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("spec.schema.json"),
            r#"{"$schema": "https://json-schema.org/draft/2020-12/schema"}"#,
        )
        .unwrap();

        let selector = SpecificationSelector::from_directory(dir.path());
        let all = selector.list_all_templates();
        assert_eq!(all.len(), 5);

        let orders = selector.get_template("ORDERS").unwrap();
        assert_eq!(orders.status, TemplateStatus::Valid);
        assert_eq!(orders.source_file, "Orders_Spec.json");
        let desc = orders.descriptor.as_ref().unwrap();
        assert!(desc.has_footer);
        assert!(desc.quoting);
        assert!(desc.map_by_header);
        assert_eq!(desc.source_file.as_deref(), Some("Orders_Spec.json"));
        let summary = orders.summary.as_ref().unwrap();
        assert_eq!(summary.column_count, 2);
        assert_eq!(summary.required_count, 1);
        assert_eq!(summary.nullable_count, 1);
        assert_eq!(
            selector.source_path_for("orders"),
            Some(dir.path().join("Orders_Spec.json").as_path())
        );

        let empty = selector.get_template("Empty_Spec.json").unwrap();
        assert_eq!(empty.status, TemplateStatus::Empty);
        assert_eq!(empty.summary.as_ref().unwrap().column_count, 0);

        let broken = selector.get_template("Broken_Spec.json").unwrap();
        assert_eq!(broken.status, TemplateStatus::Invalid);
        assert_eq!(broken.display_name, "Broken_Spec");
        assert!(broken.error.is_some());
        assert_eq!(broken.raw_content.as_deref(), Some("{ invalid json"));

        let dup_a = selector.get_template("DupA_Spec.json").unwrap();
        let dup_b = selector.get_template("DupB_Spec.json").unwrap();
        assert_eq!(dup_a.status, TemplateStatus::Invalid);
        assert_eq!(dup_b.status, TemplateStatus::Invalid);
        assert!(
            dup_a
                .error
                .as_deref()
                .unwrap()
                .contains("duplicate fileType")
        );
        assert!(selector.source_path_for("dup").is_none());
        assert!(selector.get_template("   ").is_none());
        assert!(selector.get_template("missing").is_none());
    }

    #[test]
    fn validate_file_config_and_parse_and_validate_spec_json_collect_all_errors() {
        let valid_cfg = FileConfig {
            file_type: "orders".into(),
            delimiter: ",".into(),
            header_line: true,
            has_footer: false,
            footer_config: None,
            quoting: true,
            map_by_header: true,
            unique_keys: None,
            cross_field_rules: None,
            validation_configs: vec![
                ValidationConfig::new("Id", "int").with_index(0),
                ValidationConfig::new("Created", "date")
                    .with_index(1)
                    .with_formats(vec!["yyyy-MM-dd".into()]),
            ],
        };
        assert!(validate_file_config(&valid_cfg).is_empty());

        let invalid_cfg = FileConfig {
            file_type: "   ".into(),
            delimiter: "::".into(),
            header_line: false,
            has_footer: false,
            footer_config: None,
            quoting: true,
            map_by_header: true,
            unique_keys: None,
            cross_field_rules: None,
            validation_configs: vec![
                ValidationConfig::new("", "bogustype")
                    .with_index(0)
                    .with_min_length(Some(10))
                    .with_max_length(Some(5)),
                ValidationConfig::new("Dup", "date")
                    .with_index(0)
                    .with_formats(vec!["yyyyy-MM-dd".into()]),
                ValidationConfig::new("dup", "string")
                    .with_index(-1)
                    .with_min_length(Some(-2))
                    .with_max_length(Some(-1)),
            ],
        };
        let errs = validate_file_config(&invalid_cfg);
        assert!(errs.iter().any(|e| e.contains("'fileType' is required")));
        assert!(
            errs.iter()
                .any(|e| e.contains("'quoting' requires a single-byte ASCII delimiter"))
        );
        assert!(
            errs.iter()
                .any(|e| e.contains("'mapByHeader' requires 'headerLine' to be true"))
        );
        assert!(errs.iter().any(|e| e.contains("missing 'name'")));
        assert!(
            errs.iter()
                .any(|e| e.contains("unsupported type 'bogustype'"))
        );
        assert!(
            errs.iter()
                .any(|e| e.contains("minLength (10) > maxLength (5)"))
        );
        assert!(errs.iter().any(|e| e.contains("duplicate column index 0")));
        assert!(
            errs.iter()
                .any(|e| e.contains("invalid date/time format 'yyyyy-MM-dd'"))
        );
        assert!(errs.iter().any(|e| e.contains("duplicate column name")));
        assert!(errs.iter().any(|e| e.contains("negative index -1")));
        assert!(errs.iter().any(|e| e.contains("negative minLength (-2)")));
        assert!(errs.iter().any(|e| e.contains("negative maxLength (-1)")));
        assert!(errs.iter().any(|e| e.contains("contiguous starting at 0")));

        // JSON syntax error
        let syntax_err = parse_and_validate_spec_json("{ not valid json").unwrap_err();
        assert_eq!(syntax_err.len(), 1);

        // Missing validationConfigs + empty delimiter
        let missing_cols =
            parse_and_validate_spec_json(r#"{"fileType":"x","delimiter":""}"#).unwrap_err();
        assert!(
            missing_cols
                .iter()
                .any(|e| e.contains("'delimiter' is required"))
        );
        assert!(
            missing_cols
                .iter()
                .any(|e| e.contains("'validationConfigs' is required"))
        );

        // Null entry in validationConfigs
        let null_entry = parse_and_validate_spec_json(
            r#"{"fileType":"x","delimiter":",","validationConfigs":[null]}"#,
        )
        .unwrap_err();
        assert!(
            null_entry
                .iter()
                .any(|e| e.contains("validationConfig entry 0 is null"))
        );

        // Valid JSON round-trips
        let ok = parse_and_validate_spec_json(
            r#"{"fileType":"ok","delimiter":"\t","headerLine":true,"validationConfigs":[{"name":"A","type":"string","index":0}]}"#,
        )
        .unwrap();
        assert_eq!(ok.file_type, "ok");
        assert_eq!(ok.delimiter, "\t");
    }

    #[test]
    fn validates_new_rule_properties_footer_config_unique_keys_and_cross_field_rules() {
        // Valid spec exercising new types, numeric min/max literals, pattern, footerConfig, uniqueKeys, crossFieldRules
        let valid_json = r#"{
            "fileType": "ledger",
            "delimiter": "|",
            "headerLine": true,
            "hasFooter": true,
            "footerConfig": {
                "prefix": "TRL|",
                "pattern": "^TRL\\|\\d+$",
                "recordCountFieldIndex": 1,
                "countIncludesHeader": false,
                "countIncludesFooter": false,
                "expectedFieldCount": 2,
                "fields": [
                    { "name": "Tag", "type": "string", "index": 0, "allowedValues": ["TRL"] },
                    { "name": "Count", "type": "i64", "index": 1, "min": 0 }
                ]
            },
            "uniqueKeys": [["EntryId"], ["StartDate", "Email"]],
            "crossFieldRules": [
                { "leftColumn": "StartDate", "operator": "<=", "rightColumn": "EndDate" }
            ],
            "validationConfigs": [
                { "name": "EntryId", "type": "uuid", "index": 0, "unique": true },
                { "name": "Email", "type": "email", "index": 1 },
                { "name": "Code", "type": "string", "index": 2, "pattern": "^[A-Z]+$" },
                { "name": "Amount", "type": "decimal", "index": 3, "min": 0, "max": "1000.50" },
                { "name": "StartDate", "type": "date", "index": 4, "formats": ["yyyy-MM-dd"], "min": "2020-01-01" },
                { "name": "EndDate", "type": "date", "index": 5, "formats": ["yyyy-MM-dd"] }
            ]
        }"#;
        let cfg = parse_and_validate_spec_json(valid_json).unwrap();
        assert!(cfg.has_footer);
        assert!(cfg.footer_config.is_some());
        assert_eq!(cfg.validation_configs[3].min.as_deref(), Some("0"));
        assert_eq!(cfg.validation_configs[3].max.as_deref(), Some("1000.50"));
        assert!(validate_file_config(&cfg).is_empty());

        // Invalid combinations rejected
        let invalid_json = r#"{
            "fileType": "bad",
            "delimiter": ",",
            "headerLine": true,
            "hasFooter": false,
            "footerConfig": {
                "pattern": "[broken",
                "recordCountFieldIndex": -1
            },
            "uniqueKeys": [[], ["MissingCol"]],
            "crossFieldRules": [
                { "leftColumn": "Name", "operator": "eq", "rightColumn": "name" },
                { "leftColumn": "UnknownA", "operator": "lt", "rightColumn": "UnknownB" }
            ],
            "validationConfigs": [
                { "name": "Name", "type": "string", "index": 0, "pattern": "[bad", "min": "a" },
                { "name": "Qty", "type": "int", "index": 1, "min": 10, "max": 2 }
            ]
        }"#;
        let errs = parse_and_validate_spec_json(invalid_json).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.contains("'footerConfig' requires 'hasFooter' to be true"))
        );
        assert!(errs.iter().any(|e| e.contains("footerConfig.pattern")));
        assert!(errs.iter().any(|e| e.contains("recordCountFieldIndex")));
        assert!(
            errs.iter()
                .any(|e| e.contains("'uniqueKeys[0]' cannot be empty"))
        );
        assert!(errs.iter().any(|e| e.contains("MissingCol")));
        assert!(
            errs.iter()
                .any(|e| e.contains("cannot compare column 'Name' to itself"))
        );
        assert!(errs.iter().any(|e| e.contains("UnknownA")));
        assert!(
            errs.iter()
                .any(|e| e.contains("invalid regex pattern '[bad'"))
        );
        assert!(
            errs.iter()
                .any(|e| e.contains("does not support min/max range bounds"))
        );
        assert!(errs.iter().any(|e| e.contains("min (10) > max (2)")));
    }
}
