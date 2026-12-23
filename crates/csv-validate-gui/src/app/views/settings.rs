//! Configuration screen: appearance, specs directory, validation defaults, exports, and shortcuts.

use eframe::egui::{self, RichText};

use csv_validate_core::CURRENT_SCHEMA_VERSION;
use csv_validate_gui::settings::{ThemeMode, TriStateOverride};

use super::super::ClientApp;
use super::super::components::{
    card, danger_button, pill_badge, secondary_button, segmented_tabs, subtle_well,
};
use super::super::icons::Icon;
use super::super::theme::Palette;

pub fn show(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette, ctx: &egui::Context) {
    egui::ScrollArea::vertical()
        .id_salt("settings_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let max_w = ui.available_width().min(820.0);
            ui.vertical(|ui| {
                ui.set_width(max_w);
                ui.set_max_width(max_w);

                appearance_card(app, ui, palette);
                ui.add_space(12.0);
                specifications_source_card(app, ui, palette, ctx);
                ui.add_space(12.0);
                validation_defaults_card(app, ui, palette);
                ui.add_space(12.0);
                exports_card(app, ui, palette);
                ui.add_space(12.0);
                diagnostics_and_shortcuts_card(app, ui, palette, ctx);
            });
        });
}

fn appearance_card(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette) {
    card(ui, palette, |ui| {
        ui.label(
            RichText::new("Appearance")
                .size(15.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.label(
            RichText::new("Customize color theme and sidebar navigation density.")
                .size(12.0)
                .color(palette.text_secondary),
        );
        ui.add_space(10.0);

        let mut theme = app.settings.theme;
        let items = [
            (ThemeMode::System, Icon::Monitor, "System".to_string()),
            (ThemeMode::Dark, Icon::Moon, "Dark".to_string()),
            (ThemeMode::Light, Icon::Sun, "Light".to_string()),
        ];
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Color Theme")
                    .strong()
                    .color(palette.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                segmented_tabs(ui, palette, &mut theme, &items);
            });
        });
        if theme != app.settings.theme {
            app.settings.theme = theme;
            app.save_settings();
        }

        ui.add_space(8.0);
        if ui
            .checkbox(
                &mut app.settings.sidebar_collapsed,
                "Start with compact icon-only sidebar rail",
            )
            .changed()
        {
            app.save_settings();
        }
    });
}

fn specifications_source_card(
    app: &mut ClientApp,
    ui: &mut egui::Ui,
    palette: &Palette,
    ctx: &egui::Context,
) {
    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Specifications Directory")
                    .size(15.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if app.settings.custom_spec_dir.is_some() {
                    pill_badge(ui, None, "Custom Path", palette.accent, palette.accent_soft);
                } else {
                    pill_badge(
                        ui,
                        None,
                        "Auto-detected",
                        palette.text_secondary,
                        palette.surface_elevated,
                    );
                }
            });
        });
        ui.label(
            RichText::new("Choose where JSON file specifications (*_Spec.json) are discovered.")
                .size(12.0)
                .color(palette.text_secondary),
        );
        ui.add_space(8.0);

        let active_dir = match &app.engine {
            Ok(engine) => engine.spec_dir().display().to_string(),
            Err(err) => err.clone(),
        };
        subtle_well(ui, palette, |ui| {
            ui.label(RichText::new(&active_dir).monospace().size(12.0).color(
                if app.engine.is_ok() {
                    palette.text_primary
                } else {
                    palette.danger
                },
            ));
        });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if secondary_button(ui, palette, Some(Icon::FolderOpen), "Choose Folder…", true)
                .clicked()
                && let Some(dir) = rfd::FileDialog::new()
                    .set_title("Select specifications directory")
                    .pick_folder()
            {
                app.settings.custom_spec_dir = Some(dir);
                app.save_settings();
                app.refresh_engine_and_specs(ctx);
                app.notify("Updated custom specifications directory", true);
            }

            if app.settings.custom_spec_dir.is_some()
                && secondary_button(ui, palette, Some(Icon::RefreshCw), "Reset to Auto", true)
                    .clicked()
            {
                app.settings.custom_spec_dir = None;
                app.save_settings();
                app.refresh_engine_and_specs(ctx);
                app.notify(
                    "Reset specifications directory to automatic discovery",
                    true,
                );
            }

            if secondary_button(ui, palette, Some(Icon::RefreshCw), "Reload Specs", true).clicked()
            {
                app.refresh_engine_and_specs(ctx);
                app.notify("Reloaded specifications", true);
            }
        });
    });
}

fn validation_defaults_card(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette) {
    card(ui, palette, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new("Default Validation Options")
                .size(15.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.label(
            RichText::new("Applied as initial defaults for every new validation run (can be overridden per run).")
                .size(12.0)
                .color(palette.text_secondary),
        );
        ui.add_space(10.0);

        let mut changed = false;
        egui::Grid::new("settings_validation_grid")
            .num_columns(2)
            .spacing([24.0, 10.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Max errors cap").color(palette.text_primary));
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut app.max_errors_draft)
                            .hint_text("Unlimited")
                            .desired_width(120.0),
                    );
                    if resp.changed() {
                        let parsed = app
                            .max_errors_draft
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .filter(|&n| n > 0);
                        app.settings.default_max_errors = parsed;
                        app.run_overrides.max_errors_text =
                            parsed.map(|n| n.to_string()).unwrap_or_default();
                        changed = true;
                    }
                    ui.label(
                        RichText::new("Leave blank for unlimited errors")
                            .size(11.5)
                            .color(palette.text_muted),
                    );
                });
                ui.end_row();

                ui.label(RichText::new("RFC-4180 CSV quoting").color(palette.text_primary));
                if tri_state_picker(
                    ui,
                    "default_quoting_select",
                    &mut app.settings.default_quoting,
                ) {
                    app.run_overrides.quoting = app.settings.default_quoting;
                    changed = true;
                }
                ui.end_row();

                ui.label(RichText::new("Map columns by header").color(palette.text_primary));
                if tri_state_picker(
                    ui,
                    "default_map_header_select",
                    &mut app.settings.default_map_by_header,
                ) {
                    app.run_overrides.map_by_header = app.settings.default_map_by_header;
                    changed = true;
                }
                ui.end_row();
            });

        ui.add_space(8.0);
        if ui
            .checkbox(
                &mut app.settings.auto_open_errors_on_failure,
                "Automatically switch to Error Inspector tab when validation fails",
            )
            .changed()
        {
            changed = true;
        }

        if changed {
            app.save_settings();
        }
    });
}

fn tri_state_picker(ui: &mut egui::Ui, id: &str, value: &mut TriStateOverride) -> bool {
    let before = *value;
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.label())
        .width(150.0)
        .show_ui(ui, |ui| {
            for option in [
                TriStateOverride::SpecDefault,
                TriStateOverride::ForceOn,
                TriStateOverride::ForceOff,
            ] {
                ui.selectable_value(value, option, option.label());
            }
        });
    *value != before
}

fn exports_card(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette) {
    card(ui, palette, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new("Exports")
                .size(15.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.label(
            RichText::new(
                "Optional default folder pre-selected when saving JSON or CSV error reports.",
            )
            .size(12.0)
            .color(palette.text_secondary),
        );
        ui.add_space(8.0);

        let dir_label = app
            .settings
            .default_export_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "System default (last opened folder)".into());
        subtle_well(ui, palette, |ui| {
            ui.label(RichText::new(dir_label).monospace().size(12.0));
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if secondary_button(
                ui,
                palette,
                Some(Icon::FolderOpen),
                "Choose Export Folder…",
                true,
            )
            .clicked()
                && let Some(dir) = rfd::FileDialog::new()
                    .set_title("Select default export folder")
                    .pick_folder()
            {
                app.settings.default_export_dir = Some(dir);
                app.save_settings();
                app.notify("Saved default export folder", true);
            }
            if app.settings.default_export_dir.is_some()
                && danger_button(ui, palette, Some(Icon::X), "Clear", true).clicked()
            {
                app.settings.default_export_dir = None;
                app.save_settings();
            }
        });
    });
}

fn diagnostics_and_shortcuts_card(
    app: &mut ClientApp,
    ui: &mut egui::Ui,
    palette: &Palette,
    ctx: &egui::Context,
) {
    card(ui, palette, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new("Diagnostics & Keyboard Shortcuts")
                .size(15.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.add_space(8.0);

        subtle_well(ui, palette, |ui| {
            egui::Grid::new("diagnostics_grid")
                .num_columns(2)
                .spacing([18.0, 6.0])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Engine")
                            .size(12.0)
                            .color(palette.text_secondary),
                    );
                    ui.label(
                        RichText::new(
                            app.engine
                                .as_ref()
                                .map(|e| e.describe())
                                .unwrap_or_else(|e| e.clone()),
                        )
                        .size(12.0),
                    );
                    ui.end_row();

                    ui.label(
                        RichText::new("Schema Contract")
                            .size(12.0)
                            .color(palette.text_secondary),
                    );
                    ui.label(RichText::new(format!("v{CURRENT_SCHEMA_VERSION}")).size(12.0));
                    ui.end_row();

                    ui.label(
                        RichText::new("App Data Path")
                            .size(12.0)
                            .color(palette.text_secondary),
                    );
                    ui.horizontal(|ui| {
                        let path_str = app.data_dir.display().to_string();
                        ui.label(RichText::new(&path_str).monospace().size(11.5));
                        if secondary_button(ui, palette, Some(Icon::Copy), "Copy", true).clicked() {
                            ctx.copy_text(path_str);
                            app.notify("Copied app data path to clipboard", true);
                        }
                    });
                    ui.end_row();
                });
        });

        ui.add_space(12.0);
        ui.label(
            RichText::new("Keyboard Shortcuts")
                .size(13.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.add_space(6.0);

        let shortcuts = [
            (
                "⌘ 1 – ⌘ 5",
                "Switch between Validate, Specifications, History, Configuration, and About",
            ),
            ("⌘ B", "Collapse or expand the left navigation sidebar"),
            ("⌘ O", "Open file picker to choose a CSV / delimited file"),
            (
                "⌘ Enter",
                "Start validation with the selected file and specification",
            ),
            ("⌘ R", "Reload specifications from disk"),
        ];
        egui::Grid::new("shortcuts_grid")
            .num_columns(2)
            .spacing([18.0, 6.0])
            .show(ui, |ui| {
                for (keys, desc) in shortcuts {
                    pill_badge(ui, None, keys, palette.accent, palette.accent_soft);
                    ui.label(RichText::new(desc).size(12.5).color(palette.text_secondary));
                    ui.end_row();
                }
            });
    });
}
