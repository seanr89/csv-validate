//! Crisp Lucide-style vector icon library rendered directly via [`egui::Painter`].

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, pos2};

/// Semantic icon catalog used across navigation, cards, buttons, and status badges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    ShieldCheck,
    FileCode,
    History,
    Settings,
    Info,
    PanelLeftClose,
    PanelLeftOpen,
    Sun,
    Moon,
    Monitor,
    RefreshCw,
    FolderOpen,
    Copy,
    Sparkles,
    Trash,
    X,
    UploadCloud,
    FileSpreadsheet,
    Play,
    Square,
    CheckCircle,
    XCircle,
    AlertTriangle,
    Search,
    Filter,
    Download,
    ArrowRight,
    SlidersHorizontal,
    Cpu,
    Plus,
    ChevronUp,
    ChevronDown,
}

/// Paints `icon` inside `rect` with proportional stroke weight.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let w = (rect.width() * 0.105).clamp(1.25, 2.2);
    let stroke = Stroke::new(w, color);

    let pt = |x: f32, y: f32| -> Pos2 {
        pos2(
            rect.left() + x * rect.width(),
            rect.top() + y * rect.height(),
        )
    };
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([pt(a.0, a.1), pt(b.0, b.1)], stroke);
    };
    let poly = |pts: &[(f32, f32)]| {
        let mapped: Vec<Pos2> = pts.iter().map(|&(x, y)| pt(x, y)).collect();
        painter.add(egui::Shape::line(mapped, stroke));
    };

    match icon {
        Icon::ShieldCheck => {
            poly(&[
                (0.50, 0.10),
                (0.84, 0.24),
                (0.84, 0.52),
                (0.50, 0.90),
                (0.16, 0.52),
                (0.16, 0.24),
                (0.50, 0.10),
            ]);
            poly(&[(0.35, 0.50), (0.46, 0.62), (0.67, 0.39)]);
        }
        Icon::FileCode => {
            poly(&[
                (0.22, 0.12),
                (0.62, 0.12),
                (0.80, 0.30),
                (0.80, 0.88),
                (0.22, 0.88),
                (0.22, 0.12),
            ]);
            poly(&[(0.62, 0.12), (0.62, 0.30), (0.80, 0.30)]);
            poly(&[(0.42, 0.50), (0.32, 0.60), (0.42, 0.70)]);
            poly(&[(0.58, 0.50), (0.68, 0.60), (0.58, 0.70)]);
        }
        Icon::History => {
            // Circular arc ~270 deg + arrow + clock hands
            let mut pts = Vec::new();
            let center = (0.52, 0.52);
            let r = 0.36;
            for i in 0..=18 {
                let angle = -std::f32::consts::FRAC_PI_4 * 3.0
                    + (i as f32 / 18.0) * (std::f32::consts::PI * 1.65);
                pts.push((center.0 + r * angle.cos(), center.1 + r * angle.sin()));
            }
            poly(&pts);
            poly(&[(0.14, 0.28), (0.14, 0.44), (0.30, 0.44)]);
            poly(&[(0.52, 0.30), (0.52, 0.52), (0.68, 0.60)]);
        }
        Icon::Settings => {
            painter.circle_stroke(pt(0.50, 0.50), rect.width() * 0.16, stroke);
            painter.circle_stroke(pt(0.50, 0.50), rect.width() * 0.33, stroke);
            for i in 0..8 {
                let angle = i as f32 * std::f32::consts::FRAC_PI_4;
                let inner = (0.50 + 0.33 * angle.cos(), 0.50 + 0.33 * angle.sin());
                let outer = (0.50 + 0.44 * angle.cos(), 0.50 + 0.44 * angle.sin());
                line(inner, outer);
            }
        }
        Icon::PanelLeftClose => {
            painter.rect_stroke(
                Rect::from_min_max(pt(0.12, 0.16), pt(0.88, 0.84)),
                2.0,
                stroke,
                egui::StrokeKind::Middle,
            );
            line((0.36, 0.16), (0.36, 0.84));
            poly(&[(0.66, 0.38), (0.54, 0.50), (0.66, 0.62)]);
        }
        Icon::PanelLeftOpen => {
            painter.rect_stroke(
                Rect::from_min_max(pt(0.12, 0.16), pt(0.88, 0.84)),
                2.0,
                stroke,
                egui::StrokeKind::Middle,
            );
            line((0.36, 0.16), (0.36, 0.84));
            poly(&[(0.56, 0.38), (0.68, 0.50), (0.56, 0.62)]);
        }
        Icon::Sun => {
            painter.circle_stroke(pt(0.50, 0.50), rect.width() * 0.20, stroke);
            for i in 0..8 {
                let angle = i as f32 * std::f32::consts::FRAC_PI_4;
                line(
                    (0.50 + 0.30 * angle.cos(), 0.50 + 0.30 * angle.sin()),
                    (0.50 + 0.42 * angle.cos(), 0.50 + 0.42 * angle.sin()),
                );
            }
        }
        Icon::Moon => {
            poly(&[
                (0.58, 0.14),
                (0.46, 0.24),
                (0.42, 0.40),
                (0.48, 0.56),
                (0.64, 0.64),
                (0.84, 0.62),
                (0.76, 0.78),
                (0.58, 0.86),
                (0.36, 0.84),
                (0.20, 0.70),
                (0.16, 0.48),
                (0.22, 0.28),
                (0.38, 0.16),
                (0.58, 0.14),
            ]);
        }
        Icon::Monitor => {
            painter.rect_stroke(
                Rect::from_min_max(pt(0.12, 0.18), pt(0.88, 0.68)),
                2.0,
                stroke,
                egui::StrokeKind::Middle,
            );
            line((0.50, 0.68), (0.50, 0.84));
            line((0.32, 0.84), (0.68, 0.84));
        }
        Icon::RefreshCw => {
            let mut pts = Vec::new();
            for i in 0..=16 {
                let angle = -0.3 + (i as f32 / 16.0) * (std::f32::consts::PI * 1.55);
                pts.push((0.50 + 0.34 * angle.cos(), 0.50 + 0.34 * angle.sin()));
            }
            poly(&pts);
            poly(&[(0.72, 0.18), (0.84, 0.34), (0.66, 0.38)]);
        }
        Icon::FolderOpen => {
            poly(&[
                (0.12, 0.24),
                (0.40, 0.24),
                (0.48, 0.34),
                (0.84, 0.34),
                (0.84, 0.48),
                (0.22, 0.48),
                (0.12, 0.80),
                (0.12, 0.24),
            ]);
            poly(&[(0.12, 0.80), (0.80, 0.80), (0.90, 0.48), (0.22, 0.48)]);
        }
        Icon::Copy => {
            painter.rect_stroke(
                Rect::from_min_max(pt(0.36, 0.36), pt(0.86, 0.86)),
                2.0,
                stroke,
                egui::StrokeKind::Middle,
            );
            poly(&[
                (0.26, 0.64),
                (0.14, 0.64),
                (0.14, 0.14),
                (0.64, 0.14),
                (0.64, 0.26),
            ]);
        }
        Icon::Sparkles => {
            poly(&[
                (0.46, 0.12),
                (0.54, 0.38),
                (0.80, 0.46),
                (0.54, 0.54),
                (0.46, 0.80),
                (0.38, 0.54),
                (0.12, 0.46),
                (0.38, 0.38),
                (0.46, 0.12),
            ]);
            line((0.78, 0.68), (0.78, 0.88));
            line((0.68, 0.78), (0.88, 0.78));
        }
        Icon::Trash => {
            line((0.18, 0.26), (0.82, 0.26));
            poly(&[(0.38, 0.26), (0.38, 0.16), (0.62, 0.16), (0.62, 0.26)]);
            poly(&[(0.26, 0.26), (0.30, 0.84), (0.70, 0.84), (0.74, 0.26)]);
            line((0.42, 0.42), (0.42, 0.70));
            line((0.58, 0.42), (0.58, 0.70));
        }
        Icon::X => {
            line((0.24, 0.24), (0.76, 0.76));
            line((0.76, 0.24), (0.24, 0.76));
        }
        Icon::UploadCloud => {
            poly(&[
                (0.30, 0.70),
                (0.16, 0.70),
                (0.12, 0.54),
                (0.24, 0.40),
                (0.36, 0.24),
                (0.58, 0.22),
                (0.72, 0.36),
                (0.86, 0.44),
                (0.88, 0.60),
                (0.74, 0.70),
                (0.68, 0.70),
            ]);
            line((0.50, 0.84), (0.50, 0.46));
            poly(&[(0.36, 0.58), (0.50, 0.44), (0.64, 0.58)]);
        }
        Icon::FileSpreadsheet => {
            poly(&[
                (0.20, 0.12),
                (0.62, 0.12),
                (0.80, 0.30),
                (0.80, 0.88),
                (0.20, 0.88),
                (0.20, 0.12),
            ]);
            poly(&[(0.62, 0.12), (0.62, 0.30), (0.80, 0.30)]);
            painter.rect_stroke(
                Rect::from_min_max(pt(0.32, 0.44), pt(0.68, 0.76)),
                1.0,
                stroke,
                egui::StrokeKind::Middle,
            );
            line((0.32, 0.60), (0.68, 0.60));
            line((0.50, 0.44), (0.50, 0.76));
        }
        Icon::Play => {
            poly(&[(0.28, 0.18), (0.82, 0.50), (0.28, 0.82), (0.28, 0.18)]);
        }
        Icon::Square => {
            painter.rect_stroke(
                Rect::from_min_max(pt(0.22, 0.22), pt(0.78, 0.78)),
                2.0,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        Icon::CheckCircle => {
            painter.circle_stroke(pt(0.50, 0.50), rect.width() * 0.38, stroke);
            poly(&[(0.32, 0.52), (0.45, 0.65), (0.70, 0.37)]);
        }
        Icon::XCircle => {
            painter.circle_stroke(pt(0.50, 0.50), rect.width() * 0.38, stroke);
            line((0.36, 0.36), (0.64, 0.64));
            line((0.64, 0.36), (0.36, 0.64));
        }
        Icon::AlertTriangle => {
            poly(&[(0.50, 0.14), (0.88, 0.84), (0.12, 0.84), (0.50, 0.14)]);
            line((0.50, 0.40), (0.50, 0.60));
            painter.circle_filled(pt(0.50, 0.72), (w * 0.7).max(1.2), color);
        }
        Icon::Search => {
            painter.circle_stroke(pt(0.44, 0.44), rect.width() * 0.27, stroke);
            line((0.64, 0.64), (0.86, 0.86));
        }
        Icon::Filter => {
            poly(&[
                (0.14, 0.22),
                (0.86, 0.22),
                (0.58, 0.54),
                (0.58, 0.82),
                (0.42, 0.74),
                (0.42, 0.54),
                (0.14, 0.22),
            ]);
        }
        Icon::Download => {
            line((0.50, 0.16), (0.50, 0.66));
            poly(&[(0.34, 0.50), (0.50, 0.68), (0.66, 0.50)]);
            poly(&[(0.18, 0.68), (0.18, 0.84), (0.82, 0.84), (0.82, 0.68)]);
        }
        Icon::ArrowRight => {
            line((0.18, 0.50), (0.82, 0.50));
            poly(&[(0.56, 0.26), (0.82, 0.50), (0.56, 0.74)]);
        }
        Icon::SlidersHorizontal => {
            line((0.14, 0.30), (0.86, 0.30));
            line((0.14, 0.70), (0.86, 0.70));
            painter.circle_filled(pt(0.36, 0.30), w * 1.4, color);
            painter.circle_filled(pt(0.64, 0.70), w * 1.4, color);
        }
        Icon::Cpu => {
            painter.rect_stroke(
                Rect::from_min_max(pt(0.24, 0.24), pt(0.76, 0.76)),
                2.0,
                stroke,
                egui::StrokeKind::Middle,
            );
            painter.rect_stroke(
                Rect::from_min_max(pt(0.40, 0.40), pt(0.60, 0.60)),
                1.0,
                stroke,
                egui::StrokeKind::Middle,
            );
            for p in [0.38, 0.62] {
                line((p, 0.12), (p, 0.24));
                line((p, 0.76), (p, 0.88));
                line((0.12, p), (0.24, p));
                line((0.76, p), (0.88, p));
            }
        }
        Icon::Plus => {
            line((0.50, 0.20), (0.50, 0.80));
            line((0.20, 0.50), (0.80, 0.50));
        }
        Icon::ChevronUp => {
            poly(&[(0.24, 0.62), (0.50, 0.36), (0.76, 0.62)]);
        }
        Icon::ChevronDown => {
            poly(&[(0.24, 0.38), (0.50, 0.64), (0.76, 0.38)]);
        }
        Icon::Info => {
            painter.circle_stroke(pt(0.50, 0.50), rect.width() * 0.38, stroke);
            line((0.50, 0.46), (0.50, 0.72));
            painter.circle_filled(pt(0.50, 0.30), w * 0.85, color);
        }
    }
}
