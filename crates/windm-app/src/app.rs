use std::time::{Duration, Instant};

use rust_i18n::t;
use windm_core::{
    AppSettings, BatchSpec, CompletedProtoFilter, DownloadingStatusFilter, EngineEvent, InspectorTab, Language,
    MockEngine, NavView, Protocol, Task, TaskStatus, ThemeMode, ToastQueue,
};
use windm_platform::{
    DiskSpaceInfo, ProcessTelemetry, default_download_dir, disk_free_space_for_path, play_completion_chime,
};

use crate::i18n::{apply_language_and_fonts, detect_initial_language};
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
pub struct NewTaskModalState {
    pub open: bool,
    pub tab: NewTaskModalTab,
    pub urls_text: String,
    pub batch: BatchSpec,
    pub use_auth: bool,
    pub auth_user: String,
    pub auth_pass: String,
    pub save_dir: String,
    pub save_dir_disk: DiskSpaceInfo,
}

impl NewTaskModalState {
    pub fn new(default_dir: &str) -> Self {
        Self {
            open: false,
            tab: NewTaskModalTab::Single,
            urls_text: String::new(),
            batch: BatchSpec::default(),
            use_auth: false,
            auth_user: String::new(),
            auth_pass: String::new(),
            save_dir: default_dir.to_string(),
            save_dir_disk: disk_free_space_for_path(default_dir),
        }
    }

    pub fn refresh_disk_info(&mut self) {
        self.save_dir_disk = disk_free_space_for_path(&self.save_dir);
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
    pub engine: MockEngine,
    pub telemetry: ProcessTelemetry,
    pub backend_info: RenderBackendInfo,
    pub default_dir_disk: DiskSpaceInfo,

    pub current_view: NavView,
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

    last_sim_tick: Instant,
    palette: Palette,
}

impl WinDmApp {
    pub fn new(cc: &eframe::CreationContext<'_>, backend_info: RenderBackendInfo) -> Self {
        let initial_lang = detect_initial_language();
        let default_dir = default_download_dir();
        let settings = AppSettings::with_defaults(default_dir.clone(), initial_lang);

        apply_language_and_fonts(&cc.egui_ctx, initial_lang);
        let palette = apply_theme(&cc.egui_ctx, settings.theme);

        let engine = MockEngine::new(&default_dir);
        let selected_task_id = engine.tasks.first().map(|t| t.id.clone());
        let default_dir_disk = disk_free_space_for_path(&default_dir);
        let new_task_modal = NewTaskModalState::new(&default_dir);

        Self {
            settings,
            engine,
            telemetry: ProcessTelemetry::new(),
            backend_info,
            default_dir_disk,
            current_view: NavView::Downloading,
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
            last_sim_tick: Instant::now(),
            palette,
        }
    }

    pub fn palette(&self) -> Palette {
        self.palette
    }

    pub fn set_language(&mut self, ctx: &egui::Context, lang: Language) {
        if self.settings.language != lang {
            self.settings.language = lang;
            apply_language_and_fonts(ctx, lang);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t!("app_title").into_owned()));
            self.toasts.push(format!("Language: {}", lang.native_name()));
        }
    }

    pub fn toggle_theme(&mut self, ctx: &egui::Context) {
        self.settings.theme = match self.settings.theme {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        self.palette = apply_theme(ctx, self.settings.theme);
    }

    pub fn refresh_default_dir_disk(&mut self) {
        self.default_dir_disk = disk_free_space_for_path(&self.settings.download_dir);
    }

    pub fn open_new_task_modal(&mut self) {
        self.new_task_modal.save_dir = self.settings.download_dir.clone();
        self.new_task_modal.refresh_disk_info();
        self.new_task_modal.open = true;
    }

    pub fn filtered_task_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.engine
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
            .collect()
    }

    pub fn selected_task(&self) -> Option<&Task> {
        if let Some(id) = &self.selected_task_id
            && let Some(t) = self.engine.tasks.iter().find(|t| &t.id == id)
        {
            return Some(t);
        }
        self.filtered_task_indices()
            .first()
            .and_then(|&idx| self.engine.tasks.get(idx))
    }

    fn tick_background_state(&mut self) {
        let now = Instant::now();
        self.toasts.retain_alive(now);
        self.telemetry.sample_if_due(Duration::from_millis(1500));

        if now.saturating_duration_since(self.last_sim_tick) >= Duration::from_secs(1) {
            self.last_sim_tick = now;
            let events = self.engine.tick_1s(&self.settings);
            for ev in events {
                match ev {
                    EngineEvent::TaskCompleted { name, .. } => {
                        if self.settings.sound_notify {
                            play_completion_chime();
                        }
                        self.toasts.push(format!("下载完成：{name}"));
                    }
                }
            }
        }
    }

    fn schedule_repaint(&self, ctx: &egui::Context) {
        let is_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if is_minimized {
            // 0% GPU repaint when minimized
            return;
        }

        let has_active_animation = self.engine.tasks.iter().any(|t| t.status == TaskStatus::Active)
            || !self.toasts.is_empty()
            || self.dragging_task_id.is_some();

        if has_active_animation {
            // ~15 Hz smooth pulsing chunks & toast fadeout
            ctx.request_repaint_after(Duration::from_millis(66));
        } else {
            // Idle telemetry / simulation heartbeat
            ctx.request_repaint_after(Duration::from_millis(1000));
        }
    }
}

impl eframe::App for WinDmApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick_background_state();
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
