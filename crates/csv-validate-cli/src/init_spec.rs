use std::fs;
use std::io::Write;
use std::path::PathBuf;

use clap::Args;
use csv_validate_core::{SpecInferOptions, format_inferred_spec_json, infer_spec_from_file};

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

    let delimiter = args.delimiter.as_deref().map(unescape_delimiter);
    let options = SpecInferOptions {
        file_type: args.file_type.clone(),
        delimiter,
        header_line: !args.no_header,
        quoting: args.quoting.then_some(true),
        max_rows: args.max_rows,
    };

    let inferred = match infer_spec_from_file(&args.file, &options) {
        Ok(cfg) => cfg,
        Err(err) => {
            let _ = writeln!(diagnostics, "Error: {err}");
            return EXIT_ERROR;
        }
    };

    let json = match format_inferred_spec_json(&inferred, Some("./spec.schema.json")) {
        Ok(j) => j,
        Err(err) => {
            let _ = writeln!(
                diagnostics,
                "Error serializing inferred specification: {err}"
            );
            return EXIT_ERROR;
        }
    };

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

    #[test]
    fn run_init_spec_writes_json_to_stdout_and_supports_tab_unescape() {
        let dir = tempfile::tempdir().unwrap();
        let tsv = dir.path().join("sample.tsv");
        fs::write(&tsv, "Id\tActive\n1\ttrue\n2\tfalse\n").unwrap();

        let args = InitSpecArgs {
            file: tsv,
            file_type: Some("custom".into()),
            delimiter: Some(r"\t".into()),
            no_header: false,
            quoting: false,
            max_rows: None,
            output: None,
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
            file: csv.clone(),
            file_type: None,
            delimiter: None,
            no_header: false,
            quoting: false,
            max_rows: None,
            output: Some(out_file.clone()),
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
}
