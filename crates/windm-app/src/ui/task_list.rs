use egui::{
    Color32, CornerRadius, Frame, Margin, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2,
};
use rust_i18n::t;
use windm_core::{
    CompletedProtoFilter, DownloadingStatusFilter, NavView, Protocol, Task, TaskStatus, format_eta, format_size_mb,
    format_speed_mbps, reorder_task,
};
use windm_platform::open_in_explorer;

use crate::app::{DeleteConfirmState, WinDmApp};
use crate::icons::{Icon, icon_button, paint_icon};
use crate::ui::inspector;

enum RowAction {
    Select(String),
    Prioritize(String),
    Pause(String),
    Resume(String),
    RemoveIncomplete(String),
    ToggleSeed(String),
    OpenFolder(String),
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
        .inner_margin(Margin::symmetric(14, 6))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 26.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    if app.current_view == NavView::Downloading {
                        render_downloading_header(app, ui);
                    } else {
                        render_completed_header(app, ui);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let insp_active = app.inspector_open;
                        if icon_text_btn(
                            ui,
                            Icon::PanelBottom,
                            &t!("action_inspector"),
                            if insp_active { p.sky } else { p.text_secondary },
                            if insp_active {
                                p.alpha(p.sky_btn, 36)
                            } else {
                                Color32::TRANSPARENT
                            },
                            p.bg_elevated,
                        ) {
                            app.inspector_open = !app.inspector_open;
                        }

                        let sep_r = ui.allocate_exact_size(vec2(1.0, 14.0), Sense::hover()).0;
                        ui.painter().rect_filled(sep_r, 0.0, p.border);

                        if app.current_view == NavView::Downloading {
                            render_downloading_batch_buttons(app, ui);
                        } else {
                            render_completed_batch_buttons(app, ui);
                        }
                    });
                },
            );
        });
    let sr = sub_resp.response.rect;
    ui.painter().line_segment(
        [pos2(sr.left(), sr.bottom() - 0.5), pos2(sr.right(), sr.bottom() - 0.5)],
        Stroke::new(1.0, p.border),
    );

    // 2. Reserve bottom 240px for inspector if open
    let inspector_h = if app.inspector_open { 240.0 } else { 0.0 };
    let list_h = (ui.available_height() - inspector_h).max(120.0);

    // 3. Scrollable Task List
    ui.allocate_ui(vec2(ui.available_width(), list_h), |ui| {
        Frame::NONE
            .inner_margin(Margin::same(12))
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

fn render_downloading_header(app: &mut WinDmApp, ui: &mut Ui) {
    let p = app.palette();
    ui.label(
        RichText::new(t!("sidebar_downloading").as_ref())
            .strong()
            .size(12.5)
            .color(p.text_primary),
    );
    ui.add_space(4.0);

    let all = app.tasks.iter().filter(|t| t.status.is_downloading_view()).count();
    let active = app.tasks.iter().filter(|t| t.status == TaskStatus::Active).count();
    let queued = app.tasks.iter().filter(|t| t.status == TaskStatus::Queued).count();
    let paused = app.tasks.iter().filter(|t| t.status == TaskStatus::Paused).count();
    let failed = app.tasks.iter().filter(|t| t.status == TaskStatus::Failed).count();

    let pills = [
        (DownloadingStatusFilter::All, t!("filter_all"), all),
        (DownloadingStatusFilter::Active, t!("filter_active"), active),
        (DownloadingStatusFilter::Queued, t!("filter_queued"), queued),
        (DownloadingStatusFilter::Paused, t!("filter_paused"), paused),
        (DownloadingStatusFilter::Failed, t!("filter_failed"), failed),
    ];

    for (key, label, count) in pills {
        if filter_pill(ui, app, label.as_ref(), count, app.sub_status_filter == key) {
            app.sub_status_filter = key;
        }
    }
}

fn render_completed_header(app: &mut WinDmApp, ui: &mut Ui) {
    let p = app.palette();
    ui.label(
        RichText::new(t!("sidebar_completed").as_ref())
            .strong()
            .size(12.5)
            .color(p.text_primary),
    );
    ui.add_space(4.0);

    let done: Vec<&Task> = app
        .tasks
        .iter()
        .filter(|t| t.status == TaskStatus::Completed)
        .collect();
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
        if filter_pill(ui, app, label.as_ref(), count, app.completed_proto_filter == key) {
            app.completed_proto_filter = key;
        }
    }
}

fn filter_pill(ui: &mut Ui, app: &WinDmApp, label: &str, count: usize, active: bool) -> bool {
    let p = app.palette();
    let text = format!("{label}  {count}");
    let font = egui::FontId::proportional(11.0);
    let fg = if active { Color32::WHITE } else { p.text_secondary };
    let galley = ui.painter().layout_no_wrap(text, font, fg);
    let desired = vec2(galley.size().x + 16.0, 22.0);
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
        ui.painter().rect(
            rect,
            CornerRadius::same(6),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        ui.painter().galley(
            pos2(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn render_downloading_batch_buttons(app: &mut WinDmApp, ui: &mut Ui) {
    let p = app.palette();

    if icon_text_btn(
        ui,
        Icon::Refresh,
        &t!("action_retry_all"),
        p.text_secondary,
        Color32::TRANSPARENT,
        p.bg_elevated,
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
            format!("已重试 {n} 个失败任务")
        } else {
            "当前没有失败的任务".to_string()
        });
    }

    if icon_text_btn(
        ui,
        Icon::Play,
        &t!("action_resume_all"),
        p.text_secondary,
        Color32::TRANSPARENT,
        p.bg_elevated,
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
            format!("已继续 {n} 个暂停任务")
        } else {
            "当前没有已暂停的任务".to_string()
        });
    }

    if icon_text_btn(
        ui,
        Icon::Pause,
        &t!("action_pause_all"),
        p.text_secondary,
        Color32::TRANSPARENT,
        p.bg_elevated,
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
            format!("已暂停 {n} 个任务")
        } else {
            "当前没有进行中或排队任务".to_string()
        });
    }
}

fn render_completed_batch_buttons(app: &mut WinDmApp, ui: &mut Ui) {
    let p = app.palette();

    if icon_text_btn(
        ui,
        Icon::Eraser,
        &t!("action_clear_completed"),
        p.rose,
        Color32::TRANSPARENT,
        p.alpha(p.rose, 32),
    ) {
        let count = app
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Completed)
            .count();
        if count == 0 {
            app.toasts.push("当前没有可清空的已完成记录");
        } else {
            app.delete_modal = DeleteConfirmState::ClearCompleted {
                count,
                delete_local_files: false,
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
    ) {
        let missing = app.refresh_completed_files();
        app.toasts
            .push(format!("已刷新本地文件状态（检测到 {missing} 个外部已删除文件）"));
    }
}

fn icon_text_btn(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    fg: Color32,
    bg_normal: Color32,
    bg_hover: Color32,
) -> bool {
    let font = egui::FontId::proportional(11.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let desired = vec2(14.0 + 5.0 + galley.size().x + 14.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if resp.hovered() { bg_hover } else { bg_normal };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
        }
        let icon_rect = egui::Rect::from_center_size(
            pos2(rect.left() + 13.0, rect.center().y),
            vec2(12.5, 12.5),
        );
        paint_icon(ui.painter(), icon_rect, icon, fg);
        ui.painter().galley(
            pos2(rect.left() + 24.0, rect.center().y - galley.size().y * 0.5),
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
        ui.add_space(48.0);
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
            paint_icon(ui.painter(), r, Icon::Inbox, p.alpha(p.text_muted, 130));
            ui.add_space(6.0);
            ui.label(RichText::new(t!("task_empty").as_ref()).size(12.0).color(p.text_muted));
        });
        return;
    }

    let can_drag = app.current_view == NavView::Downloading;
    let pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
    let primary_released = ui.input(|i| i.pointer.primary_released() || !i.pointer.primary_down());

    if app.dragging_task_id.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }

    let mut pending_action: Option<RowAction> = None;
    let mut drop_target: Option<(String, bool)> = None;
    let mut dragged_label: Option<String> = None;

    for idx in indices {
        let task = &app.tasks[idx];
        let task_id = task.id.clone();
        let selected = app.selected_task_id.as_deref() == Some(task_id.as_str());
        let is_dragged = app.dragging_task_id.as_deref() == Some(task_id.as_str());
        if is_dragged {
            dragged_label = Some(task.name.clone());
        }
        let is_missing = task.file_missing && task.status == TaskStatus::Completed;

        let card_fill = if selected { p.bg_card } else { p.bg_panel };
        let card_id = ui.scope_id().with(("task_row_body", &task_id));
        let prev_hovered = ui.ctx().memory(|m| m.data.get_temp::<bool>(card_id).unwrap_or(false));
        let card_stroke = if is_dragged {
            Stroke::new(1.5, p.sky_btn_hover)
        } else if selected {
            Stroke::new(1.2, p.alpha(p.sky, 175))
        } else if prev_hovered {
            Stroke::new(1.0, p.bg_hover)
        } else {
            Stroke::new(1.0, p.border)
        };

        let mut body_rect = egui::Rect::NOTHING;
        let frame_resp = Frame::NONE
            .fill(if is_dragged { p.alpha(p.sky_btn, 28) } else { card_fill })
            .stroke(card_stroke)
            .corner_radius(CornerRadius::same(11))
            .inner_margin(Margin::symmetric(11, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let grip_w = if can_drag { 24.0 } else { 0.0 };
                let actions_width = match task.status {
                    TaskStatus::Queued => 92.0,
                    TaskStatus::Completed if task.proto.is_p2p() && !is_missing => 92.0,
                    _ => 62.0,
                };
                let body_width = (ui.available_width() - grip_w - actions_width - 12.0).max(200.0);

                ui.horizontal(|ui| {
                    // Left Drag Handle (full-row height, dedicated Sense::drag so never stolen)
                    if can_drag {
                        let (grip_rect, grip_resp) =
                            ui.allocate_exact_size(vec2(18.0, 44.0), Sense::drag());
                        let grip_color = if grip_resp.hovered() || is_dragged {
                            p.sky
                        } else {
                            p.alpha(p.text_muted, 140)
                        };
                        paint_icon(
                            ui.painter(),
                            egui::Rect::from_center_size(grip_rect.center(), vec2(14.0, 14.0)),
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

                    // Middle content (fixed body_width, natural vertical height)
                    let body_resp = ui.allocate_ui_with_layout(
                        vec2(body_width, 0.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            // Row 1: Proto badge + Filename + Missing badge
                            ui.horizontal(|ui| {
                                proto_badge(ui, &p, task.proto);
                                let mut name_rt = RichText::new(&task.name).size(13.0).strong();
                                if is_missing {
                                    name_rt = name_rt.strikethrough().color(p.text_muted);
                                } else {
                                    name_rt = name_rt.color(p.text_primary);
                                }
                                ui.add(egui::Label::new(name_rt).truncate());

                                if is_missing {
                                    Frame::NONE
                                        .fill(p.alpha(p.rose, 36))
                                        .stroke(Stroke::new(1.0, p.alpha(p.rose, 90)))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::symmetric(5, 1))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(t!("task_file_missing").as_ref())
                                                    .size(10.0)
                                                    .color(p.rose),
                                            );
                                        });
                                }
                            });

                            // Row 2: Progress bar (for non-completed tasks)
                            let pct = task.progress_pct();
                            if task.status != TaskStatus::Completed {
                                ui.add_space(2.0);
                                let bar_h = 5.5;
                                let (bar_rect, _) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), bar_h),
                                    Sense::hover(),
                                );
                                ui.painter().rect_filled(bar_rect, 3.0, p.bg_elevated);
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
                                    let filled = egui::Rect::from_min_size(
                                        bar_rect.min,
                                        vec2(fill_w, bar_h),
                                    );
                                    ui.painter().rect_filled(filled, 3.0, bar_color);
                                }
                            }

                            // Row 3: Size/Pct/Conn on left + Status/Speed/ETA on right
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                if task.status == TaskStatus::Completed {
                                    ui.label(
                                        RichText::new(format_size_mb(task.total_mb))
                                            .monospace()
                                            .size(11.0)
                                            .color(p.text_secondary),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} / {} ({:.1}%)",
                                            format_size_mb(task.downloaded_mb),
                                            format_size_mb(task.total_mb),
                                            pct
                                        ))
                                        .monospace()
                                        .size(11.0)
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
                                                .size(11.0)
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
                                                .size(11.0)
                                                .color(p.text_secondary),
                                            );
                                            if task.up_speed > 0.0 {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "↑ {}",
                                                        format_speed_mbps(task.up_speed)
                                                    ))
                                                    .monospace()
                                                    .size(11.0)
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
                                                .size(11.0)
                                                .color(p.sky),
                                            );
                                        }
                                        TaskStatus::Queued => {
                                            Frame::NONE
                                                .fill(p.bg_elevated)
                                                .corner_radius(CornerRadius::same(4))
                                                .inner_margin(Margin::symmetric(6, 1))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(t!("task_status_queued").as_ref())
                                                            .monospace()
                                                            .size(10.5)
                                                            .color(p.text_secondary),
                                                    );
                                                });
                                        }
                                        TaskStatus::Paused => {
                                            ui.label(
                                                RichText::new(t!("task_status_paused").as_ref())
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(p.amber),
                                            );
                                        }
                                        TaskStatus::Failed => {
                                            let msg = if task.error_msg.is_empty() {
                                                t!("task_status_failed_default").into_owned()
                                            } else {
                                                task.error_msg.clone()
                                            };
                                            ui.label(
                                                RichText::new(msg)
                                                    .monospace()
                                                    .strong()
                                                    .size(11.0)
                                                    .color(p.rose),
                                            );
                                        }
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
                                                .size(11.0)
                                                .color(p.text_secondary),
                                            );
                                            if task.seeding {
                                                Frame::NONE
                                                    .fill(p.alpha(p.emerald, 32))
                                                    .corner_radius(CornerRadius::same(4))
                                                    .inner_margin(Margin::symmetric(6, 1))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{} ↑ {} · {} {:.2}",
                                                                t!("task_seeding"),
                                                                format_speed_mbps(task.up_speed),
                                                                t!("task_share_ratio"),
                                                                task.share_ratio
                                                            ))
                                                            .monospace()
                                                            .size(10.5)
                                                            .color(p.emerald),
                                                        );
                                                    });
                                            }
                                        }
                                    }
                                });
                            });
                        },
                    );
                    body_rect = body_resp.response.rect;

                    // Right-side per-status action buttons (bounded compact height)
                    ui.allocate_ui_with_layout(
                        vec2(actions_width, 28.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                        let btn_sz = vec2(26.0, 26.0);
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
                            }
                            TaskStatus::Completed => {
                                let del_tip = if is_missing { t!("row_remove") } else { t!("row_delete") };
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
                                if task.proto.is_p2p() && !is_missing {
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
                        },
                    );
                });
            });

        // Row click ONLY covers middle body_rect so it NEVER steals clicks from action buttons or drag handle!
        let card_rect = frame_resp.response.rect;
        if body_rect.is_positive() {
            let row_sense = ui
                .interact(body_rect, card_id, Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.ctx().memory_mut(|m| m.data.insert_temp(card_id, row_sense.hovered()));
            if row_sense.clicked() && pending_action.is_none() && app.dragging_task_id.is_none() {
                pending_action = Some(RowAction::Select(task_id.clone()));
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
            let y = if is_top { card_rect.top() - 1.0 } else { card_rect.bottom() + 1.0 };
            let p0 = pos2(card_rect.left() + 6.0, y);
            let p1 = pos2(card_rect.right() - 6.0, y);
            ui.painter().line_segment([p0, p1], Stroke::new(2.5, p.sky_btn_hover));
            ui.painter().circle_filled(p0, 3.5, p.sky_btn_hover);
            ui.painter().circle_filled(p1, 3.5, p.sky_btn_hover);
            drop_target = Some((task_id.clone(), is_top));
        }

        ui.add_space(6.0);
    }

    // Floating drag ghost pill following cursor
    if let (Some(name), Some(pos)) = (dragged_label, pointer_pos) {
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("drag_ghost_pill"),
        ));
        let text = format!("⇅  {name}");
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(11.5), Color32::WHITE);
        let pill_rect = egui::Rect::from_min_size(
            pos + vec2(14.0, -14.0),
            galley.size() + vec2(18.0, 10.0),
        );
        painter.rect_filled(pill_rect, CornerRadius::same(8), p.sky_btn);
        painter.galley(pill_rect.min + vec2(9.0, 5.0), galley, Color32::WHITE);
    }

    // Complete drag-and-drop on pointer release
    if primary_released && let Some(drag_id) = app.dragging_task_id.take() {
        if let Some((target_id, insert_before)) = drop_target
            && let Some(moved_name) = reorder_task(&mut app.tasks, &drag_id, &target_id, insert_before)
        {
            app.save_tasks();
            app.toasts.push(format!("已调整任务顺序：{moved_name}"));
        }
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
            app.inspector_open = true;
        }
        RowAction::Prioritize(id) => {
            if let Some(name) = app.runtime.prioritize_task(&mut app.tasks, &id, &app.settings) {
                app.toasts.push(format!("已插队优先下载：{name}"));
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
                app.toasts.push(format!("已暂停：{name}"));
            }
        }
        RowAction::Resume(id) => {
            if let Some(task) = app.tasks.iter_mut().find(|t| t.id == id) {
                task.status = TaskStatus::Queued;
                task.error_msg.clear();
                let name = task.name.clone();
                app.reconcile_queue();
                app.save_tasks();
                app.toasts.push(format!("已重新加入队列：{name}"));
            }
        }
        RowAction::RemoveIncomplete(id) => {
            if let Some(pos) = app.tasks.iter().position(|t| t.id == id) {
                let removed = app.tasks.remove(pos);
                let part_path = removed.part_path();
                app.runtime.cancel_and_cleanup(&id, part_path);
                if app.selected_task_id.as_deref() == Some(id.as_str()) {
                    app.selected_task_id = app.tasks.first().map(|t| t.id.clone());
                }
                app.reconcile_queue();
                app.save_tasks();
                app.toasts
                    .push(format!("已移除任务并在后台清理临时文件：{}", removed.name));
            }
        }
        RowAction::ToggleSeed(id) => {
            if let Some(task) = app.tasks.iter_mut().find(|t| t.id == id) {
                task.seeding = !task.seeding;
                if !task.seeding {
                    task.up_speed = 0.0;
                }
                let seeding = task.seeding;
                let name = task.name.clone();
                app.runtime.set_bt_seeding(&id, seeding);
                app.save_tasks();
                let msg = if seeding {
                    format!("已开始做种：{name}")
                } else {
                    format!("已停止做种：{name}")
                };
                app.toasts.push(msg);
            }
        }
        RowAction::OpenFolder(id) => {
            if let Some(task) = app.tasks.iter().find(|t| t.id == id) {
                let opened = open_in_explorer(&task.path, task.file_missing);
                let msg = if task.file_missing {
                    format!("打开所在目录：{opened}")
                } else {
                    format!("定位文件：{opened}")
                };
                app.toasts.push(msg);
            }
        }
        RowAction::DeleteCompleted(id) => {
            if let Some(task) = app.tasks.iter().find(|t| t.id == id) {
                app.delete_modal = DeleteConfirmState::Single {
                    task_id: task.id.clone(),
                    task_name: task.name.clone(),
                    file_missing: task.file_missing,
                    delete_local_file: false,
                };
            }
        }
    }
}

pub fn proto_badge(ui: &mut Ui, p: &crate::theme::Palette, proto: Protocol) {
    let color = p.proto_color(proto);
    let label = match proto {
        Protocol::Http => t!("proto_http"),
        Protocol::Ftp => t!("proto_ftp"),
        Protocol::Bt => t!("proto_bt"),
        Protocol::Magnet => t!("proto_magnet"),
    };
    Frame::NONE
        .fill(p.alpha(color, 34))
        .stroke(Stroke::new(1.0, p.alpha(color, 85)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(label.as_ref()).monospace().size(10.0).strong().color(color));
        });
}
