//! Run History screen: aggregate KPIs, search/filter toolbar, and persisted run table.

use eframe::egui::{self, CornerRadius, RichText, Sense, Vec2};

use csv_validate_gui::history::HistoryStatusFilter;
use csv_validate_gui::{format_count, format_duration_ms};

use super::super::components::{
    card, danger_button, empty_state, icon_button, kpi_card, pill_badge, secondary_button,
    segmented_tabs,
};
use super::super::icons::{Icon, paint_icon};
use super::super::theme::Palette;
use super::super::{ClientApp, Route, pretty_timestamp};

pub fn show(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette, ctx: &egui::Context) {
    let stats = app.history.aggregate_stats();

    ui.horizontal_wrapped(|ui| {
        kpi_card(
            ui,
            palette,
            Icon::History,
            "Total Runs",
            &format_count(stats.total_runs as u64),
            palette.accent,
            Some("Total recorded validation runs"),
        );
        kpi_card(
            ui,
            palette,
            Icon::CheckCircle,
            "Avg Pass Rate",
            &if stats.total_runs == 0 {
                "—".into()
            } else {
                format!("{:.1}%", stats.avg_pass_rate)
            },
            palette.success,
            Some("Mean row pass rate across all recorded runs"),
        );
        kpi_card(
            ui,
            palette,
            Icon::FileSpreadsheet,
            "Rows Validated",
            &format_count(stats.total_data_rows),
            palette.info,
            Some("Cumulative data rows processed"),
        );
        kpi_card(
            ui,
            palette,
            Icon::AlertTriangle,
            "Field Errors Found",
            &format_count(stats.total_field_errors),
            if stats.total_field_errors > 0 {
                palette.warning
            } else {
                palette.success
            },
            Some("Cumulative rule violations across recorded runs"),
        );
    });

    ui.add_space(12.0);
    if app.history.entries().is_empty() {
        card(ui, palette, |ui| {
            if empty_state(
                ui,
                palette,
                Icon::History,
                "No validation history yet",
                "Completed validation runs will appear here automatically with pass rates, durations, and 1-click re-runs.",
                Some((Icon::ShieldCheck, "Go to Validate")),
            ) {
                app.route = Route::Validate;
            }
        });
        return;
    }

    // Filter toolbar card
    card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                paint_icon(ui.painter(), r, Icon::Search, palette.text_muted);
                ui.add(
                    egui::TextEdit::singleline(&mut app.history_filter.query)
                        .hint_text("Search file or spec…")
                        .desired_width(210.0),
                );
            });

            let status_tabs = [
                (HistoryStatusFilter::All, Icon::Filter, "All".into()),
                (
                    HistoryStatusFilter::Passed,
                    Icon::CheckCircle,
                    "Passed".into(),
                ),
                (HistoryStatusFilter::Failed, Icon::XCircle, "Failed".into()),
                (
                    HistoryStatusFilter::Truncated,
                    Icon::AlertTriangle,
                    "Truncated".into(),
                ),
            ];
            segmented_tabs(ui, palette, &mut app.history_filter.status, &status_tabs);

            let specs = app.history.distinct_specs();
            let spec_label = app
                .history_filter
                .spec
                .clone()
                .unwrap_or_else(|| "All specs".into());
            egui::ComboBox::from_id_salt("history_spec_filter")
                .selected_text(spec_label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut app.history_filter.spec, None, "All specs");
                    for sp in &specs {
                        ui.selectable_value(&mut app.history_filter.spec, Some(sp.clone()), sp);
                    }
                });

            if secondary_button(
                ui,
                palette,
                Some(Icon::X),
                "Reset",
                app.history_filter.is_active(),
            )
            .clicked()
            {
                app.history_filter = Default::default();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if app.confirm_clear_history {
                    if danger_button(ui, palette, Some(Icon::Trash), "Confirm Clear All", true)
                        .clicked()
                    {
                        app.history.clear();
                        app.save_history();
                        app.confirm_clear_history = false;
                        app.notify("Cleared validation history", true);
                    }
                    if secondary_button(ui, palette, None, "Cancel", true).clicked() {
                        app.confirm_clear_history = false;
                    }
                } else if danger_button(ui, palette, Some(Icon::Trash), "Clear History", true)
                    .clicked()
                {
                    app.confirm_clear_history = true;
                }
            });
        });
    });

    ui.add_space(12.0);

    let filtered_indices = app.history_filter.apply(app.history.entries());
    let entries: Vec<_> = filtered_indices
        .iter()
        .filter_map(|&idx| app.history.entries().get(idx).cloned())
        .collect();

    let mut open_id: Option<u64> = None;
    let mut rerun_id: Option<u64> = None;
    let mut delete_id: Option<u64> = None;

    card(ui, palette, |ui| {
        if entries.is_empty() {
            empty_state(
                ui,
                palette,
                Icon::Search,
                "No matching runs",
                "Try clearing or adjusting your search and status filters.",
                None,
            );
            return;
        }

        egui::ScrollArea::vertical()
            .id_salt("history_table_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("history_table_grid")
                    .num_columns(8)
                    .striped(true)
                    .spacing([10.0, 10.0])
                    .show(ui, |ui| {
                        for heading in [
                            "Status",
                            "File",
                            "Spec",
                            "Rows / Invalid",
                            "Pass Rate",
                            "Duration",
                            "Ran At",
                            "Actions",
                        ] {
                            ui.label(
                                RichText::new(heading)
                                    .size(12.0)
                                    .strong()
                                    .color(palette.text_secondary),
                            );
                        }
                        ui.end_row();

                        for entry in &entries {
                            if entry.truncated {
                                pill_badge(
                                    ui,
                                    Some(Icon::AlertTriangle),
                                    "Truncated",
                                    palette.warning,
                                    palette.warning_soft,
                                );
                            } else if entry.passed {
                                pill_badge(
                                    ui,
                                    Some(Icon::CheckCircle),
                                    "Passed",
                                    palette.success,
                                    palette.success_soft,
                                );
                            } else {
                                pill_badge(
                                    ui,
                                    Some(Icon::XCircle),
                                    "Failed",
                                    palette.danger,
                                    palette.danger_soft,
                                );
                            }

                            ui.vertical(|ui| {
                                ui.set_min_width(145.0);
                                ui.set_max_width(185.0);
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&entry.file_name)
                                            .strong()
                                            .color(palette.text_primary),
                                    )
                                    .truncate(),
                                );
                                let parent = entry
                                    .file_path
                                    .parent()
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_default();
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&parent).size(11.0).color(palette.text_muted),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(entry.file_path.display().to_string());
                            });

                            pill_badge(ui, None, &entry.spec, palette.accent, palette.accent_soft);

                            ui.label(
                                RichText::new(format!(
                                    "{} / {} err",
                                    format_count(entry.data_lines),
                                    format_count(entry.invalid_lines)
                                ))
                                .color(palette.text_primary),
                            );

                            ui.horizontal(|ui| {
                                let bar_w = 40.0;
                                let (bar_rect, _) =
                                    ui.allocate_exact_size(Vec2::new(bar_w, 6.0), Sense::hover());
                                ui.painter().rect_filled(
                                    bar_rect,
                                    CornerRadius::same(3),
                                    palette.surface_elevated,
                                );
                                let frac = (entry.pass_rate / 100.0).clamp(0.0, 1.0) as f32;
                                let fill_rect = egui::Rect::from_min_size(
                                    bar_rect.min,
                                    Vec2::new(bar_w * frac, 6.0),
                                );
                                let color = if entry.pass_rate >= 100.0 {
                                    palette.success
                                } else if entry.pass_rate >= 90.0 {
                                    palette.warning
                                } else {
                                    palette.danger
                                };
                                ui.painter()
                                    .rect_filled(fill_rect, CornerRadius::same(3), color);
                                ui.label(
                                    RichText::new(format!("{:.1}%", entry.pass_rate))
                                        .size(12.0)
                                        .color(palette.text_secondary),
                                );
                            });

                            ui.label(
                                RichText::new(format_duration_ms(entry.duration_ms))
                                    .color(palette.text_secondary),
                            );

                            ui.label(
                                RichText::new(pretty_timestamp(&entry.ran_at))
                                    .size(12.0)
                                    .color(palette.text_secondary),
                            );

                            ui.horizontal(|ui| {
                                let cached = app.history.has_cached_report(entry.id);
                                let exists = entry.file_path.is_file();

                                if cached
                                    && secondary_button(
                                        ui,
                                        palette,
                                        Some(Icon::ArrowRight),
                                        "Open",
                                        true,
                                    )
                                    .on_hover_text("Open cached validation report")
                                    .clicked()
                                {
                                    open_id = Some(entry.id);
                                }

                                let rerun_resp = secondary_button(
                                    ui,
                                    palette,
                                    Some(Icon::RefreshCw),
                                    "Re-run",
                                    exists,
                                );
                                let rerun_resp = if exists {
                                    rerun_resp.on_hover_text("Run validation again on this file")
                                } else {
                                    rerun_resp.on_hover_text("File no longer exists on disk")
                                };
                                if rerun_resp.clicked() {
                                    rerun_id = Some(entry.id);
                                }

                                if icon_button(ui, palette, Icon::Trash, "Delete history entry")
                                    .clicked()
                                {
                                    delete_id = Some(entry.id);
                                }
                            });

                            ui.end_row();
                        }
                    });
            });
    });

    if let Some(id) = open_id {
        app.open_history_entry(id, ctx);
    } else if let Some(id) = rerun_id {
        app.rerun_history_entry(id, ctx);
    } else if let Some(id) = delete_id {
        app.history.remove(id);
        app.save_history();
    }
}
