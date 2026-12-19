use std::time::Instant;

use egui::{
    Align, Align2, Area, Color32, CornerRadius, Frame, Id, Margin, Order, RichText, Sense, Stroke, TextEdit,
    Window, vec2,
};
use rust_i18n::t;
use windm_core::{
    BatchMode, DownloadingStatusFilter, NavView, Protocol, Task, TaskStatus, detect_protocol, expand_batch_urls,
    format_size_bytes, normalize_download_url,
};
use windm_platform::pick_folder;

use crate::app::{NewTaskModalTab, UrlProbeState, WinDmApp};
use crate::icons::{Icon, country_display_name, icon_button, paint_country_flag, paint_icon};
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

    let modal_w = px(620.0);
    let mut modal_h = px(370.0);
    if matches!(&app.new_task_modal.probe_state, UrlProbeState::Failed(e) if e.len() > 48) {
        modal_h += px(16.0);
    }
    if app.new_task_modal.use_auth {
        modal_h += px(32.0);
    }
    if has_batch_preview {
        modal_h += px(120.0);
    }
    let modal_pos = egui::pos2(
        screen.center().x - modal_w * 0.5,
        (screen.center().y - px(215.0)).max(screen.top() + px(24.0)),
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
                    let single_url = app.new_task_modal.urls_text.trim().to_string();
                    let detected = detect_protocol(&single_url);
                    let detected_badge = match detected {
                        Some(Protocol::Http) => Some("HTTP/S"),
                        Some(Protocol::Ftp) => Some("FTP"),
                        Some(Protocol::Bt) => Some("BT"),
                        Some(Protocol::Magnet) => Some("Magnet"),
                        None => None,
                    };

                    if matches!(detected, Some(Protocol::Http | Protocol::Ftp)) {
                        if app.new_task_modal.probe_target_url != single_url {
                            app.new_task_modal.probe_target_url = single_url.clone();
                            app.new_task_modal.probe_last_edit = Some(Instant::now());
                            app.new_task_modal.probe_state = UrlProbeState::Idle;

                            // Auto-populate inline credentials (e.g. ftp://user:pass@host/file)
                            if let Ok(parsed) = url::Url::parse(&normalize_download_url(&single_url)) {
                                let u = parsed.username();
                                let pw = parsed.password().unwrap_or("");
                                if !u.is_empty() || !pw.is_empty() {
                                    app.new_task_modal.use_auth = true;
                                    app.new_task_modal.auth_user = u.to_string();
                                    app.new_task_modal.auth_pass = pw.to_string();
                                }
                            }
                        }
                    } else if !app.new_task_modal.probe_target_url.is_empty() {
                        app.new_task_modal.reset_probe();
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

                    let default_hint = t!("modal_url_placeholder").into_owned();
                    let url_hint = app
                        .new_task_modal
                        .url_placeholder
                        .as_deref()
                        .unwrap_or(&default_hint);
                    egui::ScrollArea::vertical()
                        .id_salt("new_task_url_scroll")
                        .max_height(px(88.0))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            if ui
                                .add(
                                    TextEdit::multiline(&mut app.new_task_modal.urls_text)
                                        .desired_rows(3)
                                        .desired_width(f32::INFINITY)
                                        .font(egui::TextStyle::Monospace)
                                        .hint_text(url_hint),
                                )
                                .changed()
                            {
                                app.new_task_modal.urls_text.retain(|c| c != '\r' && c != '\n');
                            }
                        });

                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(t!("modal_samples").as_ref())
                                .size(font_size::small())
                                .color(p.text_muted),
                        );
                        if sample_chip(ui, &p, &t!("modal_sample_http"), p.sky) {
                            app.new_task_modal.url_placeholder = Some(
                                "https://releases.rust-lang.org/2026/rust-1.100.1-x86_64-pc-windows-msvc.msi"
                                    .to_string(),
                            );
                        }
                        if sample_chip(ui, &p, &t!("modal_sample_magnet"), p.violet) {
                            app.new_task_modal.url_placeholder = Some(
                                "magnet:?xt=urn:btih:9F86D081884C7D659A2FEAA0C55AD015A3BF4F1B&dn=ArchLinux-2026.12-x86_64.iso"
                                    .to_string(),
                            );
                        }
                        if sample_chip(ui, &p, &t!("modal_sample_ftp"), p.teal) {
                            app.new_task_modal.url_placeholder = Some(
                                "ftp://mirrors.kernel.org/pub/linux/kernel/v6.x/linux-6.14.2.tar.xz".to_string(),
                            );
                        }
                    });

                    render_probe_info_card(app, ui, &p, matches!(detected, Some(Protocol::Http | Protocol::Ftp)));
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
                        if app.new_task_modal.probe_target_url != *first_batch {
                            app.new_task_modal.probe_target_url = first_batch.clone();
                            app.new_task_modal.probe_last_edit = Some(Instant::now());
                            app.new_task_modal.probe_state = UrlProbeState::Idle;
                        }
                    } else if !app.new_task_modal.probe_target_url.is_empty() {
                        app.new_task_modal.reset_probe();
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
                                render_probe_info_card(app, ui, &p, is_valid_batch_url(&first));
                            }
                        });
                }
            }

            // Shared GroupBox: Authorization (collapsed by default when unchecked)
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
            let rem_h = (ui.available_height() - px(42.0)).max(0.0);
            if rem_h > 0.0 {
                ui.add_space(rem_h);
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
                    let probe_ok = if matches!(detect_protocol(single_url), Some(Protocol::Http | Protocol::Ftp)) {
                        app.new_task_modal.probe_target_url == single_url
                            && matches!(app.new_task_modal.probe_state, UrlProbeState::Ready(_))
                    } else {
                        true
                    };
                    url_ok && probe_ok
                }
                NewTaskModalTab::Batch => {
                    !batch_urls.is_empty()
                        && is_valid_batch_url(&batch_urls[0])
                        && app.new_task_modal.probe_target_url == batch_urls[0]
                        && matches!(app.new_task_modal.probe_state, UrlProbeState::Ready(_))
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
                if !crate::runtime::resolve_task_file_conflict(
                    &mut task,
                    &app.tasks,
                    app.settings.file_conflict_policy,
                ) {
                    app.toasts
                        .push(format!("{}: {}", t!("toast_skipped_existing"), task.name));
                } else {
                    if let UrlProbeState::Ready(info) = &app.new_task_modal.probe_state
                        && app.new_task_modal.probe_target_url == raw_u
                    {
                        task.server_country_code = info.country_code.clone();
                        task.server_latency_ms = Some(info.latency_ms);
                    }
                    if !start_immediately {
                        task.status = TaskStatus::Paused;
                    }
                    app.tasks.push(task);
                    app.toasts.push(format!("{} (1)", t!("toast_added_tasks")));
                }
            }
            NewTaskModalTab::Batch => {
                let urls: Vec<String> = expand_batch_urls(&app.new_task_modal.batch)
                    .into_iter()
                    .map(|u| normalize_download_url(&u))
                    .collect();
                if urls.is_empty() {
                    app.toasts.push(t!("toast_batch_no_match").as_ref());
                    return;
                }
                let mut added_count = 0usize;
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
                    if !crate::runtime::resolve_task_file_conflict(
                        &mut task,
                        &app.tasks,
                        app.settings.file_conflict_policy,
                    ) {
                        app.toasts
                            .push(format!("{}: {}", t!("toast_skipped_existing"), task.name));
                        continue;
                    }
                    if let UrlProbeState::Ready(info) = &app.new_task_modal.probe_state {
                        task.server_country_code = info.country_code.clone();
                        task.server_latency_ms = Some(info.latency_ms);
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

fn render_probe_info_card(
    app: &WinDmApp,
    ui: &mut egui::Ui,
    p: &crate::theme::Palette,
    is_probeable_url: bool,
) {
    Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(px_i8(10), px_i8(8)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            match &app.new_task_modal.probe_state {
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
                                RichText::new(err)
                                    .size(font_size::small())
                                    .color(p.rose),
                            )
                            .wrap(),
                        );
                    });
                }
                UrlProbeState::Ready(info) => {
                    let size_str = match info.total_bytes {
                        Some(b) if b > 0 => format_size_bytes(b),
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

                        if let Some(code) = &info.country_code {
                            let (flag_r, _) = ui.allocate_exact_size(vec2(px(18.0), px(12.0)), Sense::hover());
                            paint_country_flag(ui.painter(), flag_r, code, p.border);
                            let cname = country_display_name(code, app.settings.language);
                            ui.label(
                                RichText::new(cname)
                                    .size(font_size::small())
                                    .color(p.text_primary),
                            );
                        }

                        let (tier_key, tier_color) = if info.latency_ms < 80 {
                            ("modal_latency_near", p.emerald)
                        } else if info.latency_ms < 220 {
                            ("modal_latency_medium", p.amber)
                        } else {
                            ("modal_latency_far", p.rose)
                        };
                        let latency_text = format!(
                            "· {} {} {}（{}）",
                            t!("modal_latency_approx"),
                            info.latency_ms,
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
            }
        });
}

fn sample_chip(ui: &mut egui::Ui, p: &crate::theme::Palette, label: &str, color: Color32) -> bool {
    let btn = egui::Button::new(RichText::new(label).size(font_size::small()).color(color))
        .fill(p.alpha(color, 28))
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(5));
    ui.add(btn).clicked()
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
            lower.starts_with("magnet:?")
                && (lower.contains("xt=urn:btih:") || lower.contains("xt=urn:btmh:"))
                && !normalized.chars().any(char::is_whitespace)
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
