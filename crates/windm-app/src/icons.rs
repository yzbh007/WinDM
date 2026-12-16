use egui::{Color32, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Menu,
    Zap,
    Plus,
    Search,
    Sun,
    Moon,
    ArrowDownCircle,
    CheckCircle,
    Settings,
    ChevronRight,
    Pause,
    Play,
    Refresh,
    Eraser,
    PanelBottom,
    PanelLeft,
    GripVertical,
    ArrowUpToLine,
    X,
    Trash,
    FolderOpen,
    ArrowUpCircle,
    AlertTriangle,
    Inbox,
    DownloadCloud,
    FolderCog,
    Gauge,
    GlobeLock,
    Cpu,
}

/// Draw a crisp geometric vector icon using `egui::Painter` (DPI-independent, zero font dependency).
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new((s * 0.11).clamp(1.2, 2.0), color);

    match icon {
        Icon::Menu => {
            let x0 = rect.left() + s * 0.16;
            let x1 = rect.right() - s * 0.16;
            for dy in [-0.26, 0.0, 0.26] {
                let y = c.y + s * dy;
                painter.line_segment([pos2(x0, y), pos2(x1, y)], stroke);
            }
        }
        Icon::Zap => {
            let pts = vec![
                pos2(c.x + s * 0.06, rect.top() + s * 0.10),
                pos2(rect.left() + s * 0.18, c.y + s * 0.04),
                pos2(c.x + s * 0.02, c.y + s * 0.04),
                pos2(c.x - s * 0.08, rect.bottom() - s * 0.10),
                pos2(rect.right() - s * 0.18, c.y - s * 0.04),
                pos2(c.x - s * 0.02, c.y - s * 0.04),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Plus => {
            let r = s * 0.30;
            painter.line_segment([pos2(c.x - r, c.y), pos2(c.x + r, c.y)], stroke);
            painter.line_segment([pos2(c.x, c.y - r), pos2(c.x, c.y + r)], stroke);
        }
        Icon::Search => {
            let oc = pos2(c.x - s * 0.08, c.y - s * 0.08);
            let r = s * 0.26;
            painter.circle_stroke(oc, r, stroke);
            painter.line_segment(
                [pos2(oc.x + r * 0.72, oc.y + r * 0.72), pos2(rect.right() - s * 0.14, rect.bottom() - s * 0.14)],
                stroke,
            );
        }
        Icon::Sun => {
            painter.circle_stroke(c, s * 0.20, stroke);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let dir = vec2(ang.cos(), ang.sin());
                painter.line_segment([c + dir * (s * 0.31), c + dir * (s * 0.42)], stroke);
            }
        }
        Icon::Moon => {
            // Crisp closed crescent outline (Lucide moon silhouette)
            let r = s * 0.36;
            let mut pts = Vec::with_capacity(28);
            // Outer arc from top-left (~-1.15 rad) counter-clockwise through bottom to right (~0.45 rad)
            let outer_steps = 16;
            for i in 0..=outer_steps {
                let t = i as f32 / outer_steps as f32;
                let a = 0.42 + t * 4.55;
                pts.push(pos2(c.x + a.cos() * r, c.y + a.sin() * r));
            }
            // Inner concave arc returning from top back to right
            let ic = pos2(c.x + r * 0.56, c.y - r * 0.44);
            let ir = r * 0.78;
            let inner_steps = 10;
            for i in 1..inner_steps {
                let t = i as f32 / inner_steps as f32;
                let a = 3.65 - t * 2.15;
                pts.push(pos2(ic.x + a.cos() * ir, ic.y + a.sin() * ir));
            }
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        Icon::ArrowDownCircle => {
            painter.circle_stroke(c, s * 0.40, stroke);
            let top = c.y - s * 0.20;
            let bot = c.y + s * 0.20;
            painter.line_segment([pos2(c.x, top), pos2(c.x, bot)], stroke);
            painter.line_segment([pos2(c.x - s * 0.16, c.y + s * 0.04), pos2(c.x, bot)], stroke);
            painter.line_segment([pos2(c.x + s * 0.16, c.y + s * 0.04), pos2(c.x, bot)], stroke);
        }
        Icon::ArrowUpCircle => {
            painter.circle_stroke(c, s * 0.38, stroke);
            painter.line_segment([pos2(c.x, c.y + s * 0.18), pos2(c.x, c.y - s * 0.18)], stroke);
            painter.line_segment([pos2(c.x - s * 0.14, c.y - s * 0.04), pos2(c.x, c.y - s * 0.18)], stroke);
            painter.line_segment([pos2(c.x + s * 0.14, c.y - s * 0.04), pos2(c.x, c.y - s * 0.18)], stroke);
        }
        Icon::CheckCircle => {
            painter.circle_stroke(c, s * 0.38, stroke);
            painter.line_segment([pos2(c.x - s * 0.15, c.y), pos2(c.x - s * 0.03, c.y + s * 0.13)], stroke);
            painter.line_segment([pos2(c.x - s * 0.03, c.y + s * 0.13), pos2(c.x + s * 0.18, c.y - s * 0.12)], stroke);
        }
        Icon::Settings => {
            // 8-tooth gear icon: center hole + gear ring + 8 radial teeth
            painter.circle_stroke(c, s * 0.13, stroke);
            painter.circle_stroke(c, s * 0.28, stroke);
            let tooth_stroke = Stroke::new((s * 0.13).clamp(1.6, 2.4), color);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let dir = vec2(ang.cos(), ang.sin());
                painter.line_segment([c + dir * (s * 0.27), c + dir * (s * 0.41)], tooth_stroke);
            }
        }
        Icon::ChevronRight => {
            painter.line_segment([pos2(c.x - s * 0.10, c.y - s * 0.22), pos2(c.x + s * 0.14, c.y)], stroke);
            painter.line_segment([pos2(c.x + s * 0.14, c.y), pos2(c.x - s * 0.10, c.y + s * 0.22)], stroke);
        }
        Icon::Pause => {
            let h = s * 0.28;
            let dx = s * 0.14;
            painter.line_segment([pos2(c.x - dx, c.y - h), pos2(c.x - dx, c.y + h)], Stroke::new(2.0, color));
            painter.line_segment([pos2(c.x + dx, c.y - h), pos2(c.x + dx, c.y + h)], Stroke::new(2.0, color));
        }
        Icon::Play => {
            let pts = vec![
                pos2(c.x - s * 0.18, c.y - s * 0.26),
                pos2(c.x + s * 0.26, c.y),
                pos2(c.x - s * 0.18, c.y + s * 0.26),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Refresh => {
            // Lucide refresh-cw: two clean opposing arcs + crisp V arrowheads
            let r = s * 0.34;
            let top_arc: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let a = -2.65 + (i as f32 / 10.0) * 2.35;
                    pos2(c.x + a.cos() * r, c.y + a.sin() * r)
                })
                .collect();
            let bot_arc: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let a = 0.49 + (i as f32 / 10.0) * 2.35;
                    pos2(c.x + a.cos() * r, c.y + a.sin() * r)
                })
                .collect();
            painter.add(egui::Shape::line(top_arc, stroke));
            painter.add(egui::Shape::line(bot_arc, stroke));
            // Top-right arrowhead
            let tr = pos2(c.x + (-0.30_f32).cos() * r, c.y + (-0.30_f32).sin() * r);
            painter.line_segment([tr, pos2(tr.x, tr.y - s * 0.20)], stroke);
            painter.line_segment([tr, pos2(tr.x - s * 0.20, tr.y)], stroke);
            // Bottom-left arrowhead
            let bl = pos2(c.x + (2.84_f32).cos() * r, c.y + (2.84_f32).sin() * r);
            painter.line_segment([bl, pos2(bl.x, bl.y + s * 0.20)], stroke);
            painter.line_segment([bl, pos2(bl.x + s * 0.20, bl.y)], stroke);
        }
        Icon::Eraser => {
            // Lucide eraser: tilted block + split crease + bottom baseline
            let pts = vec![
                pos2(c.x - s * 0.04, c.y - s * 0.34),
                pos2(c.x + s * 0.36, c.y + s * 0.02),
                pos2(c.x + s * 0.06, c.y + s * 0.34),
                pos2(c.x - s * 0.20, c.y + s * 0.34),
                pos2(c.x - s * 0.36, c.y + s * 0.14),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
            painter.line_segment(
                [pos2(c.x - s * 0.20, c.y - s * 0.14), pos2(c.x + s * 0.14, c.y + s * 0.20)],
                stroke,
            );
            painter.line_segment(
                [pos2(c.x + s * 0.04, c.y + s * 0.34), pos2(c.x + s * 0.36, c.y + s * 0.34)],
                stroke,
            );
        }
        Icon::PanelBottom => {
            // Lucide panel-bottom: rounded frame with lower horizontal split
            let r = Rect::from_center_size(c, vec2(s * 0.76, s * 0.72));
            painter.rect_stroke(r, 2.5, stroke, egui::StrokeKind::Middle);
            let y = r.bottom() - r.height() * 0.32;
            painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], stroke);
        }
        Icon::PanelLeft => {
            // Lucide panel-left: rounded frame with left vertical split
            let r = Rect::from_center_size(c, vec2(s * 0.76, s * 0.72));
            painter.rect_stroke(r, 2.5, stroke, egui::StrokeKind::Middle);
            let x = r.left() + r.width() * 0.34;
            painter.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], stroke);
        }
        Icon::GripVertical => {
            let dot_r = (s * 0.075).max(1.1);
            for dx in [-0.14, 0.14] {
                for dy in [-0.26, 0.0, 0.26] {
                    painter.circle_filled(pos2(c.x + s * dx, c.y + s * dy), dot_r, color);
                }
            }
        }
        Icon::ArrowUpToLine => {
            let top = c.y - s * 0.30;
            painter.line_segment([pos2(c.x - s * 0.26, top), pos2(c.x + s * 0.26, top)], stroke);
            painter.line_segment([pos2(c.x, top + s * 0.14), pos2(c.x, c.y + s * 0.32)], stroke);
            painter.line_segment([pos2(c.x - s * 0.18, top + s * 0.30), pos2(c.x, top + s * 0.14)], stroke);
            painter.line_segment([pos2(c.x + s * 0.18, top + s * 0.30), pos2(c.x, top + s * 0.14)], stroke);
        }
        Icon::X => {
            let r = s * 0.26;
            painter.line_segment([pos2(c.x - r, c.y - r), pos2(c.x + r, c.y + r)], stroke);
            painter.line_segment([pos2(c.x + r, c.y - r), pos2(c.x - r, c.y + r)], stroke);
        }
        Icon::Trash => {
            // Lucide trash-2: overhanging lid, small top handle, tapered trapezoid body, 2 inner ribs
            let lid_y = c.y - s * 0.20;
            let bot_y = c.y + s * 0.36;
            // Small top handle arch
            painter.add(egui::Shape::line(
                vec![
                    pos2(c.x - s * 0.13, lid_y),
                    pos2(c.x - s * 0.13, lid_y - s * 0.14),
                    pos2(c.x + s * 0.13, lid_y - s * 0.14),
                    pos2(c.x + s * 0.13, lid_y),
                ],
                stroke,
            ));
            // Overhanging lid bar
            painter.line_segment([pos2(c.x - s * 0.36, lid_y), pos2(c.x + s * 0.36, lid_y)], stroke);
            // Tapered trapezoid body
            painter.add(egui::Shape::line(
                vec![
                    pos2(c.x - s * 0.27, lid_y),
                    pos2(c.x - s * 0.22, bot_y),
                    pos2(c.x + s * 0.22, bot_y),
                    pos2(c.x + s * 0.27, lid_y),
                ],
                stroke,
            ));
            // Two vertical ribs inside
            let rib_top = lid_y + s * 0.15;
            let rib_bot = bot_y - s * 0.13;
            painter.line_segment([pos2(c.x - s * 0.09, rib_top), pos2(c.x - s * 0.08, rib_bot)], stroke);
            painter.line_segment([pos2(c.x + s * 0.09, rib_top), pos2(c.x + s * 0.08, rib_bot)], stroke);
        }
        Icon::FolderOpen => {
            // Lucide folder-open: back folder tab + angled open front flap
            let back = vec![
                pos2(c.x - s * 0.36, c.y + s * 0.30),
                pos2(c.x - s * 0.36, c.y - s * 0.28),
                pos2(c.x - s * 0.06, c.y - s * 0.28),
                pos2(c.x + s * 0.04, c.y - s * 0.16),
                pos2(c.x + s * 0.32, c.y - s * 0.16),
                pos2(c.x + s * 0.32, c.y - s * 0.02),
            ];
            painter.add(egui::Shape::line(back, stroke));
            let front = vec![
                pos2(c.x - s * 0.36, c.y + s * 0.30),
                pos2(c.x - s * 0.24, c.y - s * 0.02),
                pos2(c.x + s * 0.40, c.y - s * 0.02),
                pos2(c.x + s * 0.28, c.y + s * 0.30),
            ];
            painter.add(egui::Shape::closed_line(front, stroke));
        }
        Icon::AlertTriangle => {
            let top = pos2(c.x, rect.top() + s * 0.14);
            let bl = pos2(rect.left() + s * 0.12, rect.bottom() - s * 0.16);
            let br = pos2(rect.right() - s * 0.12, rect.bottom() - s * 0.16);
            painter.add(egui::Shape::closed_line(vec![top, br, bl], stroke));
            painter.line_segment([pos2(c.x, c.y - s * 0.08), pos2(c.x, c.y + s * 0.10)], stroke);
            painter.circle_filled(pos2(c.x, c.y + s * 0.21), 1.3, color);
        }
        Icon::Inbox => {
            let r = Rect::from_center_size(c, vec2(s * 0.72, s * 0.56));
            painter.rect_stroke(r, 3.0, stroke, egui::StrokeKind::Middle);
            let mid_y = c.y + s * 0.04;
            painter.line_segment([pos2(r.left(), mid_y), pos2(c.x - s * 0.12, mid_y)], stroke);
            painter.line_segment([pos2(c.x + s * 0.12, mid_y), pos2(r.right(), mid_y)], stroke);
        }
        Icon::DownloadCloud => {
            // Clean download tray + down arrow (crisp and unmistakable at 16-18px)
            let tray_y = c.y + s * 0.32;
            let left = c.x - s * 0.34;
            let right = c.x + s * 0.34;
            let tray_top = c.y + s * 0.12;
            painter.add(egui::Shape::line(
                vec![
                    pos2(left, tray_top),
                    pos2(left, tray_y),
                    pos2(right, tray_y),
                    pos2(right, tray_top),
                ],
                stroke,
            ));
            let arrow_top = c.y - s * 0.34;
            let arrow_tip = c.y + s * 0.12;
            painter.line_segment([pos2(c.x, arrow_top), pos2(c.x, arrow_tip)], stroke);
            painter.line_segment([pos2(c.x - s * 0.18, arrow_tip - s * 0.18), pos2(c.x, arrow_tip)], stroke);
            painter.line_segment([pos2(c.x + s * 0.18, arrow_tip - s * 0.18), pos2(c.x, arrow_tip)], stroke);
        }
        Icon::FolderCog => {
            let r = Rect::from_center_size(c, vec2(s * 0.74, s * 0.54));
            painter.rect_stroke(r, 2.0, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [pos2(r.left(), r.top() + s * 0.14), pos2(r.right(), r.top() + s * 0.14)],
                stroke,
            );
            painter.circle_stroke(pos2(c.x + s * 0.12, c.y + s * 0.08), s * 0.11, stroke);
        }
        Icon::Gauge => {
            let r = s * 0.36;
            let arc: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = std::f32::consts::PI * 0.85 + (i as f32 / 12.0) * (std::f32::consts::PI * 1.3);
                    pos2(c.x + a.cos() * r, c.y + s * 0.06 + a.sin() * r)
                })
                .collect();
            painter.add(egui::Shape::line(arc, stroke));
            painter.line_segment(
                [pos2(c.x, c.y + s * 0.10), pos2(c.x + s * 0.20, c.y - s * 0.14)],
                stroke,
            );
            painter.circle_filled(pos2(c.x, c.y + s * 0.10), 1.8, color);
        }
        Icon::GlobeLock => {
            let r = s * 0.34;
            painter.circle_stroke(c, r, stroke);
            painter.line_segment([pos2(c.x - r, c.y), pos2(c.x + r, c.y)], stroke);
            painter.line_segment([pos2(c.x, c.y - r), pos2(c.x, c.y + r)], stroke);
        }
        Icon::Cpu => {
            let r = Rect::from_center_size(c, vec2(s * 0.48, s * 0.48));
            painter.rect_stroke(r, 2.0, stroke, egui::StrokeKind::Middle);
            let inner = Rect::from_center_size(c, vec2(s * 0.20, s * 0.20));
            painter.rect_filled(inner, 1.0, color);
            for d in [-0.12, 0.12] {
                painter.line_segment([pos2(c.x + s * d, r.top()), pos2(c.x + s * d, r.top() - s * 0.14)], stroke);
                painter.line_segment([pos2(c.x + s * d, r.bottom()), pos2(c.x + s * d, r.bottom() + s * 0.14)], stroke);
                painter.line_segment([pos2(r.left(), c.y + s * d), pos2(r.left() - s * 0.14, c.y + s * d)], stroke);
                painter.line_segment([pos2(r.right(), c.y + s * d), pos2(r.right() + s * 0.14, c.y + s * d)], stroke);
            }
        }
    }
}

/// Interactive square icon button with hover background highlight and tooltip.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: Vec2,
    icon_color: Color32,
    hover_color: Color32,
    bg_normal: Color32,
    bg_hover: Color32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let fill = if hovered { bg_hover } else { bg_normal };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, 7.0, fill);
        }
        let icon_rect = Rect::from_center_size(rect.center(), vec2(14.0, 14.0));
        paint_icon(
            ui.painter(),
            icon_rect,
            icon,
            if hovered { hover_color } else { icon_color },
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}
