//! Persistent user configuration for the `csv-validate` desktop GUI.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::model::ValidationOptions;
use crate::storage::{read_json_or_default, write_json_atomic};

/// Filename for persisted GUI settings inside [`crate::storage::app_data_dir`].
pub const SETTINGS_FILE_NAME: &str = "settings.json";

/// Color theme preference for the GUI shell.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeMode {
    /// Cycles through `System -> Dark -> Light -> System`.
    pub fn cycle(self) -> Self {
        match self {
            Self::System => Self::Dark,
            Self::Dark => Self::Light,
            Self::Light => Self::System,
        }
    }

    /// Human-readable label for display in UI controls.
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

/// Three-state override for boolean specification flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TriStateOverride {
    #[default]
    SpecDefault,
    ForceOn,
    ForceOff,
}

impl TriStateOverride {
    /// Converts this override into the optional boolean expected by [`ValidationOptions`].
    pub fn as_option(self) -> Option<bool> {
        match self {
            Self::SpecDefault => None,
            Self::ForceOn => Some(true),
            Self::ForceOff => Some(false),
        }
    }

    /// Human-readable label for display in UI controls.
    pub fn label(self) -> &'static str {
        match self {
            Self::SpecDefault => "Spec default",
            Self::ForceOn => "Force on",
            Self::ForceOff => "Force off",
        }
    }
}

/// Persisted GUI preferences stored in `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub theme: ThemeMode,
    pub sidebar_collapsed: bool,
    pub custom_spec_dir: Option<PathBuf>,
    pub default_max_errors: Option<usize>,
    pub default_quoting: TriStateOverride,
    pub default_map_by_header: TriStateOverride,
    pub default_export_dir: Option<PathBuf>,
    pub auto_open_errors_on_failure: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            sidebar_collapsed: false,
            custom_spec_dir: None,
            default_max_errors: None,
            default_quoting: TriStateOverride::SpecDefault,
            default_map_by_header: TriStateOverride::SpecDefault,
            default_export_dir: None,
            auto_open_errors_on_failure: false,
        }
    }
}

impl AppSettings {
    /// Returns the `settings.json` path under `dir`.
    pub fn file_path(dir: &Path) -> PathBuf {
        dir.join(SETTINGS_FILE_NAME)
    }

    /// Builds default [`ValidationOptions`] from the configured validation preferences.
    pub fn to_validation_options(&self) -> ValidationOptions {
        ValidationOptions {
            max_errors: self.default_max_errors.filter(|&n| n > 0),
            quoting_override: self.default_quoting.as_option(),
            map_by_header_override: self.default_map_by_header.as_option(),
        }
    }

    /// Loads settings from `dir/settings.json`, returning defaults when absent.
    pub fn load_from(dir: &Path) -> Result<Self> {
        read_json_or_default(&Self::file_path(dir))
    }

    /// Atomically saves settings to `dir/settings.json`.
    pub fn save_to(&self, dir: &Path) -> Result<()> {
        write_json_atomic(&Self::file_path(dir), self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_mode_cycles_and_labels() {
        assert_eq!(ThemeMode::System.label(), "System");
        assert_eq!(ThemeMode::Dark.label(), "Dark");
        assert_eq!(ThemeMode::Light.label(), "Light");

        assert_eq!(ThemeMode::System.cycle(), ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.cycle(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.cycle(), ThemeMode::System);
    }

    #[test]
    fn tri_state_override_maps_to_option_and_labels() {
        assert_eq!(TriStateOverride::SpecDefault.as_option(), None);
        assert_eq!(TriStateOverride::ForceOn.as_option(), Some(true));
        assert_eq!(TriStateOverride::ForceOff.as_option(), Some(false));

        assert_eq!(TriStateOverride::SpecDefault.label(), "Spec default");
        assert_eq!(TriStateOverride::ForceOn.label(), "Force on");
        assert_eq!(TriStateOverride::ForceOff.label(), "Force off");
    }

    #[test]
    fn settings_build_validation_options_and_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            AppSettings::load_from(dir.path()).unwrap(),
            AppSettings::default()
        );

        let custom = AppSettings {
            theme: ThemeMode::Dark,
            sidebar_collapsed: true,
            custom_spec_dir: Some(PathBuf::from("/tmp/specs")),
            default_max_errors: Some(250),
            default_quoting: TriStateOverride::ForceOn,
            default_map_by_header: TriStateOverride::ForceOff,
            default_export_dir: Some(PathBuf::from("/tmp/exports")),
            auto_open_errors_on_failure: true,
        };

        let opts = custom.to_validation_options();
        assert_eq!(opts.max_errors, Some(250));
        assert_eq!(opts.quoting_override, Some(true));
        assert_eq!(opts.map_by_header_override, Some(false));

        // Zero max_errors is treated as unbounded.
        let zero_cap = AppSettings {
            default_max_errors: Some(0),
            ..custom.clone()
        };
        assert_eq!(zero_cap.to_validation_options().max_errors, None);

        custom.save_to(dir.path()).unwrap();
        let reloaded = AppSettings::load_from(dir.path()).unwrap();
        assert_eq!(reloaded, custom);
    }
}
