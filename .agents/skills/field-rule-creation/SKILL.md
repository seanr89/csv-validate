---
name: field-rule-creation
description: >-
  Procedures for implementing, registering, and unit-testing custom field-level validation rules in the extensible FieldRule pipeline within csv-validate-core. Use this skill when extending the engine with new validation constraints such as regular expressions, numeric range limits, or custom domain checks.
---

# Field Rule Creation Skill

This skill explains how to add new validation rules to the extensible `FieldRule` pipeline in `crates/csv-validate-core`.

---

## 1. Rule Pipeline Architecture

Validation in `ValidatorService` (`crates/csv-validate-core/src/service.rs`) evaluates a chain of `FieldRule` implementations (`crates/csv-validate-core/src/rules.rs`) for each field in a row:

```mermaid
flowchart TD
    FieldVal[Field string value & ValidationConfig] --> Rule1[Rule 1: RequiredFieldRule]
    Rule1 -->|Continue| Rule2[Rule 2: LengthFieldRule]
    Rule2 -->|Continue| Rule3[Rule 3: AllowedValuesFieldRule]
    Rule3 -->|Continue| Rule4[Rule 4: TypeFieldRule]
    Rule4 -->|Continue| CustomRule[New Rule: e.g. RegexFieldRule]

    Rule1 -->|Stop / Failure| RecordResult[Return RecordResult & Halt]
    CustomRule -->|Stop / Failure| RecordResult
```

---

## 2. Implementing `FieldRule`

Rules implement `csv_validate_core::rules::FieldRule` (`crates/csv-validate-core/src/rules.rs`):

```rust
pub trait FieldRule: Send + Sync {
    fn validate(
        &self,
        line_count: u64,
        field_index: i32,
        field: &str,
        config: &ValidationConfig,
    ) -> FieldRuleResult;
}
```

### Example Pattern

1. Check whether the optional constraint on `ValidationConfig` applies; if unset, return `FieldRuleResult::pass_continue()`.
2. Evaluate the field value; on failure, format the message using `RuleMessageFormatter::format_error_message(...)` and return `FieldRuleResult::stop(RecordResult::field(...))`.

---

## 3. Extending `ValidationConfig` (If Applicable)

If the new rule introduces a new JSON specification property, add it to `ValidationConfig` in `crates/csv-validate-core/src/models.rs` (with `#[serde(default)]` and optional PascalCase `alias`) as well as `RawValidationConfig` in `crates/csv-validate-core/src/selector.rs`.

---

## 4. Registering the Rule in `ValidatorService`

In `crates/csv-validate-core/src/service.rs`, register the new rule in the default pipeline inside `ValidatorService::with_custom_rules` (or pass it explicitly in `custom_rules` for targeted pipelines).

---

## 5. Authoring Tests & Verifying

Add unit tests in `crates/csv-validate-core/src/rules.rs` and end-to-end tests in `crates/csv-validate-core/tests/spec_integration.rs`, then verify:

```bash
make lint
make test
```
