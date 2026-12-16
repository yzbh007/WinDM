use egui::{Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, TextEdit, vec2};
use rust_i18n::t;

use crate::app::WinDmApp;
use crate::icons::{Icon, icon_button, paint_icon};

pub fn show(app: &mut WinDmApp, ui: &mut egui::Ui, is_narrow: bool) {
    let ctx = ui.ctx().clone();
    let p = app.palette();

    let panel_resp = egui::Panel::top("topbar")
        .exact_size(48.0)
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(p.bg_panel)
                .inner_margin(Margin::symmetric(12, 0)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                // Narrow-window overlay sidebar button
                if is_narrow
                    && icon_button(
                        ui,
                        Icon::PanelLeft,
                        vec2(28.0, 28.0),
                        p.text_secondary,
                        p.text_primary,
                        Color32::TRANSPARENT,
                        p.bg_elevated,
                        &t!("topbar_toggle_sidebar"),
                    )
                    .clicked()
                {
                    app.mobile_sidebar_open = !app.mobile_sidebar_open;
                }

                // Brand icon + WinDM + v0.1 badge
                let (logo_rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                ui.painter()
                    .rect_filled(logo_rect, CornerRadius::same(8), p.sky_btn);
                paint_icon(
                    ui.painter(),
                    egui::Rect::from_center_size(logo_rect.center(), vec2(15.0, 15.0)),
                    Icon::Zap,
                    Color32::WHITE,
                );

                ui.label(RichText::new("WinDM").strong().size(14.0).color(p.text_primary));
                ui.allocate_ui_with_layout(
                    vec2(34.0, 20.0),
                    egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                    |ui| {
                        Frame::NONE
                            .fill(p.bg_elevated)
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(5, 2))
                            .show(ui, |ui| {
                                ui.label(RichText::new("v0.1").monospace().size(10.0).color(p.text_secondary));
                            });
                    },
                );

                ui.add_space(4.0);
                let sep_rect = ui.allocate_exact_size(vec2(1.0, 18.0), Sense::hover()).0;
                ui.painter().rect_filled(sep_rect, 0.0, p.border);
                ui.add_space(4.0);

                // Primary "+ 新建下载" button with crisp vector Plus icon
                let label_text = t!("topbar_new_download");
                let font = egui::FontId::proportional(12.0);
                let galley = ui
                    .painter()
                    .layout_no_wrap(label_text.into_owned(), font, Color32::WHITE);
                let btn_sz = vec2(14.0 + 6.0 + galley.size().x + 22.0, 28.0);
                let (btn_rect, btn_resp) = ui.allocate_exact_size(btn_sz, Sense::click());
                if ui.is_rect_visible(btn_rect) {
                    let fill = if btn_resp.hovered() {
                        p.sky_btn_hover
                    } else {
                        p.sky_btn
                    };
                    ui.painter().rect_filled(btn_rect, CornerRadius::same(8), fill);
                    let plus_rect = egui::Rect::from_center_size(
                        egui::pos2(btn_rect.left() + 16.0, btn_rect.center().y),
                        vec2(12.0, 12.0),
                    );
                    paint_icon(ui.painter(), plus_rect, Icon::Plus, Color32::WHITE);
                    ui.painter().galley(
                        egui::pos2(btn_rect.left() + 27.0, btn_rect.center().y - galley.size().y * 0.5),
                        galley,
                        Color32::WHITE,
                    );
                }
                if btn_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    app.open_new_task_modal();
                }

                // Right-aligned search box & theme toggle
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let theme_icon = if p.is_dark { Icon::Sun } else { Icon::Moon };
                    if icon_button(
                        ui,
                        theme_icon,
                        vec2(28.0, 28.0),
                        p.text_secondary,
                        p.text_primary,
                        Color32::TRANSPARENT,
                        p.bg_elevated,
                        &t!("topbar_toggle_theme"),
                    )
                    .clicked()
                    {
                        app.request_theme_toggle(&ctx);
                    }

                    ui.add_space(4.0);

                    ui.allocate_ui_with_layout(
                        vec2(236.0, 28.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            Frame::NONE
                                .fill(p.bg_card)
                                .stroke(Stroke::new(1.0, p.border))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.set_width(220.0);
                                    ui.horizontal_centered(|ui| {
                                        let (icon_r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                        paint_icon(ui.painter(), icon_r, Icon::Search, p.text_muted);
                                        ui.add(
                                            TextEdit::singleline(&mut app.search_query)
                                                .desired_width(194.0)
                                                .frame(Frame::NONE)
                                                .font(egui::TextStyle::Body)
                                                .hint_text(t!("topbar_search_placeholder").as_ref()),
                                        );
                                    });
                                });
                        },
                    );
                });
            });
        });

    let r = panel_resp.response.rect;
    ui.painter().line_segment(
        [egui::pos2(r.left(), r.bottom() - 0.5), egui::pos2(r.right(), r.bottom() - 0.5)],
        Stroke::new(1.0, p.border),
    );
}
