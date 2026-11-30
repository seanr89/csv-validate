use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use serde_json::Value;

#[derive(Debug, Clone)]
struct DotnetEngine {
    apphost: PathBuf,
    dotnet_root: Option<PathBuf>,
}

#[derive(Debug)]
struct EngineOutput {
    exit_code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

static DOTNET_ENGINE: OnceLock<Option<DotnetEngine>> = OnceLock::new();

fn rust_bin() -> &'static str {
    env!("CARGO_BIN_EXE_csv-validate")
}

fn find_repo_root() -> Option<PathBuf> {
    let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    loop {
        if dir.join("csv-validate.sln").is_file() || dir.join(".git").exists() {
            return Some(dir);
        }
        dir = dir.parent()?.to_path_buf();
    }
}

fn find_dotnet_executable() -> Option<PathBuf> {
    let exe = if cfg!(windows) {
        "dotnet.exe"
    } else {
        "dotnet"
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(root) = std::env::var_os("DOTNET_ROOT") {
        dirs.push(PathBuf::from(root));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    for candidate in [
        "/usr/local/share/dotnet",
        "/opt/homebrew/bin",
        "/opt/homebrew/share/dotnet",
        "/usr/local/bin",
        "/usr/share/dotnet",
        "/usr/lib/dotnet",
        r"C:\Program Files\dotnet",
    ] {
        dirs.push(PathBuf::from(candidate));
    }
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".dotnet"));
    }
    dirs.into_iter().map(|d| d.join(exe)).find(|p| p.is_file())
}

fn find_dotnet_root(dotnet_exe: &Path) -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("DOTNET_ROOT") {
        let p = PathBuf::from(root);
        if p.join("shared/Microsoft.NETCore.App").is_dir() {
            return Some(p);
        }
    }
    let resolved = fs::canonicalize(dotnet_exe).unwrap_or_else(|_| dotnet_exe.to_path_buf());
    if let Some(parent) = resolved.parent()
        && parent.join("shared/Microsoft.NETCore.App").is_dir()
    {
        return Some(parent.to_path_buf());
    }
    for candidate in [
        "/usr/local/share/dotnet",
        "/opt/homebrew/share/dotnet",
        "/usr/share/dotnet",
        "/usr/lib/dotnet",
        r"C:\Program Files\dotnet",
    ] {
        let p = PathBuf::from(candidate);
        if p.join("shared/Microsoft.NETCore.App").is_dir() {
            return Some(p);
        }
    }
    None
}

fn resolve_dotnet_engine() -> Option<DotnetEngine> {
    let root = find_repo_root()?;
    let csproj = root.join("validator/validator.csproj");
    if !csproj.is_file() {
        eprintln!(
            "Skipping differential parity suite: .NET project '{}' not present.",
            csproj.display()
        );
        return None;
    }

    let apphost_name = if cfg!(windows) {
        "validator.exe"
    } else {
        "validator"
    };
    let debug_bin = root.join("validator/bin/Debug/net10.0").join(apphost_name);
    let release_bin = root
        .join("validator/bin/Release/net10.0")
        .join(apphost_name);

    let dotnet_exe = find_dotnet_executable();
    let dotnet_root = dotnet_exe.as_deref().and_then(find_dotnet_root);

    let apphost = if debug_bin.is_file() {
        debug_bin
    } else if release_bin.is_file() {
        release_bin
    } else {
        let dotnet = dotnet_exe
            .as_ref()
            .expect(".NET project exists but 'dotnet' executable was not found");
        let mut build = Command::new(dotnet);
        build
            .arg("build")
            .arg(&csproj)
            .arg("--nologo")
            .arg("-v")
            .arg("quiet");
        if let Some(dr) = &dotnet_root {
            build.env("DOTNET_ROOT", dr);
        }
        let status = build
            .status()
            .expect("failed to execute dotnet build for parity suite");
        assert!(
            status.success(),
            "dotnet build validator.csproj failed with {status}"
        );
        assert!(
            debug_bin.is_file(),
            "expected built .NET apphost at {}",
            debug_bin.display()
        );
        debug_bin
    };

    Some(DotnetEngine {
        apphost,
        dotnet_root,
    })
}

fn dotnet_engine() -> Option<&'static DotnetEngine> {
    DOTNET_ENGINE.get_or_init(resolve_dotnet_engine).as_ref()
}

fn run_both(args: &[&str]) -> Option<(EngineOutput, EngineOutput)> {
    let engine = dotnet_engine()?;

    let mut dotnet_cmd = Command::new(&engine.apphost);
    dotnet_cmd.args(args);
    if let Some(root) = &engine.dotnet_root {
        dotnet_cmd.env("DOTNET_ROOT", root);
    }
    let d_out = dotnet_cmd.output().expect("run .NET validator");

    let r_out = Command::new(rust_bin())
        .args(args)
        .output()
        .expect("run Rust csv-validate");

    Some((
        EngineOutput {
            exit_code: d_out.status.code(),
            stdout: d_out.stdout,
            stderr: d_out.stderr,
        },
        EngineOutput {
            exit_code: r_out.status.code(),
            stdout: r_out.stdout,
            stderr: r_out.stderr,
        },
    ))
}

fn normalize_validation_report(raw_stdout: &[u8]) -> Value {
    let mut val: Value = serde_json::from_slice(raw_stdout).unwrap_or_else(|e| {
        panic!(
            "invalid JSON output: {e}\nraw:\n{}",
            String::from_utf8_lossy(raw_stdout)
        )
    });

    assert!(
        val["durationMs"].as_u64().is_some(),
        "durationMs must be a non-negative integer: {val}"
    );
    val["durationMs"] = Value::from(0);

    if let Some(summary) = val.get_mut("summary").and_then(Value::as_object_mut) {
        let processed_at = summary
            .get("processedAt")
            .and_then(Value::as_str)
            .expect("summary.processedAt must be a string");
        assert!(!processed_at.trim().is_empty());
        summary.insert(
            "processedAt".to_string(),
            Value::String("<normalized>".to_string()),
        );
    }

    val
}

fn assert_reports_match(dotnet_stdout: &[u8], rust_stdout: &[u8]) {
    let norm_d = normalize_validation_report(dotnet_stdout);
    let norm_r = normalize_validation_report(rust_stdout);
    assert_eq!(norm_d, norm_r, "normalized JSON values differ");

    let pretty_d = serde_json::to_string_pretty(&norm_d).unwrap();
    let pretty_r = serde_json::to_string_pretty(&norm_r).unwrap();
    assert_eq!(
        pretty_d, pretty_r,
        "pretty-printed JSON (including key ordering) differs"
    );
}

fn repo_specs_dir() -> PathBuf {
    find_repo_root().unwrap().join("validator/Specifications")
}

#[test]
fn parity_list_specs_byte_for_byte() {
    let specs_dir = repo_specs_dir();
    let specs_str = specs_dir.to_str().unwrap();
    let Some((d, r)) = run_both(&["--list-specs", "--spec-dir", specs_str]) else {
        return;
    };

    assert_eq!(d.exit_code, Some(0));
    assert_eq!(r.exit_code, Some(0));
    assert_eq!(
        String::from_utf8_lossy(&d.stdout),
        String::from_utf8_lossy(&r.stdout),
        "--list-specs JSON output must be byte-identical"
    );
}

#[test]
fn parity_valid_account_csv() {
    let root = find_repo_root().unwrap();
    let specs_dir = repo_specs_dir();
    let file = root.join("files/account.csv");
    let Some((d, r)) = run_both(&[
        "--spec",
        "account",
        "--file",
        file.to_str().unwrap(),
        "--spec-dir",
        specs_dir.to_str().unwrap(),
    ]) else {
        return;
    };

    assert_eq!(d.exit_code, Some(0));
    assert_eq!(r.exit_code, Some(0));
    assert_reports_match(&d.stdout, &r.stdout);
}

#[test]
fn parity_valid_transactions_csv_4000_rows() {
    let root = find_repo_root().unwrap();
    let specs_dir = repo_specs_dir();
    let file = root.join("files/transactions.csv");
    let Some((d, r)) = run_both(&[
        "--spec",
        "transactions",
        "--file",
        file.to_str().unwrap(),
        "--spec-dir",
        specs_dir.to_str().unwrap(),
    ]) else {
        return;
    };

    assert_eq!(d.exit_code, Some(0));
    assert_eq!(r.exit_code, Some(0));
    assert_reports_match(&d.stdout, &r.stdout);
}

#[test]
fn parity_corrupt_headers() {
    let specs_dir = repo_specs_dir();
    let temp = tempfile::tempdir().unwrap();
    let valid_row = "68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|1250.50";

    let scenarios = [
        (
            "missing_cols.csv",
            "AccountId|CustomerId|AccountType",
            Some(1),
        ),
        (
            "extra_cols.csv",
            "AccountId|CustomerId|AccountType|AccountStatus|OpenDate|Currency|Balance|Extra1|Extra2",
            Some(1),
        ),
        (
            "mismatched.csv",
            "AccountId|Wrong1|AccountType|Wrong2|OpenDate|Currency|Balance",
            Some(1),
        ),
        (
            "case_insensitive.csv",
            "accountid|CUSTOMERID|AccountType|accountstatus|OpenDate|currency|BALANCE",
            Some(0),
        ),
    ];

    for (name, header, expected_exit) in scenarios {
        let csv_path = temp.path().join(name);
        fs::write(&csv_path, format!("{header}\n{valid_row}\n")).unwrap();
        let Some((d, r)) = run_both(&[
            "--spec",
            "account",
            "--file",
            csv_path.to_str().unwrap(),
            "--spec-dir",
            specs_dir.to_str().unwrap(),
        ]) else {
            return;
        };

        assert_eq!(d.exit_code, expected_exit, "dotnet exit for {name}");
        assert_eq!(r.exit_code, expected_exit, "rust exit for {name}");
        assert_reports_match(&d.stdout, &r.stdout);
    }
}

#[test]
fn parity_short_rows_nullable_and_non_nullable() {
    let specs_dir = repo_specs_dir();
    let temp = tempfile::tempdir().unwrap();

    // 1. Transaction_Spec where index 6 (TransactionNarrative) is isNullable: true
    let tx_short = temp.path().join("tx_short.csv");
    fs::write(
        &tx_short,
        "TransactionId|AccountId|TransactionDate|TransactionType|TransactionCurrency|TransactionAmount|TransactionNarrative|ReversalIndicator|MID|CardType\n\
         tx-1|acc-1|2024-01-15|Debit|GBP|12.34\n",
    )
    .unwrap();

    let Some((d, r)) = run_both(&[
        "--spec",
        "transactions",
        "--file",
        tx_short.to_str().unwrap(),
        "--spec-dir",
        specs_dir.to_str().unwrap(),
    ]) else {
        return;
    };
    assert_eq!(d.exit_code, Some(1));
    assert_eq!(r.exit_code, Some(1));
    assert_reports_match(&d.stdout, &r.stdout);

    // 2. Custom spec where trailing column is isNullable: true
    let custom_specs = temp.path().join("specs");
    fs::create_dir_all(&custom_specs).unwrap();
    fs::write(
        custom_specs.join("NullableTrailing_Spec.json"),
        r#"{
            "fileType": "trailing",
            "delimiter": "|",
            "headerLine": true,
            "validationConfigs": [
                { "name": "Id", "type": "string", "index": 0, "isNullable": false },
                { "name": "Note", "type": "string", "index": 1, "isNullable": true, "errorMessage": "Note column required." }
            ]
        }"#,
    )
    .unwrap();
    let short_csv = temp.path().join("trailing_short.csv");
    fs::write(&short_csv, "Id|Note\nonly_id\nwith_empty_note|\n").unwrap();

    let Some((d2, r2)) = run_both(&[
        "--spec",
        "trailing",
        "--file",
        short_csv.to_str().unwrap(),
        "--spec-dir",
        custom_specs.to_str().unwrap(),
    ]) else {
        return;
    };
    assert_eq!(d2.exit_code, Some(1));
    assert_eq!(r2.exit_code, Some(1));
    assert_reports_match(&d2.stdout, &r2.stdout);
}

#[test]
fn parity_extra_columns_on_data_rows() {
    let specs_dir = repo_specs_dir();
    let temp = tempfile::tempdir().unwrap();
    let extra_csv = temp.path().join("extra.csv");
    fs::write(
        &extra_csv,
        "AccountId|CustomerId|AccountType|AccountStatus|OpenDate|Currency|Balance\n\
         a|b|Current|Active|2024-01-15|GBP|10.00|EXTRA_COL\n",
    )
    .unwrap();

    let Some((d, r)) = run_both(&[
        "--spec",
        "account",
        "--file",
        extra_csv.to_str().unwrap(),
        "--spec-dir",
        specs_dir.to_str().unwrap(),
    ]) else {
        return;
    };
    assert_eq!(d.exit_code, Some(1));
    assert_eq!(r.exit_code, Some(1));
    assert_reports_match(&d.stdout, &r.stdout);
}

#[test]
fn parity_empty_file_and_blank_whitespace_crlf_lines() {
    let specs_dir = repo_specs_dir();
    let temp = tempfile::tempdir().unwrap();

    // 1. 0-byte empty file
    let empty = temp.path().join("empty.csv");
    fs::write(&empty, b"").unwrap();
    let Some((d, r)) = run_both(&[
        "--spec",
        "account",
        "--file",
        empty.to_str().unwrap(),
        "--spec-dir",
        specs_dir.to_str().unwrap(),
    ]) else {
        return;
    };
    assert_eq!(d.exit_code, Some(1));
    assert_eq!(r.exit_code, Some(1));
    assert_reports_match(&d.stdout, &r.stdout);

    // 2. Blank lines, whitespace-only lines, CRLF, and trailing newlines
    let blank_crlf = temp.path().join("blank_crlf.csv");
    let content = concat!(
        "AccountId|CustomerId|AccountType|AccountStatus|OpenDate|Currency|Balance\r\n",
        "\r\n",
        "   \r\n",
        "68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|1250.50\r\n",
        "\t \r\n",
        "bad|cust|BadType|Active|2024-01-15|GBP|not_dec\r\n",
        "\r\n\r\n"
    );
    fs::write(&blank_crlf, content).unwrap();

    let Some((d2, r2)) = run_both(&[
        "--spec",
        "account",
        "--file",
        blank_crlf.to_str().unwrap(),
        "--spec-dir",
        specs_dir.to_str().unwrap(),
    ]) else {
        return;
    };
    assert_eq!(d2.exit_code, Some(1));
    assert_eq!(r2.exit_code, Some(1));
    assert_reports_match(&d2.stdout, &r2.stdout);
}

#[test]
fn parity_all_field_rules_and_data_types() {
    let temp = tempfile::tempdir().unwrap();
    let custom_specs = temp.path().join("specs");
    fs::create_dir_all(&custom_specs).unwrap();
    fs::write(
        custom_specs.join("AllTypes_Spec.json"),
        r#"{
            "fileType": "alltypes",
            "delimiter": ",",
            "headerLine": true,
            "validationConfigs": [
                { "name": "IntCol", "type": "int", "index": 0, "isNullable": false, "errorMessage": "Must be int." },
                { "name": "StrCol", "type": "string", "index": 1, "isNullable": true, "minLength": 2, "maxLength": 5 },
                { "name": "BoolCol", "type": "bool", "index": 2, "isNullable": false },
                { "name": "DateCol", "type": "date", "index": 3, "isNullable": false, "formats": ["yyyy-MM-dd", "dd/MM/yyyy"], "errorMessage": "Bad date." },
                { "name": "DateTimeCol", "type": "datetime", "index": 4, "isNullable": false, "formats": ["yyyy-MM-dd HH:mm:ss", "yyyy-MM-ddTHH:mm:ss.fffzzz"] },
                { "name": "DoubleCol", "type": "double", "index": 5, "isNullable": false },
                { "name": "DecCol", "type": "decimal", "index": 6, "isNullable": false, "errorMessage": "Bad decimal." },
                { "name": "EnumCol", "type": "string", "index": 7, "isNullable": false, "allowedValues": ["Y", "N"], "errorMessage": "Must be Y or N." }
            ]
        }"#,
    )
    .unwrap();

    let csv_path = temp.path().join("alltypes.csv");
    let rows = [
        "IntCol,StrCol,BoolCol,DateCol,DateTimeCol,DoubleCol,DecCol,EnumCol",
        // Valid boundary rows: leap year, empty nullable StrCol, case-insensitive bool, negative decimal, timezone offset
        "42,,True,2024-02-29,2024-02-29 23:59:59,1.5e2,-1234.56,Y",
        "-7,hello,false,18/05/2025,2025-05-18T14:30:59.123+02:00,0.25,+99.95,N",
        // Invalid required, length < min, invalid bool, non-leap date, invalid hour, comma double, comma decimal, untrimmed enum
        ",a,yes,2025-02-29,2025-05-18 25:00:00,1.5,10.00, Y",
        // Invalid int, length > max, single-digit date, invalid datetime, comma decimal, invalid enum
        "12.3,toolong,false,2025-5-8,not_dt,bad_dbl,1.234,Z",
        // Invalid decimal with comma & scientific notation
        "10,ok,true,2025-01-01,2025-01-01 00:00:00,2.5,1e5,Y",
    ];
    fs::write(&csv_path, rows.join("\n") + "\n").unwrap();

    let Some((d, r)) = run_both(&[
        "--spec",
        "alltypes",
        "--file",
        csv_path.to_str().unwrap(),
        "--spec-dir",
        custom_specs.to_str().unwrap(),
    ]) else {
        return;
    };

    assert_eq!(d.exit_code, Some(1));
    assert_eq!(r.exit_code, Some(1));
    assert_reports_match(&d.stdout, &r.stdout);
}

#[test]
fn parity_error_exit_codes_and_output_file_flag() {
    let specs_dir = repo_specs_dir();
    let temp = tempfile::tempdir().unwrap();
    let valid_csv = temp.path().join("valid.csv");
    fs::write(
        &valid_csv,
        "AccountId|CustomerId|AccountType|AccountStatus|OpenDate|Currency|Balance\n\
         68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|1250.50\n",
    )
    .unwrap();

    // 1. Unknown spec (available list order may reflect FS vs sorted order, so compare structured fields + sorted available set)
    let Some((d_unk, r_unk)) = run_both(&[
        "--spec",
        "nope",
        "--file",
        valid_csv.to_str().unwrap(),
        "--spec-dir",
        specs_dir.to_str().unwrap(),
    ]) else {
        return;
    };
    assert_eq!(d_unk.exit_code, Some(2));
    assert_eq!(r_unk.exit_code, Some(2));
    let d_json: Value = serde_json::from_slice(&d_unk.stdout).unwrap();
    let r_json: Value = serde_json::from_slice(&r_unk.stdout).unwrap();
    assert_eq!(d_json["schemaVersion"], r_json["schemaVersion"]);
    assert_eq!(d_json["success"], false);
    assert_eq!(r_json["success"], false);
    assert_eq!(d_json["spec"], r_json["spec"]);
    assert_eq!(d_json["filePath"], r_json["filePath"]);
    let parse_available = |msg: &str| -> BTreeSet<String> {
        let (_, rest) = msg
            .split_once("Available: ")
            .expect("error mentions Available:");
        rest.split(", ").map(|s| s.trim().to_string()).collect()
    };
    let d_err = d_json["error"].as_str().unwrap();
    let r_err = r_json["error"].as_str().unwrap();
    assert!(d_err.starts_with("Unknown specification 'nope'. Available: "));
    assert!(r_err.starts_with("Unknown specification 'nope'. Available: "));
    assert_eq!(parse_available(d_err), parse_available(r_err));
    assert!(String::from_utf8_lossy(&d_unk.stderr).contains("Error: Unknown specification"));
    assert!(String::from_utf8_lossy(&r_unk.stderr).contains("Error: Unknown specification"));

    // 2. Zero-column spec (excluded from --list-specs, rejected on --spec)
    let empty_spec_dir = temp.path().join("empty_specs");
    fs::create_dir_all(&empty_spec_dir).unwrap();
    fs::write(
        empty_spec_dir.join("Empty_Spec.json"),
        r#"{"fileType":"empty","delimiter":"|","headerLine":true,"validationConfigs":[]}"#,
    )
    .unwrap();
    let Some((d_list, r_list)) = run_both(&[
        "--list-specs",
        "--spec-dir",
        empty_spec_dir.to_str().unwrap(),
    ]) else {
        return;
    };
    assert_eq!(d_list.exit_code, Some(0));
    assert_eq!(r_list.exit_code, Some(0));
    assert_eq!(
        String::from_utf8_lossy(&d_list.stdout),
        String::from_utf8_lossy(&r_list.stdout)
    );

    let Some((d_empty, r_empty)) = run_both(&[
        "--spec",
        "empty",
        "--file",
        valid_csv.to_str().unwrap(),
        "--spec-dir",
        empty_spec_dir.to_str().unwrap(),
    ]) else {
        return;
    };
    assert_eq!(d_empty.exit_code, Some(2));
    assert_eq!(r_empty.exit_code, Some(2));
    assert_eq!(
        serde_json::from_slice::<Value>(&d_empty.stdout).unwrap(),
        serde_json::from_slice::<Value>(&r_empty.stdout).unwrap()
    );

    // 3. Missing input file
    let missing_csv = temp.path().join("does_not_exist.csv");
    let Some((d_miss, r_miss)) = run_both(&[
        "--spec",
        "account",
        "--file",
        missing_csv.to_str().unwrap(),
        "--spec-dir",
        specs_dir.to_str().unwrap(),
    ]) else {
        return;
    };
    assert_eq!(d_miss.exit_code, Some(2));
    assert_eq!(r_miss.exit_code, Some(2));
    assert_eq!(
        serde_json::from_slice::<Value>(&d_miss.stdout).unwrap(),
        serde_json::from_slice::<Value>(&r_miss.stdout).unwrap()
    );

    // 4. Missing CLI flag values
    for bad_args in [
        &["--spec", "account"][..],
        &["--file", "a.csv"][..],
        &["--spec", "--file", "a.csv"][..],
        &["--spec", "account", "--file"][..],
    ] {
        let Some((d_bad, r_bad)) = run_both(bad_args) else {
            return;
        };
        assert_eq!(d_bad.exit_code, Some(2), "dotnet exit for {bad_args:?}");
        assert_eq!(r_bad.exit_code, Some(2), "rust exit for {bad_args:?}");
        assert_eq!(
            serde_json::from_slice::<Value>(&d_bad.stdout).unwrap(),
            serde_json::from_slice::<Value>(&r_bad.stdout).unwrap(),
            "json payload for {bad_args:?}"
        );
    }

    // 5. Modifier without command usage error
    let Some((d_usage, r_usage)) = run_both(&["--output", "x.json"]) else {
        return;
    };
    assert_eq!(d_usage.exit_code, Some(2));
    assert_eq!(r_usage.exit_code, Some(2));
    assert!(d_usage.stdout.is_empty());
    assert!(r_usage.stdout.is_empty());
    assert!(String::from_utf8_lossy(&d_usage.stderr).contains("Headless usage:"));
    assert!(String::from_utf8_lossy(&r_usage.stderr).contains("Headless usage:"));

    // 6. --output <path> writes JSON file and leaves stdout empty
    let d_out_file = temp.path().join("out_d/report.json");
    let r_out_file = temp.path().join("out_r/report.json");
    let engine = dotnet_engine().unwrap();
    let mut cmd_d = Command::new(&engine.apphost);
    cmd_d.args([
        "--spec",
        "account",
        "--file",
        valid_csv.to_str().unwrap(),
        "--spec-dir",
        specs_dir.to_str().unwrap(),
        "--output",
        d_out_file.to_str().unwrap(),
    ]);
    if let Some(root) = &engine.dotnet_root {
        cmd_d.env("DOTNET_ROOT", root);
    }
    let out_d = cmd_d.output().unwrap();
    let out_r = Command::new(rust_bin())
        .args([
            "--spec",
            "account",
            "--file",
            valid_csv.to_str().unwrap(),
            "--spec-dir",
            specs_dir.to_str().unwrap(),
            "--output",
            r_out_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();

    assert_eq!(out_d.status.code(), Some(0));
    assert_eq!(out_r.status.code(), Some(0));
    assert!(out_d.stdout.is_empty());
    assert!(out_r.stdout.is_empty());
    assert_reports_match(
        &fs::read(&d_out_file).unwrap(),
        &fs::read(&r_out_file).unwrap(),
    );
}
