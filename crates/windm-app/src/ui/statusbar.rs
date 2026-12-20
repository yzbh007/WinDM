use egui::{CornerRadius, Frame, Margin, RichText, Sense, vec2};
use rust_i18n::t;

use crate::app::WinDmApp;
use crate::theme::{font_size, layout, px, px_i8};

pub fn show(app: &WinDmApp, ui: &mut egui::Ui) {
    let p = app.palette();
    let sample = app.telemetry.current();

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
                        &format!(
                            "{} ↓ {}",
                            t!("status_limit_prefix"),
                            format_limit_kb(app.settings.down_limit_kb)
                        ),
                        p.amber,
                    );
                }
                if app.settings.up_limit_on {
                    render_limit_badge(
                        ui,
                        &p,
                        &format!(
                            "{} ↑ {}",
                            t!("status_limit_prefix"),
                            format_limit_kb(app.settings.up_limit_kb)
                        ),
                        p.violet,
                    );
                }
            });
        });

    let r = panel_resp.response.rect;
    crate::theme::paint_h_divider(ui.painter(), r.left(), r.right(), r.top(), p.border);
}

fn format_limit_kb(kb: u32) -> String {
    if kb < 1024 {
        format!("{kb} KB/s")
    } else if kb.is_multiple_of(1024) {
        format!("{} MB/s", kb / 1024)
    } else {
        format!("{:.1} MB/s", f64::from(kb) / 1024.0)
    }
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
