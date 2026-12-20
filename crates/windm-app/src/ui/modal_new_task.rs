use std::path::Path;
use std::time::Instant;

use egui::{
    Align, Align2, Area, Color32, CornerRadius, Frame, Id, Margin, Order, RichText, Sense, Stroke, TextEdit,
    Window, vec2,
};
use rust_i18n::t;
use windm_core::{
    BatchMode, DownloadingStatusFilter, FileEntry, NavView, Protocol, Task, TaskStatus, detect_protocol,
    expand_batch_urls, format_size_bytes, normalize_download_url,
};
use windm_engine_bt::{TorrentPreview, parse_magnet_uri_summary};
use windm_platform::{pick_folder, pick_torrent_file};

use crate::app::{NewTaskModalTab, UrlProbeState, WinDmApp};
use crate::icons::{Icon, country_display_name, icon_button, paint_country_flag, paint_icon};
use crate::runtime::UrlProbeResult;
use crate::theme::{font_size, px, px_i8};

pub fn show(app: &mut WinDmApp, ctx: &egui::Context, screen: egui::Rect) {
    let p = app.palette();

    // Modal backdrop
    Area::new(Id::unique("new_task_modal_backdrop"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 125));
            if resp.clicked() {
                app.new_task_modal.reset_form(&app.settings.download_dir);
            }
        });

    let mut close_requested = false;
    let mut download_now_requested = false;
    let mut download_later_requested = false;

    let batch_urls = if app.new_task_modal.tab == NewTaskModalTab::Batch {
        expand_batch_urls(&app.new_task_modal.batch)
    } else {
        Vec::new()
    };
    let has_batch_preview = app.new_task_modal.tab == NewTaskModalTab::Batch && !batch_urls.is_empty();

    let single_url_preview = app.new_task_modal.urls_text.trim();
    let single_detected = detect_protocol(single_url_preview);
    let single_has_multi_files = app.new_task_modal.tab == NewTaskModalTab::Single
        && matches!(
            &app.new_task_modal.single_probe.state,
            UrlProbeState::Ready(UrlProbeResult::Torrent(tp)) if tp.files.len() > 1
        );
    let torrent_has_multi_files = app.new_task_modal.tab == NewTaskModalTab::Torrent
        && app
            .new_task_modal
            .torrent_preview
            .as_ref()
            .is_some_and(|tp| tp.files.len() > 1);
    let active_torrent_name_len = match app.new_task_modal.tab {
        NewTaskModalTab::Torrent => app
            .new_task_modal
            .torrent_preview
            .as_ref()
            .map(|tp| tp.name.len())
            .unwrap_or(0),
        NewTaskModalTab::Single => match &app.new_task_modal.single_probe.state {
            UrlProbeState::Ready(UrlProbeResult::Torrent(tp)) => tp.name.len(),
            _ => 0,
        },
        NewTaskModalTab::Batch => 0,
    };
    let show_auth_section = match app.new_task_modal.tab {
        NewTaskModalTab::Torrent => false,
        NewTaskModalTab::Batch => true,
        NewTaskModalTab::Single => {
            !matches!(single_detected, Some(Protocol::Magnet))
                && !matches!(
                    &app.new_task_modal.single_probe.state,
                    UrlProbeState::Ready(UrlProbeResult::Torrent(_))
                )
        }
    };

    let modal_w = px(620.0);
    let mut modal_h = px(345.0);
    if !show_auth_section {
        modal_h -= px(36.0);
    }
    let active_probe_failed_long = match app.new_task_modal.tab {
        NewTaskModalTab::Single => {
            matches!(&app.new_task_modal.single_probe.state, UrlProbeState::Failed(e) if e.len() > 48)
        }
        NewTaskModalTab::Batch => {
            matches!(&app.new_task_modal.batch_probe.state, UrlProbeState::Failed(e) if e.len() > 48)
        }
        NewTaskModalTab::Torrent => false,
    };
    if active_probe_failed_long {
        modal_h += px(16.0);
    }
    if app.new_task_modal.submit_error.is_some() {
        modal_h += px(42.0);
    }
    if show_auth_section && app.new_task_modal.use_auth {
        modal_h += px(32.0);
    }
    if has_batch_preview {
        modal_h += px(120.0);
    }
    if single_has_multi_files || torrent_has_multi_files {
        modal_h += px(152.0);
    } else if (app.new_task_modal.tab == NewTaskModalTab::Torrent
        && app.new_task_modal.torrent_preview.is_some())
        || (app.new_task_modal.tab == NewTaskModalTab::Single
            && matches!(
                &app.new_task_modal.single_probe.state,
                UrlProbeState::Ready(UrlProbeResult::Torrent(_))
            ))
    {
        modal_h += px(26.0);
    }
    let torrent_path_extra_lines = if app.new_task_modal.tab == NewTaskModalTab::Torrent {
        app.new_task_modal
            .torrent_file_path
            .as_ref()
            .map(|p| (p.chars().count() / 46).min(3))
            .unwrap_or(0)
    } else {
        0
    };
    if active_torrent_name_len > 62 {
        modal_h += px(20.0);
    }
    if torrent_path_extra_lines > 0 {
        modal_h += px(18.0) * torrent_path_extra_lines as f32;
    }
    let modal_pos = egui::pos2(
        screen.center().x - modal_w * 0.5,
        (screen.center().y - modal_h * 0.5).max(screen.top() + px(24.0)),
    );

    let mut can_submit = false;
    let margin = px_i8(14);
    Window::new("new_task_modal_win")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .fixed_pos(modal_pos)
        .fixed_size(vec2(modal_w, modal_h))
        .order(Order::Foreground)
        .frame(
            Frame::NONE
                .fill(p.bg_panel)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(margin)),
        )
        .show(ctx, |ui| {
            let inner_w = (modal_w - margin as f32 * 2.0).max(200.0);
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.spacing_mut().item_spacing.y = px(6.0);

            // Header row: DownloadCloud Icon + Title + Single/Batch Tabs + Close
            ui.allocate_ui_with_layout(
                vec2(inner_w, px(28.0)),
                egui::Layout::left_to_right(Align::Center),
                |ui| {
                let (cloud_r, _) = ui.allocate_exact_size(vec2(px(18.0), px(18.0)), Sense::hover());
                paint_icon(ui.painter(), cloud_r, Icon::DownloadCloud, p.sky);
                ui.label(
                    RichText::new(t!("modal_new_title").as_ref())
                        .strong()
                        .size(font_size::subheading())
                        .color(p.text_primary),
                );
                ui.add_space(px(10.0));

                Frame::NONE
                    .fill(p.bg_elevated)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(px_i8(3)))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (tab, key) in [
                                (NewTaskModalTab::Single, "modal_tab_single"),
                                (NewTaskModalTab::Torrent, "modal_tab_torrent"),
                                (NewTaskModalTab::Batch, "modal_tab_batch"),
                            ] {
                                let active = app.new_task_modal.tab == tab;
                                let btn = egui::Button::new(
                                    RichText::new(t!(key).as_ref())
                                        .size(font_size::button())
                                        .strong()
                                        .color(if active { p.sky } else { p.text_muted }),
                                )
                                .fill(if active { p.bg_panel } else { Color32::TRANSPARENT })
                                .stroke(if active {
                                    Stroke::new(1.2, p.sky)
                                } else {
                                    Stroke::NONE
                                })
                                .corner_radius(CornerRadius::same(6));
                                if ui.add(btn).clicked() {
                                    app.new_task_modal.tab = tab;
                                }
                            }
                        });
                    });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(
                        ui,
                        Icon::X,
                        vec2(px(26.0), px(26.0)),
                        p.text_muted,
                        p.text_primary,
                        Color32::TRANSPARENT,
                        p.bg_elevated,
                        &t!("modal_cancel"),
                    )
                    .clicked()
                    {
                        close_requested = true;
                    }
                });
                },
            );

            let (sep_r, _) = ui.allocate_exact_size(vec2(inner_w, 1.0), Sense::hover());
            crate::theme::paint_h_divider(ui.painter(), sep_r.left(), sep_r.right(), sep_r.top(), p.border);

            // Tab body: compact layout with identical spacing across both tabs
            match app.new_task_modal.tab {
                NewTaskModalTab::Single => {
                    // Auto-redirect if the user pastes a local `.torrent` path into the URL input
                    let raw_trimmed = app.new_task_modal.urls_text.trim().to_string();
                    let norm_check = normalize_download_url(&raw_trimmed);
                    if !norm_check.contains("://")
                        && norm_check.to_ascii_lowercase().ends_with(".torrent")
                        && Path::new(&norm_check).is_file()
                    {
                        app.new_task_modal.urls_text.clear();
                        app.new_task_modal.reset_single_probe();
                        app.new_task_modal.load_local_torrent_file(norm_check);
                    }

                    let single_url = app.new_task_modal.urls_text.trim().to_string();
                    let detected = detect_protocol(&single_url);
                    let detected_badge = match detected {
                        Some(Protocol::Http) => {
                            if matches!(
                                &app.new_task_modal.single_probe.state,
                                UrlProbeState::Ready(UrlProbeResult::Torrent(_))
                            ) {
                                Some("BT")
                            } else {
                                Some("HTTP/S")
                            }
                        }
                        Some(Protocol::Ftp) => Some("FTP"),
                        Some(Protocol::Bt) => Some("BT"),
                        Some(Protocol::Magnet) => Some("Magnet"),
                        None => None,
                    };

                    let should_probe = is_valid_download_url(&single_url)
                        && matches!(
                            detected,
                            Some(Protocol::Http | Protocol::Ftp | Protocol::Bt | Protocol::Magnet)
                        );
                    if should_probe {
                        if app.new_task_modal.single_probe.target_url != single_url {
                            app.new_task_modal.single_probe.target_url = single_url.clone();
                            app.new_task_modal.single_probe.last_edit = Some(Instant::now());
                            app.new_task_modal.single_probe.state = UrlProbeState::Idle;

                            // Auto-populate inline credentials (e.g. ftp://user:pass@host/file)
                            if matches!(detected, Some(Protocol::Http | Protocol::Ftp))
                                && let Ok(parsed) = url::Url::parse(&normalize_download_url(&single_url))
                            {
                                let u = parsed.username();
                                let pw = parsed.password().unwrap_or("");
                                if !u.is_empty() || !pw.is_empty() {
                                    app.new_task_modal.use_auth = true;
                                    app.new_task_modal.auth_user = u.to_string();
                                    app.new_task_modal.auth_pass = pw.to_string();
                                }
                            }
                        }
                    } else if !app.new_task_modal.single_probe.target_url.is_empty() {
                        app.new_task_modal.reset_single_probe();
                    }

                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), px(18.0)),
                        egui::Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new(t!("modal_url_label").as_ref())
                                    .size(font_size::small())
                                    .color(p.text_secondary),
                            );
                            if let Some(proto_name) = detected_badge {
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    Frame::NONE
                                        .fill(p.bg_elevated)
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::symmetric(px_i8(6), px_i8(1)))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(proto_name)
                                                    .monospace()
                                                    .size(font_size::badge())
                                                    .color(p.text_secondary),
                                            );
                                        });
                                });
                            }
                        },
                    );

                    let url_hint = t!("modal_url_placeholder");
                    egui::ScrollArea::vertical()
                        .id_salt("new_task_url_scroll")
                        .max_height(px(84.0))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            if ui
                                .add(
                                    TextEdit::multiline(&mut app.new_task_modal.urls_text)
                                        .desired_rows(3)
                                        .desired_width(f32::INFINITY)
                                        .font(egui::TextStyle::Monospace)
                                        .hint_text(url_hint.as_ref()),
                                )
                                .changed()
                            {
                                app.new_task_modal.urls_text.retain(|c| c != '\r' && c != '\n');
                            }
                        });

                    render_probe_info_card(
                        &mut app.new_task_modal.single_probe.state,
                        app.settings.language,
                        ui,
                        &p,
                        should_probe,
                        detected == Some(Protocol::Magnet),
                        &single_url,
                    );
                }
                NewTaskModalTab::Torrent => {
                    let picked_path = app.new_task_modal.torrent_file_path.clone();
                    if let Some(path) = picked_path {
                        let size_label = format_size_bytes(app.new_task_modal.torrent_file_size);

                        Frame::NONE
                            .fill(p.bg_card)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(px_i8(10), px_i8(8)))
                            .show(ui, |ui| {
                                let row_w = ui.available_width();
                                ui.set_width(row_w);
                                let right_w = px(98.0);
                                let left_w = (row_w - right_w - px(26.0)).max(px(160.0));
                                ui.horizontal_top(|ui| {
                                    let (ic_r, _) = ui.allocate_exact_size(
                                        vec2(px(16.0), px(18.0)),
                                        Sense::hover(),
                                    );
                                    paint_icon(
                                        ui.painter(),
                                        egui::Rect::from_center_size(ic_r.center(), vec2(px(16.0), px(16.0))),
                                        Icon::DownloadCloud,
                                        p.sky,
                                    );

                                    ui.allocate_ui_with_layout(
                                        vec2(left_w, 0.0),
                                        egui::Layout::top_down(Align::LEFT),
                                        |ui| {
                                            ui.set_max_width(left_w);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!("{path}  ({size_label})"))
                                                        .strong()
                                                        .size(font_size::small())
                                                        .color(p.text_primary),
                                                )
                                                .wrap(),
                                            );
                                        },
                                    );

                                    ui.allocate_ui_with_layout(
                                        vec2(right_w, px(24.0)),
                                        egui::Layout::right_to_left(Align::Center),
                                        |ui| {
                                            if icon_button(
                                                ui,
                                                Icon::X,
                                                vec2(px(22.0), px(22.0)),
                                                p.text_muted,
                                                p.rose,
                                                Color32::TRANSPARENT,
                                                p.bg_elevated,
                                                &t!("modal_torrent_clear"),
                                            )
                                            .clicked()
                                            {
                                                app.new_task_modal.clear_local_torrent();
                                            }

                                            let change_btn = egui::Button::new(
                                                RichText::new(t!("modal_torrent_change").as_ref())
                                                    .size(font_size::small())
                                                    .color(p.sky),
                                            )
                                            .fill(p.alpha(p.sky, 22))
                                            .stroke(Stroke::NONE)
                                            .corner_radius(CornerRadius::same(5));
                                            if ui.add(change_btn).clicked()
                                                && let Some(new_path) =
                                                    pick_torrent_file(Some(&app.settings.download_dir))
                                            {
                                                app.new_task_modal.load_local_torrent_file(new_path);
                                            }
                                        },
                                    );
                                });
                            });

                        if let Some(err) = &app.new_task_modal.torrent_error {
                            Frame::NONE
                                .fill(p.bg_card)
                                .stroke(Stroke::new(1.0, p.rose))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(px_i8(10), px_i8(8)))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(err.as_str())
                                                .size(font_size::small())
                                                .color(p.rose),
                                        )
                                        .wrap(),
                                    );
                                });
                        } else if let Some(preview) = &mut app.new_task_modal.torrent_preview {
                            render_torrent_preview_card(preview, ui, &p, "local_torrent_files_scroll");
                        }
                    } else {
                        // Dashed Drop Zone for picking or dragging a .torrent file
                        let drop_h = px(130.0);
                        let (drop_rect, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), drop_h),
                            Sense::click(),
                        );
                        let hovered = resp.hovered();
                        let stroke_color = if hovered { p.sky } else { p.border };
                        let fill_color = if hovered {
                            p.alpha(p.sky, 16)
                        } else {
                            p.bg_card
                        };
                        ui.painter().rect(
                            drop_rect,
                            CornerRadius::same(10),
                            fill_color,
                            Stroke::new(1.5, stroke_color),
                            egui::StrokeKind::Inside,
                        );
                        let icon_rect = egui::Rect::from_center_size(
                            egui::pos2(drop_rect.center().x, drop_rect.center().y - px(18.0)),
                            vec2(px(28.0), px(28.0)),
                        );
                        paint_icon(
                            ui.painter(),
                            icon_rect,
                            Icon::DownloadCloud,
                            if hovered { p.sky } else { p.text_muted },
                        );
                        ui.painter().text(
                            egui::pos2(drop_rect.center().x, drop_rect.center().y + px(12.0)),
                            Align2::CENTER_CENTER,
                            t!("modal_torrent_drop_title").as_ref(),
                            egui::FontId::proportional(font_size::button()),
                            if hovered { p.sky } else { p.text_primary },
                        );
                        ui.painter().text(
                            egui::pos2(drop_rect.center().x, drop_rect.center().y + px(32.0)),
                            Align2::CENTER_CENTER,
                            t!("modal_torrent_drop_sub").as_ref(),
                            egui::FontId::proportional(font_size::small()),
                            p.text_muted,
                        );
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                            && let Some(new_path) = pick_torrent_file(Some(&app.settings.download_dir))
                        {
                            app.new_task_modal.load_local_torrent_file(new_path);
                        }
                    }
                }
                NewTaskModalTab::Batch => {
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), px(18.0)),
                        egui::Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(t!("modal_batch_hint").as_ref())
                                        .size(font_size::small())
                                        .color(p.text_muted),
                                )
                                .wrap(),
                            );
                        },
                    );

                    let tpl_w = ui.available_width();
                    centered_singleline_edit(
                        ui,
                        &p,
                        &mut app.new_task_modal.batch.template,
                        tpl_w,
                        px(28.0),
                        Align2::LEFT_CENTER,
                        Some("https://example.com/files/pack_*.zip"),
                        None,
                    );

                    if let Some(first_batch) = batch_urls.first()
                        && is_valid_batch_url(first_batch)
                    {
                        if app.new_task_modal.batch_probe.target_url != *first_batch {
                            app.new_task_modal.batch_probe.target_url = first_batch.clone();
                            app.new_task_modal.batch_probe.last_edit = Some(Instant::now());
                            app.new_task_modal.batch_probe.state = UrlProbeState::Idle;
                        }
                    } else if !app.new_task_modal.batch_probe.target_url.is_empty() {
                        app.new_task_modal.reset_batch_probe();
                    }

                    // GroupBox: Replace wildcard (*) with
                    Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(px_i8(10), px_i8(8)))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = px(4.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(t!("modal_batch_replace_title").as_ref())
                                        .strong()
                                        .size(font_size::button())
                                        .color(p.text_primary),
                                );
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} {} {}",
                                            t!("modal_batch_count_prefix"),
                                            batch_urls.len(),
                                            t!("modal_batch_count_suffix")
                                        ))
                                        .monospace()
                                        .size(font_size::small())
                                        .color(p.sky),
                                    );
                                });
                            });

                            ui.horizontal(|ui| {
                                ui.radio_value(
                                    &mut app.new_task_modal.batch.mode,
                                    BatchMode::Number,
                                    t!("modal_batch_type_number").as_ref(),
                                );
                                ui.add_space(12.0);
                                ui.radio_value(
                                    &mut app.new_task_modal.batch.mode,
                                    BatchMode::Alpha,
                                    t!("modal_batch_type_alpha").as_ref(),
                                );
                            });

                            match app.new_task_modal.batch.mode {
                                BatchMode::Number => {
                                    ui.horizontal(|ui| {
                                        ui.label(t!("modal_batch_from").as_ref());
                                        let from_resp = centered_singleline_edit(
                                            ui,
                                            &p,
                                            &mut app.new_task_modal.num_from_text,
                                            px(62.0),
                                            px(26.0),
                                            Align2::CENTER_CENTER,
                                            None,
                                            None,
                                        );
                                        if from_resp.changed() {
                                            app.new_task_modal.num_from_text.retain(|c| c.is_ascii_digit());
                                            if let Ok(v) = app.new_task_modal.num_from_text.parse::<u32>() {
                                                let clamped = v.min(9999);
                                                app.new_task_modal.batch.num_from = clamped;
                                                if clamped != v {
                                                    app.new_task_modal.num_from_text = clamped.to_string();
                                                }
                                            } else if app.new_task_modal.num_from_text.is_empty() {
                                                app.new_task_modal.batch.num_from = 0;
                                            }
                                        } else if from_resp.lost_focus()
                                            && app.new_task_modal.num_from_text.is_empty()
                                        {
                                            app.new_task_modal.num_from_text = "0".to_string();
                                        }

                                        ui.add_space(10.0);
                                        ui.label(t!("modal_batch_to").as_ref());
                                        let to_resp = centered_singleline_edit(
                                            ui,
                                            &p,
                                            &mut app.new_task_modal.num_to_text,
                                            px(62.0),
                                            px(26.0),
                                            Align2::CENTER_CENTER,
                                            None,
                                            None,
                                        );
                                        if to_resp.changed() {
                                            app.new_task_modal.num_to_text.retain(|c| c.is_ascii_digit());
                                            if let Ok(v) = app.new_task_modal.num_to_text.parse::<u32>() {
                                                let clamped = v.min(9999);
                                                app.new_task_modal.batch.num_to = clamped;
                                                if clamped != v {
                                                    app.new_task_modal.num_to_text = clamped.to_string();
                                                }
                                            } else if app.new_task_modal.num_to_text.is_empty() {
                                                app.new_task_modal.batch.num_to = 0;
                                            }
                                        } else if to_resp.lost_focus()
                                            && app.new_task_modal.num_to_text.is_empty()
                                        {
                                            app.new_task_modal.num_to_text = "0".to_string();
                                        }

                                        ui.add_space(10.0);
                                        ui.label(t!("modal_batch_len").as_ref());
                                        let width_resp = centered_singleline_edit(
                                            ui,
                                            &p,
                                            &mut app.new_task_modal.num_width_text,
                                            px(46.0),
                                            px(26.0),
                                            Align2::CENTER_CENTER,
                                            None,
                                            None,
                                        );
                                        if width_resp.changed() {
                                            app.new_task_modal.num_width_text.retain(|c| c.is_ascii_digit());
                                            if let Ok(v) = app.new_task_modal.num_width_text.parse::<usize>() {
                                                if v == 0 {
                                                    app.new_task_modal.batch.num_width = 1;
                                                } else {
                                                    let clamped = v.clamp(1, 10);
                                                    app.new_task_modal.batch.num_width = clamped;
                                                    if clamped != v {
                                                        app.new_task_modal.num_width_text = clamped.to_string();
                                                    }
                                                }
                                            } else if app.new_task_modal.num_width_text.is_empty() {
                                                app.new_task_modal.batch.num_width = 1;
                                            }
                                        } else if width_resp.lost_focus() {
                                            let clamped = app
                                                .new_task_modal
                                                .num_width_text
                                                .parse::<usize>()
                                                .unwrap_or(1)
                                                .clamp(1, 10);
                                            app.new_task_modal.batch.num_width = clamped;
                                            app.new_task_modal.num_width_text = clamped.to_string();
                                        }
                                    });
                                }
                                BatchMode::Alpha => {
                                    ui.horizontal(|ui| {
                                        ui.label(t!("modal_batch_from").as_ref());
                                        if centered_singleline_edit(
                                            ui,
                                            &p,
                                            &mut app.new_task_modal.batch.alpha_from,
                                            px(48.0),
                                            px(26.0),
                                            Align2::CENTER_CENTER,
                                            None,
                                            Some(1),
                                        )
                                        .changed()
                                        {
                                            app.new_task_modal
                                                .batch
                                                .alpha_from
                                                .retain(|c| c.is_ascii_alphabetic());
                                        }
                                        ui.add_space(10.0);
                                        ui.label(t!("modal_batch_to").as_ref());
                                        if centered_singleline_edit(
                                            ui,
                                            &p,
                                            &mut app.new_task_modal.batch.alpha_to,
                                            px(48.0),
                                            px(26.0),
                                            Align2::CENTER_CENTER,
                                            None,
                                            Some(1),
                                        )
                                        .changed()
                                        {
                                            app.new_task_modal
                                                .batch
                                                .alpha_to
                                                .retain(|c| c.is_ascii_alphabetic());
                                        }
                                        ui.add_space(10.0);
                                        ui.checkbox(
                                            &mut app.new_task_modal.batch.case_sensitive,
                                            t!("modal_batch_case").as_ref(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    });
                                }
                            }

                            if !batch_urls.is_empty() {
                                ui.add_space(px(2.0));
                                let (sep_r, _) =
                                    ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                                crate::theme::paint_h_divider(
                                    ui.painter(),
                                    sep_r.left(),
                                    sep_r.right(),
                                    sep_r.top(),
                                    p.border,
                                );
                                ui.add_space(px(2.0));
                                let first = batch_urls.first().cloned().unwrap_or_default();
                                let second = batch_urls
                                    .get(1)
                                    .cloned()
                                    .unwrap_or_else(|| t!("modal_preview_only_one").into_owned());
                                let last = batch_urls.last().cloned().unwrap_or_default();

                                preview_line(ui, &p, &t!("modal_preview_first"), &first);
                                preview_line(ui, &p, &t!("modal_preview_second"), &second);
                                preview_line(ui, &p, &t!("modal_preview_last"), &last);
                                ui.add_space(px(2.0));
                                render_probe_info_card(
                                    &mut app.new_task_modal.batch_probe.state,
                                    app.settings.language,
                                    ui,
                                    &p,
                                    is_valid_batch_url(&first),
                                    false,
                                    &first,
                                );
                            }
                        });
                }
            }

            // Shared GroupBox: Authorization (hidden for BT/Magnet tabs)
            if show_auth_section {
            Frame::NONE
                .fill(p.bg_card)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(px_i8(10), px_i8(6)))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.checkbox(&mut app.new_task_modal.use_auth, t!("modal_auth_enable").as_ref())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if app.new_task_modal.use_auth {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(t!("modal_auth_user").as_ref())
                                    .size(font_size::small())
                                    .color(p.text_muted),
                            );
                            centered_singleline_edit(
                                ui,
                                &p,
                                &mut app.new_task_modal.auth_user,
                                px(180.0),
                                px(26.0),
                                Align2::LEFT_CENTER,
                                Some(t!("modal_auth_user_hint").as_ref()),
                                None,
                            );
                            ui.add_space(px(10.0));
                            ui.label(
                                RichText::new(t!("modal_auth_pass").as_ref())
                                    .size(font_size::small())
                                    .color(p.text_muted),
                            );
                            centered_singleline_edit_password(
                                ui,
                                &p,
                                &mut app.new_task_modal.auth_pass,
                                px(180.0),
                                px(26.0),
                                "••••••••",
                            );
                        });
                    }
                });
            }

            // Shared Save Directory + Browse + Live Disk Free Space
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t!("modal_save_dir").as_ref())
                        .strong()
                        .size(font_size::small())
                        .color(p.text_secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{}: {} ({}:)",
                            t!("modal_free_space"),
                            app.new_task_modal.save_dir_disk.formatted_free,
                            app.new_task_modal.save_dir_disk.drive_label
                        ))
                        .monospace()
                        .size(font_size::small())
                        .color(p.emerald),
                    );
                });
            });
            ui.horizontal(|ui| {
                let dir_w = (ui.available_width() - px(96.0)).max(px(220.0));
                if centered_singleline_edit(
                    ui,
                    &p,
                    &mut app.new_task_modal.save_dir,
                    dir_w,
                    px(28.0),
                    Align2::LEFT_CENTER,
                    None,
                    None,
                )
                .changed()
                {
                    app.new_task_modal.refresh_disk_info();
                }
                if ui
                    .add_sized(vec2(px(86.0), px(28.0)), egui::Button::new(t!("modal_browse_dir").as_ref()))
                    .clicked()
                    && let Some(picked) = pick_folder(Some(&app.new_task_modal.save_dir))
                {
                    app.new_task_modal.save_dir = picked;
                    app.new_task_modal.refresh_disk_info();
                }
            });

            // Absorb any minor height difference above the bottom divider + button bar so both tabs stay flush
            let has_submit_error = app.new_task_modal.submit_error.is_some();
            let footer_reserve = if has_submit_error { px(84.0) } else { px(42.0) };
            let rem_h = (ui.available_height() - footer_reserve).max(0.0);
            if rem_h > 0.0 {
                ui.add_space(rem_h);
            }

            if let Some(err_msg) = &app.new_task_modal.submit_error {
                Frame::new()
                    .fill(p.alpha(p.rose, 22))
                    .stroke(Stroke::new(1.0, p.alpha(p.rose, 95)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(px_i8(10), px_i8(7)))
                    .show(ui, |ui| {
                        ui.set_width(inner_w - px(22.0));
                        ui.horizontal(|ui| {
                            let (ico_r, _) = ui.allocate_exact_size(vec2(px(14.0), px(14.0)), Sense::hover());
                            paint_icon(ui.painter(), ico_r, Icon::AlertTriangle, p.rose);
                            ui.add_space(px(4.0));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(err_msg)
                                        .size(font_size::small())
                                        .color(p.rose),
                                )
                                .wrap(),
                            );
                        });
                    });
                ui.add_space(px(6.0));
            }

            let (footer_sep_r, _) = ui.allocate_exact_size(vec2(inner_w, 1.0), Sense::hover());
            crate::theme::paint_h_divider(
                ui.painter(),
                footer_sep_r.left(),
                footer_sep_r.right(),
                footer_sep_r.top(),
                p.border,
            );
            ui.add_space(px(2.0));

            // Footer buttons
            can_submit = match app.new_task_modal.tab {
                NewTaskModalTab::Single => {
                    let single_url = app.new_task_modal.urls_text.trim();
                    let url_ok = is_valid_download_url(single_url);
                    let detected = detect_protocol(single_url);
                    let probe_ok = match detected {
                        Some(Protocol::Http | Protocol::Ftp | Protocol::Bt) => {
                            app.new_task_modal.single_probe.target_url == single_url
                                && match &app.new_task_modal.single_probe.state {
                                    UrlProbeState::Ready(UrlProbeResult::Direct { .. }) => true,
                                    UrlProbeState::Ready(UrlProbeResult::Torrent(tp)) => {
                                        tp.files.is_empty() || tp.files.iter().any(|f| f.selected)
                                    }
                                    _ => false,
                                }
                        }
                        Some(Protocol::Magnet) => match &app.new_task_modal.single_probe.state {
                            UrlProbeState::Ready(UrlProbeResult::Torrent(tp))
                                if app.new_task_modal.single_probe.target_url == single_url =>
                            {
                                tp.files.is_empty() || tp.files.iter().any(|f| f.selected)
                            }
                            _ => true,
                        },
                        None => false,
                    };
                    url_ok && probe_ok
                }
                NewTaskModalTab::Torrent => app
                    .new_task_modal
                    .torrent_preview
                    .as_ref()
                    .is_some_and(|tp| tp.files.is_empty() || tp.files.iter().any(|f| f.selected)),
                NewTaskModalTab::Batch => {
                    !batch_urls.is_empty()
                        && is_valid_batch_url(&batch_urls[0])
                        && app.new_task_modal.batch_probe.target_url == batch_urls[0]
                        && matches!(
                            app.new_task_modal.batch_probe.state,
                            UrlProbeState::Ready(UrlProbeResult::Direct { .. })
                        )
                }
            };

            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let now_btn = egui::Button::new(
                    RichText::new(t!("modal_download_now").as_ref())
                        .size(font_size::button())
                        .strong()
                        .color(if can_submit { Color32::WHITE } else { p.text_muted }),
                )
                .fill(if can_submit { p.sky_btn } else { p.bg_elevated })
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(8))
                .min_size(vec2(px(88.0), px(30.0)));
                if ui.add_enabled(can_submit, now_btn).clicked() {
                    download_now_requested = true;
                }

                let later_btn = egui::Button::new(
                    RichText::new(t!("modal_download_later").as_ref())
                        .size(font_size::button())
                        .color(if can_submit { p.text_primary } else { p.text_muted }),
                )
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(8))
                .min_size(vec2(px(88.0), px(30.0)));
                if ui.add_enabled(can_submit, later_btn).clicked() {
                    download_later_requested = true;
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
                    close_requested = true;
                }
            });
        });

    if close_requested {
        app.new_task_modal.reset_form(&app.settings.download_dir);
    }

    if (download_now_requested || download_later_requested) && can_submit {
        app.new_task_modal.submit_error = None;
        let start_immediately = download_now_requested;
        let save_dir = if app.new_task_modal.save_dir.trim().is_empty() {
            app.settings.download_dir.clone()
        } else {
            app.new_task_modal.save_dir.trim().to_string()
        };
        let use_auth = app.new_task_modal.use_auth;
        let auth_user = app.new_task_modal.auth_user.clone();
        let auth_pass = app.new_task_modal.auth_pass.clone();

        match app.new_task_modal.tab {
            NewTaskModalTab::Single => {
                let raw_u = app.new_task_modal.urls_text.trim().to_string();
                if raw_u.is_empty() {
                    app.toasts.push(t!("toast_enter_url").as_ref());
                    return;
                }
                let u = normalize_download_url(&raw_u);
                let id = app.runtime.next_task_id();
                let mut task = Task::new_queued_from_url(
                    id,
                    &u,
                    &save_dir,
                    &app.settings,
                    use_auth,
                    auth_user.clone(),
                    auth_pass.clone(),
                );
                if let UrlProbeState::Ready(probe_res) = &app.new_task_modal.single_probe.state
                    && app.new_task_modal.single_probe.target_url == raw_u
                {
                    match probe_res {
                        UrlProbeResult::Direct {
                            country_code,
                            latency_ms,
                            ..
                        } => {
                            task.server_country_code = country_code.clone();
                            task.server_latency_ms = Some(*latency_ms);
                        }
                        UrlProbeResult::Torrent(tp) => {
                            let keep_magnet = task.proto == Protocol::Magnet;
                            apply_torrent_preview_to_task(&mut task, tp, &save_dir, keep_magnet);
                        }
                    }
                }
                if task.proto.is_p2p() && task.bt_info_hash.is_none() {
                    task.bt_info_hash = extract_task_info_hash(&task);
                }
                if let Some(ref hash) = task.bt_info_hash {
                    match check_duplicate_bt_task(
                        &app.tasks,
                        hash,
                        app.settings.file_conflict_policy,
                    ) {
                        BtDuplicateCheck::BlockedActive => {
                            app.new_task_modal.submit_error =
                                Some(format!("{}: {}", t!("toast_duplicate_bt_task"), task.name));
                            return;
                        }
                        BtDuplicateCheck::SkippedExisting => {
                            app.new_task_modal.submit_error =
                                Some(format!("{}: {}", t!("toast_skipped_existing"), task.name));
                            return;
                        }
                        BtDuplicateCheck::Allow { stale_task_ids } => {
                            app.runtime.release_bt_handles_sync(&stale_task_ids);
                        }
                    }
                }
                if !crate::runtime::resolve_task_file_conflict(
                    &mut task,
                    &app.tasks,
                    app.settings.file_conflict_policy,
                ) {
                    app.new_task_modal.submit_error =
                        Some(format!("{}: {}", t!("toast_skipped_existing"), task.name));
                    return;
                } else {
                    if !start_immediately {
                        task.status = TaskStatus::Paused;
                    }
                    app.tasks.push(task);
                    app.toasts.push(format!("{} (1)", t!("toast_added_tasks")));
                }
            }
            NewTaskModalTab::Torrent => {
                let Some(tp) = app.new_task_modal.torrent_preview.clone() else {
                    return;
                };
                if !tp.info_hash.is_empty() {
                    match check_duplicate_bt_task(
                        &app.tasks,
                        &tp.info_hash,
                        app.settings.file_conflict_policy,
                    ) {
                        BtDuplicateCheck::BlockedActive => {
                            app.new_task_modal.submit_error =
                                Some(format!("{}: {}", t!("toast_duplicate_bt_task"), tp.name));
                            return;
                        }
                        BtDuplicateCheck::SkippedExisting => {
                            app.new_task_modal.submit_error =
                                Some(format!("{}: {}", t!("toast_skipped_existing"), tp.name));
                            return;
                        }
                        BtDuplicateCheck::Allow { stale_task_ids } => {
                            app.runtime.release_bt_handles_sync(&stale_task_ids);
                        }
                    }
                }
                let source_path = app
                    .new_task_modal
                    .torrent_file_path
                    .clone()
                    .unwrap_or_else(|| tp.name.clone());
                let id = app.runtime.next_task_id();
                let mut task = Task::new_queued_from_url(
                    id,
                    &source_path,
                    &save_dir,
                    &app.settings,
                    false,
                    String::new(),
                    String::new(),
                );
                apply_torrent_preview_to_task(&mut task, &tp, &save_dir, false);
                if !start_immediately {
                    task.status = TaskStatus::Paused;
                }
                app.tasks.push(task);
                app.toasts.push(format!("{} (1)", t!("toast_added_tasks")));
            }
            NewTaskModalTab::Batch => {
                let urls: Vec<String> = expand_batch_urls(&app.new_task_modal.batch)
                    .into_iter()
                    .map(|u| normalize_download_url(&u))
                    .collect();
                if urls.is_empty() {
                    app.new_task_modal.submit_error = Some(t!("toast_batch_no_match").into_owned());
                    return;
                }
                let mut added_count = 0usize;
                let mut last_skip_err: Option<String> = None;
                for u in &urls {
                    let id = app.runtime.next_task_id();
                    let mut task = Task::new_queued_from_url(
                        id,
                        u,
                        &save_dir,
                        &app.settings,
                        use_auth,
                        auth_user.clone(),
                        auth_pass.clone(),
                    );
                    if task.proto.is_p2p() {
                        task.bt_info_hash = extract_task_info_hash(&task);
                        if let Some(ref hash) = task.bt_info_hash {
                            match check_duplicate_bt_task(
                                &app.tasks,
                                hash,
                                app.settings.file_conflict_policy,
                            ) {
                                BtDuplicateCheck::BlockedActive => {
                                    last_skip_err = Some(format!(
                                        "{}: {}",
                                        t!("toast_duplicate_bt_task"),
                                        task.name
                                    ));
                                    continue;
                                }
                                BtDuplicateCheck::SkippedExisting => {
                                    last_skip_err = Some(format!(
                                        "{}: {}",
                                        t!("toast_skipped_existing"),
                                        task.name
                                    ));
                                    continue;
                                }
                                BtDuplicateCheck::Allow { stale_task_ids } => {
                                    app.runtime.release_bt_handles_sync(&stale_task_ids);
                                }
                            }
                        }
                    }
                    if !crate::runtime::resolve_task_file_conflict(
                        &mut task,
                        &app.tasks,
                        app.settings.file_conflict_policy,
                    ) {
                        last_skip_err =
                            Some(format!("{}: {}", t!("toast_skipped_existing"), task.name));
                        continue;
                    }
                    if let UrlProbeState::Ready(UrlProbeResult::Direct {
                        country_code,
                        latency_ms,
                        ..
                    }) = &app.new_task_modal.batch_probe.state
                    {
                        task.server_country_code = country_code.clone();
                        task.server_latency_ms = Some(*latency_ms);
                    }
                    if !start_immediately {
                        task.status = TaskStatus::Paused;
                    }
                    app.tasks.push(task);
                    added_count += 1;
                }
                if added_count > 0 {
                    app.toasts
                        .push(format!("{} ({added_count})", t!("toast_batch_added")));
                } else if let Some(err) = last_skip_err {
                    app.new_task_modal.submit_error = Some(err);
                    return;
                }
            }
        }

        app.current_view = NavView::Downloading;
        app.sub_status_filter = DownloadingStatusFilter::All;
        if app.selected_task_id.is_none() {
            app.selected_task_id = app.tasks.last().map(|t| t.id.clone());
        }
        if start_immediately {
            app.reconcile_queue();
        }
        app.save_tasks();
        app.new_task_modal.reset_form(&app.settings.download_dir);
    }
}

fn apply_torrent_preview_to_task(
    task: &mut Task,
    tp: &TorrentPreview,
    save_dir: &str,
    keep_magnet_proto: bool,
) {
    if !keep_magnet_proto {
        task.proto = Protocol::Bt;
        task.negotiated_proto = "BitTorrent v1/v2 (librqbit · uTP + DHT)".to_string();
        task.threads = 0;
    }
    task.name = tp.name.clone();
    let dir = save_dir.trim_end_matches(['\\', '/']);
    let safe_name: String = tp
        .name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect();
    task.path = format!("{dir}\\{safe_name}");

    if !tp.info_hash.is_empty() {
        task.bt_info_hash = Some(tp.info_hash.to_ascii_lowercase());
    }
    if !tp.raw_bytes.is_empty()
        && let Ok(cached) = windm_storage::save_torrent_cache(&tp.info_hash, &tp.raw_bytes)
    {
        task.torrent_cache_path = Some(cached.to_string_lossy().into_owned());
    }

    let selected_indices: Vec<usize> = tp
        .files
        .iter()
        .filter(|f| f.selected)
        .map(|f| f.index)
        .collect();
    let selected_bytes: u64 = tp
        .files
        .iter()
        .filter(|f| f.selected)
        .map(|f| f.len)
        .sum();
    if !tp.files.is_empty() && selected_indices.len() < tp.files.len() {
        task.bt_selected_files = Some(selected_indices);
    } else {
        task.bt_selected_files = None;
    }
    task.total_bytes = if selected_bytes > 0 {
        selected_bytes
    } else {
        tp.total_bytes
    };
    task.sync_mb_from_bytes();
    if !tp.files.is_empty() {
        task.files = tp
            .files
            .iter()
            .map(|f| FileEntry {
                name: f.path.clone(),
                size_mb: f.len as f64 / (1024.0 * 1024.0),
                progress: 0.0,
                checked: f.selected,
            })
            .collect();
    }
}

fn render_torrent_preview_card(
    tp: &mut TorrentPreview,
    ui: &mut egui::Ui,
    p: &crate::theme::Palette,
    scroll_id: &str,
) {
    let total_files = tp.files.len();
    let selected_files = tp.files.iter().filter(|f| f.selected).count();
    let selected_bytes: u64 = tp.files.iter().filter(|f| f.selected).map(|f| f.len).sum();

    Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(px_i8(10), px_i8(8)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = px(4.0);

            ui.add(
                egui::Label::new(
                    RichText::new(&tp.name)
                        .strong()
                        .size(font_size::small())
                        .color(p.text_primary),
                )
                .wrap(),
            );

            ui.horizontal_wrapped(|ui| {
                let size_text = if total_files > 1 && selected_files < total_files {
                    format!(
                        "{} / {}",
                        format_size_bytes(selected_bytes),
                        format_size_bytes(tp.total_bytes)
                    )
                } else {
                    format_size_bytes(tp.total_bytes)
                };
                ui.label(
                    RichText::new(format!("{}:", t!("modal_file_size")))
                        .size(font_size::small())
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(size_text)
                        .monospace()
                        .strong()
                        .size(font_size::small())
                        .color(p.text_primary),
                );
                ui.add_space(px(10.0));
                ui.label(
                    RichText::new(format!("{}:", t!("modal_torrent_files")))
                        .size(font_size::small())
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(format!("{selected_files}/{total_files}"))
                        .monospace()
                        .size(font_size::small())
                        .color(p.text_primary),
                );
                ui.add_space(px(10.0));
                ui.label(
                    RichText::new(format!("Tracker: {}", tp.tracker_count))
                        .monospace()
                        .size(font_size::small())
                        .color(p.text_muted),
                );
            });

            if total_files > 1 {
                let (sep_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                crate::theme::paint_h_divider(ui.painter(), sep_r.left(), sep_r.right(), sep_r.top(), p.border);

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t!("modal_torrent_select_files").as_ref())
                            .size(font_size::small())
                            .color(p.text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let none_btn = egui::Button::new(
                            RichText::new(t!("modal_torrent_select_none").as_ref())
                                .size(font_size::badge())
                                .color(p.text_muted),
                        )
                        .fill(p.bg_elevated)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(4));
                        if ui.add(none_btn).clicked() {
                            for f in &mut tp.files {
                                f.selected = false;
                            }
                        }

                        let all_btn = egui::Button::new(
                            RichText::new(t!("modal_torrent_select_all").as_ref())
                                .size(font_size::badge())
                                .color(p.sky),
                        )
                        .fill(p.alpha(p.sky, 22))
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(4));
                        if ui.add(all_btn).clicked() {
                            for f in &mut tp.files {
                                f.selected = true;
                            }
                        }
                    });
                });

                egui::ScrollArea::vertical()
                    .id_salt(scroll_id)
                    .max_height(px(108.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for file in &mut tp.files {
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut file.selected, "");
                                let size_str = format_size_bytes(file.len);
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(size_str)
                                            .monospace()
                                            .size(font_size::badge())
                                            .color(p.text_muted),
                                    );
                                    ui.add_space(px(8.0));
                                    ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&file.path)
                                                    .size(font_size::small())
                                                    .color(if file.selected {
                                                        p.text_primary
                                                    } else {
                                                        p.text_muted
                                                    }),
                                            )
                                            .truncate(),
                                        );
                                    });
                                });
                            });
                        }
                    });
            }
        });
}

fn render_probe_info_card(
    probe_state: &mut UrlProbeState,
    language: windm_core::Language,
    ui: &mut egui::Ui,
    p: &crate::theme::Palette,
    is_probeable_url: bool,
    is_magnet: bool,
    raw_url: &str,
) {
    if let UrlProbeState::Ready(UrlProbeResult::Torrent(tp)) = probe_state {
        render_torrent_preview_card(tp, ui, p, "remote_torrent_files_scroll");
        return;
    }

    Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(px_i8(10), px_i8(8)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if is_magnet {
                if let Ok(summary) = parse_magnet_uri_summary(raw_url) {
                    let short_hash = if summary.info_hash.len() > 12 {
                        format!("{}…", &summary.info_hash[..12])
                    } else {
                        summary.info_hash.clone()
                    };
                    let title = summary
                        .name
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&short_hash);
                    let size_str = summary
                        .exact_length
                        .filter(|&b| b > 0)
                        .map(format_size_bytes)
                        .unwrap_or_else(|| t!("modal_size_unknown").into_owned());
                    let status_note = match probe_state {
                        UrlProbeState::Probing | UrlProbeState::Idle => {
                            Some((t!("modal_magnet_fetching_meta").into_owned(), p.sky))
                        }
                        UrlProbeState::Failed(_) => {
                            Some((t!("modal_magnet_meta_later").into_owned(), p.text_muted))
                        }
                        _ => None,
                    };

                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(title)
                                .strong()
                                .size(font_size::small())
                                .color(p.text_primary),
                        );
                        ui.label(
                            RichText::new(format!(
                                "· {} · {} Tracker · DHT",
                                size_str, summary.tracker_count
                            ))
                            .monospace()
                            .size(font_size::small())
                            .color(p.text_muted),
                        );
                        if let Some((note, color)) = status_note {
                            ui.label(RichText::new(note).size(font_size::badge()).color(color));
                        }
                    });
                    return;
                }
            }

            match probe_state {
                UrlProbeState::Idle => {
                    let msg = if is_probeable_url {
                        t!("modal_probing").into_owned()
                    } else {
                        format!("{} : —   |   {} : —", t!("modal_file_size"), t!("modal_server"))
                    };
                    ui.label(
                        RichText::new(msg)
                            .size(font_size::small())
                            .color(p.text_muted),
                    );
                }
                UrlProbeState::Probing => {
                    ui.label(
                        RichText::new(t!("modal_probing").as_ref())
                            .size(font_size::small())
                            .color(p.sky),
                    );
                }
                UrlProbeState::Failed(err) => {
                    ui.horizontal_top(|ui| {
                        ui.label(
                            RichText::new(format!("{}:", t!("modal_server")))
                                .size(font_size::small())
                                .color(p.text_muted),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(err.as_str())
                                    .size(font_size::small())
                                    .color(p.rose),
                            )
                            .wrap(),
                        );
                    });
                }
                UrlProbeState::Ready(UrlProbeResult::Direct {
                    total_bytes,
                    country_code,
                    latency_ms,
                }) => {
                    let size_str = match total_bytes {
                        Some(b) if *b > 0 => format_size_bytes(*b),
                        _ => t!("modal_size_unknown").into_owned(),
                    };
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{}:", t!("modal_file_size")))
                                .size(font_size::small())
                                .color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(size_str)
                                .monospace()
                                .strong()
                                .size(font_size::small())
                                .color(p.text_primary),
                        );

                        ui.add_space(px(14.0));
                        ui.label(
                            RichText::new(format!("{}:", t!("modal_server")))
                                .size(font_size::small())
                                .color(p.text_muted),
                        );

                        if let Some(code) = country_code {
                            let (flag_r, _) = ui.allocate_exact_size(vec2(px(18.0), px(12.0)), Sense::hover());
                            paint_country_flag(ui.painter(), flag_r, code, p.border);
                            let cname = country_display_name(code, language);
                            ui.label(
                                RichText::new(cname)
                                    .size(font_size::small())
                                    .color(p.text_primary),
                            );
                        }

                        let (tier_key, tier_color) = if *latency_ms < 80 {
                            ("modal_latency_near", p.emerald)
                        } else if *latency_ms < 220 {
                            ("modal_latency_medium", p.amber)
                        } else {
                            ("modal_latency_far", p.rose)
                        };
                        let latency_text = format!(
                            "· {} {} {}（{}）",
                            t!("modal_latency_approx"),
                            latency_ms,
                            t!("modal_latency_ms"),
                            t!(tier_key)
                        );
                        ui.label(
                            RichText::new(latency_text)
                                .size(font_size::small())
                                .color(tier_color),
                        );
                    });
                }
                UrlProbeState::Ready(UrlProbeResult::Torrent(_)) => {}
            }
        });
}

/// Custom singleline `TextEdit` container that guarantees exact vertical (and optional horizontal)
/// centering regardless of `interact_size.y` or font baseline metrics.
fn centered_singleline_edit(
    ui: &mut egui::Ui,
    p: &crate::theme::Palette,
    text: &mut String,
    width: f32,
    height: f32,
    align: Align2,
    hint: Option<&str>,
    char_limit: Option<usize>,
) -> egui::Response {
    centered_singleline_edit_inner(ui, p, text, width, height, align, hint, char_limit, false)
}

fn centered_singleline_edit_password(
    ui: &mut egui::Ui,
    p: &crate::theme::Palette,
    text: &mut String,
    width: f32,
    height: f32,
    hint: &str,
) -> egui::Response {
    centered_singleline_edit_inner(ui, p, text, width, height, Align2::LEFT_CENTER, Some(hint), None, true)
}

fn centered_singleline_edit_inner(
    ui: &mut egui::Ui,
    p: &crate::theme::Palette,
    text: &mut String,
    width: f32,
    height: f32,
    align: Align2,
    hint: Option<&str>,
    char_limit: Option<usize>,
    password: bool,
) -> egui::Response {
    let (box_rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    if ui.is_rect_visible(box_rect) {
        let fill = if ui.is_enabled() {
            p.bg_card
        } else {
            p.alpha(p.bg_card, 160)
        };
        ui.painter().rect(
            box_rect,
            CornerRadius::same(6),
            fill,
            Stroke::new(1.0, p.border),
            egui::StrokeKind::Inside,
        );
    }

    let pad_x = px(8.0);
    let text_h = ui.text_style_height(&egui::TextStyle::Monospace);
    let edit_rect = egui::Rect::from_center_size(
        box_rect.center(),
        vec2((box_rect.width() - pad_x * 2.0).max(10.0), text_h),
    );
    let mut child_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(edit_rect)
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    child_ui.spacing_mut().interact_size.y = 0.0;

    let mut edit = TextEdit::singleline(text)
        .desired_width(edit_rect.width())
        .frame(Frame::NONE)
        .margin(Margin::ZERO)
        .font(egui::TextStyle::Monospace)
        .align(align)
        .password(password);
    if let Some(h) = hint {
        edit = edit.hint_text(h);
    }
    if let Some(limit) = char_limit {
        edit = edit.char_limit(limit);
    }
    child_ui.add(edit)
}

fn preview_line(ui: &mut egui::Ui, p: &crate::theme::Palette, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.allocate_ui(vec2(px(80.0), 0.0), |ui| {
            ui.label(RichText::new(label).size(font_size::small()).color(p.text_muted));
        });
        Frame::NONE
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(Margin::symmetric(px_i8(8), px_i8(3)))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new(value)
                            .monospace()
                            .size(font_size::small())
                            .color(p.text_secondary),
                    )
                    .truncate(),
                );
            });
    });
}

fn has_valid_host(parsed: &url::Url) -> bool {
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if host.is_empty() {
        return false;
    }
    host.contains('.')
        || host.eq_ignore_ascii_case("localhost")
        || parsed.host().is_some_and(|h| !matches!(h, url::Host::Domain(_)))
}

fn is_valid_http_url(normalized: &str) -> bool {
    if normalized.chars().any(char::is_whitespace) {
        return false;
    }
    let Ok(parsed) = url::Url::parse(normalized) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https") && has_valid_host(&parsed)
}

fn is_valid_ftp_url(normalized: &str) -> bool {
    if normalized.chars().any(char::is_whitespace) {
        return false;
    }
    let Ok(parsed) = url::Url::parse(normalized) else {
        return false;
    };
    if !matches!(parsed.scheme(), "ftp" | "ftps") || !has_valid_host(&parsed) {
        return false;
    }
    let path = parsed.path();
    !path.is_empty() && path != "/"
}

fn is_valid_batch_url(raw: &str) -> bool {
    let normalized = normalize_download_url(raw);
    is_valid_http_url(&normalized) || is_valid_ftp_url(&normalized)
}

fn is_valid_download_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let normalized = normalize_download_url(trimmed);
    let lower = normalized.to_ascii_lowercase();
    match detect_protocol(&normalized) {
        Some(Protocol::Http) => is_valid_http_url(&normalized),
        Some(Protocol::Ftp) => is_valid_ftp_url(&normalized),
        Some(Protocol::Magnet) => {
            !normalized.chars().any(char::is_whitespace)
                && parse_magnet_uri_summary(&normalized)
                    .is_ok_and(|s| s.info_hash.len() == 40 || s.info_hash.len() == 64)
        }
        Some(Protocol::Bt) => {
            if lower.starts_with("http://") || lower.starts_with("https://") {
                is_valid_http_url(&normalized)
            } else {
                std::path::Path::new(&normalized).is_file()
            }
        }
        None => false,
    }
}

fn extract_task_info_hash(task: &Task) -> Option<String> {
    if let Some(h) = &task.bt_info_hash
        && !h.is_empty()
    {
        return Some(h.to_ascii_lowercase());
    }
    if let Some(cache) = &task.torrent_cache_path
        && let Some(stem) = std::path::Path::new(cache).file_stem().and_then(|s| s.to_str())
        && (stem.len() == 40 || stem.len() == 64)
        && stem.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Some(stem.to_ascii_lowercase());
    }
    if task.url.trim().to_ascii_lowercase().starts_with("magnet:?")
        && let Ok(summary) = parse_magnet_uri_summary(task.url.trim())
        && !summary.info_hash.is_empty()
    {
        return Some(summary.info_hash.to_ascii_lowercase());
    }
    if std::path::Path::new(&task.url).is_file()
        && let Ok(bytes) = std::fs::read(&task.url)
        && let Ok(preview) = windm_engine_bt::parse_torrent_bytes(&bytes)
        && !preview.info_hash.is_empty()
    {
        return Some(preview.info_hash.to_ascii_lowercase());
    }
    None
}

enum BtDuplicateCheck {
    Allow { stale_task_ids: Vec<String> },
    BlockedActive,
    SkippedExisting,
}

fn check_duplicate_bt_task(
    tasks: &[Task],
    candidate_hash: &str,
    policy: windm_core::FileConflictPolicy,
) -> BtDuplicateCheck {
    let target = candidate_hash.trim().to_ascii_lowercase();
    if target.is_empty() {
        return BtDuplicateCheck::Allow {
            stale_task_ids: Vec::new(),
        };
    }
    let mut stale_task_ids = Vec::new();
    let mut skipped_existing = false;

    for t in tasks {
        if !t.proto.is_p2p() {
            continue;
        }
        if extract_task_info_hash(t).as_deref() != Some(target.as_str()) {
            continue;
        }
        // Unfinished or actively seeding torrents cannot share a second librqbit handle
        if t.status != TaskStatus::Completed || t.seeding {
            return BtDuplicateCheck::BlockedActive;
        }
        // Completed and not seeding: honor FileConflictPolicy when files are still on disk
        if !t.file_missing && policy == windm_core::FileConflictPolicy::Skip {
            skipped_existing = true;
        } else {
            stale_task_ids.push(t.id.clone());
        }
    }

    if skipped_existing {
        BtDuplicateCheck::SkippedExisting
    } else {
        BtDuplicateCheck::Allow { stale_task_ids }
    }
}
