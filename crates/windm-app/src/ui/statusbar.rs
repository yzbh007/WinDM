use egui::{CornerRadius, Frame, Margin, RichText, Sense, Stroke, vec2};
use rust_i18n::t;
use windm_core::format_speed_mbps;

use crate::app::WinDmApp;
use crate::theme::{font_size, layout, px, px_i8};

pub fn show(app: &WinDmApp, ui: &mut egui::Ui) {
    let p = app.palette();
    let sample = app.telemetry.current();
    let total_down = app.total_down_speed();
    let total_up = app.total_up_speed();

    let panel_resp = egui::Panel::bottom("statusbar")
        .exact_size(layout::statusbar_height())
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(p.bg_panel)
                .inner_margin(Margin::symmetric(px_i8(14), 0)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                // Green/amber status dot + render backend
                let (dot_rect, _) = ui.allocate_exact_size(vec2(px(8.0), px(8.0)), Sense::hover());
                let dot_color = if app.backend_info.is_gpu { p.emerald } else { p.amber };
                ui.painter().circle_filled(dot_rect.center(), px(3.2), dot_color);

                ui.label(
                    RichText::new(format!("{}: ", t!("status_render")))
                        .monospace()
                        .size(font_size::small())
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(&app.backend_info.short_label)
                        .monospace()
                        .size(font_size::small())
                        .color(p.text_primary),
                );

                ui.add_space(px(12.0));
                ui.label(
                    RichText::new(format!("{}: ", t!("status_mem")))
                        .monospace()
                        .size(font_size::small())
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(format!("{:.1} MB", sample.memory_mb))
                        .monospace()
                        .size(font_size::small())
                        .color(p.text_primary),
                );

                ui.add_space(px(12.0));
                ui.label(
                    RichText::new(format!("{}: ", t!("status_cpu")))
                        .monospace()
                        .size(font_size::small())
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(format!("{:.1}%", sample.cpu_percent))
                        .monospace()
                        .size(font_size::small())
                        .color(p.text_primary),
                );

                ui.add_space(px(12.0));
                ui.label(
                    RichText::new(format!("{}: ", t!("status_dht")))
                        .monospace()
                        .size(font_size::small())
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(app.dht_nodes.to_string())
                        .monospace()
                        .size(font_size::small())
                        .color(p.text_primary),
                );

                if app.settings.down_limit_on {
                    render_limit_badge(
                        ui,
                        &p,
                        &format!("{} ↓ {} MB/s", t!("status_limit_prefix"), app.settings.down_limit_mb),
                        p.amber,
                    );
                }
                if app.settings.up_limit_on {
                    render_limit_badge(
                        ui,
                        &p,
                        &format!("{} ↑ {} MB/s", t!("status_limit_prefix"), app.settings.up_limit_mb),
                        p.violet,
                    );
                }

                // Right side global down/up speeds
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("↑ {}", format_speed_mbps(total_up)))
                            .monospace()
                            .strong()
                            .size(font_size::small())
                            .color(p.violet),
                    );
                    ui.add_space(px(14.0));
                    ui.label(
                        RichText::new(format!("↓ {}", format_speed_mbps(total_down)))
                            .monospace()
                            .strong()
                            .size(font_size::small())
                            .color(p.sky),
                    );
                });
            });
        });

    let r = panel_resp.response.rect;
    ui.painter().line_segment(
        [egui::pos2(r.left(), r.top() + 0.5), egui::pos2(r.right(), r.top() + 0.5)],
        Stroke::new(1.0, p.border),
    );
}

fn render_limit_badge(ui: &mut egui::Ui, p: &crate::theme::Palette, text: &str, color: egui::Color32) {
    ui.add_space(px(8.0));
    Frame::NONE
        .fill(p.alpha(color, 40))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(px_i8(7), px_i8(2)))
        .show(ui, |ui| {
            ui.label(RichText::new(text).monospace().size(font_size::badge()).color(color));
        });
}
