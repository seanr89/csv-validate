use std::fs;
use std::path::{Path, PathBuf};

use csv_validate_core::{HeaderValidator, TypeValidator, ValidatorService};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Environment variable overriding `RunSettings.InboxPrefix`.
pub const INBOX_DIR_ENV: &str = "CSV_VALIDATE_INBOX_DIR";
/// Environment variable overriding `RunSettings.OutboxPrefix`.
pub const OUTBOX_DIR_ENV: &str = "CSV_VALIDATE_OUTBOX_DIR";

/// Runtime directory and default format configuration mirroring `appsettings.json` / TOML config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSettings {
    pub inbox_prefix: String,
    pub outbox_prefix: String,
    pub storage_type: String,
    #[serde(default)]
    pub default_date_formats: Option<Vec<String>>,
    #[serde(default)]
    pub default_datetime_formats: Option<Vec<String>>,
}

impl Default for RunSettings {
    fn default() -> Self {
        Self {
            inbox_prefix: "files".to_string(),
            outbox_prefix: "files/outputs".to_string(),
            storage_type: "File".to_string(),
            default_date_formats: None,
            default_datetime_formats: None,
        }
    }
}

impl RunSettings {
    /// Builds a [`ValidatorService`] applying any configured default date/datetime formats.
    pub fn build_validator_service(&self) -> Result<ValidatorService, String> {
        let tv = TypeValidator::try_with_default_formats(
            self.default_date_formats.clone(),
            self.default_datetime_formats.clone(),
        )?;
        Ok(ValidatorService::with_validators(
            std::sync::Arc::new(tv),
            std::sync::Arc::new(HeaderValidator::new()),
        ))
    }
}

/// Loads [`RunSettings`] from `explicit_config`, discovered `appsettings.json` or
/// `csv-validate.toml`, and environment variables (`RunSettings__InboxPrefix`,
/// `CSV_VALIDATE_INBOX_DIR`, etc.).
pub fn load_run_settings(explicit_config: Option<&Path>) -> RunSettings {
    let mut settings = RunSettings::default();

    if let Some(path) = find_config_path(explicit_config)
        && let Ok(contents) = fs::read_to_string(&path)
    {
        let is_toml = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("toml"));
        if is_toml {
            apply_toml_settings(&contents, &mut settings);
        } else {
            apply_json_settings(&contents, &mut settings);
        }
    }

    for key in ["RunSettings__InboxPrefix", INBOX_DIR_ENV] {
        if let Some(val) = std::env::var_os(key) {
            let s = val.to_string_lossy();
            if !s.trim().is_empty() {
                settings.inbox_prefix = s.into_owned();
            }
        }
    }
    for key in ["RunSettings__OutboxPrefix", OUTBOX_DIR_ENV] {
        if let Some(val) = std::env::var_os(key) {
            let s = val.to_string_lossy();
            if !s.trim().is_empty() {
                settings.outbox_prefix = s.into_owned();
            }
        }
    }

    settings
}

fn apply_json_settings(contents: &str, settings: &mut RunSettings) {
    let Ok(root) = serde_json::from_str::<Value>(contents) else {
        return;
    };

    if let Some(section) = find_key_ci(&root, "RunSettings").and_then(Value::as_object) {
        if let Some(inbox) = section
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("InboxPrefix"))
            .and_then(|(_, v)| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            settings.inbox_prefix = inbox.to_string();
        }
        if let Some(outbox) = section
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("OutboxPrefix"))
            .and_then(|(_, v)| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            settings.outbox_prefix = outbox.to_string();
        }
        if let Some(storage) = section
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("StorageType"))
            .and_then(|(_, v)| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            settings.storage_type = storage.to_string();
        }
    }

    for section_name in ["RunSettings", "ValidationSettings", "DateFormatSettings"] {
        if let Some(section) = find_key_ci(&root, section_name).and_then(Value::as_object) {
            apply_json_date_formats(section, settings);
        }
    }
    if let Some(obj) = root.as_object() {
        apply_json_date_formats(obj, settings);
    }
}

fn apply_json_date_formats(section: &serde_json::Map<String, Value>, settings: &mut RunSettings) {
    if let Some(arr) = find_str_array_json_ci(section, "defaultDateFormats")
        .or_else(|| find_str_array_json_ci(section, "default_date_formats"))
    {
        settings.default_date_formats = Some(arr);
    }
    if let Some(arr) = find_str_array_json_ci(section, "defaultDateTimeFormats")
        .or_else(|| find_str_array_json_ci(section, "default_datetime_formats"))
    {
        settings.default_datetime_formats = Some(arr);
    }
}

fn find_str_array_json_ci(
    section: &serde_json::Map<String, Value>,
    target: &str,
) -> Option<Vec<String>> {
    let val = section
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(target))
        .map(|(_, v)| v)?;
    let arr = val.as_array()?;
    let out: Vec<String> = arr
        .iter()
        .filter_map(|item| item.as_str().map(str::to_string))
        .collect();
    (!out.is_empty()).then_some(out)
}

fn apply_toml_settings(contents: &str, settings: &mut RunSettings) {
    let Ok(root) = contents.parse::<toml::Table>() else {
        return;
    };

    for section_name in ["run_settings", "RunSettings"] {
        if let Some(section) = root.get(section_name).and_then(toml::Value::as_table) {
            if let Some(inbox) = section
                .get("inbox_prefix")
                .or_else(|| section.get("inboxPrefix"))
                .and_then(toml::Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                settings.inbox_prefix = inbox.to_string();
            }
            if let Some(outbox) = section
                .get("outbox_prefix")
                .or_else(|| section.get("outboxPrefix"))
                .and_then(toml::Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                settings.outbox_prefix = outbox.to_string();
            }
            if let Some(storage) = section
                .get("storage_type")
                .or_else(|| section.get("storageType"))
                .and_then(toml::Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                settings.storage_type = storage.to_string();
            }
            apply_toml_date_formats(section, settings);
        }
    }
    if let Some(section) = root.get("validation").and_then(toml::Value::as_table) {
        apply_toml_date_formats(section, settings);
    }
    apply_toml_date_formats(&root, settings);
}

fn apply_toml_date_formats(section: &toml::Table, settings: &mut RunSettings) {
    if let Some(arr) = find_str_array_toml(section, &["default_date_formats", "defaultDateFormats"])
    {
        settings.default_date_formats = Some(arr);
    }
    if let Some(arr) = find_str_array_toml(
        section,
        &["default_datetime_formats", "defaultDateTimeFormats"],
    ) {
        settings.default_datetime_formats = Some(arr);
    }
}

fn find_str_array_toml(section: &toml::Table, keys: &[&str]) -> Option<Vec<String>> {
    for key in keys {
        if let Some(arr) = section.get(*key).and_then(toml::Value::as_array) {
            let out: Vec<String> = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
            if !out.is_empty() {
                return Some(out);
            }
        }
    }
    None
}

fn find_key_ci<'a>(value: &'a Value, target: &str) -> Option<&'a Value> {
    value
        .as_object()?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(target))
        .map(|(_, v)| v)
}

fn find_config_path(explicit_config: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit_config
        && path.is_file()
    {
        return Some(path.to_path_buf());
    }

    if let Ok(cwd) = std::env::current_dir() {
        for name in ["appsettings.json", "csv-validate.toml"] {
            let candidate = cwd.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        for ancestor in exe_dir.ancestors() {
            for name in ["appsettings.json", "csv-validate.toml"] {
                let candidate = ancestor.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    None
}

/// Resolves a directory path against the current working directory, executable directory,
/// and parent repository paths, mirroring `App.ResolveDirectoryPath`.
pub fn resolve_directory_path(
    configured_path: Option<&str>,
    default_path: &str,
    must_exist: bool,
) -> PathBuf {
    let candidate = match configured_path {
        Some(p) if !p.trim().is_empty() => p.trim(),
        _ => default_path,
    };

    // 1. Direct match
    let direct = Path::new(candidate);
    if direct.is_dir() {
        return std::path::absolute(direct).unwrap_or_else(|_| direct.to_path_buf());
    }

    // 2. Relative check adjusting for running from validator/ vs repository root
    if let Some(stripped) = candidate.strip_prefix("../") {
        let p = Path::new(stripped);
        if p.is_dir() {
            return std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        }
    } else {
        let up = Path::new("..").join(candidate);
        if up.is_dir() {
            return std::path::absolute(&up).unwrap_or(up);
        }
    }

    // 3. Relative to executable directory
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    if let Some(exe_dir) = &exe_dir {
        let from_exe = exe_dir.join(candidate);
        if from_exe.is_dir() {
            return std::path::absolute(&from_exe).unwrap_or(from_exe);
        }
    }

    // 4. Upward search from cwd and exe_dir for repository root
    let trimmed = candidate.trim_start_matches(['.', '/', '\\']);
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Some(exe_dir) = exe_dir {
        roots.push(exe_dir);
    }
    for root in roots {
        for ancestor in root.ancestors() {
            let test_path = ancestor.join(trimmed);
            if test_path.is_dir() {
                return std::path::absolute(&test_path).unwrap_or(test_path);
            }
        }
    }

    // 5. Non-existing output directories resolve relative to repo/parent if available
    if !must_exist {
        if !candidate.starts_with("../") && Path::new("../files").is_dir() {
            let p = Path::new("..").join(candidate);
            return std::path::absolute(&p).unwrap_or(p);
        }
        return std::path::absolute(direct).unwrap_or_else(|_| direct.to_path_buf());
    }

    PathBuf::from(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_run_settings_reads_appsettings_json() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("appsettings.json");
        fs::write(
            &cfg,
            r#"{
                "RunSettings": {
                    "InboxPrefix": "custom_in",
                    "OutboxPrefix": "custom_out",
                    "StorageType": "Disk"
                }
            }"#,
        )
        .unwrap();

        let settings = load_run_settings(Some(&cfg));
        assert_eq!(settings.inbox_prefix, "custom_in");
        assert_eq!(settings.outbox_prefix, "custom_out");
        assert_eq!(settings.storage_type, "Disk");
    }

    #[test]
    fn resolve_directory_path_finds_files_directory() {
        let resolved = resolve_directory_path(Some("files"), "files", true);
        assert!(
            resolved.is_dir(),
            "expected files dir, got {}",
            resolved.display()
        );
        assert!(resolved.join("transactions.csv").is_file());
    }

    #[test]
    fn resolve_directory_path_allows_missing_output_dir_when_not_must_exist() {
        let dir = tempfile::tempdir().unwrap();
        let non_existent = dir.path().join("nested_out");
        let resolved =
            resolve_directory_path(Some(non_existent.to_str().unwrap()), "files/outputs", false);
        assert_eq!(resolved, std::path::absolute(&non_existent).unwrap());
    }

    #[test]
    fn load_run_settings_reads_default_date_formats_from_json_and_toml() {
        let dir = tempfile::tempdir().unwrap();

        let json_cfg = dir.path().join("appsettings.json");
        fs::write(
            &json_cfg,
            r#"{
                "RunSettings": {
                    "InboxPrefix": "in",
                    "defaultDateFormats": ["yyyyMMdd"],
                    "defaultDateTimeFormats": ["yyyyMMdd'T'HHmmss"]
                }
            }"#,
        )
        .unwrap();
        let s_json = load_run_settings(Some(&json_cfg));
        assert_eq!(
            s_json.default_date_formats.as_deref(),
            Some(&["yyyyMMdd".to_string()][..])
        );
        assert_eq!(
            s_json.default_datetime_formats.as_deref(),
            Some(&["yyyyMMdd'T'HHmmss".to_string()][..])
        );
        assert!(s_json.build_validator_service().is_ok());

        let toml_cfg = dir.path().join("csv-validate.toml");
        fs::write(
            &toml_cfg,
            r#"
[run_settings]
inbox_prefix = "toml_in"

[validation]
default_date_formats = ["dd.MM.yyyy"]
default_datetime_formats = ["dd.MM.yyyy HH:mm:ss"]
"#,
        )
        .unwrap();
        let s_toml = load_run_settings(Some(&toml_cfg));
        assert_eq!(s_toml.inbox_prefix, "toml_in");
        assert_eq!(
            s_toml.default_date_formats.as_deref(),
            Some(&["dd.MM.yyyy".to_string()][..])
        );
        assert_eq!(
            s_toml.default_datetime_formats.as_deref(),
            Some(&["dd.MM.yyyy HH:mm:ss".to_string()][..])
        );
        assert!(s_toml.build_validator_service().is_ok());

        let bad_cfg = RunSettings {
            default_date_formats: Some(vec!["yyyyy-MM-dd".into()]),
            ..Default::default()
        };
        assert!(bad_cfg.build_validator_service().is_err());
    }
}
