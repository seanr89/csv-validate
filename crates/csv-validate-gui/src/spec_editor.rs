//! UI-independent draft model for the structured Specification Template Editor.
//!
//! Keeps form fields and raw JSON synchronized while running live validation powered by
//! [`csv_validate_core`].

use std::collections::HashSet;
use std::path::PathBuf;

use csv_validate_core::{
    CrossFieldRuleConfig, FileConfig, FooterConfig, TemplateEntry, ValidationConfig,
    format_inferred_spec_json, parse_and_validate_spec_json, validate_file_config,
};

/// Active tab inside the Specification Template Editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorTab {
    Form,
    Json,
}

/// Editable draft for a single column rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDraft {
    pub uid: u64,
    pub name: String,
    pub kind: String,
    pub index: i32,
    pub is_nullable: bool,
    pub min_length: String,
    pub max_length: String,
    pub allowed_values: String,
    pub formats: String,
    pub pattern: Option<String>,
    pub min: Option<String>,
    pub max: Option<String>,
    pub unique: bool,
    pub error_message: String,
    pub expanded: bool,
}

impl ColumnDraft {
    fn from_config(cfg: &ValidationConfig, uid: u64) -> Self {
        let allowed_values = cfg.allowed_values.as_deref().unwrap_or_default().join(", ");
        let formats = cfg.formats.as_deref().unwrap_or_default().join(", ");
        let error_message = cfg.error_message.clone().unwrap_or_default();
        let expanded = !allowed_values.is_empty() || !formats.is_empty();
        Self {
            uid,
            name: cfg.name.clone(),
            kind: cfg.kind.clone(),
            index: cfg.index,
            is_nullable: cfg.is_nullable,
            min_length: cfg.min_length.map(|v| v.to_string()).unwrap_or_default(),
            max_length: cfg.max_length.map(|v| v.to_string()).unwrap_or_default(),
            allowed_values,
            formats,
            pattern: cfg.pattern.clone(),
            min: cfg.min.clone(),
            max: cfg.max.clone(),
            unique: cfg.unique,
            error_message,
            expanded,
        }
    }

    /// Number of optional rule fields currently populated on this column.
    pub fn extra_rules_count(&self) -> usize {
        let mut count = 0;
        if !self.allowed_values.trim().is_empty() {
            count += 1;
        }
        if !self.formats.trim().is_empty() {
            count += 1;
        }
        if !self.error_message.trim().is_empty() {
            count += 1;
        }
        count
    }

    fn to_validation_config(&self) -> (ValidationConfig, Vec<String>) {
        let mut parse_errors = Vec::new();
        let label = if self.name.trim().is_empty() {
            format!("index {}", self.index)
        } else {
            self.name.trim().to_string()
        };

        let min_length =
            parse_optional_i32(&self.min_length, "minLength", &label, &mut parse_errors);
        let max_length =
            parse_optional_i32(&self.max_length, "maxLength", &label, &mut parse_errors);

        let allowed_values = parse_list_field(&self.allowed_values);
        let formats = parse_list_field(&self.formats);
        let error_message = {
            let trimmed = self.error_message.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        };

        (
            ValidationConfig {
                name: self.name.clone(),
                kind: self.kind.clone(),
                index: self.index,
                is_nullable: self.is_nullable,
                min_length,
                max_length,
                allowed_values,
                formats,
                pattern: self.pattern.clone(),
                min: self.min.clone(),
                max: self.max.clone(),
                unique: self.unique,
                error_message,
            },
            parse_errors,
        )
    }
}

/// Complete editable draft for a CSV specification template.
#[derive(Debug, Clone)]
pub struct SpecEditorDraft {
    pub title: String,
    pub source_path: Option<PathBuf>,
    pub tab: EditorTab,
    pub file_type: String,
    /// Displays `\t` literally so single-line text inputs edit tabs cleanly.
    pub delimiter_input: String,
    pub header_line: bool,
    pub has_footer: bool,
    pub footer_config: Option<FooterConfig>,
    pub quoting: bool,
    pub map_by_header: bool,
    pub unique_keys: Option<Vec<Vec<String>>>,
    pub cross_field_rules: Option<Vec<CrossFieldRuleConfig>>,
    pub columns: Vec<ColumnDraft>,
    pub raw_json: String,
    pub raw_dirty: bool,
    pub json_parse_error: Option<String>,
    pub validation_errors: Vec<String>,
    pub warnings: Vec<String>,
    pub save_error: Option<String>,
    pub confirm_overwrite_path: Option<PathBuf>,
    next_uid: u64,
}

impl SpecEditorDraft {
    /// Creates a blank starter specification template with one sample column.
    pub fn new_blank() -> Self {
        let cfg = FileConfig::new(
            "custom",
            ",",
            true,
            vec![ValidationConfig::new("Column0", "string").with_index(0)],
        );
        Self::from_file_config(&cfg, None, "New Specification Template")
    }

    /// Creates an editor draft from an in-memory [`FileConfig`].
    pub fn from_file_config(
        cfg: &FileConfig,
        source_path: Option<PathBuf>,
        title: impl Into<String>,
    ) -> Self {
        let mut sorted_cols = cfg.validation_configs.clone();
        sorted_cols.sort_by_key(|c| c.index);

        let mut next_uid = 1u64;
        let columns: Vec<ColumnDraft> = sorted_cols
            .iter()
            .map(|c| {
                let uid = next_uid;
                next_uid += 1;
                ColumnDraft::from_config(c, uid)
            })
            .collect();

        let mut normalized = cfg.clone();
        normalized.validation_configs = sorted_cols;
        let raw_json = format_inferred_spec_json(&normalized, Some("./spec.schema.json"))
            .unwrap_or_else(|_| serde_json::to_string_pretty(&normalized).unwrap_or_default());

        let mut draft = Self {
            title: title.into(),
            source_path,
            tab: EditorTab::Form,
            file_type: cfg.file_type.clone(),
            delimiter_input: escape_delimiter(&cfg.delimiter),
            header_line: cfg.header_line,
            has_footer: cfg.has_footer,
            footer_config: cfg.footer_config.clone(),
            quoting: cfg.quoting,
            map_by_header: cfg.map_by_header,
            unique_keys: cfg.unique_keys.clone(),
            cross_field_rules: cfg.cross_field_rules.clone(),
            columns,
            raw_json,
            raw_dirty: false,
            json_parse_error: None,
            validation_errors: Vec::new(),
            warnings: Vec::new(),
            save_error: None,
            confirm_overwrite_path: None,
            next_uid,
        };
        draft.revalidate_form();
        draft
    }

    /// Creates an editor draft from any discovered [`TemplateEntry`] (valid, empty, or invalid).
    pub fn from_template_entry(entry: &TemplateEntry) -> Self {
        let source_path =
            (!entry.source_path.trim().is_empty()).then(|| PathBuf::from(&entry.source_path));
        let title = format!("Edit {}", entry.display_name);

        if let Some(desc) = &entry.descriptor {
            let cfg = FileConfig {
                file_type: desc.file_type.clone(),
                delimiter: desc.delimiter.clone(),
                header_line: desc.header_line,
                has_footer: desc.has_footer,
                footer_config: desc.footer_config.clone(),
                quoting: desc.quoting,
                map_by_header: desc.map_by_header,
                unique_keys: desc.unique_keys.clone(),
                cross_field_rules: desc.cross_field_rules.clone(),
                validation_configs: desc.columns.clone(),
            };
            return Self::from_file_config(&cfg, source_path, title);
        }

        if let Some(raw) = &entry.raw_content
            && let Ok(cfg) = serde_json::from_str::<FileConfig>(raw)
        {
            return Self::from_file_config(&cfg, source_path, title);
        }

        let raw_json = entry.raw_content.clone().unwrap_or_default();
        let mut draft = Self {
            title,
            source_path,
            tab: EditorTab::Json,
            file_type: entry.display_name.clone(),
            delimiter_input: ",".into(),
            header_line: true,
            has_footer: false,
            footer_config: None,
            quoting: false,
            map_by_header: false,
            unique_keys: None,
            cross_field_rules: None,
            columns: Vec::new(),
            raw_json,
            raw_dirty: true,
            json_parse_error: None,
            validation_errors: Vec::new(),
            warnings: Vec::new(),
            save_error: None,
            confirm_overwrite_path: None,
            next_uid: 1,
        };
        draft.validate_raw_json();
        draft
    }

    /// Returns the unescaped delimiter string (`\t` -> actual tab).
    pub fn delimiter_value(&self) -> String {
        unescape_delimiter(&self.delimiter_input)
    }

    /// Converts current form fields into a [`FileConfig`] plus any numeric parse errors.
    pub fn to_file_config(&self) -> (FileConfig, Vec<String>) {
        let mut parse_errors = Vec::new();
        let mut validation_configs = Vec::with_capacity(self.columns.len());
        for col in &self.columns {
            let (cfg, errs) = col.to_validation_config();
            parse_errors.extend(errs);
            validation_configs.push(cfg);
        }

        let cfg = FileConfig {
            file_type: self.file_type.clone(),
            delimiter: self.delimiter_value(),
            header_line: self.header_line,
            has_footer: self.has_footer,
            footer_config: self.footer_config.clone(),
            quoting: self.quoting,
            map_by_header: self.map_by_header,
            unique_keys: self.unique_keys.clone(),
            cross_field_rules: self.cross_field_rules.clone(),
            validation_configs,
        };
        (cfg, parse_errors)
    }

    /// Re-validates the structured form and updates `raw_json` to match.
    pub fn sync_form_to_json(&mut self) {
        let (cfg, mut errors) = self.to_file_config();
        errors.extend(validate_file_config(&cfg));
        self.validation_errors = errors;
        self.warnings = if self.columns.is_empty() {
            vec![
                "No columns defined: this template can be saved as empty, but cannot validate files until at least one column is added."
                    .to_string(),
            ]
        } else {
            Vec::new()
        };
        if let Ok(formatted) = format_inferred_spec_json(&cfg, Some("./spec.schema.json")) {
            self.raw_json = formatted;
        }
        self.raw_dirty = false;
        self.json_parse_error = None;
        self.save_error = None;
        self.confirm_overwrite_path = None;
    }

    fn revalidate_form(&mut self) {
        let (cfg, mut errors) = self.to_file_config();
        errors.extend(validate_file_config(&cfg));
        self.validation_errors = errors;
        self.warnings = if self.columns.is_empty() {
            vec![
                "No columns defined: this template can be saved as empty, but cannot validate files until at least one column is added."
                    .to_string(),
            ]
        } else {
            Vec::new()
        };
    }

    /// Marks raw JSON as modified and runs live validation.
    pub fn on_raw_json_changed(&mut self) {
        self.raw_dirty = true;
        self.save_error = None;
        self.confirm_overwrite_path = None;
        self.validate_raw_json();
    }

    fn validate_raw_json(&mut self) {
        match parse_and_validate_spec_json(&self.raw_json) {
            Ok(cfg) => {
                self.json_parse_error = None;
                self.validation_errors.clear();
                self.warnings = if cfg.validation_configs.is_empty() {
                    vec![
                        "No columns defined: this template can be saved as empty, but cannot validate files until at least one column is added."
                            .to_string(),
                    ]
                } else {
                    Vec::new()
                };
            }
            Err(errors) => {
                self.json_parse_error = None;
                self.validation_errors = errors;
                self.warnings.clear();
            }
        }
    }

    /// Switches between [`EditorTab::Form`] and [`EditorTab::Json`], syncing state in both directions.
    ///
    /// Switching from JSON to Form when the JSON cannot be deserialized as a [`FileConfig`]
    /// leaves the editor on the JSON tab and populates `json_parse_error` so edits are never lost.
    pub fn switch_tab(&mut self, target: EditorTab) {
        if self.tab == target {
            return;
        }
        match target {
            EditorTab::Json => {
                if !self.raw_dirty {
                    self.sync_form_to_json();
                } else {
                    self.validate_raw_json();
                }
                self.tab = EditorTab::Json;
            }
            EditorTab::Form => {
                if self.raw_dirty {
                    match serde_json::from_str::<FileConfig>(&self.raw_json) {
                        Ok(cfg) => {
                            self.apply_file_config_to_form(&cfg);
                            self.raw_dirty = false;
                            self.json_parse_error = None;
                            self.revalidate_form();
                            self.tab = EditorTab::Form;
                        }
                        Err(err) => {
                            self.json_parse_error = Some(format!(
                                "Fix JSON syntax/structure before switching to Form view: {err}"
                            ));
                        }
                    }
                } else {
                    self.json_parse_error = None;
                    self.revalidate_form();
                    self.tab = EditorTab::Form;
                }
            }
        }
    }

    fn apply_file_config_to_form(&mut self, cfg: &FileConfig) {
        self.file_type = cfg.file_type.clone();
        self.delimiter_input = escape_delimiter(&cfg.delimiter);
        self.header_line = cfg.header_line;
        self.has_footer = cfg.has_footer;
        self.footer_config = cfg.footer_config.clone();
        self.quoting = cfg.quoting;
        self.map_by_header = cfg.map_by_header;
        self.unique_keys = cfg.unique_keys.clone();
        self.cross_field_rules = cfg.cross_field_rules.clone();

        let mut sorted = cfg.validation_configs.clone();
        sorted.sort_by_key(|c| c.index);
        self.columns = sorted
            .iter()
            .map(|c| {
                let uid = self.next_uid;
                self.next_uid += 1;
                ColumnDraft::from_config(c, uid)
            })
            .collect();
    }

    /// Pretty-prints `raw_json` using repository 4-space formatting and re-validates.
    pub fn format_raw_json(&mut self) {
        match serde_json::from_str::<FileConfig>(&self.raw_json) {
            Ok(cfg) => {
                if let Ok(formatted) = format_inferred_spec_json(&cfg, Some("./spec.schema.json")) {
                    self.raw_json = formatted;
                    self.json_parse_error = None;
                    self.raw_dirty = true;
                    self.validate_raw_json();
                }
            }
            Err(err) => {
                self.json_parse_error = Some(format!("Unable to format invalid JSON: {err}"));
            }
        }
    }

    /// Appends a new column with a unique default name and next contiguous index.
    pub fn add_column(&mut self) {
        let existing: HashSet<String> = self
            .columns
            .iter()
            .map(|c| c.name.trim().to_lowercase())
            .collect();
        let mut n = self.columns.len();
        let mut name = format!("Column{n}");
        while existing.contains(&name.to_lowercase()) {
            n += 1;
            name = format!("Column{n}");
        }
        let uid = self.next_uid;
        self.next_uid += 1;
        self.columns.push(ColumnDraft {
            uid,
            name,
            kind: "string".into(),
            index: self.columns.len() as i32,
            is_nullable: false,
            min_length: String::new(),
            max_length: String::new(),
            allowed_values: String::new(),
            formats: String::new(),
            pattern: None,
            min: None,
            max: None,
            unique: false,
            error_message: String::new(),
            expanded: true,
        });
        self.sync_form_to_json();
    }

    /// Removes the column at `pos`, re-indexes remaining columns `0..N-1`, and re-syncs.
    pub fn remove_column(&mut self, pos: usize) {
        if pos < self.columns.len() {
            self.columns.remove(pos);
            self.renumber_indices();
            self.sync_form_to_json();
        }
    }

    /// Moves the column at `pos` one position up, re-indexes `0..N-1`, and re-syncs.
    pub fn move_column_up(&mut self, pos: usize) {
        if pos > 0 && pos < self.columns.len() {
            self.columns.swap(pos - 1, pos);
            self.renumber_indices();
            self.sync_form_to_json();
        }
    }

    /// Moves the column at `pos` one position down, re-indexes `0..N-1`, and re-syncs.
    pub fn move_column_down(&mut self, pos: usize) {
        if pos + 1 < self.columns.len() {
            self.columns.swap(pos, pos + 1);
            self.renumber_indices();
            self.sync_form_to_json();
        }
    }

    /// Re-assigns contiguous 0-based indices matching the current row order and re-syncs.
    pub fn reindex_columns(&mut self) {
        self.renumber_indices();
        self.sync_form_to_json();
    }

    /// Returns `true` when column indices do not match `0..columns.len()`.
    pub fn has_non_contiguous_indices(&self) -> bool {
        self.columns
            .iter()
            .enumerate()
            .any(|(i, c)| c.index != i as i32)
    }

    fn renumber_indices(&mut self) {
        for (i, col) in self.columns.iter_mut().enumerate() {
            col.index = i as i32;
        }
    }

    /// Returns `true` when the draft passes all validation checks with no parse errors.
    pub fn can_save(&self) -> bool {
        self.validation_errors.is_empty() && self.json_parse_error.is_none()
    }

    /// Validates and returns `(file_type, json)` ready to write to disk.
    pub fn json_for_save(&self) -> Result<(String, String), String> {
        let json = self.raw_json.clone();
        match parse_and_validate_spec_json(&json) {
            Ok(cfg) => Ok((cfg.file_type, json)),
            Err(errors) => Err(format!("Invalid specification:\n- {}", errors.join("\n- "))),
        }
    }
}

fn escape_delimiter(raw: &str) -> String {
    if raw == "\t" {
        r"\t".to_string()
    } else {
        raw.to_string()
    }
}

fn unescape_delimiter(raw: &str) -> String {
    if raw == r"\t" {
        "\t".to_string()
    } else {
        raw.to_string()
    }
}

fn parse_optional_i32(
    raw: &str,
    field: &str,
    col_label: &str,
    errors: &mut Vec<String>,
) -> Option<i32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.parse::<i32>() {
        Ok(v) => Some(v),
        Err(_) => {
            errors.push(format!(
                "column '{col_label}' has non-integer {field} '{trimmed}'."
            ));
            None
        }
    }
}

fn parse_list_field(raw: &str) -> Option<Vec<String>> {
    let items: Vec<String> = raw
        .split([',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    (!items.is_empty()).then_some(items)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use csv_validate_core::{
        SpecDescriptor, SpecInferOptions, SpecificationSelector, TemplateStatus, ValidatorService,
        infer_spec_from_file,
    };

    use super::*;
    use crate::engine::Engine;

    #[test]
    fn form_edits_sync_to_json_and_validate_live() {
        let mut draft = SpecEditorDraft::new_blank();
        assert!(draft.can_save());
        assert_eq!(draft.columns.len(), 1);

        draft.file_type = "orders".into();
        draft.delimiter_input = r"\t".into();
        draft.map_by_header = true;
        draft.has_footer = true;
        draft.columns[0].name = "Status".into();
        draft.columns[0].allowed_values = "Open, Closed".into();
        draft.columns[0].min_length = "4".into();
        draft.columns[0].max_length = "6".into();
        draft.sync_form_to_json();

        assert!(draft.can_save());
        assert!(draft.raw_json.contains("\"fileType\": \"orders\""));
        assert!(draft.raw_json.contains("\"delimiter\": \"\\t\""));
        assert!(draft.raw_json.contains("\"mapByHeader\": true"));
        assert!(draft.raw_json.contains("\"hasFooter\": true"));
        assert!(draft.raw_json.contains("\"Open\""));
        assert!(draft.raw_json.contains("\"Closed\""));

        // Non-integer maxLength produces validation error
        draft.columns[0].max_length = "abc".into();
        draft.sync_form_to_json();
        assert!(!draft.can_save());
        assert!(
            draft
                .validation_errors
                .iter()
                .any(|e| e.contains("non-integer maxLength"))
        );

        // Fix and verify save payload
        draft.columns[0].max_length = "6".into();
        draft.sync_form_to_json();
        let (ft, json) = draft.json_for_save().unwrap();
        assert_eq!(ft, "orders");
        assert!(json.contains("\"$schema\": \"./spec.schema.json\""));
    }

    #[test]
    fn add_remove_reorder_and_reindex_columns() {
        let mut draft = SpecEditorDraft::new_blank();
        draft.add_column();
        draft.add_column();
        assert_eq!(draft.columns.len(), 3);
        assert_eq!(
            draft.columns.iter().map(|c| c.index).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );

        draft.columns[0].name = "First".into();
        draft.columns[1].name = "Second".into();
        draft.columns[2].name = "Third".into();

        draft.move_column_up(2);
        assert_eq!(
            draft
                .columns
                .iter()
                .map(|c| (c.index, c.name.as_str()))
                .collect::<Vec<_>>(),
            vec![(0, "First"), (1, "Third"), (2, "Second")]
        );

        draft.move_column_down(0);
        assert_eq!(
            draft
                .columns
                .iter()
                .map(|c| (c.index, c.name.as_str()))
                .collect::<Vec<_>>(),
            vec![(0, "Third"), (1, "First"), (2, "Second")]
        );

        draft.remove_column(1);
        assert_eq!(
            draft
                .columns
                .iter()
                .map(|c| (c.index, c.name.as_str()))
                .collect::<Vec<_>>(),
            vec![(0, "Third"), (1, "Second")]
        );

        draft.columns[1].index = 5;
        assert!(draft.has_non_contiguous_indices());
        draft.sync_form_to_json();
        assert!(!draft.can_save());

        draft.reindex_columns();
        assert!(!draft.has_non_contiguous_indices());
        assert!(draft.can_save());
    }

    #[test]
    fn json_tab_sync_and_syntax_error_protection() {
        let mut draft = SpecEditorDraft::new_blank();
        draft.switch_tab(EditorTab::Json);
        assert_eq!(draft.tab, EditorTab::Json);

        // Invalid syntax blocks switch to Form and preserves user edits
        let broken = "{ not valid json";
        draft.raw_json = broken.into();
        draft.on_raw_json_changed();
        assert!(!draft.can_save());
        draft.switch_tab(EditorTab::Form);
        assert_eq!(draft.tab, EditorTab::Json);
        assert_eq!(draft.raw_json, broken);
        assert!(draft.json_parse_error.is_some());

        // Structurally valid JSON with semantic error switches to Form showing diagnostics
        draft.raw_json = r#"{"fileType":"x","delimiter":",","headerLine":false,"mapByHeader":true,"validationConfigs":[{"name":"A","type":"bogustype","index":0}]}"#.into();
        draft.on_raw_json_changed();
        assert!(!draft.can_save());
        draft.switch_tab(EditorTab::Form);
        assert_eq!(draft.tab, EditorTab::Form);
        assert!(draft.json_parse_error.is_none());
        assert!(
            draft
                .validation_errors
                .iter()
                .any(|e| e.contains("mapByHeader"))
        );
        assert!(
            draft
                .validation_errors
                .iter()
                .any(|e| e.contains("unsupported type 'bogustype'"))
        );
    }

    #[test]
    fn from_template_entry_handles_valid_empty_and_invalid_templates() {
        let valid = TemplateEntry {
            id: "orders".into(),
            display_name: "orders".into(),
            status: TemplateStatus::Valid,
            source_file: "Orders_Spec.json".into(),
            source_path: "/specs/Orders_Spec.json".into(),
            descriptor: Some(SpecDescriptor {
                file_type: "orders".into(),
                delimiter: "|".into(),
                header_line: true,
                columns: vec![ValidationConfig::new("Id", "int").with_index(0)],
                ..Default::default()
            }),
            summary: None,
            error: None,
            raw_content: None,
        };
        let d_valid = SpecEditorDraft::from_template_entry(&valid);
        assert_eq!(d_valid.tab, EditorTab::Form);
        assert!(d_valid.can_save());

        let empty = TemplateEntry {
            id: "empty".into(),
            display_name: "empty".into(),
            status: TemplateStatus::Empty,
            source_file: "Empty_Spec.json".into(),
            source_path: "/specs/Empty_Spec.json".into(),
            descriptor: Some(SpecDescriptor {
                file_type: "empty".into(),
                delimiter: ",".into(),
                header_line: true,
                columns: vec![],
                ..Default::default()
            }),
            summary: None,
            error: None,
            raw_content: None,
        };
        let d_empty = SpecEditorDraft::from_template_entry(&empty);
        assert_eq!(d_empty.tab, EditorTab::Form);
        assert!(d_empty.can_save());
        assert!(!d_empty.warnings.is_empty());

        let invalid = TemplateEntry {
            id: "Broken_Spec.json".into(),
            display_name: "Broken_Spec".into(),
            status: TemplateStatus::Invalid,
            source_file: "Broken_Spec.json".into(),
            source_path: "/specs/Broken_Spec.json".into(),
            descriptor: None,
            summary: None,
            error: Some("syntax error".into()),
            raw_content: Some("{ broken".into()),
        };
        let d_invalid = SpecEditorDraft::from_template_entry(&invalid);
        assert_eq!(d_invalid.tab, EditorTab::Json);
        assert_eq!(d_invalid.raw_json, "{ broken");
        assert!(!d_invalid.can_save());
    }

    #[test]
    fn round_trips_inferred_edited_saved_spec_through_selector_and_validator() {
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("sales.csv");
        fs::write(&csv, "Id,Region,Amount\n1,EU,10.50\n2,US,20.00\n").unwrap();

        let inferred = infer_spec_from_file(&csv, &SpecInferOptions::default()).unwrap();
        let mut draft = SpecEditorDraft::from_file_config(&inferred, None, "Edit inferred");

        draft.file_type = "sales_custom".into();
        draft.map_by_header = true;
        draft.columns[1].allowed_values = "EU, US, APAC".into();
        draft.columns[1].max_length = "4".into();
        draft.columns[2].min_length = String::new();
        draft.columns[2].max_length = String::new();
        draft.sync_form_to_json();
        assert!(draft.can_save());

        let (ft, json) = draft.json_for_save().unwrap();
        let spec_dir = dir.path().join("specs");
        let engine_path = spec_dir.join("SalesCustom_Spec.json");
        Engine::save_spec_json(&engine_path, &json).unwrap();

        let selector = SpecificationSelector::from_directory(&spec_dir);
        assert!(selector.load_errors().is_empty());
        let loaded = selector.get_file_config(&ft).unwrap();

        let reordered = dir.path().join("sales_reordered.csv");
        fs::write(&reordered, "Amount,Id,Region\n99.95,3,APAC\n").unwrap();
        let report = ValidatorService::new()
            .validate_file_report(&reordered, loaded)
            .unwrap();
        assert_eq!(report.stats.unwrap().invalid_lines, 0);
    }
}
