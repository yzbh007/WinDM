use egui::{
    Area, Color32, CornerRadius, Frame, Id, Margin, Order, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2,
};
use rust_i18n::t;
use windm_core::{NavView, TaskStatus, format_speed_mbps};

use crate::app::WinDmApp;
use crate::icons::{Icon, paint_icon};
use crate::theme::{font_size, layout, px, px_i8};

pub fn show_docked(app: &mut WinDmApp, ui: &mut egui::Ui) {
    let p = app.palette();
    let pad_x = px_i8(10);
    let pad_y = px_i8(12);
    let panel_resp = egui::Panel::left("docked_sidebar")
        .exact_size(layout::sidebar_width())
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(p.bg_panel)
                .inner_margin(Margin {
                    left: pad_x,
                    right: pad_x,
                    top: pad_y,
                    bottom: px_i8(8),
                }),
        )
        .show(ui, |ui| {
            render_sidebar_contents(app, ui, false, pad_x as f32);
        });

    let r = panel_resp.response.rect;
    crate::theme::paint_v_divider(ui.painter(), r.right() - 1.0, r.top(), r.bottom(), p.border);
}

/// Floating overlay drawer for narrow windows (<1024px): covers the right content area
/// with a semi-transparent backdrop without changing the content area's layout width.
pub fn show_overlay(app: &mut WinDmApp, ctx: &egui::Context, screen: egui::Rect) {
    let p = app.palette();
    let pad_x = px_i8(10);
    let pad_y = px_i8(12);
    let content_rect = egui::Rect::from_min_max(
        pos2(screen.left(), screen.top() + layout::topbar_height()),
        pos2(screen.right(), screen.bottom()),
    );

    // Semi-transparent backdrop
    Area::new(Id::unique("sidebar_backdrop"))
        .order(Order::Middle)
        .fixed_pos(content_rect.min)
        .constrain_to(content_rect)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(content_rect.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 110));
            if resp.clicked() {
                app.mobile_sidebar_open = false;
            }
        });

    // Floating drawer panel
    let inner_w = layout::sidebar_width() - (pad_x as f32 * 2.0);
    let inner_h = (content_rect.height() - (pad_y as f32 * 2.0)).max(100.0);
    let drawer_resp = Area::new(Id::unique("sidebar_overlay_drawer"))
        .order(Order::Foreground)
        .fixed_pos(content_rect.min)
        .constrain_to(content_rect)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(p.bg_panel)
                .inner_margin(Margin::symmetric(pad_x, pad_y))
                .show(ui, |ui| {
                    ui.allocate_ui(vec2(inner_w, inner_h), |ui| {
                        ui.set_min_size(vec2(inner_w, inner_h));
                        ui.set_max_size(vec2(inner_w, inner_h));
                        render_sidebar_contents(app, ui, true, pad_x as f32);
                    });
                });
        });

    let r = drawer_resp.response.rect;
    crate::theme::paint_v_divider(
        &ctx.layer_painter(drawer_resp.response.layer_id),
        r.right() - 1.0,
        r.top(),
        r.bottom(),
        p.border,
    );
}

fn render_sidebar_contents(app: &mut WinDmApp, ui: &mut Ui, close_on_pick: bool, pad_x: f32) {
    let p = app.palette();
    let dl_count = app.tasks.iter().filter(|t| t.status.is_downloading_view()).count();
    let done_count = app.tasks.iter().filter(|t| t.status == TaskStatus::Completed).count();

    ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
        ui.spacing_mut().item_spacing.y = px(4.0);
        ui.horizontal(|ui| {
            ui.add_space(px(6.0));
            ui.label(
                RichText::new(t!("sidebar_task_views").as_ref())
                    .size(font_size::badge())
                    .strong()
                    .color(p.text_muted),
            );
        });
        ui.add_space(px(4.0));

        if nav_item(
            ui,
            app,
            Icon::ArrowDownCircle,
            &t!("sidebar_downloading"),
            Some(dl_count),
            app.current_view == NavView::Downloading,
        ) {
            app.current_view = NavView::Downloading;
            if close_on_pick {
                app.mobile_sidebar_open = false;
            }
        }

        if nav_item(
            ui,
            app,
            Icon::CheckCircle,
            &t!("sidebar_completed"),
            Some(done_count),
            app.current_view == NavView::Completed,
        ) {
            app.current_view = NavView::Completed;
            if close_on_pick {
                app.mobile_sidebar_open = false;
            }
        }

        // Push bottom section down using its exact measured height (never clips or overlaps)
        let bottom_h_id = Id::unique("sidebar_bottom_section_h");
        let default_bottom_h = if app.settings.down_limit_on || app.settings.up_limit_on {
            px(210.0)
        } else {
            px(184.0)
        };
        let last_bottom_h = ui
            .ctx()
            .memory(|m| m.data.get_temp::<f32>(bottom_h_id))
            .unwrap_or(default_bottom_h);
        let remain = (ui.available_height() - last_bottom_h).max(px(8.0));
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(remain);

        let bottom_resp = ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;

            // Full-width closed divider line above 全局设置 (spans full sidebar width edge-to-edge)
            let (sep_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            crate::theme::paint_h_divider(
                ui.painter(),
                sep_r.left() - pad_x,
                sep_r.right() + pad_x,
                sep_r.top(),
                p.border,
            );
            ui.add_space(px(6.0));

            if nav_item(
                ui,
                app,
                Icon::Settings,
                &t!("sidebar_settings"),
                None,
                app.current_view == NavView::Settings,
            ) {
                if app.current_view != NavView::Settings {
                    app.previous_list_view = app.current_view;
                }
                app.current_view = NavView::Settings;
                if close_on_pick {
                    app.mobile_sidebar_open = false;
                }
            }

            ui.add_space(px(6.0));
            render_global_throughput_card(app, ui);

            if app.settings.down_limit_on || app.settings.up_limit_on {
                ui.add_space(px(6.0));
                render_rate_limit_tag(app, ui);
            }

            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                ui.add_space(px(6.0));
                ui.label(
                    RichText::new(format!(
                        "{}:\\ {}",
                        app.default_dir_disk.drive_label,
                        t!("sidebar_free_space")
                    ))
                    .monospace()
                    .size(font_size::badge())
                    .color(p.text_muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(px(4.0));
                    ui.label(
                        RichText::new(&app.default_dir_disk.formatted_free)
                            .monospace()
                            .size(font_size::badge())
                            .color(p.text_secondary),
                    );
                });
            });
        });

        let measured_h = bottom_resp.response.rect.height();
        if measured_h > 10.0 && (measured_h - last_bottom_h).abs() > 0.5 {
            ui.ctx()
                .memory_mut(|m| m.data.insert_temp(bottom_h_id, measured_h));
            ui.ctx().request_repaint();
        }
    });
}

fn render_global_throughput_card(app: &WinDmApp, ui: &mut Ui) {
    let p = app.palette();
    let total_down = app.total_down_speed();
    let total_up = app.total_up_speed();

    Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(px_i8(8), px_i8(7)))
        .show(ui, |ui| {
            let inner_w = ui.available_width();
            ui.set_width(inner_w);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // Top row: live down (sky) & up (violet) throughput
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("↓ {}", format_speed_mbps(total_down)))
                            .monospace()
                            .strong()
                            .size(px(10.5))
                            .color(p.sky),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("↑ {}", format_speed_mbps(total_up)))
                                .monospace()
                                .strong()
                                .size(px(10.5))
                                .color(p.violet),
                        );
                    });
                });

                ui.add_space(px(5.0));

                // Dual-line throughput sparkline (down = sky, up = violet, low-alpha area fills)
                let (plot_rect, _) = ui.allocate_exact_size(vec2(inner_w, px(44.0)), Sense::hover());
                paint_dual_sparkline(
                    ui.painter(),
                    plot_rect,
                    &app.global_down_history,
                    &app.global_up_history,
                    p.sky_btn_hover,
                    p.alpha(p.sky_btn_hover, 38),
                    p.violet,
                    p.alpha(p.violet, 32),
                );
            });
        });
}

fn render_rate_limit_tag(app: &WinDmApp, ui: &mut Ui) {
    let p = app.palette();
    let down_on = app.settings.down_limit_on;
    let up_on = app.settings.up_limit_on;

    let (label, color) = match (down_on, up_on) {
        (true, true) => (t!("sidebar_limit_both"), p.amber),
        (true, false) => (t!("sidebar_limit_down"), p.amber),
        (false, true) => (t!("sidebar_limit_up"), p.violet),
        (false, false) => return,
    };

    let mut tip_lines = Vec::new();
    if down_on {
        tip_lines.push(format!(
            "{} ↓ {}",
            t!("status_limit_prefix"),
            format_limit_kb(app.settings.down_limit_kb)
        ));
    }
    if up_on {
        tip_lines.push(format!(
            "{} ↑ {}",
            t!("status_limit_prefix"),
            format_limit_kb(app.settings.up_limit_kb)
        ));
    }
    let tooltip = tip_lines.join("\n");

    let font = egui::FontId::proportional(font_size::badge());
    let galley = ui.painter().layout_no_wrap(label.into_owned(), font, color);
    let desired = vec2(px(18.0) + galley.size().x + px(9.0), px(22.0));
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::hover());
    if ui.is_rect_visible(rect) {
        let fill = if resp.hovered() {
            p.alpha(color, 44)
        } else {
            p.alpha(color, 24)
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(6),
            fill,
            Stroke::new(1.0, p.alpha(color, 80)),
            egui::StrokeKind::Inside,
        );
        let dot_center = pos2(rect.left() + px(9.0), rect.center().y);
        ui.painter().circle_filled(dot_center, px(2.8), color);
        ui.painter().galley(
            pos2(rect.left() + px(17.0), rect.center().y - galley.size().y * 0.5),
            galley,
            color,
        );
    }
    resp.on_hover_text(tooltip);
}

pub(crate) fn format_limit_kb(kb: u32) -> String {
    if kb < 1024 {
        format!("{kb} KB/s")
    } else if kb.is_multiple_of(1024) {
        format!("{} MB/s", kb / 1024)
    } else {
        format!("{:.1} MB/s", f64::from(kb) / 1024.0)
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_dual_sparkline(
    painter: &egui::Painter,
    rect: Rect,
    down_data: &[f64],
    up_data: &[f64],
    down_stroke: Color32,
    down_fill: Color32,
    up_stroke: Color32,
    up_fill: Color32,
) {
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let max_val = down_data.iter().chain(up_data.iter()).copied().fold(10.0_f64, f64::max) * 1.15;

    let draw_series = |data: &[f64], stroke_col: Color32, fill_col: Color32| {
        if data.len() < 2 {
            return;
        }
        let step_x = rect.width() / (data.len() - 1) as f32;
        let mut pts: Vec<Pos2> = Vec::with_capacity(data.len());
        for (i, &v) in data.iter().enumerate() {
            let x = rect.left() + i as f32 * step_x;
            let norm = (v / max_val).clamp(0.0, 1.0) as f32;
            let y = rect.bottom() - norm * (rect.height() - 4.0) - 1.5;
            pts.push(pos2(x, y));
        }
        for pair in pts.windows(2) {
            let poly = vec![
                pair[0],
                pair[1],
                pos2(pair[1].x, rect.bottom()),
                pos2(pair[0].x, rect.bottom()),
            ];
            painter.add(egui::Shape::convex_polygon(poly, fill_col, Stroke::NONE));
        }
        painter.add(egui::Shape::line(pts, Stroke::new(1.5, stroke_col)));
    };

    draw_series(up_data, up_stroke, up_fill);
    draw_series(down_data, down_stroke, down_fill);
}

fn nav_item(ui: &mut Ui, app: &WinDmApp, icon: Icon, label: &str, count: Option<usize>, active: bool) -> bool {
    let p = app.palette();
    let desired = vec2(ui.available_width(), px(34.0));
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let fill = if active {
            p.alpha(p.sky_btn, 36)
        } else if resp.hovered() {
            p.bg_card
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
        }

        let fg = if active { p.sky } else { p.text_secondary };
        let icon_rect =
            egui::Rect::from_center_size(pos2(rect.left() + px(18.0), rect.center().y), vec2(px(14.5), px(14.5)));
        paint_icon(ui.painter(), icon_rect, icon, fg);

        ui.painter().text(
            pos2(rect.left() + px(33.0), rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(font_size::body()),
            if active { p.sky } else { p.text_primary },
        );

        if let Some(n) = count {
            let badge_text = n.to_string();
            let badge_rect =
                egui::Rect::from_center_size(pos2(rect.right() - px(20.0), rect.center().y), vec2(px(26.0), px(20.0)));
            ui.painter().rect_filled(
                badge_rect,
                CornerRadius::same(6),
                if active { p.alpha(p.sky_btn, 48) } else { p.bg_elevated },
            );
            ui.painter().text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                badge_text,
                egui::FontId::monospace(font_size::badge()),
                if active { p.sky } else { p.text_secondary },
            );
        } else {
            let chev_rect =
                egui::Rect::from_center_size(pos2(rect.right() - px(14.0), rect.center().y), vec2(px(13.0), px(13.0)));
            paint_icon(ui.painter(), chev_rect, Icon::ChevronRight, p.text_muted);
        }
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
