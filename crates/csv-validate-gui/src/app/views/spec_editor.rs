//! Full-pane structured Specification Template Editor synced with raw JSON.

use std::path::PathBuf;

use eframe::egui::{self, CornerRadius, Margin, RichText, Sense, Stroke, Vec2};

use csv_validate_core::SUPPORTED_TYPES;
use csv_validate_gui::engine::{Engine, spec_file_name};
use csv_validate_gui::spec_editor::EditorTab;

use super::super::components::{
    card, danger_button, pill_badge, primary_button, secondary_button, segmented_tabs, subtle_well,
};
use super::super::icons::{Icon, paint_icon};
use super::super::theme::Palette;
use super::super::{ClientApp, SpecViewMode};

enum ColumnAction {
    MoveUp(usize),
    MoveDown(usize),
    Remove(usize),
}

enum SaveRequest {
    DefaultPath,
    SaveAs,
    Confirmed(PathBuf),
}

pub fn show(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette, ctx: &egui::Context) {
    let mut close_editor = false;
    let mut copy_json: Option<String> = None;
    let mut save_request: Option<SaveRequest> = None;
    let engine_spec_dir = app.engine.as_ref().ok().map(|e| e.spec_dir().to_path_buf());

    let Some(draft) = app.spec_browser.editor.as_mut() else {
        return;
    };

    // Header action card
    card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            if secondary_button(ui, palette, Some(Icon::X), "Close", true).clicked() {
                close_editor = true;
            }
            ui.label(
                RichText::new(&draft.title)
                    .size(16.0)
                    .strong()
                    .color(palette.text_primary),
            );
            let target_badge = draft
                .source_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| spec_file_name(&draft.file_type));
            pill_badge(
                ui,
                Some(Icon::FileCode),
                &target_badge,
                palette.text_secondary,
                palette.surface_elevated,
            );

            ui.separator();

            let mut selected_tab = draft.tab;
            let tabs = [
                (
                    EditorTab::Form,
                    Icon::SlidersHorizontal,
                    "Structured Form".to_string(),
                ),
                (EditorTab::Json, Icon::FileCode, "Raw JSON".to_string()),
            ];
            segmented_tabs(ui, palette, &mut selected_tab, &tabs);
            if selected_tab != draft.tab {
                draft.switch_tab(selected_tab);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_save = draft.can_save();
                let save_label = if draft.source_path.is_some() {
                    "Save"
                } else {
                    "Save to Specs Dir"
                };
                if primary_button(
                    ui,
                    palette,
                    Some(Icon::Download),
                    save_label,
                    can_save && (draft.source_path.is_some() || engine_spec_dir.is_some()),
                )
                .clicked()
                {
                    save_request = Some(SaveRequest::DefaultPath);
                }
                if secondary_button(ui, palette, Some(Icon::FolderOpen), "Save As…", can_save)
                    .clicked()
                {
                    save_request = Some(SaveRequest::SaveAs);
                }
                if secondary_button(ui, palette, Some(Icon::Copy), "Copy JSON", can_save).clicked()
                {
                    copy_json = Some(draft.raw_json.clone());
                }
            });
        });
    });

    ui.add_space(10.0);

    // Overwrite confirmation banner
    if let Some(confirm_path) = draft.confirm_overwrite_path.clone() {
        egui::Frame::new()
            .fill(palette.warning_soft)
            .stroke(Stroke::new(1.0, palette.warning.gamma_multiply(0.55)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    paint_icon(ui.painter(), r, Icon::AlertTriangle, palette.warning);
                    ui.label(
                        RichText::new(format!(
                            "'{}' already exists. Overwrite it?",
                            confirm_path.display()
                        ))
                        .size(12.5)
                        .color(palette.text_primary),
                    );
                    if primary_button(ui, palette, None, "Overwrite", true).clicked() {
                        save_request = Some(SaveRequest::Confirmed(confirm_path));
                    }
                    if secondary_button(ui, palette, None, "Cancel", true).clicked() {
                        draft.confirm_overwrite_path = None;
                    }
                });
            });
        ui.add_space(10.0);
    }

    // Inline validation & error diagnostics
    let has_errors = draft.json_parse_error.is_some()
        || draft.save_error.is_some()
        || !draft.validation_errors.is_empty();
    if has_errors {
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
                        RichText::new("Resolve validation issues before saving")
                            .strong()
                            .color(palette.danger),
                    );
                });
                ui.add_space(4.0);
                if let Some(err) = &draft.save_error {
                    ui.label(RichText::new(err).size(12.0).color(palette.text_primary));
                }
                if let Some(err) = &draft.json_parse_error {
                    ui.label(RichText::new(err).size(12.0).color(palette.text_primary));
                }
                for err in &draft.validation_errors {
                    ui.label(
                        RichText::new(format!("• {err}"))
                            .size(12.0)
                            .color(palette.text_primary),
                    );
                }
            });
        ui.add_space(10.0);
    }

    if !draft.warnings.is_empty() {
        egui::Frame::new()
            .fill(palette.warning_soft)
            .stroke(Stroke::new(1.0, palette.warning.gamma_multiply(0.45)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                for warn in &draft.warnings {
                    ui.label(
                        RichText::new(format!("⚠ {warn}"))
                            .size(12.0)
                            .color(palette.text_primary),
                    );
                }
            });
        ui.add_space(10.0);
    }

    match draft.tab {
        EditorTab::Form => show_form_tab(draft, ui, palette),
        EditorTab::Json => show_json_tab(draft, ui, palette),
    }

    // Apply post-frame actions outside the mutable borrow of `draft`.
    if let Some(json) = copy_json {
        ctx.copy_text(json);
        app.notify("Copied specification JSON to clipboard", true);
    }

    if let Some(req) = save_request {
        let payload = app.spec_browser.editor.as_ref().map(|d| d.json_for_save());
        match payload {
            Some(Ok((file_type, json))) => {
                let target_path = match req {
                    SaveRequest::Confirmed(path) => Some(path),
                    SaveRequest::DefaultPath => {
                        let existing = app
                            .spec_browser
                            .editor
                            .as_ref()
                            .and_then(|d| d.source_path.clone());
                        if let Some(path) = existing {
                            Some(path)
                        } else if let Ok(engine) = &app.engine {
                            let default_path = engine.default_spec_path(&file_type);
                            if default_path.exists() {
                                if let Some(d) = app.spec_browser.editor.as_mut() {
                                    d.confirm_overwrite_path = Some(default_path);
                                }
                                None
                            } else {
                                Some(default_path)
                            }
                        } else {
                            None
                        }
                    }
                    SaveRequest::SaveAs => {
                        let mut dialog = rfd::FileDialog::new()
                            .set_file_name(spec_file_name(&file_type))
                            .add_filter("JSON", &["json"]);
                        if let Ok(engine) = &app.engine
                            && engine.spec_dir().is_dir()
                        {
                            dialog = dialog.set_directory(engine.spec_dir());
                        }
                        dialog.save_file()
                    }
                };

                if let Some(path) = target_path {
                    match Engine::save_spec_json(&path, &json) {
                        Ok(()) => {
                            app.spec_browser.editor = None;
                            app.spec_browser.selected = Some(file_type);
                            app.spec_browser.view_mode = SpecViewMode::Detail;
                            app.refresh_engine_and_specs(ctx);
                            app.notify(format!("Saved specification to {}", path.display()), true);
                            return;
                        }
                        Err(err) => {
                            if let Some(d) = app.spec_browser.editor.as_mut() {
                                d.save_error = Some(format!("{err:#}"));
                                d.confirm_overwrite_path = None;
                            }
                        }
                    }
                }
            }
            Some(Err(err)) => {
                if let Some(d) = app.spec_browser.editor.as_mut() {
                    d.save_error = Some(err);
                }
            }
            None => {}
        }
    }

    if close_editor {
        app.spec_browser.editor = None;
    }
}

fn show_form_tab(
    draft: &mut csv_validate_gui::spec_editor::SpecEditorDraft,
    ui: &mut egui::Ui,
    palette: &Palette,
) {
    let mut form_changed = false;
    let mut add_column = false;
    let mut reindex_columns = false;
    let mut col_action: Option<ColumnAction> = None;

    egui::ScrollArea::vertical()
        .id_salt("spec_editor_form_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Top-level settings card
            card(ui, palette, |ui| {
                ui.label(
                    RichText::new("Top-Level Settings")
                        .size(14.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(8.0);
                egui::Grid::new("spec_editor_top_grid")
                    .num_columns(4)
                    .spacing([14.0, 10.0])
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("fileType")
                                .size(12.0)
                                .color(palette.text_secondary),
                        );
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut draft.file_type)
                                    .hint_text("e.g. orders")
                                    .desired_width(190.0),
                            )
                            .changed()
                        {
                            form_changed = true;
                        }

                        ui.label(
                            RichText::new("delimiter")
                                .size(12.0)
                                .color(palette.text_secondary),
                        );
                        ui.horizontal(|ui| {
                            let preset_label = match draft.delimiter_input.as_str() {
                                "," => "Comma (,)",
                                "|" => "Pipe (|)",
                                r"\t" => "Tab (\\t)",
                                ";" => "Semicolon (;)",
                                " " => "Space",
                                _ => "Custom",
                            };
                            egui::ComboBox::from_id_salt("editor_delim_preset")
                                .selected_text(preset_label)
                                .width(115.0)
                                .show_ui(ui, |ui| {
                                    for (val, label) in [
                                        (",", "Comma (,)"),
                                        ("|", "Pipe (|)"),
                                        (r"\t", "Tab (\\t)"),
                                        (";", "Semicolon (;)"),
                                        (" ", "Space"),
                                    ] {
                                        if ui
                                            .selectable_value(
                                                &mut draft.delimiter_input,
                                                val.to_string(),
                                                label,
                                            )
                                            .changed()
                                        {
                                            form_changed = true;
                                        }
                                    }
                                });
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut draft.delimiter_input)
                                        .desired_width(56.0),
                                )
                                .on_hover_text("Use \\t for tab")
                                .changed()
                            {
                                form_changed = true;
                            }
                        });
                        ui.end_row();
                    });

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    form_changed |= ui.checkbox(&mut draft.header_line, "Header row").changed();
                    form_changed |= ui.checkbox(&mut draft.has_footer, "Has footer").changed();
                    form_changed |= ui.checkbox(&mut draft.quoting, "RFC-4180 quoting").changed();
                    form_changed |= ui
                        .checkbox(&mut draft.map_by_header, "Map by header")
                        .changed();
                });
            });

            ui.add_space(12.0);

            // Columns card
            card(ui, palette, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Column Validation Rules")
                            .size(14.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    pill_badge(
                        ui,
                        None,
                        &format!("{} columns", draft.columns.len()),
                        palette.accent,
                        palette.accent_soft,
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(ui, palette, Some(Icon::Plus), "Add Column", true)
                            .clicked()
                        {
                            add_column = true;
                        }
                        if draft.has_non_contiguous_indices()
                            && secondary_button(
                                ui,
                                palette,
                                Some(Icon::RefreshCw),
                                "Re-index 0..N",
                                true,
                            )
                            .clicked()
                        {
                            reindex_columns = true;
                        }
                    });
                });

                ui.add_space(10.0);

                if draft.columns.is_empty() {
                    ui.label(
                        RichText::new("No columns yet. Click 'Add Column' to define your first field rule.")
                            .size(12.5)
                            .color(palette.text_muted),
                    );
                    return;
                }

                let col_count = draft.columns.len();
                for (pos, col) in draft.columns.iter_mut().enumerate() {
                    ui.push_id(col.uid, |ui| {
                        subtle_well(ui, palette, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if secondary_button(ui, palette, Some(Icon::ChevronUp), "", pos > 0)
                                    .on_hover_text("Move up")
                                    .clicked()
                                {
                                    col_action = Some(ColumnAction::MoveUp(pos));
                                }
                                if secondary_button(
                                    ui,
                                    palette,
                                    Some(Icon::ChevronDown),
                                    "",
                                    pos + 1 < col_count,
                                )
                                .on_hover_text("Move down")
                                .clicked()
                                {
                                    col_action = Some(ColumnAction::MoveDown(pos));
                                }

                                ui.label(RichText::new("#").color(palette.text_muted));
                                if ui
                                    .add(egui::DragValue::new(&mut col.index).range(0..=9999))
                                    .changed()
                                {
                                    form_changed = true;
                                }

                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut col.name)
                                            .hint_text("Column name")
                                            .desired_width(160.0),
                                    )
                                    .changed()
                                {
                                    form_changed = true;
                                }

                                egui::ComboBox::from_id_salt("col_type")
                                    .selected_text(if col.kind.is_empty() {
                                        "select…"
                                    } else {
                                        col.kind.as_str()
                                    })
                                    .width(105.0)
                                    .show_ui(ui, |ui| {
                                        for &t in &SUPPORTED_TYPES {
                                            if ui
                                                .selectable_value(&mut col.kind, t.to_string(), t)
                                                .changed()
                                            {
                                                form_changed = true;
                                            }
                                        }
                                    });

                                form_changed |= ui.checkbox(&mut col.is_nullable, "Nullable").changed();

                                ui.label(RichText::new("Min").size(11.5).color(palette.text_secondary));
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut col.min_length)
                                            .hint_text("—")
                                            .desired_width(48.0),
                                    )
                                    .changed()
                                {
                                    form_changed = true;
                                }
                                ui.label(RichText::new("Max").size(11.5).color(palette.text_secondary));
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut col.max_length)
                                            .hint_text("—")
                                            .desired_width(48.0),
                                    )
                                    .changed()
                                {
                                    form_changed = true;
                                }

                                let extra = col.extra_rules_count();
                                let rules_label = if extra > 0 {
                                    format!("Rules ({extra})")
                                } else {
                                    "Rules".to_string()
                                };
                                let toggle_icon = if col.expanded {
                                    Icon::ChevronUp
                                } else {
                                    Icon::ChevronDown
                                };
                                if secondary_button(
                                    ui,
                                    palette,
                                    Some(toggle_icon),
                                    &rules_label,
                                    true,
                                )
                                .clicked()
                                {
                                    col.expanded = !col.expanded;
                                }

                                if danger_button(ui, palette, Some(Icon::Trash), "", true)
                                    .on_hover_text("Remove column")
                                    .clicked()
                                {
                                    col_action = Some(ColumnAction::Remove(pos));
                                }
                            });

                            if col.expanded {
                                ui.add_space(8.0);
                                egui::Grid::new("col_extra_rules")
                                    .num_columns(2)
                                    .spacing([12.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("Allowed Values")
                                                .size(11.5)
                                                .color(palette.text_secondary),
                                        );
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(&mut col.allowed_values)
                                                    .hint_text("Comma-separated, e.g. Active, Closed")
                                                    .desired_width(ui.available_width().max(260.0)),
                                            )
                                            .changed()
                                        {
                                            form_changed = true;
                                        }
                                        ui.end_row();

                                        ui.label(
                                            RichText::new("Date/Time Formats")
                                                .size(11.5)
                                                .color(palette.text_secondary),
                                        );
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(&mut col.formats)
                                                    .hint_text("Comma-separated .NET formats, e.g. yyyy-MM-dd, MM/dd/yyyy")
                                                    .desired_width(ui.available_width().max(260.0)),
                                            )
                                            .changed()
                                        {
                                            form_changed = true;
                                        }
                                        ui.end_row();

                                        ui.label(
                                            RichText::new("Error Message")
                                                .size(11.5)
                                                .color(palette.text_secondary),
                                        );
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(&mut col.error_message)
                                                    .hint_text("Optional custom validation error detail")
                                                    .desired_width(ui.available_width().max(260.0)),
                                            )
                                            .changed()
                                        {
                                            form_changed = true;
                                        }
                                        ui.end_row();
                                    });
                            }
                        });
                    });
                    ui.add_space(6.0);
                }
            });
        });

    if let Some(action) = col_action {
        match action {
            ColumnAction::MoveUp(pos) => draft.move_column_up(pos),
            ColumnAction::MoveDown(pos) => draft.move_column_down(pos),
            ColumnAction::Remove(pos) => draft.remove_column(pos),
        }
    } else if add_column {
        draft.add_column();
    } else if reindex_columns {
        draft.reindex_columns();
    } else if form_changed {
        draft.sync_form_to_json();
    }
}

fn show_json_tab(
    draft: &mut csv_validate_gui::spec_editor::SpecEditorDraft,
    ui: &mut egui::Ui,
    palette: &Palette,
) {
    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            if secondary_button(ui, palette, Some(Icon::Sparkles), "Format JSON", true).clicked() {
                draft.format_raw_json();
            }
            if draft.can_save() {
                pill_badge(
                    ui,
                    Some(Icon::CheckCircle),
                    "Valid",
                    palette.success,
                    palette.success_soft,
                );
            } else {
                let count =
                    draft.validation_errors.len() + usize::from(draft.json_parse_error.is_some());
                pill_badge(
                    ui,
                    Some(Icon::AlertTriangle),
                    &format!("{count} issue(s)"),
                    palette.danger,
                    palette.danger_soft,
                );
            }
        });

        ui.add_space(8.0);
        subtle_well(ui, palette, |ui| {
            let max_h = (ui.available_height() - 16.0).max(260.0);
            egui::ScrollArea::vertical()
                .id_salt("spec_editor_raw_json_scroll")
                .max_height(max_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut draft.raw_json)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(ui.available_width())
                                .desired_rows(22),
                        )
                        .changed()
                    {
                        draft.on_raw_json_changed();
                    }
                });
        });
    });
}
