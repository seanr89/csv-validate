//! Modern Dual Dark & Light web-inspired design system tokens and egui style builder.

use csv_validate_gui::settings::ThemeMode;
use eframe::egui::{self, Color32, CornerRadius, Margin, Shadow, Stroke, TextStyle, Vec2};

/// Semantic color palette for the desktop web-style shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub is_dark: bool,
    pub canvas: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub surface_elevated: Color32,
    pub surface_hover: Color32,
    pub border: Color32,
    pub border_subtle: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub info: Color32,
    pub info_soft: Color32,
}

impl Palette {
    pub const fn dark() -> Self {
        Self {
            is_dark: true,
            canvas: Color32::from_rgb(11, 16, 27),  // #0B101B
            sidebar: Color32::from_rgb(15, 22, 36), // #0F1624
            surface: Color32::from_rgb(20, 29, 46), // #141D2E
            surface_elevated: Color32::from_rgb(27, 39, 61), // #1B273D
            surface_hover: Color32::from_rgb(34, 49, 76), // #22314C
            border: Color32::from_rgb(36, 50, 75),  // #24324B
            border_subtle: Color32::from_rgb(26, 38, 59), // #1A263B
            text_primary: Color32::from_rgb(241, 245, 249), // #F1F5F9
            text_secondary: Color32::from_rgb(148, 163, 184), // #94A3B8
            text_muted: Color32::from_rgb(100, 116, 139), // #64748B
            accent: Color32::from_rgb(56, 132, 255), // #3884FF
            accent_hover: Color32::from_rgb(78, 148, 255),
            accent_soft: Color32::from_rgba_premultiplied(8, 19, 36, 36),
            success: Color32::from_rgb(60, 195, 91), // #3CC35B
            success_soft: Color32::from_rgba_premultiplied(9, 28, 14, 36),
            danger: Color32::from_rgb(248, 81, 73), // #F85149
            danger_soft: Color32::from_rgba_premultiplied(38, 12, 11, 39),
            warning: Color32::from_rgb(227, 179, 65), // #E3B341
            warning_soft: Color32::from_rgba_premultiplied(35, 27, 10, 39),
            info: Color32::from_rgb(56, 189, 248), // #38BDF8
            info_soft: Color32::from_rgba_premultiplied(9, 28, 37, 39),
        }
    }

    pub const fn light() -> Self {
        Self {
            is_dark: false,
            canvas: Color32::from_rgb(248, 250, 252), // #F8FAFC
            sidebar: Color32::from_rgb(241, 245, 249), // #F1F5F9
            surface: Color32::from_rgb(255, 255, 255), // #FFFFFF
            surface_elevated: Color32::from_rgb(248, 250, 252), // #F8FAFC
            surface_hover: Color32::from_rgb(226, 232, 240), // #E2E8F0
            border: Color32::from_rgb(226, 232, 240), // #E2E8F0
            border_subtle: Color32::from_rgb(237, 242, 247), // #EDF2F7
            text_primary: Color32::from_rgb(15, 23, 42), // #0F172A
            text_secondary: Color32::from_rgb(71, 85, 105), // #475569
            text_muted: Color32::from_rgb(148, 163, 184), // #94A3B8
            accent: Color32::from_rgb(37, 99, 235),   // #2563EB
            accent_hover: Color32::from_rgb(29, 78, 216),
            accent_soft: Color32::from_rgba_premultiplied(4, 10, 24, 26),
            success: Color32::from_rgb(22, 163, 74), // #16A34A
            success_soft: Color32::from_rgba_premultiplied(2, 17, 8, 26),
            danger: Color32::from_rgb(220, 38, 38), // #DC2626
            danger_soft: Color32::from_rgba_premultiplied(23, 4, 4, 26),
            warning: Color32::from_rgb(217, 119, 6), // #D97706
            warning_soft: Color32::from_rgba_premultiplied(26, 14, 1, 31),
            info: Color32::from_rgb(2, 132, 199), // #0284C7
            info_soft: Color32::from_rgba_premultiplied(0, 14, 21, 26),
        }
    }

    pub fn card_shadow(&self) -> Shadow {
        if self.is_dark {
            Shadow::NONE
        } else {
            Shadow {
                offset: [0, 2],
                blur: 8,
                spread: 0,
                color: Color32::from_black_alpha(14),
            }
        }
    }
}

/// Resolves the active [`Palette`] for `mode` and applies global egui styling.
pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) -> Palette {
    let pref = match mode {
        ThemeMode::System => egui::ThemePreference::System,
        ThemeMode::Dark => egui::ThemePreference::Dark,
        ThemeMode::Light => egui::ThemePreference::Light,
    };
    ctx.set_theme(pref);

    let is_dark = match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => ctx.theme() == egui::Theme::Dark,
    };
    let palette = if is_dark {
        Palette::dark()
    } else {
        Palette::light()
    };

    ctx.global_style_mut(|style| {
        let mut visuals = if palette.is_dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };

        visuals.override_text_color = Some(palette.text_primary);
        visuals.panel_fill = palette.canvas;
        visuals.window_fill = palette.surface;
        visuals.extreme_bg_color = palette.surface_elevated;
        visuals.faint_bg_color = palette.border_subtle;
        visuals.hyperlink_color = palette.accent;
        visuals.warn_fg_color = palette.warning;
        visuals.error_fg_color = palette.danger;

        let radius = CornerRadius::same(8);
        visuals.window_corner_radius = CornerRadius::same(12);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.window_stroke = Stroke::new(1.0, palette.border);
        visuals.window_shadow = if palette.is_dark {
            Shadow {
                offset: [0, 8],
                blur: 24,
                spread: 0,
                color: Color32::from_black_alpha(110),
            }
        } else {
            Shadow {
                offset: [0, 8],
                blur: 24,
                spread: 0,
                color: Color32::from_black_alpha(28),
            }
        };

        visuals.selection.bg_fill = palette.accent_soft;
        visuals.selection.stroke = Stroke::new(1.0, palette.accent);

        visuals.widgets.noninteractive.bg_fill = palette.surface;
        visuals.widgets.noninteractive.weak_bg_fill = palette.surface_elevated;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, palette.text_secondary);
        visuals.widgets.noninteractive.corner_radius = radius;

        visuals.widgets.inactive.bg_fill = palette.surface_elevated;
        visuals.widgets.inactive.weak_bg_fill = palette.surface_elevated;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, palette.text_primary);
        visuals.widgets.inactive.corner_radius = radius;

        visuals.widgets.hovered.bg_fill = palette.surface_hover;
        visuals.widgets.hovered.weak_bg_fill = palette.surface_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, palette.accent);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.2, palette.text_primary);
        visuals.widgets.hovered.corner_radius = radius;
        visuals.widgets.hovered.expansion = 0.0;

        visuals.widgets.active.bg_fill = palette.accent_soft;
        visuals.widgets.active.weak_bg_fill = palette.accent_soft;
        visuals.widgets.active.bg_stroke = Stroke::new(1.2, palette.accent);
        visuals.widgets.active.fg_stroke = Stroke::new(1.5, palette.text_primary);
        visuals.widgets.active.corner_radius = radius;
        visuals.widgets.active.expansion = 0.0;

        visuals.widgets.open.bg_fill = palette.surface_elevated;
        visuals.widgets.open.weak_bg_fill = palette.surface_elevated;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0, palette.accent);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0, palette.text_primary);
        visuals.widgets.open.corner_radius = radius;

        style.visuals = visuals;

        style.spacing.item_spacing = Vec2::new(10.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.window_margin = Margin::same(16);
        style.spacing.menu_margin = Margin::same(8);
        style.spacing.indent = 16.0;
        style.spacing.interact_size = Vec2::new(36.0, 28.0);

        style
            .text_styles
            .insert(TextStyle::Heading, egui::FontId::proportional(20.0));
        style
            .text_styles
            .insert(TextStyle::Body, egui::FontId::proportional(13.5));
        style
            .text_styles
            .insert(TextStyle::Button, egui::FontId::proportional(13.0));
        style
            .text_styles
            .insert(TextStyle::Small, egui::FontId::proportional(11.5));
        style
            .text_styles
            .insert(TextStyle::Monospace, egui::FontId::monospace(12.5));
    });

    palette
}
