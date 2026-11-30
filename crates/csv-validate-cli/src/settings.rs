use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Environment variable overriding `RunSettings.InboxPrefix`.
pub const INBOX_DIR_ENV: &str = "CSV_VALIDATE_INBOX_DIR";
/// Environment variable overriding `RunSettings.OutboxPrefix`.
pub const OUTBOX_DIR_ENV: &str = "CSV_VALIDATE_OUTBOX_DIR";

/// Runtime directory configuration mirroring `validator/Models/Settings/RunSettings.cs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSettings {
    pub inbox_prefix: String,
    pub outbox_prefix: String,
    pub storage_type: String,
}

impl Default for RunSettings {
    fn default() -> Self {
        Self {
            inbox_prefix: "files".to_string(),
            outbox_prefix: "files/outputs".to_string(),
            storage_type: "File".to_string(),
        }
    }
}

/// Loads [`RunSettings`] from `explicit_config`, discovered `appsettings.json`, and
/// environment variables (`RunSettings__InboxPrefix`, `CSV_VALIDATE_INBOX_DIR`, etc.).
pub fn load_run_settings(explicit_config: Option<&Path>) -> RunSettings {
    let mut settings = RunSettings::default();

    if let Some(path) = find_appsettings_path(explicit_config)
        && let Ok(contents) = fs::read_to_string(&path)
        && let Ok(root) = serde_json::from_str::<Value>(&contents)
        && let Some(section) = find_key_ci(&root, "RunSettings").and_then(Value::as_object)
    {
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

fn find_key_ci<'a>(value: &'a Value, target: &str) -> Option<&'a Value> {
    value
        .as_object()?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(target))
        .map(|(_, v)| v)
}

fn find_appsettings_path(explicit_config: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit_config
        && path.is_file()
    {
        return Some(path.to_path_buf());
    }

    if let Ok(cwd) = std::env::current_dir() {
        for rel in ["appsettings.json", "validator/appsettings.json"] {
            let candidate = cwd.join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        let candidate = exe_dir.join("appsettings.json");
        if candidate.is_file() {
            return Some(candidate);
        }
        for ancestor in exe_dir.ancestors() {
            let candidate = ancestor.join("validator/appsettings.json");
            if candidate.is_file() {
                return Some(candidate);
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
}
