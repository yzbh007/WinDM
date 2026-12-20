use egui::{Align2, Area, Color32, CornerRadius, Frame, Id, Margin, Order, RichText, Sense, Stroke, Window, vec2};
use rust_i18n::t;
use windm_core::{CompletedProtoFilter, DownloadingStatusFilter, TaskStatus};

use crate::app::{DeleteConfirmState, WinDmApp};
use crate::icons::{Icon, paint_icon};
use crate::theme::{font_size, px, px_i8};

pub fn show(app: &mut WinDmApp, ctx: &egui::Context, screen: egui::Rect) {
    let p = app.palette();

    // Modal backdrop
    Area::new(Id::unique("delete_confirm_backdrop"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 125));
            if resp.clicked() {
                app.delete_modal = DeleteConfirmState::Closed;
            }
        });

    let mut cancel = false;
    let mut confirm = false;

    Window::new("delete_confirm_modal_win")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .fixed_size(vec2(px(400.0), 0.0))
        .order(Order::Foreground)
        .frame(
            Frame::NONE
                .fill(p.bg_panel)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(px_i8(18))),
        )
        .show(ctx, |ui| {
            let (title, subtitle, chk_label, chk_disabled, confirm_label) = match &app.delete_modal {
                DeleteConfirmState::Single {
                    task_name,
                    file_missing,
                    ..
                } => (
                    if *file_missing {
                        t!("delete_title_missing").into_owned()
                    } else {
                        t!("delete_title_single").into_owned()
                    },
                    task_name.clone(),
                    if *file_missing {
                        t!("delete_chk_missing").into_owned()
                    } else {
                        t!("delete_chk_single").into_owned()
                    },
                    *file_missing,
                    t!("delete_confirm_btn").into_owned(),
                ),
                DeleteConfirmState::ClearCompleted { count, filter, .. } => {
                    let proto_label = match filter {
                        CompletedProtoFilter::All => None,
                        CompletedProtoFilter::Http => Some(t!("proto_http")),
                        CompletedProtoFilter::Ftp => Some(t!("proto_ftp")),
                        CompletedProtoFilter::Bt => Some(t!("proto_bt")),
                        CompletedProtoFilter::Magnet => Some(t!("proto_magnet")),
                    };
                    let (title, sub) = match &proto_label {
                        Some(scope) => (
                            t!("delete_title_clear_scoped", scope = scope.as_ref()).into_owned(),
                            t!("delete_clear_scoped_subtitle", scope = scope.as_ref()).into_owned(),
                        ),
                        None => (
                            t!("delete_title_clear").into_owned(),
                            t!("delete_clear_subtitle").into_owned(),
                        ),
                    };
                    (
                        title,
                        format!("{sub} ({count} {})", t!("delete_count_unit")),
                        t!("delete_chk_clear").into_owned(),
                        false,
                        format!("{} ({count} {})", t!("delete_clear_confirm_btn"), t!("delete_count_unit")),
                    )
                }
                DeleteConfirmState::ClearDownloading { count, filter } => {
                    let filter_label = match filter {
                        DownloadingStatusFilter::All => None,
                        DownloadingStatusFilter::Active => Some(t!("filter_active")),
                        DownloadingStatusFilter::Queued => Some(t!("filter_queued")),
                        DownloadingStatusFilter::Paused => Some(t!("filter_paused")),
                        DownloadingStatusFilter::Failed => Some(t!("filter_failed")),
                    };
                    let (title, sub, note) = match &filter_label {
                        Some(scope) => (
                            t!("delete_title_clear_downloading_scoped", scope = scope.as_ref()).into_owned(),
                            t!(
                                "delete_clear_downloading_scoped_subtitle",
                                scope = scope.as_ref()
                            )
                            .into_owned(),
                            t!("delete_clear_downloading_scoped_note", scope = scope.as_ref()).into_owned(),
                        ),
                        None => (
                            t!("delete_title_clear_downloading").into_owned(),
                            t!("delete_clear_downloading_subtitle").into_owned(),
                            t!("delete_clear_downloading_note").into_owned(),
                        ),
                    };
                    (
                        title,
                        format!("{sub} ({count} {})", t!("delete_count_unit")),
                        note,
                        false,
                        format!("{} ({count} {})", t!("delete_clear_confirm_btn"), t!("delete_count_unit")),
                    )
                }
                DeleteConfirmState::Closed => return,
            };

            ui.horizontal_top(|ui| {
                let (icon_box, _) = ui.allocate_exact_size(vec2(px(36.0), px(36.0)), Sense::hover());
                ui.painter()
                    .rect_filled(icon_box, CornerRadius::same(10), p.alpha(p.rose, 38));
                paint_icon(
                    ui.painter(),
                    egui::Rect::from_center_size(icon_box.center(), vec2(px(18.0), px(18.0))),
                    Icon::AlertTriangle,
                    p.rose,
                );
                ui.add_space(px(5.0));
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(title)
                            .strong()
                            .size(font_size::subheading())
                            .color(p.text_primary),
                    );
                    ui.add_space(px(3.0));
                    ui.label(
                        RichText::new(subtitle)
                            .size(font_size::button())
                            .color(p.text_secondary),
                    );
                });
            });

            ui.add_space(px(12.0));

            Frame::NONE
                .fill(p.bg_card)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(px_i8(12)))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add_enabled_ui(!chk_disabled, |ui| match &mut app.delete_modal {
                        DeleteConfirmState::Single { delete_local_file, .. } => {
                            ui.checkbox(delete_local_file, chk_label)
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                        }
                        DeleteConfirmState::ClearCompleted { delete_local_files, .. } => {
                            ui.checkbox(delete_local_files, chk_label)
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                        }
                        DeleteConfirmState::ClearDownloading { .. } => {
                            ui.label(
                                RichText::new(chk_label)
                                    .size(font_size::small())
                                    .color(p.text_secondary),
                            );
                        }
                        DeleteConfirmState::Closed => {}
                    });
                });

            ui.add_space(px(14.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let confirm_btn = egui::Button::new(
                    RichText::new(confirm_label)
                        .size(font_size::button())
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(p.rose)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(8))
                .min_size(vec2(px(80.0), px(30.0)));
                if ui.add(confirm_btn).clicked() {
                    confirm = true;
                }

                let cancel_btn = egui::Button::new(
                    RichText::new(t!("modal_cancel").as_ref())
                        .size(font_size::button())
                        .color(p.text_primary),
                )
                .fill(p.bg_card)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(8))
                .min_size(vec2(px(70.0), px(30.0)));
                if ui.add(cancel_btn).clicked() {
                    cancel = true;
                }
            });
        });

    if cancel {
        app.delete_modal = DeleteConfirmState::Closed;
        return;
    }

    if confirm {
        let state = std::mem::replace(&mut app.delete_modal, DeleteConfirmState::Closed);
        match state {
            DeleteConfirmState::Single {
                task_id,
                task_name,
                delete_local_file,
                ..
            } => {
                if let Some(t) = app.tasks.iter().find(|t| t.id == task_id) {
                    if t.proto.is_p2p() {
                        let cache_to_remove = t.torrent_cache_path.as_ref().and_then(|cp| {
                            let shared = app
                                .tasks
                                .iter()
                                .any(|other| other.id != task_id && other.torrent_cache_path.as_deref() == Some(cp.as_str()));
                            if shared { None } else { Some(cp.clone()) }
                        });
                        let file_names: Vec<String> = t.files.iter().map(|f| f.name.clone()).collect();
                        app.runtime.remove_bt_record(
                            &task_id,
                            delete_local_file,
                            t.path.clone(),
                            file_names,
                            app.settings.download_dir.clone(),
                            cache_to_remove,
                        );
                    } else if delete_local_file {
                        app.runtime.delete_local_files(vec![t.path.clone()]);
                    }
                }
                app.tasks.retain(|t| t.id != task_id);
                if app.selected_task_id.as_deref() == Some(task_id.as_str()) {
                    app.selected_task_id = app.tasks.first().map(|t| t.id.clone());
                }
                app.save_tasks();
                let msg = if delete_local_file {
                    format!("{}: {task_name}", t!("toast_deleted_with_file"))
                } else {
                    format!("{}: {task_name}", t!("toast_removed_record"))
                };
                app.toasts.push(msg);
            }
            DeleteConfirmState::ClearCompleted {
                count,
                filter,
                delete_local_files,
            } => {
                let mut direct_paths = Vec::new();
                let removed_ids: std::collections::HashSet<String> = app
                    .tasks
                    .iter()
                    .filter(|t| t.status == TaskStatus::Completed && filter.matches(t.proto))
                    .map(|t| t.id.clone())
                    .collect();
                for t in app
                    .tasks
                    .iter()
                    .filter(|t| removed_ids.contains(&t.id))
                {
                    if t.proto.is_p2p() {
                        let cache_to_remove = t.torrent_cache_path.as_ref().and_then(|cp| {
                            let still_used = app.tasks.iter().any(|other| {
                                !removed_ids.contains(&other.id)
                                    && other.torrent_cache_path.as_deref() == Some(cp.as_str())
                            });
                            if still_used { None } else { Some(cp.clone()) }
                        });
                        let file_names: Vec<String> = t.files.iter().map(|f| f.name.clone()).collect();
                        app.runtime.remove_bt_record(
                            &t.id,
                            delete_local_files,
                            t.path.clone(),
                            file_names,
                            app.settings.download_dir.clone(),
                            cache_to_remove,
                        );
                    } else if delete_local_files {
                        direct_paths.push(t.path.clone());
                    }
                }
                if !direct_paths.is_empty() {
                    app.runtime.delete_local_files(direct_paths);
                }
                app.tasks
                    .retain(|t| !(t.status == TaskStatus::Completed && filter.matches(t.proto)));
                if let Some(sel) = &app.selected_task_id
                    && !app.tasks.iter().any(|t| &t.id == sel)
                {
                    app.selected_task_id = app.tasks.first().map(|t| t.id.clone());
                }
                app.save_tasks();
                let msg = if delete_local_files {
                    format!("{} ({count})", t!("toast_cleared_with_files"))
                } else {
                    format!("{} ({count})", t!("toast_cleared_records"))
                };
                app.toasts.push(msg);
            }
            DeleteConfirmState::ClearDownloading { count, filter } => {
                let to_remove: Vec<(String, String)> = app
                    .tasks
                    .iter()
                    .filter(|t| filter.matches(t.status))
                    .map(|t| (t.id.clone(), t.part_path()))
                    .collect();
                for (id, part_path) in to_remove {
                    app.runtime.cancel_and_cleanup(&id, part_path);
                }
                app.tasks.retain(|t| !filter.matches(t.status));
                if let Some(sel) = &app.selected_task_id
                    && !app.tasks.iter().any(|t| &t.id == sel)
                {
                    app.selected_task_id = app.tasks.first().map(|t| t.id.clone());
                }
                app.save_tasks();
                app.toasts
                    .push(format!("{} ({count})", t!("toast_cleared_downloading")));
            }
            DeleteConfirmState::Closed => {}
        }
    }
}
