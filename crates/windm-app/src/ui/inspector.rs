use egui::{Color32, CornerRadius, Frame, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use rust_i18n::t;
use windm_core::{BucketState, InspectorTab, Protocol, Task, TaskStatus, format_size_mb, format_speed_mbps};

use crate::app::WinDmApp;

pub fn show(app: &mut WinDmApp, ui: &mut Ui) {
    let p = app.palette();
    let selected_id = app.selected_task().map(|t| t.id.clone());

    let full_w = ui.available_width();
    let drawer_h = ui.available_height().max(240.0);
    let outer_resp = Frame::NONE
        .fill(p.bg_panel)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.set_width(full_w);
            ui.set_min_height(drawer_h);

            // Inspector Header Tabs (exact 36px height = h-9, gap-1 = 4px, zero-jitter custom tabs)
            let hdr_resp = Frame::NONE
                .inner_margin(Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.set_min_width((full_w - 24.0).max(100.0));
                    ui.allocate_ui_with_layout(
                        vec2((full_w - 24.0).max(100.0), 24.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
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

                            if let Some(task) = app.selected_task() {
                                let task_name = task.name.clone();
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(task_name)
                                                .monospace()
                                                .size(11.0)
                                                .color(p.text_muted),
                                        )
                                        .truncate(),
                                    );
                                });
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
            Frame::NONE.inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                let body_h = ui.available_height().max(120.0);

                if app.inspector_tab == InspectorTab::Overview {
                    let Some(id) = selected_id else {
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), body_h),
                            egui::Layout::centered_and_justified(egui::Direction::TopDown),
                            |ui| {
                                ui.label(
                                    RichText::new(t!("inspector_empty").as_ref())
                                        .size(13.0)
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
                                ui.add_space(32.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new(t!("inspector_empty").as_ref())
                                            .size(13.0)
                                            .color(p.text_muted),
                                    );
                                });
                                return;
                            };

                            match app.inspector_tab {
                                InspectorTab::Overview => {}
                                InspectorTab::Files => {
                                ui.spacing_mut().item_spacing.y = 6.0;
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
                                            .inner_margin(Margin::symmetric(10, 7))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    let mut file_toggled = ui
                                                        .checkbox(&mut file.checked, "")
                                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                        .changed();
                                                    let mut rt = RichText::new(&file.name).monospace().size(11.5);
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
                                                                    .size(11.0)
                                                                    .color(p.text_primary),
                                                            );
                                                            let (bar_r, _) =
                                                                ui.allocate_exact_size(vec2(76.0, 6.0), Sense::hover());
                                                            ui.painter().rect_filled(bar_r, 3.0, p.bg_elevated);
                                                            let fw = bar_r.width() * (file.progress as f32 / 100.0);
                                                            if fw > 0.0 {
                                                                ui.painter().rect_filled(
                                                                    Rect::from_min_size(bar_r.min, vec2(fw, 6.0)),
                                                                    3.0,
                                                                    p.sky_btn_hover,
                                                                );
                                                            }
                                                            ui.label(
                                                                RichText::new(format_size_mb(file.size_mb))
                                                                    .monospace()
                                                                    .size(11.0)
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
    let font = egui::FontId::proportional(11.5);
    let fg = if active { p.sky } else { p.text_secondary };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let desired = vec2(galley.size().x + 20.0, 24.0);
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
            ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
        }
        ui.painter().galley(
            pos2(rect.left() + 10.0, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn render_overview(app: &WinDmApp, ui: &mut Ui, task: &Task, avail_h: f32) -> bool {
    let mut clicked_compute_sha256 = false;
    let p = app.palette();
    let total_w = ui.available_width().max(120.0);
    let gap = 12.0;
    let stacked = total_w < 620.0;
    let (left_w, right_w) = if stacked {
        (total_w, total_w)
    } else {
        let lw = ((total_w - gap) * 0.583).max(160.0);
        let rw = (total_w - gap - lw).max(120.0);
        (lw, rw)
    };
    let card_h = if stacked {
        ((avail_h - gap) * 0.5).max(80.0)
    } else {
        avail_h.max(120.0)
    };

    let render_left_card = |ui: &mut Ui, w: f32| -> bool {
        let mut sha_clicked = false;
        ui.allocate_ui_with_layout(
            vec2(w, card_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                Frame::NONE
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        let inner_w = (w - 24.0).max(80.0);
                        let inner_h = (card_h - 24.0).max(56.0);
                        ui.set_width(inner_w);
                        ui.set_max_width(inner_w);
                        ui.set_min_height(inner_h);
                        ui.set_max_height(inner_h);
                        ui.vertical(|ui| {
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

                            ui.horizontal(|ui| {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    legend_dot(ui, p.bg_hover, &t!("inspector_legend_pending"), p.text_muted);
                                    legend_dot(ui, p.cyan, &t!("inspector_legend_writing"), p.text_muted);
                                    legend_dot(ui, done_col, &t!("inspector_legend_done"), p.text_muted);
                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(map_label)
                                                    .size(11.0)
                                                    .strong()
                                                    .color(p.text_primary),
                                            )
                                            .truncate(),
                                        );
                                    });
                                });
                            });

                            ui.add_space(6.0);

                            // Chunk Grid (8 / 16 / 24 columns) - adaptive height so never overflows or scrolls
                            let cols = if slots <= 8 {
                                8
                            } else if slots <= 32 {
                                16
                            } else {
                                24
                            };
                            let rows = slots.div_ceil(cols);
                            let cell_gap = 3.0;
                            let reserved_for_header_and_meta = if stacked { 56.0 } else { 76.0 };
                            let avail_grid_h = (inner_h - reserved_for_header_and_meta).max(16.0);
                            let cell_h = ((avail_grid_h - (rows.saturating_sub(1)) as f32 * cell_gap)
                                / rows as f32)
                                .clamp(3.0, 12.0);
                            let grid_h = rows as f32 * cell_h + (rows.saturating_sub(1)) as f32 * cell_gap;
                            let (grid_rect, _) =
                                ui.allocate_exact_size(vec2(ui.available_width(), grid_h), Sense::hover());

                            let cell_w =
                                (grid_rect.width() - (cols.saturating_sub(1)) as f32 * cell_gap) / cols as f32;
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

                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(4.0);

                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!("{}: {}", t!("inspector_proto"), task.negotiated_proto))
                                        .monospace()
                                        .size(10.5)
                                        .color(p.text_secondary),
                                );
                                ui.add_space(8.0);
                                let hash_resp = ui.label(
                                    RichText::new(format!("{}: {}", t!("inspector_hash"), task.hash_algo))
                                        .monospace()
                                        .size(10.5)
                                        .color(p.text_secondary),
                                );
                                if let Some(hex) = &task.sha256_hex {
                                    hash_resp.on_hover_text(format!("SHA-256: {hex}"));
                                } else if task.status == TaskStatus::Completed
                                    && !task.file_missing
                                    && !task.hash_algo.contains("...")
                                    && !task.hash_algo.contains("计算中")
                                    && task.proto != Protocol::Bt
                                    && task.proto != Protocol::Magnet
                                {
                                    let btn = egui::Button::new(
                                        RichText::new(t!("inspector_calc_sha256").as_ref())
                                            .size(11.0)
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
                                }
                            });
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{}: {}", t!("inspector_path"), task.path))
                                        .monospace()
                                        .size(10.5)
                                        .color(p.text_muted),
                                )
                                .truncate(),
                            );
                        });
                    });
            },
        );
        sha_clicked
    };

    let render_right_card = |ui: &mut Ui, w: f32| {
        ui.allocate_ui_with_layout(
            vec2(w, card_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                Frame::NONE
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        let inner_w = (w - 24.0).max(80.0);
                        let inner_h = (card_h - 24.0).max(56.0);
                        ui.set_width(inner_w);
                        ui.set_max_width(inner_w);
                        ui.set_min_height(inner_h);
                        ui.set_max_height(inner_h);
                        ui.vertical(|ui| {
                            let stroke_col = if task.proto.is_p2p() {
                                p.violet
                            } else {
                                p.sky_btn_hover
                            };
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(t!("inspector_sparkline_title").as_ref())
                                        .size(11.5)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format_speed_mbps(task.down_speed))
                                            .monospace()
                                            .size(11.0)
                                            .color(p.sky),
                                    );
                                });
                            });

                            ui.add_space(6.0);
                            let plot_h = (inner_h - 28.0).max(28.0);
                            let (plot_rect, _) =
                                ui.allocate_exact_size(vec2(ui.available_width(), plot_h), Sense::hover());
                            paint_sparkline(
                                ui.painter(),
                                plot_rect,
                                &task.speed_history,
                                stroke_col,
                                p.alpha(stroke_col, 42),
                            );
                        });
                    });
            },
        );
    };

    if stacked {
        ui.spacing_mut().item_spacing.y = gap;
        clicked_compute_sha256 = render_left_card(ui, left_w);
        render_right_card(ui, right_w);
    } else {
        ui.spacing_mut().item_spacing.x = gap;
        ui.horizontal_top(|ui| {
            clicked_compute_sha256 = render_left_card(ui, left_w);
            render_right_card(ui, right_w);
        });
    }
    clicked_compute_sha256
}

fn legend_dot(ui: &mut Ui, color: Color32, label: &str, text_color: Color32) {
    ui.label(RichText::new(label).size(10.0).color(text_color));
    let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
    ui.painter().rect_filled(r, 2.0, color);
}

fn paint_sparkline(painter: &egui::Painter, rect: Rect, data: &[f64], stroke_col: Color32, fill_col: Color32) {
    if data.len() < 2 || rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let max_val = data
        .iter()
        .copied()
        .fold(20.0_f64, f64::max)
        * 1.15;
    let step_x = rect.width() / (data.len() - 1) as f32;

    let mut pts: Vec<Pos2> = Vec::with_capacity(data.len());
    for (i, &v) in data.iter().enumerate() {
        let x = rect.left() + i as f32 * step_x;
        let norm = (v / max_val).clamp(0.0, 1.0) as f32;
        let y = rect.bottom() - norm * (rect.height() - 8.0) - 3.0;
        pts.push(pos2(x, y));
    }

    // Subtle filled area beneath curve using vertical quads
    for pair in pts.windows(2) {
        let poly = vec![
            pair[0],
            pair[1],
            pos2(pair[1].x, rect.bottom()),
            pos2(pair[0].x, rect.bottom()),
        ];
        painter.add(egui::Shape::convex_polygon(poly, fill_col, Stroke::NONE));
    }

    painter.add(egui::Shape::line(pts, Stroke::new(1.8, stroke_col)));
}

fn render_connections(app: &WinDmApp, ui: &mut Ui, task: &Task) {
    let p = app.palette();
    if task.connections.is_empty() {
        ui.add_space(28.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(t!("inspector_no_connections").as_ref())
                    .size(12.0)
                    .color(p.text_muted),
            );
        });
        return;
    }

    egui::Grid::new("connections_table")
        .num_columns(6)
        .striped(true)
        .spacing(vec2(20.0, 6.0))
        .min_col_width(56.0)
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
                        .size(11.0)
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
                        .size(11.0)
                        .color(p.text_primary),
                );
                ui.label(
                    RichText::new(&conn.addr)
                        .monospace()
                        .size(11.0)
                        .color(p.text_secondary),
                );
                Frame::NONE
                    .fill(p.bg_elevated)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(5, 1))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(&conn.proto)
                                .monospace()
                                .size(10.5)
                                .color(p.text_primary),
                        );
                    });
                ui.label(
                    RichText::new(&conn.speed)
                        .monospace()
                        .strong()
                        .size(11.0)
                        .color(p.sky),
                );
                ui.label(
                    RichText::new(&conn.range_or_client)
                        .monospace()
                        .size(11.0)
                        .color(p.text_secondary),
                );
                ui.label(
                    RichText::new(&conn.state)
                        .monospace()
                        .strong()
                        .size(11.0)
                        .color(p.emerald),
                );
                ui.end_row();
            }
        });
}
