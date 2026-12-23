use egui::{Color32, CornerRadius, Frame, Margin, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use rust_i18n::t;
use windm_core::{
    BucketState, CompletedProtoFilter, DownloadingStatusFilter, NavView, Protocol, Task, TaskStatus, format_eta,
    format_size_mb, format_speed_mbps, reorder_task,
};
use windm_platform::{open_in_explorer, save_file_as};

use crate::app::{DeleteConfirmState, WinDmApp};
use crate::i18n::localize_error_message;
use crate::icons::{Icon, icon_button, paint_icon};
use crate::theme::{font_size, layout, px, px_i8};
use crate::ui::inspector;

enum RowAction {
    Select(String),
    SelectAndOpenInspector(String),
    Prioritize(String),
    Pause(String),
    Resume(String),
    RemoveIncomplete(String),
    ToggleSeed(String),
    OpenFolder(String),
    SaveAs(String),
    DeleteCompleted(String),
}

pub fn show(app: &mut WinDmApp, ui: &mut Ui) {
    let p = app.palette();
    ui.spacing_mut().item_spacing.y = 0.0;

    // 1. Subheader bar (single crisp 1px bottom border, no 4-sided box stroke)
    let sub_bg = if p.is_dark {
        Color32::from_rgb(0x0d, 0x11, 0x18)
    } else {
        Color32::from_rgb(0xf8, 0xfa, 0xfc)
    };
    let sub_resp = Frame::NONE
        .fill(sub_bg)
        .inner_margin(Margin::symmetric(px_i8(16), px_i8(8)))
        .show(ui, |ui| {
            render_adaptive_subheader(app, ui);
        });
    let sr = sub_resp.response.rect;
    crate::theme::paint_h_divider(ui.painter(), sr.left(), sr.right(), sr.bottom() - 1.0, p.border);

    // 2. Reserve bottom area for inspector if open
    let inspector_h = if app.inspector_open {
        layout::inspector_height()
    } else {
        0.0
    };
    let list_h = (ui.available_height() - inspector_h).max(px(120.0));

    // 3. Scrollable Task List
    ui.allocate_ui(vec2(ui.available_width(), list_h), |ui| {
        Frame::NONE
            .inner_margin(Margin::symmetric(px_i8(12), px_i8(8)))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("task_list_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        render_task_rows(app, ui);
                    });
            });
    });

    // 4. Bottom Task Inspector Drawer
    if app.inspector_open {
        inspector::show(app, ui);
    }
}

#[derive(Debug, Clone, Copy)]
enum SubheaderLayout {
    SingleRowFull,
    SingleRowIcons,
    TwoRows { icons_only: bool },
}

fn measure_title_width(ui: &Ui, title: &str) -> f32 {
    let font = egui::FontId::proportional(font_size::subheading());
    ui.painter()
        .layout_no_wrap(title.to_string(), font, Color32::WHITE)
        .size()
        .x
        + px(4.0)
}

fn measure_filter_pill_width(ui: &Ui, label: &str, count: usize) -> f32 {
    let font = egui::FontId::proportional(font_size::small());
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &format!("{label}  "),
        0.0,
        egui::TextFormat::simple(font.clone(), Color32::WHITE),
    );
    job.append(&count.to_string(), 0.0, egui::TextFormat::simple(font, Color32::WHITE));
    ui.painter().layout_job(job).size().x + px(18.0)
}

fn measure_icon_text_btn_width(ui: &Ui, label: &str) -> f32 {
    let font = egui::FontId::proportional(font_size::small());
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, Color32::WHITE);
    px(13.0) + px(6.0) + galley.size().x + px(16.0)
}

#[inline]
fn icon_only_btn_width() -> f32 {
    px(28.0)
}

fn sum_row_widths(widths: &[f32], spacing: f32) -> f32 {
    if widths.is_empty() {
        return 0.0;
    }
    widths.iter().sum::<f32>() + spacing * (widths.len().saturating_sub(1) as f32)
}

fn compute_subheader_layout(app: &WinDmApp, ui: &Ui) -> SubheaderLayout {
    let avail_w = ui.available_width();
    let spacing = ui.spacing().item_spacing.x;
    let min_gap = px(12.0);

    let (title_w, pills_w, right_full_w, right_icon_w) = if app.current_view == NavView::Downloading {
        let all = app.tasks.iter().filter(|t| t.status.is_downloading_view()).count();
        let active = app.tasks.iter().filter(|t| t.status == TaskStatus::Active).count();
        let queued = app.tasks.iter().filter(|t| t.status == TaskStatus::Queued).count();
        let paused = app.tasks.iter().filter(|t| t.status == TaskStatus::Paused).count();
        let failed = app.tasks.iter().filter(|t| t.status == TaskStatus::Failed).count();

        let title_w = measure_title_width(ui, t!("sidebar_downloading").as_ref());
        let pill_ws = [
            measure_filter_pill_width(ui, t!("filter_all").as_ref(), all),
            measure_filter_pill_width(ui, t!("filter_active").as_ref(), active),
            measure_filter_pill_width(ui, t!("filter_queued").as_ref(), queued),
            measure_filter_pill_width(ui, t!("filter_paused").as_ref(), paused),
            measure_filter_pill_width(ui, t!("filter_failed").as_ref(), failed),
        ];
        let btn_ws = [
            measure_icon_text_btn_width(ui, t!("action_clear_downloading").as_ref()),
            measure_icon_text_btn_width(ui, t!("action_retry_all").as_ref()),
            measure_icon_text_btn_width(ui, t!("action_resume_all").as_ref()),
            measure_icon_text_btn_width(ui, t!("action_pause_all").as_ref()),
        ];
        let icon_ws = [icon_only_btn_width(); 4];
        (
            title_w,
            sum_row_widths(&pill_ws, spacing),
            sum_row_widths(&btn_ws, spacing),
            sum_row_widths(&icon_ws, spacing),
        )
    } else {
        let done: Vec<&Task> = app.tasks.iter().filter(|t| t.status == TaskStatus::Completed).collect();
        let all = done.len();
        let http = done.iter().filter(|t| t.proto == Protocol::Http).count();
        let ftp = done.iter().filter(|t| t.proto == Protocol::Ftp).count();
        let bt = done.iter().filter(|t| t.proto == Protocol::Bt).count();
        let magnet = done.iter().filter(|t| t.proto == Protocol::Magnet).count();

        let title_w = measure_title_width(ui, t!("sidebar_completed").as_ref());
        let pill_ws = [
            measure_filter_pill_width(ui, t!("filter_all").as_ref(), all),
            measure_filter_pill_width(ui, t!("proto_http").as_ref(), http),
            measure_filter_pill_width(ui, t!("proto_ftp").as_ref(), ftp),
            measure_filter_pill_width(ui, t!("proto_bt").as_ref(), bt),
            measure_filter_pill_width(ui, t!("proto_magnet").as_ref(), magnet),
        ];
        let btn_ws = [
            measure_icon_text_btn_width(ui, t!("action_clear_completed").as_ref()),
            measure_icon_text_btn_width(ui, t!("action_refresh").as_ref()),
        ];
        let icon_ws = [icon_only_btn_width(); 2];
        (
            title_w,
            sum_row_widths(&pill_ws, spacing),
            sum_row_widths(&btn_ws, spacing),
            sum_row_widths(&icon_ws, spacing),
        )
    };

    // Title + add_space(6) + item_spacing + pills
    let left_single_row_w = title_w + px(6.0) + spacing + pills_w;
    if left_single_row_w + min_gap + right_full_w <= avail_w {
        SubheaderLayout::SingleRowFull
    } else if left_single_row_w + min_gap + right_icon_w <= avail_w {
        SubheaderLayout::SingleRowIcons
    } else {
        SubheaderLayout::TwoRows {
            icons_only: title_w + min_gap + right_full_w > avail_w,
        }
    }
}

fn render_adaptive_subheader(app: &mut WinDmApp, ui: &mut Ui) {
    let mode = compute_subheader_layout(app, ui);
    let avail_w = ui.available_width();

    match mode {
        SubheaderLayout::SingleRowFull | SubheaderLayout::SingleRowIcons => {
            let icon_only = matches!(mode, SubheaderLayout::SingleRowIcons);
            ui.allocate_ui_with_layout(
                vec2(avail_w, px(28.0)),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    render_subheader_title(app, ui);
                    ui.add_space(px(6.0));
                    if app.current_view == NavView::Downloading {
                        render_downloading_pills(app, ui);
                    } else {
                        render_completed_pills(app, ui);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if app.current_view == NavView::Downloading {
                            render_downloading_batch_buttons(app, ui, icon_only);
                        } else {
                            render_completed_batch_buttons(app, ui, icon_only);
                        }
                    });
                },
            );
        }
        SubheaderLayout::TwoRows { icons_only } => {
            ui.vertical(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(avail_w, px(28.0)),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        render_subheader_title(app, ui);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if app.current_view == NavView::Downloading {
                                render_downloading_batch_buttons(app, ui, icons_only);
                            } else {
                                render_completed_batch_buttons(app, ui, icons_only);
                            }
                        });
                    },
                );
                ui.add_space(px(6.0));
                ui.horizontal_wrapped(|ui| {
                    if app.current_view == NavView::Downloading {
                        render_downloading_pills(app, ui);
                    } else {
                        render_completed_pills(app, ui);
                    }
                });
            });
        }
    }
}

fn render_subheader_title(app: &WinDmApp, ui: &mut Ui) {
    let p = app.palette();
    let title = if app.current_view == NavView::Downloading {
        t!("sidebar_downloading")
    } else {
        t!("sidebar_completed")
    };
    ui.label(
        RichText::new(title.as_ref())
            .strong()
            .size(font_size::subheading())
            .color(p.text_primary),
    );
}

fn render_downloading_pills(app: &mut WinDmApp, ui: &mut Ui) {
    let p = app.palette();
    let all = app.tasks.iter().filter(|t| t.status.is_downloading_view()).count();
    let active = app.tasks.iter().filter(|t| t.status == TaskStatus::Active).count();
    let queued = app.tasks.iter().filter(|t| t.status == TaskStatus::Queued).count();
    let paused = app.tasks.iter().filter(|t| t.status == TaskStatus::Paused).count();
    let failed = app.tasks.iter().filter(|t| t.status == TaskStatus::Failed).count();

    let pills = [
        (DownloadingStatusFilter::All, t!("filter_all"), all, None),
        (DownloadingStatusFilter::Active, t!("filter_active"), active, None),
        (DownloadingStatusFilter::Queued, t!("filter_queued"), queued, None),
        (
            DownloadingStatusFilter::Paused,
            t!("filter_paused"),
            paused,
            Some(p.amber),
        ),
        (
            DownloadingStatusFilter::Failed,
            t!("filter_failed"),
            failed,
            Some(p.rose),
        ),
    ];

    for (key, label, count, count_color) in pills {
        if filter_pill(
            ui,
            app,
            label.as_ref(),
            count,
            app.sub_status_filter == key,
            count_color,
        ) {
            app.sub_status_filter = key;
        }
    }
}

fn render_completed_pills(app: &mut WinDmApp, ui: &mut Ui) {
    let done: Vec<&Task> = app.tasks.iter().filter(|t| t.status == TaskStatus::Completed).collect();
    let all = done.len();
    let http = done.iter().filter(|t| t.proto == Protocol::Http).count();
    let ftp = done.iter().filter(|t| t.proto == Protocol::Ftp).count();
    let bt = done.iter().filter(|t| t.proto == Protocol::Bt).count();
    let magnet = done.iter().filter(|t| t.proto == Protocol::Magnet).count();

    let pills = [
        (CompletedProtoFilter::All, t!("filter_all"), all),
        (CompletedProtoFilter::Http, t!("proto_http"), http),
        (CompletedProtoFilter::Ftp, t!("proto_ftp"), ftp),
        (CompletedProtoFilter::Bt, t!("proto_bt"), bt),
        (CompletedProtoFilter::Magnet, t!("proto_magnet"), magnet),
    ];

    for (key, label, count) in pills {
        if filter_pill(ui, app, label.as_ref(), count, app.completed_proto_filter == key, None) {
            app.completed_proto_filter = key;
        }
    }
}

fn filter_pill(
    ui: &mut Ui,
    app: &WinDmApp,
    label: &str,
    count: usize,
    active: bool,
    count_color: Option<Color32>,
) -> bool {
    let p = app.palette();
    let font = egui::FontId::proportional(font_size::small());
    let label_fg = if active { Color32::WHITE } else { p.text_secondary };
    let num_fg = if active {
        Color32::WHITE
    } else {
        count_color.unwrap_or(p.text_secondary)
    };
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &format!("{label}  "),
        0.0,
        egui::TextFormat::simple(font.clone(), label_fg),
    );
    job.append(&count.to_string(), 0.0, egui::TextFormat::simple(font, num_fg));
    let galley = ui.painter().layout_job(job);
    let desired = vec2(galley.size().x + px(18.0), px(25.0));
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let fill = if active {
            p.sky_btn
        } else if hovered {
            p.bg_elevated
        } else {
            p.bg_card
        };
        let stroke = if active {
            Stroke::new(1.0, p.sky_btn)
        } else if hovered {
            Stroke::new(1.0, p.alpha(p.sky, 140))
        } else {
            Stroke::new(1.0, p.border)
        };
        ui.painter()
            .rect(rect, CornerRadius::same(7), fill, stroke, egui::StrokeKind::Inside);
        ui.painter().galley(
            pos2(rect.left() + px(9.0), rect.center().y - galley.size().y * 0.5),
            galley,
            label_fg,
        );
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn render_downloading_batch_buttons(app: &mut WinDmApp, ui: &mut Ui, icon_only: bool) {
    let p = app.palette();

    if icon_text_btn(
        ui,
        Icon::Eraser,
        &t!("action_clear_downloading"),
        p.rose,
        Color32::TRANSPARENT,
        p.alpha(p.rose, 28),
        icon_only,
    ) {
        let filter = app.sub_status_filter;
        let count = app.tasks.iter().filter(|t| filter.matches(t.status)).count();
        if count == 0 {
            app.toasts.push(t!("toast_no_downloading").as_ref());
        } else {
            app.delete_modal = DeleteConfirmState::ClearDownloading { count, filter };
        }
    }

    if icon_text_btn(
        ui,
        Icon::Refresh,
        &t!("action_retry_all"),
        p.text_secondary,
        Color32::TRANSPARENT,
        p.bg_elevated,
        icon_only,
    ) {
        let mut n = 0usize;
        for task in &mut app.tasks {
            if task.status == TaskStatus::Failed {
                task.status = TaskStatus::Queued;
                task.error_msg.clear();
                n += 1;
            }
        }
        app.reconcile_queue();
        app.save_tasks();
        app.toasts.push(if n > 0 {
            format!("{} ({n})", t!("toast_retried_count"))
        } else {
            t!("toast_no_failed").into_owned()
        });
    }

    if icon_text_btn(
        ui,
        Icon::Play,
        &t!("action_resume_all"),
        p.text_secondary,
        Color32::TRANSPARENT,
        p.bg_elevated,
        icon_only,
    ) {
        let mut n = 0usize;
        for task in &mut app.tasks {
            if task.status == TaskStatus::Paused {
                task.status = TaskStatus::Queued;
                n += 1;
            }
        }
        app.reconcile_queue();
        app.save_tasks();
        app.toasts.push(if n > 0 {
            format!("{} ({n})", t!("toast_resumed_count"))
        } else {
            t!("toast_no_paused").into_owned()
        });
    }

    if icon_text_btn(
        ui,
        Icon::Pause,
        &t!("action_pause_all"),
        p.text_secondary,
        Color32::TRANSPARENT,
        p.bg_elevated,
        icon_only,
    ) {
        let mut n = 0usize;
        let mut to_pause = Vec::new();
        for task in &mut app.tasks {
            if matches!(task.status, TaskStatus::Active | TaskStatus::Queued) {
                if task.status == TaskStatus::Active {
                    to_pause.push(task.id.clone());
                }
                task.status = TaskStatus::Paused;
                task.down_speed = 0.0;
                task.connections.clear();
                n += 1;
            }
        }
        for id in to_pause {
            app.runtime.pause_task(&id);
        }
        app.save_tasks();
        app.toasts.push(if n > 0 {
            format!("{} ({n})", t!("toast_paused_count"))
        } else {
            t!("toast_no_active").into_owned()
        });
    }
}

fn render_completed_batch_buttons(app: &mut WinDmApp, ui: &mut Ui, icon_only: bool) {
    let p = app.palette();

    if icon_text_btn(
        ui,
        Icon::Eraser,
        &t!("action_clear_completed"),
        p.rose,
        Color32::TRANSPARENT,
        p.alpha(p.rose, 32),
        icon_only,
    ) {
        let filter = app.completed_proto_filter;
        let count = app
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Completed && filter.matches(t.proto))
            .count();
        if count == 0 {
            app.toasts.push(t!("toast_no_completed").as_ref());
        } else {
            app.delete_modal = DeleteConfirmState::ClearCompleted {
                count,
                filter,
                delete_local_files: app.settings.delete_local_file_default,
            };
        }
    }

    if icon_text_btn(
        ui,
        Icon::Refresh,
        &t!("action_refresh"),
        p.text_secondary,
        Color32::TRANSPARENT,
        p.bg_elevated,
        icon_only,
    ) {
        let missing = app.refresh_completed_files();
        app.toasts.push(format!("{} ({missing})", t!("toast_refreshed_files")));
    }
}

fn icon_text_btn(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    fg: Color32,
    bg_normal: Color32,
    bg_hover: Color32,
    icon_only: bool,
) -> bool {
    if icon_only {
        let desired = vec2(icon_only_btn_width(), px(26.0));
        let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
        if ui.is_rect_visible(rect) {
            let fill = if resp.hovered() { bg_hover } else { bg_normal };
            if fill != Color32::TRANSPARENT {
                ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
            }
            let icon_rect = egui::Rect::from_center_size(rect.center(), vec2(px(14.0), px(14.0)));
            paint_icon(ui.painter(), icon_rect, icon, fg);
        }
        return resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label)
            .clicked();
    }

    let font = egui::FontId::proportional(font_size::small());
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let desired = vec2(px(13.0) + px(6.0) + galley.size().x + px(16.0), px(26.0));
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if resp.hovered() { bg_hover } else { bg_normal };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
        }
        let icon_rect =
            egui::Rect::from_center_size(pos2(rect.left() + px(14.0), rect.center().y), vec2(px(13.0), px(13.0)));
        paint_icon(ui.painter(), icon_rect, icon, fg);
        ui.painter().galley(
            pos2(rect.left() + px(25.0), rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn render_task_rows(app: &mut WinDmApp, ui: &mut Ui) {
    let p = app.palette();
    let indices = app.filtered_task_indices();

    if indices.is_empty() {
        ui.add_space(px(56.0));
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(px(40.0), px(40.0)), Sense::hover());
            paint_icon(ui.painter(), r, Icon::Inbox, p.alpha(p.text_muted, 130));
            ui.add_space(px(8.0));
            ui.label(
                RichText::new(t!("task_empty").as_ref())
                    .size(font_size::body())
                    .color(p.text_muted),
            );
        });
        return;
    }

    let can_drag = app.current_view == NavView::Downloading;
    let pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
    let primary_released = ui.input(|i| i.pointer.primary_released() || !i.pointer.primary_down());

    if app.dragging_task_id.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }

    let effective_selected_id = app.selected_task().map(|t| t.id.clone());
    let mut pending_action: Option<RowAction> = None;
    let mut drop_target: Option<(String, bool)> = None;
    let mut dragged_label: Option<String> = None;

    ui.spacing_mut().item_spacing.y = px(5.0);

    for idx in indices {
        let task = &app.tasks[idx];
        let task_id = task.id.clone();
        let selected = effective_selected_id.as_deref() == Some(task_id.as_str());
        let is_dragged = app.dragging_task_id.as_deref() == Some(task_id.as_str());
        if is_dragged {
            dragged_label = Some(task.name.clone());
        }
        let is_missing = task.file_missing && task.status == TaskStatus::Completed;

        let card_fill = if selected { p.bg_card } else { p.bg_panel };
        let card_id = ui.scope_id().with(("task_row_body", &task_id));
        let prev_rect = ui.ctx().memory(|m| m.data.get_temp::<egui::Rect>(card_id));
        let card_hovered = prev_rect.zip(pointer_pos).is_some_and(|(r, pos)| r.contains(pos));
        if card_hovered && app.dragging_task_id.is_none() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let hover_border = if p.is_dark {
            Color32::from_rgb(0x33, 0x41, 0x55)
        } else {
            Color32::from_rgb(0x94, 0xa3, 0xb8)
        };
        let card_stroke = if is_dragged {
            Stroke::new(1.5, p.sky_btn_hover)
        } else if selected {
            Stroke::new(1.2, p.alpha(p.sky, 175))
        } else if card_hovered {
            Stroke::new(1.0, hover_border)
        } else {
            Stroke::new(1.0, p.border)
        };

        let mut title_rect = egui::Rect::NOTHING;
        let mut lower_rect = egui::Rect::NOTHING;
        let frame_resp = Frame::NONE
            .fill(if is_dragged { p.alpha(p.sky_btn, 28) } else { card_fill })
            .stroke(card_stroke)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(px_i8(12), px_i8(6)))
            .show(ui, |ui| {
                let top_row_h = px(20.0);
                let row_w = ui.available_width();
                ui.set_width(row_w);
                ui.set_max_width(row_w);
                let item_gap = px(6.0);
                let grip_alloc_w = px(14.0);
                let grip_total_w = if can_drag { grip_alloc_w + item_gap } else { 0.0 };
                let lower_width = (row_w - grip_total_w).max(80.0);

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;

                    // Row 1: [Drag Handle] + [Proto/Status Badges + Filename] + [Action Buttons (flush right)]
                    ui.allocate_ui_with_layout(
                        vec2(row_w, top_row_h),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = item_gap;
                            let btn_sz = vec2(px(24.0), px(24.0));
                            match task.status {
                                TaskStatus::Active => {
                                    if icon_button(
                                        ui,
                                        Icon::X,
                                        btn_sz,
                                        p.text_muted,
                                        p.rose,
                                        Color32::TRANSPARENT,
                                        p.bg_elevated,
                                        &t!("row_cancel"),
                                    )
                                    .clicked()
                                    {
                                        pending_action = Some(RowAction::RemoveIncomplete(task_id.clone()));
                                    }
                                    if icon_button(
                                        ui,
                                        Icon::Pause,
                                        btn_sz,
                                        p.text_muted,
                                        p.amber,
                                        Color32::TRANSPARENT,
                                        p.bg_elevated,
                                        &t!("row_pause"),
                                    )
                                    .clicked()
                                    {
                                        pending_action = Some(RowAction::Pause(task_id.clone()));
                                    }
                                }
                                TaskStatus::Queued => {
                                    if icon_button(
                                        ui,
                                        Icon::X,
                                        btn_sz,
                                        p.text_muted,
                                        p.rose,
                                        Color32::TRANSPARENT,
                                        p.bg_elevated,
                                        &t!("row_cancel"),
                                    )
                                    .clicked()
                                    {
                                        pending_action = Some(RowAction::RemoveIncomplete(task_id.clone()));
                                    }
                                    if icon_button(
                                        ui,
                                        Icon::Pause,
                                        btn_sz,
                                        p.text_muted,
                                        p.amber,
                                        Color32::TRANSPARENT,
                                        p.bg_elevated,
                                        &t!("row_pause"),
                                    )
                                    .clicked()
                                    {
                                        pending_action = Some(RowAction::Pause(task_id.clone()));
                                    }
                                    if icon_button(
                                        ui,
                                        Icon::ArrowUpToLine,
                                        btn_sz,
                                        p.sky,
                                        p.sky,
                                        p.alpha(p.sky_btn, 32),
                                        p.alpha(p.sky_btn, 64),
                                        &t!("row_prioritize"),
                                    )
                                    .clicked()
                                    {
                                        pending_action = Some(RowAction::Prioritize(task_id.clone()));
                                    }
                                }
                                TaskStatus::Paused => {
                                    if icon_button(
                                        ui,
                                        Icon::Trash,
                                        btn_sz,
                                        p.text_muted,
                                        p.rose,
                                        Color32::TRANSPARENT,
                                        p.bg_elevated,
                                        &t!("row_remove"),
                                    )
                                    .clicked()
                                    {
                                        pending_action = Some(RowAction::RemoveIncomplete(task_id.clone()));
                                    }
                                    if icon_button(
                                        ui,
                                        Icon::Play,
                                        btn_sz,
                                        p.text_muted,
                                        p.sky,
                                        Color32::TRANSPARENT,
                                        p.bg_elevated,
                                        &t!("row_resume"),
                                    )
                                    .clicked()
                                    {
                                        pending_action = Some(RowAction::Resume(task_id.clone()));
                                    }
                                }
                                TaskStatus::Failed => {
                                    if icon_button(
                                        ui,
                                        Icon::Trash,
                                        btn_sz,
                                        p.text_muted,
                                        p.rose,
                                        Color32::TRANSPARENT,
                                        p.bg_elevated,
                                        &t!("row_remove"),
                                    )
                                    .clicked()
                                    {
                                        pending_action = Some(RowAction::RemoveIncomplete(task_id.clone()));
                                    }
                                    if icon_button(
                                        ui,
                                        Icon::Refresh,
                                        btn_sz,
                                        p.text_muted,
                                        p.sky,
                                        Color32::TRANSPARENT,
                                        p.bg_elevated,
                                        &t!("row_retry"),
                                    )
                                    .clicked()
                                    {
                                        pending_action = Some(RowAction::Resume(task_id.clone()));
                                    }
                                    if !task.proto.is_p2p()
                                        && std::path::Path::new(&task.part_path()).exists()
                                        && icon_button(
                                            ui,
                                            Icon::Save,
                                            btn_sz,
                                            p.amber,
                                            p.amber,
                                            Color32::TRANSPARENT,
                                            p.bg_elevated,
                                            &t!("row_save_as"),
                                        )
                                        .clicked()
                                    {
                                        pending_action = Some(RowAction::SaveAs(task_id.clone()));
                                    }
                                }
                                TaskStatus::Completed => {
                                    let del_tip = t!("row_remove");
                                    if icon_button(
                                        ui,
                                        Icon::Trash,
                                        btn_sz,
                                        p.text_muted,
                                        p.rose,
                                        Color32::TRANSPARENT,
                                        p.bg_elevated,
                                        &del_tip,
                                    )
                                    .clicked()
                                    {
                                        pending_action = Some(RowAction::DeleteCompleted(task_id.clone()));
                                    }
                                    if icon_button(
                                        ui,
                                        Icon::FolderOpen,
                                        btn_sz,
                                        p.text_muted,
                                        p.sky,
                                        Color32::TRANSPARENT,
                                        p.bg_elevated,
                                        &t!("row_open_folder"),
                                    )
                                    .clicked()
                                    {
                                        pending_action = Some(RowAction::OpenFolder(task_id.clone()));
                                    }
                                    let is_partial_bt = task.files.iter().any(|f| !f.checked);
                                    if task.proto.is_p2p()
                                        && !is_missing
                                        && task.missing_files.is_empty()
                                        && !is_partial_bt
                                    {
                                        let seed_tip = if task.seeding {
                                            t!("row_stop_seed")
                                        } else {
                                            t!("row_start_seed")
                                        };
                                        let seed_col = if task.seeding { p.emerald } else { p.text_muted };
                                        if icon_button(
                                            ui,
                                            Icon::ArrowUpCircle,
                                            btn_sz,
                                            seed_col,
                                            p.emerald,
                                            Color32::TRANSPARENT,
                                            p.bg_elevated,
                                            &seed_tip,
                                        )
                                        .clicked()
                                        {
                                            pending_action = Some(RowAction::ToggleSeed(task_id.clone()));
                                        }
                                    }
                                }
                            }
                            if !app.inspector_open
                                && icon_button(
                                    ui,
                                    Icon::PanelBottom,
                                    btn_sz,
                                    p.text_muted,
                                    p.sky,
                                    Color32::TRANSPARENT,
                                    p.bg_elevated,
                                    &t!("action_inspector"),
                                )
                                .clicked()
                            {
                                pending_action = Some(RowAction::SelectAndOpenInspector(task_id.clone()));
                            }

                            // Remaining left space: [Drag Handle] + [Proto/Status Badges + Filename]
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = item_gap;
                                if can_drag {
                                    let (grip_rect, grip_resp) =
                                        ui.allocate_exact_size(vec2(grip_alloc_w, top_row_h), Sense::drag());
                                    let grip_color = if grip_resp.hovered() || is_dragged {
                                        p.sky
                                    } else if card_hovered {
                                        p.text_secondary
                                    } else {
                                        p.alpha(p.text_muted, 110)
                                    };
                                    paint_icon(
                                        ui.painter(),
                                        egui::Rect::from_center_size(grip_rect.center(), vec2(px(13.0), px(13.0))),
                                        Icon::GripVertical,
                                        grip_color,
                                    );
                                    if grip_resp.drag_started() {
                                        app.dragging_task_id = Some(task_id.clone());
                                    }
                                    grip_resp
                                        .on_hover_cursor(egui::CursorIcon::Grab)
                                        .on_hover_text(t!("task_drag_tooltip").as_ref());
                                }

                                let rem_title_w = ui.available_width().max(80.0);
                                let title_resp = ui.allocate_ui_with_layout(
                                    vec2(rem_title_w, top_row_h),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.set_min_width(rem_title_w);
                                        ui.spacing_mut().interact_size.y = 0.0;
                                        ui.spacing_mut().item_spacing.x = px(8.0);
                                        proto_badge(ui, &p, task.proto);
                                        match task.status {
                                            TaskStatus::Paused => {
                                                status_badge(ui, &p, t!("filter_paused").as_ref(), p.amber);
                                            }
                                            TaskStatus::Failed => {
                                                status_badge(ui, &p, t!("filter_failed").as_ref(), p.rose);
                                            }
                                            TaskStatus::Completed => {
                                                status_badge(ui, &p, t!("sidebar_completed").as_ref(), p.emerald);
                                            }
                                            TaskStatus::Active | TaskStatus::Queued => {}
                                        }
                                        let mut name_rt = RichText::new(&task.name).size(font_size::body()).strong();
                                        if is_missing {
                                            name_rt = name_rt.strikethrough().color(p.text_muted);
                                        } else {
                                            name_rt = name_rt.color(p.text_primary);
                                        }
                                        ui.add(egui::Label::new(name_rt).truncate());

                                        if is_missing {
                                            inline_badge(
                                                ui,
                                                t!("task_file_missing").as_ref(),
                                                egui::FontId::proportional(px(10.0)),
                                                p.rose,
                                                p.alpha(p.rose, 36),
                                                Some(Stroke::new(1.0, p.alpha(p.rose, 90))),
                                            );
                                        } else if task.status == TaskStatus::Completed && !task.missing_files.is_empty()
                                        {
                                            let checked_total = task
                                                .files
                                                .iter()
                                                .filter(|f| f.checked)
                                                .count()
                                                .max(task.missing_files.len());
                                            let partial_label = format!(
                                                "{} ({}/{})",
                                                t!("task_files_partial_missing"),
                                                task.missing_files.len(),
                                                checked_total
                                            );
                                            inline_badge(
                                                ui,
                                                &partial_label,
                                                egui::FontId::proportional(px(10.0)),
                                                p.amber,
                                                p.alpha(p.amber, 36),
                                                Some(Stroke::new(1.0, p.alpha(p.amber, 90))),
                                            );
                                        }
                                    },
                                );
                                title_rect = title_resp.response.rect;
                            });
                        },
                    );

                    // Lower rows (Progress bar + Metadata + Error) span all the way to the card's right edge
                    let lower_resp = ui.allocate_ui_with_layout(
                        vec2(row_w, 0.0),
                        egui::Layout::left_to_right(egui::Align::TOP),
                        |ui| {
                            if grip_total_w > 0.0 {
                                ui.add_space(grip_total_w);
                            }
                            ui.allocate_ui_with_layout(
                                vec2(lower_width, 0.0),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.set_max_width(lower_width);
                                    ui.spacing_mut().interact_size.y = 0.0;
                                    ui.spacing_mut().item_spacing.y = 0.0;

                                    // Row 2: Progress bar (for non-completed tasks)
                                    let pct = task.progress_pct();
                                    if task.status != TaskStatus::Completed {
                                        ui.add_space(px(3.5));
                                        let bar_h = px(4.5);
                                        let (bar_rect, _) =
                                            ui.allocate_exact_size(vec2(ui.available_width(), bar_h), Sense::hover());
                                        ui.painter().rect_filled(bar_rect, bar_h * 0.5, p.bg_elevated);
                                        let fill_w = (bar_rect.width() * (pct as f32 / 100.0)).max(0.0);
                                        if fill_w > 0.0 {
                                            let bar_color = match task.status {
                                                TaskStatus::Completed => p.emerald,
                                                TaskStatus::Paused => p.amber,
                                                TaskStatus::Failed => p.rose,
                                                TaskStatus::Queued => p.text_muted,
                                                TaskStatus::Active => {
                                                    if task.proto.is_p2p() {
                                                        p.violet
                                                    } else {
                                                        p.sky_btn_hover
                                                    }
                                                }
                                            };
                                            let filled = egui::Rect::from_min_size(bar_rect.min, vec2(fill_w, bar_h));
                                            ui.painter().rect_filled(filled, bar_h * 0.5, bar_color);
                                        }
                                    }

                                    // Row 3: Size/Pct/Conn on left + Status/Speed/ETA on right
                                    ui.add_space(px(3.5));
                                    ui.horizontal(|ui| {
                                        let meta_size = px(11.0);
                                        if task.status == TaskStatus::Completed {
                                            ui.label(
                                                RichText::new(format_size_mb(task.total_mb))
                                                    .monospace()
                                                    .size(meta_size)
                                                    .color(p.text_secondary),
                                            );
                                            if let Some(ts) = task.completed_at {
                                                let time_str = windm_platform::format_local_timestamp(ts);
                                                if !time_str.is_empty() {
                                                    let mut text = format!("・{} {time_str}", t!("task_completed_at"));
                                                    if let Some(ms) = task.elapsed_ms {
                                                        text.push_str(&format!(
                                                            " ({} {})",
                                                            t!("task_elapsed"),
                                                            format_duration_hms(ms)
                                                        ));
                                                    }
                                                    ui.label(
                                                        RichText::new(text)
                                                            .monospace()
                                                            .size(meta_size)
                                                            .color(p.text_muted),
                                                    );
                                                }
                                            }
                                        } else {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} / {} ({:.1}%)",
                                                    format_size_mb(task.downloaded_mb),
                                                    format_size_mb(task.total_mb),
                                                    pct
                                                ))
                                                .monospace()
                                                .size(meta_size)
                                                .color(p.text_secondary),
                                            );
                                            if task.status == TaskStatus::Active {
                                                let conn_str = if task.proto.is_p2p() {
                                                    format!("{} {}", task.peers, t!("task_peers_unit"))
                                                } else {
                                                    format!("{} {}", task.threads, t!("task_threads_unit"))
                                                };
                                                ui.label(
                                                    RichText::new(conn_str)
                                                        .monospace()
                                                        .size(meta_size)
                                                        .color(p.text_muted),
                                                );
                                            }
                                        }

                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            match task.status {
                                                TaskStatus::Active => {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} {}",
                                                            t!("task_eta_prefix"),
                                                            format_eta(task)
                                                        ))
                                                        .monospace()
                                                        .size(meta_size)
                                                        .color(p.text_secondary),
                                                    );
                                                    if task.up_speed > 0.0 {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "↑ {}",
                                                                format_speed_mbps(task.up_speed)
                                                            ))
                                                            .monospace()
                                                            .size(meta_size)
                                                            .color(p.violet),
                                                        );
                                                    }
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "↓ {}",
                                                            format_speed_mbps(task.down_speed)
                                                        ))
                                                        .monospace()
                                                        .strong()
                                                        .size(meta_size)
                                                        .color(p.sky),
                                                    );
                                                }
                                                TaskStatus::Queued => {
                                                    inline_badge(
                                                        ui,
                                                        t!("task_status_queued").as_ref(),
                                                        egui::FontId::monospace(px(10.5)),
                                                        p.text_secondary,
                                                        p.bg_elevated,
                                                        None,
                                                    );
                                                }
                                                TaskStatus::Paused | TaskStatus::Failed => {}
                                                TaskStatus::Completed => {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} {} · {} {}",
                                                            t!("task_avg_speed"),
                                                            format_speed_mbps(task.avg_speed),
                                                            t!("task_peak_speed"),
                                                            format_speed_mbps(task.peak_speed)
                                                        ))
                                                        .monospace()
                                                        .size(meta_size)
                                                        .color(p.text_secondary),
                                                    );
                                                    if task.seeding {
                                                        ui.add_space(px(6.0));
                                                        let seed_text = format!(
                                                            "{} ↑ {} · {} {:.2}",
                                                            t!("task_seeding"),
                                                            format_speed_mbps(task.up_speed),
                                                            t!("task_share_ratio"),
                                                            task.share_ratio
                                                        );
                                                        let font = egui::FontId::proportional(px(10.0));
                                                        let galley =
                                                            ui.painter().layout_no_wrap(seed_text, font, p.emerald);
                                                        let pad_x = px(6.0);
                                                        let badge_sz = vec2(
                                                            galley.size().x + pad_x * 2.0,
                                                            galley.size().y + px(2.0),
                                                        );
                                                        let (rect, _) =
                                                            ui.allocate_exact_size(badge_sz, Sense::hover());
                                                        if ui.is_rect_visible(rect) {
                                                            // Align vertically with sibling right-aligned labels.
                                                            let y_shift = -px(1.0);
                                                            let drawn = rect.translate(vec2(0.0, y_shift));
                                                            ui.painter().rect_filled(
                                                                drawn,
                                                                CornerRadius::same(4),
                                                                p.alpha(p.emerald, 30),
                                                            );
                                                            let text_pos = pos2(
                                                                drawn.center().x - galley.size().x * 0.5,
                                                                drawn.center().y - galley.size().y * 0.5,
                                                            );
                                                            ui.painter().galley(text_pos, galley, p.emerald);
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    });

                                    if task.status == TaskStatus::Failed && !task.error_msg.is_empty() {
                                        ui.add_space(px(3.0));
                                        let localized_err = localize_error_message(&task.error_msg);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(localized_err).monospace().size(px(11.0)).color(p.rose),
                                            )
                                            .wrap(),
                                        );
                                    }
                                },
                            );
                        },
                    );
                    lower_rect = lower_resp.response.rect;
                });
            });

        // Row click ONLY covers title_rect and lower_rect so it NEVER steals clicks from action buttons or drag handle!
        let card_rect = frame_resp.response.rect;
        ui.ctx().memory_mut(|m| m.data.insert_temp(card_id, card_rect));
        for (suffix, click_rect) in [("click_top", title_rect), ("click_body", lower_rect)] {
            if click_rect.is_positive() {
                let row_sense = ui
                    .interact(click_rect, card_id.with(suffix), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if row_sense.clicked() && pending_action.is_none() && app.dragging_task_id.is_none() {
                    pending_action = Some(RowAction::Select(task_id.clone()));
                }
            }
        }

        // Drag-over visual indicator (#0ea5e9 top/bottom line with end-dots)
        if can_drag
            && let Some(drag_id) = &app.dragging_task_id
            && drag_id != &task_id
            && let Some(pos) = pointer_pos
            && card_rect.contains(pos)
        {
            let is_top = pos.y < card_rect.center().y;
            let y = if is_top {
                card_rect.top() - 1.0
            } else {
                card_rect.bottom() + 1.0
            };
            let p0 = pos2(card_rect.left() + 6.0, y);
            let p1 = pos2(card_rect.right() - 6.0, y);
            ui.painter().line_segment([p0, p1], Stroke::new(2.5, p.sky_btn_hover));
            ui.painter().circle_filled(p0, 3.5, p.sky_btn_hover);
            ui.painter().circle_filled(p1, 3.5, p.sky_btn_hover);
            drop_target = Some((task_id.clone(), is_top));
        }
    }

    // Floating drag ghost pill following cursor
    if let (Some(name), Some(pos)) = (dragged_label, pointer_pos) {
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("drag_ghost_pill"),
        ));
        let text = format!("⇅  {name}");
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(font_size::button()), Color32::WHITE);
        let pill_rect = egui::Rect::from_min_size(
            pos + vec2(px(14.0), -px(14.0)),
            galley.size() + vec2(px(18.0), px(10.0)),
        );
        painter.rect_filled(pill_rect, CornerRadius::same(8), p.sky_btn);
        painter.galley(pill_rect.min + vec2(px(9.0), px(5.0)), galley, Color32::WHITE);
    }

    // Complete drag-and-drop on pointer release
    if primary_released
        && let Some(drag_id) = app.dragging_task_id.take()
        && let Some((target_id, insert_before)) = drop_target
        && let Some(moved_name) = reorder_task(&mut app.tasks, &drag_id, &target_id, insert_before)
    {
        app.save_tasks();
        app.toasts.push(format!("{}: {moved_name}", t!("toast_reordered")));
    }

    // Apply row action after loop borrow ends
    if let Some(action) = pending_action {
        apply_row_action(app, action);
    }
}

fn apply_row_action(app: &mut WinDmApp, action: RowAction) {
    match action {
        RowAction::Select(id) => {
            app.selected_task_id = Some(id);
        }
        RowAction::SelectAndOpenInspector(id) => {
            app.selected_task_id = Some(id);
            app.inspector_open = true;
        }
        RowAction::Prioritize(id) => {
            if let Some(name) = app.runtime.prioritize_task(&mut app.tasks, &id, &app.settings) {
                app.toasts.push(format!("{}: {name}", t!("toast_prioritized")));
            }
        }
        RowAction::Pause(id) => {
            app.runtime.pause_task(&id);
            if let Some(task) = app.tasks.iter_mut().find(|t| t.id == id) {
                task.status = TaskStatus::Paused;
                task.down_speed = 0.0;
                task.connections.clear();
                let name = task.name.clone();
                app.reconcile_queue();
                app.save_tasks();
                app.toasts.push(format!("{}: {name}", t!("toast_paused_one")));
            }
        }
        RowAction::Resume(id) => {
            if let Some(task) = app.tasks.iter_mut().find(|t| t.id == id) {
                task.status = TaskStatus::Queued;
                task.error_msg.clear();
                let name = task.name.clone();
                app.reconcile_queue();
                app.save_tasks();
                app.toasts.push(format!("{}: {name}", t!("toast_resumed_one")));
            }
        }
        RowAction::RemoveIncomplete(id) => {
            if let Some(pos) = app.tasks.iter().position(|t| t.id == id) {
                let removed = app.tasks.remove(pos);
                app.runtime.cancel_and_cleanup(&removed, &app.settings.download_dir);
                if app.selected_task_id.as_deref() == Some(id.as_str()) {
                    app.selected_task_id = app.tasks.first().map(|t| t.id.clone());
                }
                app.reconcile_queue();
                app.save_tasks();
                app.toasts
                    .push(format!("{}: {}", t!("toast_removed_one"), removed.name));
            }
        }
        RowAction::ToggleSeed(id) => {
            let max_up = app.settings.max_up_tasks.clamp(1, 10);
            let active_seeds = app
                .tasks
                .iter()
                .filter(|t| t.status == TaskStatus::Completed && t.proto.is_p2p() && t.seeding)
                .count();
            if let Some(task) = app.tasks.iter_mut().find(|t| t.id == id) {
                if task.seeding {
                    task.seeding = false;
                    task.up_speed = 0.0;
                    task.connections.clear();
                    let name = task.name.clone();
                    app.runtime.stop_bt_seeding(&id);
                    app.save_tasks();
                    app.toasts.push(format!("{}: {name}", t!("toast_seed_stopped")));
                } else {
                    task.refresh_file_presence();
                    let is_partial_bt = task.files.iter().any(|f| !f.checked);
                    if task.file_missing || !task.missing_files.is_empty() || is_partial_bt {
                        let name = task.name.clone();
                        app.save_tasks();
                        app.toasts.push(format!("{}: {name}", t!("toast_refreshed_files")));
                    } else if active_seeds >= max_up {
                        app.toasts
                            .push(t!("toast_seed_limit_reached", max = max_up).into_owned());
                    } else {
                        task.seeding = true;
                        let name = task.name.clone();
                        let task_snapshot = task.clone();
                        app.runtime.start_bt_seeding(&task_snapshot, &app.settings);
                        app.save_tasks();
                        app.toasts.push(format!("{}: {name}", t!("toast_seed_started")));
                    }
                }
            }
        }
        RowAction::OpenFolder(id) => {
            if let Some(task) = app.tasks.iter().find(|t| t.id == id) {
                let opened = open_in_explorer(&task.path, task.file_missing);
                let msg = if task.file_missing {
                    format!("{}: {opened}", t!("toast_opened_dir"))
                } else {
                    format!("{}: {opened}", t!("toast_located_file"))
                };
                app.toasts.push(msg);
            }
        }
        RowAction::SaveAs(id) => {
            let task_paths = app
                .tasks
                .iter()
                .find(|t| t.id == id)
                .map(|t| (t.path.clone(), t.part_path()));
            if let Some((orig_path, part_path)) = task_paths
                && let Some(new_path) = save_file_as(&orig_path)
            {
                let part = std::path::Path::new(&part_path);
                let dest = std::path::Path::new(&new_path);
                match windm_storage::move_part_to_final(part, dest) {
                    Ok(()) => {
                        if let Some(task) = app.tasks.iter_mut().find(|t| t.id == id) {
                            let new_name = dest
                                .file_name()
                                .and_then(|s| s.to_str())
                                .filter(|s| !s.is_empty())
                                .unwrap_or(&task.name)
                                .to_string();
                            task.path = new_path.clone();
                            task.name = new_name.clone();
                            if let Some(f) = task.files.first_mut() {
                                f.name = new_name.clone();
                                f.progress = 100.0;
                            }
                            task.status = TaskStatus::Completed;
                            task.completed_at = Some(crate::runtime::now_unix_secs());
                            task.error_msg.clear();
                            task.file_missing = false;
                            task.buckets = vec![BucketState::Done; task.buckets.len().max(1)];
                        }
                        app.save_tasks();
                        app.reconcile_queue();
                        app.toasts.push(format!("{}: {new_path}", t!("toast_saved_as")));
                    }
                    Err(e) => {
                        app.toasts.push(format!("{}: {e}", t!("toast_download_failed")));
                    }
                }
            }
        }
        RowAction::DeleteCompleted(id) => {
            if let Some(task) = app.tasks.iter().find(|t| t.id == id) {
                app.delete_modal = DeleteConfirmState::Single {
                    task_id: task.id.clone(),
                    task_name: task.name.clone(),
                    file_missing: task.file_missing,
                    delete_local_file: app.settings.delete_local_file_default,
                };
            }
        }
    }
}

fn inline_badge(ui: &mut Ui, text: &str, font: egui::FontId, fg: Color32, fill: Color32, stroke: Option<Stroke>) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let badge_sz = vec2(galley.size().x + px(12.0), galley.size().y + px(4.0));
    let (rect, _) = ui.allocate_exact_size(badge_sz, Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect(
            rect,
            CornerRadius::same(4),
            fill,
            stroke.unwrap_or(Stroke::NONE),
            egui::StrokeKind::Inside,
        );
        let text_pos = if galley.mesh_bounds.is_finite() {
            rect.center() - galley.mesh_bounds.center().to_vec2()
        } else {
            pos2(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5,
            )
        };
        ui.painter().galley(text_pos, galley, fg);
    }
}

fn status_badge(ui: &mut Ui, p: &crate::theme::Palette, label: &str, color: Color32) {
    inline_badge(
        ui,
        label,
        egui::FontId::monospace(px(10.0)),
        color,
        p.alpha(color, 34),
        Some(Stroke::new(1.0, p.alpha(color, 85))),
    );
}

pub fn proto_badge(ui: &mut Ui, p: &crate::theme::Palette, proto: Protocol) {
    let color = p.proto_color(proto);
    let label = match proto {
        Protocol::Http => t!("proto_http"),
        Protocol::Ftp => t!("proto_ftp"),
        Protocol::Bt => t!("proto_bt"),
        Protocol::Magnet => t!("proto_magnet"),
    };
    status_badge(ui, p, label.as_ref(), color);
}

fn format_duration_hms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}
