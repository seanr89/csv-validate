use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use console::style;
use csv_validate_core::{
    FileWriter, RecordResult, SpecificationSelector, Summary, ValidatorService,
};
use dialoguer::theme::ColorfulTheme;
use dialoguer::{Confirm, Select};

use crate::settings::{RunSettings, resolve_directory_path};

/// Interactive prompt abstraction enabling scripted unit tests without a TTY.
pub trait Prompter {
    fn select(&mut self, message: &str, choices: &[String]) -> anyhow::Result<String>;
    fn confirm(&mut self, message: &str) -> anyhow::Result<bool>;
}

/// Terminal prompter implemented with `dialoguer` and `console` (replacing `Spectre.Console`).
#[derive(Default)]
pub struct TerminalPrompter {
    theme: ColorfulTheme,
}

impl TerminalPrompter {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Prompter for TerminalPrompter {
    fn select(&mut self, message: &str, choices: &[String]) -> anyhow::Result<String> {
        let idx = Select::with_theme(&self.theme)
            .with_prompt(message)
            .items(choices)
            .default(0)
            .max_length(10)
            .interact()?;
        let selected = choices[idx].clone();
        println!("You selected {}!", style(&selected).red());
        Ok(selected)
    }

    fn confirm(&mut self, message: &str) -> anyhow::Result<bool> {
        let answer = Confirm::with_theme(&self.theme)
            .with_prompt(message)
            .default(true)
            .interact()?;
        Ok(answer)
    }
}

/// Interactive console workflow mirroring `validator/App.cs`.
pub struct InteractiveApp {
    selector: SpecificationSelector,
    validator_service: ValidatorService,
    file_writer: FileWriter,
    run_settings: RunSettings,
}

impl InteractiveApp {
    pub fn new(
        selector: SpecificationSelector,
        validator_service: ValidatorService,
        file_writer: FileWriter,
        run_settings: RunSettings,
    ) -> Self {
        Self {
            selector,
            validator_service,
            file_writer,
            run_settings,
        }
    }

    /// Runs the interactive specification selection, validation, and export flow.
    pub fn run(&self, prompter: &mut dyn Prompter, output: &mut dyn Write) -> anyhow::Result<()> {
        let available_types = self.selector.get_available_file_types();
        if available_types.is_empty() {
            writeln!(
                output,
                "Error: No valid file specifications with column definitions found."
            )?;
            return Ok(());
        }

        let choice_entries: Vec<(String, String)> = available_types
            .iter()
            .map(|ft| {
                let label = self
                    .selector
                    .get_file_config(ft)
                    .map(format_spec_choice_label)
                    .unwrap_or_else(|| ft.clone());
                (label, ft.clone())
            })
            .collect();
        let choices: Vec<String> = choice_entries
            .iter()
            .map(|(label, _)| label.clone())
            .collect();

        let selected = prompter.select("Select file type", &choices)?;
        let file_type = choice_entries
            .iter()
            .find(|(label, ft)| label == &selected || ft.eq_ignore_ascii_case(&selected))
            .map(|(_, ft)| ft.clone())
            .unwrap_or(selected);
        let Some(file_config) = self.selector.get_file_config(&file_type) else {
            return Ok(());
        };
        if file_config.validation_configs.is_empty() {
            writeln!(
                output,
                "Error: No validation configs found for {file_type} - ending program"
            )?;
            return Ok(());
        }

        let input_dir =
            resolve_directory_path(Some(&self.run_settings.inbox_prefix), "files", true);
        if !input_dir.is_dir() {
            writeln!(
                output,
                "Error: Input directory {} does not exist.",
                input_dir.display()
            )?;
            return Ok(());
        }

        let files = find_matching_csv_files(&input_dir, &file_type);
        if files.is_empty() {
            writeln!(
                output,
                "Error: No files found for {file_type} in {}",
                input_dir.display()
            )?;
            return Ok(());
        }

        let output_dir = resolve_directory_path(
            Some(&self.run_settings.outbox_prefix),
            "files/outputs",
            false,
        );

        for file in files {
            let name = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut summary = Summary::new(0, 0, 0, name);
            let results = match self.validator_service.process_file_with_config(
                &file,
                file_config,
                Some(&mut summary),
            ) {
                Ok(r) => r,
                Err(err) => {
                    writeln!(
                        output,
                        "Error: Unable to process file {}: {err}",
                        file.display()
                    )?;
                    continue;
                }
            };

            let error_count = results.iter().filter(|r| !r.valid).count();
            if error_count > 0 {
                writeln!(output, "File {} has {error_count} errors", file.display())?;
            }

            if prompter.confirm("Do you want to write the results to file?")? {
                let format_choices = vec!["csv".to_string(), "json".to_string()];
                let export_kind = prompter.select("Select file type to write", &format_choices)?;
                if export_kind == "csv" {
                    let skip_header = usize::from(file_config.header_line && !results.is_empty());
                    let records: Vec<RecordResult> = results
                        .iter()
                        .skip(skip_header)
                        .flat_map(|r| r.records().iter().cloned())
                        .collect();
                    self.file_writer.try_write_or_append_records(
                        &records,
                        &format!("{file_type}_results.csv"),
                        Some(&output_dir),
                        "|",
                    )?;
                } else {
                    self.file_writer.write_to_json(
                        &file.to_string_lossy(),
                        &results,
                        Some(&output_dir),
                    )?;
                }
            }

            writeln!(output, "Summary of results: {summary}")?;
        }

        Ok(())
    }
}

fn format_spec_choice_label(cfg: &csv_validate_core::FileConfig) -> String {
    let delim = crate::show_spec::format_delimiter_label(&cfg.delimiter);
    let mut parts = vec![
        delim,
        format!("{} cols", cfg.validation_configs.len()),
        if cfg.header_line {
            "header".to_string()
        } else {
            "no-header".to_string()
        },
    ];
    if cfg.has_footer {
        parts.push("footer".to_string());
    }
    if cfg.quoting {
        parts.push("quoting".to_string());
    }
    if cfg.map_by_header {
        parts.push("map-by-header".to_string());
    }
    format!("{} ({})", cfg.file_type, parts.join(" · "))
}

fn find_matching_csv_files(input_dir: &Path, file_type: &str) -> Vec<PathBuf> {
    let expected = format!("{file_type}.csv");
    let Ok(entries) = fs::read_dir(input_dir) else {
        return Vec::new();
    };
    let mut matches: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(&expected))
        })
        .collect();
    matches.sort();
    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    use csv_validate_core::{LineResult, resolve_specifications_directory};
    use std::collections::VecDeque;

    struct ScriptedPrompter {
        selects: VecDeque<String>,
        confirms: VecDeque<bool>,
    }

    impl ScriptedPrompter {
        fn new(selects: Vec<&str>, confirms: Vec<bool>) -> Self {
            Self {
                selects: selects.into_iter().map(str::to_string).collect(),
                confirms: confirms.into_iter().collect(),
            }
        }
    }

    impl Prompter for ScriptedPrompter {
        fn select(&mut self, _message: &str, choices: &[String]) -> anyhow::Result<String> {
            let next = self
                .selects
                .pop_front()
                .expect("scripted select choice available");
            assert!(
                choices.contains(&next)
                    || choices.iter().any(|c| c.starts_with(&format!("{next} ("))),
                "scripted choice '{next}' not in {choices:?}"
            );
            Ok(next)
        }

        fn confirm(&mut self, _message: &str) -> anyhow::Result<bool> {
            Ok(self.confirms.pop_front().unwrap_or(false))
        }
    }

    #[test]
    fn interactive_app_reports_when_no_specs_found() {
        let dir = tempfile::tempdir().unwrap();
        let app = InteractiveApp::new(
            SpecificationSelector::from_directory(dir.path()),
            ValidatorService::new(),
            FileWriter::new(),
            RunSettings::default(),
        );
        let mut prompter = ScriptedPrompter::new(vec![], vec![]);
        let mut out = Vec::new();

        app.run(&mut prompter, &mut out).unwrap();
        let stdout = String::from_utf8(out).unwrap();
        assert!(stdout.contains("No valid file specifications with column definitions found."));
    }

    #[test]
    fn interactive_app_reports_missing_input_file() {
        let temp = tempfile::tempdir().unwrap();
        let inbox = temp.path().join("in");
        fs::create_dir_all(&inbox).unwrap();
        let spec_dir = resolve_specifications_directory(None);

        let settings = RunSettings {
            inbox_prefix: inbox.display().to_string(),
            outbox_prefix: temp.path().join("out").display().to_string(),
            storage_type: "File".into(),
            ..Default::default()
        };
        let app = InteractiveApp::new(
            SpecificationSelector::from_directory(&spec_dir),
            ValidatorService::new(),
            FileWriter::new(),
            settings,
        );
        let mut prompter = ScriptedPrompter::new(vec!["account"], vec![]);
        let mut out = Vec::new();

        app.run(&mut prompter, &mut out).unwrap();
        let stdout = String::from_utf8(out).unwrap();
        assert!(stdout.contains("No files found for account"));
    }

    #[test]
    fn interactive_app_validates_and_exports_csv_and_json() {
        let temp = tempfile::tempdir().unwrap();
        let inbox = temp.path().join("in");
        let outbox = temp.path().join("out");
        fs::create_dir_all(&inbox).unwrap();
        fs::write(
            inbox.join("account.csv"),
            "AccountId|CustomerId|AccountType|AccountStatus|OpenDate|Currency|Balance\n\
             68b8a813-0813-4883-f927-b0f4fed9769b|4fa5727b-2403-b7ee-758d-18c0c636ad0f|Current|Active|2024-01-15|GBP|bad\n",
        )
        .unwrap();

        let spec_dir = resolve_specifications_directory(None);
        let settings = RunSettings {
            inbox_prefix: inbox.display().to_string(),
            outbox_prefix: outbox.display().to_string(),
            storage_type: "File".into(),
            ..Default::default()
        };
        let app = InteractiveApp::new(
            SpecificationSelector::from_directory(&spec_dir),
            ValidatorService::new(),
            FileWriter::new(),
            settings,
        );

        // Run 1: export CSV (skips header line)
        let mut prompter_csv = ScriptedPrompter::new(vec!["account", "csv"], vec![true]);
        let mut out_csv = Vec::new();
        app.run(&mut prompter_csv, &mut out_csv).unwrap();
        let stdout_csv = String::from_utf8(out_csv).unwrap();
        assert!(stdout_csv.contains("has 1 errors"));
        assert!(stdout_csv.contains("Summary of results:"));
        let csv_written = fs::read_to_string(outbox.join("account_results.csv")).unwrap();
        assert!(csv_written.contains("Balance"));
        assert!(!csv_written.contains("Header"));

        // Run 2: export JSON (includes header line)
        let mut prompter_json = ScriptedPrompter::new(vec!["account", "json"], vec![true]);
        let mut out_json = Vec::new();
        app.run(&mut prompter_json, &mut out_json).unwrap();
        let json_written = fs::read_to_string(outbox.join("account.json")).unwrap();
        let parsed: Vec<LineResult> = serde_json::from_str(&json_written).unwrap();
        assert_eq!(parsed.len(), 2);
    }

    #[test]
    fn format_spec_choice_label_includes_metadata_flags() {
        let mut cfg = csv_validate_core::FileConfig::new(
            "orders",
            "\t",
            true,
            vec![csv_validate_core::ValidationConfig::new("Id", "int")],
        );
        cfg.has_footer = true;
        cfg.quoting = true;
        cfg.map_by_header = true;
        assert_eq!(
            format_spec_choice_label(&cfg),
            "orders (TAB · 1 cols · header · footer · quoting · map-by-header)"
        );
    }
}
