//! Pure-Rust core validation engine for `csv-validate`.
//!
//! Provides specification loading, extensible field rules, culture-invariant type
//! checking, header validation, report generation, and CSV/JSON output writers.

pub mod date_format;
pub mod header_validator;
pub mod models;
pub mod rules;
pub mod selector;
pub mod service;
pub mod spec_inferrer;
pub mod type_validator;
pub mod writer;

pub use date_format::is_valid_dotnet_format;
pub use header_validator::{
    HeaderValidator, HeaderValidatorTrait, scan_for_null_or_extra_columns, split_fields,
};
pub use models::{
    CURRENT_SCHEMA_VERSION, ColumnSpec, FileConfig, LineResult, RecordResult, ReportStats,
    SUPPORTED_SCHEMA_VERSION, SpecDescriptor, SpecListReport, Summary, TemplateEntry,
    TemplateStatus, TemplateSummary, ValidationConfig, ValidationOptions, ValidationProgress,
    ValidationReport,
};
pub use rules::{
    AllowedValuesFieldRule, FieldRule, FieldRuleResult, LengthFieldRule, RequiredFieldRule,
    RuleMessageFormatter, TypeFieldRule,
};
pub use selector::{
    SPEC_DIR_ENV, SpecificationSelector, parse_and_validate_spec_json,
    resolve_specifications_directory, validate_file_config,
};
pub use service::ValidatorService;
pub use spec_inferrer::{SpecInferOptions, format_inferred_spec_json, infer_spec_from_file};
pub use type_validator::{
    DEFAULT_DATE_FORMATS, DEFAULT_DATETIME_FORMATS, SUPPORTED_TYPES, TypeValidator,
    TypeValidatorTrait, is_supported_type,
};
pub use writer::{FileWriter, WriterError};
