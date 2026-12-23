//! Collapsible left side navigation rail with brand lockup, route pills, and utility footer.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Rect, RichText, Sense, Stroke, Vec2, pos2,
};

use csv_validate_gui::settings::ThemeMode;

use super::components::pill_badge;
use super::icons::{Icon, paint_icon};
use super::theme::Palette;
use super::{ClientApp, Route};

pub fn show(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette) {
    let collapsed = app.settings.sidebar_collapsed;
    let width = if collapsed { 66.0 } else { 232.0 };

    egui::Panel::left("sidebar_nav")
        .resizable(false)
        .exact_size(width)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(palette.sidebar)
                .stroke(Stroke::new(1.0, palette.border))
                .inner_margin(Margin::symmetric(10, 14)),
        )
        .show(ui, |ui| {
            ui.vertical(|ui| {
                brand_header(app, ui, palette, collapsed);
                ui.add_space(16.0);

                if !collapsed {
                    section_label(ui, palette, "WORKSPACE");
                }
                nav_item(
                    ui,
                    palette,
                    collapsed,
                    app.route == Route::Validate,
                    Icon::ShieldCheck,
                    "Validate",
                    None,
                    "Validate files (⌘1)",
                    || app.route = Route::Validate,
                );
                let spec_badge = (!app.specs.is_empty()).then(|| app.specs.len().to_string());
                nav_item(
                    ui,
                    palette,
                    collapsed,
                    app.route == Route::Specifications,
                    Icon::FileCode,
                    "Specifications",
                    spec_badge.as_deref(),
                    "Browse & infer specifications (⌘2)",
                    || app.route = Route::Specifications,
                );
                let history_badge = (!app.history.entries().is_empty())
                    .then(|| app.history.entries().len().to_string());
                nav_item(
                    ui,
                    palette,
                    collapsed,
                    app.route == Route::History,
                    Icon::History,
                    "Run History",
                    history_badge.as_deref(),
                    "View past runs & reports (⌘3)",
                    || app.route = Route::History,
                );

                ui.add_space(12.0);
                if !collapsed {
                    section_label(ui, palette, "SYSTEM");
                }
                nav_item(
                    ui,
                    palette,
                    collapsed,
                    app.route == Route::Settings,
                    Icon::Settings,
                    "Configuration",
                    None,
                    "Settings & validation defaults (⌘4)",
                    || app.route = Route::Settings,
                );
                nav_item(
                    ui,
                    palette,
                    collapsed,
                    app.route == Route::About,
                    Icon::Info,
                    "About",
                    None,
                    "Version info & changelog (⌘5)",
                    || app.route = Route::About,
                );

                // Push utility footer to bottom of sidebar.
                let reserve = if collapsed { 134.0 } else { 156.0 };
                let spacer = (ui.available_height() - reserve).max(8.0);
                ui.add_space(spacer);

                ui.separator();
                ui.add_space(6.0);
                footer(app, ui, palette, collapsed);
            });
        });
}

fn brand_header(app: &ClientApp, ui: &mut egui::Ui, palette: &Palette, collapsed: bool) {
    ui.horizontal(|ui| {
        if collapsed {
            ui.add_space(6.0);
        }
        if let Some(tex) = &app.brand_icon {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
            ui.painter().image(
                tex.id(),
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), palette.accent);
            paint_icon(
                ui.painter(),
                Rect::from_center_size(rect.center(), Vec2::splat(16.0)),
                Icon::ShieldCheck,
                Color32::WHITE,
            );
        }

        if !collapsed {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("CSV Validate")
                            .size(14.5)
                            .strong()
                            .color(palette.text_primary),
                    );
                });
                ui.label(
                    RichText::new("Schema Engine")
                        .size(11.0)
                        .color(palette.text_muted),
                );
            });
        }
    });
}

fn section_label(ui: &mut egui::Ui, palette: &Palette, title: &str) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(
            RichText::new(title)
                .size(10.5)
                .strong()
                .color(palette.text_muted),
        );
    });
    ui.add_space(2.0);
}

#[allow(clippy::too_many_arguments)]
fn nav_item(
    ui: &mut egui::Ui,
    palette: &Palette,
    collapsed: bool,
    active: bool,
    icon: Icon,
    label: &str,
    badge: Option<&str>,
    tooltip: &str,
    on_click: impl FnOnce(),
) {
    let width = ui.available_width();
    let height = 36.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());

    let bg = if active {
        palette.accent_soft
    } else if response.hovered() {
        palette.surface_hover.gamma_multiply(0.55)
    } else {
        Color32::TRANSPARENT
    };
    let fg = if active || response.hovered() {
        palette.text_primary
    } else {
        palette.text_secondary
    };
    let icon_color = if active { palette.accent } else { fg };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(8), bg);
    if active {
        let indicator = Rect::from_min_max(
            pos2(rect.left() + 1.0, rect.top() + 7.0),
            pos2(rect.left() + 4.0, rect.bottom() - 7.0),
        );
        painter.rect_filled(indicator, CornerRadius::same(2), palette.accent);
    }

    if collapsed {
        paint_icon(
            painter,
            Rect::from_center_size(rect.center(), Vec2::splat(17.0)),
            icon,
            icon_color,
        );
    } else {
        let icon_rect =
            Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(16.0));
        paint_icon(painter, icon_rect, icon, icon_color);
        painter.text(
            pos2(rect.left() + 36.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.5),
            fg,
        );
        if let Some(badge) = badge {
            let galley = painter.layout_no_wrap(
                badge.to_string(),
                FontId::proportional(11.0),
                palette.text_secondary,
            );
            let pill_w = (galley.size().x + 12.0).max(22.0);
            let pill_rect = Rect::from_center_size(
                pos2(rect.right() - pill_w * 0.5 - 8.0, rect.center().y),
                Vec2::new(pill_w, 18.0),
            );
            painter.rect_filled(
                pill_rect,
                CornerRadius::same(9),
                if active {
                    palette.accent.gamma_multiply(0.22)
                } else {
                    palette.surface_elevated
                },
            );
            painter.text(
                pill_rect.center(),
                Align2::CENTER_CENTER,
                badge,
                FontId::proportional(11.0),
                if active {
                    palette.accent
                } else {
                    palette.text_secondary
                },
            );
        }
    }

    let resp = response.on_hover_text(tooltip);
    if resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        on_click();
    }
}

fn footer(app: &mut ClientApp, ui: &mut egui::Ui, palette: &Palette, collapsed: bool) {
    // Engine status chip
    match &app.engine {
        Ok(engine) => {
            if collapsed {
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
                ui.painter()
                    .circle_filled(rect.center(), 5.0, palette.success);
                resp.on_hover_text(engine.describe());
            } else {
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    pill_badge(
                        ui,
                        Some(Icon::CheckCircle),
                        "Engine Ready",
                        palette.success,
                        palette.success_soft,
                    );
                });
            }
        }
        Err(err) => {
            if collapsed {
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
                ui.painter()
                    .circle_filled(rect.center(), 5.0, palette.danger);
                resp.on_hover_text(err.as_str());
            } else {
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    pill_badge(
                        ui,
                        Some(Icon::AlertTriangle),
                        "Specs Missing",
                        palette.danger,
                        palette.danger_soft,
                    );
                });
            }
        }
    }

    ui.add_space(4.0);
    let theme_icon = match app.settings.theme {
        ThemeMode::System => Icon::Monitor,
        ThemeMode::Dark => Icon::Moon,
        ThemeMode::Light => Icon::Sun,
    };
    let theme_label = format!("Theme: {}", app.settings.theme.label());
    nav_item(
        ui,
        palette,
        collapsed,
        false,
        theme_icon,
        &theme_label,
        None,
        "Cycle theme (System / Dark / Light)",
        || {
            app.settings.theme = app.settings.theme.cycle();
            app.save_settings();
        },
    );

    let (collapse_icon, collapse_label) = if collapsed {
        (Icon::PanelLeftOpen, "Expand")
    } else {
        (Icon::PanelLeftClose, "Collapse")
    };
    nav_item(
        ui,
        palette,
        collapsed,
        false,
        collapse_icon,
        collapse_label,
        None,
        "Toggle sidebar (⌘B)",
        || {
            app.settings.sidebar_collapsed = !app.settings.sidebar_collapsed;
            app.save_settings();
        },
    );

    ui.add_space(4.0);
    let version_text = format!("v{}", env!("CARGO_PKG_VERSION"));
    let version_resp = if collapsed {
        ui.vertical_centered(|ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(&version_text)
                        .monospace()
                        .size(10.5)
                        .color(palette.text_muted),
                )
                .sense(Sense::click()),
            )
        })
        .inner
    } else {
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.add(
                egui::Label::new(
                    RichText::new(format!("CSV Validate {version_text}"))
                        .monospace()
                        .size(11.0)
                        .color(palette.text_muted),
                )
                .sense(Sense::click()),
            )
        })
        .inner
    };
    if version_resp
        .on_hover_text("View version info & changelog (⌘5)")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        app.route = Route::About;
    }
}
