use egui::{Area, Color32, CornerRadius, Frame, Id, Margin, Order, RichText, Sense, Stroke, Ui, pos2, vec2};
use rust_i18n::t;
use windm_core::{NavView, TaskStatus};

use crate::app::WinDmApp;
use crate::icons::{Icon, paint_icon};

const SIDEBAR_WIDTH: f32 = 192.0;

pub fn show_docked(app: &mut WinDmApp, ui: &mut egui::Ui) {
    let p = app.palette();
    let panel_resp = egui::Panel::left("docked_sidebar")
        .exact_size(SIDEBAR_WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(p.bg_panel)
                .inner_margin(Margin::same(10)),
        )
        .show(ui, |ui| {
            render_sidebar_contents(app, ui, false);
        });

    let r = panel_resp.response.rect;
    ui.painter().line_segment(
        [pos2(r.right() - 0.5, r.top()), pos2(r.right() - 0.5, r.bottom())],
        Stroke::new(1.0, p.border),
    );
}

/// Floating overlay drawer for narrow windows (787px–1023px): covers the right content area
/// with a semi-transparent backdrop without changing the content area's layout width.
pub fn show_overlay(app: &mut WinDmApp, ctx: &egui::Context, screen: egui::Rect) {
    let p = app.palette();
    let content_rect = egui::Rect::from_min_max(
        pos2(screen.left(), screen.top() + 48.0),
        pos2(screen.right(), screen.bottom() - 28.0),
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
    let inner_w = SIDEBAR_WIDTH - 20.0;
    let inner_h = (content_rect.height() - 20.0).max(100.0);
    let drawer_resp = Area::new(Id::unique("sidebar_overlay_drawer"))
        .order(Order::Foreground)
        .fixed_pos(content_rect.min)
        .constrain_to(content_rect)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(p.bg_panel)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.allocate_ui(vec2(inner_w, inner_h), |ui| {
                        ui.set_min_size(vec2(inner_w, inner_h));
                        ui.set_max_size(vec2(inner_w, inner_h));
                        render_sidebar_contents(app, ui, true);
                    });
                });
        });

    let r = drawer_resp.response.rect;
    ctx.layer_painter(drawer_resp.response.layer_id).line_segment(
        [pos2(r.right() - 0.5, r.top()), pos2(r.right() - 0.5, r.bottom())],
        Stroke::new(1.0, p.border),
    );
}

fn render_sidebar_contents(app: &mut WinDmApp, ui: &mut Ui, close_on_pick: bool) {
    let p = app.palette();
    let dl_count = app
        .tasks
        .iter()
        .filter(|t| t.status.is_downloading_view())
        .count();
    let done_count = app
        .tasks
        .iter()
        .filter(|t| t.status == TaskStatus::Completed)
        .count();

    ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
        ui.add_space(2.0);
        ui.label(
            RichText::new(t!("sidebar_task_views").as_ref())
                .size(10.5)
                .strong()
                .color(p.text_muted),
        );
        ui.add_space(4.0);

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

        // Push bottom section to bottom
        let remain = (ui.available_height() - 68.0).max(8.0);
        ui.add_space(remain);

        // Full-width closed divider line above 全局设置 (spans full sidebar width edge-to-edge)
        let (sep_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().line_segment(
            [pos2(sep_r.left() - 10.0, sep_r.center().y), pos2(sep_r.right() + 10.0, sep_r.center().y)],
            Stroke::new(1.0, p.border),
        );
        ui.add_space(6.0);

        if nav_item(
            ui,
            app,
            Icon::Settings,
            &t!("sidebar_settings"),
            None,
            app.current_view == NavView::Settings,
        ) {
            app.current_view = NavView::Settings;
            if close_on_pick {
                app.mobile_sidebar_open = false;
            }
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{}:\\ {}", app.default_dir_disk.drive_label, t!("sidebar_free_space")))
                    .monospace()
                    .size(10.5)
                    .color(p.text_muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(&app.default_dir_disk.formatted_free)
                        .monospace()
                        .size(10.5)
                        .color(p.text_secondary),
                );
            });
        });
    });
}

fn nav_item(
    ui: &mut Ui,
    app: &WinDmApp,
    icon: Icon,
    label: &str,
    count: Option<usize>,
    active: bool,
) -> bool {
    let p = app.palette();
    let desired = vec2(ui.available_width(), 32.0);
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
        let icon_rect = egui::Rect::from_center_size(
            pos2(rect.left() + 18.0, rect.center().y),
            vec2(14.0, 14.0),
        );
        paint_icon(ui.painter(), icon_rect, icon, fg);

        ui.painter().text(
            pos2(rect.left() + 32.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.5),
            if active { p.sky } else { p.text_primary },
        );

        if let Some(n) = count {
            let badge_text = n.to_string();
            let badge_rect = egui::Rect::from_center_size(
                pos2(rect.right() - 20.0, rect.center().y),
                vec2(26.0, 18.0),
            );
            ui.painter().rect_filled(
                badge_rect,
                CornerRadius::same(6),
                if active { p.alpha(p.sky_btn, 48) } else { p.bg_elevated },
            );
            ui.painter().text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                badge_text,
                egui::FontId::monospace(10.5),
                if active { p.sky } else { p.text_secondary },
            );
        } else {
            let chev_rect = egui::Rect::from_center_size(
                pos2(rect.right() - 14.0, rect.center().y),
                vec2(12.0, 12.0),
            );
            paint_icon(ui.painter(), chev_rect, Icon::ChevronRight, p.text_muted);
        }
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
