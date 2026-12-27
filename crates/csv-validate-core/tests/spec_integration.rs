use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use csv_validate_core::{
    AllowedValuesFieldRule, CURRENT_SCHEMA_VERSION, FieldRule, FieldRuleResult, FileConfig,
    FileWriter, HeaderValidator, LengthFieldRule, LineResult, RecordResult, ReportStats,
    RequiredFieldRule, RuleMessageFormatter, SpecInferOptions, SpecificationSelector, Summary,
    TypeFieldRule, TypeValidator, TypeValidatorTrait, ValidationConfig, ValidationReport,
    ValidatorService, format_inferred_spec_json, infer_spec_from_file,
    resolve_specifications_directory, scan_for_null_or_extra_columns,
};

fn find_repo_root() -> PathBuf {
    let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    while !(dir.join("Cargo.toml").is_file() && dir.join("specifications").is_dir()) {
        dir = dir
            .parent()
            .expect("repository root with Cargo.toml and specifications/")
            .to_path_buf();
    }
    dir
}

fn load_repo_spec(filename: &str) -> FileConfig {
    let path = find_repo_root().join("specifications").join(filename);
    let contents = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    serde_json::from_str(&contents)
        .unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()))
}

fn write_temp_file(dir: &tempfile::TempDir, name: &str, contents: &str) -> PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, contents).unwrap();
    path
}

// ============================================================================
// AccountSpecTests & TransactionSpecTests & AppFlowTests
// ============================================================================

#[test]
fn account_spec_has_expected_column_definitions() {
    let spec = load_repo_spec("Account_Spec.json");
    assert_eq!(spec.file_type, "account");
    assert_eq!(spec.delimiter, "|");
    assert!(spec.header_line);
    assert_eq!(spec.validation_configs.len(), 7);

    let names: Vec<&str> = spec
        .validation_configs
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec![
            "AccountId",
            "CustomerId",
            "AccountType",
            "AccountStatus",
            "OpenDate",
            "Currency",
            "Balance"
        ]
    );

    let account_type = spec
        .validation_configs
        .iter()
        .find(|c| c.name == "AccountType")
        .unwrap();
    let allowed_types = account_type.allowed_values.as_ref().unwrap();
    assert!(allowed_types.contains(&"Current".to_string()));
    assert!(allowed_types.contains(&"Savings".to_string()));
    assert!(allowed_types.contains(&"Credit".to_string()));

    let account_status = spec
        .validation_configs
        .iter()
        .find(|c| c.name == "AccountStatus")
        .unwrap();
    let allowed_statuses = account_status.allowed_values.as_ref().unwrap();
    assert!(allowed_statuses.contains(&"Active".to_string()));
    assert!(allowed_statuses.contains(&"Closed".to_string()));
    assert!(allowed_statuses.contains(&"Suspended".to_string()));
}

#[test]
fn end_to_end_validate_account_csv_with_account_spec() {
    let root = find_repo_root();
    let csv_path = root.join("files/account.csv");
    assert!(csv_path.is_file());

    let spec = load_repo_spec("Account_Spec.json");
    let service = ValidatorService::new();
    let mut summary = Summary::new(0, 0, 0, "N/A");
    let results = service
        .process_file_with_config(&csv_path, &spec, Some(&mut summary))
        .unwrap();

    // Header line (1) + 5 account data lines = 6 total results
    assert_eq!(results.len(), 6);
    assert_eq!(summary.file_name, "account.csv");
    assert_eq!(summary.total_records, 6);
    assert_eq!(summary.valid_records, 6);
    assert_eq!(summary.invalid_records, 0);
}

#[test]
fn end_to_end_validate_transactions_csv_with_transaction_spec() {
    let root = find_repo_root();
    let csv_path = root.join("files/transactions.csv");
    assert!(csv_path.is_file());

    let spec = load_repo_spec("Transaction_Spec.json");
    let service = ValidatorService::new();
    let mut summary = Summary::new(0, 0, 0, "N/A");
    let results = service
        .process_file_with_config(&csv_path, &spec, Some(&mut summary))
        .unwrap();

    // Header line (1) + 4000 transaction data lines = 4001 total results
    assert_eq!(results.len(), 4001);
    assert_eq!(summary.file_name, "transactions.csv");
    assert_eq!(summary.total_records, 4001);
    assert!(results[0].valid, "Header line should be valid");
    assert_eq!(summary.valid_records, 4001);
    assert_eq!(summary.invalid_records, 0);
}

#[test]
fn transaction_spec_card_type_allows_visa_and_not_vasa_typo() {
    let spec = load_repo_spec("Transaction_Spec.json");
    let card_type = spec
        .validation_configs
        .iter()
        .find(|c| c.name == "CardType")
        .unwrap();
    let allowed = card_type.allowed_values.as_ref().unwrap();
    assert!(allowed.contains(&"Visa".to_string()));
    assert!(!allowed.contains(&"Vasa".to_string()));
    let err_msg = card_type.error_message.as_deref().unwrap();
    assert!(err_msg.contains("Visa"));
    assert!(!err_msg.contains("Vasa"));
}

#[test]
fn specification_selector_discovers_repo_specifications() {
    let spec_dir = resolve_specifications_directory(None);
    assert!(spec_dir.is_dir());
    assert!(spec_dir.join("Transaction_Spec.json").is_file());

    let selector = SpecificationSelector::from_directory(&spec_dir);
    let available = selector.get_available_file_types();
    assert!(available.iter().any(|t| t == "account"));
    assert!(available.iter().any(|t| t == "transactions"));
    assert!(available.iter().any(|t| t == "card"));
    assert!(available.iter().any(|t| t == "customer"));

    let account = selector.get_file_config("account").unwrap();
    assert!(!account.validation_configs.is_empty());
}

// ============================================================================
// Headless ValidationReport & ReportStats Parity Tests
// ============================================================================

#[test]
fn validate_file_report_valid_account_produces_expected_stats_and_json() {
    let dir = tempfile::tempdir().unwrap();
    let file = write_temp_file(
        &dir,
        "account.csv",
        "AccountId|CustomerId|AccountType|AccountStatus|OpenDate|Currency|Balance\n\
         68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|1250.50\n",
    );

    let spec = load_repo_spec("Account_Spec.json");
    let report = ValidatorService::new()
        .validate_file_report(&file, &spec)
        .unwrap();

    assert_eq!(report.schema_version, CURRENT_SCHEMA_VERSION);
    assert!(report.success);
    assert_eq!(report.spec.as_deref(), Some("account"));
    let stats = report.stats.as_ref().unwrap();
    assert_eq!(stats.total_lines, 2);
    assert_eq!(stats.data_lines, 1);
    assert_eq!(stats.invalid_lines, 0);
    assert_eq!(stats.pass_rate, 100.0);
    assert!(stats.header_valid);
    assert_eq!(report.lines.len(), 2);
    assert_eq!(report.summary.as_ref().unwrap().file_name, "account.csv");

    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["schemaVersion"], 1);
    assert_eq!(json["stats"]["dataLines"], 1);
}

#[test]
fn validate_file_report_invalid_rows_produces_field_breakdown() {
    let dir = tempfile::tempdir().unwrap();
    let file = write_temp_file(
        &dir,
        "account.csv",
        "AccountId|CustomerId|AccountType|AccountStatus|OpenDate|Currency|Balance\n\
         68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|1250.50\n\
         016c87fb-b2a1-ee94-74f2-adcc00448470|62379857-f545-808c-acd5-62d7130423f2|Current|Active|2024-02-20|GBP|not-a-number\n",
    );

    let spec = load_repo_spec("Account_Spec.json");
    let report = ValidatorService::new()
        .validate_file_report(&file, &spec)
        .unwrap();

    let stats = report.stats.as_ref().unwrap();
    assert_eq!(stats.invalid_lines, 1);
    assert_eq!(stats.valid_lines, 2);
    assert_eq!(stats.pass_rate, 50.0);
    assert_eq!(stats.errors_by_field.get("Balance"), Some(&1));

    let bad_line = report.lines.iter().find(|l| !l.valid).unwrap();
    assert_eq!(bad_line.line_count, 3);
    let bad_record = bad_line.records().iter().find(|r| !r.valid).unwrap();
    assert_eq!(bad_record.field_index, Some(6));
    assert_eq!(bad_record.field_name.as_deref(), Some("Balance"));
    assert_eq!(bad_record.key, "not-a-number");
}

#[test]
fn validate_file_report_header_error_marks_header_invalid_and_counts_field_errors() {
    let dir = tempfile::tempdir().unwrap();
    let file = write_temp_file(
        &dir,
        "account.csv",
        "AccountId|WrongHeader|AccountType|AccountStatus|OpenDate|Currency|Balance\n\
         68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|1250.50\n",
    );

    let spec = load_repo_spec("Account_Spec.json");
    let report = ValidatorService::new()
        .validate_file_report(&file, &spec)
        .unwrap();

    let stats = report.stats.as_ref().unwrap();
    assert!(!stats.header_valid);
    assert_eq!(stats.total_lines, 2);
    assert_eq!(stats.data_lines, 1);
    assert_eq!(stats.valid_lines, 1);
    assert_eq!(stats.invalid_lines, 1);
    assert_eq!(stats.pass_rate, 100.0);
    assert_eq!(stats.errors_by_field.get("WrongHeader"), Some(&1));
}

#[test]
fn validation_report_round_trips_through_serde_json() {
    let report = ValidationReport {
        schema_version: 1,
        success: true,
        error: None,
        spec: Some("account".into()),
        file_path: Some("/tmp/account.csv".into()),
        file_size_bytes: 630,
        duration_ms: 4,
        stats: Some(ReportStats {
            total_lines: 3,
            data_lines: 2,
            valid_lines: 2,
            invalid_lines: 1,
            field_errors: 1,
            header_valid: true,
            footer_valid: true,
            pass_rate: 50.0,
            truncated: false,
            errors_by_field: [("Balance".to_string(), 1)].into_iter().collect(),
        }),
        summary: Some(Summary::new(3, 2, 1, "account.csv")),
        lines: vec![
            LineResult::new(1, true, Some(String::new())),
            LineResult::new(2, true, Some("Line is valid".into())),
        ],
    };

    let json = serde_json::to_string_pretty(&report).unwrap();
    let parsed: ValidationReport = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, report);
}

// ============================================================================
// TypeValidator Parameterized Parity Suite
// ============================================================================

#[test]
fn type_validator_parameterized_cases() {
    let tv = TypeValidator::new();

    let cases: Vec<(&str, &str, Option<Vec<String>>, bool)> = vec![
        ("123", "int", None, true),
        ("-99", "int", None, true),
        ("+42", "int", None, true),
        ("abc", "int", None, false),
        ("12.5", "int", None, false),
        ("true", "bool", None, true),
        ("false", "bool", None, true),
        ("True", "bool", None, true),
        ("FALSE", "bool", None, true),
        ("nope", "bool", None, false),
        (
            "2025-05-18",
            "datetime",
            Some(vec!["yyyy-MM-dd".into()]),
            true,
        ),
        (
            "18/05/2025",
            "datetime",
            Some(vec!["dd/MM/yyyy".into()]),
            true,
        ),
        (
            "05-18-2025",
            "datetime",
            Some(vec!["yyyy-MM-dd".into()]),
            false,
        ),
        (
            "notadate",
            "datetime",
            Some(vec!["yyyy-MM-dd".into()]),
            false,
        ),
        ("2025-05-18", "date", None, true),
        ("05/18/2025", "date", None, true),
        ("18/05/2025", "date", None, true),
        ("2025-05-18 10:30:00", "date", None, false),
        ("18/05/2025", "date", Some(vec!["dd/MM/yyyy".into()]), true),
        ("2025-05-18", "date", Some(vec!["dd/MM/yyyy".into()]), false),
        ("notadate", "date", None, false),
        ("123.45", "double", None, true),
        ("notadouble", "double", None, false),
        ("1,5", "double", None, false),
        ("123.45", "decimal", None, true),
        ("+123.45", "decimal", None, true),
        ("-0.01", "decimal", None, true),
        ("1,5", "decimal", None, false),
        ("1.234,56", "decimal", None, false),
        ("notadecimal", "decimal", None, false),
        ("any string", "string", None, true),
        ("", "string", None, true),
        ("foo", "unknown", None, false),
        ("123", "", None, false),
        ("123", "   ", None, false),
    ];

    for (value, kind, formats, expected) in cases {
        let actual = tv.validate_type(value, kind, formats.as_deref());
        assert_eq!(
            actual, expected,
            "validate_type({value:?}, {kind:?}, {formats:?}) expected {expected}"
        );
    }
}

// ============================================================================
// HeaderValidator & ValidationUtils Parity Suite
// ============================================================================

#[test]
fn header_validator_and_scan_utils_parity() {
    let cfg_comma = FileConfig::new("test", ",", true, vec![]);

    for (count, expected, msg) in [
        (1usize, 3usize, "Header is missing 2 column(s)"),
        (2, 5, "Header is missing 3 column(s)"),
        (0, 2, "Header is missing 2 column(s)"),
        (3, 2, "Header has 1 extra column(s)"),
        (5, 2, "Header has 3 extra column(s)"),
        (1, 0, "Header has 1 extra column(s)"),
    ] {
        let fields: Vec<String> = (1..=count).map(|i| format!("Col{i}")).collect();
        let field_refs: Vec<&str> = fields.iter().map(String::as_str).collect();
        let mut results = Vec::new();
        scan_for_null_or_extra_columns(10, &cfg_comma, &mut results, &field_refs, expected);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].error_message.as_deref(), Some(msg));
        assert_eq!(results[0].key, fields.join(","));
    }

    let hv = HeaderValidator::new();
    let cfg = FileConfig::new(
        "test",
        ",",
        true,
        vec![
            ValidationConfig::new("Id", "int").with_index(0),
            ValidationConfig::new("Name", "string").with_index(1),
            ValidationConfig::new("Age", "int").with_index(2),
        ],
    );

    assert!(hv.validate(1, "Id,Name,Age", &cfg).is_empty());
    assert!(hv.validate(1, "id,name,age", &cfg).is_empty());
    assert!(!hv.validate(1, "Id,Name", &cfg).is_empty());
    assert!(!hv.validate(1, "Id,Name,Age,Extra", &cfg).is_empty());
    assert!(!hv.validate(1, "Id,FullName,Age", &cfg).is_empty());
}

// ============================================================================
// ValidatorService & FieldRule Parity Suite
// ============================================================================

#[test]
fn validator_service_type_failure_formats_message() {
    struct MockTypeValidator;
    impl TypeValidatorTrait for MockTypeValidator {
        fn validate_type(
            &self,
            _value: &str,
            _expected_type: &str,
            _formats: Option<&[String]>,
        ) -> bool {
            false
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let path = write_temp_file(&dir, "bad_dec.csv", "ABC\n");
    let cfg = FileConfig::new(
        "test",
        ",",
        false,
        vec![
            ValidationConfig::new("Amount", "decimal")
                .with_index(0)
                .with_error_message("Amount must be a decimal."),
        ],
    );
    let svc = ValidatorService::with_validators(
        Arc::new(MockTypeValidator),
        Arc::new(HeaderValidator::new()),
    );
    let results = svc.process_file_with_config(&path, &cfg, None).unwrap();
    assert_eq!(results.len(), 1);
    let rr = &results[0].records()[0];
    assert!(!rr.valid);
    assert_eq!(rr.field_index, Some(0));
    assert_eq!(rr.field_name.as_deref(), Some("Amount"));
    assert_eq!(rr.key, "ABC");
    assert_eq!(
        rr.error_message.as_deref(),
        Some(
            "Field 'Amount' at index 0: Value 'ABC' is not a valid decimal. Amount must be a decimal."
        )
    );
}

#[test]
fn validator_service_valid_multi_field_row_and_summary_counts() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_temp_file(&dir, "multi.csv", "ID1,Active,2025-01-01\n");
    let cfg = FileConfig::new(
        "test",
        ",",
        false,
        vec![
            ValidationConfig::new("Id", "string")
                .with_index(0)
                .with_min_length(Some(1))
                .with_max_length(Some(10)),
            ValidationConfig::new("Status", "string")
                .with_index(1)
                .with_allowed_values(vec!["Active".into(), "Inactive".into()]),
            ValidationConfig::new("Date", "date")
                .with_index(2)
                .with_formats(vec!["yyyy-MM-dd".into()]),
        ],
    );

    let mut summary = Summary::default();
    let results = ValidatorService::new()
        .process_file_with_config(&path, &cfg, Some(&mut summary))
        .unwrap();
    assert_eq!(results.len(), 1);
    assert!(results[0].valid);
    assert_eq!(results[0].message.as_deref(), Some("Line is valid"));
    assert_eq!(summary.file_name, "multi.csv");
    assert_eq!(summary.total_records, 1);
    assert_eq!(summary.valid_records, 1);
    assert_eq!(summary.invalid_records, 0);
}

#[test]
fn validator_service_consistent_trimming_rejects_whitespace_in_allowed_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_temp_file(&dir, "ws.csv", " Y\n");
    let cfg = FileConfig::new(
        "test",
        ",",
        false,
        vec![
            ValidationConfig::new("Indicator", "string")
                .with_index(0)
                .with_max_length(Some(10))
                .with_allowed_values(vec!["Y".into(), "N".into()])
                .with_error_message("Reversal indicator must be Y or N."),
        ],
    );

    let results = ValidatorService::new()
        .process_file_with_config(&path, &cfg, None)
        .unwrap();
    assert!(!results[0].valid);
    assert!(
        results[0].records()[0]
            .error_message
            .as_deref()
            .unwrap()
            .contains("Value ' Y' is not in allowed values: [Y, N]")
    );
}

#[test]
fn validator_service_nullable_empty_alongside_failed_required_field_fails_line() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_temp_file(&dir, "mixed.csv", ",\nABC,\n");
    let cfg = FileConfig::new(
        "test",
        ",",
        false,
        vec![
            ValidationConfig::new("Id", "string")
                .with_index(0)
                .with_nullable(false),
            ValidationConfig::new("Note", "string")
                .with_index(1)
                .with_nullable(true),
        ],
    );

    let results = ValidatorService::new()
        .process_file_with_config(&path, &cfg, None)
        .unwrap();
    assert_eq!(results.len(), 2);
    assert!(!results[0].valid);
    assert!(results[1].valid);
}

#[test]
fn field_rules_work_independently() {
    let req = RequiredFieldRule;
    let len = LengthFieldRule;
    let allowed = AllowedValuesFieldRule;
    let ty = TypeFieldRule::new(Arc::new(TypeValidator::new()));

    let cfg = ValidationConfig::new("Code", "int")
        .with_index(0)
        .with_min_length(Some(2))
        .with_max_length(Some(4))
        .with_allowed_values(vec!["100".into(), "200".into()]);

    assert!(req.validate(1, 0, "100", &cfg).should_continue);
    assert!(len.validate(1, 0, "100", &cfg).should_continue);
    assert!(allowed.validate(1, 0, "100", &cfg).should_continue);
    assert!(ty.validate(1, 0, "100", &cfg).should_continue);

    let formatted = RuleMessageFormatter::format_error_message(0, "Code", "x", "detail", None);
    assert_eq!(formatted, "Field 'Code' at index 0: detail.");
}

#[test]
fn custom_rule_short_circuits_default_pipeline() {
    struct PassThroughCustomRule;
    impl FieldRule for PassThroughCustomRule {
        fn validate(
            &self,
            line_count: u64,
            field_index: i32,
            field: &str,
            config: &ValidationConfig,
        ) -> FieldRuleResult {
            FieldRuleResult::stop(RecordResult::field(
                line_count,
                field_index,
                config.name.clone(),
                field,
                true,
                None,
            ))
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let path = write_temp_file(&dir, "custom.csv", "ANYTHING\n");
    let cfg = FileConfig::new(
        "test",
        ",",
        false,
        vec![ValidationConfig::new("Col", "int").with_index(0)],
    );
    let svc = ValidatorService::with_custom_rules(
        Arc::new(TypeValidator::new()),
        Arc::new(HeaderValidator::new()),
        vec![Box::new(PassThroughCustomRule)],
    );
    let results = svc.process_file_with_config(&path, &cfg, None).unwrap();
    assert!(results[0].valid);
}

#[test]
fn file_writer_end_to_end_csv_and_json_export() {
    let dir = tempfile::tempdir().unwrap();
    let out_dir = dir.path().join("out");
    let writer = FileWriter::with_default_output_directory(&out_dir);

    let spec = load_repo_spec("Account_Spec.json");
    let csv_input = write_temp_file(
        &dir,
        "account_bad.csv",
        "AccountId|CustomerId|AccountType|AccountStatus|OpenDate|Currency|Balance\n\
         |4fa5727b-2403-b7ee-758d-18c0c636ad0f|InvalidType|Active|2024-01-15|GBP|bad\n",
    );
    let results = ValidatorService::new()
        .process_file_with_config(&csv_input, &spec, None)
        .unwrap();

    // CSV skips header line when headerLine == true
    let csv_records: Vec<RecordResult> = results
        .iter()
        .skip(usize::from(spec.header_line))
        .flat_map(|r| r.records().iter().cloned())
        .collect();
    let csv_out = writer
        .try_write_or_append_records(&csv_records, "account_results.csv", None, "|")
        .unwrap();
    assert!(csv_out.is_file());
    let csv_lines: Vec<String> = fs::read_to_string(&csv_out)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(csv_lines.len(), 4); // header + 3 failing fields (AccountId, AccountType, Balance)

    // JSON keeps full results including header line
    let json_out = writer
        .write_to_json(csv_input.to_str().unwrap(), &results, None)
        .unwrap();
    let parsed: Vec<LineResult> =
        serde_json::from_str(&fs::read_to_string(&json_out).unwrap()).unwrap();
    assert_eq!(parsed.len(), 2);
}

#[test]
fn repo_specifications_load_cleanly_with_schema_present() {
    let spec_dir = resolve_specifications_directory(None);
    let schema_path = spec_dir.join("spec.schema.json");
    assert!(schema_path.is_file());

    let schema: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&schema_path).unwrap()).unwrap();
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert!(schema["properties"]["mapByHeader"].is_object());
    assert!(schema["$defs"]["validationConfig"]["properties"]["type"]["enum"].is_array());

    let selector = SpecificationSelector::from_directory(&spec_dir);
    assert!(
        selector.load_errors().is_empty(),
        "unexpected spec load errors: {:?}",
        selector.load_errors()
    );
}

#[test]
fn account_reordered_headers_fail_positional_and_pass_mapped_and_reject_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let reordered = write_temp_file(
        &dir,
        "reordered.csv",
        "Balance|CustomerId|AccountId|AccountType|AccountStatus|OpenDate|Currency\n\
         1250.50|4fa5727b-2403-b7ee-758d-18c0c636ad0f|68b8a813-0813-4883-f927-b0f4fed9769b|Current|Active|2024-01-15|GBP\n",
    );

    let mut spec = load_repo_spec("Account_Spec.json");
    let svc = ValidatorService::new();

    // Positional mode fails header validation
    let rep_pos = svc.validate_file_report(&reordered, &spec).unwrap();
    assert!(!rep_pos.stats.unwrap().header_valid);

    // Header-mapped mode succeeds
    spec.map_by_header = true;
    let rep_mapped = svc.validate_file_report(&reordered, &spec).unwrap();
    let stats_mapped = rep_mapped.stats.unwrap();
    assert!(stats_mapped.header_valid);
    assert_eq!(stats_mapped.invalid_lines, 0);

    // Duplicate header fails in positional mode
    let duplicate = write_temp_file(
        &dir,
        "duplicate.csv",
        "AccountId|AccountId|AccountType|AccountStatus|OpenDate|Currency|Balance\n\
         68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|1250.50\n",
    );
    spec.map_by_header = false;
    let rep_dup = svc.validate_file_report(&duplicate, &spec).unwrap();
    assert!(!rep_dup.stats.unwrap().header_valid);
}

#[test]
fn card_spec_has_expected_column_definitions_and_validates_card_csv() {
    let spec = load_repo_spec("Card_Spec.json");
    assert_eq!(spec.file_type, "card");
    assert_eq!(spec.delimiter, "|");
    assert!(spec.header_line);
    assert_eq!(spec.validation_configs.len(), 8);

    let names: Vec<&str> = spec
        .validation_configs
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec![
            "CardId",
            "AccountId",
            "CustomerId",
            "CardType",
            "CardStatus",
            "ExpiryDate",
            "IssuedDate",
            "Currency"
        ]
    );

    let root = find_repo_root();
    let card_csv = root.join("files/card.csv");
    assert!(card_csv.is_file());

    let report = ValidatorService::new()
        .validate_file_report(&card_csv, &spec)
        .unwrap();
    let stats = report.stats.unwrap();
    assert!(stats.header_valid);
    assert_eq!(stats.data_lines, 5);
    assert_eq!(stats.invalid_lines, 0);

    // Negative check for invalid CardType and CardStatus
    let dir = tempfile::tempdir().unwrap();
    let bad = write_temp_file(
        &dir,
        "bad_card.csv",
        "CardId|AccountId|CustomerId|CardType|CardStatus|ExpiryDate|IssuedDate|Currency\n\
         card-1|acc-1|cust-1|UnknownCard|Lost|2027-01-31|2024-01-15|GBP\n",
    );
    let bad_rep = ValidatorService::new()
        .validate_file_report(&bad, &spec)
        .unwrap();
    let bad_stats = bad_rep.stats.unwrap();
    assert_eq!(bad_stats.invalid_lines, 1);
    assert_eq!(bad_stats.errors_by_field.get("CardType"), Some(&1));
    assert_eq!(bad_stats.errors_by_field.get("CardStatus"), Some(&1));
}

#[test]
fn customer_spec_has_expected_column_definitions_and_validates_customer_csv() {
    let spec = load_repo_spec("Customer_Spec.json");
    assert_eq!(spec.file_type, "customer");
    assert_eq!(spec.delimiter, "|");
    assert!(spec.header_line);
    assert_eq!(spec.validation_configs.len(), 8);

    let names: Vec<&str> = spec
        .validation_configs
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec![
            "CustomerId",
            "FirstName",
            "LastName",
            "Email",
            "DateOfBirth",
            "CountryCode",
            "CustomerStatus",
            "CreatedDate"
        ]
    );

    let root = find_repo_root();
    let customer_csv = root.join("files/customer.csv");
    assert!(customer_csv.is_file());

    let report = ValidatorService::new()
        .validate_file_report(&customer_csv, &spec)
        .unwrap();
    let stats = report.stats.unwrap();
    assert!(stats.header_valid);
    assert_eq!(stats.data_lines, 5);
    assert_eq!(stats.invalid_lines, 0);

    // Negative check for invalid CountryCode and CustomerStatus
    let dir = tempfile::tempdir().unwrap();
    let bad = write_temp_file(
        &dir,
        "bad_customer.csv",
        "CustomerId|FirstName|LastName|Email|DateOfBirth|CountryCode|CustomerStatus|CreatedDate\n\
         cust-1|Jane|Doe|jane@example.com|1990-01-01|GBR|Deleted|2024-01-15\n",
    );
    let bad_rep = ValidatorService::new()
        .validate_file_report(&bad, &spec)
        .unwrap();
    let bad_stats = bad_rep.stats.unwrap();
    assert_eq!(bad_stats.invalid_lines, 1);
    assert_eq!(bad_stats.errors_by_field.get("CountryCode"), Some(&1));
    assert_eq!(bad_stats.errors_by_field.get("CustomerStatus"), Some(&1));
}

#[test]
fn infer_spec_round_trips_shipped_fixtures_and_passes_selector_and_validator() {
    let root = find_repo_root();
    let spec_dir = tempfile::tempdir().unwrap();

    for name in ["account", "card", "customer"] {
        let csv_path = root.join(format!("files/{name}.csv"));
        let inferred = infer_spec_from_file(&csv_path, &SpecInferOptions::default()).unwrap();
        let json = format_inferred_spec_json(&inferred, Some("./spec.schema.json")).unwrap();
        fs::write(spec_dir.path().join(format!("{name}_Spec.json")), json).unwrap();
    }

    let selector = SpecificationSelector::from_directory(spec_dir.path());
    assert!(
        selector.load_errors().is_empty(),
        "unexpected load errors: {:?}",
        selector.load_errors()
    );

    for name in ["account", "card", "customer"] {
        let csv_path = root.join(format!("files/{name}.csv"));
        let cfg = selector.get_file_config(name).unwrap();
        let rep = ValidatorService::new()
            .validate_file_report(&csv_path, cfg)
            .unwrap();
        let stats = rep.stats.unwrap();
        assert!(stats.header_valid, "{name} header should be valid");
        assert_eq!(stats.invalid_lines, 0, "{name} should have 0 invalid lines");
    }
}

#[test]
fn end_to_end_footer_regex_range_types_uniqueness_cross_field_and_custom_file_rule() {
    use csv_validate_core::{
        CrossFieldOperator, CrossFieldRuleConfig, FileRule, FileRuleState, FooterConfig,
        LineResult, RecordResult, RowContext,
    };
    use std::sync::atomic::{AtomicU64, Ordering};

    struct MinRowCountRule {
        min_rows: u64,
    }
    struct MinRowCountState {
        min_rows: u64,
        observed: AtomicU64,
    }
    impl FileRule for MinRowCountRule {
        fn create_state(&self, _file_config: &FileConfig) -> Box<dyn FileRuleState> {
            Box::new(MinRowCountState {
                min_rows: self.min_rows,
                observed: AtomicU64::new(0),
            })
        }
    }
    impl FileRuleState for MinRowCountState {
        fn on_row(&mut self, _row: &RowContext<'_>) -> Vec<RecordResult> {
            self.observed.fetch_add(1, Ordering::Relaxed);
            Vec::new()
        }
        fn finish(&mut self, data_row_count: u64, _file_config: &FileConfig) -> Vec<LineResult> {
            let seen = self.observed.load(Ordering::Relaxed);
            assert_eq!(seen, data_row_count);
            if data_row_count < self.min_rows {
                let mut lr = LineResult::new(
                    0,
                    false,
                    Some(format!(
                        "Expected at least {} data rows, found {data_row_count}.",
                        self.min_rows
                    )),
                );
                lr.add_record_result(Some(RecordResult::line(
                    0,
                    "rowCount",
                    false,
                    lr.message.clone(),
                )));
                vec![lr]
            } else {
                Vec::new()
            }
        }
    }

    let mut spec = FileConfig::new(
        "settlements",
        "|",
        true,
        vec![
            ValidationConfig::new("SettlementId", "uuid")
                .with_index(0)
                .with_unique(true),
            ValidationConfig::new("SeqNum", "long")
                .with_index(1)
                .with_min("1"),
            ValidationConfig::new("ContactEmail", "email").with_index(2),
            ValidationConfig::new("Code", "string")
                .with_index(3)
                .with_pattern(r"^SET-[0-9]{2}$"),
            ValidationConfig::new("Amount", "decimal")
                .with_index(4)
                .with_min("0.01")
                .with_max("500.00"),
            ValidationConfig::new("StartDate", "date")
                .with_index(5)
                .with_formats(vec!["yyyy-MM-dd".into()]),
            ValidationConfig::new("EndDate", "date")
                .with_index(6)
                .with_formats(vec!["yyyy-MM-dd".into()]),
        ],
    );
    spec.has_footer = true;
    spec.map_by_header = true;
    spec.footer_config = Some(FooterConfig {
        prefix: Some("TRL|".into()),
        record_count_field_index: Some(1),
        ..Default::default()
    });
    spec.cross_field_rules = Some(vec![CrossFieldRuleConfig {
        left_column: "StartDate".into(),
        operator: CrossFieldOperator::Lte,
        right_column: "EndDate".into(),
        error_message: Some("StartDate must precede EndDate.".into()),
    }]);

    let dir = tempfile::tempdir().unwrap();
    // Columns reordered in file to exercise mapByHeader + RowContext mapping
    let csv = write_temp_file(
        &dir,
        "settlements.csv",
        "EndDate|StartDate|Amount|Code|ContactEmail|SeqNum|SettlementId\n\
         2025-01-10|2025-01-01|100.00|SET-01|a@example.com|9000000000|550e8400-e29b-41d4-a716-446655440000\n\
         2025-01-01|2025-01-05|999.00|BAD|not-email|0|550e8400-e29b-41d4-a716-446655440000\n\
         TRL|2\n",
    );

    let svc = ValidatorService::new().with_file_rule(Box::new(MinRowCountRule { min_rows: 3 }));
    let rep = svc.validate_file_report(&csv, &spec).unwrap();
    let stats = rep.stats.unwrap();
    assert_eq!(stats.data_lines, 2);
    assert!(stats.header_valid);
    assert!(stats.footer_valid);
    // Line 3 (data errors) + line 0 (MinRowCountRule::finish)
    assert_eq!(stats.invalid_lines, 2);
    assert!(stats.errors_by_field.contains_key("SettlementId"));
    assert!(stats.errors_by_field.contains_key("SeqNum"));
    assert!(stats.errors_by_field.contains_key("ContactEmail"));
    assert!(stats.errors_by_field.contains_key("Code"));
    assert!(stats.errors_by_field.contains_key("Amount"));
    assert!(stats.errors_by_field.contains_key("StartDate"));
    assert!(stats.errors_by_field.contains_key("(line)"));
}

#[test]
fn validator_service_with_custom_default_date_formats() {
    let spec = FileConfig::new(
        "compact_dates",
        ",",
        true,
        vec![
            ValidationConfig::new("D", "date").with_index(0),
            ValidationConfig::new("DT", "datetime").with_index(1),
        ],
    );
    let dir = tempfile::tempdir().unwrap();
    let csv = write_temp_file(&dir, "dates.csv", "D,DT\n20250518,20250518 143000\n");

    // Default service rejects compact format
    let default_rep = ValidatorService::new()
        .validate_file_report(&csv, &spec)
        .unwrap();
    assert_eq!(default_rep.stats.unwrap().invalid_lines, 1);

    // Configured service accepts compact format
    let custom_rep = ValidatorService::with_default_formats(
        Some(vec!["yyyyMMdd".into()]),
        Some(vec!["yyyyMMdd HHmmss".into()]),
    )
    .validate_file_report(&csv, &spec)
    .unwrap();
    assert_eq!(custom_rep.stats.unwrap().invalid_lines, 0);
}
