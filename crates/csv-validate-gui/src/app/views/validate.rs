//! Validate screen: workbench card, recent runs strip, KPI summary, and virtualized error inspector.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Rect, RichText, Sense, Stroke, Vec2, pos2,
};

use csv_validate_gui::inspector::{self, ErrorFilter, ErrorRow};
use csv_validate_gui::model::{ReportStats, SpecDescriptor, ValidationReport};
use csv_validate_gui::settings::TriStateOverride;
use csv_validate_gui::{format_bytes, format_count, format_delimiter_badge, format_duration_ms};

use super::super::components::{
    card, danger_button, drop_zone, empty_state, icon_button, kpi_card, pill_badge, primary_button,
    secondary_button, segmented_tabs, subtle_well,
};
use super::super::icons::{Icon, paint_icon};
use super::super::theme::Palette;
use super::super::{
    ClientApp, ExportKind, Route, RunState, SpecsState, ValidateTab, file_name, pretty_timestamp,
};

const ROW_HEIGHT: f32 = 28.0;

pub fn show(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette, ctx: &egui::Context) {
    let is_errors_view =
        matches!(app.run, RunState::Done { .. }) && app.validate_tab == ValidateTab::Errors;

    if is_errors_view {
        // Keep the top workbench compact while giving maximum vertical space to the error table.
        workbench_card(app, ui, palette, ctx);
        ui.add_space(12.0);
        results_section(app, ui, palette, ctx);
    } else {
        egui::ScrollArea::vertical()
            .id_salt("validate_page_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                workbench_card(app, ui, palette, ctx);
                if matches!(app.run, RunState::Idle) && !app.history.entries().is_empty() {
                    ui.add_space(12.0);
                    recent_runs_strip(app, ui, palette, ctx);
                }
                ui.add_space(12.0);
                results_section(app, ui, palette, ctx);
            });
    }
}

fn workbench_card(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette, ctx: &egui::Context) {
    let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());

    card(ui, palette, |ui| {
        ui.columns(2, |cols| {
            // Left column: file drop zone & selected file metadata
            let left = &mut cols[0];
            left.label(
                RichText::new("1. Source Delimited File")
                    .size(13.0)
                    .strong()
                    .color(palette.text_primary),
            );
            left.add_space(6.0);

            let selected_name = app.file.as_ref().map(|f| file_name(&f.path));
            let selected_size = app.file.as_ref().and_then(|f| f.size);
            if drop_zone(
                left,
                palette,
                selected_name.as_deref(),
                selected_size,
                hovering_files,
            )
            .clicked()
            {
                app.browse_file();
            }

            if let Some(file) = &app.file {
                let path_display = file.path.display().to_string();
                let parent_display = file
                    .path
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let mut clear_clicked = false;
                left.add_space(8.0);
                subtle_well(left, palette, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&parent_display)
                                    .size(11.5)
                                    .color(palette.text_secondary),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&path_display);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, palette, Icon::X, "Clear selected file").clicked() {
                                clear_clicked = true;
                            }
                        });
                    });
                });
                if clear_clicked {
                    app.clear_file();
                }
            }

            // Right column: spec selector, metadata badges, options, and Validate CTA
            let right = &mut cols[1];
            right.horizontal(|ui| {
                ui.label(
                    RichText::new("2. Specification & Execution")
                        .size(13.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(spec_name) = app.selected_spec.clone()
                        && secondary_button(ui, palette, Some(Icon::FileCode), "Inspect Spec", true)
                            .clicked()
                    {
                        app.spec_browser.selected = Some(spec_name);
                        app.spec_browser.cached_json_for = None;
                        app.route = Route::Specifications;
                    }
                });
            });
            right.add_space(6.0);

            match &app.specs_state {
                SpecsState::Loading => {
                    right.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Discovering specifications…")
                                .color(palette.text_secondary),
                        );
                    });
                }
                SpecsState::Failed(err) => {
                    let err = err.clone();
                    let mut retry_clicked = false;
                    subtle_well(right, palette, |ui| {
                        ui.label(
                            RichText::new("Unable to load specifications")
                                .strong()
                                .color(palette.danger),
                        );
                        ui.label(RichText::new(&err).size(11.5).color(palette.text_secondary));
                        ui.add_space(4.0);
                        if secondary_button(ui, palette, Some(Icon::RefreshCw), "Retry", true)
                            .clicked()
                        {
                            retry_clicked = true;
                        }
                    });
                    if retry_clicked {
                        app.refresh_engine_and_specs(ctx);
                    }
                }
                SpecsState::Ready => {
                    let selected_text = app
                        .selected_spec
                        .clone()
                        .unwrap_or_else(|| "Select a specification…".into());
                    egui::ComboBox::from_id_salt("validate_spec_select")
                        .width(right.available_width())
                        .selected_text(selected_text)
                        .show_ui(right, |ui| {
                            for spec in &app.specs {
                                ui.selectable_value(
                                    &mut app.selected_spec,
                                    Some(spec.file_type.clone()),
                                    &spec.file_type,
                                );
                            }
                        });

                    if let Some(spec) = app.current_spec().cloned() {
                        right.add_space(6.0);
                        right.horizontal_wrapped(|ui| {
                            pill_badge(
                                ui,
                                None,
                                &format!("{} cols", spec.columns.len()),
                                palette.accent,
                                palette.accent_soft,
                            );
                            pill_badge(
                                ui,
                                None,
                                &format!("Delim: {}", format_delimiter_badge(&spec.delimiter)),
                                palette.text_secondary,
                                palette.surface_elevated,
                            );
                            pill_badge(
                                ui,
                                None,
                                if spec.header_line {
                                    "Header row"
                                } else {
                                    "No header"
                                },
                                palette.text_secondary,
                                palette.surface_elevated,
                            );
                            if spec.quoting {
                                pill_badge(ui, None, "Quoted", palette.info, palette.info_soft);
                            }
                            if spec.map_by_header {
                                pill_badge(
                                    ui,
                                    None,
                                    "Map by header",
                                    palette.info,
                                    palette.info_soft,
                                );
                            }
                        });
                    }
                }
            }

            right.add_space(10.0);
            // Collapsible Run Options
            right.horizontal(|ui| {
                let customized = app.run_overrides.is_customized(&app.settings);
                let label = if app.run_overrides.expanded {
                    "Hide run options"
                } else {
                    "Run options"
                };
                if secondary_button(ui, palette, Some(Icon::SlidersHorizontal), label, true)
                    .clicked()
                {
                    app.run_overrides.expanded = !app.run_overrides.expanded;
                }
                if customized {
                    pill_badge(
                        ui,
                        None,
                        "Custom overrides",
                        palette.warning,
                        palette.warning_soft,
                    );
                }
            });

            if app.run_overrides.expanded {
                right.add_space(6.0);
                subtle_well(right, palette, |ui| {
                    egui::Grid::new("run_overrides_grid")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Max errors")
                                    .size(12.0)
                                    .color(palette.text_secondary),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut app.run_overrides.max_errors_text)
                                    .hint_text("Unlimited")
                                    .desired_width(110.0),
                            );
                            ui.end_row();

                            ui.label(
                                RichText::new("CSV quoting")
                                    .size(12.0)
                                    .color(palette.text_secondary),
                            );
                            tri_state_combo(ui, "override_quoting", &mut app.run_overrides.quoting);
                            ui.end_row();

                            ui.label(
                                RichText::new("Map by header")
                                    .size(12.0)
                                    .color(palette.text_secondary),
                            );
                            tri_state_combo(
                                ui,
                                "override_map",
                                &mut app.run_overrides.map_by_header,
                            );
                            ui.end_row();
                        });
                });
            }

            right.add_space(10.0);
            match &app.run {
                RunState::Running {
                    started,
                    spec,
                    file,
                    progress,
                    cancel,
                } => {
                    let progress = *progress;
                    let elapsed_secs = started.elapsed().as_secs_f32();
                    let spec = spec.clone();
                    let file_label = file_name(file);
                    let cancelling = cancel.load(Ordering::Relaxed);
                    let cancel_ref = cancel.clone();

                    subtle_well(right, palette, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(format!(
                                    "Validating {file_label} ({spec}) · {elapsed_secs:.1}s"
                                ))
                                .strong(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if danger_button(
                                        ui,
                                        palette,
                                        Some(Icon::Square),
                                        if cancelling {
                                            "Cancelling…"
                                        } else {
                                            "Cancel"
                                        },
                                        !cancelling,
                                    )
                                    .clicked()
                                    {
                                        cancel_ref.store(true, Ordering::Relaxed);
                                    }
                                },
                            );
                        });
                        if let Some(p) = progress {
                            if p.total_bytes > 0 {
                                let frac =
                                    (p.bytes_read as f32 / p.total_bytes as f32).clamp(0.0, 1.0);
                                ui.add_space(4.0);
                                ui.add(egui::ProgressBar::new(frac).show_percentage());
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{} rows · {} / {} · {} invalid",
                                    format_count(p.lines_processed),
                                    format_bytes(p.bytes_read),
                                    format_bytes(p.total_bytes),
                                    format_count(p.invalid_lines),
                                ))
                                .size(11.5)
                                .color(palette.text_secondary),
                            );
                        }
                    });
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
                _ => {
                    let enabled = app.can_validate();
                    if primary_button(
                        right,
                        palette,
                        Some(Icon::Play),
                        "Validate File  (⌘↵)",
                        enabled,
                    )
                    .on_hover_text("Run in-process validation (⌘ Enter)")
                    .clicked()
                    {
                        app.start_validation(ctx);
                    }
                }
            }
        });
    });
}

fn tri_state_combo(ui: &mut egui::Ui, id: &str, value: &mut TriStateOverride) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.label())
        .width(130.0)
        .show_ui(ui, |ui| {
            for option in [
                TriStateOverride::SpecDefault,
                TriStateOverride::ForceOn,
                TriStateOverride::ForceOff,
            ] {
                ui.selectable_value(value, option, option.label());
            }
        });
}

fn recent_runs_strip(
    app: &mut ClientApp,
    ui: &mut egui::Ui,
    palette: &Palette,
    ctx: &egui::Context,
) {
    let recent: Vec<_> = app.history.recent(4).to_vec();
    if recent.is_empty() {
        return;
    }

    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Recent Runs")
                    .size(13.5)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(
                    ui,
                    palette,
                    Some(Icon::ArrowRight),
                    "View All History",
                    true,
                )
                .clicked()
                {
                    app.route = Route::History;
                }
            });
        });
        ui.add_space(8.0);
        let mut clicked_id: Option<u64> = None;
        ui.columns(recent.len().min(4), |cols| {
            for (idx, entry) in recent.iter().enumerate() {
                let col = &mut cols[idx];
                let cached = app.history.has_cached_report(entry.id);
                let frame_resp = egui::Frame::new()
                    .fill(palette.surface_elevated)
                    .stroke(Stroke::new(1.0, palette.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(col, |ui| {
                        ui.horizontal(|ui| {
                            let color = if entry.truncated {
                                palette.warning
                            } else if entry.passed {
                                palette.success
                            } else {
                                palette.danger
                            };
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 4.0, color);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&entry.file_name)
                                        .size(12.5)
                                        .strong()
                                        .color(palette.text_primary),
                                )
                                .truncate(),
                            );
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            pill_badge(ui, None, &entry.spec, palette.accent, palette.accent_soft);
                            ui.label(
                                RichText::new(format!("{:.1}%", entry.pass_rate))
                                    .size(11.5)
                                    .color(palette.text_secondary),
                            );
                        });
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(format!(
                                "{} rows · {}",
                                format_count(entry.data_lines),
                                if cached {
                                    "Cached report"
                                } else {
                                    "Re-run on click"
                                }
                            ))
                            .size(11.0)
                            .color(palette.text_muted),
                        );
                    })
                    .response;
                let clickable = frame_resp
                    .interact(Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if clickable.clicked() {
                    clicked_id = Some(entry.id);
                }
            }
        });
        if let Some(id) = clicked_id {
            app.open_history_entry(id, ctx);
        }
    });
}

fn results_section(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette, ctx: &egui::Context) {
    let report_pair = match &app.run {
        RunState::Done { report, elapsed } => Some((report.clone(), *elapsed)),
        _ => None,
    };

    let Some((report, elapsed)) = report_pair else {
        card(ui, palette, |ui| match &app.run {
            RunState::Failed(err) => {
                empty_state(
                    ui,
                    palette,
                    Icon::XCircle,
                    "Validation failed to run",
                    err,
                    None,
                );
            }
            RunState::Running { .. } => {
                empty_state(
                    ui,
                    palette,
                    Icon::Cpu,
                    "Validating delimited file…",
                    "Streaming records through the native Rust validation pipeline.",
                    None,
                );
            }
            _ => {
                if empty_state(
                    ui,
                    palette,
                    Icon::UploadCloud,
                    "Ready to validate",
                    "Drop a delimited file above or browse from disk, choose a specification, and run validation.",
                    Some((Icon::FolderOpen, "Browse File (⌘O)")),
                ) {
                    app.browse_file();
                }
            }
        });
        return;
    };

    let stats = report.stats.clone();
    let invalid_lines = stats.as_ref().map_or(0, |s| s.invalid_lines);
    let truncated = stats.as_ref().is_some_and(|s| s.truncated);
    let passed = invalid_lines == 0 && !truncated;
    let file_display = report
        .summary
        .as_ref()
        .map(|s| s.file_name.clone())
        .or_else(|| report.file_path.as_deref().map(|p| file_name(Path::new(p))))
        .unwrap_or_else(|| "Unknown file".into());

    // Result Hero Header Card
    card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            if passed {
                pill_badge(
                    ui,
                    Some(Icon::CheckCircle),
                    "PASSED",
                    palette.success,
                    palette.success_soft,
                );
            } else {
                pill_badge(
                    ui,
                    Some(Icon::XCircle),
                    "FAILED",
                    palette.danger,
                    palette.danger_soft,
                );
            }
            if truncated {
                pill_badge(
                    ui,
                    Some(Icon::AlertTriangle),
                    "TRUNCATED",
                    palette.warning,
                    palette.warning_soft,
                );
            }

            ui.label(
                RichText::new(&file_display)
                    .size(16.0)
                    .strong()
                    .color(palette.text_primary),
            );
            pill_badge(
                ui,
                Some(Icon::FileCode),
                report.spec.as_deref().unwrap_or("?"),
                palette.accent,
                palette.accent_soft,
            );
            if let Some(at) = report
                .summary
                .as_ref()
                .and_then(|s| s.processed_at.as_deref())
            {
                ui.label(
                    RichText::new(pretty_timestamp(at))
                        .size(12.0)
                        .color(palette.text_muted),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(
                    ui,
                    palette,
                    Some(Icon::RefreshCw),
                    "Re-run",
                    app.can_validate(),
                )
                .clicked()
                {
                    app.start_validation(ctx);
                }
                if secondary_button(
                    ui,
                    palette,
                    Some(Icon::Download),
                    "Errors CSV",
                    invalid_lines > 0,
                )
                .clicked()
                {
                    app.export_report(&report, ExportKind::Csv);
                }
                if secondary_button(ui, palette, Some(Icon::Download), "JSON Report", true)
                    .clicked()
                {
                    app.export_report(&report, ExportKind::Json);
                }
            });
        });

        ui.add_space(10.0);
        let err_label = if invalid_lines > 0 {
            format!("Error Inspector ({})", format_count(invalid_lines))
        } else {
            "Error Inspector".into()
        };
        let tabs = [
            (
                ValidateTab::Summary,
                Icon::Cpu,
                "Summary & Telemetry".to_string(),
            ),
            (ValidateTab::Errors, Icon::AlertTriangle, err_label),
        ];
        segmented_tabs(ui, palette, &mut app.validate_tab, &tabs);
    });

    ui.add_space(12.0);
    match app.validate_tab {
        ValidateTab::Summary => summary_view(app, ui, palette, &report, elapsed),
        ValidateTab::Errors => errors_view(app, ui, palette, &report),
    }
}

fn summary_view(
    app: &mut ClientApp,
    ui: &mut egui::Ui,
    palette: &Palette,
    report: &ValidationReport,
    elapsed: Duration,
) {
    let Some(stats) = report.stats.clone() else {
        card(ui, palette, |ui| {
            ui.label("The engine did not return statistics.");
        });
        return;
    };

    let valid_data = stats.data_lines.saturating_sub(data_invalid(&stats));
    ui.horizontal_wrapped(|ui| {
        kpi_card(
            ui,
            palette,
            Icon::FileSpreadsheet,
            "Data Rows",
            &format_count(stats.data_lines),
            palette.accent,
            Some("Total data rows excluding header/footer"),
        );
        kpi_card(
            ui,
            palette,
            Icon::CheckCircle,
            "Valid Rows",
            &format_count(valid_data),
            palette.success,
            Some("Data rows where every rule passed"),
        );
        kpi_card(
            ui,
            palette,
            Icon::XCircle,
            "Invalid Lines",
            &format_count(stats.invalid_lines),
            if stats.invalid_lines > 0 {
                palette.danger
            } else {
                palette.success
            },
            Some("Rows containing one or more rule violations"),
        );
        kpi_card(
            ui,
            palette,
            Icon::AlertTriangle,
            "Field Errors",
            &format_count(stats.field_errors),
            if stats.field_errors > 0 {
                palette.warning
            } else {
                palette.success
            },
            Some("Total individual field failures across all rows"),
        );
    });

    ui.add_space(12.0);
    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Pass Rate & Header Health")
                    .size(14.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if stats.header_valid {
                    pill_badge(
                        ui,
                        Some(Icon::CheckCircle),
                        "Header Valid",
                        palette.success,
                        palette.success_soft,
                    );
                } else {
                    pill_badge(
                        ui,
                        Some(Icon::XCircle),
                        "Header Invalid (Line 1)",
                        palette.danger,
                        palette.danger_soft,
                    );
                }
            });
        });
        ui.add_space(8.0);
        let rate = (stats.pass_rate / 100.0).clamp(0.0, 1.0) as f32;
        let bar_color = if rate >= 1.0 {
            palette.success
        } else if rate >= 0.9 {
            palette.warning
        } else {
            palette.danger
        };
        ui.add(
            egui::ProgressBar::new(rate)
                .text(format!("{:.2}% pass rate", stats.pass_rate))
                .fill(bar_color),
        );
    });

    let by_field = stats.errors_by_field_sorted();
    if !by_field.is_empty() {
        ui.add_space(12.0);
        card(ui, palette, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Errors by Field")
                        .size(14.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.label(
                    RichText::new("Click any field to filter in Error Inspector")
                        .size(11.5)
                        .color(palette.text_muted),
                );
            });
            ui.add_space(8.0);
            let max = by_field.first().map_or(1, |(_, c)| *c).max(1);
            egui::Grid::new("errors_by_field_grid")
                .num_columns(3)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    for (field, count) in by_field {
                        if ui
                            .link(RichText::new(field).color(palette.accent))
                            .on_hover_text("Inspect errors for this field")
                            .clicked()
                        {
                            app.inspector.filter = ErrorFilter {
                                field: Some(field.to_string()),
                                ..Default::default()
                            };
                            app.validate_tab = ValidateTab::Errors;
                        }
                        ui.add(
                            egui::ProgressBar::new(count as f32 / max as f32)
                                .desired_width(260.0)
                                .fill(palette.warning),
                        );
                        ui.label(
                            RichText::new(format_count(count))
                                .strong()
                                .color(palette.text_primary),
                        );
                        ui.end_row();
                    }
                });
        });
    }

    ui.add_space(12.0);
    card(ui, palette, |ui| {
        ui.label(
            RichText::new("File & Engine Telemetry")
                .size(14.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.add_space(8.0);
        let throughput = report.throughput().map_or("—".into(), |t| {
            format!("{} rows/s", format_count(t.round() as u64))
        });
        let items = [
            ("Total Lines", format_count(stats.total_lines)),
            ("File Size", format_bytes(report.file_size_bytes)),
            ("Engine Time", format_duration_ms(report.duration_ms)),
            ("Throughput", throughput),
            ("Round Trip", format_duration_ms(elapsed.as_millis() as u64)),
        ];
        ui.columns(items.len(), |cols| {
            for (idx, (label, val)) in items.iter().enumerate() {
                subtle_well(&mut cols[idx], palette, |ui| {
                    ui.label(
                        RichText::new(*label)
                            .size(11.0)
                            .color(palette.text_secondary),
                    );
                    ui.label(
                        RichText::new(val)
                            .size(15.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                });
            }
        });
    });
}

fn errors_view(
    app: &mut ClientApp,
    ui: &mut egui::Ui,
    palette: &Palette,
    report: &ValidationReport,
) {
    app.inspector.refresh(report);
    let spec = report
        .spec
        .as_ref()
        .and_then(|name| {
            app.specs
                .iter()
                .find(|s| s.file_type.eq_ignore_ascii_case(name))
        })
        .cloned();
    let insp = &mut app.inspector;

    card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (s_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                paint_icon(ui.painter(), s_rect, Icon::Search, palette.text_muted);
                ui.add(
                    egui::TextEdit::singleline(&mut insp.filter.text)
                        .hint_text("Search field, value, line, or message…")
                        .desired_width(230.0),
                );
            });

            let field_label = insp
                .filter
                .field
                .clone()
                .unwrap_or_else(|| "All fields".into());
            egui::ComboBox::from_id_salt("inspector_field_filter")
                .selected_text(field_label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut insp.filter.field, None, "All fields");
                    for field in &insp.fields {
                        ui.selectable_value(&mut insp.filter.field, Some(field.clone()), field);
                    }
                });

            ui.label(
                RichText::new("Lines")
                    .size(12.0)
                    .color(palette.text_secondary),
            );
            ui.add(
                egui::TextEdit::singleline(&mut insp.filter.line_from)
                    .hint_text("from")
                    .desired_width(58.0),
            );
            ui.label(RichText::new("–").color(palette.text_muted));
            ui.add(
                egui::TextEdit::singleline(&mut insp.filter.line_to)
                    .hint_text("to")
                    .desired_width(58.0),
            );

            ui.checkbox(&mut insp.invalid_only, "Invalid only");

            if secondary_button(ui, palette, Some(Icon::X), "Clear", insp.filter.is_active())
                .clicked()
            {
                insp.filter = ErrorFilter::default();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                pill_badge(
                    ui,
                    None,
                    &format!(
                        "{} / {} rows",
                        format_count(insp.filtered.len() as u64),
                        format_count(insp.rows.len() as u64)
                    ),
                    palette.text_secondary,
                    palette.surface_elevated,
                );
            });
        });
        insp.refresh(report);

        if insp.rows.is_empty() {
            ui.add_space(12.0);
            empty_state(
                ui,
                palette,
                Icon::CheckCircle,
                "Zero validation errors",
                "Every single row and column satisfied the selected specification.",
                None,
            );
            return;
        }

        ui.add_space(10.0);
        let selected_row = insp.selected.and_then(|i| insp.rows.get(i)).cloned();
        let detail_reserve = if selected_row.is_some() { 265.0 } else { 12.0 };
        let table_height = (ui.available_height() - detail_reserve).max(95.0);

        let columns = column_layout(ui.available_width());
        table_header(ui, palette, &columns);
        ui.add_space(2.0);
        egui::ScrollArea::vertical()
            .id_salt("errors_virtual_table")
            .max_height(table_height)
            .auto_shrink([false, true])
            .show_rows(ui, ROW_HEIGHT, insp.filtered.len(), |ui, range| {
                for view_idx in range {
                    let row_idx = insp.filtered[view_idx];
                    let row = &insp.rows[row_idx];
                    let selected = insp.selected == Some(row_idx);
                    if table_row(ui, palette, &columns, row, selected, view_idx).clicked() {
                        insp.selected = if selected { None } else { Some(row_idx) };
                    }
                }
            });

        if let Some(row) = selected_row {
            ui.add_space(10.0);
            let close_drawer = line_details_well(ui, palette, report, &row, spec.as_ref());
            if close_drawer {
                insp.selected = None;
            }
        }
    });
}

fn line_details_well(
    ui: &mut egui::Ui,
    palette: &Palette,
    report: &ValidationReport,
    row: &ErrorRow,
    spec: Option<&SpecDescriptor>,
) -> bool {
    let mut close_clicked = false;
    let Some(line) = report.lines.get(row.line_idx) else {
        return false;
    };
    subtle_well(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Line {}", line.line_count))
                    .size(14.5)
                    .strong()
                    .color(palette.text_primary),
            );
            if line.valid {
                pill_badge(
                    ui,
                    Some(Icon::CheckCircle),
                    "Valid",
                    palette.success,
                    palette.success_soft,
                );
            } else {
                pill_badge(
                    ui,
                    Some(Icon::XCircle),
                    "Invalid",
                    palette.danger,
                    palette.danger_soft,
                );
            }
            if let Some(msg) = line.message.as_deref().filter(|m| !m.is_empty()) {
                ui.label(RichText::new(msg).size(12.0).color(palette.text_secondary));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, palette, Icon::X, "Close line details").clicked() {
                    close_clicked = true;
                }
            });
        });

        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .id_salt("line_detail_scroll")
            .max_height(155.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let failing: Vec<_> = line.records().iter().filter(|r| !r.valid).collect();
                if failing.is_empty() {
                    ui.label(
                        RichText::new("No field-level failures recorded for this line.")
                            .size(12.0)
                            .color(palette.text_muted),
                    );
                    return;
                }
                egui::Grid::new("line_details_grid")
                    .num_columns(4)
                    .striped(true)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Field")
                                .size(12.0)
                                .strong()
                                .color(palette.text_secondary),
                        );
                        ui.label(
                            RichText::new("Value")
                                .size(12.0)
                                .strong()
                                .color(palette.text_secondary),
                        );
                        ui.label(
                            RichText::new("Rule")
                                .size(12.0)
                                .strong()
                                .color(palette.text_secondary),
                        );
                        ui.label(
                            RichText::new("Error")
                                .size(12.0)
                                .strong()
                                .color(palette.text_secondary),
                        );
                        ui.end_row();
                        for record in failing {
                            let name = record
                                .field_name
                                .clone()
                                .unwrap_or_else(|| inspector::LINE_LEVEL.into());
                            let index = record
                                .field_index
                                .map(|i| format!(" [{i}]"))
                                .unwrap_or_default();
                            ui.label(format!("{name}{index}"));
                            ui.label(
                                RichText::new(if record.key.is_empty() {
                                    "∅"
                                } else {
                                    &record.key
                                })
                                .monospace()
                                .color(palette.danger),
                            );
                            let rule = spec
                                .and_then(|s| {
                                    s.columns
                                        .iter()
                                        .find(|c| Some(c.index) == record.field_index)
                                })
                                .map(|c| c.rule_summary())
                                .unwrap_or_default();
                            ui.label(RichText::new(rule).size(11.5).color(palette.text_secondary));
                            ui.add(
                                egui::Label::new(record.error_message.clone().unwrap_or_default())
                                    .wrap(),
                            );
                            ui.end_row();
                        }
                    });
            });
    });
    close_clicked
}

struct Columns {
    widths: [f32; 5],
}

const COLUMN_TITLES: [&str; 5] = ["Line", "#", "Field", "Value", "Error Message"];

fn column_layout(total: f32) -> Columns {
    let line = 76.0;
    let idx = 42.0;
    let field = 160.0;
    let value = 180.0;
    let message = (total - line - idx - field - value - 20.0).max(160.0);
    Columns {
        widths: [line, idx, field, value, message],
    }
}

fn table_header(ui: &mut egui::Ui, palette: &Palette, columns: &Columns) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), palette.surface_elevated);
    let mut x = rect.left() + 10.0;
    for (title, width) in COLUMN_TITLES.iter().zip(columns.widths) {
        painter.text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(12.0),
            palette.text_secondary,
        );
        x += width;
    }
}

fn table_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    columns: &Columns,
    row: &ErrorRow,
    selected: bool,
    stripe: usize,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::click());
    let bg = if selected {
        palette.accent_soft
    } else if response.hovered() {
        palette.surface_hover
    } else if !stripe.is_multiple_of(2) {
        palette.surface_elevated.gamma_multiply(0.5)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), bg);

    let status_color = if row.valid {
        palette.success
    } else {
        palette.danger
    };
    painter.circle_filled(pos2(rect.left() + 12.0, rect.center().y), 3.5, status_color);

    let cells = [
        row.line.to_string(),
        row.field_index.map(|i| i.to_string()).unwrap_or_default(),
        row.field_name.clone(),
        if row.value.is_empty() {
            "∅".into()
        } else {
            row.value.clone()
        },
        row.message.clone(),
    ];
    let mut x = rect.left() + 24.0;
    for (i, (cell, width)) in cells.iter().zip(columns.widths).enumerate() {
        let cell_rect =
            Rect::from_min_max(pos2(x, rect.top()), pos2(x + width - 8.0, rect.bottom()));
        let color = match i {
            0 => palette.text_primary,
            3 if row.value.is_empty() => palette.text_muted,
            3 => palette.danger,
            _ => palette.text_primary,
        };
        let font = if i == 3 {
            FontId::monospace(12.0)
        } else {
            FontId::proportional(12.5)
        };
        painter.with_clip_rect(cell_rect).text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            cell,
            font,
            color,
        );
        x += width;
    }
    response
        .on_hover_text(format!(
            "Line {} · {}\n{}",
            row.line, row.field_name, row.message
        ))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Number of invalid *data* lines (excludes an invalid header line).
fn data_invalid(stats: &ReportStats) -> u64 {
    let header_footer_invalid = (u64::from(!stats.header_valid) + u64::from(!stats.footer_valid))
        .min(stats.total_lines.saturating_sub(stats.data_lines));
    stats.invalid_lines.saturating_sub(header_footer_invalid)
}
