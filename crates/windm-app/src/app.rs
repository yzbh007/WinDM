use std::path::Path;
use std::time::{Duration, Instant};

use rust_i18n::t;
use windm_core::{
    AppSettings, BatchSpec, CompletedProtoFilter, DownloadingStatusFilter, InspectorTab, Language, NavView, Task,
    TaskStatus, ThemeMode, ToastQueue, match_clipboard_download_url,
};
use windm_engine_bt::{TorrentPreview, parse_torrent_bytes};
use windm_platform::{
    ClipboardWatcher, DiskSpaceInfo, ProcessTelemetry, default_download_dir, disk_free_space_for_path,
    set_window_titlebar_appearance,
};

use crate::i18n::{apply_language_and_fonts, detect_initial_language};
use crate::runtime::{EngineRuntime, UrlProbeResult};
use crate::theme::{Palette, apply_theme};
use crate::ui;

#[derive(Debug, Clone)]
pub struct RenderBackendInfo {
    pub is_gpu: bool,
    pub detail_label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewTaskModalTab {
    Single,
    Torrent,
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
pub struct ProbeSlot {
    pub seq: u64,
    pub target_url: String,
    pub last_edit: Option<Instant>,
    pub last_sent_url: String,
    pub state: UrlProbeState,
}

impl Default for ProbeSlot {
    fn default() -> Self {
        Self {
            seq: 0,
            target_url: String::new(),
            last_edit: None,
            last_sent_url: String::new(),
            state: UrlProbeState::Idle,
        }
    }
}

#[derive(Debug, Clone)]
pub struct NewTaskModalState {
    pub open: bool,
    pub tab: NewTaskModalTab,
    pub urls_text: String,
    pub torrent_file_path: Option<String>,
    pub torrent_file_size: u64,
    pub torrent_preview: Option<TorrentPreview>,
    pub torrent_error: Option<String>,
    pub submit_errors: [Option<String>; 3],
    pub batch: BatchSpec,
    pub num_from_text: String,
    pub num_to_text: String,
    pub num_width_text: String,
    pub use_auth: bool,
    pub auth_user: String,
    pub auth_pass: String,
    pub save_dir: String,
    pub save_dir_disk: DiskSpaceInfo,
    pub next_probe_seq: u64,
    pub single_probe: ProbeSlot,
    pub batch_probe: ProbeSlot,
    pub bt_append_hash: String,
    pub bt_append_selected: Vec<bool>,
}

impl NewTaskModalState {
    pub fn new(default_dir: &str) -> Self {
        let batch = BatchSpec::default();
        Self {
            open: false,
            tab: NewTaskModalTab::Single,
            urls_text: String::new(),
            torrent_file_path: None,
            torrent_file_size: 0,
            torrent_preview: None,
            torrent_error: None,
            submit_errors: [None, None, None],
            num_from_text: batch.num_from.to_string(),
            num_to_text: batch.num_to.to_string(),
            num_width_text: batch.num_width.to_string(),
            batch,
            use_auth: false,
            auth_user: String::new(),
            auth_pass: String::new(),
            save_dir: default_dir.to_string(),
            save_dir_disk: disk_free_space_for_path(default_dir),
            next_probe_seq: 1,
            single_probe: ProbeSlot::default(),
            batch_probe: ProbeSlot::default(),
            bt_append_hash: String::new(),
            bt_append_selected: Vec::new(),
        }
    }

    fn tab_index(tab: NewTaskModalTab) -> usize {
        match tab {
            NewTaskModalTab::Single => 0,
            NewTaskModalTab::Torrent => 1,
            NewTaskModalTab::Batch => 2,
        }
    }

    pub fn active_submit_error(&self) -> Option<&str> {
        self.submit_errors[Self::tab_index(self.tab)].as_deref()
    }

    pub fn set_submit_error(&mut self, tab: NewTaskModalTab, msg: String) {
        self.submit_errors[Self::tab_index(tab)] = Some(msg);
    }

    pub fn clear_submit_error(&mut self, tab: NewTaskModalTab) {
        self.submit_errors[Self::tab_index(tab)] = None;
    }

    pub fn load_local_torrent_file(&mut self, path: String) {
        const MAX_TORRENT_BYTES: u64 = 10 * 1024 * 1024;
        self.tab = NewTaskModalTab::Torrent;
        self.torrent_file_path = Some(path.clone());
        self.torrent_file_size = 0;
        self.torrent_preview = None;
        self.torrent_error = None;
        self.clear_submit_error(NewTaskModalTab::Torrent);

        match std::fs::metadata(&path) {
            Ok(meta) if meta.len() > MAX_TORRENT_BYTES => {
                self.torrent_file_size = meta.len();
                self.torrent_error = Some("种子文件超过 10 MB 限制".to_string());
                return;
            }
            Ok(meta) => {
                self.torrent_file_size = meta.len();
            }
            Err(e) => {
                self.torrent_error = Some(e.to_string());
                return;
            }
        }

        match std::fs::read(&path) {
            Ok(bytes) => match parse_torrent_bytes(&bytes) {
                Ok(preview) => {
                    self.torrent_preview = Some(preview);
                }
                Err(e) => {
                    self.torrent_error = Some(e.to_string());
                }
            },
            Err(e) => {
                self.torrent_error = Some(e.to_string());
            }
        }
    }

    pub fn clear_local_torrent(&mut self) {
        self.torrent_file_path = None;
        self.torrent_file_size = 0;
        self.torrent_preview = None;
        self.torrent_error = None;
        self.clear_submit_error(NewTaskModalTab::Torrent);
    }

    pub fn refresh_disk_info(&mut self) {
        self.save_dir_disk = disk_free_space_for_path(&self.save_dir);
    }

    pub fn reset_single_probe(&mut self) {
        self.next_probe_seq = self.next_probe_seq.wrapping_add(1);
        self.clear_submit_error(NewTaskModalTab::Single);
        self.single_probe = ProbeSlot {
            seq: self.next_probe_seq,
            ..ProbeSlot::default()
        };
    }

    pub fn reset_batch_probe(&mut self) {
        self.next_probe_seq = self.next_probe_seq.wrapping_add(1);
        self.clear_submit_error(NewTaskModalTab::Batch);
        self.batch_probe = ProbeSlot {
            seq: self.next_probe_seq,
            ..ProbeSlot::default()
        };
    }

    pub fn reset_form(&mut self, default_dir: &str) {
        let next_seq = self.next_probe_seq.wrapping_add(1);
        *self = Self::new(default_dir);
        self.next_probe_seq = next_seq;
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
        filter: CompletedProtoFilter,
        delete_local_files: bool,
    },
    ClearDownloading {
        count: usize,
        filter: DownloadingStatusFilter,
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
    pub updater: crate::updater::UpdaterHandle,

    pub current_view: NavView,
    pub previous_list_view: NavView,
    pub sub_status_filter: DownloadingStatusFilter,
    pub completed_proto_filter: CompletedProtoFilter,
    pub search_query: String,
    pub selected_task_id: Option<String>,
    pub inspector_tab: InspectorTab,
    pub inspector_open: bool,

    pub mobile_sidebar_open: bool,
    pub pending_scroll_to_updates: bool,
    pub dragging_task_id: Option<String>,
    pub new_task_modal: NewTaskModalState,
    pub delete_modal: DeleteConfirmState,
    pub reset_settings_modal_open: bool,
    pub toasts: ToastQueue,
    pub clipboard_watcher: ClipboardWatcher,
    pub global_down_history: Vec<f64>,
    pub global_up_history: Vec<f64>,

    pending_theme_toggle: bool,
    pending_ui_scale_percent: Option<u16>,
    last_db_checkpoint: Instant,
    last_speed_sample: Instant,
    palette: Palette,
    applied_titlebar_dark: Option<bool>,
}

impl WinDmApp {
    pub fn new(cc: &eframe::CreationContext<'_>, backend_info: RenderBackendInfo) -> Self {
        let initial_lang = detect_initial_language();
        let default_dir = default_download_dir();
        let mut runtime = EngineRuntime::new();
        let (settings, mut tasks) = runtime.load_initial_state(default_dir, initial_lang);
        let mut toasts = ToastQueue::default();
        if let Some(warn) = runtime.take_startup_warning() {
            toasts.push(warn);
        }

        crate::theme::set_ui_scale_percent(settings.ui_scale_percent);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        apply_language_and_fonts(&cc.egui_ctx, settings.language);
        let palette = apply_theme(&cc.egui_ctx, settings.theme);
        cc.egui_ctx
            .send_viewport_cmd(egui::ViewportCommand::Title(t!("app_title").into_owned()));

        if settings.auto_resume {
            runtime.reconcile_queue(&mut tasks, &settings);
        }
        runtime.restore_seeding_tasks(&mut tasks, &settings);

        let selected_task_id = tasks.first().map(|t| t.id.clone());
        let default_dir_disk = disk_free_space_for_path(&settings.download_dir);
        let new_task_modal = NewTaskModalState::new(&settings.download_dir);
        let wake_ctx = cc.egui_ctx.clone();
        let clipboard_watcher = ClipboardWatcher::new(settings.clipboard_monitor, move || {
            wake_ctx.request_repaint();
        });
        let mut updater = crate::updater::UpdaterHandle::new(runtime.tokio_handle());
        if settings.auto_check_updates {
            updater.check_for_updates(&settings, cc.egui_ctx.clone());
        }

        Self {
            settings,
            tasks,
            dht_nodes: 0,
            runtime,
            telemetry: ProcessTelemetry::new(),
            backend_info,
            default_dir_disk,
            updater,
            current_view: NavView::Downloading,
            previous_list_view: NavView::Downloading,
            sub_status_filter: DownloadingStatusFilter::All,
            completed_proto_filter: CompletedProtoFilter::All,
            search_query: String::new(),
            selected_task_id,
            inspector_tab: InspectorTab::Overview,
            inspector_open: true,
            mobile_sidebar_open: false,
            pending_scroll_to_updates: false,
            dragging_task_id: None,
            new_task_modal,
            delete_modal: DeleteConfirmState::Closed,
            reset_settings_modal_open: false,
            toasts,
            clipboard_watcher,
            global_down_history: vec![0.0; 120],
            global_up_history: vec![0.0; 120],
            pending_theme_toggle: false,
            pending_ui_scale_percent: None,
            last_db_checkpoint: Instant::now(),
            last_speed_sample: Instant::now(),
            palette,
            applied_titlebar_dark: None,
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

    pub fn reset_settings_to_defaults(&mut self, ctx: &egui::Context) {
        let defaults = AppSettings::with_defaults(default_download_dir(), detect_initial_language());
        let lang_changed = self.settings.language != defaults.language;
        let theme_changed = self.settings.theme != defaults.theme;
        let scale_changed = self.settings.ui_scale_percent != defaults.ui_scale_percent;

        self.settings = defaults;

        if lang_changed {
            apply_language_and_fonts(ctx, self.settings.language);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t!("app_title").into_owned()));
        }
        if theme_changed {
            self.palette = apply_theme(ctx, self.settings.theme);
        }
        if scale_changed {
            self.request_ui_scale_percent(ctx, self.settings.ui_scale_percent);
        }

        self.clipboard_watcher.set_enabled(self.settings.clipboard_monitor);
        self.refresh_default_dir_disk();
        self.runtime.enforce_seeding_limit(&mut self.tasks, &self.settings);
        self.reconcile_queue();
        self.save_settings();
        self.toasts.push(t!("toast_settings_reset").as_ref());
        ctx.request_repaint();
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
            if task.status == TaskStatus::Completed && task.refresh_file_presence() {
                missing += 1;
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

    /// Defer UI scale switch to the start of the next frame's `logic()` + immediate repaint
    /// so every panel, font size, and layout dimension updates atomically with zero mid-frame jitter.
    pub fn request_ui_scale_percent(&mut self, ctx: &egui::Context, percent: u16) {
        self.pending_ui_scale_percent = Some(percent);
        ctx.request_repaint();
    }

    fn sync_viewport_for_ui_scale(&self, ctx: &egui::Context, old_scale: f32, new_scale: f32) {
        let max_inner = ctx
            .input(|i| i.viewport().monitor_size)
            .map(|m| crate::theme::layout::max_inner_from_monitor([m.x, m.y]))
            .or_else(|| {
                windm_platform::primary_work_area_logical().map(crate::theme::layout::max_inner_from_work_area)
            });
        let min_size = crate::theme::layout::min_window_size(max_inner);
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
            min_size[0],
            min_size[1],
        )));

        let (is_maximized, cur_size) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.maximized.unwrap_or(false), vp.inner_rect.map(|r| r.size()))
        });
        if !is_maximized
            && old_scale > 0.0
            && (new_scale - old_scale).abs() > f32::EPSILON
            && let Some(cur) = cur_size
        {
            let ratio = new_scale / old_scale;
            let mut target_w = (cur.x * ratio).round().max(min_size[0]);
            let mut target_h = (cur.y * ratio).round().max(min_size[1]);
            if let Some([max_w, max_h]) = max_inner {
                target_w = target_w.min(max_w).max(min_size[0]);
                target_h = target_h.min(max_h).max(min_size[1]);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(target_w, target_h)));
        }
    }

    fn apply_pending_ui_scale(&mut self, ctx: &egui::Context) {
        if let Some(percent) = self.pending_ui_scale_percent.take() {
            let old_scale = crate::theme::ui_scale();
            self.settings.ui_scale_percent = percent;
            let new_scale = crate::theme::set_ui_scale_percent(percent);
            self.palette = apply_theme(ctx, self.settings.theme);
            self.sync_viewport_for_ui_scale(ctx, old_scale, new_scale);
            self.save_settings();
            ctx.request_repaint();
        }
    }

    fn handle_ui_scale_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (zoom_in, zoom_out, zoom_reset) = ctx.input(|i| {
            if !i.modifiers.command || i.modifiers.alt {
                return (false, false, false);
            }
            let z_in = i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals);
            let z_out = i.key_pressed(egui::Key::Minus);
            let z_reset = i.key_pressed(egui::Key::Num0);
            (z_in, z_out, z_reset)
        });
        if !zoom_in && !zoom_out && !zoom_reset {
            return;
        }

        const MANUAL_STEPS: [u16; 8] = [90, 100, 110, 125, 140, 150, 175, 200];
        let current_pct = (crate::theme::ui_scale() * 100.0).round() as u16;
        let next_percent = if zoom_reset {
            0
        } else if zoom_in {
            MANUAL_STEPS
                .iter()
                .copied()
                .find(|&p| p > current_pct)
                .unwrap_or(*MANUAL_STEPS.last().unwrap())
        } else {
            MANUAL_STEPS
                .iter()
                .rev()
                .copied()
                .find(|&p| p < current_pct)
                .unwrap_or(MANUAL_STEPS[0])
        };

        if next_percent != self.settings.ui_scale_percent {
            self.request_ui_scale_percent(ctx, next_percent);
            let label = if next_percent == 0 {
                let sys_pct = (crate::theme::system_ui_scale() * 100.0).round() as u16;
                format!("{} ({sys_pct}%)", t!("settings_ui_scale_auto"))
            } else {
                format!("{next_percent}%")
            };
            self.toasts.push(format!("{}: {label}", t!("toast_ui_scale_changed")));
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
        self.new_task_modal.reset_form(&self.settings.download_dir);
        self.new_task_modal.open = true;
    }

    pub fn open_new_task_modal_with_url(&mut self, url: String) {
        self.new_task_modal.reset_form(&self.settings.download_dir);
        let norm = windm_core::normalize_download_url(&url);
        if norm.to_ascii_lowercase().ends_with(".torrent") && Path::new(&norm).is_file() {
            self.new_task_modal.load_local_torrent_file(norm);
        } else {
            self.new_task_modal.urls_text = url;
        }
        self.new_task_modal.open = true;
    }

    pub fn open_new_task_modal_with_torrent(&mut self, path: String) {
        if !self.new_task_modal.open {
            self.new_task_modal.reset_form(&self.settings.download_dir);
        }
        self.new_task_modal.load_local_torrent_file(path);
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
                        if !self.sub_status_filter.matches(task.status) {
                            return false;
                        }
                    }
                    NavView::Completed => {
                        if task.status != TaskStatus::Completed || !self.completed_proto_filter.matches(task.proto) {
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
            if seq == self.new_task_modal.single_probe.seq && seq != 0 {
                self.new_task_modal.single_probe.state = match res {
                    Ok(info) => UrlProbeState::Ready(info),
                    Err(e) => UrlProbeState::Failed(e),
                };
                ctx.request_repaint();
            } else if seq == self.new_task_modal.batch_probe.seq && seq != 0 {
                self.new_task_modal.batch_probe.state = match res {
                    Ok(info) => UrlProbeState::Ready(info),
                    Err(e) => UrlProbeState::Failed(e),
                };
                ctx.request_repaint();
            }
        }

        if self.new_task_modal.open {
            let dispatch_probe = |slot: &mut ProbeSlot, next_seq: &mut u64| {
                if !slot.target_url.is_empty()
                    && slot.target_url != slot.last_sent_url
                    && slot
                        .last_edit
                        .is_some_and(|t| now.saturating_duration_since(t) >= Duration::from_millis(380))
                {
                    let target = slot.target_url.clone();
                    *next_seq = next_seq.wrapping_add(1);
                    slot.seq = *next_seq;
                    slot.last_sent_url = target.clone();
                    slot.last_edit = None;
                    slot.state = UrlProbeState::Probing;
                    self.runtime.probe_url(
                        slot.seq,
                        target,
                        &self.settings,
                        self.new_task_modal.use_auth,
                        self.new_task_modal.auth_user.clone(),
                        self.new_task_modal.auth_pass.clone(),
                    );
                    ctx.request_repaint();
                }
            };
            dispatch_probe(
                &mut self.new_task_modal.single_probe,
                &mut self.new_task_modal.next_probe_seq,
            );
            dispatch_probe(
                &mut self.new_task_modal.batch_probe,
                &mut self.new_task_modal.next_probe_seq,
            );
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
            if self.global_down_history.len() > 120 {
                self.global_down_history.remove(0);
            }
            self.global_up_history.push(up);
            if self.global_up_history.len() > 120 {
                self.global_up_history.remove(0);
            }
        }

        if let Some(crate::updater::UpdateState::Available(info)) = self.updater.poll() {
            self.toasts
                .push(format!("{} v{}", t!("update_toast_available"), info.version));
        }

        // Checkpoint active download segment bitmaps to SQLite WAL every 5s for crash-safe resume
        if self.runtime.active_count() > 0
            && now.saturating_duration_since(self.last_db_checkpoint) >= Duration::from_secs(5)
        {
            self.last_db_checkpoint = now;
            self.runtime.checkpoint_elapsed(&mut self.tasks);
            self.save_tasks();
        }
    }

    fn schedule_repaint(&self, ctx: &egui::Context) {
        let is_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if is_minimized {
            return;
        }

        let has_active_animation = self.tasks.iter().any(|t| t.status == TaskStatus::Active)
            || !self.toasts.is_empty()
            || self.dragging_task_id.is_some()
            || self.updater.is_busy();

        if has_active_animation {
            ctx.request_repaint_after(Duration::from_millis(66));
        } else if self.new_task_modal.open
            && (self.new_task_modal.single_probe.last_edit.is_some()
                || matches!(self.new_task_modal.single_probe.state, UrlProbeState::Probing)
                || self.new_task_modal.batch_probe.last_edit.is_some()
                || matches!(self.new_task_modal.batch_probe.state, UrlProbeState::Probing))
        {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

impl eframe::App for WinDmApp {
    fn on_exit(&mut self) {
        self.runtime.pause_all_and_wait(&mut self.tasks, Duration::from_secs(3));
        self.save_settings();
        self.save_tasks();
    }
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.handle_ui_scale_shortcuts(ctx);
        self.apply_pending_ui_scale(ctx);
        self.apply_pending_theme_toggle(ctx);
        if self.applied_titlebar_dark != Some(self.palette.is_dark) {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(handle) = frame.window_handle()
                && let RawWindowHandle::Win32(win32) = handle.as_raw()
            {
                let caption_rgb = if self.palette.is_dark {
                    None
                } else {
                    Some([0xe2, 0xe8, 0xf0])
                };
                set_window_titlebar_appearance(win32.hwnd.get(), self.palette.is_dark, caption_rgb);
                self.applied_titlebar_dark = Some(self.palette.is_dark);
            }
        }
        self.tick_background_state(ctx);
        self.schedule_repaint(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let is_narrow = screen.width() < crate::theme::layout::sidebar_breakpoint();
        if !is_narrow {
            self.mobile_sidebar_open = false;
        }

        // 1. Top Native Toolbar (48px, wraps search to 2nd row when narrow / high scale)
        let topbar_bottom = ui::topbar::show(self, ui, is_narrow);

        // 2. Docked Left Sidebar (>= 1024px)
        if !is_narrow {
            ui::sidebar::show_docked(self, ui);
        }

        // 3. Main Center Content Area
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(self.palette.bg_canvas))
            .show(ui, |ui| match self.current_view {
                NavView::Settings => ui::settings_view::show(self, &ctx, ui),
                NavView::Downloading | NavView::Completed => {
                    ui::task_list::show(self, ui);
                }
            });

        // 5. Floating Overlay Sidebar (< breakpoint)
        if is_narrow && self.mobile_sidebar_open {
            ui::sidebar::show_overlay(self, &ctx, screen, topbar_bottom);
        }

        // 6. Modals
        if self.new_task_modal.open {
            ui::modal_new_task::show(self, &ctx, screen);
        }
        if !matches!(self.delete_modal, DeleteConfirmState::Closed) {
            ui::modal_delete::show(self, &ctx, screen);
        }
        if self.reset_settings_modal_open {
            ui::settings_view::show_reset_confirm(self, &ctx, screen);
        }

        // 7. Global .torrent drag & drop handler + hover overlay
        let dropped_torrent = ctx.input(|i| {
            i.raw.dropped_files.iter().find_map(|f| {
                let p = f.path();
                let is_torrent = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("torrent"));
                if is_torrent {
                    Some(p.to_string_lossy().into_owned())
                } else {
                    None
                }
            })
        });
        if let Some(torrent_path) = dropped_torrent {
            self.open_new_task_modal_with_torrent(torrent_path);
            ctx.request_repaint();
        }

        let hovering_torrent = ctx.input(|i| {
            i.raw.hovered_files.iter().any(|f| {
                f.path
                    .as_ref()
                    .and_then(|p| p.extension())
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("torrent"))
                    || f.mime.eq_ignore_ascii_case("application/x-bittorrent")
            })
        });
        if hovering_torrent {
            egui::Area::new(egui::Id::unique("torrent_drop_overlay"))
                .order(egui::Order::Tooltip)
                .fixed_pos(screen.min)
                .show(&ctx, |ui| {
                    let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(rect, 0.0, egui::Color32::from_rgba_unmultiplied(15, 23, 42, 165));
                    let inner = rect.shrink(28.0);
                    painter.rect_stroke(
                        inner,
                        16.0,
                        egui::Stroke::new(2.0, self.palette.sky),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        t!("modal_torrent_drop_overlay").as_ref(),
                        egui::FontId::proportional(crate::theme::font_size::heading()),
                        egui::Color32::WHITE,
                    );
                });
        }

        // 8. Non-blocking Toast Overlay
        ui::toast_overlay::show(self, &ctx);
    }
}
