use std::time::Instant;

use egui::{Align2, Area, Color32, CornerRadius, Frame, Id, Margin, Order, RichText, Sense, vec2};

use crate::app::WinDmApp;

pub fn show(app: &WinDmApp, ctx: &egui::Context) {
    if app.toasts.is_empty() {
        return;
    }

    let p = app.palette();
    let now = Instant::now();

    Area::new(Id::unique("toast_overlay"))
        .order(Order::Tooltip)
        .anchor(Align2::RIGHT_BOTTOM, vec2(-16.0, -38.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Max), |ui| {
                for toast in app.toasts.items().iter().rev() {
                    let opacity = toast.opacity(now);
                    if opacity <= 0.01 {
                        continue;
                    }
                    let a = (opacity * 245.0) as u8;
                    let bg = if p.is_dark {
                        Color32::from_rgba_unmultiplied(0xf1, 0xf5, 0xf9, a)
                    } else {
                        Color32::from_rgba_unmultiplied(0x0f, 0x17, 0x2a, a)
                    };
                    let fg = if p.is_dark {
                        Color32::from_rgba_unmultiplied(0x0f, 0x17, 0x2a, a)
                    } else {
                        Color32::from_rgba_unmultiplied(0xf8, 0xfa, 0xfc, a)
                    };

                    Frame::NONE
                        .fill(bg)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (dot, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                                ui.painter().circle_filled(dot.center(), 3.0, p.sky_btn_hover);
                                ui.label(RichText::new(&toast.message).size(11.5).strong().color(fg));
                            });
                        });
                    ui.add_space(4.0);
                }
            });
        });
}
