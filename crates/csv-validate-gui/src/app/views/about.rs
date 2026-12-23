//! About screen: application identity, build/runtime metadata, and embedded changelog viewer.

use eframe::egui::{self, Color32, CornerRadius, Rect, RichText, Sense, Vec2, pos2};

use csv_validate_core::CURRENT_SCHEMA_VERSION;

use super::super::ClientApp;
use super::super::components::{card, pill_badge, secondary_button, subtle_well};
use super::super::icons::{Icon, paint_icon};
use super::super::theme::Palette;

const REPO_URL: &str = "https://github.com/seanr89/csv-validate";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn show(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette, ctx: &egui::Context) {
    egui::ScrollArea::vertical()
        .id_salt("about_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let max_w = ui.available_width().min(820.0);
            ui.vertical(|ui| {
                ui.set_width(max_w);
                ui.set_max_width(max_w);

                identity_card(app, ui, palette, ctx);
                ui.add_space(12.0);
                changelog_card(app, ui, palette);
            });
        });
}

fn identity_card(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette, ctx: &egui::Context) {
    card(ui, palette, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            if let Some(tex) = &app.brand_icon {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                ui.painter().image(
                    tex.id(),
                    rect,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(10), palette.accent);
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(rect.center(), Vec2::splat(22.0)),
                    Icon::ShieldCheck,
                    Color32::WHITE,
                );
            }
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("CSV Validate")
                            .size(18.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    pill_badge(
                        ui,
                        None,
                        &format!("v{APP_VERSION}"),
                        palette.accent,
                        palette.accent_soft,
                    );
                });
                ui.label(
                    RichText::new(
                        "High-performance, pure-Rust desktop validator for delimited files against declarative JSON specifications.",
                    )
                    .size(12.5)
                    .color(palette.text_secondary),
                );
            });
        });

        ui.add_space(12.0);
        subtle_well(ui, palette, |ui| {
            egui::Grid::new("about_metadata_grid")
                .num_columns(2)
                .spacing([18.0, 6.0])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Version")
                            .size(12.0)
                            .color(palette.text_secondary),
                    );
                    ui.label(
                        RichText::new(format!("v{APP_VERSION}"))
                            .monospace()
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
                        RichText::new("Repository")
                            .size(12.0)
                            .color(palette.text_secondary),
                    );
                    ui.hyperlink(REPO_URL);
                    ui.end_row();
                });
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if secondary_button(ui, palette, Some(Icon::Copy), "Copy Version Info", true).clicked() {
                let summary = format!(
                    "CSV Validate v{APP_VERSION}\nSchema Contract: v{CURRENT_SCHEMA_VERSION}\nRepository: {REPO_URL}"
                );
                ctx.copy_text(summary);
                app.notify("Copied version info to clipboard", true);
            }
        });
    });
}

fn changelog_card(app: &ClientApp, ui: &mut egui::Ui, palette: &Palette) {
    card(ui, palette, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Changelog")
                    .size(15.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let count = app.changelog.len();
                let label = if count == 1 {
                    "1 release".to_string()
                } else {
                    format!("{count} releases")
                };
                pill_badge(
                    ui,
                    None,
                    &label,
                    palette.text_secondary,
                    palette.surface_elevated,
                );
            });
        });
        ui.label(
            RichText::new(
                "Revision history embedded from CHANGELOG.md. Merges to main bump SemVer automatically via #major, #minor (default), or #patch.",
            )
            .size(12.0)
            .color(palette.text_secondary),
        );
        ui.add_space(10.0);

        if app.changelog.is_empty() {
            subtle_well(ui, palette, |ui| {
                ui.label(
                    RichText::new("No changelog entries found.")
                        .size(12.5)
                        .color(palette.text_secondary),
                );
            });
            return;
        }

        for (idx, release) in app.changelog.iter().enumerate() {
            if idx > 0 {
                ui.add_space(8.0);
            }
            let (fg, bg) = if idx == 0 {
                (palette.accent, palette.accent_soft)
            } else {
                (palette.text_secondary, palette.surface)
            };
            subtle_well(ui, palette, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    pill_badge(ui, None, &format!("v{}", release.version), fg, bg);
                    if idx == 0 {
                        pill_badge(ui, None, "Current", palette.success, palette.success_soft);
                    }
                    if let Some(date) = &release.date {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(date)
                                    .monospace()
                                    .size(11.5)
                                    .color(palette.text_muted),
                            );
                        });
                    }
                });

                for section in &release.sections {
                    ui.add_space(6.0);
                    if let Some(heading) = &section.heading {
                        ui.label(
                            RichText::new(heading)
                                .size(12.5)
                                .strong()
                                .color(palette.text_primary),
                        );
                        ui.add_space(2.0);
                    }
                    for item in &section.items {
                        ui.horizontal_top(|ui| {
                            ui.label(RichText::new("•").size(12.5).color(palette.text_muted));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(item).size(12.5).color(palette.text_secondary),
                                )
                                .wrap(),
                            );
                        });
                    }
                }
            });
        }
    });
}
