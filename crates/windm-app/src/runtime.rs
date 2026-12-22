use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use tokio::sync::watch;
use windm_core::{
    AppSettings, BucketState, FileConflictPolicy, Language, Protocol, RateLimiter, Task, TaskStatus, ToastQueue,
    temp_part_path_for,
};
use windm_engine_bt::{BtManager, BtTaskSnapshot, TorrentPreview, parse_torrent_bytes};
use windm_engine_ftp::{FtpDownloadRequest, FtpEngineError, FtpProgressUpdate, download_ftp_task, probe_ftp_url};
use windm_engine_http::{
    HttpDownloadRequest, HttpEngineError, HttpProgressUpdate, ProxyConfig, download_http_task, fetch_http_bytes,
    probe_http_url, test_proxy_connectivity,
};
use windm_platform::{
    lookup_country_code, play_completion_chime, protect_secret, resolve_system_proxy, unprotect_secret,
};
use windm_storage::{
    StorageDb, compute_sha256_file, default_db_path, ensure_temp_dir, is_safe_rel_path, move_bt_staging_to_final,
    prune_empty_temp_dir, remove_file_if_exists,
};

struct RunningTaskControl {
    run_id: u64,
    pause_tx: watch::Sender<bool>,
    cancel_tx: watch::Sender<bool>,
    last_flushed: std::time::Instant,
}

#[derive(Debug, Clone)]
pub enum UrlProbeResult {
    Direct {
        total_bytes: Option<u64>,
        country_code: Option<String>,
        latency_ms: u64,
        suggested_filename: Option<String>,
    },
    Torrent(TorrentPreview),
}

enum RuntimeEvent {
    HttpProgress {
        task_id: String,
        run_id: u64,
        update: HttpProgressUpdate,
    },
    FtpProgress {
        task_id: String,
        run_id: u64,
        update: FtpProgressUpdate,
    },
    BtSnapshot {
        task_id: String,
        snapshot: BtTaskSnapshot,
    },
    BtFinalized {
        task_id: String,
        final_path: Option<String>,
        seeding: bool,
        skipped_conflict: bool,
        renamed_files: Vec<(String, String)>,
        error: Option<String>,
    },
    DhtNodes(u32),
    Completed {
        task_id: String,
        run_id: u64,
        total_bytes: u64,
        negotiated_proto: String,
    },
    Sha256Computed {
        task_id: String,
        sha256_hex: String,
    },
    Sha256Failed {
        task_id: String,
    },
    Paused {
        task_id: String,
        run_id: u64,
    },
    Failed {
        task_id: String,
        run_id: u64,
        error: String,
    },
    Toast(String),
}

pub struct EngineRuntime {
    rt: tokio::runtime::Runtime,
    db: Arc<StorageDb>,
    rate_limiter: Arc<RateLimiter>,
    running: HashMap<String, RunningTaskControl>,
    pending_elapsed: HashMap<String, u64>,
    bt_finalizing: HashSet<String>,
    bt_manager: Arc<tokio::sync::OnceCell<Arc<BtManager>>>,
    bt_poller_started: Arc<std::sync::atomic::AtomicBool>,
    event_tx: mpsc::Sender<RuntimeEvent>,
    event_rx: mpsc::Receiver<RuntimeEvent>,
    probe_tx: mpsc::Sender<(u64, String, Result<UrlProbeResult, String>)>,
    probe_rx: mpsc::Receiver<(u64, String, Result<UrlProbeResult, String>)>,
    next_id_seq: u64,
    next_run_id: u64,
    active_io_workers: Arc<std::sync::atomic::AtomicUsize>,
    io_worker_done: Arc<tokio::sync::Notify>,
    db_read_only: bool,
    startup_warning: Option<String>,
}

impl EngineRuntime {
    pub fn tokio_handle(&self) -> tokio::runtime::Handle {
        self.rt.handle().clone()
    }

    pub fn new() -> Self {
        let io_threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(4, 16))
            .unwrap_or(4);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(io_threads)
            .enable_all()
            .thread_name("windm-io")
            .build()
            .expect("failed to start tokio runtime");

        let db_path = default_db_path();
        let (db, db_read_only, startup_warning) = match StorageDb::open(&db_path) {
            Ok(db) => (db, false, None),
            Err(e) => {
                let msg = format!(
                    "数据库打开失败 ({}): {e}。当前为临时内存模式，改动不会保存",
                    db_path.display()
                );
                eprintln!("[WinDM] {msg}");
                (
                    StorageDb::open_in_memory().expect("failed to open sqlite db"),
                    true,
                    Some(msg),
                )
            }
        };

        let (event_tx, event_rx) = mpsc::channel();
        let (probe_tx, probe_rx) = mpsc::channel();
        let now_seq = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(1000);

        Self {
            rt,
            db: Arc::new(db),
            rate_limiter: Arc::new(RateLimiter::new(0)),
            running: HashMap::new(),
            pending_elapsed: HashMap::new(),
            bt_finalizing: HashSet::new(),
            bt_manager: Arc::new(tokio::sync::OnceCell::new()),
            bt_poller_started: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            event_tx,
            event_rx,
            probe_tx,
            probe_rx,
            next_id_seq: now_seq,
            next_run_id: 1,
            active_io_workers: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            io_worker_done: Arc::new(tokio::sync::Notify::new()),
            db_read_only,
            startup_warning,
        }
    }

    pub fn take_startup_warning(&mut self) -> Option<String> {
        self.startup_warning.take()
    }

    fn alloc_run_id(&mut self) -> u64 {
        let id = self.next_run_id;
        self.next_run_id = self.next_run_id.wrapping_add(1).max(1);
        id
    }

    /// Returns `true` when `task_id` currently has a newer running worker than `run_id`.
    /// If no worker is currently registered (e.g. just paused), events are still allowed.
    fn is_stale_run(&self, task_id: &str, run_id: u64) -> bool {
        self.running.get(task_id).is_some_and(|ctrl| ctrl.run_id != run_id)
    }

    pub fn next_task_id(&mut self) -> String {
        self.next_id_seq += 1;
        format!("t{}", self.next_id_seq)
    }

    pub fn load_initial_state(&mut self, default_dir: String, default_lang: Language) -> (AppSettings, Vec<Task>) {
        let mut settings = match self.db.load_settings() {
            Ok(Some(s)) => s,
            Ok(None) => AppSettings::with_defaults(default_dir, default_lang),
            Err(e) => {
                self.startup_warning
                    .get_or_insert_with(|| format!("设置读取失败，已使用默认值: {e}"));
                AppSettings::with_defaults(default_dir, default_lang)
            }
        };
        if settings.proxy_mode == windm_core::ProxyMode::Ftp {
            settings.proxy_mode = windm_core::ProxyMode::None;
            self.startup_warning
                .get_or_insert_with(|| "已将暂不支持的 FTP 代理自动重置为直连模式".to_string());
        }
        if !settings.proxy_pass.is_empty() {
            settings.proxy_pass = unprotect_secret(&settings.proxy_pass);
        }
        self.sync_rate_limit(&settings);

        let mut tasks = match self.db.load_tasks() {
            Ok(list) => list,
            Err(e) => {
                self.db_read_only = true;
                self.startup_warning
                    .get_or_insert_with(|| format!("任务列表读取失败，已禁止覆盖写库以防数据丢失: {e}"));
                Vec::new()
            }
        };
        for task in &mut tasks {
            if url_has_userinfo(&task.url)
                && let Ok(mut parsed) = url::Url::parse(&task.url)
            {
                if !task.use_auth && (!parsed.username().is_empty() || parsed.password().is_some()) {
                    task.use_auth = true;
                    task.auth_user = parsed.username().to_string();
                    task.auth_pass = parsed.password().unwrap_or("").to_string();
                }
                let _ = parsed.set_username("");
                let _ = parsed.set_password(None);
                task.url = parsed.into();
            }
            if !task.auth_pass.is_empty() {
                task.auth_pass = unprotect_secret(&task.auth_pass);
            }
            if task.status == TaskStatus::Active {
                task.down_speed = 0.0;
                task.connections.clear();
                task.status = if settings.auto_resume {
                    TaskStatus::Queued
                } else {
                    TaskStatus::Paused
                };
            } else if task.status == TaskStatus::Queued && !settings.auto_resume {
                task.status = TaskStatus::Paused;
            } else if task.status == TaskStatus::Completed {
                task.refresh_file_presence();
            }
        }
        (settings, tasks)
    }

    pub fn sync_rate_limit(&self, settings: &AppSettings) {
        let down_bps = if settings.down_limit_on {
            u64::from(settings.down_limit_kb) * 1024
        } else {
            0
        };
        let up_bps = if settings.up_limit_on {
            u64::from(settings.up_limit_kb) * 1024
        } else {
            0
        };
        self.rate_limiter.set_limit_bytes_per_sec(down_bps);
        if let Some(bt) = self.bt_manager.get() {
            bt.set_rate_limits(down_bps, up_bps);
        }
    }

    /// Enforce `settings.max_up_tasks` on currently seeding completed BT/Magnet tasks.
    pub fn enforce_seeding_limit(&self, tasks: &mut [Task], settings: &AppSettings) {
        let max_up = settings.max_up_tasks.clamp(1, 10);
        let mut active_seeds = 0usize;
        for t in tasks.iter_mut() {
            if t.status == TaskStatus::Completed && t.proto.is_p2p() && t.seeding {
                active_seeds += 1;
                if active_seeds > max_up {
                    t.seeding = false;
                    t.up_speed = 0.0;
                    t.connections.clear();
                    self.set_bt_seeding(&t.id, false);
                }
            }
        }
    }

    fn build_proxy_config(settings: &AppSettings) -> ProxyConfig {
        match settings.proxy_mode {
            windm_core::ProxyMode::System => {
                if let Some(sys) = resolve_system_proxy() {
                    ProxyConfig {
                        mode: windm_core::ProxyMode::Http,
                        host: sys.host,
                        port: sys.port,
                        user: String::new(),
                        pass: String::new(),
                        bypass: sys.bypass,
                    }
                } else {
                    ProxyConfig::from_settings(windm_core::ProxyMode::None, "", "", "", "")
                }
            }
            mode => ProxyConfig::from_settings(
                mode,
                &settings.proxy_host,
                &settings.proxy_port,
                &settings.proxy_user,
                &settings.proxy_pass,
            ),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) {
        if self.db_read_only {
            return;
        }
        if settings.proxy_pass.is_empty() {
            let _ = self.db.save_settings(settings);
        } else {
            let mut persisted = settings.clone();
            persisted.proxy_pass = protect_secret(&persisted.proxy_pass);
            let _ = self.db.save_settings(&persisted);
        }
    }

    pub fn save_tasks(&self, tasks: &[Task]) {
        if self.db_read_only {
            return;
        }
        let needs_transform = tasks
            .iter()
            .any(|t| !t.auth_pass.is_empty() || url_has_userinfo(&t.url));
        if needs_transform {
            let persisted: Vec<Task> = tasks
                .iter()
                .map(|t| {
                    let has_userinfo = url_has_userinfo(&t.url);
                    if t.auth_pass.is_empty() && !has_userinfo {
                        return t.clone();
                    }
                    let mut c = t.clone();
                    if has_userinfo && let Ok(mut parsed) = url::Url::parse(&c.url) {
                        if !c.use_auth && (!parsed.username().is_empty() || parsed.password().is_some()) {
                            c.use_auth = true;
                            c.auth_user = parsed.username().to_string();
                            c.auth_pass = parsed.password().unwrap_or("").to_string();
                        }
                        let _ = parsed.set_username("");
                        let _ = parsed.set_password(None);
                        c.url = parsed.into();
                    }
                    if !c.auth_pass.is_empty() {
                        c.auth_pass = protect_secret(&c.auth_pass);
                    }
                    c
                })
                .collect();
            let _ = self.db.save_tasks_snapshot(&persisted);
        } else {
            let _ = self.db.save_tasks_snapshot(tasks);
        }
    }

    pub fn active_count(&self) -> usize {
        self.running.len()
    }

    pub fn checkpoint_elapsed(&mut self, tasks: &mut [Task]) {
        let now = std::time::Instant::now();
        for (task_id, ctrl) in &mut self.running {
            let delta = now.saturating_duration_since(ctrl.last_flushed).as_millis() as u64;
            ctrl.last_flushed = now;
            if delta > 0
                && let Some(t) = tasks.iter_mut().find(|t| &t.id == task_id)
            {
                t.elapsed_ms = Some(t.elapsed_ms.unwrap_or(0).saturating_add(delta));
            }
        }
    }

    fn take_elapsed_ms(&mut self, task_id: &str) -> Option<u64> {
        let from_running = self
            .running
            .remove(task_id)
            .map(|ctrl| ctrl.last_flushed.elapsed().as_millis() as u64);
        let from_pending = self.pending_elapsed.remove(task_id);
        match (from_running, from_pending) {
            (Some(a), Some(b)) => Some(a.saturating_add(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    fn apply_elapsed_ms(task: &mut Task, delta: Option<u64>) {
        if let Some(d) = delta {
            task.elapsed_ms = Some(task.elapsed_ms.unwrap_or(0).saturating_add(d));
        }
    }

    pub fn pause_task(&mut self, task_id: &str) {
        if let Some(ctrl) = self.running.remove(task_id) {
            let delta = ctrl.last_flushed.elapsed().as_millis() as u64;
            if delta > 0 {
                let entry = self.pending_elapsed.entry(task_id.to_string()).or_insert(0);
                *entry = entry.saturating_add(delta);
            }
            let _ = ctrl.pause_tx.send(true);
        }
        let bt_cell = Arc::clone(&self.bt_manager);
        let tid = task_id.to_string();
        self.rt.spawn(async move {
            if let Some(bt) = bt_cell.get() {
                let _ = bt.pause(&tid).await;
            }
        });
    }

    /// Signal all running tasks to pause, wait up to `timeout` for HTTP/FTP workers to flush
    /// their write buffers, and drain final durable progress events into `tasks`.
    pub fn pause_all_and_wait(&mut self, tasks: &mut [Task], timeout: std::time::Duration) {
        let ids: Vec<String> = self.running.keys().cloned().collect();
        for id in ids {
            self.pause_task(&id);
        }
        let active = Arc::clone(&self.active_io_workers);
        let notify = Arc::clone(&self.io_worker_done);
        self.rt.block_on(async move {
            let _ = tokio::time::timeout(timeout, async move {
                loop {
                    let notified = notify.notified();
                    if active.load(std::sync::atomic::Ordering::Acquire) == 0 {
                        break;
                    }
                    notified.await;
                }
            })
            .await;
        });

        // Drain final durable segment snapshots emitted right before worker exit.
        while let Ok(ev) = self.event_rx.try_recv() {
            match ev {
                RuntimeEvent::HttpProgress {
                    task_id,
                    run_id,
                    update,
                } => {
                    if self.is_stale_run(&task_id, run_id) {
                        continue;
                    }
                    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
                        t.total_bytes = update.total_bytes;
                        t.downloaded_bytes = update.downloaded_bytes;
                        t.sync_mb_from_bytes();
                        t.down_speed = 0.0;
                        t.segments = update.segments;
                        t.connections.clear();
                    }
                }
                RuntimeEvent::FtpProgress {
                    task_id,
                    run_id,
                    update,
                } => {
                    if self.is_stale_run(&task_id, run_id) {
                        continue;
                    }
                    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
                        t.total_bytes = update.total_bytes;
                        t.downloaded_bytes = update.downloaded_bytes;
                        t.sync_mb_from_bytes();
                        t.down_speed = 0.0;
                        t.segments = update.segments;
                        t.connections.clear();
                    }
                }
                RuntimeEvent::Paused { task_id, run_id } => {
                    if self.is_stale_run(&task_id, run_id) {
                        continue;
                    }
                    // N-2: Keep `t.status` as `Active` on app exit so `auto_resume` behaves
                    // consistently on next launch regardless of whether workers exited within 3s.
                    let delta = self.take_elapsed_ms(&task_id);
                    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
                        Self::apply_elapsed_ms(t, delta);
                        t.down_speed = 0.0;
                        t.connections.clear();
                    }
                }
                _ => {}
            }
        }
    }

    pub fn cancel_and_cleanup(&mut self, task: &Task, download_dir: &str) {
        let task_id = task.id.as_str();
        self.pending_elapsed.remove(task_id);
        self.bt_finalizing.remove(task_id);
        if let Some(ctrl) = self.running.remove(task_id) {
            let _ = ctrl.cancel_tx.send(true);
        }
        let bt_cell = Arc::clone(&self.bt_manager);
        let tid = task_id.to_string();
        let part_path = PathBuf::from(task.part_path());
        let bt_staging = if task.proto.is_p2p() {
            Some(task.bt_staging_dir(download_dir))
        } else {
            None
        };
        self.rt.spawn(async move {
            if let Some(bt) = bt_cell.get()
                && bt.has_task(&tid)
            {
                let _ = bt.remove(&tid, true).await;
            }
            // Brief grace wait so worker releases file handle on Windows before unlink
            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            remove_file_if_exists(part_path.clone()).await;
            if let Some(staging) = bt_staging {
                let _ = tokio::task::spawn_blocking(move || {
                    if staging.exists() {
                        let _ = std::fs::remove_dir_all(&staging);
                    }
                    prune_empty_temp_dir(&staging);
                })
                .await;
            } else {
                let _ = tokio::task::spawn_blocking(move || {
                    prune_empty_temp_dir(&part_path);
                })
                .await;
            }
        });
    }

    pub fn set_bt_seeding(&self, task_id: &str, seed: bool) {
        let bt_cell = Arc::clone(&self.bt_manager);
        let tid = task_id.to_string();
        self.rt.spawn(async move {
            if let Some(bt) = bt_cell.get() {
                let _ = bt.set_seeding(&tid, seed).await;
            }
        });
    }

    /// Synchronously detach completed/non-seeding BT handles (without deleting files) so a fresh
    /// re-download of the same `info_hash` under `Overwrite`/`AutoRename` never collides in librqbit.
    pub fn release_bt_handles_sync(&self, task_ids: &[String]) {
        let Some(bt) = self.bt_manager.get().cloned() else {
            return;
        };
        let ids: Vec<String> = task_ids.iter().filter(|id| bt.has_task(id)).cloned().collect();
        if ids.is_empty() {
            return;
        }
        self.rt.block_on(async move {
            for id in ids {
                let _ = bt.remove(&id, false).await;
            }
        });
    }

    pub fn remove_bt_record(
        &self,
        task_id: &str,
        delete_files: bool,
        task_path: String,
        file_names: Vec<String>,
        download_root: String,
        torrent_cache_path: Option<String>,
    ) {
        let bt_cell = Arc::clone(&self.bt_manager);
        let tid = task_id.to_string();
        self.rt.spawn(async move {
            let had_handle = if let Some(bt) = bt_cell.get()
                && bt.has_task(&tid)
            {
                let _ = bt.remove(&tid, delete_files).await;
                true
            } else {
                false
            };

            if delete_files {
                if had_handle {
                    // Brief grace wait so Windows releases file handles after librqbit drops the torrent
                    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                }
                cleanup_bt_local_files(&task_path, &file_names, &download_root).await;
            }

            if let Some(cache_path) = torrent_cache_path {
                remove_file_if_exists(PathBuf::from(cache_path)).await;
            }
        });
    }

    pub fn delete_local_files(&self, paths: Vec<String>) {
        self.rt.spawn(async move {
            for p in paths {
                remove_file_if_exists(PathBuf::from(&p)).await;
            }
        });
    }

    pub fn compute_task_sha256(&self, task: &mut Task) {
        if task.status != TaskStatus::Completed || task.file_missing {
            return;
        }
        if task.hash_algo.contains("...") || task.hash_algo.contains("计算中") {
            return;
        }
        task.hash_algo = format!("SHA-256 ({}...)", rust_i18n::t!("hash_computing"));
        let task_id = task.id.clone();
        let path = PathBuf::from(&task.path);
        let tx = self.event_tx.clone();
        self.rt.spawn(async move {
            match compute_sha256_file(path).await {
                Ok(sha256_hex) => {
                    let _ = tx.send(RuntimeEvent::Sha256Computed { task_id, sha256_hex });
                }
                Err(e) => {
                    let msg = crate::i18n::localize_error_message(&e.to_string());
                    let _ = tx.send(RuntimeEvent::Toast(format!(
                        "{}: {msg}",
                        rust_i18n::t!("toast_sha256_failed")
                    )));
                    let _ = tx.send(RuntimeEvent::Sha256Failed { task_id });
                }
            }
        });
    }

    pub fn test_proxy(&self, settings: &AppSettings) {
        let proxy = Self::build_proxy_config(settings);
        let tag = settings.proxy_mode.protocol_tag();
        let tx = self.event_tx.clone();
        self.rt.spawn(async move {
            let msg = match test_proxy_connectivity(&proxy).await {
                Ok(ms) => format!(
                    "{tag} {} {}:{} ({ms} ms)",
                    rust_i18n::t!("toast_proxy_ok"),
                    proxy.host,
                    proxy.port
                ),
                Err(e) => format!(
                    "{tag} {}: {}",
                    rust_i18n::t!("toast_proxy_fail"),
                    crate::i18n::localize_error_message(&e)
                ),
            };
            let _ = tx.send(RuntimeEvent::Toast(msg));
        });
    }

    /// Enforce FIFO concurrency (`settings.max_down_tasks`):
    /// - Demote excess tail active tasks back to `Queued` if limit decreased.
    /// - Promote earliest `Queued` tasks to `Active` and spawn real HTTP/FTP workers.
    pub fn reconcile_queue(&mut self, tasks: &mut [Task], settings: &AppSettings) {
        let limit = settings.max_down_tasks.clamp(1, 10);

        // 1. Demote excess running tasks if max_down_tasks was lowered
        let active_ids: Vec<String> = tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Active)
            .map(|t| t.id.clone())
            .collect();
        if active_ids.len() > limit {
            for id in &active_ids[limit..] {
                self.pause_task(id);
                if let Some(t) = tasks.iter_mut().find(|t| &t.id == id) {
                    t.status = TaskStatus::Queued;
                    t.down_speed = 0.0;
                    t.connections.clear();
                }
            }
        }

        // 2. Spawn queued tasks while active < limit
        let mut active_now = tasks.iter().filter(|t| t.status == TaskStatus::Active).count();
        for task in tasks.iter_mut() {
            if active_now >= limit {
                break;
            }
            if task.status != TaskStatus::Queued {
                continue;
            }

            match task.proto {
                Protocol::Http => {
                    task.status = TaskStatus::Active;
                    task.error_msg.clear();
                    self.spawn_http_worker(task, settings);
                    active_now += 1;
                }
                Protocol::Ftp => {
                    task.status = TaskStatus::Active;
                    task.error_msg.clear();
                    self.spawn_ftp_worker(task, settings);
                    active_now += 1;
                }
                Protocol::Bt | Protocol::Magnet => {
                    task.status = TaskStatus::Active;
                    task.error_msg.clear();
                    self.spawn_bt_worker(task, settings);
                    active_now += 1;
                }
            }
        }
    }

    /// Jump a task to the front of the queue and start it immediately, preempting the tail active task if full.
    pub fn prioritize_task(&mut self, tasks: &mut Vec<Task>, task_id: &str, settings: &AppSettings) -> Option<String> {
        let idx = tasks.iter().position(|t| t.id == task_id)?;
        let mut task = tasks.remove(idx);
        let name = task.name.clone();
        task.status = TaskStatus::Queued;
        task.error_msg.clear();
        tasks.insert(0, task);

        let limit = settings.max_down_tasks.clamp(1, 10);
        let active_ids: Vec<String> = tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Active)
            .map(|t| t.id.clone())
            .collect();
        if active_ids.len() >= limit
            && let Some(last_id) = active_ids.last()
        {
            self.pause_task(last_id);
            if let Some(t) = tasks.iter_mut().find(|t| &t.id == last_id) {
                t.status = TaskStatus::Queued;
                t.down_speed = 0.0;
                t.connections.clear();
            }
        }

        self.reconcile_queue(tasks, settings);
        self.save_tasks(tasks);
        Some(name)
    }

    fn spawn_http_worker(&mut self, task: &Task, settings: &AppSettings) {
        let run_id = self.alloc_run_id();
        let (pause_tx, pause_rx) = watch::channel(false);
        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.running.insert(
            task.id.clone(),
            RunningTaskControl {
                run_id,
                pause_tx,
                cancel_tx,
                last_flushed: std::time::Instant::now(),
            },
        );

        let req = HttpDownloadRequest {
            task_id: task.id.clone(),
            url: task.url.clone(),
            final_path: PathBuf::from(&task.path),
            part_path: PathBuf::from(task.part_path()),
            threads: if task.threads > 0 {
                task.threads
            } else {
                settings.default_threads
            },
            prealloc: settings.prealloc_mode,
            write_cache_mb: settings.write_cache_mb,
            use_auth: task.use_auth,
            auth_user: task.auth_user.clone(),
            auth_pass: task.auth_pass.clone(),
            proxy: Self::build_proxy_config(settings),
            existing_segments: task.segments.clone(),
            existing_total_bytes: task.total_bytes,
        };

        let task_id = task.id.clone();
        let tx = self.event_tx.clone();
        let tx_prog = self.event_tx.clone();
        let rate_limiter = Arc::clone(&self.rate_limiter);
        let active_io = Arc::clone(&self.active_io_workers);
        let io_done = Arc::clone(&self.io_worker_done);
        active_io.fetch_add(1, std::sync::atomic::Ordering::Release);

        self.rt.spawn(async move {
            struct WorkerGuard(Arc<std::sync::atomic::AtomicUsize>, Arc<tokio::sync::Notify>);
            impl Drop for WorkerGuard {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, std::sync::atomic::Ordering::Release);
                    self.1.notify_waiters();
                }
            }
            let _guard = WorkerGuard(active_io, io_done);

            let tid_for_cb = task_id.clone();
            let res = download_http_task(req, rate_limiter, cancel_rx, pause_rx, move |update| {
                let _ = tx_prog.send(RuntimeEvent::HttpProgress {
                    task_id: tid_for_cb.clone(),
                    run_id,
                    update,
                });
            })
            .await;

            match res {
                Ok(outcome) => {
                    let _ = tx.send(RuntimeEvent::Completed {
                        task_id,
                        run_id,
                        total_bytes: outcome.total_bytes,
                        negotiated_proto: outcome.negotiated_proto,
                    });
                }
                Err(HttpEngineError::Paused) => {
                    let _ = tx.send(RuntimeEvent::Paused { task_id, run_id });
                }
                Err(HttpEngineError::Cancelled) => {}
                Err(e) => {
                    let _ = tx.send(RuntimeEvent::Failed {
                        task_id,
                        run_id,
                        error: e.to_string(),
                    });
                }
            }
        });
    }

    fn spawn_ftp_worker(&mut self, task: &Task, settings: &AppSettings) {
        let run_id = self.alloc_run_id();
        let (pause_tx, pause_rx) = watch::channel(false);
        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.running.insert(
            task.id.clone(),
            RunningTaskControl {
                run_id,
                pause_tx,
                cancel_tx,
                last_flushed: std::time::Instant::now(),
            },
        );

        let req = FtpDownloadRequest {
            task_id: task.id.clone(),
            url: task.url.clone(),
            final_path: PathBuf::from(&task.path),
            part_path: PathBuf::from(task.part_path()),
            prealloc: settings.prealloc_mode,
            write_cache_mb: settings.write_cache_mb,
            use_auth: task.use_auth,
            auth_user: task.auth_user.clone(),
            auth_pass: task.auth_pass.clone(),
            // L-01: Use durable persisted segment offset instead of in-memory `downloaded_bytes`
            resume_offset: task.segments.first().map(|s| s.downloaded).unwrap_or(0),
            threads: task.threads.max(1),
            existing_segments: task.segments.clone(),
        };

        let task_id = task.id.clone();
        let tx = self.event_tx.clone();
        let tx_prog = self.event_tx.clone();
        let rate_limiter = Arc::clone(&self.rate_limiter);
        let active_io = Arc::clone(&self.active_io_workers);
        let io_done = Arc::clone(&self.io_worker_done);
        active_io.fetch_add(1, std::sync::atomic::Ordering::Release);

        self.rt.spawn(async move {
            struct WorkerGuard(Arc<std::sync::atomic::AtomicUsize>, Arc<tokio::sync::Notify>);
            impl Drop for WorkerGuard {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, std::sync::atomic::Ordering::Release);
                    self.1.notify_waiters();
                }
            }
            let _guard = WorkerGuard(active_io, io_done);

            let tid_for_cb = task_id.clone();
            let res = download_ftp_task(req, rate_limiter, cancel_rx, pause_rx, move |update| {
                let _ = tx_prog.send(RuntimeEvent::FtpProgress {
                    task_id: tid_for_cb.clone(),
                    run_id,
                    update,
                });
            })
            .await;

            match res {
                Ok(outcome) => {
                    let _ = tx.send(RuntimeEvent::Completed {
                        task_id,
                        run_id,
                        total_bytes: outcome.total_bytes,
                        negotiated_proto: outcome.negotiated_proto,
                    });
                }
                Err(FtpEngineError::Paused) => {
                    let _ = tx.send(RuntimeEvent::Paused { task_id, run_id });
                }
                Err(FtpEngineError::Cancelled) => {}
                Err(e) => {
                    let _ = tx.send(RuntimeEvent::Failed {
                        task_id,
                        run_id,
                        error: e.to_string(),
                    });
                }
            }
        });
    }

    fn spawn_bt_worker(&mut self, task: &Task, settings: &AppSettings) {
        let run_id = self.alloc_run_id();
        let (pause_tx, mut pause_rx) = watch::channel(false);
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        self.running.insert(
            task.id.clone(),
            RunningTaskControl {
                run_id,
                pause_tx,
                cancel_tx,
                last_flushed: std::time::Instant::now(),
            },
        );

        let bt_cell = Arc::clone(&self.bt_manager);
        let poller_started = Arc::clone(&self.bt_poller_started);
        let tx = self.event_tx.clone();
        let default_dir = PathBuf::from(&settings.download_dir);
        let staging_dir = task.bt_staging_dir(&settings.download_dir);
        let task_id = task.id.clone();
        let source = task
            .torrent_cache_path
            .as_deref()
            .filter(|p| Path::new(p).is_file())
            .unwrap_or(&task.url)
            .to_string();
        let only_files = task.bt_selected_files.clone();

        let init_down_bps = if settings.down_limit_on {
            u64::from(settings.down_limit_kb) * 1024
        } else {
            0
        };
        let init_up_bps = if settings.up_limit_on {
            u64::from(settings.up_limit_kb) * 1024
        } else {
            0
        };

        self.rt.spawn(async move {
            let _ = ensure_temp_dir(&staging_dir);
            let bt_res = bt_cell
                .get_or_try_init(|| async {
                    let mgr = BtManager::new(default_dir, init_down_bps, init_up_bps).await?;
                    Ok::<Arc<BtManager>, windm_engine_bt::BtEngineError>(Arc::new(mgr))
                })
                .await;

            let bt = match bt_res {
                Ok(m) => Arc::clone(m),
                Err(e) => {
                    let _ = tx.send(RuntimeEvent::Failed {
                        task_id,
                        run_id,
                        error: e.to_string(),
                    });
                    return;
                }
            };

            // Start shared 500ms BT snapshot & DHT node poller once
            if !poller_started.swap(true, std::sync::atomic::Ordering::SeqCst) {
                let bt_poll = Arc::clone(&bt);
                let tx_poll = tx.clone();
                tokio::spawn(async move {
                    let mut interval = tokio::time::interval(std::time::Duration::from_millis(500));
                    loop {
                        interval.tick().await;
                        let _ = tx_poll.send(RuntimeEvent::DhtNodes(bt_poll.dht_node_count()));
                        for tid in bt_poll.tracked_task_ids() {
                            if let Some(snapshot) = bt_poll.snapshot_task(&tid) {
                                let _ = tx_poll.send(RuntimeEvent::BtSnapshot { task_id: tid, snapshot });
                            }
                        }
                    }
                });
            }

            if *cancel_rx.borrow() {
                return;
            }
            if *pause_rx.borrow() {
                let _ = tx.send(RuntimeEvent::Paused { task_id, run_id });
                return;
            }

            let wait_cancel = async {
                while !*cancel_rx.borrow() {
                    if cancel_rx.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }
            };
            let wait_pause = async {
                while !*pause_rx.borrow() {
                    if pause_rx.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }
            };

            tokio::select! {
                _ = wait_cancel => {
                    if bt.has_task(&task_id) {
                        let _ = bt.remove(&task_id, true).await;
                    }
                }
                _ = wait_pause => {
                    if bt.has_task(&task_id) {
                        let _ = bt.pause(&task_id).await;
                    }
                    let _ = tx.send(RuntimeEvent::Paused { task_id, run_id });
                }
                res = bt.start_or_resume(&task_id, &source, staging_dir, only_files) => {
                    if let Err(e) = res {
                        let _ = tx.send(RuntimeEvent::Failed {
                            task_id,
                            run_id,
                            error: e.to_string(),
                        });
                    }
                }
            }
        });
    }

    /// Drain all runtime events and update task state; returns `true` if a DB snapshot save is warranted.
    pub fn poll_events(
        &mut self,
        tasks: &mut [Task],
        dht_nodes: &mut u32,
        settings: &AppSettings,
        toasts: &mut ToastQueue,
    ) -> bool {
        let mut need_reconcile = false;
        let mut need_save = false;

        while let Ok(ev) = self.event_rx.try_recv() {
            match ev {
                RuntimeEvent::HttpProgress {
                    task_id,
                    run_id,
                    update,
                } => {
                    if self.is_stale_run(&task_id, run_id) {
                        continue;
                    }
                    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
                        t.total_bytes = update.total_bytes;
                        t.downloaded_bytes = update.downloaded_bytes;
                        t.sync_mb_from_bytes();
                        t.down_speed = update.down_speed_mbps;
                        if t.down_speed > t.peak_speed {
                            t.peak_speed = t.down_speed;
                        }
                        if t.down_speed > 0.0 {
                            t.avg_speed = if t.avg_speed > 0.0 {
                                t.avg_speed * 0.85 + t.down_speed * 0.15
                            } else {
                                t.down_speed
                            };
                        }
                        t.speed_history.push(t.down_speed);
                        if t.speed_history.len() > 30 {
                            t.speed_history.remove(0);
                        }
                        t.negotiated_proto = update.negotiated_proto;
                        t.total_pieces = update.total_pieces;
                        t.piece_size_label = update.piece_size_label;
                        t.buckets = update.buckets;
                        t.segments = update.segments;
                        t.connections = update.connections;
                        let pct = t.progress_pct();
                        if let Some(f) = t.files.first_mut() {
                            f.size_mb = t.total_mb;
                            f.progress = pct;
                        }
                    }
                }
                RuntimeEvent::FtpProgress {
                    task_id,
                    run_id,
                    update,
                } => {
                    if self.is_stale_run(&task_id, run_id) {
                        continue;
                    }
                    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
                        t.total_bytes = update.total_bytes;
                        t.downloaded_bytes = update.downloaded_bytes;
                        t.sync_mb_from_bytes();
                        t.down_speed = update.down_speed_mbps;
                        if t.down_speed > t.peak_speed {
                            t.peak_speed = t.down_speed;
                        }
                        if t.down_speed > 0.0 {
                            t.avg_speed = if t.avg_speed > 0.0 {
                                t.avg_speed * 0.85 + t.down_speed * 0.15
                            } else {
                                t.down_speed
                            };
                        }
                        t.speed_history.push(t.down_speed);
                        if t.speed_history.len() > 30 {
                            t.speed_history.remove(0);
                        }
                        t.negotiated_proto = update.negotiated_proto;
                        t.buckets = update.buckets;
                        t.segments = update.segments;
                        t.connections = update.connections;
                        let pct = t.progress_pct();
                        if let Some(f) = t.files.first_mut() {
                            f.size_mb = t.total_mb;
                            f.progress = pct;
                        }
                    }
                }
                RuntimeEvent::DhtNodes(n) => {
                    *dht_nodes = n;
                }
                RuntimeEvent::BtSnapshot { task_id, snapshot } => {
                    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
                        if matches!(t.status, TaskStatus::Failed | TaskStatus::Paused) {
                            continue;
                        }
                        if t.bt_info_hash.is_none() && !snapshot.info_hash.is_empty() {
                            t.bt_info_hash = Some(snapshot.info_hash.to_ascii_lowercase());
                        }
                        if let Some(real_name) = snapshot.name
                            && !real_name.is_empty()
                        {
                            if t.status != TaskStatus::Completed {
                                let clean_real =
                                    windm_core::sanitize_filename(&windm_core::strip_magnet_suffix(&real_name));
                                if !clean_real.is_empty() && is_safe_rel_path(&clean_real) {
                                    let final_base = t.base_download_dir(&settings.download_dir);
                                    t.path = final_base.join(&clean_real).to_string_lossy().into_owned();
                                }
                            }
                            t.name = real_name;
                        }
                        if let Some(err) = snapshot.error {
                            if t.status == TaskStatus::Completed {
                                // Never downgrade a completed file back to Failed on a seeding error
                                t.seeding = false;
                                t.up_speed = 0.0;
                                t.connections.clear();
                                toasts.push(format!("{}: {err}", t.name));
                                need_save = true;
                                continue;
                            }
                            let delta = self.take_elapsed_ms(&task_id);
                            Self::apply_elapsed_ms(t, delta);
                            t.status = TaskStatus::Failed;
                            t.down_speed = 0.0;
                            t.up_speed = 0.0;
                            t.seeding = false;
                            t.connections.clear();
                            t.error_msg = err;
                            need_reconcile = true;
                            need_save = true;
                            continue;
                        }

                        t.total_bytes = snapshot.total_bytes;
                        t.downloaded_bytes = snapshot.downloaded_bytes;
                        t.sync_mb_from_bytes();
                        t.down_speed = snapshot.down_speed_mbps;
                        t.up_speed = snapshot.up_speed_mbps;
                        t.share_ratio = snapshot.share_ratio;
                        t.peers = snapshot.live_peers;
                        if t.down_speed > t.peak_speed {
                            t.peak_speed = t.down_speed;
                        }
                        if t.down_speed > 0.0 {
                            t.avg_speed = if t.avg_speed > 0.0 {
                                t.avg_speed * 0.85 + t.down_speed * 0.15
                            } else {
                                t.down_speed
                            };
                        }
                        if t.status == TaskStatus::Active {
                            t.speed_history.push(t.down_speed);
                            if t.speed_history.len() > 30 {
                                t.speed_history.remove(0);
                            }
                        }
                        if snapshot.total_pieces > 0 {
                            t.total_pieces = snapshot.total_pieces;
                            t.piece_size_label = snapshot.piece_size_label;
                            t.buckets = snapshot.buckets;
                        }
                        if !snapshot.files.is_empty() {
                            t.files = snapshot.files;
                        }
                        t.connections = snapshot.connections;

                        if snapshot.finished
                            && t.status != TaskStatus::Completed
                            && !self.bt_finalizing.contains(&task_id)
                        {
                            self.bt_finalizing.insert(task_id.clone());
                            let final_base_dir = t.base_download_dir(&settings.download_dir);
                            let staging_root = t.bt_staging_dir(&settings.download_dir);
                            let source_fallback = t
                                .torrent_cache_path
                                .as_deref()
                                .filter(|p| Path::new(p).is_file())
                                .unwrap_or(&t.url)
                                .to_string();
                            let has_unselected = t.files.iter().any(|f| !f.checked);
                            let selected_rel_files = if has_unselected {
                                Some(
                                    t.files
                                        .iter()
                                        .filter(|f| f.checked)
                                        .map(|f| f.name.clone())
                                        .collect::<Vec<_>>(),
                                )
                            } else {
                                None
                            };
                            let policy = settings.file_conflict_policy;
                            let bt_cell = Arc::clone(&self.bt_manager);
                            let tx = self.event_tx.clone();
                            let tid = task_id.clone();

                            self.rt.spawn(async move {
                                let (cached_bytes, resolved_staging_dir) = if let Some(bt) = bt_cell.get() {
                                    let bytes = bt.cached_torrent_bytes(&tid);
                                    let out = bt.output_dir(&tid).unwrap_or_else(|| staging_root.clone());
                                    if bt.has_task(&tid) {
                                        let _ = bt.remove(&tid, false).await;
                                        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                                    }
                                    (bytes, out)
                                } else {
                                    (None, staging_root.clone())
                                };

                                let move_res = tokio::task::spawn_blocking(move || {
                                    move_bt_staging_to_final(
                                        &staging_root,
                                        &resolved_staging_dir,
                                        &final_base_dir,
                                        selected_rel_files.as_deref(),
                                        policy,
                                    )
                                })
                                .await
                                .map_err(std::io::Error::other)
                                .and_then(|r| r);

                                match move_res {
                                    Ok(outcome) => {
                                        let mut seeding = false;
                                        if outcome.can_remount
                                            && let Some(bt) = bt_cell.get()
                                        {
                                            match bt
                                                .remount_for_seeding(
                                                    &tid,
                                                    cached_bytes,
                                                    &source_fallback,
                                                    outcome.remount_dir,
                                                )
                                                .await
                                            {
                                                Ok(()) => seeding = true,
                                                Err(e) => {
                                                    let _ = tx.send(RuntimeEvent::Toast(format!(
                                                        "{}: {e}",
                                                        rust_i18n::t!("toast_seed_stopped")
                                                    )));
                                                }
                                            }
                                        }
                                        let _ = tx.send(RuntimeEvent::BtFinalized {
                                            task_id: tid,
                                            final_path: outcome.final_path.map(|p| p.to_string_lossy().into_owned()),
                                            seeding,
                                            skipped_conflict: outcome.skipped_conflict,
                                            renamed_files: outcome.renamed_files,
                                            error: None,
                                        });
                                    }
                                    Err(e) => {
                                        let _ = tx.send(RuntimeEvent::BtFinalized {
                                            task_id: tid,
                                            final_path: None,
                                            seeding: false,
                                            skipped_conflict: false,
                                            renamed_files: Vec::new(),
                                            error: Some(e.to_string()),
                                        });
                                    }
                                }
                            });
                        }
                    }
                }
                RuntimeEvent::BtFinalized {
                    task_id,
                    final_path,
                    seeding,
                    skipped_conflict,
                    renamed_files,
                    error,
                } => {
                    self.bt_finalizing.remove(&task_id);
                    let delta = self.take_elapsed_ms(&task_id);
                    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
                        Self::apply_elapsed_ms(t, delta);
                        if let Some(err) = error {
                            t.status = TaskStatus::Failed;
                            t.down_speed = 0.0;
                            t.up_speed = 0.0;
                            t.seeding = false;
                            t.connections.clear();
                            let lower = err.to_ascii_lowercase();
                            let is_locked = lower.contains("os error 32")
                                || lower.contains("os error 5")
                                || lower.contains("sharing violation")
                                || lower.contains("permission denied")
                                || lower.contains("being used by another process");
                            t.error_msg = if is_locked {
                                rust_i18n::t!("err_target_file_locked").into_owned()
                            } else {
                                err
                            };
                        } else {
                            if let Some(fp) = final_path {
                                t.path = fp;
                            }
                            for (old_rel, new_rel) in renamed_files {
                                if let Some(file) = t.files.iter_mut().find(|f| f.name == old_rel) {
                                    file.name = new_rel;
                                }
                            }
                            t.skip_delete_local = skipped_conflict;
                            t.status = TaskStatus::Completed;
                            t.completed_at = Some(now_unix_secs());
                            t.down_speed = 0.0;
                            t.seeding = seeding;
                            if !seeding {
                                t.up_speed = 0.0;
                                t.connections.clear();
                            }
                            t.refresh_file_presence();
                            t.hash_algo = "SHA-1/SHA-256 (BT)".to_string();
                            if settings.sound_notify {
                                play_completion_chime();
                            }
                            toasts.push(format!("{}: {}", rust_i18n::t!("toast_bt_completed"), t.name));
                        }
                    }
                    self.enforce_seeding_limit(tasks, settings);
                    need_reconcile = true;
                    need_save = true;
                }
                RuntimeEvent::Completed {
                    task_id,
                    run_id,
                    total_bytes,
                    negotiated_proto,
                } => {
                    if self.is_stale_run(&task_id, run_id) {
                        continue;
                    }
                    let delta = self.take_elapsed_ms(&task_id);
                    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
                        Self::apply_elapsed_ms(t, delta);
                        t.total_bytes = total_bytes;
                        t.downloaded_bytes = total_bytes;
                        t.sync_mb_from_bytes();
                        t.down_speed = 0.0;
                        t.negotiated_proto = negotiated_proto;
                        t.sha256_hex = None;
                        t.hash_algo = rust_i18n::t!("hash_unverified").into_owned();
                        t.status = TaskStatus::Completed;
                        t.completed_at = Some(now_unix_secs());
                        t.file_missing = false;
                        t.connections.clear();
                        t.buckets = vec![BucketState::Done; t.buckets.len().max(1)];
                        for f in &mut t.files {
                            f.size_mb = t.total_mb;
                            f.progress = 100.0;
                        }
                        if settings.sound_notify {
                            play_completion_chime();
                        }
                        toasts.push(format!("{}: {}", rust_i18n::t!("toast_download_completed"), t.name));
                    }
                    need_reconcile = true;
                    need_save = true;
                }
                RuntimeEvent::Sha256Computed { task_id, sha256_hex } => {
                    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
                        t.sha256_hex = Some(sha256_hex.clone());
                        t.hash_algo = format!("SHA-256 ({}…)", &sha256_hex[..12.min(sha256_hex.len())]);
                    }
                    need_save = true;
                }
                RuntimeEvent::Sha256Failed { task_id } => {
                    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
                        t.sha256_hex = None;
                        t.hash_algo = rust_i18n::t!("hash_unverified").into_owned();
                    }
                }
                RuntimeEvent::Paused { task_id, run_id } => {
                    if self.is_stale_run(&task_id, run_id) {
                        continue;
                    }
                    let delta = self.take_elapsed_ms(&task_id);
                    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
                        Self::apply_elapsed_ms(t, delta);
                        if t.status == TaskStatus::Active {
                            t.status = TaskStatus::Paused;
                        }
                        t.down_speed = 0.0;
                        t.connections.clear();
                    }
                    need_reconcile = true;
                    need_save = true;
                }
                RuntimeEvent::Failed { task_id, run_id, error } => {
                    if self.is_stale_run(&task_id, run_id) {
                        continue;
                    }
                    let delta = self.take_elapsed_ms(&task_id);
                    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
                        Self::apply_elapsed_ms(t, delta);
                        t.status = TaskStatus::Failed;
                        t.down_speed = 0.0;
                        t.connections.clear();
                        let lower = error.to_ascii_lowercase();
                        let is_duplicate_bt = lower.contains("duplicate torrent");
                        let is_locked = Path::new(&t.part_path()).exists()
                            && (lower.contains("os error 32")
                                || lower.contains("os error 5")
                                || lower.contains("sharing violation")
                                || lower.contains("permission denied")
                                || lower.contains("being used by another process"));
                        t.error_msg = if is_duplicate_bt {
                            rust_i18n::t!("err_duplicate_bt_task").into_owned()
                        } else if is_locked {
                            rust_i18n::t!("err_target_file_locked").into_owned()
                        } else {
                            error
                        };
                    }
                    need_reconcile = true;
                    need_save = true;
                }
                RuntimeEvent::Toast(msg) => {
                    toasts.push(msg);
                }
            }
        }

        if need_reconcile {
            self.reconcile_queue(tasks, settings);
        }
        if need_save {
            self.save_tasks(tasks);
        }
        need_save
    }

    pub fn probe_url(
        &self,
        seq: u64,
        url: String,
        settings: &AppSettings,
        use_auth: bool,
        auth_user: String,
        auth_pass: String,
    ) {
        let proxy = Self::build_proxy_config(settings);
        let init_down_bps = if settings.down_limit_on {
            u64::from(settings.down_limit_kb) * 1024
        } else {
            0
        };
        let init_up_bps = if settings.up_limit_on {
            u64::from(settings.up_limit_kb) * 1024
        } else {
            0
        };
        let tx = self.probe_tx.clone();
        let bt_cell = Arc::clone(&self.bt_manager);
        let default_dir = PathBuf::from(&settings.download_dir);
        self.rt.spawn(async move {
            const MAX_TORRENT_BYTES: usize = 10 * 1024 * 1024;
            let normalized = windm_core::normalize_download_url(&url);
            let proto = windm_core::detect_protocol(&normalized);
            let res = match proto {
                Some(Protocol::Http) => {
                    match probe_http_url(&normalized, &proxy, use_auth, &auth_user, &auth_pass).await {
                        Ok(info) if info.is_torrent => {
                            match fetch_http_bytes(
                                &normalized,
                                &proxy,
                                use_auth,
                                &auth_user,
                                &auth_pass,
                                MAX_TORRENT_BYTES,
                            )
                            .await
                            {
                                Ok(bytes) => parse_torrent_bytes(&bytes)
                                    .map(UrlProbeResult::Torrent)
                                    .map_err(|e| e.to_string()),
                                Err(e) => Err(e),
                            }
                        }
                        Ok(info) => Ok(UrlProbeResult::Direct {
                            total_bytes: info.total_bytes,
                            country_code: info.server_ip.and_then(lookup_country_code),
                            latency_ms: info.latency_ms,
                            suggested_filename: info.suggested_filename,
                        }),
                        Err(e) => Err(e),
                    }
                }
                Some(Protocol::Ftp) => match probe_ftp_url(&normalized, use_auth, &auth_user, &auth_pass).await {
                    Ok(info) => Ok(UrlProbeResult::Direct {
                        total_bytes: info.total_bytes,
                        country_code: info.server_ip.and_then(lookup_country_code),
                        latency_ms: info.latency_ms,
                        suggested_filename: None,
                    }),
                    Err(e) => Err(e),
                },
                Some(Protocol::Bt) => {
                    let lower = normalized.to_ascii_lowercase();
                    if lower.starts_with("http://") || lower.starts_with("https://") {
                        match fetch_http_bytes(&normalized, &proxy, use_auth, &auth_user, &auth_pass, MAX_TORRENT_BYTES)
                            .await
                        {
                            Ok(bytes) => parse_torrent_bytes(&bytes)
                                .map(UrlProbeResult::Torrent)
                                .map_err(|e| e.to_string()),
                            Err(e) => Err(e),
                        }
                    } else {
                        match tokio::fs::read(&normalized).await {
                            Ok(bytes) => parse_torrent_bytes(&bytes)
                                .map(UrlProbeResult::Torrent)
                                .map_err(|e| e.to_string()),
                            Err(e) => Err(e.to_string()),
                        }
                    }
                }
                Some(Protocol::Magnet) => {
                    let bt_res = bt_cell
                        .get_or_try_init(|| async {
                            let mgr = BtManager::new(default_dir, init_down_bps, init_up_bps).await?;
                            Ok::<Arc<BtManager>, windm_engine_bt::BtEngineError>(Arc::new(mgr))
                        })
                        .await;
                    match bt_res {
                        Ok(bt) => bt
                            .probe_magnet_metadata(&normalized, std::time::Duration::from_secs(45))
                            .await
                            .map(UrlProbeResult::Torrent)
                            .map_err(|e| e.to_string()),
                        Err(e) => Err(e.to_string()),
                    }
                }
                _ => Err("Unsupported protocol for probe".to_string()),
            };
            let _ = tx.send((seq, url, res));
        });
    }

    pub fn drain_url_probes(&self) -> Vec<(u64, String, Result<UrlProbeResult, String>)> {
        let mut out = Vec::new();
        while let Ok(item) = self.probe_rx.try_recv() {
            out.push(item);
        }
        out
    }
}

pub(crate) fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn same_dir_path(a: &Path, b: &Path) -> bool {
    if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return ca == cb;
    }
    let sa = a.to_string_lossy().trim_end_matches(['\\', '/']).to_ascii_lowercase();
    let sb = b.to_string_lossy().trim_end_matches(['\\', '/']).to_ascii_lowercase();
    !sa.is_empty() && sa == sb
}

async fn prune_empty_parents(mut dir: PathBuf, stop_at: &Path) {
    loop {
        if dir.as_os_str().is_empty() || same_dir_path(&dir, stop_at) {
            break;
        }
        if tokio::fs::remove_dir(&dir).await.is_err() {
            break;
        }
        match dir.parent() {
            Some(p) => dir = p.to_path_buf(),
            None => break,
        }
    }
}

/// Safely remove local files belonging to a BT/Magnet task (used as a fallback when
/// the task's in-memory `librqbit` handle no longer exists, e.g. after app restart).
/// Never blindly calls `remove_dir_all` on directories that may contain pre-existing user files.
async fn cleanup_bt_local_files(task_path: &str, file_names: &[String], download_root: &str) {
    let target = PathBuf::from(task_path);
    let root = PathBuf::from(download_root);

    if target.is_file() {
        remove_file_if_exists(target).await;
        return;
    }

    if target.is_dir() {
        // Delete only tracked relative files that stay strictly inside `target`,
        // then prune empty subdirectories up to `root`.
        for rel in file_names {
            if !is_safe_rel_path(rel) {
                continue;
            }
            let p = target.join(rel);
            remove_file_if_exists(p.clone()).await;
            if let Some(parent) = p.parent() {
                prune_empty_parents(parent.to_path_buf(), &root).await;
            }
        }
        if !same_dir_path(&target, &root) {
            // Only remove the task directory if it is now completely empty.
            let _ = tokio::fs::remove_dir(&target).await;
        }
        return;
    }

    // Fallback: `task_path` wasn't found directly; try deleting each tracked file under `download_root`
    // or `task_path`'s parent directory.
    let base = target
        .parent()
        .filter(|p| p.is_dir())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.clone());
    for rel in file_names {
        if !is_safe_rel_path(rel) {
            continue;
        }
        let p = base.join(rel);
        remove_file_if_exists(p.clone()).await;
        if let Some(parent) = p.parent() {
            prune_empty_parents(parent.to_path_buf(), &root).await;
        }
    }
}

/// Apply `FileConflictPolicy` to a single-file task's `path` & `name`.
/// Returns `false` if `FileConflictPolicy::Skip` decides the task should be skipped.
pub(crate) fn resolve_task_file_conflict(task: &mut Task, existing_tasks: &[Task], policy: FileConflictPolicy) -> bool {
    if task.proto.is_p2p() {
        return true;
    }

    let is_taken = |candidate: &str| -> bool {
        let p = Path::new(candidate);
        let temp_part = temp_part_path_for(candidate, &task.id);
        p.exists()
            || Path::new(&temp_part).exists()
            || existing_tasks
                .iter()
                .any(|t| t.id != task.id && t.path.eq_ignore_ascii_case(candidate))
    };

    if !is_taken(&task.path) {
        return true;
    }

    match policy {
        FileConflictPolicy::Overwrite => true,
        FileConflictPolicy::Skip => false,
        FileConflictPolicy::AutoRename => {
            let orig = Path::new(&task.path);
            let parent = orig.parent().unwrap_or_else(|| Path::new(""));
            let stem = orig
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("download");
            let ext = orig.extension().and_then(|e| e.to_str()).unwrap_or("");

            for idx in 1u32..=9999 {
                let file_name = if ext.is_empty() {
                    format!("{stem}({idx})")
                } else {
                    format!("{stem}({idx}).{ext}")
                };
                let candidate = parent.join(&file_name).to_string_lossy().into_owned();
                if !is_taken(&candidate) {
                    task.path = candidate;
                    task.name = file_name;
                    if let Some(first) = task.files.first_mut() {
                        first.name = task.name.clone();
                    }
                    return true;
                }
            }
            true
        }
    }
}

fn url_has_userinfo(raw: &str) -> bool {
    if !raw.contains('@') {
        return false;
    }
    url::Url::parse(raw)
        .map(|u| !u.username().is_empty() || u.password().is_some())
        .unwrap_or(false)
}
