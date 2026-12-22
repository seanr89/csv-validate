//! All-templates overview, configuration inspector, JSON viewer, and CSV-to-spec wizard modal.

use std::path::Path;

use eframe::egui::{self, CornerRadius, Margin, RichText, Sense, Stroke, Vec2};

use csv_validate_core::{
    FileConfig, SpecDescriptor, TemplateEntry, TemplateStatus, parse_and_validate_spec_json,
};
use csv_validate_gui::engine::{Engine, spec_file_name};
use csv_validate_gui::spec_editor::SpecEditorDraft;
use csv_validate_gui::{format_delimiter_badge, storage};

use super::super::components::{
    card, empty_state, pill_badge, primary_button, secondary_button, segmented_tabs, subtle_well,
    type_badge,
};
use super::super::icons::{Icon, paint_icon};
use super::super::theme::Palette;
use super::super::{
    ClientApp, FILE_EXTENSIONS, Route, SpecDetailTab, SpecViewMode, SpecsState,
    TemplateStatusFilter, file_name,
};

pub fn show(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette, ctx: &egui::Context) {
    if app.spec_browser.editor.is_some() {
        super::spec_editor::show(app, ui, palette, ctx);
        return;
    }

    // Top action bar
    card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            let mode_tabs = [
                (
                    SpecViewMode::Overview,
                    Icon::FileSpreadsheet,
                    format!("All Templates ({})", app.templates.len()),
                ),
                (
                    SpecViewMode::Detail,
                    Icon::FileCode,
                    "Detail Inspector".to_string(),
                ),
            ];
            segmented_tabs(ui, palette, &mut app.spec_browser.view_mode, &mode_tabs);

            let dir_label = app
                .engine
                .as_ref()
                .map(|e| e.spec_dir().display().to_string())
                .unwrap_or_else(|_| "Not resolved".into());
            let max_dir_w = (ui.available_width() - 530.0).clamp(120.0, 360.0);
            path_pill_badge(ui, palette, &dir_label, max_dir_w);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button(
                    ui,
                    palette,
                    Some(Icon::Sparkles),
                    "Generate from CSV",
                    app.engine.is_ok(),
                )
                .clicked()
                {
                    app.spec_browser.infer_modal.open = true;
                    app.spec_browser.infer_modal.error = None;
                }

                if secondary_button(ui, palette, Some(Icon::Plus), "New Template", true).clicked() {
                    app.spec_browser.editor = Some(SpecEditorDraft::new_blank());
                }

                if let Ok(engine) = &app.engine {
                    let spec_dir = engine.spec_dir().to_path_buf();
                    if secondary_button(ui, palette, Some(Icon::FolderOpen), "Open Folder", true)
                        .clicked()
                        && let Err(err) = open_in_file_manager(&spec_dir)
                    {
                        app.notify(format!("Unable to open folder: {err}"), false);
                    }
                }

                if secondary_button(ui, palette, Some(Icon::RefreshCw), "Reload", true).clicked() {
                    app.refresh_engine_and_specs(ctx);
                    app.notify("Reloaded specifications", true);
                }
            });
        });
    });

    ui.add_space(12.0);
    match &app.specs_state {
        SpecsState::Loading => {
            card(ui, palette, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading specifications…");
                });
            });
            return;
        }
        SpecsState::Failed(err) => {
            let err = err.clone();
            card(ui, palette, |ui| {
                if empty_state(
                    ui,
                    palette,
                    Icon::AlertTriangle,
                    "Specifications directory unavailable",
                    &err,
                    Some((Icon::Settings, "Open Configuration")),
                ) {
                    app.route = Route::Settings;
                }
            });
            return;
        }
        SpecsState::Ready if app.templates.is_empty() => {
            card(ui, palette, |ui| {
                if empty_state(
                    ui,
                    palette,
                    Icon::FileCode,
                    "No specification templates found",
                    "Generate a starter specification from a sample CSV or place *_Spec.json files in your specs folder.",
                    Some((Icon::Sparkles, "Generate from CSV")),
                ) {
                    app.spec_browser.infer_modal.open = true;
                }
            });
            return;
        }
        SpecsState::Ready => {}
    }

    match app.spec_browser.view_mode {
        SpecViewMode::Overview => show_overview(app, ui, palette),
        SpecViewMode::Detail => {
            // Master-detail split
            ui.horizontal_top(|ui| {
                let total_w = ui.available_width();
                let left_w = (total_w * 0.28).clamp(230.0, 290.0);
                let right_w = (total_w - left_w - 12.0).max(320.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        template_list_pane(app, ui, palette);
                    },
                );

                ui.add_space(12.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        template_detail_pane(app, ui, palette, ctx);
                    },
                );
            });
        }
    }
}

fn show_overview(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette) {
    let total = app.templates.len();
    let valid_count = app
        .templates
        .iter()
        .filter(|t| t.status == TemplateStatus::Valid)
        .count();
    let empty_count = app
        .templates
        .iter()
        .filter(|t| t.status == TemplateStatus::Empty)
        .count();
    let invalid_count = app
        .templates
        .iter()
        .filter(|t| t.status == TemplateStatus::Invalid)
        .count();

    // Summary & filter bar
    card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            status_filter_pill(
                ui,
                palette,
                &mut app.spec_browser.status_filter,
                TemplateStatusFilter::All,
                &format!("Total ({total})"),
                palette.text_primary,
                palette.surface_elevated,
            );
            status_filter_pill(
                ui,
                palette,
                &mut app.spec_browser.status_filter,
                TemplateStatusFilter::Valid,
                &format!("Valid ({valid_count})"),
                palette.success,
                palette.success_soft,
            );
            status_filter_pill(
                ui,
                palette,
                &mut app.spec_browser.status_filter,
                TemplateStatusFilter::Empty,
                &format!("Empty ({empty_count})"),
                palette.warning,
                palette.warning_soft,
            );
            status_filter_pill(
                ui,
                palette,
                &mut app.spec_browser.status_filter,
                TemplateStatusFilter::Invalid,
                &format!("Invalid ({invalid_count})"),
                palette.danger,
                palette.danger_soft,
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.spec_browser.query)
                        .hint_text("Search name, file, delimiter, flags, columns…")
                        .desired_width(280.0),
                );
                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                paint_icon(ui.painter(), r, Icon::Search, palette.text_muted);
            });
        });
    });

    ui.add_space(10.0);

    let filtered = filtered_templates(
        &app.templates,
        &app.spec_browser.query,
        app.spec_browser.status_filter,
    );

    let mut inspect_id: Option<String> = None;
    let mut edit_entry: Option<TemplateEntry> = None;
    let mut use_spec: Option<String> = None;

    card(ui, palette, |ui| {
        if filtered.is_empty() {
            ui.label(
                RichText::new("No templates match the current search or status filter.")
                    .size(12.5)
                    .color(palette.text_muted),
            );
            return;
        }

        egui::ScrollArea::both()
            .id_salt("all_templates_table_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let cols = OverviewTableColumns::compute(ui.available_width());

                // Header row
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(OverviewTableColumns::ROW_PAD_X as i8, 6))
                    .show(ui, |ui| {
                        ui.set_width(cols.inner_width);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = OverviewTableColumns::COL_GAP;
                            for (heading, width, layout) in [
                                (
                                    "Status",
                                    cols.status,
                                    egui::Layout::left_to_right(egui::Align::Center),
                                ),
                                (
                                    "Template",
                                    cols.template,
                                    egui::Layout::left_to_right(egui::Align::Center),
                                ),
                                (
                                    "Delimiter",
                                    cols.delimiter,
                                    egui::Layout::left_to_right(egui::Align::Center),
                                ),
                                (
                                    "Flags",
                                    cols.flags,
                                    egui::Layout::left_to_right(egui::Align::Center),
                                ),
                                (
                                    "Columns / Details",
                                    cols.details,
                                    egui::Layout::left_to_right(egui::Align::Center),
                                ),
                                (
                                    "Actions",
                                    cols.actions,
                                    egui::Layout::right_to_left(egui::Align::Center),
                                ),
                            ] {
                                table_cell(ui, width, layout, |ui| {
                                    ui.label(
                                        RichText::new(heading)
                                            .size(12.0)
                                            .strong()
                                            .color(palette.text_secondary),
                                    );
                                });
                            }
                        });
                    });

                let (div_rect, _) =
                    ui.allocate_exact_size(Vec2::new(cols.table_width, 1.0), Sense::hover());
                ui.painter().hline(
                    div_rect.x_range(),
                    div_rect.center().y,
                    Stroke::new(1.0, palette.border_subtle),
                );
                ui.add_space(4.0);

                for (idx, entry) in filtered.iter().enumerate() {
                    let row_fill = if idx % 2 == 1 {
                        ui.visuals().faint_bg_color
                    } else {
                        egui::Color32::TRANSPARENT
                    };

                    egui::Frame::new()
                        .fill(row_fill)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(OverviewTableColumns::ROW_PAD_X as i8, 8))
                        .show(ui, |ui| {
                            ui.set_width(cols.inner_width);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = OverviewTableColumns::COL_GAP;

                                // Status
                                table_cell(
                                    ui,
                                    cols.status,
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        status_badge(ui, palette, entry.status);
                                    },
                                );

                                // Template
                                let name_resp = table_cell(
                                    ui,
                                    cols.template,
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&entry.display_name)
                                                    .size(13.5)
                                                    .strong()
                                                    .color(palette.text_primary),
                                            )
                                            .selectable(false)
                                            .truncate(),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&entry.source_file)
                                                    .size(11.0)
                                                    .monospace()
                                                    .color(palette.text_muted),
                                            )
                                            .selectable(false)
                                            .truncate(),
                                        );
                                    },
                                )
                                .response
                                .interact(Sense::click())
                                .on_hover_text(format!(
                                    "{} ({})",
                                    entry.display_name, entry.source_file
                                ))
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if name_resp.clicked() {
                                    inspect_id = Some(entry.id.clone());
                                }

                                // Delimiter
                                table_cell(
                                    ui,
                                    cols.delimiter,
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        if let Some(desc) = &entry.descriptor {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format_delimiter_badge(
                                                        &desc.delimiter,
                                                    ))
                                                    .size(12.0)
                                                    .color(palette.text_secondary),
                                                )
                                                .truncate(),
                                            );
                                        } else {
                                            ui.label(RichText::new("—").color(palette.text_muted));
                                        }
                                    },
                                );

                                // Flags
                                table_cell(
                                    ui,
                                    cols.flags,
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        if let Some(desc) = &entry.descriptor {
                                            ui.horizontal_wrapped(|ui| {
                                                render_flag_badges(ui, palette, desc);
                                            });
                                        } else {
                                            ui.label(RichText::new("—").color(palette.text_muted));
                                        }
                                    },
                                );

                                // Columns / Details
                                table_cell(
                                    ui,
                                    cols.details,
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        match (&entry.summary, entry.status) {
                                            (
                                                Some(summary),
                                                TemplateStatus::Valid | TemplateStatus::Empty,
                                            ) => {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(format!(
                                                            "{} cols ({} req · {} opt)",
                                                            summary.column_count,
                                                            summary.required_count,
                                                            summary.nullable_count
                                                        ))
                                                        .size(12.0)
                                                        .color(palette.text_primary),
                                                    )
                                                    .truncate(),
                                                );
                                                let rules = summary.total_constrained_rules();
                                                if rules > 0 {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(format!(
                                                                "{rules} constrained rule(s)"
                                                            ))
                                                            .size(11.0)
                                                            .color(palette.text_muted),
                                                        )
                                                        .truncate(),
                                                    );
                                                }
                                            }
                                            _ => {
                                                let msg = entry
                                                    .error
                                                    .as_deref()
                                                    .unwrap_or("Failed load validation");
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(msg)
                                                            .size(11.5)
                                                            .color(palette.danger),
                                                    )
                                                    .wrap(),
                                                )
                                                .on_hover_text(msg);
                                            }
                                        }
                                    },
                                );

                                // Actions (right-aligned; emitted right-to-left for [Inspect] [Edit] [Use])
                                table_cell(
                                    ui,
                                    cols.actions,
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if entry.status == TemplateStatus::Valid
                                            && let Some(desc) = &entry.descriptor
                                            && primary_button(ui, palette, None, "Use", true)
                                                .clicked()
                                        {
                                            use_spec = Some(desc.file_type.clone());
                                        }
                                        if secondary_button(ui, palette, None, "Edit", true)
                                            .clicked()
                                        {
                                            edit_entry = Some((*entry).clone());
                                        }
                                        if secondary_button(ui, palette, None, "Inspect", true)
                                            .clicked()
                                        {
                                            inspect_id = Some(entry.id.clone());
                                        }
                                    },
                                );
                            });
                        });
                }
            });
    });

    if let Some(entry) = edit_entry {
        app.spec_browser.editor = Some(SpecEditorDraft::from_template_entry(&entry));
    }
    if let Some(id) = inspect_id {
        app.spec_browser.selected = Some(id);
        app.spec_browser.cached_json_for = None;
        app.spec_browser.column_query.clear();
        app.spec_browser.view_mode = SpecViewMode::Detail;
    }
    if let Some(spec) = use_spec {
        app.selected_spec = Some(spec);
        app.route = Route::Validate;
    }
}

fn template_list_pane(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette) {
    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
            paint_icon(ui.painter(), r, Icon::Search, palette.text_muted);
            ui.add(
                egui::TextEdit::singleline(&mut app.spec_browser.query)
                    .hint_text("Filter templates…")
                    .desired_width(ui.available_width()),
            );
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            status_filter_pill(
                ui,
                palette,
                &mut app.spec_browser.status_filter,
                TemplateStatusFilter::All,
                "All",
                palette.text_secondary,
                palette.surface_elevated,
            );
            status_filter_pill(
                ui,
                palette,
                &mut app.spec_browser.status_filter,
                TemplateStatusFilter::Valid,
                "Valid",
                palette.success,
                palette.success_soft,
            );
            status_filter_pill(
                ui,
                palette,
                &mut app.spec_browser.status_filter,
                TemplateStatusFilter::Empty,
                "Empty",
                palette.warning,
                palette.warning_soft,
            );
            status_filter_pill(
                ui,
                palette,
                &mut app.spec_browser.status_filter,
                TemplateStatusFilter::Invalid,
                "Invalid",
                palette.danger,
                palette.danger_soft,
            );
        });
        ui.add_space(8.0);

        let filtered = filtered_templates(
            &app.templates,
            &app.spec_browser.query,
            app.spec_browser.status_filter,
        );

        egui::ScrollArea::vertical()
            .id_salt("spec_list_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if filtered.is_empty() {
                    ui.label(
                        RichText::new("No matching templates")
                            .size(12.0)
                            .color(palette.text_muted),
                    );
                    return;
                }
                for entry in filtered {
                    let selected = app
                        .spec_browser
                        .selected
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case(&entry.id));
                    let fill = if selected {
                        palette.accent_soft
                    } else {
                        palette.surface_elevated
                    };
                    let stroke = Stroke::new(
                        1.0,
                        if selected {
                            palette.accent
                        } else {
                            palette.border_subtle
                        },
                    );
                    let resp = egui::Frame::new()
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&entry.display_name)
                                        .size(13.5)
                                        .strong()
                                        .color(if selected {
                                            palette.accent
                                        } else {
                                            palette.text_primary
                                        }),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        status_badge(ui, palette, entry.status);
                                    },
                                );
                            });
                            ui.add_space(3.0);
                            let meta = match &entry.descriptor {
                                Some(desc) => format!(
                                    "{} · {} · {} cols",
                                    entry.source_file,
                                    format_delimiter_badge(&desc.delimiter),
                                    desc.columns.len()
                                ),
                                None => entry.source_file.clone(),
                            };
                            ui.label(RichText::new(meta).size(11.0).color(palette.text_secondary));
                        })
                        .response
                        .interact(Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);

                    if resp.clicked() {
                        app.spec_browser.selected = Some(entry.id.clone());
                        app.spec_browser.cached_json_for = None;
                        app.spec_browser.column_query.clear();
                    }
                    ui.add_space(6.0);
                }
            });
    });
}

fn template_detail_pane(
    app: &mut ClientApp,
    ui: &mut egui::Ui,
    palette: &Palette,
    ctx: &egui::Context,
) {
    let Some(entry) = app
        .spec_browser
        .selected
        .as_deref()
        .and_then(|id| app.templates.iter().find(|t| t.id.eq_ignore_ascii_case(id)))
        .cloned()
    else {
        card(ui, palette, |ui| {
            empty_state(
                ui,
                palette,
                Icon::FileCode,
                "Select a template",
                "Choose a template on the left to inspect its full configuration, column rules, or load errors.",
                None,
            );
        });
        return;
    };

    // Refresh cached JSON if needed
    if app.spec_browser.cached_json_for.as_deref() != Some(entry.id.as_str()) {
        app.spec_browser.cached_json = app
            .engine
            .as_ref()
            .ok()
            .and_then(|e| e.format_template_json(&entry).ok())
            .or_else(|| entry.raw_content.clone())
            .or_else(|| {
                entry
                    .descriptor
                    .as_ref()
                    .and_then(|d| serde_json::to_string_pretty(d).ok())
            })
            .unwrap_or_default();
        app.spec_browser.cached_json_for = Some(entry.id.clone());
    }

    card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(&entry.display_name)
                    .size(18.0)
                    .strong()
                    .color(palette.text_primary),
            );
            status_badge(ui, palette, entry.status);
            pill_badge(
                ui,
                Some(Icon::FileCode),
                &entry.source_file,
                palette.text_secondary,
                palette.surface_elevated,
            );
            if let Some(desc) = &entry.descriptor {
                pill_badge(
                    ui,
                    None,
                    &format_delimiter_badge(&desc.delimiter),
                    palette.text_secondary,
                    palette.surface_elevated,
                );
                render_flag_badges(ui, palette, desc);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_use = entry.status == TemplateStatus::Valid && entry.descriptor.is_some();
                if primary_button(
                    ui,
                    palette,
                    Some(Icon::ArrowRight),
                    "Use in Validator",
                    can_use,
                )
                .clicked()
                    && let Some(desc) = &entry.descriptor
                {
                    app.selected_spec = Some(desc.file_type.clone());
                    app.route = Route::Validate;
                }
                if secondary_button(
                    ui,
                    palette,
                    Some(Icon::SlidersHorizontal),
                    "Edit Template",
                    true,
                )
                .clicked()
                {
                    app.spec_browser.editor = Some(SpecEditorDraft::from_template_entry(&entry));
                }
                if secondary_button(
                    ui,
                    palette,
                    Some(Icon::Copy),
                    "Copy JSON",
                    !app.spec_browser.cached_json.is_empty(),
                )
                .clicked()
                {
                    ctx.copy_text(app.spec_browser.cached_json.clone());
                    app.notify(
                        format!("Copied '{}' JSON to clipboard", entry.display_name),
                        true,
                    );
                }
                if secondary_button(
                    ui,
                    palette,
                    Some(Icon::FolderOpen),
                    "Reveal in Folder",
                    true,
                )
                .clicked()
                {
                    let parent = Path::new(&entry.source_path)
                        .parent()
                        .unwrap_or_else(|| Path::new(&entry.source_path));
                    if let Err(err) = open_in_file_manager(parent) {
                        app.notify(format!("Unable to open folder: {err}"), false);
                    }
                }
            });
        });

        ui.add_space(4.0);
        ui.label(
            RichText::new(format!("Source path: {}", entry.source_path))
                .size(11.0)
                .monospace()
                .color(palette.text_muted),
        );

        ui.add_space(10.0);

        if entry.status == TemplateStatus::Invalid {
            egui::Frame::new()
                .fill(palette.danger_soft)
                .stroke(Stroke::new(1.0, palette.danger.gamma_multiply(0.5)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        paint_icon(ui.painter(), r, Icon::XCircle, palette.danger);
                        ui.label(
                            RichText::new("Load Validation Failed")
                                .strong()
                                .color(palette.danger),
                        );
                    });
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                entry
                                    .error
                                    .as_deref()
                                    .unwrap_or("Unknown specification load error."),
                            )
                            .size(12.0)
                            .color(palette.text_primary),
                        )
                        .wrap(),
                    );
                });

            ui.add_space(10.0);
            ui.label(
                RichText::new("Raw File Content (read-only)")
                    .size(12.0)
                    .strong()
                    .color(palette.text_secondary),
            );
            ui.add_space(4.0);
            render_readonly_json(
                ui,
                palette,
                "invalid_raw_json_scroll",
                &app.spec_browser.cached_json,
            );
            return;
        }

        let Some(desc) = &entry.descriptor else {
            return;
        };

        // Summary metrics strip
        if let Some(summary) = &entry.summary {
            subtle_well(ui, palette, |ui| {
                ui.horizontal_wrapped(|ui| {
                    pill_badge(
                        ui,
                        None,
                        &format!("{} columns", summary.column_count),
                        palette.accent,
                        palette.accent_soft,
                    );
                    pill_badge(
                        ui,
                        None,
                        &format!("{} required", summary.required_count),
                        palette.warning,
                        palette.warning_soft,
                    );
                    pill_badge(
                        ui,
                        None,
                        &format!("{} nullable", summary.nullable_count),
                        palette.text_secondary,
                        palette.surface,
                    );
                    if summary.total_constrained_rules() > 0 {
                        pill_badge(
                            ui,
                            None,
                            &format!(
                                "{} length · {} enum · {} format",
                                summary.length_constrained_count,
                                summary.enum_constrained_count,
                                summary.format_constrained_count
                            ),
                            palette.info,
                            palette.info_soft,
                        );
                    }
                    if summary.custom_error_message_count > 0 {
                        pill_badge(
                            ui,
                            None,
                            &format!("{} custom errors", summary.custom_error_message_count),
                            palette.text_secondary,
                            palette.surface,
                        );
                    }
                    for (kind, count) in &summary.types_breakdown {
                        pill_badge(
                            ui,
                            None,
                            &format!("{kind}: {count}"),
                            palette.text_secondary,
                            palette.surface_elevated,
                        );
                    }
                });
            });
            ui.add_space(10.0);
        }

        let tabs = [
            (
                SpecDetailTab::Columns,
                Icon::FileSpreadsheet,
                format!("Columns & Rules ({})", desc.columns.len()),
            ),
            (
                SpecDetailTab::Json,
                Icon::FileCode,
                "Raw JSON (read-only)".to_string(),
            ),
        ];
        segmented_tabs(ui, palette, &mut app.spec_browser.detail_tab, &tabs);
        ui.add_space(10.0);

        match app.spec_browser.detail_tab {
            SpecDetailTab::Columns => {
                if desc.columns.is_empty() {
                    empty_state(
                        ui,
                        palette,
                        Icon::AlertTriangle,
                        "No columns defined",
                        "This template parsed cleanly but defines zero columns, so it cannot be used to validate files yet.",
                        None,
                    );
                    return;
                }
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    paint_icon(ui.painter(), r, Icon::Search, palette.text_muted);
                    ui.add(
                        egui::TextEdit::singleline(&mut app.spec_browser.column_query)
                            .hint_text("Search columns by name, type, or allowed values…")
                            .desired_width(280.0),
                    );
                });
                ui.add_space(8.0);
                let col_needle = app.spec_browser.column_query.trim().to_lowercase();
                egui::ScrollArea::vertical()
                    .id_salt("spec_columns_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("spec_columns_table")
                            .num_columns(6)
                            .striped(true)
                            .spacing([14.0, 8.0])
                            .show(ui, |ui| {
                                for heading in
                                    ["#", "Column", "Type", "Nullable", "Length", "Constraints"]
                                {
                                    ui.label(
                                        RichText::new(heading)
                                            .size(12.0)
                                            .strong()
                                            .color(palette.text_secondary),
                                    );
                                }
                                ui.end_row();

                                for col in &desc.columns {
                                    if !col_needle.is_empty()
                                        && !col.name.to_lowercase().contains(&col_needle)
                                        && !col.kind.to_lowercase().contains(&col_needle)
                                        && !col.rule_summary().to_lowercase().contains(&col_needle)
                                    {
                                        continue;
                                    }
                                    ui.label(
                                        RichText::new(col.index.to_string())
                                            .monospace()
                                            .color(palette.text_muted),
                                    );
                                    let name_resp = ui.label(
                                        RichText::new(&col.name)
                                            .strong()
                                            .color(palette.text_primary),
                                    );
                                    if let Some(err_msg) = &col.error_message {
                                        name_resp
                                            .on_hover_text(format!("Error message: {err_msg}"));
                                    }

                                    type_badge(ui, palette, &col.kind);

                                    if col.is_nullable {
                                        pill_badge(
                                            ui,
                                            None,
                                            "Nullable",
                                            palette.text_secondary,
                                            palette.surface_elevated,
                                        );
                                    } else {
                                        pill_badge(
                                            ui,
                                            None,
                                            "Required",
                                            palette.warning,
                                            palette.warning_soft,
                                        );
                                    }

                                    let len_label = match (col.min_length, col.max_length) {
                                        (Some(min), Some(max)) => format!("{min}..={max}"),
                                        (Some(min), None) => format!(">= {min}"),
                                        (None, Some(max)) => format!("<= {max}"),
                                        (None, None) => "—".into(),
                                    };
                                    ui.label(
                                        RichText::new(len_label)
                                            .monospace()
                                            .color(palette.text_secondary),
                                    );

                                    let mut constraints = Vec::new();
                                    if let Some(vals) =
                                        col.allowed_values.as_ref().filter(|v| !v.is_empty())
                                    {
                                        constraints.push(format!("enum: {}", vals.join(", ")));
                                    }
                                    if let Some(fmts) =
                                        col.formats.as_ref().filter(|f| !f.is_empty())
                                    {
                                        constraints.push(format!("fmt: {}", fmts.join(", ")));
                                    }
                                    if let Some(err) =
                                        col.error_message.as_ref().filter(|e| !e.is_empty())
                                    {
                                        constraints.push(err.clone());
                                    }
                                    let summary = if constraints.is_empty() {
                                        "—".into()
                                    } else {
                                        constraints.join(" · ")
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&summary)
                                                .size(12.0)
                                                .color(palette.text_secondary),
                                        )
                                        .wrap(),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
            }
            SpecDetailTab::Json => {
                render_readonly_json(
                    ui,
                    palette,
                    "spec_raw_json_scroll",
                    &app.spec_browser.cached_json,
                );
            }
        }
    });
}

fn render_readonly_json(ui: &mut egui::Ui, palette: &Palette, scroll_id: &str, json: &str) {
    subtle_well(ui, palette, |ui| {
        egui::ScrollArea::vertical()
            .id_salt(scroll_id)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut readonly = json;
                ui.add(
                    egui::TextEdit::multiline(&mut readonly)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(ui.available_width()),
                );
            });
    });
}

fn render_flag_badges(ui: &mut egui::Ui, palette: &Palette, desc: &SpecDescriptor) {
    pill_badge(
        ui,
        None,
        if desc.header_line {
            "Header row"
        } else {
            "Headerless"
        },
        palette.text_secondary,
        palette.surface_elevated,
    );
    if desc.has_footer {
        pill_badge(ui, None, "Has Footer", palette.info, palette.info_soft);
    }
    if desc.quoting {
        pill_badge(
            ui,
            None,
            "RFC-4180 Quoting",
            palette.info,
            palette.info_soft,
        );
    }
    if desc.map_by_header {
        pill_badge(ui, None, "Map by Header", palette.info, palette.info_soft);
    }
}

fn status_badge(ui: &mut egui::Ui, palette: &Palette, status: TemplateStatus) {
    match status {
        TemplateStatus::Valid => {
            pill_badge(ui, None, "Valid", palette.success, palette.success_soft);
        }
        TemplateStatus::Empty => {
            pill_badge(ui, None, "Empty", palette.warning, palette.warning_soft);
        }
        TemplateStatus::Invalid => {
            pill_badge(ui, None, "Invalid", palette.danger, palette.danger_soft);
        }
    }
}

fn status_filter_pill(
    ui: &mut egui::Ui,
    palette: &Palette,
    current: &mut TemplateStatusFilter,
    target: TemplateStatusFilter,
    label: &str,
    fg: egui::Color32,
    bg: egui::Color32,
) {
    let active = *current == target;
    let fill = if active { bg } else { palette.surface };
    let stroke = Stroke::new(1.0, if active { fg } else { palette.border_subtle });
    let resp = egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(99))
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.5).strong().color(if active {
                fg
            } else {
                palette.text_secondary
            }));
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        *current = target;
    }
}

fn filtered_templates(
    templates: &[TemplateEntry],
    query: &str,
    status_filter: TemplateStatusFilter,
) -> Vec<TemplateEntry> {
    let needle = query.trim().to_lowercase();
    templates
        .iter()
        .filter(|entry| {
            let status_ok = match status_filter {
                TemplateStatusFilter::All => true,
                TemplateStatusFilter::Valid => entry.status == TemplateStatus::Valid,
                TemplateStatusFilter::Empty => entry.status == TemplateStatus::Empty,
                TemplateStatusFilter::Invalid => entry.status == TemplateStatus::Invalid,
            };
            if !status_ok {
                return false;
            }
            if needle.is_empty() {
                return true;
            }
            if entry.display_name.to_lowercase().contains(&needle)
                || entry.source_file.to_lowercase().contains(&needle)
                || entry.status.to_string().contains(&needle)
                || entry
                    .error
                    .as_deref()
                    .is_some_and(|e| e.to_lowercase().contains(&needle))
            {
                return true;
            }
            if let Some(desc) = &entry.descriptor {
                if desc.delimiter.to_lowercase().contains(&needle)
                    || format_delimiter_badge(&desc.delimiter)
                        .to_lowercase()
                        .contains(&needle)
                    || (desc.header_line && "header".contains(&needle))
                    || (!desc.header_line && "headerless".contains(&needle))
                    || (desc.has_footer && "footer".contains(&needle))
                    || (desc.quoting && "quoting".contains(&needle))
                    || (desc.map_by_header && "map by header".contains(&needle))
                {
                    return true;
                }
                if desc.columns.iter().any(|c| {
                    c.name.to_lowercase().contains(&needle)
                        || c.kind.to_lowercase().contains(&needle)
                        || c.rule_summary().to_lowercase().contains(&needle)
                }) {
                    return true;
                }
            }
            false
        })
        .cloned()
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct OverviewTableColumns {
    table_width: f32,
    inner_width: f32,
    status: f32,
    template: f32,
    delimiter: f32,
    flags: f32,
    details: f32,
    actions: f32,
}

impl OverviewTableColumns {
    const ROW_PAD_X: f32 = 10.0;
    const COL_GAP: f32 = 12.0;
    const STATUS_W: f32 = 70.0;
    const DELIMITER_W: f32 = 84.0;
    const ACTIONS_W: f32 = 234.0;
    const MIN_TEMPLATE_W: f32 = 150.0;
    const MIN_FLAGS_W: f32 = 110.0;
    const MIN_DETAILS_W: f32 = 160.0;
    const MIN_TABLE_WIDTH: f32 = 2.0 * Self::ROW_PAD_X
        + 5.0 * Self::COL_GAP
        + Self::STATUS_W
        + Self::MIN_TEMPLATE_W
        + Self::DELIMITER_W
        + Self::MIN_FLAGS_W
        + Self::MIN_DETAILS_W
        + Self::ACTIONS_W;

    fn compute(available_width: f32) -> Self {
        let table_width = available_width.max(Self::MIN_TABLE_WIDTH);
        let inner_width = table_width - 2.0 * Self::ROW_PAD_X;
        let extra = (table_width - Self::MIN_TABLE_WIDTH).max(0.0);
        Self {
            table_width,
            inner_width,
            status: Self::STATUS_W,
            template: Self::MIN_TEMPLATE_W + extra * 0.42,
            delimiter: Self::DELIMITER_W,
            flags: Self::MIN_FLAGS_W + extra * 0.16,
            details: Self::MIN_DETAILS_W + extra * 0.42,
            actions: Self::ACTIONS_W,
        }
    }
}

fn table_cell<R>(
    ui: &mut egui::Ui,
    width: f32,
    layout: egui::Layout,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    ui.allocate_ui_with_layout(Vec2::new(width, 0.0), layout, |ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        add_contents(ui)
    })
}

fn path_pill_badge(ui: &mut egui::Ui, palette: &Palette, label: &str, max_width: f32) {
    let resp = egui::Frame::new()
        .fill(palette.surface_elevated)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.set_max_width((max_width - 16.0).max(40.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                paint_icon(ui.painter(), rect, Icon::FolderOpen, palette.text_secondary);
                ui.add(
                    egui::Label::new(
                        RichText::new(label)
                            .size(11.5)
                            .strong()
                            .color(palette.text_secondary),
                    )
                    .truncate(),
                );
            });
        })
        .response;
    resp.on_hover_text(label);
}

/// Renders the "Generate Spec from CSV" wizard modal when `infer_modal.open` is true.
pub fn show_infer_modal(app: &mut ClientApp, ctx: &egui::Context, palette: &Palette) {
    if !app.spec_browser.infer_modal.open {
        return;
    }

    let mut open = app.spec_browser.infer_modal.open;
    let mut trigger_infer = false;
    let mut save_to_specs_dir: Option<(String, String)> = None;
    let mut save_json_as: Option<(String, String)> = None;
    let mut copy_json: Option<String> = None;
    let mut open_in_editor: Option<FileConfig> = None;

    egui::Window::new("Generate Specification from Sample CSV")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size([720.0, 620.0])
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            let modal = &mut app.spec_browser.infer_modal;
            ui.label(
                RichText::new("Infer column names, types, nullability, lengths, and date formats from a sample file.")
                    .size(12.5)
                    .color(palette.text_secondary),
            );
            ui.add_space(10.0);

            subtle_well(ui, palette, |ui| {
                ui.horizontal(|ui| {
                    if secondary_button(ui, palette, Some(Icon::FolderOpen), "Choose Sample CSV…", true)
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_title("Select a sample CSV/delimited file")
                            .add_filter("Delimited files", &FILE_EXTENSIONS)
                            .add_filter("All files", &["*"])
                            .pick_file()
                    {
                        modal.sample_file = Some(path);
                        modal.inferred_config = None;
                        modal.edited_json.clear();
                        modal.validation_errors.clear();
                        modal.error = None;
                    }
                    match &modal.sample_file {
                        Some(p) => {
                            ui.label(
                                RichText::new(file_name(p))
                                    .strong()
                                    .color(palette.text_primary),
                            )
                            .on_hover_text(p.display().to_string());
                        }
                        None => {
                            ui.label(RichText::new("No sample file selected").color(palette.text_muted));
                        }
                    }
                });

                ui.add_space(8.0);
                egui::Grid::new("infer_opts_grid")
                    .num_columns(4)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("fileType").size(12.0).color(palette.text_secondary));
                        ui.add(
                            egui::TextEdit::singleline(&mut modal.file_type)
                                .hint_text("Auto from filename")
                                .desired_width(150.0),
                        );

                        ui.label(RichText::new("Delimiter").size(12.0).color(palette.text_secondary));
                        let delim_label = match modal.delimiter.as_str() {
                            "auto" => "Auto-detect",
                            "," => ", (Comma)",
                            "|" => "| (Pipe)",
                            r"\t" => "TAB",
                            ";" => "; (Semicolon)",
                            other => other,
                        };
                        egui::ComboBox::from_id_salt("infer_delim_select")
                            .selected_text(delim_label)
                            .width(130.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut modal.delimiter, "auto".into(), "Auto-detect");
                                ui.selectable_value(&mut modal.delimiter, ",".into(), ", (Comma)");
                                ui.selectable_value(&mut modal.delimiter, "|".into(), "| (Pipe)");
                                ui.selectable_value(&mut modal.delimiter, r"\t".into(), "TAB");
                                ui.selectable_value(&mut modal.delimiter, ";".into(), "; (Semicolon)");
                            });
                        ui.end_row();

                        ui.label(RichText::new("Max rows").size(12.0).color(palette.text_secondary));
                        ui.add(
                            egui::TextEdit::singleline(&mut modal.max_rows)
                                .hint_text("All rows")
                                .desired_width(150.0),
                        );

                        ui.label(
                            RichText::new("Allowed values limit")
                                .size(12.0)
                                .color(palette.text_secondary),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut modal.infer_allowed_values)
                                .hint_text("Off (e.g. 5)")
                                .desired_width(130.0),
                        )
                        .on_hover_text("Infer allowedValues for string columns with at most N distinct values");
                        ui.end_row();
                    });

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut modal.header_line, "Header row");
                    ui.checkbox(&mut modal.quoting, "Force quoting");
                    ui.checkbox(&mut modal.include_length_bounds, "Include length bounds");
                    ui.checkbox(&mut modal.default_nullable, "Default nullable");
                    ui.checkbox(&mut modal.map_by_header, "Map by header");
                    ui.checkbox(&mut modal.has_footer, "Has footer");
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let can_analyze = modal.sample_file.is_some() && !modal.running && app.engine.is_ok();
                    if primary_button(ui, palette, Some(Icon::Sparkles), "Analyze Sample", can_analyze)
                        .clicked()
                    {
                        trigger_infer = true;
                    }
                    if modal.running {
                        ui.spinner();
                        ui.label(RichText::new("Inferring schema…").color(palette.text_secondary));
                    }
                });
            });

            if let Some(err) = &modal.error {
                ui.add_space(8.0);
                ui.label(RichText::new(err).color(palette.danger));
            }

            if !modal.edited_json.is_empty() || modal.inferred_config.is_some() {
                ui.add_space(10.0);
                let is_valid = modal.validation_errors.is_empty() && !modal.edited_json.trim().is_empty();
                let current_ft = modal
                    .inferred_config
                    .as_ref()
                    .map(|c| c.file_type.clone())
                    .unwrap_or_else(|| {
                        if modal.file_type.trim().is_empty() {
                            "custom".into()
                        } else {
                            modal.file_type.trim().to_string()
                        }
                    });
                ui.horizontal_wrapped(|ui| {
                    if let Some(cfg) = &modal.inferred_config {
                        let summary_color = if is_valid {
                            palette.success
                        } else {
                            palette.danger
                        };
                        ui.label(
                            RichText::new(format!(
                                "'{}' ({} columns, delimiter '{}')",
                                cfg.file_type,
                                cfg.validation_configs.len(),
                                format_delimiter_badge(&cfg.delimiter)
                            ))
                            .strong()
                            .color(summary_color),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(
                            ui,
                            palette,
                            Some(Icon::Download),
                            "Save to Specs Dir",
                            is_valid && app.engine.is_ok(),
                        )
                        .clicked()
                        {
                            save_to_specs_dir = Some((current_ft.clone(), modal.edited_json.clone()));
                        }
                        if secondary_button(
                            ui,
                            palette,
                            Some(Icon::FolderOpen),
                            "Save As…",
                            is_valid,
                        )
                        .clicked()
                        {
                            save_json_as = Some((current_ft.clone(), modal.edited_json.clone()));
                        }
                        if secondary_button(ui, palette, Some(Icon::Copy), "Copy JSON", is_valid)
                            .clicked()
                        {
                            copy_json = Some(modal.edited_json.clone());
                        }
                        if secondary_button(
                            ui,
                            palette,
                            Some(Icon::SlidersHorizontal),
                            "Open in Template Editor",
                            modal.inferred_config.is_some()
                                || serde_json::from_str::<FileConfig>(&modal.edited_json).is_ok(),
                        )
                        .clicked()
                        {
                            if let Ok(parsed) = serde_json::from_str::<FileConfig>(&modal.edited_json) {
                                open_in_editor = Some(parsed);
                            } else if let Some(cfg) = modal.inferred_config.clone() {
                                open_in_editor = Some(cfg);
                            }
                        }
                    });
                });

                if !modal.validation_errors.is_empty() {
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(palette.danger_soft)
                        .stroke(Stroke::new(1.0, palette.danger.gamma_multiply(0.5)))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            for err in &modal.validation_errors {
                                ui.label(
                                    RichText::new(format!("• {err}"))
                                        .size(11.5)
                                        .color(palette.danger),
                                );
                            }
                        });
                }

                ui.add_space(6.0);
                subtle_well(ui, palette, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("infer_json_preview")
                        .max_height(220.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if ui
                                .add(
                                    egui::TextEdit::multiline(&mut modal.edited_json)
                                        .font(egui::TextStyle::Monospace)
                                        .desired_width(ui.available_width()),
                                )
                                .changed()
                            {
                                match parse_and_validate_spec_json(&modal.edited_json) {
                                    Ok(cfg) => {
                                        modal.inferred_config = Some(cfg);
                                        modal.validation_errors.clear();
                                    }
                                    Err(errs) => {
                                        modal.validation_errors = errs;
                                    }
                                }
                            }
                        });
                });
            }
        });

    app.spec_browser.infer_modal.open = open;

    if trigger_infer {
        app.start_infer_spec(ctx);
    }
    if let Some(cfg) = open_in_editor {
        let title = format!("Edit {} Template", cfg.file_type);
        app.spec_browser.editor = Some(SpecEditorDraft::from_file_config(&cfg, None, title));
        app.spec_browser.infer_modal.open = false;
        app.route = Route::Specifications;
    }
    if let Some(json) = copy_json {
        ctx.copy_text(json);
        app.notify("Copied specification JSON to clipboard", true);
    }
    if let Some((file_type, json)) = save_to_specs_dir
        && let Ok(engine) = &app.engine
    {
        let path = engine.default_spec_path(&file_type);
        match Engine::save_spec_json(&path, &json) {
            Ok(()) => {
                app.spec_browser.infer_modal.open = false;
                app.spec_browser.selected = Some(file_type);
                app.spec_browser.view_mode = SpecViewMode::Detail;
                app.refresh_engine_and_specs(ctx);
                app.notify(format!("Saved specification to {}", path.display()), true);
            }
            Err(err) => {
                app.spec_browser.infer_modal.error = Some(format!("{err:#}"));
            }
        }
    }
    if let Some((file_type, json)) = save_json_as {
        let pascal = spec_file_name(&file_type);
        let mut dialog = rfd::FileDialog::new()
            .set_file_name(&pascal)
            .add_filter("JSON", &["json"]);
        if let Ok(engine) = &app.engine
            && engine.spec_dir().is_dir()
        {
            dialog = dialog.set_directory(engine.spec_dir());
        }
        if let Some(path) = dialog.save_file() {
            match Engine::save_spec_json(&path, &json) {
                Ok(()) => {
                    app.spec_browser.infer_modal.open = false;
                    app.spec_browser.selected = Some(file_type);
                    app.spec_browser.view_mode = SpecViewMode::Detail;
                    app.refresh_engine_and_specs(ctx);
                    app.notify(format!("Saved specification to {}", path.display()), true);
                }
                Err(err) => {
                    app.spec_browser.infer_modal.error = Some(format!("{err:#}"));
                }
            }
        }
    }
    let _ = storage::GUI_DATA_DIR_ENV; // keep module path clean if unused
}

fn open_in_file_manager(dir: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(dir).spawn()?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer").arg(dir).spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(dir).spawn()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::OverviewTableColumns;

    fn assert_sums_to_table_width(cols: OverviewTableColumns) {
        let content_sum = cols.status
            + cols.template
            + cols.delimiter
            + cols.flags
            + cols.details
            + cols.actions
            + 5.0 * OverviewTableColumns::COL_GAP;
        assert!(
            (content_sum - cols.inner_width).abs() < 1e-3,
            "content_sum ({content_sum}) != inner_width ({})",
            cols.inner_width
        );
        let full_sum = cols.inner_width + 2.0 * OverviewTableColumns::ROW_PAD_X;
        assert!(
            (full_sum - cols.table_width).abs() < 1e-3,
            "full_sum ({full_sum}) != table_width ({})",
            cols.table_width
        );
    }

    #[test]
    fn narrow_viewport_clamps_to_min_table_width() {
        let cols = OverviewTableColumns::compute(640.0);
        assert_eq!(cols.table_width, OverviewTableColumns::MIN_TABLE_WIDTH);
        assert_eq!(cols.status, OverviewTableColumns::STATUS_W);
        assert_eq!(cols.delimiter, OverviewTableColumns::DELIMITER_W);
        assert_eq!(cols.actions, OverviewTableColumns::ACTIONS_W);
        assert_eq!(cols.template, OverviewTableColumns::MIN_TEMPLATE_W);
        assert_eq!(cols.flags, OverviewTableColumns::MIN_FLAGS_W);
        assert_eq!(cols.details, OverviewTableColumns::MIN_DETAILS_W);
        assert_sums_to_table_width(cols);
    }

    #[test]
    fn default_viewport_fills_available_width() {
        let cols = OverviewTableColumns::compute(960.0);
        assert_eq!(cols.table_width, 960.0);
        assert!(cols.template > OverviewTableColumns::MIN_TEMPLATE_W);
        assert!(cols.flags > OverviewTableColumns::MIN_FLAGS_W);
        assert!(cols.details > OverviewTableColumns::MIN_DETAILS_W);
        assert_sums_to_table_width(cols);
    }

    #[test]
    fn wide_viewport_expands_flexible_columns_only() {
        let cols = OverviewTableColumns::compute(1440.0);
        assert_eq!(cols.table_width, 1440.0);
        assert_eq!(cols.status, OverviewTableColumns::STATUS_W);
        assert_eq!(cols.delimiter, OverviewTableColumns::DELIMITER_W);
        assert_eq!(cols.actions, OverviewTableColumns::ACTIONS_W);

        let extra = 1440.0 - OverviewTableColumns::MIN_TABLE_WIDTH;
        assert!(
            (cols.template - (OverviewTableColumns::MIN_TEMPLATE_W + extra * 0.42)).abs() < 1e-3
        );
        assert!((cols.flags - (OverviewTableColumns::MIN_FLAGS_W + extra * 0.16)).abs() < 1e-3);
        assert!((cols.details - (OverviewTableColumns::MIN_DETAILS_W + extra * 0.42)).abs() < 1e-3);
        assert_sums_to_table_width(cols);
    }
}
