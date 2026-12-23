use egui::{
    Align2, Area, Color32, ComboBox, CornerRadius, DragValue, Frame, Id, Margin, Order, RichText, ScrollArea, Sense,
    Slider, Stroke, TextEdit, Ui, Window, vec2,
};
use rust_i18n::t;
use windm_core::{
    AppSettings, FileConflictPolicy, Language, PreallocMode, ProxyMode, default_clipboard_excluded_sites,
    default_clipboard_file_types,
};
use windm_platform::{pick_folder, play_completion_chime};

use crate::app::WinDmApp;
use crate::icons::{Icon, paint_icon};
use crate::theme::{font_size, px, px_i8};

pub fn show(app: &mut WinDmApp, ctx: &egui::Context, ui: &mut Ui) {
    let p = app.palette();

    ScrollArea::vertical()
        .id_salt("settings_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::NONE
                .inner_margin(Margin::symmetric(px_i8(24), px_i8(22)))
                .show(ui, |ui| {
                    let max_w = px(768.0).min(ui.available_width());
                    let side_pad = ((ui.available_width() - max_w) * 0.5).max(0.0);

                    ui.horizontal(|ui| {
                        ui.add_space(side_pad);
                        ui.allocate_ui(vec2(max_w, 0.0), |ui| {
                            ui.vertical(|ui| {
                                // Page Header
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(t!("settings_title").as_ref())
                                                .heading()
                                                .strong()
                                                .color(p.text_primary),
                                        );
                                        ui.add_space(px(2.0));
                                        ui.label(
                                            RichText::new(t!("settings_subtitle").as_ref())
                                                .size(font_size::small())
                                                .color(p.text_muted),
                                        );
                                    });

                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let reset_btn = egui::Button::new(
                                            RichText::new(t!("settings_reset_all_btn").as_ref())
                                                .size(font_size::button())
                                                .strong()
                                                .color(p.rose),
                                        )
                                        .fill(p.alpha(p.rose, 24))
                                        .stroke(Stroke::new(1.0, p.alpha(p.rose, 140)))
                                        .corner_radius(CornerRadius::same(8))
                                        .min_size(vec2(px(128.0), px(32.0)));
                                        if ui
                                            .add(reset_btn)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            app.reset_settings_modal_open = true;
                                        }

                                        let back_btn = egui::Button::new(
                                            RichText::new(t!("settings_back").as_ref())
                                                .size(font_size::button())
                                                .color(p.text_primary),
                                        )
                                        .fill(p.bg_card)
                                        .stroke(Stroke::new(1.0, p.border))
                                        .corner_radius(CornerRadius::same(8))
                                        .min_size(vec2(px(128.0), px(32.0)));
                                        if ui
                                            .add(back_btn)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            app.current_view = app.previous_list_view;
                                        }
                                    });
                                });

                                ui.add_space(px(10.0));
                                ui.separator();
                                ui.add_space(px(14.0));

                                // Group 1: General, Language & Download Directory
                                settings_card(ui, &p, Icon::FolderCog, &t!("settings_g1_title"), p.sky, |ui| {
                                    // Language selector (hot-swaps i18n + Windows system fonts)
                                    ui.label(
                                        RichText::new(t!("settings_language").as_ref())
                                            .size(font_size::small())
                                            .color(p.text_muted),
                                    );
                                    let mut chosen_lang = app.settings.language;
                                    ComboBox::from_id_salt("settings_lang_combo")
                                        .selected_text(chosen_lang.native_name())
                                        .width(px(240.0))
                                        .show_ui(ui, |ui| {
                                            for lang in Language::ALL {
                                                ui.selectable_value(&mut chosen_lang, lang, lang.native_name());
                                            }
                                        });
                                    if chosen_lang != app.settings.language {
                                        app.set_language(ctx, chosen_lang);
                                    }

                                    ui.add_space(px(10.0));

                                    // UI & text scale selector (Follow System or manual 90%~200%)
                                    ui.label(
                                        RichText::new(t!("settings_ui_scale").as_ref())
                                            .size(font_size::small())
                                            .color(p.text_muted),
                                    );
                                    let sys_pct = (crate::theme::system_ui_scale() * 100.0).round() as u16;
                                    let scale_label = |pct: u16| -> String {
                                        if pct == 0 {
                                            format!("{} ({sys_pct}%)", t!("settings_ui_scale_auto"))
                                        } else {
                                            format!("{pct}%")
                                        }
                                    };
                                    let mut chosen_scale = app.settings.ui_scale_percent;
                                    ComboBox::from_id_salt("settings_ui_scale_combo")
                                        .selected_text(scale_label(chosen_scale))
                                        .width(px(240.0))
                                        .show_ui(ui, |ui| {
                                            for preset in AppSettings::UI_SCALE_PRESETS {
                                                ui.selectable_value(&mut chosen_scale, preset, scale_label(preset));
                                            }
                                        });
                                    if chosen_scale != app.settings.ui_scale_percent {
                                        app.request_ui_scale_percent(ctx, chosen_scale);
                                    }
                                    ui.label(
                                        RichText::new(t!("settings_ui_scale_desc").as_ref())
                                            .size(font_size::badge())
                                            .color(p.text_muted),
                                    );

                                    ui.add_space(px(10.0));

                                    // Default download directory
                                    ui.label(
                                        RichText::new(t!("settings_download_dir").as_ref())
                                            .size(font_size::small())
                                            .color(p.text_muted),
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.button(t!("modal_browse_dir").as_ref()).clicked()
                                            && let Some(dir) = pick_folder(Some(&app.settings.download_dir))
                                        {
                                            app.settings.download_dir = dir.clone();
                                            app.refresh_default_dir_disk();
                                            app.save_settings();
                                        }
                                        if ui
                                            .add(
                                                TextEdit::singleline(&mut app.settings.download_dir)
                                                    .desired_width(ui.available_width().max(px(180.0)))
                                                    .font(egui::TextStyle::Monospace)
                                                    .align(egui::Align2::LEFT_CENTER),
                                            )
                                            .changed()
                                        {
                                            app.refresh_default_dir_disk();
                                            app.save_settings();
                                        }
                                    });
                                    ui.label(
                                        RichText::new(format!(
                                            "{}{} ({}:)",
                                            t!("settings_disk_free_prefix"),
                                            app.default_dir_disk.formatted_free,
                                            app.default_dir_disk.drive_label
                                        ))
                                        .monospace()
                                        .size(font_size::small())
                                        .color(p.text_muted),
                                    );

                                    ui.add_space(px(8.0));
                                    ui.separator();
                                    ui.add_space(px(8.0));

                                    // Auto resume
                                    if checkbox_row(
                                        ui,
                                        &p,
                                        &mut app.settings.auto_resume,
                                        t!("settings_auto_resume").as_ref(),
                                        t!("settings_auto_resume_desc").as_ref(),
                                        |_| {},
                                    ) {
                                        app.save_settings();
                                    }

                                    ui.add_space(px(6.0));
                                    ui.separator();
                                    ui.add_space(px(6.0));

                                    // Completion sound + test chime
                                    if checkbox_row(
                                        ui,
                                        &p,
                                        &mut app.settings.sound_notify,
                                        t!("settings_sound_notify").as_ref(),
                                        t!("settings_sound_notify_desc").as_ref(),
                                        |ui| {
                                            if ui.button(t!("settings_test_sound").as_ref()).clicked() {
                                                play_completion_chime();
                                                app.toasts.push(t!("toast_sound_played").as_ref());
                                            }
                                        },
                                    ) {
                                        app.save_settings();
                                    }

                                    ui.add_space(px(6.0));
                                    ui.separator();
                                    ui.add_space(px(6.0));

                                    // Default delete local file in remove/clear-completed dialogs
                                    if checkbox_row(
                                        ui,
                                        &p,
                                        &mut app.settings.delete_local_file_default,
                                        t!("settings_delete_local_default").as_ref(),
                                        t!("settings_delete_local_default_desc").as_ref(),
                                        |_| {},
                                    ) {
                                        app.save_settings();
                                    }

                                    ui.add_space(px(8.0));
                                    ui.separator();
                                    ui.add_space(px(8.0));

                                    // Duplicate file conflict policy
                                    ui.label(
                                        RichText::new(t!("settings_conflict_policy").as_ref())
                                            .size(font_size::small())
                                            .color(p.text_muted),
                                    );
                                    let prev_policy = app.settings.file_conflict_policy;
                                    let policy_label = |pol: FileConflictPolicy| match pol {
                                        FileConflictPolicy::AutoRename => t!("settings_conflict_auto_rename"),
                                        FileConflictPolicy::Skip => t!("settings_conflict_skip"),
                                        FileConflictPolicy::Overwrite => t!("settings_conflict_overwrite"),
                                    };
                                    ComboBox::from_id_salt("settings_conflict_policy_combo")
                                        .selected_text(policy_label(app.settings.file_conflict_policy).as_ref())
                                        .width(px(320.0).min(ui.available_width()))
                                        .show_ui(ui, |ui| {
                                            for pol in [
                                                FileConflictPolicy::AutoRename,
                                                FileConflictPolicy::Skip,
                                                FileConflictPolicy::Overwrite,
                                            ] {
                                                ui.selectable_value(
                                                    &mut app.settings.file_conflict_policy,
                                                    pol,
                                                    policy_label(pol).as_ref(),
                                                );
                                            }
                                        });
                                    if app.settings.file_conflict_policy != prev_policy {
                                        app.save_settings();
                                    }

                                    ui.add_space(px(6.0));
                                    ui.separator();
                                    ui.add_space(px(6.0));

                                    // Clipboard link monitoring
                                    if checkbox_row(
                                        ui,
                                        &p,
                                        &mut app.settings.clipboard_monitor,
                                        t!("settings_clipboard_monitor").as_ref(),
                                        t!("settings_clipboard_monitor_desc").as_ref(),
                                        |_| {},
                                    ) {
                                        app.clipboard_watcher.set_enabled(app.settings.clipboard_monitor);
                                        app.save_settings();
                                    }

                                    if app.settings.clipboard_monitor {
                                        ui.add_space(px(6.0));
                                        egui::CollapsingHeader::new(
                                            RichText::new(t!("settings_clipboard_filters").as_ref())
                                                .size(font_size::button())
                                                .color(p.text_secondary),
                                        )
                                        .default_open(false)
                                        .show(ui, |ui| {
                                            ui.add_space(px(6.0));
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(t!("settings_clipboard_file_types").as_ref())
                                                        .size(font_size::small())
                                                        .color(p.text_secondary),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        if ui
                                                            .small_button(t!("settings_restore_default").as_ref())
                                                            .clicked()
                                                        {
                                                            app.settings.clipboard_file_types =
                                                                default_clipboard_file_types();
                                                            app.settings.clipboard_excluded_sites =
                                                                default_clipboard_excluded_sites();
                                                            app.save_settings();
                                                        }
                                                    },
                                                );
                                            });
                                            ui.add_space(px(4.0));
                                            if ui
                                                .add(
                                                    TextEdit::multiline(&mut app.settings.clipboard_file_types)
                                                        .desired_rows(3)
                                                        .desired_width(f32::INFINITY)
                                                        .font(egui::TextStyle::Monospace),
                                                )
                                                .changed()
                                            {
                                                app.save_settings();
                                            }

                                            ui.add_space(px(8.0));
                                            ui.label(
                                                RichText::new(t!("settings_clipboard_excluded_sites").as_ref())
                                                    .size(font_size::small())
                                                    .color(p.text_secondary),
                                            );
                                            ui.add_space(px(4.0));
                                            if ui
                                                .add(
                                                    TextEdit::multiline(&mut app.settings.clipboard_excluded_sites)
                                                        .desired_rows(3)
                                                        .desired_width(f32::INFINITY)
                                                        .font(egui::TextStyle::Monospace),
                                                )
                                                .changed()
                                            {
                                                app.save_settings();
                                            }
                                        });
                                    }
                                });

                                ui.add_space(px(14.0));

                                // Group 2: Queue, Threads & Speed Limits
                                settings_card(ui, &p, Icon::Gauge, &t!("settings_g2_title"), p.violet, |ui| {
                                    ui.columns(3, |cols| {
                                        cols[0].label(
                                            RichText::new(t!("settings_max_down").as_ref())
                                                .size(font_size::small())
                                                .color(p.text_muted),
                                        );
                                        if cols[0]
                                            .add(DragValue::new(&mut app.settings.max_down_tasks).range(1..=10))
                                            .changed()
                                        {
                                            app.save_settings();
                                            app.reconcile_queue();
                                        }

                                        cols[1].label(
                                            RichText::new(t!("settings_max_up").as_ref())
                                                .size(font_size::small())
                                                .color(p.text_muted),
                                        );
                                        if cols[1]
                                            .add(DragValue::new(&mut app.settings.max_up_tasks).range(1..=10))
                                            .changed()
                                        {
                                            app.runtime.enforce_seeding_limit(&mut app.tasks, &app.settings);
                                            app.save_settings();
                                        }

                                        cols[2].label(
                                            RichText::new(t!("settings_default_threads").as_ref())
                                                .size(font_size::small())
                                                .color(p.text_muted),
                                        );
                                        let prev_threads = app.settings.default_threads;
                                        ComboBox::from_id_salt("settings_threads_combo")
                                            .selected_text(format!(
                                                "{} {}",
                                                app.settings.default_threads,
                                                t!("task_threads_unit")
                                            ))
                                            .width((cols[2].available_width() - px(8.0)).max(px(140.0)))
                                            .show_ui(&mut cols[2], |ui| {
                                                for &n in &AppSettings::THREAD_OPTIONS {
                                                    let suffix = match n {
                                                        1 => format!(" ({})", t!("settings_threads_strict")),
                                                        8 => format!(" ({})", t!("settings_threads_recommended")),
                                                        32 => format!(" ({})", t!("settings_threads_max")),
                                                        _ => String::new(),
                                                    };
                                                    ui.selectable_value(
                                                        &mut app.settings.default_threads,
                                                        n,
                                                        format!("{n} {}{suffix}", t!("task_threads_unit")),
                                                    );
                                                }
                                            });
                                        if app.settings.default_threads != prev_threads {
                                            app.save_settings();
                                        }
                                    });

                                    ui.add_space(px(10.0));
                                    ui.separator();
                                    ui.add_space(px(8.0));

                                    ui.columns(2, |cols| {
                                        let mut limit_changed = false;
                                        cols[0].horizontal(|ui| {
                                            if ui
                                                .checkbox(
                                                    &mut app.settings.down_limit_on,
                                                    RichText::new(t!("settings_down_limit").as_ref())
                                                        .strong()
                                                        .size(font_size::body()),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .changed()
                                            {
                                                limit_changed = true;
                                            }
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.label(
                                                    RichText::new(crate::ui::sidebar::format_limit_kb(
                                                        app.settings.down_limit_kb,
                                                    ))
                                                    .monospace()
                                                    .size(font_size::monospace())
                                                    .color(p.sky),
                                                );
                                            });
                                        });
                                        cols[0].scope(|ui| {
                                            style_slider(ui, &p, p.sky_btn);
                                            ui.spacing_mut().slider_width =
                                                (ui.available_width() - px(10.0)).max(px(120.0));
                                            if ui
                                                .add_enabled(
                                                    app.settings.down_limit_on,
                                                    Slider::new(&mut app.settings.down_limit_kb, 60..=51200)
                                                        .step_by(1.0)
                                                        .trailing_fill(true)
                                                        .show_value(false),
                                                )
                                                .changed()
                                            {
                                                app.settings.down_limit_kb =
                                                    app.settings.down_limit_kb.clamp(60, 51200);
                                                limit_changed = true;
                                            }
                                        });

                                        cols[1].horizontal(|ui| {
                                            if ui
                                                .checkbox(
                                                    &mut app.settings.up_limit_on,
                                                    RichText::new(t!("settings_up_limit").as_ref())
                                                        .strong()
                                                        .size(font_size::body()),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .changed()
                                            {
                                                limit_changed = true;
                                            }
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.label(
                                                    RichText::new(crate::ui::sidebar::format_limit_kb(
                                                        app.settings.up_limit_kb,
                                                    ))
                                                    .monospace()
                                                    .size(font_size::monospace())
                                                    .color(p.violet),
                                                );
                                            });
                                        });
                                        cols[1].scope(|ui| {
                                            style_slider(ui, &p, p.violet);
                                            ui.spacing_mut().slider_width =
                                                (ui.available_width() - px(10.0)).max(px(120.0));
                                            if ui
                                                .add_enabled(
                                                    app.settings.up_limit_on,
                                                    Slider::new(&mut app.settings.up_limit_kb, 30..=2048)
                                                        .step_by(1.0)
                                                        .trailing_fill(true)
                                                        .show_value(false),
                                                )
                                                .changed()
                                            {
                                                app.settings.up_limit_kb = app.settings.up_limit_kb.clamp(30, 2048);
                                                limit_changed = true;
                                            }
                                        });
                                        if limit_changed {
                                            app.save_settings();
                                        }
                                    });
                                });

                                ui.add_space(px(14.0));

                                // Group 3: Network Proxy (5 modes)
                                settings_card(ui, &p, Icon::GlobeLock, &t!("settings_g3_title"), p.teal, |ui| {
                                    let modes = [
                                        (ProxyMode::None, t!("settings_proxy_none")),
                                        (ProxyMode::System, t!("settings_proxy_system")),
                                        (ProxyMode::Http, t!("settings_proxy_http")),
                                        (ProxyMode::Ftp, t!("settings_proxy_ftp")),
                                        (ProxyMode::Socks5, t!("settings_proxy_socks5")),
                                    ];
                                    ui.columns(5, |cols| {
                                        for (idx, (mode, label)) in modes.iter().enumerate() {
                                            let unsupported = *mode == ProxyMode::Ftp;
                                            let active = app.settings.proxy_mode == *mode;
                                            let col_ui = &mut cols[idx];
                                            let desired = vec2(col_ui.available_width(), px(32.0));
                                            let sense = if unsupported { Sense::hover() } else { Sense::click() };
                                            let (rect, resp) = col_ui.allocate_exact_size(desired, sense);
                                            if col_ui.is_rect_visible(rect) {
                                                let fill = if active {
                                                    p.alpha(p.sky_btn, 36)
                                                } else if !unsupported && resp.hovered() {
                                                    p.bg_elevated
                                                } else {
                                                    p.bg_card
                                                };
                                                let stroke = Stroke::new(1.0, if active { p.sky } else { p.border });
                                                col_ui.painter().rect(
                                                    rect,
                                                    CornerRadius::same(8),
                                                    fill,
                                                    stroke,
                                                    egui::StrokeKind::Inside,
                                                );
                                                let text_color = if unsupported {
                                                    p.text_muted
                                                } else if active {
                                                    p.sky
                                                } else {
                                                    p.text_secondary
                                                };
                                                col_ui.painter().text(
                                                    rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    label.as_ref(),
                                                    egui::FontId::proportional(font_size::button()),
                                                    text_color,
                                                );
                                            }
                                            if unsupported {
                                                resp.on_hover_text("暂不支持传统 FTP 代理，请使用 HTTP 或 SOCKS5 代理");
                                            } else if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                                app.settings.proxy_mode = *mode;
                                                app.save_settings();
                                            }
                                        }
                                    });

                                    if app.settings.proxy_mode.requires_custom_fields() {
                                        ui.add_space(px(10.0));
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                TextEdit::singleline(&mut app.settings.proxy_host)
                                                    .desired_width(px(260.0))
                                                    .font(egui::TextStyle::Monospace)
                                                    .align(egui::Align2::LEFT_CENTER)
                                                    .hint_text(t!("settings_proxy_host").as_ref()),
                                            );
                                            ui.add(
                                                TextEdit::singleline(&mut app.settings.proxy_port)
                                                    .desired_width(px(110.0))
                                                    .font(egui::TextStyle::Monospace)
                                                    .align(egui::Align2::LEFT_CENTER)
                                                    .hint_text(t!("settings_proxy_port").as_ref()),
                                            );
                                            let test_btn = egui::Button::new(
                                                RichText::new(t!("settings_proxy_test").as_ref())
                                                    .size(font_size::button())
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(p.teal)
                                            .stroke(Stroke::NONE)
                                            .corner_radius(CornerRadius::same(7));
                                            if ui.add(test_btn).clicked() {
                                                app.save_settings();
                                                app.runtime.test_proxy(&app.settings);
                                            }
                                        });
                                        ui.add_space(px(6.0));
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                TextEdit::singleline(&mut app.settings.proxy_user)
                                                    .desired_width(px(240.0))
                                                    .align(egui::Align2::LEFT_CENTER)
                                                    .hint_text(t!("settings_proxy_user").as_ref()),
                                            );
                                            ui.add(
                                                TextEdit::singleline(&mut app.settings.proxy_pass)
                                                    .password(true)
                                                    .desired_width(px(240.0))
                                                    .align(egui::Align2::LEFT_CENTER)
                                                    .hint_text(t!("settings_proxy_pass").as_ref()),
                                            );
                                        });
                                    }
                                });

                                ui.add_space(px(14.0));

                                // Group 4: Render Backend (Read-only) & Disk I/O
                                settings_card(ui, &p, Icon::Cpu, &t!("settings_g4_title"), p.emerald, |ui| {
                                    Frame::NONE
                                        .fill(p.bg_card)
                                        .stroke(Stroke::new(1.0, p.border))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::same(px_i8(12)))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal_wrapped(|ui| {
                                                ui.vertical(|ui| {
                                                    ui.label(
                                                        RichText::new(t!("settings_render_title").as_ref())
                                                            .strong()
                                                            .size(font_size::body())
                                                            .color(p.text_primary),
                                                    );
                                                    ui.add_space(px(2.0));
                                                    ui.label(
                                                        RichText::new(t!("settings_render_desc").as_ref())
                                                            .size(font_size::small())
                                                            .color(p.text_muted),
                                                    );
                                                });
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        let badge_col =
                                                            if app.backend_info.is_gpu { p.emerald } else { p.amber };
                                                        Frame::NONE
                                                            .fill(p.alpha(badge_col, 32))
                                                            .stroke(Stroke::new(1.0, p.alpha(badge_col, 90)))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .inner_margin(Margin::symmetric(px_i8(9), px_i8(4)))
                                                            .show(ui, |ui| {
                                                                ui.horizontal(|ui| {
                                                                    let (dot, _) = ui.allocate_exact_size(
                                                                        vec2(px(6.5), px(6.5)),
                                                                        Sense::hover(),
                                                                    );
                                                                    ui.painter().circle_filled(
                                                                        dot.center(),
                                                                        px(3.2),
                                                                        badge_col,
                                                                    );
                                                                    ui.label(
                                                                        RichText::new(&app.backend_info.detail_label)
                                                                            .monospace()
                                                                            .size(font_size::small())
                                                                            .color(badge_col),
                                                                    );
                                                                });
                                                            });
                                                    },
                                                );
                                            });
                                        });

                                    ui.add_space(px(10.0));
                                    ui.columns(2, |cols| {
                                        cols[0].label(
                                            RichText::new(t!("settings_write_cache").as_ref())
                                                .size(font_size::small())
                                                .color(p.text_muted),
                                        );
                                        let prev_cache = app.settings.write_cache_mb;
                                        ComboBox::from_id_salt("settings_write_cache_combo")
                                            .selected_text(format!("{} MB", app.settings.write_cache_mb))
                                            .width((cols[0].available_width() - px(10.0)).max(px(200.0)))
                                            .show_ui(&mut cols[0], |ui| {
                                                for &mb in &AppSettings::WRITE_CACHE_OPTIONS {
                                                    let label = match mb {
                                                        16 => t!("settings_cache_16").into_owned(),
                                                        64 => t!("settings_cache_64").into_owned(),
                                                        128 => t!("settings_cache_128").into_owned(),
                                                        _ => format!("{mb} MB"),
                                                    };
                                                    ui.selectable_value(&mut app.settings.write_cache_mb, mb, label);
                                                }
                                            });
                                        if app.settings.write_cache_mb != prev_cache {
                                            app.save_settings();
                                        }

                                        cols[1].label(
                                            RichText::new(t!("settings_prealloc").as_ref())
                                                .size(font_size::small())
                                                .color(p.text_muted),
                                        );
                                        let prev_prealloc = app.settings.prealloc_mode;
                                        let cur_text = match app.settings.prealloc_mode {
                                            PreallocMode::Sparse => t!("settings_prealloc_sparse"),
                                            PreallocMode::Full => t!("settings_prealloc_full"),
                                        };
                                        ComboBox::from_id_salt("settings_prealloc_combo")
                                            .selected_text(cur_text.as_ref())
                                            .width((cols[1].available_width() - px(10.0)).max(px(200.0)))
                                            .show_ui(&mut cols[1], |ui| {
                                                ui.selectable_value(
                                                    &mut app.settings.prealloc_mode,
                                                    PreallocMode::Sparse,
                                                    t!("settings_prealloc_sparse").as_ref(),
                                                );
                                                ui.selectable_value(
                                                    &mut app.settings.prealloc_mode,
                                                    PreallocMode::Full,
                                                    t!("settings_prealloc_full").as_ref(),
                                                );
                                            });
                                        if app.settings.prealloc_mode != prev_prealloc {
                                            app.save_settings();
                                        }
                                    });
                                });

                                ui.add_space(px(14.0));

                                // Group 5: About & Updates
                                settings_card(ui, &p, Icon::Refresh, &t!("update_card_title"), p.sky, |ui| {
                                    let mode_label = match app.updater.install_mode {
                                        crate::updater::InstallMode::Installer => t!("update_mode_installer"),
                                        crate::updater::InstallMode::Portable => t!("update_mode_portable"),
                                    };
                                    let header_resp = ui.horizontal(|ui| {
                                        let (logo_rect, _) =
                                            ui.allocate_exact_size(vec2(px(28.0), px(28.0)), Sense::hover());
                                        crate::icons::paint_brand_icon(ui, logo_rect);
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = px(2.0);
                                            ui.label(
                                                RichText::new(t!("update_app_tagline").as_ref())
                                                    .strong()
                                                    .size(font_size::body())
                                                    .color(p.text_primary),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} v{} ({})",
                                                    t!("update_current_version"),
                                                    crate::updater::CURRENT_VERSION,
                                                    mode_label
                                                ))
                                                .monospace()
                                                .size(font_size::small())
                                                .color(p.text_muted),
                                            );
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.button(t!("update_open_releases").as_ref()).clicked() {
                                                crate::updater::open_releases_page();
                                            }
                                            let check_btn = ui.add_enabled(
                                                !app.updater.is_busy(),
                                                egui::Button::new(t!("update_check_btn").as_ref()),
                                            );
                                            if check_btn.clicked() {
                                                app.updater.check_for_updates(&app.settings, ctx.clone());
                                            }
                                        });
                                    });
                                    if app.pending_scroll_to_updates {
                                        app.pending_scroll_to_updates = false;
                                        ui.scroll_to_rect(header_resp.response.rect, Some(egui::Align::Center));
                                    }

                                    ui.add_space(px(8.0));
                                    if checkbox_row(
                                        ui,
                                        &p,
                                        &mut app.settings.auto_check_updates,
                                        &t!("update_auto_check_title"),
                                        &t!("update_auto_check_desc"),
                                        |_| {},
                                    ) {
                                        app.save_settings();
                                    }

                                    ui.add_space(px(8.0));
                                    let state = app.updater.state.clone();
                                    match state {
                                        crate::updater::UpdateState::Idle => {}
                                        crate::updater::UpdateState::Checking => {
                                            ui.label(
                                                RichText::new(t!("update_status_checking").as_ref())
                                                    .size(font_size::small())
                                                    .color(p.text_muted),
                                            );
                                        }
                                        crate::updater::UpdateState::UpToDate => {
                                            ui.label(
                                                RichText::new(t!("update_status_up_to_date").as_ref())
                                                    .size(font_size::small())
                                                    .color(p.emerald),
                                            );
                                        }
                                        crate::updater::UpdateState::Available(info) => {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} v{}",
                                                        t!("update_status_available"),
                                                        info.version
                                                    ))
                                                    .strong()
                                                    .size(font_size::body())
                                                    .color(p.sky),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        if ui.button(t!("update_download_btn").as_ref()).clicked() {
                                                            app.updater.start_download(
                                                                info,
                                                                &app.settings,
                                                                ctx.clone(),
                                                            );
                                                        }
                                                    },
                                                );
                                            });
                                        }
                                        crate::updater::UpdateState::Downloading { received, total } => {
                                            let frac = total
                                                .filter(|t| *t > 0)
                                                .map(|t| (received as f32 / t as f32).clamp(0.0, 1.0))
                                                .unwrap_or(0.0);
                                            let label = match total {
                                                Some(t) if t > 0 => format!(
                                                    "{} {:.1} / {:.1} MB",
                                                    t!("update_status_downloading"),
                                                    received as f64 / (1024.0 * 1024.0),
                                                    t as f64 / (1024.0 * 1024.0)
                                                ),
                                                _ => format!(
                                                    "{} {:.1} MB",
                                                    t!("update_status_downloading"),
                                                    received as f64 / (1024.0 * 1024.0)
                                                ),
                                            };
                                            ui.add(egui::ProgressBar::new(frac).text(label));
                                        }
                                        crate::updater::UpdateState::Verifying => {
                                            ui.label(
                                                RichText::new(t!("update_status_verifying").as_ref())
                                                    .size(font_size::small())
                                                    .color(p.sky),
                                            );
                                        }
                                        crate::updater::UpdateState::ReadyToApply { info, artifact_path } => {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} v{}",
                                                        t!("update_status_ready"),
                                                        info.version
                                                    ))
                                                    .strong()
                                                    .size(font_size::body())
                                                    .color(p.emerald),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        if ui.button(t!("update_restart_btn").as_ref()).clicked() {
                                                            app.runtime.pause_all_and_wait(
                                                                &mut app.tasks,
                                                                std::time::Duration::from_secs(3),
                                                            );
                                                            app.save_settings();
                                                            app.save_tasks();
                                                            match crate::updater::apply_update_and_spawn(
                                                                &info,
                                                                &artifact_path,
                                                            ) {
                                                                Ok(()) => {
                                                                    std::process::exit(0);
                                                                }
                                                                Err(err) => {
                                                                    app.updater.state =
                                                                        crate::updater::UpdateState::Error(err);
                                                                }
                                                            }
                                                        }
                                                    },
                                                );
                                            });
                                        }
                                        crate::updater::UpdateState::Error(err) => {
                                            ui.label(RichText::new(err).size(font_size::small()).color(p.rose));
                                        }
                                    }
                                });
                            });
                        });
                    });
                });
        });
}

pub fn show_reset_confirm(app: &mut WinDmApp, ctx: &egui::Context, screen: egui::Rect) {
    let p = app.palette();

    Area::new(Id::unique("reset_settings_backdrop"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 125));
            if resp.clicked() {
                app.reset_settings_modal_open = false;
            }
        });

    let mut cancel = false;
    let mut confirm = false;
    let modal_w = px(420.0).min((screen.width() - px(32.0)).max(280.0));

    Window::new("reset_settings_confirm_modal_win")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .fixed_size(vec2(modal_w, 0.0))
        .order(Order::Foreground)
        .frame(
            Frame::NONE
                .fill(p.bg_panel)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(px_i8(18))),
        )
        .show(ctx, |ui| {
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
                        RichText::new(t!("settings_reset_confirm_title").as_ref())
                            .strong()
                            .size(font_size::subheading())
                            .color(p.text_primary),
                    );
                    ui.add_space(px(3.0));
                    ui.label(
                        RichText::new(t!("settings_reset_confirm_subtitle").as_ref())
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
                    ui.label(
                        RichText::new(t!("settings_reset_confirm_note").as_ref())
                            .size(font_size::small())
                            .color(p.text_secondary),
                    );
                });

            ui.add_space(px(14.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let confirm_btn = egui::Button::new(
                    RichText::new(t!("settings_reset_confirm_btn").as_ref())
                        .size(font_size::button())
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(p.rose)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(8))
                .min_size(vec2(px(96.0), px(30.0)));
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
        app.reset_settings_modal_open = false;
    } else if confirm {
        app.reset_settings_modal_open = false;
        app.reset_settings_to_defaults(ctx);
    }
}

fn checkbox_row(
    ui: &mut Ui,
    p: &crate::theme::Palette,
    value: &mut bool,
    title: &str,
    desc: &str,
    right_ui: impl FnOnce(&mut Ui),
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = px(2.0);
            // Row 1: Checkbox + Title strictly on the same horizontal centerline
            if ui
                .checkbox(
                    value,
                    RichText::new(title)
                        .strong()
                        .size(font_size::body())
                        .color(p.text_primary),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .changed()
            {
                changed = true;
            }
            // Row 2: Description indented neatly beneath the title text
            let indent = ui.spacing().icon_width + ui.spacing().icon_spacing;
            ui.horizontal(|ui| {
                ui.add_space(indent);
                let desc_resp = ui
                    .add(
                        egui::Label::new(RichText::new(desc).size(font_size::small()).color(p.text_muted))
                            .selectable(false)
                            .sense(Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if desc_resp.clicked() {
                    *value = !*value;
                    changed = true;
                }
            });
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right_ui);
    });
    changed
}

fn style_slider(ui: &mut Ui, p: &crate::theme::Palette, accent: Color32) {
    let visuals = ui.visuals_mut();
    let track_bg = if p.is_dark { p.bg_hover } else { p.border };
    visuals.widgets.inactive.bg_fill = track_bg;
    visuals.widgets.hovered.bg_fill = track_bg;
    visuals.widgets.active.bg_fill = track_bg;
    visuals.selection.bg_fill = accent;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.5, accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(2.0, accent);
    visuals.widgets.active.fg_stroke = Stroke::new(2.0, accent);
}

fn settings_card(
    ui: &mut Ui,
    p: &crate::theme::Palette,
    icon: Icon,
    title: &str,
    accent: Color32,
    add_contents: impl FnOnce(&mut Ui),
) {
    Frame::NONE
        .fill(p.bg_panel)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(px_i8(18)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (icon_r, _) = ui.allocate_exact_size(vec2(px(16.0), px(16.0)), Sense::hover());
                paint_icon(ui.painter(), icon_r, icon, accent);
                ui.label(
                    RichText::new(title)
                        .strong()
                        .size(font_size::subheading())
                        .color(p.text_primary),
                );
            });
            ui.add_space(px(12.0));
            add_contents(ui);
        });
}
