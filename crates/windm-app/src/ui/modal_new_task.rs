use egui::{
    Align2, Area, Color32, CornerRadius, DragValue, Frame, Id, Margin, Order, RichText, Sense, Stroke, TextEdit,
    Window, vec2,
};
use rust_i18n::t;
use windm_core::{
    BatchMode, DownloadingStatusFilter, NavView, Protocol, Task, detect_protocol, expand_batch_urls,
    normalize_download_url,
};
use windm_platform::pick_folder;

use crate::app::{NewTaskModalTab, WinDmApp};
use crate::icons::{Icon, icon_button, paint_icon};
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
                app.new_task_modal.open = false;
            }
        });

    let mut close_requested = false;
    let mut confirm_requested = false;

    Window::new("new_task_modal_win")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .fixed_size(vec2(px(580.0), 0.0))
        .order(Order::Foreground)
        .frame(
            Frame::NONE
                .fill(p.bg_panel)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(px_i8(18))),
        )
        .show(ctx, |ui| {
            // Header row: DownloadCloud Icon + Title + Single/Batch Tabs + Close
            ui.horizontal(|ui| {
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
                    .fill(p.bg_card)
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
                                        .color(if active { p.sky } else { p.text_muted }),
                                )
                                .fill(if active { p.bg_panel } else { Color32::TRANSPARENT })
                                .stroke(Stroke::NONE)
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
            });

            ui.add_space(px(8.0));
            ui.separator();
            ui.add_space(px(10.0));

            // Tab body
            let batch_urls = if app.new_task_modal.tab == NewTaskModalTab::Batch {
                expand_batch_urls(&app.new_task_modal.batch)
            } else {
                Vec::new()
            };

            match app.new_task_modal.tab {
                NewTaskModalTab::Single => {
                    let first_line = app
                        .new_task_modal
                        .urls_text
                        .lines()
                        .map(str::trim)
                        .find(|s| !s.is_empty())
                        .unwrap_or("");
                    let detected = detect_protocol(first_line);
                    let badge_text = match detected {
                        Some(Protocol::Http) => format!("{}: HTTP/S", t!("modal_proto_detected")),
                        Some(Protocol::Ftp) => format!("{}: FTP", t!("modal_proto_detected")),
                        Some(Protocol::Bt) => format!("{}: BT", t!("modal_proto_detected")),
                        Some(Protocol::Magnet) => format!("{}: Magnet", t!("modal_proto_detected")),
                        None => t!("modal_proto_auto").into_owned(),
                    };

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(t!("modal_url_label").as_ref())
                                .size(font_size::small())
                                .color(p.text_secondary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            Frame::NONE
                                .fill(p.bg_elevated)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(px_i8(7), px_i8(2)))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(badge_text)
                                            .monospace()
                                            .size(font_size::badge())
                                            .color(p.text_secondary),
                                    );
                                });
                        });
                    });

                    ui.add_space(px(5.0));
                    let default_hint = t!("modal_url_placeholder").into_owned();
                    let url_hint = app
                        .new_task_modal
                        .url_placeholder
                        .as_deref()
                        .unwrap_or(&default_hint);
                    ui.add(
                        TextEdit::multiline(&mut app.new_task_modal.urls_text)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .font(egui::TextStyle::Monospace)
                            .hint_text(url_hint),
                    );

                    ui.add_space(px(5.0));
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
                }
                NewTaskModalTab::Batch => {
                    ui.label(
                        RichText::new(t!("modal_batch_hint").as_ref())
                            .size(font_size::small())
                            .color(p.text_muted),
                    );
                    ui.add_space(px(7.0));

                    let batch_hint = app
                        .new_task_modal
                        .batch_placeholder
                        .clone()
                        .unwrap_or_else(|| "https://example.com/files/pack_*.zip".to_string());

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(t!("modal_batch_addr").as_ref())
                                .size(font_size::small())
                                .color(p.text_secondary),
                        );
                        ui.add(
                            TextEdit::singleline(&mut app.new_task_modal.batch.template)
                                .desired_width(px(370.0))
                                .font(egui::TextStyle::Monospace)
                                .hint_text(batch_hint),
                        );
                        if sample_chip(ui, &p, &t!("modal_batch_num_sample"), p.sky) {
                            app.new_task_modal.batch.mode = BatchMode::Number;
                            app.new_task_modal.batch_placeholder = Some(
                                "ftp://ftp.jaist.ac.jp/pub/apache/age/*.1.0/apache-age-1.1.0-src.tar.gz".to_string(),
                            );
                            app.new_task_modal.batch.num_from = 0;
                            app.new_task_modal.batch.num_to = 10;
                            app.new_task_modal.batch.num_width = 1;
                        }
                        if sample_chip(ui, &p, &t!("modal_batch_alpha_sample"), p.violet) {
                            app.new_task_modal.batch.mode = BatchMode::Alpha;
                            app.new_task_modal.batch_placeholder =
                                Some("https://mirrors.example.com/volumes/pack_*.zip".to_string());
                            app.new_task_modal.batch.alpha_from = "A".to_string();
                            app.new_task_modal.batch.alpha_to = "E".to_string();
                            app.new_task_modal.batch.case_sensitive = true;
                        }
                    });

                    ui.add_space(px(7.0));

                    // GroupBox: Replace wildcard (*) with
                    Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(px_i8(12)))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(t!("modal_batch_replace_title").as_ref())
                                        .strong()
                                        .size(font_size::button())
                                        .color(p.text_primary),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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

                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .radio_value(
                                        &mut app.new_task_modal.batch.mode,
                                        BatchMode::Number,
                                        t!("modal_batch_type_number").as_ref(),
                                    )
                                    .clicked()
                                {
                                    app.new_task_modal.batch_placeholder = Some(
                                        "ftp://ftp.jaist.ac.jp/pub/apache/age/*.1.0/apache-age-1.1.0-src.tar.gz"
                                            .to_string(),
                                    );
                                }
                                ui.add_space(12.0);
                                if ui
                                    .radio_value(
                                        &mut app.new_task_modal.batch.mode,
                                        BatchMode::Alpha,
                                        t!("modal_batch_type_alpha").as_ref(),
                                    )
                                    .clicked()
                                {
                                    app.new_task_modal.batch_placeholder =
                                        Some("https://mirrors.example.com/volumes/pack_*.zip".to_string());
                                }
                            });

                            ui.add_space(4.0);
                            match app.new_task_modal.batch.mode {
                                BatchMode::Number => {
                                    ui.horizontal(|ui| {
                                        ui.label(t!("modal_batch_from").as_ref());
                                        ui.add(
                                            DragValue::new(&mut app.new_task_modal.batch.num_from)
                                                .range(0..=9999),
                                        );
                                        ui.add_space(10.0);
                                        ui.label(t!("modal_batch_to").as_ref());
                                        ui.add(
                                            DragValue::new(&mut app.new_task_modal.batch.num_to).range(0..=9999),
                                        );
                                        ui.add_space(10.0);
                                        ui.label(t!("modal_batch_len").as_ref());
                                        ui.add(
                                            DragValue::new(&mut app.new_task_modal.batch.num_width).range(1..=8),
                                        );
                                    });
                                }
                                BatchMode::Alpha => {
                                    ui.horizontal(|ui| {
                                        ui.label(t!("modal_batch_from").as_ref());
                                        ui.add(
                                            TextEdit::singleline(&mut app.new_task_modal.batch.alpha_from)
                                                .char_limit(1)
                                                .desired_width(36.0)
                                                .font(egui::TextStyle::Monospace),
                                        );
                                        ui.add_space(10.0);
                                        ui.label(t!("modal_batch_to").as_ref());
                                        ui.add(
                                            TextEdit::singleline(&mut app.new_task_modal.batch.alpha_to)
                                                .char_limit(1)
                                                .desired_width(36.0)
                                                .font(egui::TextStyle::Monospace),
                                        );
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
                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);
                                let first = batch_urls.first().cloned().unwrap_or_default();
                                let second = batch_urls
                                    .get(1)
                                    .cloned()
                                    .unwrap_or_else(|| t!("modal_preview_only_one").into_owned());
                                let last = batch_urls.last().cloned().unwrap_or_default();

                                preview_line(ui, &p, &t!("modal_preview_first"), &first);
                                preview_line(ui, &p, &t!("modal_preview_second"), &second);
                                ui.label(
                                    RichText::new("   ...")
                                        .monospace()
                                        .size(font_size::small())
                                        .color(p.text_muted),
                                );
                                preview_line(ui, &p, &t!("modal_preview_last"), &last);
                            }
                        });
                }
            }

            ui.add_space(px(10.0));

            // Shared GroupBox: Authorization
            Frame::NONE
                .fill(p.bg_card)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(px_i8(12)))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.checkbox(&mut app.new_task_modal.use_auth, t!("modal_auth_enable").as_ref())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.add_space(px(5.0));
                    ui.add_enabled_ui(app.new_task_modal.use_auth, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(t!("modal_auth_user").as_ref())
                                    .size(font_size::small())
                                    .color(p.text_muted),
                            );
                            ui.add(
                                TextEdit::singleline(&mut app.new_task_modal.auth_user)
                                    .desired_width(px(180.0))
                                    .hint_text(t!("modal_auth_user_hint").as_ref()),
                            );
                            ui.add_space(px(10.0));
                            ui.label(
                                RichText::new(t!("modal_auth_pass").as_ref())
                                    .size(font_size::small())
                                    .color(p.text_muted),
                            );
                            ui.add(
                                TextEdit::singleline(&mut app.new_task_modal.auth_pass)
                                    .password(true)
                                    .desired_width(px(180.0))
                                    .hint_text("••••••••"),
                            );
                        });
                    });
                });

            ui.add_space(px(10.0));

            // Shared Save Directory + Browse + Live Disk Free Space
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t!("modal_save_dir").as_ref())
                        .strong()
                        .size(font_size::small())
                        .color(p.text_secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
            ui.add_space(px(5.0));
            ui.horizontal(|ui| {
                if ui
                    .add(
                        TextEdit::singleline(&mut app.new_task_modal.save_dir)
                            .desired_width((ui.available_width() - px(100.0)).max(px(220.0)))
                            .font(egui::TextStyle::Monospace),
                    )
                    .changed()
                {
                    app.new_task_modal.refresh_disk_info();
                }
                if ui.button(t!("modal_browse_dir").as_ref()).clicked()
                    && let Some(picked) = pick_folder(Some(&app.new_task_modal.save_dir))
                {
                    app.new_task_modal.save_dir = picked;
                    app.new_task_modal.refresh_disk_info();
                }
            });

            ui.add_space(px(12.0));

            // Footer buttons
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok_btn = egui::Button::new(
                    RichText::new(t!("modal_confirm").as_ref())
                        .size(font_size::button())
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(p.sky_btn)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(8))
                .min_size(vec2(px(80.0), px(30.0)));
                if ui.add(ok_btn).clicked() {
                    confirm_requested = true;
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
        app.new_task_modal.open = false;
    }

    if confirm_requested {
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
                let urls: Vec<String> = app
                    .new_task_modal
                    .urls_text
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(normalize_download_url)
                    .collect();
                if urls.is_empty() {
                    app.toasts.push(t!("toast_enter_url").as_ref());
                    return;
                }
                let count = urls.len();
                for u in &urls {
                    let id = app.runtime.next_task_id();
                    let task = Task::new_queued_from_url(
                        id,
                        u,
                        &save_dir,
                        &app.settings,
                        use_auth,
                        auth_user.clone(),
                        auth_pass.clone(),
                    );
                    app.tasks.push(task);
                }
                app.new_task_modal.urls_text.clear();
                app.toasts.push(format!("{} ({count})", t!("toast_added_tasks")));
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
                let count = urls.len();
                for u in &urls {
                    let id = app.runtime.next_task_id();
                    let task = Task::new_queued_from_url(
                        id,
                        u,
                        &save_dir,
                        &app.settings,
                        use_auth,
                        auth_user.clone(),
                        auth_pass.clone(),
                    );
                    app.tasks.push(task);
                }
                app.toasts
                    .push(format!("{} ({count})", t!("toast_batch_added")));
            }
        }

        app.current_view = NavView::Downloading;
        app.sub_status_filter = DownloadingStatusFilter::All;
        if app.selected_task_id.is_none() {
            app.selected_task_id = app.tasks.last().map(|t| t.id.clone());
        }
        app.reconcile_queue();
        app.save_tasks();
        app.new_task_modal.open = false;
    }
}

fn sample_chip(ui: &mut egui::Ui, p: &crate::theme::Palette, label: &str, color: Color32) -> bool {
    let btn = egui::Button::new(RichText::new(label).size(font_size::small()).color(color))
        .fill(p.alpha(color, 28))
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(5));
    ui.add(btn).clicked()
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
