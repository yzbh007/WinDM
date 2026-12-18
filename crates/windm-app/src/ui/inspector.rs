use egui::{Color32, CornerRadius, Frame, Margin, Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use rust_i18n::t;
use windm_core::{BucketState, InspectorTab, Protocol, Task, TaskStatus, format_size_mb};

use crate::app::WinDmApp;
use crate::icons::{country_display_name, paint_country_flag};
use crate::theme::{font_size, px, px_i8};

pub fn show(app: &mut WinDmApp, ui: &mut Ui) {
    let p = app.palette();
    let selected_id = app.selected_task().map(|t| t.id.clone());

    let full_w = ui.available_width();
    let drawer_h = ui.available_height().max(px(140.0));
    let outer_resp = Frame::NONE.fill(p.bg_panel).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.set_width(full_w);
        ui.set_min_height(drawer_h);

        // Inspector Header Tabs
        let hdr_pad_x = px_i8(14);
        let hdr_resp = Frame::NONE
            .inner_margin(Margin::symmetric(hdr_pad_x, px_i8(7)))
            .show(ui, |ui| {
                let hdr_inner_w = (full_w - hdr_pad_x as f32 * 2.0).max(100.0);
                ui.set_min_width(hdr_inner_w);
                ui.allocate_ui_with_layout(
                    vec2(hdr_inner_w, px(26.0)),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = px(5.0);
                        let tabs = [
                            (InspectorTab::Overview, t!("inspector_tab_overview")),
                            (InspectorTab::Files, t!("inspector_tab_files")),
                            (InspectorTab::Peers, t!("inspector_tab_peers")),
                        ];
                        for (tab, label) in tabs {
                            let active = app.inspector_tab == tab;
                            if inspector_tab_btn(ui, &p, label.as_ref(), active) {
                                app.inspector_tab = tab;
                            }
                        }
                    },
                );
            });
        let hr = hdr_resp.response.rect;
        ui.painter().line_segment(
            [
                pos2(hr.left(), hr.bottom() - 0.5),
                pos2(hr.left() + full_w, hr.bottom() - 0.5),
            ],
            Stroke::new(1.0, p.border),
        );

            // Inspector Body (Overview adapts to exact bounds without scrollbars; Files/Peers scroll)
            let body_pad = px_i8(12);
            Frame::NONE.inner_margin(Margin::same(body_pad)).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(px(8.0), px(7.0));
                // Frame::show advances top cursor by body_pad but does not shrink max_rect.bottom
                // by bottom margin; subtract body_pad + 2px stroke/rounding tolerance so top & bottom margins match.
                let body_h = (ui.available_height() - body_pad as f32 - 2.0).max(px(100.0));

                if app.inspector_tab == InspectorTab::Overview {
                    let Some(id) = selected_id else {
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), body_h),
                            egui::Layout::centered_and_justified(egui::Direction::TopDown),
                            |ui| {
                                ui.label(
                                    RichText::new(t!("inspector_empty").as_ref())
                                        .size(font_size::body())
                                        .color(p.text_muted),
                                );
                            },
                        );
                        return;
                    };

                    let mut want_compute_sha256 = false;
                    if let Some(task) = app.tasks.iter().find(|t| t.id == id) {
                        want_compute_sha256 = render_overview(app, ui, task, body_h);
                    }
                    if want_compute_sha256
                        && let Some(task) = app.tasks.iter_mut().find(|t| t.id == id)
                    {
                        app.runtime.compute_task_sha256(task);
                    }
                } else {
                    ScrollArea::vertical()
                        .id_salt("inspector_body_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let Some(id) = selected_id else {
                                ui.add_space(px(32.0));
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new(t!("inspector_empty").as_ref())
                                            .size(font_size::body())
                                            .color(p.text_muted),
                                    );
                                });
                                return;
                            };

                            match app.inspector_tab {
                            InspectorTab::Overview => {}
                            InspectorTab::Files => {
                                ui.spacing_mut().item_spacing.y = px(5.0);
                                let mut toast_msg: Option<String> = None;
                                let mut bt_file_update: Option<(String, Vec<usize>)> = None;
                                if let Some(task) = app.tasks.iter_mut().find(|t| t.id == id) {
                                    let is_p2p = task.proto.is_p2p();
                                    let mut any_changed = false;
                                    for file in &mut task.files {
                                        Frame::NONE
                                            .fill(p.bg_card)
                                            .stroke(Stroke::new(1.0, p.border))
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(px_i8(12), px_i8(4)))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.spacing_mut().interact_size.y = 0.0;
                                                ui.horizontal(|ui| {
                                                    let mut file_toggled = ui
                                                        .checkbox(&mut file.checked, "")
                                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                        .changed();
                                                    let mut rt = RichText::new(&file.name)
                                                        .monospace()
                                                        .size(font_size::monospace());
                                                    if file.checked {
                                                        rt = rt.color(p.text_primary);
                                                    } else {
                                                        rt = rt.strikethrough().color(p.text_muted);
                                                    }
                                                    if ui
                                                        .add(
                                                            egui::Label::new(rt)
                                                                .truncate()
                                                                .selectable(false)
                                                                .sense(egui::Sense::click()),
                                                        )
                                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                        .clicked()
                                                    {
                                                        file.checked = !file.checked;
                                                        file_toggled = true;
                                                    }
                                                    if file_toggled {
                                                        any_changed = true;
                                                        toast_msg = Some(format!(
                                                            "{} {}",
                                                            if file.checked {
                                                                t!("inspector_file_checked")
                                                            } else {
                                                                t!("inspector_file_skipped")
                                                            },
                                                            file.name
                                                        ));
                                                    }

                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(egui::Align::Center),
                                                        |ui| {
                                                            ui.label(
                                                                RichText::new(format!("{:.1}%", file.progress))
                                                                    .monospace()
                                                                    .strong()
                                                                    .size(font_size::small())
                                                                    .color(p.text_primary),
                                                            );
                                                            let (bar_r, _) = ui.allocate_exact_size(
                                                                vec2(px(80.0), px(6.0)),
                                                                Sense::hover(),
                                                            );
                                                            ui.painter().rect_filled(bar_r, px(3.0), p.bg_elevated);
                                                            let fw = bar_r.width() * (file.progress as f32 / 100.0);
                                                            if fw > 0.0 {
                                                                ui.painter().rect_filled(
                                                                    Rect::from_min_size(bar_r.min, vec2(fw, px(6.0))),
                                                                    px(3.0),
                                                                    p.sky_btn_hover,
                                                                );
                                                            }
                                                            ui.label(
                                                                RichText::new(format_size_mb(file.size_mb))
                                                                    .monospace()
                                                                    .size(font_size::small())
                                                                    .color(p.text_secondary),
                                                            );
                                                        },
                                                    );
                                                });
                                            });
                                    }
                                    if any_changed && is_p2p {
                                        let indices: Vec<usize> = task
                                            .files
                                            .iter()
                                            .enumerate()
                                            .filter(|(_, f)| f.checked)
                                            .map(|(i, _)| i)
                                            .collect();
                                        bt_file_update = Some((task.id.clone(), indices));
                                    }
                                }
                                if let Some((tid, indices)) = bt_file_update {
                                    app.runtime.update_bt_only_files(&tid, indices);
                                }
                                if let Some(msg) = toast_msg {
                                    app.toasts.push(msg);
                                }
                            }
                            InspectorTab::Peers => {
                                if let Some(task) = app.tasks.iter().find(|t| t.id == id) {
                                    render_connections(app, ui, task);
                                }
                            }
                        }
                    });
            }
        });
    });
    let or = outer_resp.response.rect;
    ui.painter().line_segment(
        [pos2(or.left(), or.top() + 0.5), pos2(or.right(), or.top() + 0.5)],
        Stroke::new(1.0, p.border),
    );
}

fn inspector_tab_btn(ui: &mut Ui, p: &crate::theme::Palette, label: &str, active: bool) -> bool {
    let font = egui::FontId::proportional(font_size::button());
    let fg = if active { p.sky } else { p.text_secondary };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let desired = vec2(galley.size().x + px(22.0), px(26.0));
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let fill = if active {
            p.alpha(p.sky_btn, 38)
        } else if resp.hovered() {
            p.bg_card
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
        }
        ui.painter().galley(
            pos2(rect.left() + px(11.0), rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn render_overview(app: &WinDmApp, ui: &mut Ui, task: &Task, avail_h: f32) -> bool {
    let p = app.palette();
    let card_w = ui.available_width().max(120.0);
    let card_h = avail_h.max(px(100.0));
    let card_pad = px_i8(12);
    let card_pad_2x = card_pad as f32 * 2.0;

    let mut sha_clicked = false;
    ui.allocate_ui_with_layout(vec2(card_w, card_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
            Frame::NONE
                .fill(p.bg_card)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(card_pad))
                .show(ui, |ui| {
                let inner_w = (card_w - card_pad_2x).max(80.0);
                let inner_h = (card_h - card_pad_2x).max(80.0);
                    ui.set_width(inner_w);
                    ui.set_max_width(inner_w);
                    ui.set_min_height(inner_h);
                    ui.set_max_height(inner_h);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let slots = task.buckets.len().max(1);
                        let is_mapped = task.total_pieces as usize > slots;
                        let map_label = if is_mapped {
                            format!(
                                "{} {} ({}) · {} {}",
                                t!("inspector_pieces_prefix"),
                                task.total_pieces,
                                task.piece_size_label,
                                slots,
                                t!("inspector_pieces_sampled")
                            )
                        } else {
                            format!(
                                "{} {} ({}) · 1:1",
                                t!("inspector_pieces_prefix"),
                                task.total_pieces,
                                task.piece_size_label
                            )
                        };

                        let is_bt = task.proto.is_p2p();
                        let done_col = if is_bt { p.violet } else { p.sky_btn_hover };

                        let header_h = px(22.0);
                        ui.allocate_ui_with_layout(
                            vec2(inner_w, header_h),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                legend_dot(ui, p.bg_hover, &t!("inspector_legend_pending"), p.text_muted);
                                legend_dot(ui, p.cyan, &t!("inspector_legend_writing"), p.text_muted);
                                legend_dot(ui, done_col, &t!("inspector_legend_done"), p.text_muted);
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(map_label)
                                                .size(font_size::button())
                                                .strong()
                                                .color(p.text_primary),
                                        )
                                        .truncate(),
                                    );
                                });
                            },
                        );

                        ui.add_space(px(8.0));

                        // Full-width Chunk Grid (16 / 24 / 32 columns) - adaptive height without overflow
                        let cols = if slots <= 16 {
                            16
                        } else if slots <= 48 {
                            24
                        } else {
                            32
                        };
                        let rows = slots.div_ceil(cols);
                        let cell_gap = px(3.0);
                        let meta_row_h = ui.text_style_height(&egui::TextStyle::Small).max(px(18.0));
                        let has_url = !task.url.is_empty();
                        let row_gap = px(3.0);
                        let mut footer_h = px(8.0) + 1.0 + px(6.0) + meta_row_h + row_gap + meta_row_h;
                        if has_url {
                            footer_h += row_gap + meta_row_h;
                        }
                        let avail_grid_h = (inner_h - header_h - px(8.0) - footer_h).max(px(16.0));
                        let cell_h = ((avail_grid_h - (rows.saturating_sub(1)) as f32 * cell_gap) / rows as f32)
                            .clamp(2.0, px(14.0));
                        let (grid_rect, _) = ui.allocate_exact_size(vec2(inner_w, avail_grid_h), Sense::hover());

                        let cell_w = (grid_rect.width() - (cols.saturating_sub(1)) as f32 * cell_gap) / cols as f32;
                        let pulse = ((ui.input(|i| i.time) * 5.2).sin() * 0.28 + 0.72) as f32;
                        let writing_col = p.alpha(p.cyan, (pulse * 255.0) as u8);

                        for (i, state) in task.buckets.iter().enumerate() {
                            let r = i / cols;
                            let c = i % cols;
                            let x = grid_rect.left() + c as f32 * (cell_w + cell_gap);
                            let y = grid_rect.top() + r as f32 * (cell_h + cell_gap);
                            let rect = Rect::from_min_size(pos2(x, y), vec2(cell_w, cell_h));
                            let fill = match state {
                                BucketState::Done => done_col,
                                BucketState::Partial => p.alpha(done_col, 115),
                                BucketState::Writing => writing_col,
                                BucketState::Pending => p.bg_elevated,
                            };
                            ui.painter().rect_filled(rect, 2.0, fill);
                        }

                        ui.add_space(px(8.0));
                        let (sep_r, _) = ui.allocate_exact_size(vec2(inner_w, 1.0), Sense::hover());
                        ui.painter().line_segment(
                            [
                                pos2(sep_r.left(), sep_r.center().y),
                                pos2(sep_r.right(), sep_r.center().y),
                            ],
                            Stroke::new(1.0, p.border),
                        );
                        ui.add_space(px(6.0));

                            let show_sha_btn = task.sha256_hex.is_none()
                                && task.status == TaskStatus::Completed
                                && !task.file_missing
                                && !task.hash_algo.contains("...")
                                && !task.hash_algo.contains("计算中")
                                && task.proto != Protocol::Bt
                                && task.proto != Protocol::Magnet;
                            ui.allocate_ui_with_layout(
                                vec2(inner_w, meta_row_h),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let has_server =
                                        task.server_country_code.is_some() || task.server_latency_ms.is_some();
                                    let btn_reserve = if show_sha_btn { px(110.0) } else { 0.0 };
                                    let server_reserve = if has_server { px(220.0) } else { 0.0 };
                                    let meta_text = format!(
                                        "{}: {}   {}: {}",
                                        t!("inspector_proto"),
                                        task.negotiated_proto,
                                        t!("inspector_hash"),
                                        task.hash_algo
                                    );
                                    ui.scope(|ui| {
                                        ui.set_max_width((inner_w - btn_reserve - server_reserve).max(120.0));
                                        let resp = ui.add(
                                            egui::Label::new(
                                                RichText::new(meta_text)
                                                    .monospace()
                                                    .size(font_size::small())
                                                    .color(p.text_secondary),
                                            )
                                            .truncate(),
                                        );
                                        if let Some(hex) = &task.sha256_hex {
                                            resp.on_hover_text(format!("SHA-256: {hex}"));
                                        }
                                    });

                                    if has_server {
                                        ui.add_space(px(12.0));
                                        ui.label(
                                            RichText::new(format!("{}:", t!("modal_server")))
                                                .size(font_size::small())
                                                .color(p.text_muted),
                                        );
                                        if let Some(code) = &task.server_country_code {
                                            let (flag_r, _) =
                                                ui.allocate_exact_size(vec2(px(18.0), px(12.0)), Sense::hover());
                                            paint_country_flag(ui.painter(), flag_r, code, p.border);
                                            let cname = country_display_name(code, app.settings.language);
                                            ui.label(
                                                RichText::new(cname)
                                                    .size(font_size::small())
                                                    .color(p.text_primary),
                                            );
                                        }
                                        if let Some(latency_ms) = task.server_latency_ms {
                                            let (tier_key, tier_color) = if latency_ms < 80 {
                                                ("modal_latency_near", p.emerald)
                                            } else if latency_ms < 220 {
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
                                        }
                                    }

                                    if show_sha_btn {
                                        ui.add_space(px(8.0));
                                        ui.scope(|ui| {
                                            ui.spacing_mut().button_padding = vec2(px(7.0), px(1.0));
                                            ui.spacing_mut().interact_size.y = 0.0;
                                            let btn = egui::Button::new(
                                                RichText::new(t!("inspector_calc_sha256").as_ref())
                                                    .size(px(10.5))
                                                    .color(p.sky),
                                            )
                                            .fill(p.alpha(p.sky_btn, 28))
                                            .stroke(Stroke::new(1.0, p.alpha(p.sky, 80)))
                                            .corner_radius(CornerRadius::same(4));
                                            if ui
                                                .add(btn)
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                sha_clicked = true;
                                            }
                                        });
                                    }
                                },
                            );
                            if has_url {
                                ui.add_space(row_gap);
                                ui.allocate_ui_with_layout(
                                    vec2(inner_w, meta_row_h),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(format!("{}: {}", t!("inspector_url"), task.url))
                                                    .monospace()
                                                    .size(font_size::small())
                                                    .color(p.text_muted),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(&task.url);
                                    },
                                );
                            }
                            ui.add_space(row_gap);
                            ui.allocate_ui_with_layout(
                                vec2(inner_w, meta_row_h),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!("{}: {}", t!("inspector_path"), task.path))
                                                .monospace()
                                                .size(font_size::small())
                                                .color(p.text_muted),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        });
                    });
            },
        );
    sha_clicked
}

fn legend_dot(ui: &mut Ui, color: Color32, label: &str, text_color: Color32) {
    ui.label(RichText::new(label).size(font_size::small()).color(text_color));
    let (r, _) = ui.allocate_exact_size(vec2(px(8.5), px(8.5)), Sense::hover());
    ui.painter().rect_filled(r, 2.0, color);
}

fn render_connections(app: &WinDmApp, ui: &mut Ui, task: &Task) {
    let p = app.palette();
    if task.connections.is_empty() {
        ui.add_space(px(32.0));
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(t!("inspector_no_connections").as_ref())
                    .size(font_size::body())
                    .color(p.text_muted),
            );
        });
        return;
    }

    egui::Grid::new("connections_table")
        .num_columns(6)
        .striped(true)
        .spacing(vec2(px(22.0), px(7.0)))
        .min_col_width(px(60.0))
        .show(ui, |ui| {
            for key in [
                "inspector_col_id",
                "inspector_col_addr",
                "inspector_col_proto",
                "inspector_col_speed",
                "inspector_col_range",
                "inspector_col_state",
            ] {
                ui.label(
                    RichText::new(t!(key).as_ref())
                        .monospace()
                        .size(font_size::small())
                        .strong()
                        .color(p.text_secondary),
                );
            }
            ui.end_row();

            for conn in &task.connections {
                ui.label(
                    RichText::new(&conn.id)
                        .monospace()
                        .strong()
                        .size(font_size::small())
                        .color(p.text_primary),
                );
                ui.label(
                    RichText::new(&conn.addr)
                        .monospace()
                        .size(font_size::small())
                        .color(p.text_secondary),
                );
                Frame::NONE
                    .fill(p.bg_elevated)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(px_i8(6), px_i8(2)))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(&conn.proto)
                                .monospace()
                                .size(font_size::badge())
                                .color(p.text_primary),
                        );
                    });
                ui.label(
                    RichText::new(&conn.speed)
                        .monospace()
                        .strong()
                        .size(font_size::small())
                        .color(p.sky),
                );
                ui.label(
                    RichText::new(&conn.range_or_client)
                        .monospace()
                        .size(font_size::small())
                        .color(p.text_secondary),
                );
                ui.label(
                    RichText::new(&conn.state)
                        .monospace()
                        .strong()
                        .size(font_size::small())
                        .color(p.emerald),
                );
                ui.end_row();
            }
        });
}
