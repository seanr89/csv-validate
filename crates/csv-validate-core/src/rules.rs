use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use chrono::{NaiveDate, NaiveDateTime};
use regex::Regex;
use rust_decimal::Decimal;

use crate::date_format::parse_dotnet_datetime_value;
use crate::models::{RecordResult, ValidationConfig};
use crate::type_validator::{TypeValidator, TypeValidatorTrait};

/// Result of evaluating an individual field validation rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldRuleResult {
    /// Validation record produced by the rule (valid or invalid), or `None` if it passed cleanly.
    pub record_result: Option<RecordResult>,
    /// Whether subsequent rules for this field should be evaluated.
    pub should_continue: bool,
}

impl FieldRuleResult {
    pub fn pass_continue() -> Self {
        Self {
            record_result: None,
            should_continue: true,
        }
    }

    pub fn stop(record_result: RecordResult) -> Self {
        Self {
            record_result: Some(record_result),
            should_continue: false,
        }
    }
}

/// Defines a single field validation rule in the pipeline (`Required`, `Length`, `AllowedValues`, `Type`, ...).
pub trait FieldRule: Send + Sync {
    fn validate(
        &self,
        line_count: u64,
        field_index: i32,
        field: &str,
        config: &ValidationConfig,
    ) -> FieldRuleResult;
}

/// Formats descriptive validation error messages matching .NET `RuleMessageFormatter`.
pub struct RuleMessageFormatter;

impl RuleMessageFormatter {
    pub fn format_error_message(
        field_index: i32,
        field_name: &str,
        _value: &str,
        specific_detail: &str,
        configured_message: Option<&str>,
    ) -> String {
        let prefix = format!("Field '{field_name}' at index {field_index}");
        match configured_message {
            Some(msg) if !msg.trim().is_empty() => format!("{prefix}: {specific_detail}. {msg}"),
            _ => format!("{prefix}: {specific_detail}."),
        }
    }
}

/// Validates null and empty constraints for a field.
#[derive(Debug, Default, Clone, Copy)]
pub struct RequiredFieldRule;

impl FieldRule for RequiredFieldRule {
    fn validate(
        &self,
        line_count: u64,
        field_index: i32,
        field: &str,
        config: &ValidationConfig,
    ) -> FieldRuleResult {
        if field.is_empty() {
            if !config.is_nullable {
                let message = RuleMessageFormatter::format_error_message(
                    field_index,
                    &config.name,
                    field,
                    "Field is required and cannot be empty",
                    config.error_message.as_deref(),
                );
                return FieldRuleResult::stop(RecordResult::field(
                    line_count,
                    field_index,
                    config.name.clone(),
                    field,
                    false,
                    Some(message),
                ));
            }

            // Valid: nullable and empty — records a passing result and stops subsequent checks.
            return FieldRuleResult::stop(RecordResult::field(
                line_count,
                field_index,
                config.name.clone(),
                field,
                true,
                Some(String::new()),
            ));
        }

        FieldRuleResult::pass_continue()
    }
}

/// Validates minimum and maximum character length constraints.
#[derive(Debug, Default, Clone, Copy)]
pub struct LengthFieldRule;

impl FieldRule for LengthFieldRule {
    fn validate(
        &self,
        line_count: u64,
        field_index: i32,
        field: &str,
        config: &ValidationConfig,
    ) -> FieldRuleResult {
        let len = field.chars().count() as i32;

        if let Some(min_length) = config.min_length
            && len < min_length
        {
            let message = RuleMessageFormatter::format_error_message(
                field_index,
                &config.name,
                field,
                &format!(
                    "Value '{field}' length ({len}) is less than minimum length ({min_length})"
                ),
                config.error_message.as_deref(),
            );
            return FieldRuleResult::stop(RecordResult::field(
                line_count,
                field_index,
                config.name.clone(),
                field,
                false,
                Some(message),
            ));
        }

        if let Some(max_length) = config.max_length
            && len > max_length
        {
            let message = RuleMessageFormatter::format_error_message(
                field_index,
                &config.name,
                field,
                &format!("Value '{field}' length ({len}) exceeds maximum length ({max_length})"),
                config.error_message.as_deref(),
            );
            return FieldRuleResult::stop(RecordResult::field(
                line_count,
                field_index,
                config.name.clone(),
                field,
                false,
                Some(message),
            ));
        }

        FieldRuleResult::pass_continue()
    }
}

/// Validates whether the raw field value belongs to the configured allowed values set.
#[derive(Debug, Default, Clone, Copy)]
pub struct AllowedValuesFieldRule;

impl FieldRule for AllowedValuesFieldRule {
    fn validate(
        &self,
        line_count: u64,
        field_index: i32,
        field: &str,
        config: &ValidationConfig,
    ) -> FieldRuleResult {
        if let Some(allowed) = config.allowed_values.as_ref().filter(|v| !v.is_empty())
            && !allowed.iter().any(|v| v == field)
        {
            let message = RuleMessageFormatter::format_error_message(
                field_index,
                &config.name,
                field,
                &format!(
                    "Value '{field}' is not in allowed values: [{}]",
                    allowed.join(", ")
                ),
                config.error_message.as_deref(),
            );
            return FieldRuleResult::stop(RecordResult::field(
                line_count,
                field_index,
                config.name.clone(),
                field,
                false,
                Some(message),
            ));
        }

        FieldRuleResult::pass_continue()
    }
}

/// Validates field data type using an injected [`TypeValidatorTrait`].
pub struct TypeFieldRule {
    type_validator: Arc<dyn TypeValidatorTrait>,
}

impl TypeFieldRule {
    pub fn new(type_validator: Arc<dyn TypeValidatorTrait>) -> Self {
        Self { type_validator }
    }
}

impl FieldRule for TypeFieldRule {
    fn validate(
        &self,
        line_count: u64,
        field_index: i32,
        field: &str,
        config: &ValidationConfig,
    ) -> FieldRuleResult {
        let expected_type = config.kind.as_str();
        let formats = config.formats.as_deref();

        if !self
            .type_validator
            .validate_type(field, expected_type, formats)
        {
            let detail = format!("Value '{field}' is not a valid {expected_type}");
            let message = RuleMessageFormatter::format_error_message(
                field_index,
                &config.name,
                field,
                &detail,
                config.error_message.as_deref(),
            );
            return FieldRuleResult::stop(RecordResult::field(
                line_count,
                field_index,
                config.name.clone(),
                field,
                false,
                Some(message),
            ));
        }

        FieldRuleResult::pass_continue()
    }
}

/// Validates field values against a regular expression (`pattern`) with compiled regex caching.
#[derive(Debug, Default)]
pub struct RegexFieldRule {
    cache: RwLock<HashMap<String, Result<Regex, String>>>,
}

impl RegexFieldRule {
    pub fn new() -> Self {
        Self::default()
    }

    fn get_or_compile(&self, pattern: &str) -> Result<Regex, String> {
        if let Ok(guard) = self.cache.read()
            && let Some(cached) = guard.get(pattern)
        {
            return cached.clone();
        }
        let compiled = Regex::new(pattern).map_err(|err| err.to_string());
        if let Ok(mut guard) = self.cache.write() {
            guard.insert(pattern.to_string(), compiled.clone());
        }
        compiled
    }
}

impl FieldRule for RegexFieldRule {
    fn validate(
        &self,
        line_count: u64,
        field_index: i32,
        field: &str,
        config: &ValidationConfig,
    ) -> FieldRuleResult {
        let Some(pattern) = config.pattern.as_deref().filter(|p| !p.is_empty()) else {
            return FieldRuleResult::pass_continue();
        };

        let regex = match self.get_or_compile(pattern) {
            Ok(re) => re,
            Err(err) => {
                let detail = format!("Invalid regex pattern '{pattern}': {err}");
                let message = RuleMessageFormatter::format_error_message(
                    field_index,
                    &config.name,
                    field,
                    &detail,
                    config.error_message.as_deref(),
                );
                return FieldRuleResult::stop(RecordResult::field(
                    line_count,
                    field_index,
                    config.name.clone(),
                    field,
                    false,
                    Some(message),
                ));
            }
        };

        if !regex.is_match(field) {
            let detail = format!("Value '{field}' does not match pattern '{pattern}'");
            let message = RuleMessageFormatter::format_error_message(
                field_index,
                &config.name,
                field,
                &detail,
                config.error_message.as_deref(),
            );
            return FieldRuleResult::stop(RecordResult::field(
                line_count,
                field_index,
                config.name.clone(),
                field,
                false,
                Some(message),
            ));
        }

        FieldRuleResult::pass_continue()
    }
}

const ISO_DATE_FALLBACKS: [&str; 1] = ["yyyy-MM-dd"];
const ISO_DATETIME_FALLBACKS: [&str; 2] = ["yyyy-MM-ddTHH:mm:ss", "yyyy-MM-dd HH:mm:ss"];

/// Typed comparable representation used by [`RangeFieldRule`] and load-time validation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ComparableValue {
    Int(i64),
    Decimal(Decimal),
    Double(f64),
    Date(NaiveDate),
    DateTime(NaiveDateTime),
}

impl ComparableValue {
    pub(crate) fn partial_cmp_same(&self, other: &Self) -> Option<std::cmp::Ordering> {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => Some(a.cmp(b)),
            (Self::Decimal(a), Self::Decimal(b)) => Some(a.cmp(b)),
            (Self::Double(a), Self::Double(b)) => a.partial_cmp(b),
            (Self::Date(a), Self::Date(b)) => Some(a.cmp(b)),
            (Self::DateTime(a), Self::DateTime(b)) => Some(a.cmp(b)),
            _ => None,
        }
    }
}

/// Returns `true` if `kind` supports inclusive `min`/`max` range constraints.
pub(crate) fn is_range_supported_type(kind: &str) -> bool {
    matches!(
        kind.trim().to_ascii_lowercase().as_str(),
        "int" | "i64" | "long" | "decimal" | "double" | "date" | "datetime"
    )
}

/// Parses `value` into a [`ComparableValue`] for `kind`.
///
/// When `is_bound` is `true` for `date`/`datetime` columns, column `formats` are tried
/// first, followed by `default_*_formats`, then ISO-8601 fallback formats so ISO bounds
/// work cleanly alongside custom column formats.
pub(crate) fn parse_comparable_value(
    value: &str,
    kind: &str,
    formats: Option<&[String]>,
    default_date_formats: &[String],
    default_datetime_formats: &[String],
    is_bound: bool,
) -> Option<ComparableValue> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }

    match kind.trim().to_ascii_lowercase().as_str() {
        "int" | "i64" | "long" => trimmed.parse::<i64>().ok().map(ComparableValue::Int),
        "decimal" => {
            if trimmed.contains(',') || trimmed.contains('_') {
                return None;
            }
            Decimal::from_str_exact(trimmed)
                .ok()
                .map(ComparableValue::Decimal)
        }
        "double" => {
            if trimmed.contains(',') || trimmed.contains('_') {
                return None;
            }
            let parsed = trimmed.parse::<f64>().ok()?;
            if parsed.is_nan() {
                return None;
            }
            Some(ComparableValue::Double(parsed))
        }
        "date" => {
            if let Some(custom) = formats.filter(|f| !f.is_empty())
                && let Some(dt) = custom
                    .iter()
                    .find_map(|fmt| parse_dotnet_datetime_value(value, fmt))
            {
                return Some(ComparableValue::Date(dt.date()));
            }
            if is_bound || formats.is_none_or(|f| f.is_empty()) {
                if let Some(dt) = default_date_formats
                    .iter()
                    .find_map(|fmt| parse_dotnet_datetime_value(value, fmt))
                {
                    return Some(ComparableValue::Date(dt.date()));
                }
                if is_bound
                    && let Some(dt) = ISO_DATE_FALLBACKS
                        .iter()
                        .find_map(|fmt| parse_dotnet_datetime_value(trimmed, fmt))
                {
                    return Some(ComparableValue::Date(dt.date()));
                }
            }
            None
        }
        "datetime" => {
            if let Some(custom) = formats.filter(|f| !f.is_empty())
                && let Some(dt) = custom
                    .iter()
                    .find_map(|fmt| parse_dotnet_datetime_value(value, fmt))
            {
                return Some(ComparableValue::DateTime(dt));
            }
            if is_bound || formats.is_none_or(|f| f.is_empty()) {
                if let Some(dt) = default_datetime_formats
                    .iter()
                    .find_map(|fmt| parse_dotnet_datetime_value(value, fmt))
                {
                    return Some(ComparableValue::DateTime(dt));
                }
                if is_bound
                    && let Some(dt) = ISO_DATETIME_FALLBACKS
                        .iter()
                        .find_map(|fmt| parse_dotnet_datetime_value(trimmed, fmt))
                {
                    return Some(ComparableValue::DateTime(dt));
                }
            }
            None
        }
        _ => None,
    }
}

/// Validates inclusive numeric (`int`, `i64`, `long`, `decimal`, `double`) and
/// chronological (`date`, `datetime`) range bounds (`min` / `max`).
pub struct RangeFieldRule {
    type_validator: Arc<dyn TypeValidatorTrait>,
}

impl Default for RangeFieldRule {
    fn default() -> Self {
        Self::new(Arc::new(TypeValidator::new()))
    }
}

impl RangeFieldRule {
    pub fn new(type_validator: Arc<dyn TypeValidatorTrait>) -> Self {
        Self { type_validator }
    }
}

impl FieldRule for RangeFieldRule {
    fn validate(
        &self,
        line_count: u64,
        field_index: i32,
        field: &str,
        config: &ValidationConfig,
    ) -> FieldRuleResult {
        let min_raw = config.min.as_deref();
        let max_raw = config.max.as_deref();
        if min_raw.is_none() && max_raw.is_none() {
            return FieldRuleResult::pass_continue();
        }

        if !is_range_supported_type(&config.kind) {
            return FieldRuleResult::pass_continue();
        }

        let default_date = self.type_validator.default_date_formats();
        let default_datetime = self.type_validator.default_datetime_formats();
        let formats = config.formats.as_deref();

        let Some(actual) = parse_comparable_value(
            field,
            &config.kind,
            formats,
            &default_date,
            &default_datetime,
            false,
        ) else {
            // Non-parseable values are normally caught by TypeFieldRule earlier in the pipeline.
            return FieldRuleResult::pass_continue();
        };

        if let Some(min_str) = min_raw
            && let Some(min_val) = parse_comparable_value(
                min_str,
                &config.kind,
                formats,
                &default_date,
                &default_datetime,
                true,
            )
            && matches!(
                actual.partial_cmp_same(&min_val),
                Some(std::cmp::Ordering::Less)
            )
        {
            let detail = format!("Value '{field}' is less than minimum ({min_str})");
            let message = RuleMessageFormatter::format_error_message(
                field_index,
                &config.name,
                field,
                &detail,
                config.error_message.as_deref(),
            );
            return FieldRuleResult::stop(RecordResult::field(
                line_count,
                field_index,
                config.name.clone(),
                field,
                false,
                Some(message),
            ));
        }

        if let Some(max_str) = max_raw
            && let Some(max_val) = parse_comparable_value(
                max_str,
                &config.kind,
                formats,
                &default_date,
                &default_datetime,
                true,
            )
            && matches!(
                actual.partial_cmp_same(&max_val),
                Some(std::cmp::Ordering::Greater)
            )
        {
            let detail = format!("Value '{field}' exceeds maximum ({max_str})");
            let message = RuleMessageFormatter::format_error_message(
                field_index,
                &config.name,
                field,
                &detail,
                config.error_message.as_deref(),
            );
            return FieldRuleResult::stop(RecordResult::field(
                line_count,
                field_index,
                config.name.clone(),
                field,
                false,
                Some(message),
            ));
        }

        FieldRuleResult::pass_continue()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::type_validator::TypeValidator;

    #[test]
    fn rule_message_formatter_formats_with_and_without_configured_message() {
        assert_eq!(
            RuleMessageFormatter::format_error_message(
                0,
                "Amount",
                "abc",
                "Invalid",
                Some("Must be decimal.")
            ),
            "Field 'Amount' at index 0: Invalid. Must be decimal."
        );
        assert_eq!(
            RuleMessageFormatter::format_error_message(0, "Amount", "abc", "Invalid", None),
            "Field 'Amount' at index 0: Invalid."
        );
        assert_eq!(
            RuleMessageFormatter::format_error_message(0, "Amount", "abc", "Invalid", Some("   ")),
            "Field 'Amount' at index 0: Invalid."
        );
    }

    #[test]
    fn allowed_values_does_not_trim_and_matches_exact_whitespace() {
        let rule = AllowedValuesFieldRule;
        let cfg = ValidationConfig::new("Indicator", "string")
            .with_allowed_values(vec!["Y".into(), "N".into()])
            .with_error_message("Invalid indicator.");

        let res = rule.validate(1, 0, " Y", &cfg);
        assert!(!res.should_continue);
        let rr = res.record_result.unwrap();
        assert!(!rr.valid);
        assert!(
            rr.error_message
                .unwrap()
                .contains("Value ' Y' is not in allowed values: [Y, N]")
        );

        let cfg_padded =
            ValidationConfig::new("Padded", "string").with_allowed_values(vec![" Y ".into()]);
        let res_ok = rule.validate(1, 0, " Y ", &cfg_padded);
        assert!(res_ok.should_continue);
        assert!(res_ok.record_result.is_none());
    }

    #[test]
    fn required_rule_stops_for_empty_nullable_and_fails_for_empty_required() {
        let rule = RequiredFieldRule;
        let req = ValidationConfig::new("Id", "string").with_nullable(false);
        let res_fail = rule.validate(1, 0, "", &req);
        assert!(!res_fail.should_continue);
        assert!(!res_fail.record_result.unwrap().valid);

        let opt = ValidationConfig::new("Notes", "string").with_nullable(true);
        let res_ok = rule.validate(1, 1, "", &opt);
        assert!(!res_ok.should_continue);
        assert!(res_ok.record_result.unwrap().valid);
    }

    #[test]
    fn type_rule_delegates_to_type_validator() {
        let rule = TypeFieldRule::new(Arc::new(TypeValidator::new()));
        let cfg = ValidationConfig::new("Balance", "decimal")
            .with_index(6)
            .with_error_message("Balance must be a valid decimal amount.");
        let res = rule.validate(3, 6, "abc", &cfg);
        assert!(!res.should_continue);
        let rr = res.record_result.unwrap();
        assert!(!rr.valid);
        assert_eq!(
            rr.error_message.as_deref(),
            Some(
                "Field 'Balance' at index 6: Value 'abc' is not a valid decimal. Balance must be a valid decimal amount."
            )
        );
    }

    #[test]
    fn regex_rule_validates_pattern_and_reports_invalid_regex() {
        let rule = RegexFieldRule::new();
        let cfg = ValidationConfig::new("Code", "string")
            .with_index(1)
            .with_pattern(r"^[A-Z]{2}-\d{3}$")
            .with_error_message("Code must look like AB-123.");

        let ok = rule.validate(2, 1, "AB-123", &cfg);
        assert!(ok.should_continue);
        assert!(ok.record_result.is_none());

        let bad = rule.validate(2, 1, "ab-12", &cfg);
        assert!(!bad.should_continue);
        let rr = bad.record_result.unwrap();
        assert!(!rr.valid);
        assert_eq!(
            rr.error_message.as_deref(),
            Some(
                "Field 'Code' at index 1: Value 'ab-12' does not match pattern '^[A-Z]{2}-\\d{3}$'. Code must look like AB-123."
            )
        );

        let invalid_pat = ValidationConfig::new("Bad", "string").with_pattern("[unclosed");
        let err = rule.validate(2, 0, "abc", &invalid_pat);
        assert!(!err.should_continue);
        assert!(
            err.record_result
                .unwrap()
                .error_message
                .unwrap()
                .contains("Invalid regex pattern '[unclosed'")
        );
    }

    #[test]
    fn range_rule_validates_numeric_and_date_bounds() {
        let rule = RangeFieldRule::default();

        // int
        let int_cfg = ValidationConfig::new("Qty", "int")
            .with_index(0)
            .with_min("1")
            .with_max("10");
        assert!(rule.validate(2, 0, "1", &int_cfg).should_continue);
        assert!(rule.validate(2, 0, "10", &int_cfg).should_continue);
        let too_low = rule.validate(2, 0, "0", &int_cfg);
        assert!(!too_low.should_continue);
        assert!(
            too_low
                .record_result
                .unwrap()
                .error_message
                .unwrap()
                .contains("less than minimum (1)")
        );
        let too_high = rule.validate(2, 0, "11", &int_cfg);
        assert!(!too_high.should_continue);
        assert!(
            too_high
                .record_result
                .unwrap()
                .error_message
                .unwrap()
                .contains("exceeds maximum (10)")
        );

        // decimal
        let dec_cfg = ValidationConfig::new("Amount", "decimal")
            .with_min("0.01")
            .with_max("99.99");
        assert!(rule.validate(2, 0, "0.01", &dec_cfg).should_continue);
        assert!(rule.validate(2, 0, "99.99", &dec_cfg).should_continue);
        assert!(!rule.validate(2, 0, "0.00", &dec_cfg).should_continue);
        assert!(!rule.validate(2, 0, "100.00", &dec_cfg).should_continue);

        // double (NaN skipped as non-comparable)
        let dbl_cfg = ValidationConfig::new("Rate", "double")
            .with_min("0.0")
            .with_max("1.0");
        assert!(rule.validate(2, 0, "0.5", &dbl_cfg).should_continue);
        assert!(!rule.validate(2, 0, "1.5", &dbl_cfg).should_continue);
        assert!(rule.validate(2, 0, "NaN", &dbl_cfg).should_continue);

        // date with custom format and ISO bounds
        let date_cfg = ValidationConfig::new("EventDate", "date")
            .with_formats(vec!["dd/MM/yyyy".into()])
            .with_min("2025-01-01")
            .with_max("2025-12-31");
        assert!(rule.validate(2, 0, "15/06/2025", &date_cfg).should_continue);
        assert!(!rule.validate(2, 0, "31/12/2024", &date_cfg).should_continue);
        assert!(!rule.validate(2, 0, "01/01/2026", &date_cfg).should_continue);

        // datetime
        let dt_cfg = ValidationConfig::new("Ts", "datetime")
            .with_min("2025-01-01 09:00:00")
            .with_max("2025-01-01 17:00:00");
        assert!(
            rule.validate(2, 0, "2025-01-01 12:00:00", &dt_cfg)
                .should_continue
        );
        assert!(
            !rule
                .validate(2, 0, "2025-01-01 08:59:59", &dt_cfg)
                .should_continue
        );
    }
}
