use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_csv-validate")
}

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

fn specs_dir() -> PathBuf {
    find_repo_root().join("specifications")
}

fn write_account_file(dir: &Path, rows: &[&str]) -> PathBuf {
    let path = dir.join("account.csv");
    let mut lines =
        vec!["AccountId|CustomerId|AccountType|AccountStatus|OpenDate|Currency|Balance"];
    lines.extend_from_slice(rows);
    fs::write(&path, lines.join("\n") + "\n").unwrap();
    path
}

#[test]
fn list_specs_emits_camel_case_specs_with_columns() {
    let out = Command::new(bin())
        .arg("--list-specs")
        .arg("--spec-dir")
        .arg(specs_dir())
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["schemaVersion"], 1);
    let specs = json["specs"].as_array().unwrap();
    let account = specs
        .iter()
        .find(|s| s["fileType"] == "account")
        .expect("account spec present");
    assert_eq!(account["delimiter"], "|");
    assert_eq!(account["headerLine"], true);
    assert_eq!(account["columns"][0]["name"], "AccountId");
}

#[test]
fn validate_valid_file_returns_exit_zero_and_full_stats() {
    let temp = tempfile::tempdir().unwrap();
    let file = write_account_file(
        temp.path(),
        &[
            "68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|1250.50",
        ],
    );

    let out = Command::new(bin())
        .arg("--spec")
        .arg("account")
        .arg("--file")
        .arg(&file)
        .arg("--spec-dir")
        .arg(specs_dir())
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["success"], true);
    assert_eq!(json["spec"], "account");
    assert_eq!(json["stats"]["totalLines"], 2);
    assert_eq!(json["stats"]["dataLines"], 1);
    assert_eq!(json["stats"]["invalidLines"], 0);
    assert_eq!(json["stats"]["passRate"], 100.0);
    assert_eq!(json["stats"]["headerValid"], true);
    assert_eq!(json["lines"].as_array().unwrap().len(), 2);
    assert_eq!(json["summary"]["fileName"], "account.csv");
}

#[test]
fn validate_invalid_rows_returns_exit_one_with_field_breakdown() {
    let temp = tempfile::tempdir().unwrap();
    let file = write_account_file(
        temp.path(),
        &[
            "68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|1250.50",
            "016c87fb-b2a1-ee94-74f2-adcc00448470|62379857-f545-808c-acd5-62d7130423f2|Current|Active|2024-02-20|GBP|not-a-number",
        ],
    );

    let out = Command::new(bin())
        .arg("--spec")
        .arg("account")
        .arg("--file")
        .arg(&file)
        .arg("--spec-dir")
        .arg(specs_dir())
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["success"], true);
    assert_eq!(json["stats"]["invalidLines"], 1);
    assert_eq!(json["stats"]["passRate"], 50.0);
    assert_eq!(json["stats"]["errorsByField"]["Balance"], 1);

    let bad_line = json["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["valid"] == false)
        .unwrap();
    assert_eq!(bad_line["lineCount"], 3);
    let bad_record = bad_line["recordResults"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["valid"] == false)
        .unwrap();
    assert_eq!(bad_record["fieldIndex"], 6);
    assert_eq!(bad_record["fieldName"], "Balance");
    assert_eq!(bad_record["key"], "not-a-number");
}

#[test]
fn validate_unknown_spec_returns_exit_two_and_error_payload() {
    let temp = tempfile::tempdir().unwrap();
    let file = write_account_file(temp.path(), &[]);

    let out = Command::new(bin())
        .arg("--spec")
        .arg("nope")
        .arg("--file")
        .arg(&file)
        .arg("--spec-dir")
        .arg(specs_dir())
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(2));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["success"], false);
    let err = json["error"].as_str().unwrap();
    assert!(err.contains("Unknown specification 'nope'"), "{err}");
    assert!(err.contains("account"), "{err}");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Unknown specification"), "{stderr}");
}

#[test]
fn validate_missing_file_returns_exit_two_and_error_payload() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing.csv");

    let out = Command::new(bin())
        .arg("--spec")
        .arg("account")
        .arg("--file")
        .arg(&missing)
        .arg("--spec-dir")
        .arg(specs_dir())
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(2));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["success"], false);
    let err = json["error"].as_str().unwrap();
    assert!(err.contains("File not found"), "{err}");
}

#[test]
fn validate_with_output_path_writes_json_file_and_leaves_stdout_empty() {
    let temp = tempfile::tempdir().unwrap();
    let file = write_account_file(
        temp.path(),
        &[
            "68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|1250.50",
        ],
    );
    let out_path = temp.path().join("nested/report.json");

    let out = Command::new(bin())
        .arg("--spec")
        .arg("account")
        .arg("--file")
        .arg(&file)
        .arg("--spec-dir")
        .arg(specs_dir())
        .arg("--output")
        .arg(&out_path)
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty(), "expected empty stdout");
    assert!(out_path.is_file());
    let json: Value = serde_json::from_str(&fs::read_to_string(&out_path).unwrap()).unwrap();
    assert_eq!(json["success"], true);
}

#[test]
fn usage_error_returns_exit_two_and_prints_usage_to_stderr() {
    let out = Command::new(bin())
        .arg("--output")
        .arg("x.json")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Headless usage"), "{stderr}");
}

#[test]
fn help_and_version_flags_exit_zero() {
    for flag in ["--help", "--version"] {
        let out = Command::new(bin()).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "flag {flag}");
        assert!(
            !out.stdout.is_empty(),
            "flag {flag} stdout should not be empty"
        );
    }

    let headless_help = Command::new(bin()).arg("--help-headless").output().unwrap();
    assert_eq!(headless_help.status.code(), Some(0));
    assert!(headless_help.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&headless_help.stderr);
    assert!(stderr.contains("Headless usage"), "{stderr}");
}

#[test]
fn end_to_end_real_transactions_csv_succeeds() {
    let root = find_repo_root();
    let csv = root.join("files/transactions.csv");
    let out = Command::new(bin())
        .arg("--spec")
        .arg("transactions")
        .arg("--file")
        .arg(&csv)
        .arg("--spec-dir")
        .arg(specs_dir())
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["success"], true);
    assert_eq!(json["stats"]["totalLines"], 4001);
    assert_eq!(json["stats"]["dataLines"], 4000);
    assert_eq!(json["stats"]["invalidLines"], 0);
    assert_eq!(json["stats"]["passRate"], 100.0);
}

#[test]
fn missing_required_flag_emits_json_error_and_exit_two() {
    let out = Command::new(bin())
        .arg("--spec")
        .arg("account")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(2));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["success"], false);
    assert!(
        json["error"]
            .as_str()
            .unwrap()
            .contains("Missing required argument '--file <path>'")
    );
}

#[test]
fn validate_max_errors_stops_early_and_marks_truncated() {
    let temp = tempfile::tempdir().unwrap();
    let bad_row = "68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|not_decimal";
    let file = write_account_file(temp.path(), &[bad_row, bad_row, bad_row, bad_row]);

    let out = Command::new(bin())
        .arg("--spec")
        .arg("account")
        .arg("--file")
        .arg(&file)
        .arg("--spec-dir")
        .arg(specs_dir())
        .arg("--max-errors")
        .arg("2")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["success"], true);
    assert_eq!(json["stats"]["invalidLines"], 2);
    assert_eq!(json["stats"]["truncated"], true);
    assert_eq!(json["summary"]["truncated"], true);
}

#[test]
fn validate_max_errors_zero_returns_exit_two() {
    let temp = tempfile::tempdir().unwrap();
    let file = write_account_file(
        temp.path(),
        &[
            "68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|10.00",
        ],
    );

    let out = Command::new(bin())
        .arg("--spec")
        .arg("account")
        .arg("--file")
        .arg(&file)
        .arg("--spec-dir")
        .arg(specs_dir())
        .arg("--max-errors")
        .arg("0")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(2));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["success"], false);
    assert!(json["error"].as_str().unwrap().contains("--max-errors"));
}

#[test]
fn validate_quoting_flag_handles_rfc4180_quoted_fields() {
    let temp = tempfile::tempdir().unwrap();
    let spec_dir = temp.path().join("specs");
    fs::create_dir_all(&spec_dir).unwrap();
    fs::write(
        spec_dir.join("Note_Spec.json"),
        r#"{
            "fileType": "note",
            "delimiter": ",",
            "headerLine": true,
            "validationConfigs": [
                { "name": "Id", "type": "int", "index": 0, "isNullable": false },
                { "name": "Comment", "type": "string", "index": 1, "isNullable": false }
            ]
        }"#,
    )
    .unwrap();

    let csv_file = temp.path().join("notes.csv");
    fs::write(
        &csv_file,
        "\u{FEFF}Id,Comment\n1,\"Hello, \"\"World\"\"\"\n2,\"Multi\nline\"\n",
    )
    .unwrap();

    let out = Command::new(bin())
        .arg("--spec")
        .arg("note")
        .arg("--file")
        .arg(&csv_file)
        .arg("--spec-dir")
        .arg(&spec_dir)
        .arg("--quoting")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0));
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["success"], true);
    assert_eq!(json["stats"]["dataLines"], 2);
    assert_eq!(json["stats"]["invalidLines"], 0);
}

#[test]
fn validate_reordered_headers_fail_by_default_and_pass_with_map_by_header() {
    let temp = tempfile::tempdir().unwrap();
    let csv_file = temp.path().join("reordered_account.csv");
    fs::write(
        &csv_file,
        "Balance|CustomerId|AccountId|AccountType|AccountStatus|OpenDate|Currency\n\
         1250.50|4fa5727b-2403-b7ee-758d-18c0c636ad0f|68b8a813-0813-4883-f927-b0f4fed9769b|Current|Active|2024-01-15|GBP\n",
    )
    .unwrap();

    // Positional default rejects reordered headers (exit 1)
    let out_pos = Command::new(bin())
        .arg("--spec")
        .arg("account")
        .arg("--file")
        .arg(&csv_file)
        .arg("--spec-dir")
        .arg(specs_dir())
        .output()
        .unwrap();

    assert_eq!(out_pos.status.code(), Some(1));
    let json_pos: Value = serde_json::from_slice(&out_pos.stdout).unwrap();
    assert_eq!(json_pos["success"], true);
    assert_eq!(json_pos["stats"]["headerValid"], false);

    // --map-by-header maps columns by header name (exit 0)
    let out_mapped = Command::new(bin())
        .arg("--spec")
        .arg("account")
        .arg("--file")
        .arg(&csv_file)
        .arg("--spec-dir")
        .arg(specs_dir())
        .arg("--map-by-header")
        .output()
        .unwrap();

    assert_eq!(out_mapped.status.code(), Some(0));
    let json_mapped: Value = serde_json::from_slice(&out_mapped.stdout).unwrap();
    assert_eq!(json_mapped["success"], true);
    assert_eq!(json_mapped["stats"]["headerValid"], true);
    assert_eq!(json_mapped["stats"]["invalidLines"], 0);
}

#[test]
fn map_by_header_on_headerless_spec_returns_exit_two_and_list_specs_includes_field() {
    let temp = tempfile::tempdir().unwrap();
    let spec_dir = temp.path().join("specs");
    fs::create_dir_all(&spec_dir).unwrap();
    fs::write(
        spec_dir.join("NoHeader_Spec.json"),
        r#"{
            "fileType": "noheader",
            "delimiter": ",",
            "headerLine": false,
            "validationConfigs": [
                { "name": "Id", "type": "int", "index": 0, "isNullable": false }
            ]
        }"#,
    )
    .unwrap();

    let list_out = Command::new(bin())
        .arg("--list-specs")
        .arg("--spec-dir")
        .arg(&spec_dir)
        .output()
        .unwrap();
    assert_eq!(list_out.status.code(), Some(0));
    let list_json: Value = serde_json::from_slice(&list_out.stdout).unwrap();
    assert_eq!(list_json["specs"][0]["mapByHeader"], false);

    let csv_file = temp.path().join("data.csv");
    fs::write(&csv_file, "1\n").unwrap();

    let val_out = Command::new(bin())
        .arg("--spec")
        .arg("noheader")
        .arg("--file")
        .arg(&csv_file)
        .arg("--spec-dir")
        .arg(&spec_dir)
        .arg("--map-by-header")
        .output()
        .unwrap();

    assert_eq!(val_out.status.code(), Some(2));
    let val_json: Value = serde_json::from_slice(&val_out.stdout).unwrap();
    assert_eq!(val_json["success"], false);
    assert!(
        val_json["error"]
            .as_str()
            .unwrap()
            .contains("headerLine: true")
    );
}

#[test]
fn init_spec_infers_valid_spec_to_stdout_and_validates_source_file() {
    let root = find_repo_root();
    let card_csv = root.join("files/card.csv");

    let init_out = Command::new(bin())
        .arg("init-spec")
        .arg("--file")
        .arg(&card_csv)
        .output()
        .unwrap();
    assert_eq!(init_out.status.code(), Some(0));
    assert!(init_out.stderr.is_empty());

    let spec_json: Value = serde_json::from_slice(&init_out.stdout).unwrap();
    assert_eq!(spec_json["$schema"], "./spec.schema.json");
    assert_eq!(spec_json["fileType"], "card");
    assert_eq!(spec_json["delimiter"], "|");
    assert_eq!(spec_json["headerLine"], true);
    assert_eq!(spec_json["validationConfigs"].as_array().unwrap().len(), 8);

    let temp = tempfile::tempdir().unwrap();
    let spec_dir = temp.path().join("specs");
    fs::create_dir_all(&spec_dir).unwrap();
    fs::write(spec_dir.join("Card_Spec.json"), &init_out.stdout).unwrap();

    let val_out = Command::new(bin())
        .arg("--spec")
        .arg("card")
        .arg("--file")
        .arg(&card_csv)
        .arg("--spec-dir")
        .arg(&spec_dir)
        .output()
        .unwrap();
    assert_eq!(val_out.status.code(), Some(0));
    let val_json: Value = serde_json::from_slice(&val_out.stdout).unwrap();
    assert_eq!(val_json["stats"]["invalidLines"], 0);
}

#[test]
fn init_spec_writes_output_file_and_supports_headerless_tsv() {
    let temp = tempfile::tempdir().unwrap();
    let tsv = temp.path().join("items.tsv");
    fs::write(&tsv, "1\t12.50\ttrue\n2\t99.00\tfalse\n").unwrap();
    let out_spec = temp.path().join("specs/Custom_Spec.json");

    let out = Command::new(bin())
        .arg("init-spec")
        .arg("--file")
        .arg(&tsv)
        .arg("--file-type")
        .arg("custom_tsv")
        .arg("--delimiter")
        .arg(r"\t")
        .arg("--no-header")
        .arg("--output")
        .arg(&out_spec)
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(out_spec.is_file());

    let spec: Value = serde_json::from_str(&fs::read_to_string(&out_spec).unwrap()).unwrap();
    assert_eq!(spec["fileType"], "custom_tsv");
    assert_eq!(spec["delimiter"], "\t");
    assert_eq!(spec["headerLine"], false);
    assert_eq!(spec["validationConfigs"][0]["name"], "Column0");
    assert_eq!(spec["validationConfigs"][0]["type"], "int");
    assert_eq!(spec["validationConfigs"][1]["type"], "decimal");
    assert_eq!(spec["validationConfigs"][2]["type"], "bool");
}

#[test]
fn init_spec_missing_file_returns_exit_two_and_help_exits_zero() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("nope.csv");

    let out_missing = Command::new(bin())
        .arg("init-spec")
        .arg("--file")
        .arg(&missing)
        .output()
        .unwrap();
    assert_eq!(out_missing.status.code(), Some(2));
    assert!(out_missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out_missing.stderr).contains("File not found"));

    let out_help = Command::new(bin())
        .arg("init-spec")
        .arg("--help")
        .output()
        .unwrap();
    assert_eq!(out_help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out_help.stdout).contains("init-spec"));
}

#[test]
fn show_spec_and_list_specs_all_work_end_to_end() {
    let temp = tempfile::tempdir().unwrap();
    let spec_dir = temp.path().join("specs");
    fs::create_dir_all(&spec_dir).unwrap();
    fs::write(
        spec_dir.join("Account_Spec.json"),
        r#"{
            "fileType": "account",
            "delimiter": "|",
            "headerLine": true,
            "hasFooter": true,
            "validationConfigs": [
                {"name": "AccountId", "type": "string", "index": 0, "isNullable": false}
            ]
        }"#,
    )
    .unwrap();
    fs::write(
        spec_dir.join("Empty_Spec.json"),
        r#"{"fileType":"empty","delimiter":",","headerLine":false,"validationConfigs":[]}"#,
    )
    .unwrap();
    fs::write(spec_dir.join("Broken_Spec.json"), "{ invalid").unwrap();

    // show-spec text
    let show_text = Command::new(bin())
        .arg("show-spec")
        .arg("account")
        .arg("--spec-dir")
        .arg(&spec_dir)
        .output()
        .unwrap();
    assert_eq!(show_text.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&show_text.stdout);
    assert!(stdout.contains("Template:    account"));
    assert!(stdout.contains("Has Footer:  true"));
    assert!(stdout.contains("AccountId"));

    // show-spec json on broken file
    let show_broken = Command::new(bin())
        .arg("show-spec")
        .arg("Broken_Spec.json")
        .arg("--spec-dir")
        .arg(&spec_dir)
        .arg("--format")
        .arg("json")
        .output()
        .unwrap();
    assert_eq!(show_broken.status.code(), Some(0));
    let broken_json: Value = serde_json::from_slice(&show_broken.stdout).unwrap();
    assert_eq!(broken_json["status"], "invalid");

    // --list-specs --all --format text
    let list_text = Command::new(bin())
        .arg("--list-specs")
        .arg("--all")
        .arg("--format")
        .arg("text")
        .arg("--spec-dir")
        .arg(&spec_dir)
        .output()
        .unwrap();
    assert_eq!(list_text.status.code(), Some(0));
    let list_stdout = String::from_utf8_lossy(&list_text.stdout);
    assert!(list_stdout.contains("3 total (1 valid, 1 empty, 1 invalid)"));

    // --list-specs --all JSON
    let list_all_json = Command::new(bin())
        .arg("--list-specs")
        .arg("--all")
        .arg("--spec-dir")
        .arg(&spec_dir)
        .output()
        .unwrap();
    assert_eq!(list_all_json.status.code(), Some(0));
    let all_val: Value = serde_json::from_slice(&list_all_json.stdout).unwrap();
    assert_eq!(all_val["templates"].as_array().unwrap().len(), 3);
}

#[test]
fn headless_config_toml_overrides_default_date_formats() {
    let temp = tempfile::tempdir().unwrap();
    let spec_dir = temp.path().join("specs");
    fs::create_dir_all(&spec_dir).unwrap();
    fs::write(
        spec_dir.join("Events_Spec.json"),
        r#"{
            "fileType": "events",
            "delimiter": ",",
            "headerLine": true,
            "hasFooter": true,
            "footerConfig": {
                "prefix": "TRL,",
                "recordCountFieldIndex": 1
            },
            "validationConfigs": [
                { "name": "EventDate", "type": "date", "index": 0 },
                { "name": "EventTime", "type": "datetime", "index": 1 }
            ]
        }"#,
    )
    .unwrap();
    let csv = temp.path().join("events.csv");
    fs::write(
        &csv,
        "EventDate,EventTime\n20250518,20250518 093000\nTRL,1\n",
    )
    .unwrap();

    // Without config, default date formats reject 20250518 -> exit 1
    let without_cfg = Command::new(bin())
        .arg("--spec")
        .arg("events")
        .arg("--file")
        .arg(&csv)
        .arg("--spec-dir")
        .arg(&spec_dir)
        .output()
        .unwrap();
    assert_eq!(without_cfg.status.code(), Some(1));

    // With TOML config, custom default formats pass -> exit 0
    let toml_cfg = temp.path().join("csv-validate.toml");
    fs::write(
        &toml_cfg,
        "default_date_formats = [\"yyyyMMdd\"]\ndefault_datetime_formats = [\"yyyyMMdd HHmmss\"]\n",
    )
    .unwrap();
    let with_cfg = Command::new(bin())
        .arg("--spec")
        .arg("events")
        .arg("--file")
        .arg(&csv)
        .arg("--spec-dir")
        .arg(&spec_dir)
        .arg("--config")
        .arg(&toml_cfg)
        .output()
        .unwrap();
    assert_eq!(with_cfg.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&with_cfg.stdout).unwrap();
    assert_eq!(report["stats"]["dataLines"], 1);
    assert_eq!(report["stats"]["footerValid"], true);
    assert_eq!(report["stats"]["invalidLines"], 0);

    // Invalid default format in config exits 2 with diagnostic on stderr
    let bad_cfg = temp.path().join("bad.toml");
    fs::write(&bad_cfg, "default_date_formats = [\"yyyyy-MM-dd\"]\n").unwrap();
    let bad_out = Command::new(bin())
        .arg("--spec")
        .arg("events")
        .arg("--file")
        .arg(&csv)
        .arg("--spec-dir")
        .arg(&spec_dir)
        .arg("--config")
        .arg(&bad_cfg)
        .output()
        .unwrap();
    assert_eq!(bad_out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad_out.stderr).contains("Invalid default date format"));
}

#[test]
fn init_spec_header_only_csv_with_template_defaults_round_trips() {
    let temp = tempfile::tempdir().unwrap();
    let header_only = temp.path().join("header_only.csv");
    fs::write(&header_only, "Id|Status|Notes\n").unwrap();
    let spec_dir = temp.path().join("specs");
    fs::create_dir_all(&spec_dir).unwrap();
    let out_spec = spec_dir.join("HeaderOnly_Spec.json");

    let init_out = Command::new(bin())
        .arg("init-spec")
        .arg("--file")
        .arg(&header_only)
        .arg("--nullable-default")
        .arg("--map-by-header")
        .arg("--has-footer")
        .arg("--output")
        .arg(&out_spec)
        .output()
        .unwrap();
    assert_eq!(init_out.status.code(), Some(0));
    assert!(out_spec.is_file());

    let list_out = Command::new(bin())
        .arg("--list-specs")
        .arg("--spec-dir")
        .arg(&spec_dir)
        .output()
        .unwrap();
    assert_eq!(list_out.status.code(), Some(0));
    let list_json: Value = serde_json::from_slice(&list_out.stdout).unwrap();
    let entry = &list_json["specs"][0];
    assert_eq!(entry["fileType"], "header_only");
    assert_eq!(entry["mapByHeader"], true);
    assert_eq!(entry["hasFooter"], true);

    // Matching data file with reordered headers and empty cells passes validation.
    let data = temp.path().join("data.csv");
    fs::write(&data, "Notes|Id|Status\n|1|Open\n").unwrap();
    let val_out = Command::new(bin())
        .arg("--spec")
        .arg("header_only")
        .arg("--file")
        .arg(&data)
        .arg("--spec-dir")
        .arg(&spec_dir)
        .output()
        .unwrap();
    assert_eq!(val_out.status.code(), Some(0));
    let val_json: Value = serde_json::from_slice(&val_out.stdout).unwrap();
    assert_eq!(val_json["stats"]["invalidLines"], 0);
}

#[test]
fn init_spec_supports_no_length_bounds_and_infer_allowed_values() {
    let temp = tempfile::tempdir().unwrap();
    let csv = temp.path().join("tickets.csv");
    fs::write(
        &csv,
        "State,Title\nOpen,one\nClosed,two\nOpen,three\nPending,four\n",
    )
    .unwrap();

    let out = Command::new(bin())
        .arg("init-spec")
        .arg("--file")
        .arg(&csv)
        .arg("--no-length-bounds")
        .arg("--infer-allowed-values")
        .arg("3")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let spec: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(spec["validationConfigs"][0].get("minLength").is_none());
    assert!(spec["validationConfigs"][0].get("maxLength").is_none());
    assert_eq!(
        spec["validationConfigs"][0]["allowedValues"],
        serde_json::json!(["Closed", "Open", "Pending"])
    );
    assert!(spec["validationConfigs"][1].get("allowedValues").is_none());
}

#[cfg(unix)]
#[test]
fn init_spec_edit_flag_uses_editor_and_validates_result() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let csv = temp.path().join("orders.csv");
    fs::write(&csv, "OrderId,Amount\n1,12.50\n").unwrap();

    let ok_editor = temp.path().join("ok_ed.sh");
    fs::write(
        &ok_editor,
        "#!/bin/sh\nsed 's/\"fileType\": \"orders\"/\"fileType\": \"orders_v2\"/' \"$1\" > \"$1.tmp\" && mv \"$1.tmp\" \"$1\"\n",
    )
    .unwrap();
    let mut perms = fs::metadata(&ok_editor).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&ok_editor, perms).unwrap();

    let out_ok = Command::new(bin())
        .env("EDITOR", &ok_editor)
        .env_remove("VISUAL")
        .arg("init-spec")
        .arg("--file")
        .arg(&csv)
        .arg("--edit")
        .output()
        .unwrap();
    assert_eq!(out_ok.status.code(), Some(0));
    let spec: Value = serde_json::from_slice(&out_ok.stdout).unwrap();
    assert_eq!(spec["fileType"], "orders_v2");

    let bad_editor = temp.path().join("bad_ed.sh");
    fs::write(
        &bad_editor,
        "#!/bin/sh\nsed 's/\"index\": 1/\"index\": 0/' \"$1\" > \"$1.tmp\" && mv \"$1.tmp\" \"$1\"\n",
    )
    .unwrap();
    let mut perms2 = fs::metadata(&bad_editor).unwrap().permissions();
    perms2.set_mode(0o755);
    fs::set_permissions(&bad_editor, perms2).unwrap();

    let rejected_out = temp.path().join("rejected.json");
    let out_bad = Command::new(bin())
        .env("EDITOR", &bad_editor)
        .env_remove("VISUAL")
        .arg("init-spec")
        .arg("--file")
        .arg(&csv)
        .arg("--edit")
        .arg("--output")
        .arg(&rejected_out)
        .output()
        .unwrap();
    assert_eq!(out_bad.status.code(), Some(2));
    assert!(!rejected_out.exists());
    let stderr = String::from_utf8_lossy(&out_bad.stderr);
    assert!(stderr.contains("duplicate column index 0"), "{stderr}");
}
