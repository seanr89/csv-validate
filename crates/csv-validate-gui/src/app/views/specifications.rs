//! Specifications browser, column rule inspector, JSON viewer, and CSV-to-spec wizard modal.

use std::path::Path;

use eframe::egui::{self, CornerRadius, Margin, RichText, Sense, Stroke, Vec2};

use csv_validate_gui::engine::Engine;
use csv_validate_gui::model::SpecDescriptor;
use csv_validate_gui::{format_delimiter_badge, storage};

use super::super::components::{
    card, empty_state, pill_badge, primary_button, secondary_button, segmented_tabs, subtle_well,
    type_badge,
};
use super::super::icons::{Icon, paint_icon};
use super::super::theme::Palette;
use super::super::{ClientApp, FILE_EXTENSIONS, Route, SpecDetailTab, SpecsState, file_name};

pub fn show(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette, ctx: &egui::Context) {
    // Top action bar
    card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            let dir_label = app
                .engine
                .as_ref()
                .map(|e| e.spec_dir().display().to_string())
                .unwrap_or_else(|_| "Not resolved".into());
            pill_badge(
                ui,
                Some(Icon::FolderOpen),
                &dir_label,
                palette.text_secondary,
                palette.surface_elevated,
            );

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

    if !app.spec_load_errors.is_empty() {
        ui.add_space(10.0);
        egui::Frame::new()
            .fill(palette.warning_soft)
            .stroke(Stroke::new(1.0, palette.warning.gamma_multiply(0.5)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    paint_icon(ui.painter(), r, Icon::AlertTriangle, palette.warning);
                    ui.label(
                        RichText::new(format!(
                            "{} specification file(s) failed load validation",
                            app.spec_load_errors.len()
                        ))
                        .strong()
                        .color(palette.warning),
                    );
                });
                for err in &app.spec_load_errors {
                    ui.label(RichText::new(err).size(11.5).color(palette.text_secondary));
                }
            });
    }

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
        SpecsState::Ready if app.specs.is_empty() => {
            card(ui, palette, |ui| {
                if empty_state(
                    ui,
                    palette,
                    Icon::FileCode,
                    "No populated specifications found",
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

    // Master-detail split
    ui.horizontal_top(|ui| {
        let total_w = ui.available_width();
        let left_w = (total_w * 0.28).clamp(230.0, 290.0);
        let right_w = (total_w - left_w - 12.0).max(320.0);

        ui.allocate_ui_with_layout(
            Vec2::new(left_w, ui.available_height()),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                spec_list_pane(app, ui, palette);
            },
        );

        ui.add_space(12.0);

        ui.allocate_ui_with_layout(
            Vec2::new(right_w, ui.available_height()),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                spec_detail_pane(app, ui, palette, ctx);
            },
        );
    });
}

fn spec_list_pane(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette) {
    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
            paint_icon(ui.painter(), r, Icon::Search, palette.text_muted);
            ui.add(
                egui::TextEdit::singleline(&mut app.spec_browser.query)
                    .hint_text("Filter specifications…")
                    .desired_width(ui.available_width()),
            );
        });
        ui.add_space(8.0);

        let needle = app.spec_browser.query.trim().to_lowercase();
        let filtered: Vec<SpecDescriptor> = app
            .specs
            .iter()
            .filter(|s| needle.is_empty() || s.file_type.to_lowercase().contains(&needle))
            .cloned()
            .collect();

        egui::ScrollArea::vertical()
            .id_salt("spec_list_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if filtered.is_empty() {
                    ui.label(
                        RichText::new("No matching specs")
                            .size(12.0)
                            .color(palette.text_muted),
                    );
                    return;
                }
                for spec in filtered {
                    let selected = app
                        .spec_browser
                        .selected
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case(&spec.file_type));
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
                                ui.label(RichText::new(&spec.file_type).size(13.5).strong().color(
                                    if selected {
                                        palette.accent
                                    } else {
                                        palette.text_primary
                                    },
                                ));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        pill_badge(
                                            ui,
                                            None,
                                            &format!("{} cols", spec.columns.len()),
                                            palette.text_secondary,
                                            palette.surface,
                                        );
                                    },
                                );
                            });
                            ui.add_space(3.0);
                            ui.label(
                                RichText::new(format!(
                                    "{} · {}",
                                    format_delimiter_badge(&spec.delimiter),
                                    if spec.header_line {
                                        "header"
                                    } else {
                                        "no header"
                                    }
                                ))
                                .size(11.5)
                                .color(palette.text_secondary),
                            );
                        })
                        .response
                        .interact(Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);

                    if resp.clicked() {
                        app.spec_browser.selected = Some(spec.file_type.clone());
                        app.spec_browser.cached_json_for = None;
                        app.spec_browser.column_query.clear();
                    }
                    ui.add_space(6.0);
                }
            });
    });
}

fn spec_detail_pane(
    app: &mut ClientApp,
    ui: &mut egui::Ui,
    palette: &Palette,
    ctx: &egui::Context,
) {
    let Some(spec) = app
        .spec_browser
        .selected
        .as_deref()
        .and_then(|name| {
            app.specs
                .iter()
                .find(|s| s.file_type.eq_ignore_ascii_case(name))
        })
        .cloned()
    else {
        card(ui, palette, |ui| {
            empty_state(
                ui,
                palette,
                Icon::FileCode,
                "Select a specification",
                "Choose a specification on the left to inspect its column schema and rules.",
                None,
            );
        });
        return;
    };

    // Refresh cached JSON if needed
    if app.spec_browser.cached_json_for.as_deref() != Some(spec.file_type.as_str()) {
        app.spec_browser.cached_json = app
            .engine
            .as_ref()
            .ok()
            .and_then(|e| e.format_spec_json(&spec.file_type).ok())
            .unwrap_or_else(|| serde_json::to_string_pretty(&spec).unwrap_or_default());
        app.spec_browser.cached_json_for = Some(spec.file_type.clone());
    }

    card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(&spec.file_type)
                    .size(18.0)
                    .strong()
                    .color(palette.text_primary),
            );
            pill_badge(
                ui,
                None,
                &format!("{} columns", spec.columns.len()),
                palette.accent,
                palette.accent_soft,
            );
            pill_badge(
                ui,
                None,
                &format_delimiter_badge(&spec.delimiter),
                palette.text_secondary,
                palette.surface_elevated,
            );
            pill_badge(
                ui,
                None,
                if spec.header_line {
                    "Header row"
                } else {
                    "Headerless"
                },
                palette.text_secondary,
                palette.surface_elevated,
            );
            if spec.quoting {
                pill_badge(
                    ui,
                    None,
                    "RFC-4180 Quoting",
                    palette.info,
                    palette.info_soft,
                );
            }
            if spec.map_by_header {
                pill_badge(ui, None, "Map by Header", palette.info, palette.info_soft);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button(
                    ui,
                    palette,
                    Some(Icon::ArrowRight),
                    "Use in Validator",
                    true,
                )
                .clicked()
                {
                    app.selected_spec = Some(spec.file_type.clone());
                    app.route = Route::Validate;
                }
                if secondary_button(ui, palette, Some(Icon::Copy), "Copy JSON", true).clicked() {
                    ctx.copy_text(app.spec_browser.cached_json.clone());
                    app.notify(
                        format!("Copied '{}' JSON to clipboard", spec.file_type),
                        true,
                    );
                }
            });
        });

        ui.add_space(10.0);
        let tabs = [
            (
                SpecDetailTab::Columns,
                Icon::FileSpreadsheet,
                format!("Columns & Rules ({})", spec.columns.len()),
            ),
            (SpecDetailTab::Json, Icon::FileCode, "Raw JSON".to_string()),
        ];
        segmented_tabs(ui, palette, &mut app.spec_browser.detail_tab, &tabs);
        ui.add_space(10.0);

        match app.spec_browser.detail_tab {
            SpecDetailTab::Columns => {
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

                                for col in &spec.columns {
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
                subtle_well(ui, palette, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("spec_raw_json_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let mut text = app.spec_browser.cached_json.clone();
                            ui.add(
                                egui::TextEdit::multiline(&mut text)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(ui.available_width())
                                    .interactive(true),
                            );
                        });
                });
            }
        }
    });
}

/// Renders the "Generate Spec from CSV" wizard modal when `infer_modal.open` is true.
pub fn show_infer_modal(app: &mut ClientApp, ctx: &egui::Context, palette: &Palette) {
    if !app.spec_browser.infer_modal.open {
        return;
    }

    let mut open = app.spec_browser.infer_modal.open;
    let mut trigger_infer = false;
    let mut save_json: Option<(String, String)> = None;
    let mut copy_json: Option<String> = None;

    egui::Window::new("Generate Specification from Sample CSV")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size([680.0, 560.0])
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
                        modal.result = None;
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

                        ui.checkbox(&mut modal.header_line, "Header row");
                        ui.checkbox(&mut modal.quoting, "Force quoting");
                        ui.end_row();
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

            if let Some((cfg, json)) = &modal.result {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Inferred '{}' ({} columns, delimiter '{}')",
                            cfg.file_type,
                            cfg.validation_configs.len(),
                            format_delimiter_badge(&cfg.delimiter)
                        ))
                        .strong()
                        .color(palette.success),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(ui, palette, Some(Icon::Download), "Save Spec JSON…", true)
                            .clicked()
                        {
                            save_json = Some((cfg.file_type.clone(), json.clone()));
                        }
                        if secondary_button(ui, palette, Some(Icon::Copy), "Copy JSON", true).clicked() {
                            copy_json = Some(json.clone());
                        }
                    });
                });
                ui.add_space(6.0);
                subtle_well(ui, palette, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("infer_json_preview")
                        .max_height(220.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let mut preview = json.clone();
                            ui.add(
                                egui::TextEdit::multiline(&mut preview)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(ui.available_width()),
                            );
                        });
                });
            }
        });

    app.spec_browser.infer_modal.open = open;

    if trigger_infer {
        app.start_infer_spec(ctx);
    }
    if let Some(json) = copy_json {
        ctx.copy_text(json);
        app.notify("Copied inferred specification JSON to clipboard", true);
    }
    if let Some((file_type, json)) = save_json {
        let pascal = storage_file_name(&file_type);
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

fn storage_file_name(file_type: &str) -> String {
    let mut chars = file_type.chars();
    let cap = match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => "Custom".into(),
    };
    format!("{cap}_Spec.json")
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
