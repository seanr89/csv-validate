use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Args;
use csv_validate_core::{
    SpecInferOptions, format_inferred_spec_json, infer_spec_from_file, parse_and_validate_spec_json,
};

use crate::headless::{EXIT_ERROR, EXIT_VALID};

/// Arguments for `csv-validate init-spec`.
#[derive(Debug, Clone, Args)]
#[command(about = "Infer a starter *_Spec.json file from a sample CSV/delimited file.")]
pub struct InitSpecArgs {
    /// Path to the sample delimited input file.
    #[arg(long, value_name = "path")]
    pub file: PathBuf,

    /// Override inferred fileType (defaults to sanitized filename stem).
    #[arg(long, value_name = "name")]
    pub file_type: Option<String>,

    /// Override auto-detected delimiter (supports '\t' for tab).
    #[arg(long, value_name = "str")]
    pub delimiter: Option<String>,

    /// Treat the first row as data instead of column headers (generates Column0..N).
    #[arg(long)]
    pub no_header: bool,

    /// Force RFC-4180 CSV quote parsing during inference.
    #[arg(long)]
    pub quoting: bool,

    /// Cap the number of data rows inspected during type inference (>= 1).
    #[arg(long, value_name = "N")]
    pub max_rows: Option<usize>,

    /// Omit observed minLength and maxLength bounds from generated columns.
    #[arg(long)]
    pub no_length_bounds: bool,

    /// Default columns to isNullable: true even when no empty values were observed.
    #[arg(long)]
    pub nullable_default: bool,

    /// Infer allowedValues for string columns with at most N distinct non-empty values (>= 1).
    #[arg(long, value_name = "N")]
    pub infer_allowed_values: Option<usize>,

    /// Set mapByHeader: true on the generated specification (requires header row).
    #[arg(long)]
    pub map_by_header: bool,

    /// Set hasFooter: true on the generated specification.
    #[arg(long)]
    pub has_footer: bool,

    /// Open generated JSON in $VISUAL / $EDITOR and validate edits before writing output.
    #[arg(long)]
    pub edit: bool,

    /// Write the generated specification JSON to this file instead of stdout.
    #[arg(long, value_name = "path")]
    pub output: Option<PathBuf>,
}

/// Executes `csv-validate init-spec`, writing JSON to `args.output` or `output` (`stdout`)
/// and errors to `diagnostics` (`stderr`).
pub fn run_init_spec(
    args: &InitSpecArgs,
    output: &mut dyn Write,
    diagnostics: &mut dyn Write,
) -> i32 {
    run_init_spec_with_editor(args, None, output, diagnostics)
}

fn run_init_spec_with_editor(
    args: &InitSpecArgs,
    editor_override: Option<&str>,
    output: &mut dyn Write,
    diagnostics: &mut dyn Write,
) -> i32 {
    if !args.file.exists() {
        let _ = writeln!(
            diagnostics,
            "Error: File not found: {}",
            args.file.display()
        );
        return EXIT_ERROR;
    }

    if args.max_rows == Some(0) {
        let _ = writeln!(
            diagnostics,
            "Error: Invalid value '0' for '--max-rows': must be a positive integer (>= 1)."
        );
        return EXIT_ERROR;
    }

    if args.infer_allowed_values == Some(0) {
        let _ = writeln!(
            diagnostics,
            "Error: Invalid value '0' for '--infer-allowed-values': must be a positive integer (>= 1)."
        );
        return EXIT_ERROR;
    }

    if args.map_by_header && args.no_header {
        let _ = writeln!(
            diagnostics,
            "Error: '--map-by-header' cannot be used with '--no-header'."
        );
        return EXIT_ERROR;
    }

    let delimiter = args.delimiter.as_deref().map(unescape_delimiter);
    let options = SpecInferOptions {
        file_type: args.file_type.clone(),
        delimiter,
        header_line: !args.no_header,
        quoting: args.quoting.then_some(true),
        max_rows: args.max_rows,
        include_length_bounds: !args.no_length_bounds,
        default_nullable: args.nullable_default,
        infer_allowed_values_max_distinct: args.infer_allowed_values,
        map_by_header: args.map_by_header,
        has_footer: args.has_footer,
    };

    let inferred = match infer_spec_from_file(&args.file, &options) {
        Ok(cfg) => cfg,
        Err(err) => {
            let _ = writeln!(diagnostics, "Error: {err}");
            return EXIT_ERROR;
        }
    };

    let mut json = match format_inferred_spec_json(&inferred, Some("./spec.schema.json")) {
        Ok(j) => j,
        Err(err) => {
            let _ = writeln!(
                diagnostics,
                "Error serializing inferred specification: {err}"
            );
            return EXIT_ERROR;
        }
    };

    if args.edit {
        json = match edit_spec_in_editor(&json, editor_override, diagnostics) {
            Ok(edited) => edited,
            Err(()) => return EXIT_ERROR,
        };
    }

    if let Some(out_path) = &args.output {
        if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty())
            && let Err(err) = fs::create_dir_all(parent)
        {
            let _ = writeln!(
                diagnostics,
                "Error creating output directory '{}': {err}",
                parent.display()
            );
            return EXIT_ERROR;
        }
        if let Err(err) = fs::write(out_path, &json) {
            let _ = writeln!(
                diagnostics,
                "Error writing output file '{}': {err}",
                out_path.display()
            );
            return EXIT_ERROR;
        }
    } else {
        if let Err(err) = write!(output, "{json}") {
            let _ = writeln!(diagnostics, "Error writing to stdout: {err}");
            return EXIT_ERROR;
        }
        let _ = output.flush();
    }

    EXIT_VALID
}

struct TempSpecFile(PathBuf);

impl Drop for TempSpecFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn edit_spec_in_editor(
    initial_json: &str,
    editor_override: Option<&str>,
    diagnostics: &mut dyn Write,
) -> Result<String, ()> {
    let editor_cmd = resolve_editor_command(editor_override).ok_or_else(|| {
        let _ = writeln!(
            diagnostics,
            "Error: '--edit' requires VISUAL or EDITOR to be set."
        );
    })?;

    let (program, extra_args) = parse_editor_command(&editor_cmd).ok_or_else(|| {
        let _ = writeln!(diagnostics, "Error: Invalid editor command '{editor_cmd}'.");
    })?;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp_path = std::env::temp_dir().join(format!(
        "csv-validate-init-spec-{}-{nanos}.json",
        std::process::id()
    ));
    let _guard = TempSpecFile(temp_path.clone());

    if let Err(err) = fs::write(&temp_path, initial_json) {
        let _ = writeln!(
            diagnostics,
            "Error creating temporary spec file '{}': {err}",
            temp_path.display()
        );
        return Err(());
    }

    let status = match Command::new(&program)
        .args(&extra_args)
        .arg(&temp_path)
        .status()
    {
        Ok(s) => s,
        Err(err) => {
            let _ = writeln!(diagnostics, "Error launching editor '{program}': {err}");
            return Err(());
        }
    };

    if !status.success() {
        let _ = writeln!(
            diagnostics,
            "Error: Editor '{program}' exited with non-zero status ({status})."
        );
        return Err(());
    }

    let edited = match fs::read_to_string(&temp_path) {
        Ok(content) => content,
        Err(err) => {
            let _ = writeln!(
                diagnostics,
                "Error reading edited specification '{}': {err}",
                temp_path.display()
            );
            return Err(());
        }
    };

    if let Err(errors) = parse_and_validate_spec_json(&edited) {
        let _ = writeln!(
            diagnostics,
            "Error: Edited specification failed validation:"
        );
        for err in errors {
            let _ = writeln!(diagnostics, "  - {err}");
        }
        return Err(());
    }

    Ok(edited)
}

fn resolve_editor_command(editor_override: Option<&str>) -> Option<String> {
    if let Some(cmd) = editor_override.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(cmd.to_string());
    }
    for var in ["VISUAL", "EDITOR"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn parse_editor_command(raw: &str) -> Option<(String, Vec<String>)> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut in_token = false;
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else if ch == '\\' && q == '"' {
                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                }
            } else {
                current.push(ch);
            }
            continue;
        }

        match ch {
            '\'' | '"' => {
                quote = Some(ch);
                in_token = true;
            }
            c if c.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            '\\' => {
                in_token = true;
                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                }
            }
            c => {
                current.push(c);
                in_token = true;
            }
        }
    }

    if quote.is_some() {
        return None;
    }
    if in_token {
        tokens.push(current);
    }

    let mut iter = tokens.into_iter();
    let program = iter.next()?;
    if program.is_empty() {
        return None;
    }
    Some((program, iter.collect()))
}

fn unescape_delimiter(raw: &str) -> String {
    if raw == r"\t" {
        "\t".to_string()
    } else {
        raw.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_args(file: PathBuf) -> InitSpecArgs {
        InitSpecArgs {
            file,
            file_type: None,
            delimiter: None,
            no_header: false,
            quoting: false,
            max_rows: None,
            no_length_bounds: false,
            nullable_default: false,
            infer_allowed_values: None,
            map_by_header: false,
            has_footer: false,
            edit: false,
            output: None,
        }
    }

    #[test]
    fn run_init_spec_writes_json_to_stdout_and_supports_tab_unescape() {
        let dir = tempfile::tempdir().unwrap();
        let tsv = dir.path().join("sample.tsv");
        fs::write(&tsv, "Id\tActive\n1\ttrue\n2\tfalse\n").unwrap();

        let args = InitSpecArgs {
            file_type: Some("custom".into()),
            delimiter: Some(r"\t".into()),
            ..base_args(tsv)
        };

        let mut out = Vec::new();
        let mut diag = Vec::new();
        let code = run_init_spec(&args, &mut out, &mut diag);
        assert_eq!(code, EXIT_VALID);
        assert!(diag.is_empty());

        let parsed: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(parsed["$schema"], "./spec.schema.json");
        assert_eq!(parsed["fileType"], "custom");
        assert_eq!(parsed["delimiter"], "\t");
        assert_eq!(parsed["validationConfigs"][0]["type"], "int");
        assert_eq!(parsed["validationConfigs"][1]["type"], "bool");
    }

    #[test]
    fn run_init_spec_writes_output_file_and_handles_errors() {
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("data.csv");
        fs::write(&csv, "Name\nAlice\n").unwrap();

        let out_file = dir.path().join("nested/Data_Spec.json");
        let args = InitSpecArgs {
            output: Some(out_file.clone()),
            ..base_args(csv.clone())
        };

        let mut out = Vec::new();
        let mut diag = Vec::new();
        assert_eq!(run_init_spec(&args, &mut out, &mut diag), EXIT_VALID);
        assert!(out.is_empty());
        assert!(out_file.is_file());

        // Missing file -> EXIT_ERROR
        let missing_args = InitSpecArgs {
            file: dir.path().join("missing.csv"),
            ..args.clone()
        };
        let mut diag_missing = Vec::new();
        assert_eq!(
            run_init_spec(&missing_args, &mut Vec::new(), &mut diag_missing),
            EXIT_ERROR
        );
        assert!(
            String::from_utf8(diag_missing)
                .unwrap()
                .contains("File not found")
        );

        // --max-rows 0 -> EXIT_ERROR
        let zero_args = InitSpecArgs {
            file: csv.clone(),
            max_rows: Some(0),
            ..args.clone()
        };
        let mut diag_zero = Vec::new();
        assert_eq!(
            run_init_spec(&zero_args, &mut Vec::new(), &mut diag_zero),
            EXIT_ERROR
        );
        assert!(String::from_utf8(diag_zero).unwrap().contains("--max-rows"));

        // --infer-allowed-values 0 -> EXIT_ERROR
        let zero_enum = InitSpecArgs {
            file: csv.clone(),
            infer_allowed_values: Some(0),
            ..args.clone()
        };
        let mut diag_enum = Vec::new();
        assert_eq!(
            run_init_spec(&zero_enum, &mut Vec::new(), &mut diag_enum),
            EXIT_ERROR
        );
        assert!(
            String::from_utf8(diag_enum)
                .unwrap()
                .contains("--infer-allowed-values")
        );

        // --map-by-header + --no-header -> EXIT_ERROR
        let bad_map = InitSpecArgs {
            file: csv.clone(),
            map_by_header: true,
            no_header: true,
            ..args.clone()
        };
        let mut diag_map = Vec::new();
        assert_eq!(
            run_init_spec(&bad_map, &mut Vec::new(), &mut diag_map),
            EXIT_ERROR
        );
        assert!(
            String::from_utf8(diag_map)
                .unwrap()
                .contains("--map-by-header")
        );

        // Unwritable output directory -> EXIT_ERROR
        let bad_out = InitSpecArgs {
            file: csv,
            output: Some(dir.path().join("data.csv/sub.json")),
            ..args
        };
        let mut diag_out = Vec::new();
        assert_eq!(
            run_init_spec(&bad_out, &mut Vec::new(), &mut diag_out),
            EXIT_ERROR
        );
        assert!(
            String::from_utf8(diag_out)
                .unwrap()
                .contains("Error creating output directory")
        );
    }

    #[test]
    fn run_init_spec_applies_template_default_flags() {
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("events.csv");
        fs::write(&csv, "Status,Note\nOpen,hello\nClosed,world\nOpen,again\n").unwrap();

        let args = InitSpecArgs {
            no_length_bounds: true,
            nullable_default: true,
            infer_allowed_values: Some(2),
            map_by_header: true,
            has_footer: true,
            ..base_args(csv)
        };

        let mut out = Vec::new();
        let mut diag = Vec::new();
        assert_eq!(run_init_spec(&args, &mut out, &mut diag), EXIT_VALID);
        assert!(diag.is_empty());

        let parsed: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(parsed["mapByHeader"], true);
        assert_eq!(parsed["hasFooter"], true);
        let status = &parsed["validationConfigs"][0];
        assert_eq!(status["isNullable"], true);
        assert!(status.get("minLength").is_none());
        assert!(status.get("maxLength").is_none());
        assert_eq!(
            status["allowedValues"],
            serde_json::json!(["Closed", "Open"])
        );
        let note = &parsed["validationConfigs"][1];
        assert_eq!(note["isNullable"], true);
        assert!(note.get("allowedValues").is_none());
    }

    #[test]
    fn parse_editor_command_handles_args_and_quotes() {
        assert_eq!(
            parse_editor_command("nano"),
            Some(("nano".to_string(), vec![]))
        );
        assert_eq!(
            parse_editor_command("code --wait"),
            Some(("code".to_string(), vec!["--wait".to_string()]))
        );
        assert_eq!(
            parse_editor_command(r#""/Applications/My Editor/ed" -w --new"#),
            Some((
                "/Applications/My Editor/ed".to_string(),
                vec!["-w".to_string(), "--new".to_string()]
            ))
        );
        assert_eq!(parse_editor_command(""), None);
        assert_eq!(parse_editor_command(r#""unclosed"#), None);
    }

    #[cfg(unix)]
    #[test]
    fn run_init_spec_edit_validates_editor_output() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("items.csv");
        fs::write(&csv, "Id,Status\n1,Open\n").unwrap();

        // Valid editor script: rewrites fileType to "edited_items"
        let valid_editor = dir.path().join("valid-editor.sh");
        fs::write(
            &valid_editor,
            "#!/bin/sh\nsed 's/\"fileType\": \"items\"/\"fileType\": \"edited_items\"/' \"$1\" > \"$1.tmp\" && mv \"$1.tmp\" \"$1\"\n",
        )
        .unwrap();
        let mut perms = fs::metadata(&valid_editor).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&valid_editor, perms).unwrap();

        let out_valid = dir.path().join("Edited_Spec.json");
        let args_valid = InitSpecArgs {
            edit: true,
            output: Some(out_valid.clone()),
            ..base_args(csv.clone())
        };
        let mut diag_ok = Vec::new();
        assert_eq!(
            run_init_spec_with_editor(
                &args_valid,
                Some(valid_editor.to_str().unwrap()),
                &mut Vec::new(),
                &mut diag_ok,
            ),
            EXIT_VALID
        );
        assert!(diag_ok.is_empty());
        let saved: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&out_valid).unwrap()).unwrap();
        assert_eq!(saved["fileType"], "edited_items");

        // Invalid editor script: injects unsupported type "bogustype"
        let invalid_editor = dir.path().join("invalid-editor.sh");
        fs::write(
            &invalid_editor,
            "#!/bin/sh\nsed 's/\"type\": \"int\"/\"type\": \"bogustype\"/' \"$1\" > \"$1.tmp\" && mv \"$1.tmp\" \"$1\"\n",
        )
        .unwrap();
        let mut perms2 = fs::metadata(&invalid_editor).unwrap().permissions();
        perms2.set_mode(0o755);
        fs::set_permissions(&invalid_editor, perms2).unwrap();

        let out_invalid = dir.path().join("ShouldNotExist_Spec.json");
        let args_invalid = InitSpecArgs {
            edit: true,
            output: Some(out_invalid.clone()),
            ..base_args(csv)
        };
        let mut diag_bad = Vec::new();
        assert_eq!(
            run_init_spec_with_editor(
                &args_invalid,
                Some(invalid_editor.to_str().unwrap()),
                &mut Vec::new(),
                &mut diag_bad,
            ),
            EXIT_ERROR
        );
        assert!(!out_invalid.exists());
        let bad_msg = String::from_utf8(diag_bad).unwrap();
        assert!(bad_msg.contains("Edited specification failed validation"));
        assert!(bad_msg.contains("unsupported type 'bogustype'"));

        // Missing editor override with cleared env
        let args_no_ed = InitSpecArgs {
            edit: true,
            ..base_args(dir.path().join("items.csv"))
        };
        let mut diag_empty = Vec::new();
        assert_eq!(
            run_init_spec_with_editor(&args_no_ed, Some("   "), &mut Vec::new(), &mut diag_empty),
            EXIT_ERROR
        );
    }
}
