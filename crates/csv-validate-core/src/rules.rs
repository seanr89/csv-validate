use std::sync::Arc;

use crate::models::{RecordResult, ValidationConfig};
use crate::type_validator::TypeValidatorTrait;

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
}
