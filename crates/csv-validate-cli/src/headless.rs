use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use csv_validate_core::{
    CURRENT_SCHEMA_VERSION, SpecDescriptor, SpecListReport, SpecificationSelector, TemplateEntry,
    TemplateStatus, ValidationOptions, ValidationReport, ValidatorService,
};
use serde::Serialize;

use crate::show_spec::format_templates_table;

/// Exit code when all validated lines are valid (or `--list-specs` / `--help-headless` succeeds).
pub const EXIT_VALID: i32 = 0;
/// Exit code when validation completes but one or more lines failed validation.
pub const EXIT_INVALID: i32 = 1;
/// Exit code when usage arguments are invalid or an I/O / specification error occurs.
pub const EXIT_ERROR: i32 = 2;

/// Usage string for headless CLI invocations.
pub const USAGE: &str = "\
Headless usage:
  csv-validate --list-specs [--all] [--format json|text] [--spec-dir <dir>] [--output <path>]
  csv-validate show-spec <fileType> [--spec-dir <dir>] [--format text|json] [--output <path>]
  csv-validate --spec <fileType> --file <path> [--spec-dir <dir>] [--config <path>] [--output <path>] [--max-errors <N>] [--quoting] [--map-by-header]
  csv-validate init-spec --file <sample.csv> [--file-type <name>] [--delimiter <str>] [--no-header] [--quoting] [--max-rows <N>] [--no-length-bounds] [--nullable-default] [--infer-allowed-values <N>] [--map-by-header] [--has-footer] [--edit] [--output <path>]

Exit codes: 0 = all lines valid, 1 = validation errors found, 2 = usage or runtime error.";

/// Supported CLI subcommands.
#[derive(Debug, Subcommand)]
pub enum CliSubcommand {
    /// Infer a starter *_Spec.json file from a sample CSV/delimited file.
    InitSpec(crate::init_spec::InitSpecArgs),
    /// Display the full configuration and rules for a single specification template.
    ShowSpec(crate::show_spec::ShowSpecArgs),
}

/// Declarative CLI metadata used for `--help` and `--version` output.
#[derive(Debug, Parser)]
#[command(
    name = "csv-validate",
    version,
    about = "Validate delimited files (CSV, TSV, pipe-delimited) against JSON specifications."
)]
pub struct CliArgs {
    /// Emit the list of available specifications (with column definitions) as JSON.
    #[arg(long)]
    pub list_specs: bool,

    /// Include empty (0-column) and invalid specification templates when listing specs.
    #[arg(long)]
    pub all: bool,

    /// Output format for `--list-specs`: 'json' (default) or 'text'.
    #[arg(long, value_name = "format")]
    pub format: Option<String>,

    /// Specification fileType to validate against (e.g. account, transactions).
    #[arg(long, value_name = "fileType")]
    pub spec: Option<String>,

    /// Path to the delimited input file to validate.
    #[arg(long, value_name = "path")]
    pub file: Option<PathBuf>,

    /// Optional override for the Specifications directory.
    #[arg(long, value_name = "dir")]
    pub spec_dir: Option<PathBuf>,

    /// Optional path to write the JSON payload to instead of stdout.
    #[arg(long, value_name = "path")]
    pub output: Option<PathBuf>,

    /// Print headless usage information to stderr.
    #[arg(long)]
    pub help_headless: bool,

    /// Stop validating after recording N invalid lines (marks stats.truncated = true).
    #[arg(long, value_name = "N")]
    pub max_errors: Option<usize>,

    /// Force RFC-4180 CSV quote parsing (overrides specification quoting setting).
    #[arg(long)]
    pub quoting: bool,

    /// Map data columns by header name instead of fixed index (requires headerLine: true).
    #[arg(long)]
    pub map_by_header: bool,

    /// Optional path to appsettings.json or TOML configuration file.
    #[arg(long, value_name = "path")]
    pub config: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<CliSubcommand>,
}

/// The command requested by a non-interactive (headless) invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadlessCommand {
    /// No headless flags were supplied — fall back to the interactive terminal workflow.
    None,
    /// Emit the list of available specifications as JSON.
    ListSpecs,
    /// Validate a single file against a named specification and emit a JSON report.
    Validate,
    /// Print headless usage information.
    Help,
}

/// Parsed non-interactive command line options matching `validator/Headless/HeadlessOptions.cs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadlessOptions {
    pub command: HeadlessCommand,
    pub spec: Option<String>,
    pub file_path: Option<String>,
    pub spec_directory: Option<String>,
    pub output_path: Option<String>,
    pub max_errors: Option<usize>,
    pub quoting: bool,
    pub map_by_header: bool,
    pub include_all: bool,
    pub format: Option<String>,
    pub error: Option<String>,
}

impl Default for HeadlessOptions {
    fn default() -> Self {
        Self {
            command: HeadlessCommand::None,
            spec: None,
            file_path: None,
            spec_directory: None,
            output_path: None,
            max_errors: None,
            quoting: false,
            map_by_header: false,
            include_all: false,
            format: None,
            error: None,
        }
    }
}

impl HeadlessOptions {
    pub fn is_headless(&self) -> bool {
        self.command != HeadlessCommand::None
    }

    /// Parses raw process arguments (excluding argv[0]). Unknown arguments are ignored so
    /// host/settings arguments (e.g. `--environment`, `--config`) do not break parsing.
    pub fn parse<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let args: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
        let mut options = Self::default();
        if args.is_empty() {
            return options;
        }

        let mut list_specs = false;
        let mut help = false;
        let mut i = 0;

        while i < args.len() {
            let arg = args[i].as_str();
            match arg {
                "--list-specs" => list_specs = true,
                "--help-headless" => help = true,
                "--spec" => options.spec = read_value(&args, &mut i, "--spec", &mut options.error),
                "--file" => {
                    options.file_path = read_value(&args, &mut i, "--file", &mut options.error);
                }
                "--spec-dir" => {
                    options.spec_directory =
                        read_value(&args, &mut i, "--spec-dir", &mut options.error);
                }
                "--config" => {
                    // Handled separately in main.rs for both interactive and headless modes;
                    // skip its value so it is not misread as another flag.
                    if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                        i += 1;
                    }
                }
                "--output" => {
                    options.output_path = read_value(&args, &mut i, "--output", &mut options.error);
                }
                "--max-errors" => {
                    if let Some(raw) = read_value(&args, &mut i, "--max-errors", &mut options.error)
                    {
                        match raw.parse::<usize>() {
                            Ok(n) if n >= 1 => options.max_errors = Some(n),
                            _ => {
                                if options.error.is_none() {
                                    options.error = Some(format!(
                                        "Invalid value '{raw}' for '--max-errors': must be a positive integer (>= 1)."
                                    ));
                                }
                            }
                        }
                    }
                }
                "--quoting" => options.quoting = true,
                "--map-by-header" => options.map_by_header = true,
                "--all" => options.include_all = true,
                "--format" => {
                    if let Some(raw) = read_value(&args, &mut i, "--format", &mut options.error) {
                        let norm = raw.trim().to_ascii_lowercase();
                        if norm == "json" || norm == "text" {
                            options.format = Some(norm);
                        } else if options.error.is_none() {
                            options.error = Some(format!(
                                "Invalid value '{raw}' for '--format': expected 'json' or 'text'."
                            ));
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }

        if help {
            options.command = HeadlessCommand::Help;
        } else if list_specs {
            options.command = HeadlessCommand::ListSpecs;
        } else if options.spec.is_some()
            || options.file_path.is_some()
            || (options.error.is_some()
                && options.spec_directory.is_none()
                && options.output_path.is_none())
        {
            options.command = HeadlessCommand::Validate;
            if options.error.is_none()
                && options.spec.as_deref().is_none_or(|s| s.trim().is_empty())
            {
                options.error = Some("Missing required argument '--spec <fileType>'.".into());
            } else if options.error.is_none()
                && options
                    .file_path
                    .as_deref()
                    .is_none_or(|s| s.trim().is_empty())
            {
                options.error = Some("Missing required argument '--file <path>'.".into());
            }
        } else if options.spec_directory.is_some()
            || options.output_path.is_some()
            || options.max_errors.is_some()
            || options.quoting
            || options.map_by_header
            || options.include_all
            || options.format.is_some()
        {
            options.command = HeadlessCommand::Help;
            if options.error.is_none() {
                options.error = Some(
                    "No headless command supplied. Use '--list-specs' or '--spec <fileType> --file <path>'."
                        .into(),
                );
            }
        }

        options
    }
}

fn read_value(
    args: &[String],
    i: &mut usize,
    flag: &str,
    error: &mut Option<String>,
) -> Option<String> {
    if *i + 1 >= args.len() || args[*i + 1].starts_with("--") {
        if error.is_none() {
            *error = Some(format!("Missing value for '{flag}'."));
        }
        return None;
    }
    *i += 1;
    Some(args[*i].clone())
}

/// Non-interactive runner emitting JSON payloads to `output` (or `--output`) and
/// diagnostics to `diagnostics` (`stderr`).
pub struct HeadlessRunner<'a> {
    validator_service: ValidatorService,
    selector: SpecificationSelector,
    output: &'a mut dyn Write,
    diagnostics: &'a mut dyn Write,
    spec_directory: Option<String>,
}

impl<'a> HeadlessRunner<'a> {
    pub fn new(
        validator_service: ValidatorService,
        selector: SpecificationSelector,
        output: &'a mut dyn Write,
        diagnostics: &'a mut dyn Write,
        spec_directory: Option<String>,
    ) -> Self {
        Self {
            validator_service,
            selector,
            output,
            diagnostics,
            spec_directory,
        }
    }

    /// Executes the parsed headless command and returns the process exit code (`0`, `1`, or `2`).
    pub fn run(&mut self, options: &HeadlessOptions) -> i32 {
        if options.command == HeadlessCommand::Help {
            if let Some(err) = &options.error {
                let _ = writeln!(self.diagnostics, "Error: {err}");
            }
            let _ = writeln!(self.diagnostics, "{USAGE}");
            return if options.error.is_none() {
                EXIT_VALID
            } else {
                EXIT_ERROR
            };
        }

        if let Some(err) = &options.error {
            let payload = failure_report(options, err.clone());
            return self.emit_report(options, &payload, EXIT_ERROR);
        }

        match options.command {
            HeadlessCommand::ListSpecs => self.list_specs(options),
            HeadlessCommand::Validate => self.validate(options),
            _ => EXIT_ERROR,
        }
    }

    fn list_specs(&mut self, options: &HeadlessOptions) -> i32 {
        let format = options.format.as_deref().unwrap_or("json");
        if format == "text" {
            let templates: Vec<TemplateEntry> = self
                .selector
                .list_all_templates()
                .iter()
                .filter(|t| options.include_all || t.status == TemplateStatus::Valid)
                .cloned()
                .collect();
            let table = format_templates_table(&templates, self.spec_directory.as_deref());
            return self.emit_text(options, &table, EXIT_VALID);
        }

        if options.include_all {
            #[derive(Serialize)]
            #[serde(rename_all = "camelCase")]
            struct AllTemplatesReport {
                schema_version: u32,
                spec_directory: Option<String>,
                templates: Vec<TemplateEntry>,
            }
            let report = AllTemplatesReport {
                schema_version: CURRENT_SCHEMA_VERSION,
                spec_directory: self.spec_directory.clone(),
                templates: self.selector.list_all_templates().to_vec(),
            };
            return self.emit_payload(options, &report, None, EXIT_VALID);
        }

        let mut specs: Vec<SpecDescriptor> = self
            .selector
            .get_available_file_types()
            .into_iter()
            .filter_map(|ft| self.selector.get_file_config(&ft))
            .map(|cfg| {
                SpecDescriptor::from_file_config(cfg, self.selector.source_path_for(&cfg.file_type))
            })
            .collect();

        specs.sort_by(|a, b| {
            a.file_type
                .to_lowercase()
                .cmp(&b.file_type.to_lowercase())
                .then_with(|| a.file_type.cmp(&b.file_type))
        });

        let report = SpecListReport {
            schema_version: CURRENT_SCHEMA_VERSION,
            spec_directory: self.spec_directory.clone(),
            specs,
        };
        self.emit_payload(options, &report, None, EXIT_VALID)
    }

    fn emit_text(&mut self, options: &HeadlessOptions, text: &str, exit_code: i32) -> i32 {
        if let Some(out_path) = options
            .output_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
        {
            let full = std::path::absolute(Path::new(out_path))
                .unwrap_or_else(|_| PathBuf::from(out_path));
            if let Some(parent) = full.parent()
                && !parent.as_os_str().is_empty()
                && let Err(err) = fs::create_dir_all(parent)
            {
                let _ = writeln!(self.diagnostics, "Error writing output file: {err}");
                return EXIT_ERROR;
            }
            if let Err(err) = fs::write(&full, text) {
                let _ = writeln!(self.diagnostics, "Error writing output file: {err}");
                return EXIT_ERROR;
            }
        } else {
            let _ = write!(self.output, "{text}");
            let _ = self.output.flush();
        }
        exit_code
    }

    fn validate(&mut self, options: &HeadlessOptions) -> i32 {
        let raw_file = options.file_path.as_deref().unwrap_or_default();
        let file_path =
            std::path::absolute(Path::new(raw_file)).unwrap_or_else(|_| PathBuf::from(raw_file));

        if !file_path.exists() {
            let payload =
                failure_report(options, format!("File not found: {}", file_path.display()));
            return self.emit_report(options, &payload, EXIT_ERROR);
        }

        let spec_name = options.spec.as_deref().unwrap_or_default();
        let Some(config) = self.selector.get_file_config(spec_name).cloned() else {
            let available = self.selector.get_available_file_types().join(", ");
            let payload = failure_report(
                options,
                format!("Unknown specification '{spec_name}'. Available: {available}"),
            );
            return self.emit_report(options, &payload, EXIT_ERROR);
        };

        if config.validation_configs.is_empty() {
            let payload = failure_report(
                options,
                format!("Specification '{spec_name}' has no column definitions."),
            );
            return self.emit_report(options, &payload, EXIT_ERROR);
        }

        let validation_options = ValidationOptions {
            max_errors: options.max_errors,
            quoting_override: options.quoting.then_some(true),
            map_by_header_override: options.map_by_header.then_some(true),
        };

        match self.validator_service.validate_file_report_with_options(
            &file_path,
            &config,
            &validation_options,
            None,
            None,
        ) {
            Ok(report) => {
                let invalid = report.stats.as_ref().map_or(0, |s| s.invalid_lines);
                let exit = if invalid > 0 {
                    EXIT_INVALID
                } else {
                    EXIT_VALID
                };
                self.emit_report(options, &report, exit)
            }
            Err(err) => {
                let msg = if err.kind() == std::io::ErrorKind::InvalidInput {
                    err.to_string()
                } else {
                    format!("Unable to read file: {err}")
                };
                let payload = failure_report(options, msg);
                self.emit_report(options, &payload, EXIT_ERROR)
            }
        }
    }

    fn emit_report(
        &mut self,
        options: &HeadlessOptions,
        report: &ValidationReport,
        exit_code: i32,
    ) -> i32 {
        let diag_err = if !report.success {
            report.error.as_deref()
        } else {
            None
        };
        self.emit_payload(options, report, diag_err, exit_code)
    }

    fn emit_payload<T: Serialize>(
        &mut self,
        options: &HeadlessOptions,
        payload: &T,
        diagnostic_error: Option<&str>,
        exit_code: i32,
    ) -> i32 {
        let json = match serde_json::to_string_pretty(payload) {
            Ok(j) => j,
            Err(err) => {
                let _ = writeln!(self.diagnostics, "Error serializing JSON output: {err}");
                return EXIT_ERROR;
            }
        };

        if let Some(out_path) = options
            .output_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
        {
            let target = Path::new(out_path);
            if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty())
                && let Err(err) = fs::create_dir_all(parent)
            {
                let _ = writeln!(
                    self.diagnostics,
                    "Error creating output directory '{}': {err}",
                    parent.display()
                );
                return EXIT_ERROR;
            }
            if let Err(err) = fs::write(target, &json) {
                let _ = writeln!(
                    self.diagnostics,
                    "Error writing output file '{}': {err}",
                    target.display()
                );
                return EXIT_ERROR;
            }
        } else {
            if let Err(err) = writeln!(self.output, "{json}") {
                let _ = writeln!(self.diagnostics, "Error writing to stdout: {err}");
                return EXIT_ERROR;
            }
            let _ = self.output.flush();
        }

        if let Some(err) = diagnostic_error {
            let _ = writeln!(self.diagnostics, "Error: {err}");
        }

        exit_code
    }
}

fn failure_report(options: &HeadlessOptions, error: String) -> ValidationReport {
    ValidationReport {
        schema_version: CURRENT_SCHEMA_VERSION,
        success: false,
        error: Some(error),
        spec: options.spec.clone(),
        file_path: options.file_path.clone(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_no_args_returns_interactive_mode() {
        let opts = HeadlessOptions::parse::<[&str; 0], &str>([]);
        assert!(!opts.is_headless());
        assert_eq!(opts.command, HeadlessCommand::None);
        assert!(opts.error.is_none());
    }

    #[test]
    fn parse_unrelated_host_args_returns_interactive_mode() {
        let opts = HeadlessOptions::parse(["--environment", "Development"]);
        assert!(!opts.is_headless());
        assert_eq!(opts.command, HeadlessCommand::None);
    }

    #[test]
    fn parse_list_specs_returns_list_command() {
        let opts = HeadlessOptions::parse(["--list-specs", "--spec-dir", "/tmp/specs"]);
        assert_eq!(opts.command, HeadlessCommand::ListSpecs);
        assert_eq!(opts.spec_directory.as_deref(), Some("/tmp/specs"));
        assert!(opts.error.is_none());
    }

    #[test]
    fn parse_spec_and_file_returns_validate_command() {
        let opts = HeadlessOptions::parse([
            "--spec", "account", "--file", "a.csv", "--output", "out.json",
        ]);
        assert_eq!(opts.command, HeadlessCommand::Validate);
        assert_eq!(opts.spec.as_deref(), Some("account"));
        assert_eq!(opts.file_path.as_deref(), Some("a.csv"));
        assert_eq!(opts.output_path.as_deref(), Some("out.json"));
        assert!(opts.error.is_none());
    }

    #[test]
    fn parse_missing_values_sets_error() {
        let cases: &[(&[&str], &str)] = &[
            (&["--spec", "account"], "--file"),
            (&["--file", "a.csv"], "--spec"),
            (&["--spec", "--file", "a.csv"], "--spec"),
            (&["--spec", "account", "--file"], "--file"),
            (&["--spec"], "--spec"),
        ];
        for (args, expected_flag) in cases {
            let opts = HeadlessOptions::parse(*args);
            assert_eq!(opts.command, HeadlessCommand::Validate);
            let err = opts.error.as_deref().expect("error should be set");
            assert!(
                err.contains(expected_flag),
                "expected '{expected_flag}' in error '{err}'"
            );
        }
    }

    #[test]
    fn parse_modifier_without_command_is_usage_error() {
        let opts = HeadlessOptions::parse(["--output", "x.json"]);
        assert_eq!(opts.command, HeadlessCommand::Help);
        assert!(opts.error.is_some());
    }

    #[test]
    fn parse_help_headless_sets_help_without_error() {
        let opts = HeadlessOptions::parse(["--help-headless"]);
        assert_eq!(opts.command, HeadlessCommand::Help);
        assert!(opts.error.is_none());
    }

    #[test]
    fn parse_max_errors_and_quoting_flags() {
        let opts = HeadlessOptions::parse([
            "--spec",
            "account",
            "--file",
            "a.csv",
            "--max-errors",
            "25",
            "--quoting",
        ]);
        assert_eq!(opts.command, HeadlessCommand::Validate);
        assert_eq!(opts.max_errors, Some(25));
        assert!(opts.quoting);
        assert!(opts.error.is_none());

        for bad in ["0", "abc", "-5"] {
            let err_opts = HeadlessOptions::parse([
                "--spec",
                "account",
                "--file",
                "a.csv",
                "--max-errors",
                bad,
            ]);
            assert_eq!(err_opts.command, HeadlessCommand::Validate);
            assert!(
                err_opts.error.as_deref().unwrap().contains("--max-errors"),
                "bad value '{bad}' should set error"
            );
        }

        let quoting_only = HeadlessOptions::parse(["--quoting"]);
        assert_eq!(quoting_only.command, HeadlessCommand::Help);
        assert!(quoting_only.error.is_some());
    }

    #[test]
    fn parse_map_by_header_flag() {
        let opts =
            HeadlessOptions::parse(["--spec", "account", "--file", "a.csv", "--map-by-header"]);
        assert_eq!(opts.command, HeadlessCommand::Validate);
        assert!(opts.map_by_header);
        assert!(opts.error.is_none());

        let map_only = HeadlessOptions::parse(["--map-by-header"]);
        assert_eq!(map_only.command, HeadlessCommand::Help);
        assert!(map_only.error.is_some());
    }

    #[test]
    fn runner_reports_unreadable_file_io_error() {
        let temp = tempfile::tempdir().unwrap();
        let spec_dir = temp.path().join("specs");
        fs::create_dir_all(&spec_dir).unwrap();
        fs::write(
            spec_dir.join("Item_Spec.json"),
            r#"{"fileType":"item","delimiter":",","headerLine":false,"validationConfigs":[{"name":"Id","type":"int","index":0}]}"#,
        )
        .unwrap();

        // Passing a directory as --file satisfies .exists() but fails reading.
        let opts = HeadlessOptions::parse([
            "--spec",
            "item",
            "--file",
            &temp.path().display().to_string(),
        ]);
        let mut out = Vec::new();
        let mut diag = Vec::new();
        let mut runner = HeadlessRunner::new(
            ValidatorService::new(),
            SpecificationSelector::from_directory(&spec_dir),
            &mut out,
            &mut diag,
            None,
        );

        let code = runner.run(&opts);
        assert_eq!(code, EXIT_ERROR);
        let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(json["success"], false);
        assert!(
            json["error"]
                .as_str()
                .unwrap()
                .contains("Unable to read file")
        );
        assert!(
            String::from_utf8(diag)
                .unwrap()
                .contains("Unable to read file")
        );
    }

    #[test]
    fn runner_reports_output_write_errors() {
        let temp = tempfile::tempdir().unwrap();
        let spec_dir = temp.path().join("specs");
        fs::create_dir_all(&spec_dir).unwrap();
        let blocker_file = temp.path().join("blocker");
        fs::write(&blocker_file, "file").unwrap();

        // Case A: --output under a regular file -> Error creating output directory
        let bad_parent = blocker_file.join("report.json");
        let opts_parent = HeadlessOptions::parse([
            "--list-specs",
            "--output",
            &bad_parent.display().to_string(),
        ]);
        let mut out_a = Vec::new();
        let mut diag_a = Vec::new();
        let mut runner_a = HeadlessRunner::new(
            ValidatorService::new(),
            SpecificationSelector::from_directory(&spec_dir),
            &mut out_a,
            &mut diag_a,
            None,
        );
        assert_eq!(runner_a.run(&opts_parent), EXIT_ERROR);
        assert!(
            String::from_utf8(diag_a)
                .unwrap()
                .contains("Error creating output directory")
        );

        // Case B: --output pointing at an existing directory -> Error writing output file
        let opts_dir = HeadlessOptions::parse([
            "--list-specs",
            "--output",
            &temp.path().display().to_string(),
        ]);
        let mut out_b = Vec::new();
        let mut diag_b = Vec::new();
        let mut runner_b = HeadlessRunner::new(
            ValidatorService::new(),
            SpecificationSelector::from_directory(&spec_dir),
            &mut out_b,
            &mut diag_b,
            None,
        );
        assert_eq!(runner_b.run(&opts_dir), EXIT_ERROR);
        assert!(
            String::from_utf8(diag_b)
                .unwrap()
                .contains("Error writing output file")
        );
    }

    #[test]
    fn runner_rejects_zero_column_spec() {
        let temp = tempfile::tempdir().unwrap();
        let spec_dir = temp.path().join("specs");
        fs::create_dir_all(&spec_dir).unwrap();
        fs::write(
            spec_dir.join("Empty_Spec.json"),
            r#"{"fileType":"empty","delimiter":",","headerLine":true,"validationConfigs":[]}"#,
        )
        .unwrap();
        let csv_file = temp.path().join("data.csv");
        fs::write(&csv_file, "a\n").unwrap();

        let opts =
            HeadlessOptions::parse(["--spec", "empty", "--file", &csv_file.display().to_string()]);
        let mut out = Vec::new();
        let mut diag = Vec::new();
        let mut runner = HeadlessRunner::new(
            ValidatorService::new(),
            SpecificationSelector::from_directory(&spec_dir),
            &mut out,
            &mut diag,
            None,
        );

        let code = runner.run(&opts);
        assert_eq!(code, EXIT_ERROR);
        let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(json["success"], false);
        assert!(
            json["error"]
                .as_str()
                .unwrap()
                .contains("has no column definitions")
        );
        assert!(
            String::from_utf8(diag)
                .unwrap()
                .contains("has no column definitions")
        );
    }

    #[test]
    fn runner_handles_help_and_usage_errors() {
        let temp = tempfile::tempdir().unwrap();
        let selector = SpecificationSelector::from_directory(temp.path());

        let mut out_help = Vec::new();
        let mut diag_help = Vec::new();
        let mut runner_help = HeadlessRunner::new(
            ValidatorService::new(),
            selector.clone(),
            &mut out_help,
            &mut diag_help,
            None,
        );
        assert_eq!(
            runner_help.run(&HeadlessOptions::parse(["--help-headless"])),
            EXIT_VALID
        );
        assert!(out_help.is_empty());
        assert!(
            String::from_utf8(diag_help)
                .unwrap()
                .contains("Headless usage:")
        );

        let mut out_err = Vec::new();
        let mut diag_err = Vec::new();
        let mut runner_err = HeadlessRunner::new(
            ValidatorService::new(),
            selector,
            &mut out_err,
            &mut diag_err,
            None,
        );
        assert_eq!(
            runner_err.run(&HeadlessOptions::parse(["--output", "x.json"])),
            EXIT_ERROR
        );
        assert!(out_err.is_empty());
        let diag_text = String::from_utf8(diag_err).unwrap();
        assert!(diag_text.contains("Error:"));
        assert!(diag_text.contains("Headless usage:"));
    }

    #[test]
    fn runner_list_specs_supports_all_and_text_format_and_rejects_bad_format() {
        let temp = tempfile::tempdir().unwrap();
        let spec_dir = temp.path().join("specs");
        fs::create_dir_all(&spec_dir).unwrap();
        fs::write(
            spec_dir.join("Valid_Spec.json"),
            r#"{"fileType":"valid_t","delimiter":"|","headerLine":true,"hasFooter":true,"validationConfigs":[{"name":"Id","type":"int","index":0}]}"#,
        )
        .unwrap();
        fs::write(
            spec_dir.join("Empty_Spec.json"),
            r#"{"fileType":"empty_t","delimiter":",","headerLine":false,"validationConfigs":[]}"#,
        )
        .unwrap();
        fs::write(spec_dir.join("Broken_Spec.json"), "{ bad").unwrap();

        let selector = SpecificationSelector::from_directory(&spec_dir);

        // Default JSON keeps SpecListReport schemaVersion=1 and populates new metadata
        let mut out_default = Vec::new();
        let mut diag_default = Vec::new();
        let mut runner = HeadlessRunner::new(
            ValidatorService::new(),
            selector.clone(),
            &mut out_default,
            &mut diag_default,
            Some(spec_dir.display().to_string()),
        );
        assert_eq!(
            runner.run(&HeadlessOptions::parse(["--list-specs"])),
            EXIT_VALID
        );
        let default_json: serde_json::Value = serde_json::from_slice(&out_default).unwrap();
        assert_eq!(default_json["schemaVersion"], CURRENT_SCHEMA_VERSION);
        assert_eq!(default_json["specs"].as_array().unwrap().len(), 1);
        assert_eq!(default_json["specs"][0]["hasFooter"], true);
        assert_eq!(default_json["specs"][0]["sourceFile"], "Valid_Spec.json");

        // --list-specs --all --format json returns all 3 templates
        let mut out_all_json = Vec::new();
        let mut diag_all_json = Vec::new();
        let mut runner = HeadlessRunner::new(
            ValidatorService::new(),
            selector.clone(),
            &mut out_all_json,
            &mut diag_all_json,
            Some(spec_dir.display().to_string()),
        );
        assert_eq!(
            runner.run(&HeadlessOptions::parse(["--list-specs", "--all"])),
            EXIT_VALID
        );
        let all_json: serde_json::Value = serde_json::from_slice(&out_all_json).unwrap();
        assert_eq!(all_json["schemaVersion"], CURRENT_SCHEMA_VERSION);
        assert_eq!(all_json["templates"].as_array().unwrap().len(), 3);

        // --list-specs --all --format text renders table
        let mut out_text = Vec::new();
        let mut diag_text = Vec::new();
        let mut runner = HeadlessRunner::new(
            ValidatorService::new(),
            selector.clone(),
            &mut out_text,
            &mut diag_text,
            Some(spec_dir.display().to_string()),
        );
        assert_eq!(
            runner.run(&HeadlessOptions::parse([
                "--list-specs",
                "--all",
                "--format",
                "text",
            ])),
            EXIT_VALID
        );
        let text = String::from_utf8(out_text).unwrap();
        assert!(text.contains("Templates: 3 total (1 valid, 1 empty, 1 invalid)"));
        assert!(text.contains("valid_t"));
        assert!(text.contains("empty_t"));
        assert!(text.contains("Broken_Spec"));

        // Invalid --format rejected
        let mut out_bad = Vec::new();
        let mut diag_bad = Vec::new();
        let mut runner = HeadlessRunner::new(
            ValidatorService::new(),
            selector,
            &mut out_bad,
            &mut diag_bad,
            None,
        );
        assert_eq!(
            runner.run(&HeadlessOptions::parse([
                "--list-specs",
                "--format",
                "yaml"
            ])),
            EXIT_ERROR
        );
    }
}
