use std::path::Path;
use std::time::{Duration, Instant};

use rust_i18n::t;
use windm_core::{
    AppSettings, BatchSpec, CompletedProtoFilter, DownloadingStatusFilter, InspectorTab, Language, NavView, Protocol,
    Task, TaskStatus, ThemeMode, ToastQueue, match_clipboard_download_url,
};
use windm_platform::{
    ClipboardWatcher, DiskSpaceInfo, ProcessTelemetry, default_download_dir, disk_free_space_for_path,
};

use crate::i18n::{apply_language_and_fonts, detect_initial_language};
use crate::runtime::{EngineRuntime, UrlProbeResult};
use crate::theme::{Palette, apply_theme};
use crate::ui;

#[derive(Debug, Clone)]
pub struct RenderBackendInfo {
    pub is_gpu: bool,
    pub short_label: String,
    pub detail_label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewTaskModalTab {
    Single,
    Batch,
}

#[derive(Debug, Clone)]
pub enum UrlProbeState {
    Idle,
    Probing,
    Ready(UrlProbeResult),
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct NewTaskModalState {
    pub open: bool,
    pub tab: NewTaskModalTab,
    pub urls_text: String,
    pub url_placeholder: Option<String>,
    pub batch: BatchSpec,
    pub num_from_text: String,
    pub num_to_text: String,
    pub num_width_text: String,
    pub use_auth: bool,
    pub auth_user: String,
    pub auth_pass: String,
    pub save_dir: String,
    pub save_dir_disk: DiskSpaceInfo,
    pub probe_seq: u64,
    pub probe_target_url: String,
    pub probe_last_edit: Option<Instant>,
    pub probe_last_sent_url: String,
    pub probe_state: UrlProbeState,
}

impl NewTaskModalState {
    pub fn new(default_dir: &str) -> Self {
        let batch = BatchSpec::default();
        Self {
            open: false,
            tab: NewTaskModalTab::Single,
            urls_text: String::new(),
            url_placeholder: None,
            num_from_text: batch.num_from.to_string(),
            num_to_text: batch.num_to.to_string(),
            num_width_text: batch.num_width.to_string(),
            batch,
            use_auth: false,
            auth_user: String::new(),
            auth_pass: String::new(),
            save_dir: default_dir.to_string(),
            save_dir_disk: disk_free_space_for_path(default_dir),
            probe_seq: 0,
            probe_target_url: String::new(),
            probe_last_edit: None,
            probe_last_sent_url: String::new(),
            probe_state: UrlProbeState::Idle,
        }
    }

    pub fn refresh_disk_info(&mut self) {
        self.save_dir_disk = disk_free_space_for_path(&self.save_dir);
    }

    pub fn reset_probe(&mut self) {
        self.probe_seq = self.probe_seq.wrapping_add(1);
        self.probe_target_url.clear();
        self.probe_last_edit = None;
        self.probe_last_sent_url.clear();
        self.probe_state = UrlProbeState::Idle;
    }
}

#[derive(Debug, Clone)]
pub enum DeleteConfirmState {
    Closed,
    Single {
        task_id: String,
        task_name: String,
        file_missing: bool,
        delete_local_file: bool,
    },
    ClearCompleted {
        count: usize,
        delete_local_files: bool,
    },
}

pub struct WinDmApp {
    pub settings: AppSettings,
    pub tasks: Vec<Task>,
    pub dht_nodes: u32,
    pub runtime: EngineRuntime,
    pub telemetry: ProcessTelemetry,
    pub backend_info: RenderBackendInfo,
    pub default_dir_disk: DiskSpaceInfo,

    pub current_view: NavView,
    pub previous_list_view: NavView,
    pub sub_status_filter: DownloadingStatusFilter,
    pub completed_proto_filter: CompletedProtoFilter,
    pub search_query: String,
    pub selected_task_id: Option<String>,
    pub inspector_tab: InspectorTab,
    pub inspector_open: bool,

    pub mobile_sidebar_open: bool,
    pub dragging_task_id: Option<String>,
    pub new_task_modal: NewTaskModalState,
    pub delete_modal: DeleteConfirmState,
    pub toasts: ToastQueue,
    pub clipboard_watcher: ClipboardWatcher,
    pub global_down_history: Vec<f64>,
    pub global_up_history: Vec<f64>,

    pending_theme_toggle: bool,
    last_db_checkpoint: Instant,
    last_speed_sample: Instant,
    palette: Palette,
}

impl WinDmApp {
    pub fn new(cc: &eframe::CreationContext<'_>, backend_info: RenderBackendInfo) -> Self {
        let initial_lang = detect_initial_language();
        let default_dir = default_download_dir();
        let mut runtime = EngineRuntime::new();
        let (settings, mut tasks) = runtime.load_initial_state(default_dir, initial_lang);

        apply_language_and_fonts(&cc.egui_ctx, settings.language);
        let palette = apply_theme(&cc.egui_ctx, settings.theme);
        cc.egui_ctx
            .send_viewport_cmd(egui::ViewportCommand::Title(t!("app_title").into_owned()));

        if settings.auto_resume {
            runtime.reconcile_queue(&mut tasks, &settings);
        }

        let selected_task_id = tasks.first().map(|t| t.id.clone());
        let default_dir_disk = disk_free_space_for_path(&settings.download_dir);
        let new_task_modal = NewTaskModalState::new(&settings.download_dir);

        Self {
            settings,
            tasks,
            dht_nodes: 0,
            runtime,
            telemetry: ProcessTelemetry::new(),
            backend_info,
            default_dir_disk,
            current_view: NavView::Downloading,
            previous_list_view: NavView::Downloading,
            sub_status_filter: DownloadingStatusFilter::All,
            completed_proto_filter: CompletedProtoFilter::All,
            search_query: String::new(),
            selected_task_id,
            inspector_tab: InspectorTab::Overview,
            inspector_open: true,
            mobile_sidebar_open: false,
            dragging_task_id: None,
            new_task_modal,
            delete_modal: DeleteConfirmState::Closed,
            toasts: ToastQueue::default(),
            clipboard_watcher: ClipboardWatcher::new(Duration::from_millis(450)),
            global_down_history: vec![0.0; 30],
            global_up_history: vec![0.0; 30],
            pending_theme_toggle: false,
            last_db_checkpoint: Instant::now(),
            last_speed_sample: Instant::now(),
            palette,
        }
    }

    pub fn palette(&self) -> Palette {
        self.palette
    }

    pub fn total_down_speed(&self) -> f64 {
        self.tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Active)
            .map(|t| t.down_speed)
            .sum()
    }

    pub fn total_up_speed(&self) -> f64 {
        self.tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Active || (t.status == TaskStatus::Completed && t.seeding))
            .map(|t| t.up_speed)
            .sum()
    }

    pub fn save_settings(&self) {
        self.runtime.sync_rate_limit(&self.settings);
        self.runtime.save_settings(&self.settings);
    }

    pub fn save_tasks(&self) {
        self.runtime.save_tasks(&self.tasks);
    }

    pub fn reconcile_queue(&mut self) {
        self.runtime.reconcile_queue(&mut self.tasks, &self.settings);
    }

    pub fn refresh_completed_files(&mut self) -> usize {
        let mut missing = 0usize;
        for task in &mut self.tasks {
            if task.status == TaskStatus::Completed {
                task.file_missing = !Path::new(&task.path).exists();
                if task.file_missing {
                    missing += 1;
                }
            }
        }
        self.save_tasks();
        missing
    }

    pub fn set_language(&mut self, ctx: &egui::Context, lang: Language) {
        if self.settings.language != lang {
            self.settings.language = lang;
            apply_language_and_fonts(ctx, lang);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t!("app_title").into_owned()));
            self.save_settings();
            ctx.request_repaint();
        }
    }

    /// Defer theme switch to the start of the next frame's `logic()` + immediate repaint
    /// so every panel and `egui::Visuals` border switches atomically with zero flicker.
    pub fn request_theme_toggle(&mut self, ctx: &egui::Context) {
        self.pending_theme_toggle = true;
        ctx.request_repaint();
    }

    fn apply_pending_theme_toggle(&mut self, ctx: &egui::Context) {
        if self.pending_theme_toggle {
            self.pending_theme_toggle = false;
            self.settings.theme = match self.settings.theme {
                ThemeMode::Dark => ThemeMode::Light,
                ThemeMode::Light => ThemeMode::Dark,
            };
            self.palette = apply_theme(ctx, self.settings.theme);
            self.save_settings();
            ctx.request_repaint();
        }
    }

    pub fn refresh_default_dir_disk(&mut self) {
        self.default_dir_disk = disk_free_space_for_path(&self.settings.download_dir);
    }

    pub fn open_new_task_modal(&mut self) {
        self.new_task_modal.save_dir = self.settings.download_dir.clone();
        self.new_task_modal.refresh_disk_info();
        self.new_task_modal.open = true;
    }

    pub fn open_new_task_modal_with_url(&mut self, url: String) {
        self.new_task_modal.tab = NewTaskModalTab::Single;
        self.new_task_modal.urls_text = url;
        self.new_task_modal.save_dir = self.settings.download_dir.clone();
        self.new_task_modal.refresh_disk_info();
        self.new_task_modal.reset_probe();
        self.new_task_modal.open = true;
    }

    pub fn filtered_task_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut indices: Vec<usize> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| {
                match self.current_view {
                    NavView::Downloading => {
                        if !task.status.is_downloading_view() {
                            return false;
                        }
                        let ok = match self.sub_status_filter {
                            DownloadingStatusFilter::All => true,
                            DownloadingStatusFilter::Active => task.status == TaskStatus::Active,
                            DownloadingStatusFilter::Queued => task.status == TaskStatus::Queued,
                            DownloadingStatusFilter::Paused => task.status == TaskStatus::Paused,
                            DownloadingStatusFilter::Failed => task.status == TaskStatus::Failed,
                        };
                        if !ok {
                            return false;
                        }
                    }
                    NavView::Completed => {
                        if task.status != TaskStatus::Completed {
                            return false;
                        }
                        let ok = match self.completed_proto_filter {
                            CompletedProtoFilter::All => true,
                            CompletedProtoFilter::Http => task.proto == Protocol::Http,
                            CompletedProtoFilter::Ftp => task.proto == Protocol::Ftp,
                            CompletedProtoFilter::Bt => task.proto == Protocol::Bt,
                            CompletedProtoFilter::Magnet => task.proto == Protocol::Magnet,
                        };
                        if !ok {
                            return false;
                        }
                    }
                    NavView::Settings => return false,
                }

                if !q.is_empty() {
                    let name_hit = task.name.to_ascii_lowercase().contains(&q);
                    let proto_hit = task.proto.search_key().contains(&q);
                    if !name_hit && !proto_hit {
                        return false;
                    }
                }
                true
            })
            .map(|(i, _)| i)
            .collect();

        if self.current_view == NavView::Completed {
            indices.sort_by(|&a, &b| {
                let ta = self.tasks[a].completed_at.unwrap_or(0);
                let tb = self.tasks[b].completed_at.unwrap_or(0);
                tb.cmp(&ta).then_with(|| b.cmp(&a))
            });
        }

        indices
    }

    pub fn selected_task(&self) -> Option<&Task> {
        let indices = self.filtered_task_indices();
        if let Some(id) = &self.selected_task_id
            && let Some(&idx) = indices.iter().find(|&&i| self.tasks[i].id == *id)
        {
            return self.tasks.get(idx);
        }
        indices.first().and_then(|&idx| self.tasks.get(idx))
    }

    fn tick_background_state(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain_alive(now);
        self.telemetry.sample_if_due(Duration::from_millis(1500));

        self.runtime
            .poll_events(&mut self.tasks, &mut self.dht_nodes, &self.settings, &mut self.toasts);

        for (seq, _url, res) in self.runtime.drain_url_probes() {
            if seq == self.new_task_modal.probe_seq {
                self.new_task_modal.probe_state = match res {
                    Ok(info) => UrlProbeState::Ready(info),
                    Err(e) => UrlProbeState::Failed(e),
                };
                ctx.request_repaint();
            }
        }

        if self.new_task_modal.open
            && self.new_task_modal.tab == NewTaskModalTab::Single
            && !self.new_task_modal.probe_target_url.is_empty()
            && self.new_task_modal.probe_target_url != self.new_task_modal.probe_last_sent_url
            && self
                .new_task_modal
                .probe_last_edit
                .is_some_and(|t| now.saturating_duration_since(t) >= Duration::from_millis(380))
        {
            let target = self.new_task_modal.probe_target_url.clone();
            self.new_task_modal.probe_seq = self.new_task_modal.probe_seq.wrapping_add(1);
            self.new_task_modal.probe_last_sent_url = target.clone();
            self.new_task_modal.probe_last_edit = None;
            self.new_task_modal.probe_state = UrlProbeState::Probing;
            self.runtime.probe_url(
                self.new_task_modal.probe_seq,
                target,
                &self.settings,
                self.new_task_modal.use_auth,
                self.new_task_modal.auth_user.clone(),
                self.new_task_modal.auth_pass.clone(),
            );
            ctx.request_repaint();
        }

        if self.settings.clipboard_monitor
            && let Some(clip_text) = self.clipboard_watcher.poll_changed_text()
            && let Some(url) = match_clipboard_download_url(
                &clip_text,
                &self.settings.clipboard_file_types,
                &self.settings.clipboard_excluded_sites,
            )
        {
            self.open_new_task_modal_with_url(url);
            self.toasts.push(rust_i18n::t!("toast_clipboard_captured").as_ref());
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        }

        // Sample global down/up throughput every 500ms for the sidebar dual-line sparkline
        if now.saturating_duration_since(self.last_speed_sample) >= Duration::from_millis(500) {
            self.last_speed_sample = now;
            let down = self.total_down_speed();
            let up = self.total_up_speed();
            self.global_down_history.push(down);
            if self.global_down_history.len() > 30 {
                self.global_down_history.remove(0);
            }
            self.global_up_history.push(up);
            if self.global_up_history.len() > 30 {
                self.global_up_history.remove(0);
            }
        }

        // Checkpoint active download segment bitmaps to SQLite WAL every 5s for crash-safe resume
        if self.runtime.active_count() > 0
            && now.saturating_duration_since(self.last_db_checkpoint) >= Duration::from_secs(5)
        {
            self.last_db_checkpoint = now;
            self.save_tasks();
        }
    }

    fn schedule_repaint(&self, ctx: &egui::Context) {
        let is_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if is_minimized {
            if self.settings.clipboard_monitor {
                ctx.request_repaint_after(Duration::from_millis(450));
            }
            return;
        }

        let has_active_animation = self.tasks.iter().any(|t| t.status == TaskStatus::Active)
            || !self.toasts.is_empty()
            || self.dragging_task_id.is_some();

        if has_active_animation {
            ctx.request_repaint_after(Duration::from_millis(66));
        } else if self.new_task_modal.open
            && (self.new_task_modal.probe_last_edit.is_some()
                || matches!(self.new_task_modal.probe_state, UrlProbeState::Probing))
        {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if self.settings.clipboard_monitor {
            ctx.request_repaint_after(Duration::from_millis(450));
        } else {
            ctx.request_repaint_after(Duration::from_millis(1000));
        }
    }
}

impl eframe::App for WinDmApp {
    fn on_exit(&mut self) {
        for t in &self.tasks {
            if self.runtime.is_running(&t.id) {
                self.runtime.pause_task(&t.id);
            }
        }
        self.save_settings();
        self.save_tasks();
    }
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.apply_pending_theme_toggle(ctx);
        self.tick_background_state(ctx);
        self.schedule_repaint(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let is_narrow = screen.width() < 1024.0;
        if !is_narrow {
            self.mobile_sidebar_open = false;
        }

        // 1. Top Native Toolbar (48px)
        ui::topbar::show(self, ui, is_narrow);

        // 2. Bottom Native Status Bar (28px)
        ui::statusbar::show(self, ui);

        // 3. Docked Left Sidebar (>= 1024px)
        if !is_narrow {
            ui::sidebar::show_docked(self, ui);
        }

        // 4. Main Center Content Area
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(self.palette.bg_canvas))
            .show(ui, |ui| match self.current_view {
                NavView::Settings => ui::settings_view::show(self, &ctx, ui),
                NavView::Downloading | NavView::Completed => {
                    ui::task_list::show(self, ui);
                }
            });

        // 5. Floating Overlay Sidebar (< 1024px)
        if is_narrow && self.mobile_sidebar_open {
            ui::sidebar::show_overlay(self, &ctx, screen);
        }

        // 6. Modals
        if self.new_task_modal.open {
            ui::modal_new_task::show(self, &ctx, screen);
        }
        if !matches!(self.delete_modal, DeleteConfirmState::Closed) {
            ui::modal_delete::show(self, &ctx, screen);
        }

        // 7. Non-blocking Toast Overlay
        ui::toast_overlay::show(self, &ctx);
    }
}
