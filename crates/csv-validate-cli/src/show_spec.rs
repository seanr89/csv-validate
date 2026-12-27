use std::fs;
use std::io::Write;
use std::path::PathBuf;

use clap::Args;
use csv_validate_core::{
    SpecificationSelector, TemplateEntry, TemplateStatus, resolve_specifications_directory,
};

use crate::headless::{EXIT_ERROR, EXIT_VALID};

/// Arguments for `csv-validate show-spec`.
#[derive(Debug, Clone, Args)]
#[command(about = "Display the full configuration and rules for a single specification template.")]
pub struct ShowSpecArgs {
    /// Template fileType or source filename to inspect (case-insensitive).
    #[arg(value_name = "fileType")]
    pub spec: String,

    /// Optional override for the Specifications directory.
    #[arg(long, value_name = "dir")]
    pub spec_dir: Option<PathBuf>,

    /// Output format: 'text' (default) or 'json'.
    #[arg(long, value_name = "format", default_value = "text")]
    pub format: String,

    /// Write output to this file instead of stdout.
    #[arg(long, value_name = "path")]
    pub output: Option<PathBuf>,
}

/// Executes `csv-validate show-spec`, writing formatted details to `args.output` or `output`
/// (`stdout`) and errors to `diagnostics` (`stderr`).
pub fn run_show_spec(
    args: &ShowSpecArgs,
    output: &mut dyn Write,
    diagnostics: &mut dyn Write,
) -> i32 {
    let format = args.format.trim().to_ascii_lowercase();
    if format != "text" && format != "json" {
        let _ = writeln!(
            diagnostics,
            "Error: Invalid value '{}' for '--format': expected 'text' or 'json'.",
            args.format
        );
        return EXIT_ERROR;
    }

    let resolved_dir = resolve_specifications_directory(args.spec_dir.as_deref());
    let selector = SpecificationSelector::from_directory(&resolved_dir);
    let Some(entry) = selector.get_template(&args.spec) else {
        let discovered: Vec<&str> = selector
            .list_all_templates()
            .iter()
            .map(|t| t.display_name.as_str())
            .collect();
        let _ = writeln!(
            diagnostics,
            "Error: Unknown template '{}'. Discovered: {}",
            args.spec,
            if discovered.is_empty() {
                "(none)".to_string()
            } else {
                discovered.join(", ")
            }
        );
        return EXIT_ERROR;
    };

    let rendered = if format == "json" {
        match serde_json::to_string_pretty(entry) {
            Ok(mut json) => {
                json.push('\n');
                json
            }
            Err(err) => {
                let _ = writeln!(diagnostics, "Error serializing template JSON: {err}");
                return EXIT_ERROR;
            }
        }
    } else {
        format_template_text(entry)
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
        if let Err(err) = fs::write(out_path, &rendered) {
            let _ = writeln!(
                diagnostics,
                "Error writing output file '{}': {err}",
                out_path.display()
            );
            return EXIT_ERROR;
        }
    } else {
        if let Err(err) = write!(output, "{rendered}") {
            let _ = writeln!(diagnostics, "Error writing to stdout: {err}");
            return EXIT_ERROR;
        }
        let _ = output.flush();
    }

    EXIT_VALID
}

/// Formats a delimiter string into a compact, readable label for terminal output.
pub fn format_delimiter_label(delimiter: &str) -> String {
    match delimiter {
        "\t" => "TAB".to_string(),
        " " => "SPACE".to_string(),
        other => other.to_string(),
    }
}

/// Formats a human-readable summary table covering multiple specification templates.
pub fn format_templates_table(templates: &[TemplateEntry], spec_dir: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(dir) = spec_dir {
        out.push_str(&format!("Specifications directory: {dir}\n"));
    }

    let valid_count = templates
        .iter()
        .filter(|t| t.status == TemplateStatus::Valid)
        .count();
    let empty_count = templates
        .iter()
        .filter(|t| t.status == TemplateStatus::Empty)
        .count();
    let invalid_count = templates
        .iter()
        .filter(|t| t.status == TemplateStatus::Invalid)
        .count();

    out.push_str(&format!(
        "Templates: {} total ({} valid, {} empty, {} invalid)\n",
        templates.len(),
        valid_count,
        empty_count,
        invalid_count
    ));

    if templates.is_empty() {
        out.push_str("No specification templates found.\n");
        return out;
    }

    let rows: Vec<[String; 6]> = templates
        .iter()
        .map(|entry| {
            let delim = entry
                .descriptor
                .as_ref()
                .map(|d| format_delimiter_label(&d.delimiter))
                .unwrap_or_else(|| "-".to_string());
            let flags = entry
                .descriptor
                .as_ref()
                .map(|d| {
                    let mut parts = vec![if d.header_line { "header" } else { "no-header" }];
                    if d.has_footer {
                        parts.push("footer");
                    }
                    if d.quoting {
                        parts.push("quoting");
                    }
                    if d.map_by_header {
                        parts.push("map-by-header");
                    }
                    parts.join(",")
                })
                .unwrap_or_else(|| "-".to_string());
            let cols = match (&entry.summary, entry.status) {
                (Some(s), TemplateStatus::Valid | TemplateStatus::Empty) => {
                    format!(
                        "{} ({} req / {} opt)",
                        s.column_count, s.required_count, s.nullable_count
                    )
                }
                _ => entry
                    .error
                    .as_deref()
                    .map(truncate_single_line)
                    .unwrap_or_else(|| "-".to_string()),
            };
            [
                entry.status.to_string(),
                entry.display_name.clone(),
                entry.source_file.clone(),
                delim,
                flags,
                cols,
            ]
        })
        .collect();

    let headers = [
        "STATUS",
        "TEMPLATE",
        "SOURCE FILE",
        "DELIM",
        "FLAGS",
        "COLUMNS / NOTE",
    ];
    out.push('\n');
    out.push_str(&format_aligned_table(&headers, &rows));
    out
}

/// Formats a complete human-readable view of a single specification template.
pub fn format_template_text(entry: &TemplateEntry) -> String {
    let mut out = String::new();
    out.push_str(&format!("Template:    {}\n", entry.display_name));
    out.push_str(&format!("Status:      {}\n", entry.status));
    out.push_str(&format!("Source File: {}\n", entry.source_file));
    out.push_str(&format!("Source Path: {}\n", entry.source_path));

    if let Some(desc) = &entry.descriptor {
        out.push_str(&format!(
            "Delimiter:   {}\n",
            format_delimiter_label(&desc.delimiter)
        ));
        out.push_str(&format!("Header Line: {}\n", desc.header_line));
        out.push_str(&format!("Has Footer:  {}\n", desc.has_footer));
        if let Some(fc) = &desc.footer_config {
            let mut details = Vec::new();
            if let Some(prefix) = fc.prefix.as_deref().filter(|p| !p.is_empty()) {
                details.push(format!("prefix='{prefix}'"));
            }
            if let Some(pat) = fc.pattern.as_deref().filter(|p| !p.is_empty()) {
                details.push(format!("pattern=/{pat}/"));
            }
            if let Some(idx) = fc.record_count_field_index {
                details.push(format!("recordCountFieldIndex={idx}"));
            }
            if fc.count_includes_header {
                details.push("countIncludesHeader=true".to_string());
            }
            if fc.count_includes_footer {
                details.push("countIncludesFooter=true".to_string());
            }
            if let Some(cnt) = fc.expected_field_count {
                details.push(format!("expectedFieldCount={cnt}"));
            }
            if let Some(fields) = fc.fields.as_ref().filter(|f| !f.is_empty()) {
                details.push(format!("fields={}", fields.len()));
            }
            if !details.is_empty() {
                out.push_str(&format!("Footer Rule: {}\n", details.join(", ")));
            }
        }
        out.push_str(&format!("Quoting:     {}\n", desc.quoting));
        out.push_str(&format!("Map Header:  {}\n", desc.map_by_header));
        if let Some(groups) = desc.unique_keys.as_ref().filter(|g| !g.is_empty()) {
            let rendered = groups
                .iter()
                .map(|g| format!("[{}]", g.join(", ")))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!("Unique Keys: {rendered}\n"));
        }
        if let Some(rules) = desc.cross_field_rules.as_ref().filter(|r| !r.is_empty()) {
            let rendered = rules
                .iter()
                .map(|r| {
                    format!(
                        "{} {} {}",
                        r.left_column,
                        r.operator.symbol(),
                        r.right_column
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!("Cross Field: {rendered}\n"));
        }

        if let Some(summary) = &entry.summary {
            let types = if summary.types_breakdown.is_empty() {
                "none".to_string()
            } else {
                summary
                    .types_breakdown
                    .iter()
                    .map(|(k, v)| format!("{k}:{v}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            out.push_str(&format!(
                "Summary:     {} columns ({} required, {} nullable) | types: {} | constraints: {} length, {} enum, {} format, {} custom error\n",
                summary.column_count,
                summary.required_count,
                summary.nullable_count,
                types,
                summary.length_constrained_count,
                summary.enum_constrained_count,
                summary.format_constrained_count,
                summary.custom_error_message_count
            ));
        }

        out.push('\n');
        if desc.columns.is_empty() {
            out.push_str("Columns: (none defined)\n");
        } else {
            let headers = [
                "#",
                "COLUMN",
                "TYPE",
                "NULLABLE",
                "LENGTH",
                "ALLOWED VALUES",
                "FORMATS",
                "ERROR MESSAGE",
            ];
            let rows: Vec<[String; 8]> = desc
                .columns
                .iter()
                .map(|c| {
                    let length = match (c.min_length, c.max_length) {
                        (Some(min), Some(max)) => format!("{min}..={max}"),
                        (Some(min), None) => format!(">= {min}"),
                        (None, Some(max)) => format!("<= {max}"),
                        (None, None) => "-".to_string(),
                    };
                    let allowed = c
                        .allowed_values
                        .as_ref()
                        .filter(|v| !v.is_empty())
                        .map(|v| v.join(", "))
                        .unwrap_or_else(|| "-".to_string());
                    let formats = c
                        .formats
                        .as_ref()
                        .filter(|f| !f.is_empty())
                        .map(|f| f.join(", "))
                        .unwrap_or_else(|| "-".to_string());
                    let mut note_parts = Vec::new();
                    if c.unique {
                        note_parts.push("unique".to_string());
                    }
                    if let Some(pat) = c.pattern.as_deref().filter(|p| !p.is_empty()) {
                        note_parts.push(format!("pattern: /{pat}/"));
                    }
                    match (c.min.as_deref(), c.max.as_deref()) {
                        (Some(lo), Some(hi)) => note_parts.push(format!("range: {lo}..={hi}")),
                        (Some(lo), None) => note_parts.push(format!("range: >= {lo}")),
                        (None, Some(hi)) => note_parts.push(format!("range: <= {hi}")),
                        (None, None) => {}
                    }
                    if let Some(m) = c.error_message.as_deref().filter(|m| !m.trim().is_empty()) {
                        note_parts.push(m.to_string());
                    }
                    let error_msg = if note_parts.is_empty() {
                        "-".to_string()
                    } else {
                        note_parts.join(" | ")
                    };
                    [
                        c.index.to_string(),
                        c.name.clone(),
                        c.kind.clone(),
                        if c.is_nullable { "yes" } else { "no" }.to_string(),
                        length,
                        allowed,
                        formats,
                        error_msg,
                    ]
                })
                .collect();
            out.push_str(&format_aligned_table(&headers, &rows));
        }
    } else {
        out.push('\n');
        if let Some(err) = &entry.error {
            out.push_str(&format!("Error: {err}\n"));
        }
        if let Some(raw) = &entry.raw_content {
            out.push_str("\nRaw Content:\n");
            out.push_str(raw);
            if !raw.ends_with('\n') {
                out.push('\n');
            }
        }
    }

    out
}

fn truncate_single_line(s: &str) -> String {
    let single = s.lines().next().unwrap_or(s).trim();
    if single.chars().count() <= 60 {
        single.to_string()
    } else {
        let prefix: String = single.chars().take(57).collect();
        format!("{prefix}...")
    }
}

fn format_aligned_table<const N: usize>(headers: &[&str; N], rows: &[[String; N]]) -> String {
    let mut widths = [0usize; N];
    for (i, h) in headers.iter().enumerate() {
        widths[i] = h.len();
    }
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            widths[i] = widths[i].max(cell.len());
        }
    }

    let mut out = String::new();
    for (i, h) in headers.iter().enumerate() {
        if i + 1 < N {
            out.push_str(&format!("{:<width$}  ", h, width = widths[i]));
        } else {
            out.push_str(h);
        }
    }
    out.push('\n');
    for (i, w) in widths.iter().enumerate() {
        if i + 1 < N {
            out.push_str(&"-".repeat(*w));
            out.push_str("  ");
        } else {
            out.push_str(&"-".repeat(*w));
        }
    }
    out.push('\n');
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if i + 1 < N {
                out.push_str(&format!("{:<width$}  ", cell, width = widths[i]));
            } else {
                out.push_str(cell);
            }
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_sample_spec_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("Orders_Spec.json"),
            r#"{
                "fileType": "orders",
                "delimiter": "\t",
                "headerLine": true,
                "hasFooter": true,
                "quoting": true,
                "mapByHeader": true,
                "validationConfigs": [
                    {
                        "name": "OrderId",
                        "type": "int",
                        "index": 0,
                        "isNullable": false,
                        "minLength": 1,
                        "maxLength": 10,
                        "errorMessage": "OrderId must be numeric"
                    },
                    {
                        "name": "Status",
                        "type": "string",
                        "index": 1,
                        "isNullable": true,
                        "allowedValues": ["OPEN", "CLOSED"]
                    }
                ]
            }"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("Empty_Spec.json"),
            r#"{"fileType":"empty","delimiter":",","headerLine":false,"validationConfigs":[]}"#,
        )
        .unwrap();
        fs::write(dir.path().join("Broken_Spec.json"), "{ bad json").unwrap();
        dir
    }

    #[test]
    fn run_show_spec_renders_text_and_json_for_valid_and_invalid_templates() {
        let dir = create_sample_spec_dir();

        // Valid spec in text format
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_show_spec(
            &ShowSpecArgs {
                spec: "ORDERS".into(),
                spec_dir: Some(dir.path().to_path_buf()),
                format: "text".into(),
                output: None,
            },
            &mut out,
            &mut err,
        );
        assert_eq!(code, EXIT_VALID);
        assert!(err.is_empty());
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("Template:    orders"));
        assert!(text.contains("Has Footer:  true"));
        assert!(text.contains("Delimiter:   TAB"));
        assert!(text.contains("OrderId"));
        assert!(text.contains("OPEN, CLOSED"));

        // Invalid spec in JSON format
        let mut out_json = Vec::new();
        let mut err_json = Vec::new();
        let code_json = run_show_spec(
            &ShowSpecArgs {
                spec: "Broken_Spec.json".into(),
                spec_dir: Some(dir.path().to_path_buf()),
                format: "json".into(),
                output: None,
            },
            &mut out_json,
            &mut err_json,
        );
        assert_eq!(code_json, EXIT_VALID);
        let parsed: serde_json::Value = serde_json::from_slice(&out_json).unwrap();
        assert_eq!(parsed["status"], "invalid");
        assert_eq!(parsed["rawContent"], "{ bad json");

        // Invalid format rejected
        let mut out_bad = Vec::new();
        let mut err_bad = Vec::new();
        let code_bad = run_show_spec(
            &ShowSpecArgs {
                spec: "orders".into(),
                spec_dir: Some(dir.path().to_path_buf()),
                format: "xml".into(),
                output: None,
            },
            &mut out_bad,
            &mut err_bad,
        );
        assert_eq!(code_bad, EXIT_ERROR);
        assert!(
            String::from_utf8(err_bad)
                .unwrap()
                .contains("Invalid value")
        );

        // Unknown template rejected
        let mut out_miss = Vec::new();
        let mut err_miss = Vec::new();
        let code_miss = run_show_spec(
            &ShowSpecArgs {
                spec: "missing".into(),
                spec_dir: Some(dir.path().to_path_buf()),
                format: "text".into(),
                output: None,
            },
            &mut out_miss,
            &mut err_miss,
        );
        assert_eq!(code_miss, EXIT_ERROR);
        assert!(
            String::from_utf8(err_miss)
                .unwrap()
                .contains("Unknown template 'missing'")
        );
    }

    #[test]
    fn format_templates_table_summarizes_all_statuses() {
        let dir = create_sample_spec_dir();
        let selector = SpecificationSelector::from_directory(dir.path());
        let table = format_templates_table(
            selector.list_all_templates(),
            Some(&dir.path().display().to_string()),
        );
        assert!(table.contains("Templates: 3 total (1 valid, 1 empty, 1 invalid)"));
        assert!(table.contains("orders"));
        assert!(table.contains("empty"));
        assert!(table.contains("Broken_Spec"));
        assert!(table.contains("header,footer,quoting,map-by-header"));
    }
}
