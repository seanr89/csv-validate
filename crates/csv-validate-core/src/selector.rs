use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::models::{FileConfig, ValidationConfig};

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
        let file_configs = load_all_from_directory(&dir);
        Self {
            directory: dir,
            file_configs,
        }
    }

    /// Returns the directory this selector scanned.
    pub fn directory(&self) -> &Path {
        &self.directory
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

fn load_all_from_directory(dir: &Path) -> Vec<FileConfig> {
    if !dir.is_dir() {
        return Vec::new();
    }

    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        })
        .collect();
    paths.sort();

    let mut configs = Vec::new();
    for path in paths {
        if let Some(cfg) = load_file_config(&path) {
            configs.push(cfg);
        }
    }
    configs
}

fn load_file_config(path: &Path) -> Option<FileConfig> {
    let contents = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(err) => {
            eprintln!(
                "Error loading specification file '{}': {err}",
                path.display()
            );
            return None;
        }
    };

    let raw: RawFileConfig = match serde_json::from_str(&contents) {
        Ok(r) => r,
        Err(err) => {
            eprintln!(
                "Error loading specification file '{}': {err}",
                path.display()
            );
            return None;
        }
    };

    validate_raw_file_config(path, raw)
}

fn validate_raw_file_config(path: &Path, raw: RawFileConfig) -> Option<FileConfig> {
    let file_type = match raw.file_type {
        Some(ft) if !ft.trim().is_empty() => ft,
        _ => {
            eprintln!(
                "Error in specification file '{}': 'fileType' is required.",
                path.display()
            );
            return None;
        }
    };

    // Only reject empty string; "\t" (tab) and " " are valid delimiters.
    let delimiter = match raw.delimiter {
        Some(d) if !d.is_empty() => d,
        _ => {
            eprintln!(
                "Error in specification file '{}': 'delimiter' is required.",
                path.display()
            );
            return None;
        }
    };

    let raw_cols = match raw.validation_configs {
        Some(cols) => cols,
        None => {
            eprintln!(
                "Error in specification file '{}': 'validationConfigs' is required.",
                path.display()
            );
            return None;
        }
    };

    let mut validation_configs = Vec::with_capacity(raw_cols.len());
    for (i, maybe_col) in raw_cols.into_iter().enumerate() {
        let Some(col) = maybe_col else {
            eprintln!(
                "Error in specification file '{}': validationConfig entry {i} is null.",
                path.display()
            );
            return None;
        };

        let Some(name) = col.name.filter(|n| !n.trim().is_empty()) else {
            eprintln!(
                "Error in specification file '{}': column at index {} (entry {i}) is missing 'name'.",
                path.display(),
                col.index
            );
            return None;
        };

        let Some(kind) = col.kind.filter(|t| !t.trim().is_empty()) else {
            eprintln!(
                "Error in specification file '{}': column '{name}' at index {} is missing 'type'.",
                path.display(),
                col.index
            );
            return None;
        };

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

    Some(FileConfig {
        file_type,
        delimiter,
        header_line: raw.header_line,
        has_footer: raw.has_footer,
        quoting: raw.quoting,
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
}
