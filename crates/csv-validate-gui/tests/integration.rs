use std::path::PathBuf;

use csv_validate_gui::engine::Engine;

fn find_repo_root() -> PathBuf {
    let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    while !(dir.join("Cargo.toml").is_file() && dir.join("files").is_dir()) {
        dir = dir.parent().expect("repo root").to_path_buf();
    }
    dir
}

#[test]
fn engine_can_discover_and_list_specs_in_process() {
    let engine = Engine::discover().expect("engine discovery should succeed");
    let specs = engine.list_specs().expect("list_specs should succeed");
    assert!(!specs.specs.is_empty(), "Specs should not be empty");

    let types: Vec<&str> = specs.specs.iter().map(|s| s.file_type.as_str()).collect();
    assert!(
        types.contains(&"account"),
        "Expected 'account' in {types:?}"
    );
    assert!(
        types.contains(&"transactions"),
        "Expected 'transactions' in {types:?}"
    );
    assert!(types.contains(&"card"), "Expected 'card' in {types:?}");
    assert!(
        types.contains(&"customer"),
        "Expected 'customer' in {types:?}"
    );
}

#[test]
fn engine_can_validate_real_account_and_transactions_csv() {
    let root = find_repo_root();
    let engine = Engine::discover().expect("engine discovery should succeed");

    let account_csv = root.join("files/account.csv");
    let report = engine
        .validate("account", &account_csv)
        .expect("validate account should succeed");
    assert!(report.success);
    assert_eq!(report.spec.as_deref(), Some("account"));
    let stats = report.stats.expect("stats present");
    assert_eq!(stats.invalid_lines, 0);
    assert_eq!(stats.valid_lines, 6);
    assert!(stats.header_valid);

    let tx_csv = root.join("files/transactions.csv");
    let tx_report = engine
        .validate("transactions", &tx_csv)
        .expect("validate transactions should succeed");
    let tx_stats = tx_report.stats.expect("tx stats present");
    assert_eq!(tx_stats.invalid_lines, 0);
    assert_eq!(tx_stats.valid_lines, 4001);
}

#[test]
fn engine_can_validate_and_report_errors_on_invalid_data() {
    let temp = tempfile::tempdir().expect("tempdir");
    let corrupt_csv = temp.path().join("corrupt_account.csv");
    let content = "\
AccountId|CustomerId|AccountType|AccountStatus|OpenDate|Currency|Balance\n\
68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|1250.50\n\
016c87fb-b2a1-ee94-74f2-adcc00448470|62379857-f545-808c-acd5-62d7130423f2|InvalidType|Active|2024-02-20|GBP|not_a_number\n";
    std::fs::write(&corrupt_csv, content).expect("write corrupt csv");

    let engine = Engine::discover().expect("engine discovery should succeed");
    let report = engine
        .validate("account", &corrupt_csv)
        .expect("validate should return report");

    assert!(report.success);
    let stats = report.stats.expect("stats present");
    assert_eq!(stats.invalid_lines, 1);
    assert_eq!(stats.valid_lines, 2);
    assert_eq!(stats.field_errors, 2);
    assert!(stats.errors_by_field.contains_key("AccountType"));
    assert!(stats.errors_by_field.contains_key("Balance"));
}

#[test]
fn engine_can_validate_real_card_and_customer_csv() {
    let root = find_repo_root();
    let engine = Engine::discover().expect("engine discovery should succeed");

    let card_report = engine
        .validate("card", &root.join("files/card.csv"))
        .expect("validate card should succeed");
    assert!(card_report.success);
    let card_stats = card_report.stats.expect("card stats present");
    assert!(card_stats.header_valid);
    assert_eq!(card_stats.valid_lines, 6);
    assert_eq!(card_stats.invalid_lines, 0);

    let customer_report = engine
        .validate("customer", &root.join("files/customer.csv"))
        .expect("validate customer should succeed");
    assert!(customer_report.success);
    let customer_stats = customer_report.stats.expect("customer stats present");
    assert!(customer_stats.header_valid);
    assert_eq!(customer_stats.valid_lines, 6);
    assert_eq!(customer_stats.invalid_lines, 0);
}
