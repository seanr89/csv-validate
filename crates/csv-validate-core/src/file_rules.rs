//! File-level and cross-field validation rules evaluated across data rows.
//!
//! Provides the [`FileRule`] and [`FileRuleState`] traits along with built-in
//! [`UniqueKeyFileRule`] (single-column and composite uniqueness checks) and
//! [`CrossFieldFileRule`] (per-row cross-column comparison invariants).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use crate::date_format::parse_dotnet_datetime_value;
use crate::models::{
    CrossFieldOperator, CrossFieldRuleConfig, FileConfig, LineResult, RecordResult,
    ValidationConfig,
};
use crate::rules::RuleMessageFormatter;
use crate::type_validator::{TypeValidator, TypeValidatorTrait};

/// View of a single data row passed to [`FileRuleState::on_row`].
///
/// Maps values both by raw file position and by specification column index so
/// rules behave identically under positional and `mapByHeader` modes.
pub struct RowContext<'a> {
    line_count: u64,
    file_config: &'a FileConfig,
    fields: &'a [&'a str],
    values_by_config_index: Vec<Option<&'a str>>,
}

impl<'a> RowContext<'a> {
    pub fn new(
        line_count: u64,
        file_config: &'a FileConfig,
        fields: &'a [&'a str],
        values_by_config_index: Vec<Option<&'a str>>,
    ) -> Self {
        Self {
            line_count,
            file_config,
            fields,
            values_by_config_index,
        }
    }

    pub fn line_count(&self) -> u64 {
        self.line_count
    }

    pub fn file_config(&self) -> &FileConfig {
        self.file_config
    }

    pub fn fields(&self) -> &[&str] {
        self.fields
    }

    /// Returns the raw field value for the column with specification `index`.
    pub fn get_by_index(&self, config_index: i32) -> Option<&str> {
        if config_index < 0 {
            return None;
        }
        self.values_by_config_index
            .get(config_index as usize)
            .copied()
            .flatten()
    }

    /// Returns the raw field value for the column matching `column_name` (case-insensitively).
    pub fn get_by_name(&self, column_name: &str) -> Option<&str> {
        let cfg = self
            .file_config
            .validation_configs
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(column_name))?;
        self.get_by_index(cfg.index)
    }
}

/// Per-file stateful evaluator created by a [`FileRule`] for each validation run.
pub trait FileRuleState {
    /// Evaluates cross-field or streaming state checks for a single data row.
    fn on_row(&mut self, _row: &RowContext<'_>) -> Vec<RecordResult> {
        Vec::new()
    }

    /// Evaluates aggregate end-of-file checks once all data rows have been processed.
    fn finish(&mut self, _data_row_count: u64, _file_config: &FileConfig) -> Vec<LineResult> {
        Vec::new()
    }
}

/// Extensible file-level and cross-field validation rule factory.
pub trait FileRule: Send + Sync {
    /// Creates a fresh [`FileRuleState`] for a single file validation run.
    fn create_state(&self, file_config: &FileConfig) -> Box<dyn FileRuleState>;
}

/// Built-in [`FileRule`] enforcing single-column (`unique: true` or 1-column `uniqueKeys`)
/// and composite multi-column (`uniqueKeys`) uniqueness across data rows.
#[derive(Debug, Default, Clone, Copy)]
pub struct UniqueKeyFileRule;

impl UniqueKeyFileRule {
    pub fn new() -> Self {
        Self
    }
}

impl FileRule for UniqueKeyFileRule {
    fn create_state(&self, file_config: &FileConfig) -> Box<dyn FileRuleState> {
        let mut single_trackers: Vec<SingleColumnTracker> = Vec::new();
        let mut composite_trackers: Vec<CompositeKeyTracker> = Vec::new();

        for col in &file_config.validation_configs {
            if col.unique {
                single_trackers.push(SingleColumnTracker {
                    config_index: col.index,
                    name: col.name.clone(),
                    error_message: col.error_message.clone(),
                    seen: HashMap::new(),
                });
            }
        }

        if let Some(groups) = &file_config.unique_keys {
            for group in groups {
                if group.len() == 1 {
                    if let Some(col) = file_config
                        .validation_configs
                        .iter()
                        .find(|c| c.name.eq_ignore_ascii_case(&group[0]))
                    {
                        let already_tracked =
                            single_trackers.iter().any(|t| t.config_index == col.index);
                        if !already_tracked {
                            single_trackers.push(SingleColumnTracker {
                                config_index: col.index,
                                name: col.name.clone(),
                                error_message: col.error_message.clone(),
                                seen: HashMap::new(),
                            });
                        }
                    }
                } else if group.len() > 1 {
                    let resolved: Vec<(i32, String)> = group
                        .iter()
                        .filter_map(|name| {
                            file_config
                                .validation_configs
                                .iter()
                                .find(|c| c.name.eq_ignore_ascii_case(name))
                                .map(|c| (c.index, c.name.clone()))
                        })
                        .collect();
                    if resolved.len() == group.len() {
                        composite_trackers.push(CompositeKeyTracker {
                            columns: resolved,
                            seen: HashMap::new(),
                        });
                    }
                }
            }
        }

        Box::new(UniqueKeyState {
            single_trackers,
            composite_trackers,
        })
    }
}

struct SingleColumnTracker {
    config_index: i32,
    name: String,
    error_message: Option<String>,
    seen: HashMap<String, u64>,
}

struct CompositeKeyTracker {
    columns: Vec<(i32, String)>,
    seen: HashMap<Vec<String>, u64>,
}

struct UniqueKeyState {
    single_trackers: Vec<SingleColumnTracker>,
    composite_trackers: Vec<CompositeKeyTracker>,
}

impl FileRuleState for UniqueKeyState {
    fn on_row(&mut self, row: &RowContext<'_>) -> Vec<RecordResult> {
        let mut errors = Vec::new();
        let line_count = row.line_count();

        for tracker in &mut self.single_trackers {
            let Some(value) = row.get_by_index(tracker.config_index) else {
                continue;
            };
            if value.is_empty() {
                continue;
            }
            if let Some(&first_line) = tracker.seen.get(value) {
                let detail = format!("Duplicate value '{value}' (first seen on line {first_line})");
                let message = RuleMessageFormatter::format_error_message(
                    tracker.config_index,
                    &tracker.name,
                    value,
                    &detail,
                    tracker.error_message.as_deref(),
                );
                errors.push(RecordResult::field(
                    line_count,
                    tracker.config_index,
                    tracker.name.clone(),
                    value,
                    false,
                    Some(message),
                ));
            } else {
                tracker.seen.insert(value.to_string(), line_count);
            }
        }

        for tracker in &mut self.composite_trackers {
            let mut key_parts = Vec::with_capacity(tracker.columns.len());
            let mut all_present = true;
            for (idx, _) in &tracker.columns {
                match row.get_by_index(*idx) {
                    Some(val) => key_parts.push(val.to_string()),
                    None => {
                        all_present = false;
                        break;
                    }
                }
            }
            if !all_present || key_parts.iter().all(String::is_empty) {
                continue;
            }

            if let Some(&first_line) = tracker.seen.get(&key_parts) {
                let names: Vec<&str> = tracker.columns.iter().map(|(_, n)| n.as_str()).collect();
                let joined_key = key_parts.join("|");
                let message = format!(
                    "Columns [{}]: Duplicate composite key '{}' (first seen on line {}).",
                    names.join(", "),
                    joined_key,
                    first_line
                );
                errors.push(RecordResult::line(
                    line_count,
                    joined_key,
                    false,
                    Some(message),
                ));
            } else {
                tracker.seen.insert(key_parts, line_count);
            }
        }

        errors
    }
}

/// Built-in [`FileRule`] evaluating per-row cross-column comparison rules
/// (`file_config.cross_field_rules`).
pub struct CrossFieldFileRule {
    type_validator: Arc<dyn TypeValidatorTrait>,
}

impl Default for CrossFieldFileRule {
    fn default() -> Self {
        Self::new(Arc::new(TypeValidator::new()))
    }
}

impl CrossFieldFileRule {
    pub fn new(type_validator: Arc<dyn TypeValidatorTrait>) -> Self {
        Self { type_validator }
    }
}

impl FileRule for CrossFieldFileRule {
    fn create_state(&self, file_config: &FileConfig) -> Box<dyn FileRuleState> {
        let mut resolved = Vec::new();
        if let Some(rules) = &file_config.cross_field_rules {
            for rule in rules {
                let left = file_config
                    .validation_configs
                    .iter()
                    .find(|c| c.name.eq_ignore_ascii_case(&rule.left_column))
                    .cloned();
                let right = file_config
                    .validation_configs
                    .iter()
                    .find(|c| c.name.eq_ignore_ascii_case(&rule.right_column))
                    .cloned();
                if let (Some(left_col), Some(right_col)) = (left, right) {
                    resolved.push(ResolvedCrossFieldRule {
                        rule: rule.clone(),
                        left_col,
                        right_col,
                    });
                }
            }
        }

        Box::new(CrossFieldState {
            rules: resolved,
            default_date_formats: self.type_validator.default_date_formats(),
            default_datetime_formats: self.type_validator.default_datetime_formats(),
        })
    }
}

struct ResolvedCrossFieldRule {
    rule: CrossFieldRuleConfig,
    left_col: ValidationConfig,
    right_col: ValidationConfig,
}

struct CrossFieldState {
    rules: Vec<ResolvedCrossFieldRule>,
    default_date_formats: Vec<String>,
    default_datetime_formats: Vec<String>,
}

impl FileRuleState for CrossFieldState {
    fn on_row(&mut self, row: &RowContext<'_>) -> Vec<RecordResult> {
        let mut errors = Vec::new();
        let line_count = row.line_count();

        for item in &self.rules {
            let (Some(left_val), Some(right_val)) = (
                row.get_by_index(item.left_col.index),
                row.get_by_index(item.right_col.index),
            ) else {
                continue;
            };
            if left_val.is_empty() || right_val.is_empty() {
                continue;
            }

            let Some(ordering) = compare_cross_field_values(
                left_val,
                &item.left_col,
                right_val,
                &item.right_col,
                &self.default_date_formats,
                &self.default_datetime_formats,
            ) else {
                continue;
            };

            if !operator_satisfied(item.rule.operator, ordering) {
                let detail = format!(
                    "Cross-field rule failed: '{}' ('{}') must be {} '{}' ('{}')",
                    item.left_col.name,
                    left_val,
                    item.rule.operator.symbol(),
                    item.right_col.name,
                    right_val
                );
                let message = RuleMessageFormatter::format_error_message(
                    item.left_col.index,
                    &item.left_col.name,
                    left_val,
                    &detail,
                    item.rule.error_message.as_deref(),
                );
                errors.push(RecordResult::field(
                    line_count,
                    item.left_col.index,
                    item.left_col.name.clone(),
                    left_val,
                    false,
                    Some(message),
                ));
            }
        }

        errors
    }
}

fn is_numeric_type(kind: &str) -> bool {
    matches!(
        kind.trim().to_ascii_lowercase().as_str(),
        "int" | "i64" | "long" | "decimal" | "double"
    )
}

fn is_temporal_type(kind: &str) -> bool {
    matches!(
        kind.trim().to_ascii_lowercase().as_str(),
        "date" | "datetime"
    )
}

fn parse_decimal_strict(value: &str) -> Option<Decimal> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.contains(',') || trimmed.contains('_') {
        return None;
    }
    Decimal::from_str_exact(trimmed).ok()
}

fn parse_double_non_nan(value: &str) -> Option<f64> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.contains(',') || trimmed.contains('_') {
        return None;
    }
    let parsed = trimmed.parse::<f64>().ok()?;
    (!parsed.is_nan()).then_some(parsed)
}

fn parse_temporal_value(
    value: &str,
    col: &ValidationConfig,
    default_date_formats: &[String],
    default_datetime_formats: &[String],
) -> Option<NaiveDateTime> {
    let is_datetime = col.kind.trim().eq_ignore_ascii_case("datetime");
    let formats = match col.formats.as_deref() {
        Some(custom) if !custom.is_empty() => custom,
        _ if is_datetime => default_datetime_formats,
        _ => default_date_formats,
    };
    formats
        .iter()
        .find_map(|fmt| parse_dotnet_datetime_value(value, fmt))
}

fn compare_cross_field_values(
    left_val: &str,
    left_col: &ValidationConfig,
    right_val: &str,
    right_col: &ValidationConfig,
    default_date_formats: &[String],
    default_datetime_formats: &[String],
) -> Option<Ordering> {
    let left_kind = left_col.kind.trim().to_ascii_lowercase();
    let right_kind = right_col.kind.trim().to_ascii_lowercase();

    if is_numeric_type(&left_kind) && is_numeric_type(&right_kind) {
        if left_kind == "double" || right_kind == "double" {
            let l = parse_double_non_nan(left_val)?;
            let r = parse_double_non_nan(right_val)?;
            return l.partial_cmp(&r);
        }
        let l = parse_decimal_strict(left_val)?;
        let r = parse_decimal_strict(right_val)?;
        return Some(l.cmp(&r));
    }

    if is_temporal_type(&left_kind) && is_temporal_type(&right_kind) {
        let l = parse_temporal_value(
            left_val,
            left_col,
            default_date_formats,
            default_datetime_formats,
        )?;
        let r = parse_temporal_value(
            right_val,
            right_col,
            default_date_formats,
            default_datetime_formats,
        )?;
        return Some(l.cmp(&r));
    }

    Some(left_val.cmp(right_val))
}

fn operator_satisfied(op: CrossFieldOperator, ord: Ordering) -> bool {
    match op {
        CrossFieldOperator::Eq => ord == Ordering::Equal,
        CrossFieldOperator::Ne => ord != Ordering::Equal,
        CrossFieldOperator::Lt => ord == Ordering::Less,
        CrossFieldOperator::Lte => ord != Ordering::Greater,
        CrossFieldOperator::Gt => ord == Ordering::Greater,
        CrossFieldOperator::Gte => ord != Ordering::Less,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_key_rule_detects_single_and_composite_duplicates_and_skips_empties() {
        let mut cfg = FileConfig::new(
            "orders",
            ",",
            true,
            vec![
                ValidationConfig::new("OrderId", "string")
                    .with_index(0)
                    .with_nullable(true)
                    .with_unique(true)
                    .with_error_message("OrderId must be unique."),
                ValidationConfig::new("Region", "string")
                    .with_index(1)
                    .with_nullable(true),
                ValidationConfig::new("Code", "string")
                    .with_index(2)
                    .with_nullable(true),
            ],
        );
        cfg.unique_keys = Some(vec![vec!["Region".into(), "Code".into()]]);

        let rule = UniqueKeyFileRule::new();
        let mut state = rule.create_state(&cfg);

        // Row 2: valid
        let f1 = ["O-1", "US", "A"];
        let r1 = RowContext::new(2, &cfg, &f1, vec![Some("O-1"), Some("US"), Some("A")]);
        assert!(state.on_row(&r1).is_empty());

        // Row 3: empty OrderId & all-empty composite -> skipped
        let f2 = ["", "", ""];
        let r2 = RowContext::new(3, &cfg, &f2, vec![Some(""), Some(""), Some("")]);
        assert!(state.on_row(&r2).is_empty());

        // Row 4: second empty OrderId & all-empty composite -> still skipped
        let f3 = ["", "", ""];
        let r3 = RowContext::new(4, &cfg, &f3, vec![Some(""), Some(""), Some("")]);
        assert!(state.on_row(&r3).is_empty());

        // Row 5: duplicate OrderId and duplicate composite (US, A)
        let f4 = ["O-1", "US", "A"];
        let r4 = RowContext::new(5, &cfg, &f4, vec![Some("O-1"), Some("US"), Some("A")]);
        let errs = state.on_row(&r4);
        assert_eq!(errs.len(), 2);
        assert_eq!(errs[0].field_name.as_deref(), Some("OrderId"));
        assert!(
            errs[0]
                .error_message
                .as_deref()
                .unwrap()
                .contains("Duplicate value 'O-1' (first seen on line 2). OrderId must be unique.")
        );
        assert!(errs[1].field_name.is_none());
        assert!(errs[1].error_message.as_deref().unwrap().contains(
            "Columns [Region, Code]: Duplicate composite key 'US|A' (first seen on line 2)."
        ));
    }

    #[test]
    fn cross_field_rule_compares_numeric_temporal_and_string_columns() {
        let mut cfg = FileConfig::new(
            "events",
            ",",
            true,
            vec![
                ValidationConfig::new("StartDate", "date")
                    .with_index(0)
                    .with_formats(vec!["yyyy-MM-dd".into()]),
                ValidationConfig::new("EndDate", "date")
                    .with_index(1)
                    .with_formats(vec!["yyyy-MM-dd".into()]),
                ValidationConfig::new("MinAmt", "decimal").with_index(2),
                ValidationConfig::new("MaxAmt", "decimal").with_index(3),
                ValidationConfig::new("TagA", "string").with_index(4),
                ValidationConfig::new("TagB", "string").with_index(5),
            ],
        );
        cfg.cross_field_rules = Some(vec![
            CrossFieldRuleConfig {
                left_column: "StartDate".into(),
                operator: CrossFieldOperator::Lte,
                right_column: "EndDate".into(),
                error_message: Some("StartDate must be on or before EndDate.".into()),
            },
            CrossFieldRuleConfig {
                left_column: "MinAmt".into(),
                operator: CrossFieldOperator::Lt,
                right_column: "MaxAmt".into(),
                error_message: None,
            },
            CrossFieldRuleConfig {
                left_column: "TagA".into(),
                operator: CrossFieldOperator::Ne,
                right_column: "TagB".into(),
                error_message: None,
            },
        ]);

        let rule = CrossFieldFileRule::default();
        let mut state = rule.create_state(&cfg);

        // Passing row
        let ok_fields = ["2025-01-01", "2025-01-01", "10.00", "20.50", "foo", "bar"];
        let ok_row = RowContext::new(
            2,
            &cfg,
            &ok_fields,
            ok_fields.iter().map(|s| Some(*s)).collect(),
        );
        assert!(state.on_row(&ok_row).is_empty());

        // Failing row on all 3 rules
        let bad_fields = ["2025-02-01", "2025-01-01", "20.00", "20.00", "same", "same"];
        let bad_row = RowContext::new(
            3,
            &cfg,
            &bad_fields,
            bad_fields.iter().map(|s| Some(*s)).collect(),
        );
        let errs = state.on_row(&bad_row);
        assert_eq!(errs.len(), 3);
        assert!(
            errs[0]
                .error_message
                .as_deref()
                .unwrap()
                .contains("StartDate must be on or before EndDate.")
        );
        assert!(errs[1].error_message.as_deref().unwrap().contains("<"));
        assert!(errs[2].error_message.as_deref().unwrap().contains("!="));

        // Unparseable numeric value is skipped gracefully (handled by TypeFieldRule)
        let unparseable = ["2025-01-01", "2025-02-01", "oops", "20.00", "a", "b"];
        let skip_row = RowContext::new(
            4,
            &cfg,
            &unparseable,
            unparseable.iter().map(|s| Some(*s)).collect(),
        );
        assert!(state.on_row(&skip_row).is_empty());
    }
}
