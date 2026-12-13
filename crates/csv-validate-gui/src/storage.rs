//! Cross-platform application data storage and atomic JSON persistence helpers.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Environment variable overriding the GUI application data directory.
pub const GUI_DATA_DIR_ENV: &str = "CSV_VALIDATE_GUI_DATA_DIR";

/// Returns the platform-appropriate directory for persisted GUI settings and run history.
pub fn app_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(GUI_DATA_DIR_ENV) {
        let p = PathBuf::from(dir);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }

    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("com.seanr89.csv-validate");
    }

    #[cfg(target_os = "windows")]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("csv-validate");
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return PathBuf::from(xdg).join("csv-validate");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".config").join("csv-validate");
        }
    }

    PathBuf::from(".csv-validate")
}

/// Reads and deserializes JSON from `path`, returning `T::default()` if the file does not exist.
pub fn read_json_or_default<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    if !path.exists() {
        return Ok(T::default());
    }
    let contents = fs::read_to_string(path)
        .with_context(|| format!("Unable to read JSON file '{}'", path.display()))?;
    serde_json::from_str(&contents)
        .with_context(|| format!("Unable to parse JSON file '{}'", path.display()))
}

/// Serializes `value` as pretty JSON and writes it atomically via a sibling temporary file.
pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .with_context(|| format!("Unable to create data directory '{}'", parent.display()))?;
    }

    let json = serde_json::to_string_pretty(value).context("Unable to serialize value to JSON")?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("data.json");
    let tmp_path = path.with_file_name(format!("{file_name}.tmp.{}", std::process::id()));

    fs::write(&tmp_path, format!("{json}\n"))
        .with_context(|| format!("Unable to write temporary file '{}'", tmp_path.display()))?;

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| {
            format!(
                "Unable to replace '{}' with '{}'",
                path.display(),
                tmp_path.display()
            )
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    use super::*;

    #[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    struct SampleDoc {
        count: u32,
        label: String,
    }

    #[test]
    fn read_missing_file_returns_default() {
        let dir = tempfile::tempdir().unwrap();
        let doc: SampleDoc = read_json_or_default(&dir.path().join("missing.json")).unwrap();
        assert_eq!(doc, SampleDoc::default());
    }

    #[test]
    fn write_atomic_creates_parents_and_overwrites_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("nested/dir/sample.json");

        let first = SampleDoc {
            count: 1,
            label: "first".into(),
        };
        write_json_atomic(&target, &first).unwrap();
        let loaded: SampleDoc = read_json_or_default(&target).unwrap();
        assert_eq!(loaded, first);

        let second = SampleDoc {
            count: 2,
            label: "second".into(),
        };
        write_json_atomic(&target, &second).unwrap();
        let loaded_second: SampleDoc = read_json_or_default(&target).unwrap();
        assert_eq!(loaded_second, second);
    }

    #[test]
    fn read_corrupt_json_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.json");
        fs::write(&path, "{ invalid json").unwrap();

        let err = read_json_or_default::<SampleDoc>(&path).unwrap_err();
        assert!(err.to_string().contains("Unable to parse JSON file"));
    }

    #[test]
    fn app_data_dir_returns_non_empty_path() {
        let dir = app_data_dir();
        assert!(!dir.as_os_str().is_empty());
    }
}
