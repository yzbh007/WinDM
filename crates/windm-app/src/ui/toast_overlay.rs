use std::time::Instant;

use egui::{Align2, Area, Color32, CornerRadius, Frame, Id, Margin, Order, RichText, Sense, vec2};

use crate::app::WinDmApp;
use crate::theme::{font_size, layout, px, px_i8};

pub fn show(app: &WinDmApp, ctx: &egui::Context) {
    if app.toasts.is_empty() {
        return;
    }

    let p = app.palette();
    let now = Instant::now();

    Area::new(Id::unique("toast_overlay"))
        .order(Order::Tooltip)
        .anchor(
            Align2::RIGHT_BOTTOM,
            vec2(-px(16.0), -(layout::statusbar_height() + px(10.0))),
        )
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
                        .inner_margin(Margin::symmetric(px_i8(14), px_i8(9)))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (dot, _) = ui.allocate_exact_size(vec2(px(6.5), px(6.5)), Sense::hover());
                                ui.painter().circle_filled(dot.center(), px(3.2), p.sky_btn_hover);
                                ui.label(
                                    RichText::new(&toast.message)
                                        .size(font_size::button())
                                        .strong()
                                        .color(fg),
                                );
                            });
                        });
                    ui.add_space(px(5.0));
                }
            });
        });
}
