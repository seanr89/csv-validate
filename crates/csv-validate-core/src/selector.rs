use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde::Deserialize;

use crate::date_format::is_valid_dotnet_format;
use crate::models::{FileConfig, ValidationConfig};
use crate::type_validator::{SUPPORTED_TYPES, is_supported_type};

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
    #[serde(default, alias = "quoting", alias = "Quoting")]
    quoting: bool,
    #[serde(default, alias = "mapByHeader", alias = "MapByHeader")]
    map_by_header: bool,
    #[serde(alias = "validationConfigs", alias = "ValidationConfigs")]
    validation_configs: Option<Vec<Option<RawValidationConfig>>>,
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
    #[serde(default, alias = "errorMessage", alias = "ErrorMessage")]
    error_message: Option<String>,
}

/// Loads, validates, and indexes JSON file specifications from a directory.
#[derive(Debug, Clone)]
pub struct SpecificationSelector {
    directory: PathBuf,
    file_configs: Vec<FileConfig>,
    load_errors: Vec<String>,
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
        let (file_configs, load_errors) = load_all_from_directory(&dir);
        Self {
            directory: dir,
            file_configs,
            load_errors,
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

fn load_all_from_directory(dir: &Path) -> (Vec<FileConfig>, Vec<String>) {
    if !dir.is_dir() {
        return (Vec::new(), Vec::new());
    }

    let Ok(entries) = fs::read_dir(dir) else {
        return (Vec::new(), Vec::new());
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
    let mut by_type: IndexMap<String, Vec<(PathBuf, FileConfig)>> = IndexMap::new();

    for path in paths {
        match load_file_config(&path) {
            Ok(cfg) => {
                let norm = cfg.file_type.trim().to_ascii_lowercase();
                by_type.entry(norm).or_default().push((path, cfg));
            }
            Err(err) => {
                eprintln!("{err}");
                load_errors.push(err);
            }
        }
    }

    let mut configs = Vec::new();
    for (_norm, entries) in by_type {
        if entries.len() > 1 {
            let files: Vec<String> = entries
                .iter()
                .map(|(p, _)| p.display().to_string())
                .collect();
            let err = format!(
                "Error loading specifications: duplicate fileType '{}' defined in multiple files: {}",
                entries[0].1.file_type,
                files.join(", ")
            );
            eprintln!("{err}");
            load_errors.push(err);
        } else if let Some((_, cfg)) = entries.into_iter().next() {
            configs.push(cfg);
        }
    }

    (configs, load_errors)
}

fn load_file_config(path: &Path) -> Result<FileConfig, String> {
    let contents = fs::read_to_string(path).map_err(|err| {
        format!(
            "Error loading specification file '{}': {err}",
            path.display()
        )
    })?;

    let raw: RawFileConfig = serde_json::from_str(&contents).map_err(|err| {
        format!(
            "Error loading specification file '{}': {err}",
            path.display()
        )
    })?;

    validate_raw_file_config(path, raw)
}

fn validate_raw_file_config(path: &Path, raw: RawFileConfig) -> Result<FileConfig, String> {
    let file_type = match raw.file_type {
        Some(ft) if !ft.trim().is_empty() => ft,
        _ => {
            return Err(format!(
                "Error in specification file '{}': 'fileType' is required.",
                path.display()
            ));
        }
    };

    // Only reject empty string; "\t" (tab) and " " are valid delimiters.
    let delimiter = match raw.delimiter {
        Some(d) if !d.is_empty() => d,
        _ => {
            return Err(format!(
                "Error in specification file '{}': 'delimiter' is required.",
                path.display()
            ));
        }
    };

    if raw.map_by_header && !raw.header_line {
        return Err(format!(
            "Error in specification file '{}': 'mapByHeader' requires 'headerLine' to be true.",
            path.display()
        ));
    }

    let raw_cols = raw.validation_configs.ok_or_else(|| {
        format!(
            "Error in specification file '{}': 'validationConfigs' is required.",
            path.display()
        )
    })?;

    let mut validation_configs = Vec::with_capacity(raw_cols.len());
    let mut seen_indices = HashSet::with_capacity(raw_cols.len());
    let mut seen_names = HashSet::with_capacity(raw_cols.len());

    for (i, maybe_col) in raw_cols.into_iter().enumerate() {
        let Some(col) = maybe_col else {
            return Err(format!(
                "Error in specification file '{}': validationConfig entry {i} is null.",
                path.display()
            ));
        };

        let Some(name) = col.name.filter(|n| !n.trim().is_empty()) else {
            return Err(format!(
                "Error in specification file '{}': column at index {} (entry {i}) is missing 'name'.",
                path.display(),
                col.index
            ));
        };

        let norm_name = name.trim().to_lowercase();
        if !seen_names.insert(norm_name) {
            return Err(format!(
                "Error in specification file '{}': duplicate column name '{name}'.",
                path.display()
            ));
        }

        let Some(kind) = col.kind.filter(|t| !t.trim().is_empty()) else {
            return Err(format!(
                "Error in specification file '{}': column '{name}' at index {} is missing 'type'.",
                path.display(),
                col.index
            ));
        };

        if !is_supported_type(&kind) {
            return Err(format!(
                "Error in specification file '{}': column '{name}' has unsupported type '{kind}'. Supported types: {}.",
                path.display(),
                SUPPORTED_TYPES.join(", ")
            ));
        }

        if col.index < 0 {
            return Err(format!(
                "Error in specification file '{}': column '{name}' has negative index {}.",
                path.display(),
                col.index
            ));
        }

        if !seen_indices.insert(col.index) {
            return Err(format!(
                "Error in specification file '{}': duplicate column index {} on column '{name}'.",
                path.display(),
                col.index
            ));
        }

        if let Some(min_len) = col.min_length
            && min_len < 0
        {
            return Err(format!(
                "Error in specification file '{}': column '{name}' has negative minLength ({min_len}).",
                path.display()
            ));
        }

        if let Some(max_len) = col.max_length
            && max_len < 0
        {
            return Err(format!(
                "Error in specification file '{}': column '{name}' has negative maxLength ({max_len}).",
                path.display()
            ));
        }

        if let (Some(min_len), Some(max_len)) = (col.min_length, col.max_length)
            && min_len > max_len
        {
            return Err(format!(
                "Error in specification file '{}': column '{name}' has minLength ({min_len}) > maxLength ({max_len}).",
                path.display()
            ));
        }

        if let Some(ref fmts) = col.formats {
            for fmt in fmts {
                if fmt.trim().is_empty() || !is_valid_dotnet_format(fmt) {
                    return Err(format!(
                        "Error in specification file '{}': column '{name}' has invalid date/time format '{fmt}'.",
                        path.display()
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
            error_message: col.error_message,
        });
    }

    if !validation_configs.is_empty() {
        for expected_idx in 0..(validation_configs.len() as i32) {
            if !seen_indices.contains(&expected_idx) {
                return Err(format!(
                    "Error in specification file '{}': column indices must be contiguous starting at 0 (expected 0..={}; missing index {expected_idx}).",
                    path.display(),
                    validation_configs.len() - 1
                ));
            }
        }
    }

    Ok(FileConfig {
        file_type,
        delimiter,
        header_line: raw.header_line,
        has_footer: raw.has_footer,
        quoting: raw.quoting,
        map_by_header: raw.map_by_header,
        validation_configs,
    })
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
                r#"{"fileType":"BadType","delimiter":",","headerLine":true,"validationConfigs":[{"name":"A","type":"uuid","index":0}]}"#,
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
}
