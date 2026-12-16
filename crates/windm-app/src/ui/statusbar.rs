use egui::{CornerRadius, Frame, Margin, RichText, Sense, Stroke, vec2};
use rust_i18n::t;
use windm_core::format_speed_mbps;

use crate::app::WinDmApp;

pub fn show(app: &WinDmApp, ui: &mut egui::Ui) {
    let p = app.palette();
    let sample = app.telemetry.current();
    let total_down = app.total_down_speed();
    let total_up = app.total_up_speed();

    let panel_resp = egui::Panel::bottom("statusbar")
        .exact_size(28.0)
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(p.bg_panel)
                .inner_margin(Margin::symmetric(12, 0)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                // Green/amber status dot + render backend
                let (dot_rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                let dot_color = if app.backend_info.is_gpu { p.emerald } else { p.amber };
                ui.painter().circle_filled(dot_rect.center(), 3.2, dot_color);

                ui.label(
                    RichText::new(format!("{}: ", t!("status_render")))
                        .monospace()
                        .size(11.0)
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(&app.backend_info.short_label)
                        .monospace()
                        .size(11.0)
                        .color(p.text_primary),
                );

                ui.add_space(10.0);
                ui.label(
                    RichText::new(format!("{}: ", t!("status_mem")))
                        .monospace()
                        .size(11.0)
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(format!("{:.1} MB", sample.memory_mb))
                        .monospace()
                        .size(11.0)
                        .color(p.text_primary),
                );

                ui.add_space(10.0);
                ui.label(
                    RichText::new(format!("{}: ", t!("status_cpu")))
                        .monospace()
                        .size(11.0)
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(format!("{:.1}%", sample.cpu_percent))
                        .monospace()
                        .size(11.0)
                        .color(p.text_primary),
                );

                ui.add_space(10.0);
                ui.label(
                    RichText::new(format!("{}: ", t!("status_dht")))
                        .monospace()
                        .size(11.0)
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(app.dht_nodes.to_string())
                        .monospace()
                        .size(11.0)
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
                            .size(11.0)
                            .color(p.violet),
                    );
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(format!("↓ {}", format_speed_mbps(total_down)))
                            .monospace()
                            .strong()
                            .size(11.0)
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
    ui.add_space(8.0);
    Frame::NONE
        .fill(p.alpha(color, 40))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).monospace().size(10.5).color(color));
        });
}
