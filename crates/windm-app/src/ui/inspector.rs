use egui::{Color32, CornerRadius, Frame, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use rust_i18n::t;
use windm_core::{BucketState, InspectorTab, Task, format_size_mb, format_speed_mbps};

use crate::app::WinDmApp;

pub fn show(app: &mut WinDmApp, ui: &mut Ui) {
    let p = app.palette();
    let selected_id = app.selected_task().map(|t| t.id.clone());

    Frame::NONE
        .fill(p.bg_panel)
        .stroke(Stroke::new(1.0, p.border))
        .show(ui, |ui| {
            ui.set_min_height(240.0);
            ui.set_width(ui.available_width());

            // Inspector Header Tabs
            Frame::NONE
                .stroke(Stroke::new(1.0, p.border_subtle))
                .inner_margin(Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let tabs = [
                            (InspectorTab::Overview, t!("inspector_tab_overview")),
                            (InspectorTab::Files, t!("inspector_tab_files")),
                            (InspectorTab::Peers, t!("inspector_tab_peers")),
                        ];
                        for (tab, label) in tabs {
                            let active = app.inspector_tab == tab;
                            let btn = egui::Button::new(
                                RichText::new(label.as_ref())
                                    .size(11.5)
                                    .color(if active { p.sky } else { p.text_secondary }),
                            )
                            .fill(if active {
                                p.alpha(p.sky_btn, 36)
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6));
                            if ui.add(btn).clicked() {
                                app.inspector_tab = tab;
                            }
                        }

                        if let Some(id) = &selected_id
                            && let Some(task) = app.engine.tasks.iter().find(|t| &t.id == id)
                        {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&task.name)
                                            .monospace()
                                            .size(11.0)
                                            .color(p.text_muted),
                                    )
                                    .truncate(),
                                );
                            });
                        }
                    });
                });

            // Inspector Body
            Frame::NONE.inner_margin(Margin::same(12)).show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("inspector_body_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let Some(id) = selected_id else {
                            ui.add_space(32.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(t!("inspector_empty").as_ref())
                                        .size(12.0)
                                        .color(p.text_muted),
                                );
                            });
                            return;
                        };

                        match app.inspector_tab {
                            InspectorTab::Overview => {
                                if let Some(task) = app.engine.tasks.iter().find(|t| t.id == id) {
                                    render_overview(app, ui, task);
                                }
                            }
                            InspectorTab::Files => {
                                let mut toast_msg: Option<String> = None;
                                if let Some(task) = app.engine.tasks.iter_mut().find(|t| t.id == id) {
                                    for file in &mut task.files {
                                        Frame::NONE
                                            .fill(p.bg_card)
                                            .stroke(Stroke::new(1.0, p.border))
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(10, 7))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    if ui.checkbox(&mut file.checked, "").changed() {
                                                        toast_msg = Some(format!(
                                                            "{} {}",
                                                            if file.checked { "已勾选" } else { "已跳过" },
                                                            file.name
                                                        ));
                                                    }
                                                    let mut rt = RichText::new(&file.name).monospace().size(11.5);
                                                    if file.checked {
                                                        rt = rt.color(p.text_primary);
                                                    } else {
                                                        rt = rt.strikethrough().color(p.text_muted);
                                                    }
                                                    ui.add(egui::Label::new(rt).truncate());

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
                                        ui.add_space(4.0);
                                    }
                                }
                                if let Some(msg) = toast_msg {
                                    app.toasts.push(msg);
                                }
                            }
                            InspectorTab::Peers => {
                                if let Some(task) = app.engine.tasks.iter().find(|t| t.id == id) {
                                    render_connections(app, ui, task);
                                }
                            }
                        }
                    });
            });
        });
}

fn render_overview(app: &WinDmApp, ui: &mut Ui, task: &Task) {
    let p = app.palette();
    let total_w = ui.available_width();
    let gap = 12.0;
    let left_w = ((total_w - gap) * 0.58).max(260.0);
    let right_w = (total_w - gap - left_w).max(180.0);

    ui.horizontal_top(|ui| {
        // Left card: Chunk / Piece Map + Metadata
        ui.allocate_ui_with_layout(
            vec2(left_w, 162.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                Frame::NONE
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width((left_w - 20.0).max(200.0));
                        ui.set_min_height(142.0);
                        ui.vertical(|ui| {
                            let slots = task.buckets.len().max(1);
                            let is_mapped = task.total_pieces as usize > slots;
                            let per_slot = ((task.total_pieces as f64) / (slots as f64)).round().max(1.0) as u32;
                            let map_label = if is_mapped {
                                format!(
                                    "真实分片 {} 块 ({}) · 按比例采样为 {} 格（每格 ≈ {} 块）",
                                    task.total_pieces, task.piece_size_label, slots, per_slot
                                )
                            } else {
                                format!(
                                    "真实分片 {} 块 ({}) · 1:1 实时映射",
                                    task.total_pieces, task.piece_size_label
                                )
                            };

                            let is_bt = task.proto.is_p2p();
                            let done_col = if is_bt { p.violet } else { p.sky_btn_hover };

                            ui.horizontal(|ui| {
                                ui.label(RichText::new(map_label).size(11.0).strong().color(p.text_primary));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    legend_dot(ui, p.bg_hover, &t!("inspector_legend_pending"), p.text_muted);
                                    legend_dot(ui, p.cyan, &t!("inspector_legend_writing"), p.text_muted);
                                    legend_dot(ui, done_col, &t!("inspector_legend_done"), p.text_muted);
                                });
                            });

                            ui.add_space(6.0);

                            // Chunk Grid (8 / 16 / 24 columns)
                            let cols = if slots <= 8 {
                                8
                            } else if slots <= 32 {
                                16
                            } else {
                                24
                            };
                            let rows = slots.div_ceil(cols);
                            let cell_gap = 3.0;
                            let cell_h = 10.0;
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

                            ui.add_space(8.0);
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
                                ui.label(
                                    RichText::new(format!("{}: {}", t!("inspector_hash"), task.hash_algo))
                                        .monospace()
                                        .size(10.5)
                                        .color(p.text_secondary),
                                );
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

        ui.add_space(gap);

        // Right card: Real-time Throughput Sparkline
        ui.allocate_ui_with_layout(
            vec2(right_w, 162.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                Frame::NONE
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width((right_w - 20.0).max(160.0));
                        ui.set_min_height(142.0);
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

                            ui.add_space(8.0);
                            let (plot_rect, _) =
                                ui.allocate_exact_size(vec2(ui.available_width(), 108.0), Sense::hover());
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
    });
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
