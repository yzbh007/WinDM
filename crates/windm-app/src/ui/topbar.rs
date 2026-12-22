use egui::{Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, TextEdit, vec2};
use rust_i18n::t;
use windm_core::NavView;

use crate::app::WinDmApp;
use crate::icons::{Icon, icon_button, paint_brand_icon, paint_icon};
use crate::theme::{font_size, layout, px, px_i8};

pub fn show(app: &mut WinDmApp, ui: &mut egui::Ui, is_narrow: bool) {
    let ctx = ui.ctx().clone();
    let p = app.palette();

    let panel_resp = egui::Panel::top("topbar")
        .exact_size(layout::topbar_height())
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(p.bg_panel)
                .inner_margin(Margin::symmetric(px_i8(14), 0)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                // Narrow-window overlay sidebar button
                if is_narrow
                    && icon_button(
                        ui,
                        Icon::PanelLeft,
                        vec2(px(30.0), px(30.0)),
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

                // Brand icon + WinDM + clickable dynamic version / update pill badge
                let (logo_rect, _) = ui.allocate_exact_size(vec2(px(28.0), px(28.0)), Sense::hover());
                paint_brand_icon(ui, logo_rect);

                ui.label(
                    RichText::new("WinDM")
                        .strong()
                        .size(font_size::subheading())
                        .color(p.text_primary),
                );
                let (badge_text, accent) = match &app.updater.state {
                    crate::updater::UpdateState::Available(info) => (format!("↑ v{}", info.version), p.amber),
                    crate::updater::UpdateState::ReadyToApply { info, .. } => (format!("↻ v{}", info.version), p.sky),
                    _ => (format!("v{}", crate::updater::CURRENT_VERSION), p.emerald),
                };
                {
                    let ver_font = egui::FontId::monospace(font_size::badge());
                    let ver_galley = ui.painter().layout_no_wrap(badge_text, ver_font, accent);
                    let badge_sz = vec2(ver_galley.size().x + px(12.0), ver_galley.size().y + px(4.0));
                    let (badge_rect, badge_resp) = ui.allocate_exact_size(badge_sz, Sense::click());
                    if ui.is_rect_visible(badge_rect) {
                        let fill_alpha = if badge_resp.hovered() { 52 } else { 32 };
                        ui.painter()
                            .rect_filled(badge_rect, CornerRadius::same(5), p.alpha(accent, fill_alpha));
                        ui.painter().rect_stroke(
                            badge_rect,
                            CornerRadius::same(5),
                            Stroke::new(1.0, p.alpha(accent, 110)),
                            egui::StrokeKind::Inside,
                        );
                        let text_pos = if ver_galley.mesh_bounds.is_finite() {
                            badge_rect.center() - ver_galley.mesh_bounds.center().to_vec2()
                        } else {
                            egui::pos2(
                                badge_rect.center().x - ver_galley.size().x * 0.5,
                                badge_rect.center().y - ver_galley.size().y * 0.5,
                            )
                        };
                        ui.painter().galley(text_pos, ver_galley, accent);
                    }
                    if badge_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(rust_i18n::t!("update_card_title").as_ref())
                        .clicked()
                    {
                        if app.current_view != NavView::Settings {
                            app.previous_list_view = app.current_view;
                        }
                        app.current_view = NavView::Settings;
                        app.pending_scroll_to_updates = true;
                        app.mobile_sidebar_open = false;
                    }
                }

                ui.add_space(px(5.0));
                let sep_rect = ui.allocate_exact_size(vec2(1.0, px(18.0)), Sense::hover()).0;
                ui.painter().rect_filled(sep_rect, 0.0, p.border);
                ui.add_space(px(5.0));

                // Primary "+ 新建下载" button with crisp vector Plus icon
                let action_h = px(30.0);
                let label_text = t!("topbar_new_download");
                let font = egui::FontId::proportional(font_size::button());
                let galley = ui
                    .painter()
                    .layout_no_wrap(label_text.into_owned(), font, Color32::WHITE);
                let btn_sz = vec2(px(14.0) + px(7.0) + galley.size().x + px(24.0), action_h);
                let (btn_rect, btn_resp) = ui.allocate_exact_size(btn_sz, Sense::click());
                if ui.is_rect_visible(btn_rect) {
                    let fill = if btn_resp.hovered() { p.sky_btn_hover } else { p.sky_btn };
                    ui.painter().rect_filled(btn_rect, CornerRadius::same(8), fill);
                    let plus_rect = egui::Rect::from_center_size(
                        egui::pos2(btn_rect.left() + px(16.0), btn_rect.center().y),
                        vec2(px(13.0), px(13.0)),
                    );
                    paint_icon(ui.painter(), plus_rect, Icon::Plus, Color32::WHITE);
                    ui.painter().galley(
                        egui::pos2(btn_rect.left() + px(28.0), btn_rect.center().y - galley.size().y * 0.5),
                        galley,
                        Color32::WHITE,
                    );
                }
                if btn_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    app.open_new_task_modal();
                }

                // Right-aligned theme toggle, inspector toggle & search box
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let theme_icon = if p.is_dark { Icon::Sun } else { Icon::Moon };
                    if icon_button(
                        ui,
                        theme_icon,
                        vec2(action_h, action_h),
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

                    ui.add_space(px(4.0));

                    let in_settings = app.current_view == NavView::Settings;
                    let insp_active = app.inspector_open && !in_settings;
                    let insp_fg = if in_settings {
                        p.alpha(p.text_muted, 90)
                    } else if insp_active {
                        p.sky
                    } else {
                        p.text_secondary
                    };
                    let insp_hover_fg = if in_settings { insp_fg } else { p.text_primary };
                    let insp_bg = if insp_active {
                        p.alpha(p.sky_btn, 36)
                    } else {
                        Color32::TRANSPARENT
                    };
                    let insp_hover_bg = if in_settings {
                        Color32::TRANSPARENT
                    } else if insp_active {
                        p.alpha(p.sky_btn, 52)
                    } else {
                        p.bg_elevated
                    };
                    if icon_button(
                        ui,
                        Icon::PanelBottom,
                        vec2(action_h, action_h),
                        insp_fg,
                        insp_hover_fg,
                        insp_bg,
                        insp_hover_bg,
                        &t!("action_inspector"),
                    )
                    .clicked()
                        && !in_settings
                    {
                        app.inspector_open = !app.inspector_open;
                    }

                    ui.add_space(px(6.0));

                    // Search box: exact same height as "+ 新建下载" button, centered icon & singleline input
                    let search_w = px(248.0);
                    let (box_rect, _) = ui.allocate_exact_size(vec2(search_w, action_h), Sense::hover());
                    if ui.is_rect_visible(box_rect) {
                        ui.painter().rect(
                            box_rect,
                            CornerRadius::same(8),
                            p.bg_card,
                            Stroke::new(1.0, p.border),
                            egui::StrokeKind::Inside,
                        );
                        let icon_rect = egui::Rect::from_center_size(
                            egui::pos2(box_rect.left() + px(15.0), box_rect.center().y),
                            vec2(px(14.0), px(14.0)),
                        );
                        paint_icon(ui.painter(), icon_rect, Icon::Search, p.text_muted);
                    }
                    let text_h = ui.text_style_height(&egui::TextStyle::Button);
                    let edit_rect = egui::Rect::from_center_size(
                        egui::pos2(
                            (box_rect.left() + px(28.0) + box_rect.right() - px(8.0)) * 0.5,
                            box_rect.center().y,
                        ),
                        vec2((box_rect.width() - px(36.0)).max(20.0), text_h),
                    );
                    let mut child_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(edit_rect)
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    child_ui.spacing_mut().interact_size.y = 0.0;
                    child_ui.add(
                        TextEdit::singleline(&mut app.search_query)
                            .desired_width(edit_rect.width())
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .font(egui::TextStyle::Button)
                            .align(egui::Align2::LEFT_CENTER)
                            .hint_text(t!("topbar_search_placeholder").as_ref()),
                    );
                });
            });
        });

    let r = panel_resp.response.rect;
    crate::theme::paint_h_divider(ui.painter(), r.left(), r.right(), r.top(), p.border);
    crate::theme::paint_h_divider(ui.painter(), r.left(), r.right(), r.bottom() - 1.0, p.border);
}
