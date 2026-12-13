//! Reusable web SaaS–style UI primitives: cards, badges, buttons, KPI tiles, and drop zones.

use csv_validate_gui::format_bytes;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Rect, RichText, Sense, Stroke, StrokeKind,
    Vec2, pos2,
};

use super::icons::{Icon, paint_icon};
use super::theme::Palette;

/// Elevated card container with rounded corners, hairline border, and light-mode drop shadow.
pub fn card<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(12))
        .shadow(palette.card_shadow())
        .inner_margin(Margin::same(16))
        .show(ui, add_contents)
}

/// Recessed container used for filter bars, metadata blocks, and code previews.
pub fn subtle_well<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(palette.surface_elevated)
        .stroke(Stroke::new(1.0, palette.border_subtle))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, add_contents)
}

/// Compact rounded pill badge with optional leading vector icon.
pub fn pill_badge(ui: &mut egui::Ui, icon: Option<Icon>, label: &str, fg: Color32, bg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if let Some(icon) = icon {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                    paint_icon(ui.painter(), rect, icon, fg);
                }
                ui.label(RichText::new(label).size(11.5).strong().color(fg));
            });
        });
}

/// Color-coded pill badge for column data types in the Specifications screen.
pub fn type_badge(ui: &mut egui::Ui, palette: &Palette, kind: &str) {
    let lower = kind.to_lowercase();
    let (fg, bg) = match lower.as_str() {
        "int" | "decimal" | "double" => (palette.info, palette.info_soft),
        "date" | "datetime" => (palette.warning, palette.warning_soft),
        "bool" => (palette.success, palette.success_soft),
        _ => (palette.accent, palette.accent_soft),
    };
    pill_badge(ui, None, kind, fg, bg);
}

/// Primary filled electric-blue button with optional icon.
pub fn primary_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Option<Icon>,
    label: &str,
    enabled: bool,
) -> egui::Response {
    styled_action_button(
        ui,
        palette,
        icon,
        label,
        enabled,
        palette.accent,
        palette.accent_hover,
        Color32::WHITE,
        Stroke::NONE,
        34.0,
    )
}

/// Secondary bordered button with optional icon.
pub fn secondary_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Option<Icon>,
    label: &str,
    enabled: bool,
) -> egui::Response {
    styled_action_button(
        ui,
        palette,
        icon,
        label,
        enabled,
        palette.surface_elevated,
        palette.surface_hover,
        palette.text_primary,
        Stroke::new(1.0, palette.border),
        32.0,
    )
}

/// Soft danger-tinted button for cancellation or destructive actions.
pub fn danger_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Option<Icon>,
    label: &str,
    enabled: bool,
) -> egui::Response {
    styled_action_button(
        ui,
        palette,
        icon,
        label,
        enabled,
        palette.danger_soft,
        palette.danger.gamma_multiply(0.24),
        palette.danger,
        Stroke::new(1.0, palette.danger.gamma_multiply(0.45)),
        32.0,
    )
}

#[allow(clippy::too_many_arguments)]
fn styled_action_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Option<Icon>,
    label: &str,
    enabled: bool,
    fill: Color32,
    hover_fill: Color32,
    fg: Color32,
    stroke: Stroke,
    height: f32,
) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), fg);
    let icon_space = if icon.is_some() { 20.0 } else { 0.0 };
    let desired_w = (galley.size().x + icon_space + 26.0).max(72.0);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(desired_w, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );

    let bg = if !enabled {
        palette.surface_elevated
    } else if response.hovered() {
        hover_fill
    } else {
        fill
    };
    let effective_fg = if enabled { fg } else { palette.text_muted };
    let effective_stroke = if enabled {
        stroke
    } else {
        Stroke::new(1.0, palette.border_subtle)
    };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(8), bg);
    if effective_stroke != Stroke::NONE {
        painter.rect_stroke(
            rect,
            CornerRadius::same(8),
            effective_stroke,
            StrokeKind::Inside,
        );
    }

    let content_w = galley.size().x + icon_space;
    let mut x = rect.center().x - content_w * 0.5;
    if let Some(ic) = icon {
        let icon_rect = Rect::from_center_size(pos2(x + 7.0, rect.center().y), Vec2::splat(14.0));
        paint_icon(painter, icon_rect, ic, effective_fg);
        x += 20.0;
    }
    painter.text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        effective_fg,
    );

    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Compact 30×30 square icon button with hover background.
pub fn icon_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    tooltip: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let bg = if response.hovered() {
        palette.surface_hover
    } else {
        palette.surface_elevated
    };
    let fg = if response.hovered() {
        palette.text_primary
    } else {
        palette.text_secondary
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(8), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, palette.border),
        StrokeKind::Inside,
    );
    paint_icon(
        painter,
        Rect::from_center_size(rect.center(), Vec2::splat(15.0)),
        icon,
        fg,
    );
    response
        .on_hover_text(tooltip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Modern KPI metric tile with soft-tinted icon medallion and bold value.
pub fn kpi_card(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    title: &str,
    value: &str,
    accent: Color32,
    tooltip: Option<&str>,
) {
    let inner_bg = accent.gamma_multiply(0.14);
    let resp = egui::Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(12))
        .shadow(palette.card_shadow())
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_min_width(150.0);
            ui.horizontal(|ui| {
                let (icon_box, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                ui.painter()
                    .rect_filled(icon_box, CornerRadius::same(8), inner_bg);
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(icon_box.center(), Vec2::splat(16.0)),
                    icon,
                    accent,
                );
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new(title)
                            .size(11.5)
                            .color(palette.text_secondary),
                    );
                    ui.label(
                        RichText::new(value)
                            .size(20.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                });
            });
        })
        .response;

    if let Some(tip) = tooltip {
        resp.on_hover_text(tip);
    }
}

/// Web-style segmented pill tab switcher.
pub fn segmented_tabs<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    palette: &Palette,
    current: &mut T,
    items: &[(T, Icon, String)],
) {
    egui::Frame::new()
        .fill(palette.surface_elevated)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (val, icon, label) in items {
                    let active = *current == *val;
                    let font = FontId::proportional(13.0);
                    let fg = if active {
                        palette.text_primary
                    } else {
                        palette.text_secondary
                    };
                    let galley = ui.painter().layout_no_wrap(label.clone(), font.clone(), fg);
                    let size = Vec2::new(galley.size().x + 38.0, 28.0);
                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());

                    let bg = if active {
                        palette.surface
                    } else if resp.hovered() {
                        palette.surface_hover.gamma_multiply(0.55)
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
                    if active {
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(7),
                            Stroke::new(1.0, palette.border),
                            StrokeKind::Inside,
                        );
                    }

                    let icon_rect = Rect::from_center_size(
                        pos2(rect.left() + 15.0, rect.center().y),
                        Vec2::splat(14.0),
                    );
                    paint_icon(
                        ui.painter(),
                        icon_rect,
                        *icon,
                        if active { palette.accent } else { fg },
                    );
                    ui.painter().text(
                        pos2(rect.left() + 27.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        font,
                        fg,
                    );

                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        *current = *val;
                    }
                }
            });
        });
}

/// Elevated drag-and-drop / click-to-browse zone for selecting a delimited file.
pub fn drop_zone(
    ui: &mut egui::Ui,
    palette: &Palette,
    selected_name: Option<&str>,
    selected_size: Option<u64>,
    hovering_files: bool,
) -> egui::Response {
    let width = ui.available_width().max(200.0);
    let size = Vec2::new(width, 134.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let active = hovering_files || response.hovered();

    let fill = if active {
        palette.accent_soft
    } else {
        palette.surface_elevated
    };
    let stroke = Stroke::new(
        if active { 1.8 } else { 1.2 },
        if active || selected_name.is_some() {
            palette.accent
        } else {
            palette.border
        },
    );

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), fill);
    painter.rect_stroke(rect, CornerRadius::same(10), stroke, StrokeKind::Inside);

    let icon_badge_rect =
        Rect::from_center_size(rect.center() - Vec2::new(0.0, 24.0), Vec2::splat(36.0));
    painter.rect_filled(icon_badge_rect, CornerRadius::same(10), palette.accent_soft);
    let (icon, title, subtitle) = match selected_name {
        Some(name) => (
            Icon::FileSpreadsheet,
            name.to_string(),
            format!(
                "{} · Click or drop another file to replace",
                selected_size
                    .map(format_bytes)
                    .unwrap_or_else(|| "Unknown size".into())
            ),
        ),
        None => (
            Icon::UploadCloud,
            "Drop your CSV or delimited file here".to_string(),
            "or click to browse (.csv, .tsv, .psv, .txt, .dat, .dsv)".to_string(),
        ),
    };
    paint_icon(
        painter,
        Rect::from_center_size(icon_badge_rect.center(), Vec2::splat(19.0)),
        icon,
        palette.accent,
    );

    painter.text(
        rect.center() + Vec2::new(0.0, 10.0),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(14.5),
        palette.text_primary,
    );
    painter.text(
        rect.center() + Vec2::new(0.0, 30.0),
        Align2::CENTER_CENTER,
        subtitle,
        FontId::proportional(11.5),
        palette.text_secondary,
    );

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Centered empty-state card content with optional call-to-action button (`true` when clicked).
pub fn empty_state(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    title: &str,
    subtitle: &str,
    cta: Option<(Icon, &str)>,
) -> bool {
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.add_space(36.0);
        let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
        ui.painter()
            .rect_filled(badge_rect, CornerRadius::same(14), palette.accent_soft);
        paint_icon(
            ui.painter(),
            Rect::from_center_size(badge_rect.center(), Vec2::splat(26.0)),
            icon,
            palette.accent,
        );
        ui.add_space(12.0);
        ui.label(
            RichText::new(title)
                .size(17.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(subtitle)
                .size(13.0)
                .color(palette.text_secondary),
        );
        if let Some((cta_icon, cta_label)) = cta {
            ui.add_space(14.0);
            if primary_button(ui, palette, Some(cta_icon), cta_label, true).clicked() {
                clicked = true;
            }
        }
        ui.add_space(32.0);
    });
    clicked
}

/// Compact dismissible toast notification banner (`true` when user clicks dismiss).
pub fn toast_banner(ui: &mut egui::Ui, palette: &Palette, msg: &str, ok: bool) -> bool {
    let mut dismissed = false;
    let (fg, bg, icon) = if ok {
        (palette.success, palette.success_soft, Icon::CheckCircle)
    } else {
        (palette.danger, palette.danger_soft, Icon::AlertTriangle)
    };
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, fg.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                paint_icon(ui.painter(), rect, icon, fg);
                ui.label(RichText::new(msg).size(12.5).color(palette.text_primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (x_rect, x_resp) =
                        ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                    paint_icon(
                        ui.painter(),
                        Rect::from_center_size(x_rect.center(), Vec2::splat(12.0)),
                        Icon::X,
                        palette.text_secondary,
                    );
                    if x_resp
                        .on_hover_text("Dismiss")
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        dismissed = true;
                    }
                });
            });
        });
    dismissed
}
