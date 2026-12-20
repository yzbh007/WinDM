use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Protocol {
    Http,
    Ftp,
    Bt,
    Magnet,
}

impl Protocol {
    pub fn is_p2p(self) -> bool {
        matches!(self, Self::Bt | Self::Magnet)
    }

    pub fn search_key(self) -> &'static str {
        match self {
            Self::Http => "http https",
            Self::Ftp => "ftp ftps",
            Self::Bt => "bt bittorrent torrent",
            Self::Magnet => "magnet 磁力",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TaskStatus {
    Active,
    Queued,
    Paused,
    Failed,
    Completed,
}

impl TaskStatus {
    pub fn is_downloading_view(self) -> bool {
        matches!(self, Self::Active | Self::Queued | Self::Paused | Self::Failed)
    }
}

/// Visual chunk/piece bucket state for the 1..=96 slot progress map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BucketState {
    Pending = 0,
    Writing = 1,
    Partial = 2,
    Done = 3,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub size_mb: f64,
    pub progress: f64,
    pub checked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionInfo {
    pub id: String,
    pub addr: String,
    pub proto: String,
    pub speed: String,
    pub range_or_client: String,
    pub state: String,
}

/// Resumable byte range segment for HTTP/FTP chunked downloads.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentState {
    pub id: usize,
    pub start: u64,
    pub end: u64, // inclusive byte offset; u64::MAX means unknown length single-stream
    pub downloaded: u64,
    pub done: bool,
}

impl SegmentState {
    pub fn current_offset(&self) -> u64 {
        self.start.saturating_add(self.downloaded)
    }

    pub fn remaining(&self) -> u64 {
        if self.end == u64::MAX {
            return u64::MAX;
        }
        let total = self.end.saturating_sub(self.start).saturating_add(1);
        total.saturating_sub(self.downloaded)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    #[serde(default)]
    pub url: String,
    pub name: String,
    pub proto: Protocol,
    pub negotiated_proto: String,
    pub status: TaskStatus,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub downloaded_bytes: u64,
    pub total_mb: f64,
    pub downloaded_mb: f64,
    pub down_speed: f64, // MB/s
    pub up_speed: f64,   // MB/s
    pub avg_speed: f64,  // MB/s
    pub peak_speed: f64, // MB/s
    pub threads: u8,
    pub peers: u32,
    pub total_pieces: u32,
    pub piece_size_label: String,
    pub path: String,
    pub hash_algo: String,
    #[serde(default)]
    pub sha256_hex: Option<String>,
    #[serde(default)]
    pub use_auth: bool,
    #[serde(default)]
    pub auth_user: String,
    #[serde(default)]
    pub auth_pass: String,
    #[serde(default)]
    pub server_country_code: Option<String>,
    #[serde(default)]
    pub server_latency_ms: Option<u64>,
    #[serde(default)]
    pub completed_at: Option<i64>,
    #[serde(default)]
    pub elapsed_ms: Option<u64>,
    #[serde(default)]
    pub segments: Vec<SegmentState>,
    pub file_missing: bool,
    #[serde(default)]
    pub missing_files: Vec<String>,
    #[serde(default)]
    pub bt_selected_files: Option<Vec<usize>>,
    #[serde(default)]
    pub torrent_cache_path: Option<String>,
    #[serde(default)]
    pub bt_info_hash: Option<String>,
    pub seeding: bool,
    pub share_ratio: f64,
    pub error_msg: String,
    pub buckets: Vec<BucketState>,
    pub speed_history: Vec<f64>,
    pub files: Vec<FileEntry>,
    pub connections: Vec<ConnectionInfo>,
}

impl Default for Task {
    fn default() -> Self {
        Self {
            id: String::new(),
            url: String::new(),
            name: String::new(),
            proto: Protocol::Http,
            negotiated_proto: String::new(),
            status: TaskStatus::Queued,
            total_bytes: 0,
            downloaded_bytes: 0,
            total_mb: 0.0,
            downloaded_mb: 0.0,
            down_speed: 0.0,
            up_speed: 0.0,
            avg_speed: 0.0,
            peak_speed: 0.0,
            threads: 8,
            peers: 0,
            total_pieces: 8,
            piece_size_label: String::new(),
            path: String::new(),
            hash_algo: String::new(),
            sha256_hex: None,
            use_auth: false,
            auth_user: String::new(),
            auth_pass: String::new(),
            server_country_code: None,
            server_latency_ms: None,
            completed_at: None,
            elapsed_ms: None,
            segments: Vec::new(),
            file_missing: false,
            missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
            seeding: false,
            share_ratio: 0.0,
            error_msg: String::new(),
            buckets: Vec::new(),
            speed_history: Vec::new(),
            files: Vec::new(),
            connections: Vec::new(),
        }
    }
}

pub const TEMP_DIR_NAME: &str = ".windm_tmp";

pub fn sanitize_temp_key(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "task".to_string()
    } else {
        cleaned
    }
}

pub fn temp_part_path_for(final_path: &str, task_id: &str) -> String {
    use std::path::Path;

    let p = Path::new(final_path);
    let parent = p.parent().unwrap_or_else(|| Path::new(""));
    let file_name = p
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("download");
    let key = sanitize_temp_key(task_id);
    parent
        .join(TEMP_DIR_NAME)
        .join(format!("{key}_{file_name}.part"))
        .to_string_lossy()
        .into_owned()
}

impl Task {
    pub fn progress_pct(&self) -> f64 {
        if self.total_bytes > 0 {
            return ((self.downloaded_bytes as f64 / self.total_bytes as f64) * 100.0).clamp(0.0, 100.0);
        }
        if self.total_mb <= 0.0 {
            return 0.0;
        }
        ((self.downloaded_mb / self.total_mb) * 100.0).clamp(0.0, 100.0)
    }

    pub fn sync_mb_from_bytes(&mut self) {
        self.total_mb = self.total_bytes as f64 / (1024.0 * 1024.0);
        self.downloaded_mb = self.downloaded_bytes as f64 / (1024.0 * 1024.0);
    }

    pub fn part_path(&self) -> String {
        temp_part_path_for(&self.path, &self.id)
    }

    /// Base download directory (parent of `self.path`, or `fallback_dir` if unavailable).
    pub fn base_download_dir(&self, fallback_dir: &str) -> std::path::PathBuf {
        use std::path::{Path, PathBuf};

        let p = Path::new(&self.path);
        let fb = Path::new(fallback_dir);
        if self.path.is_empty() || (!fallback_dir.is_empty() && p == fb) {
            return PathBuf::from(fallback_dir);
        }
        p.parent()
            .map(Path::to_path_buf)
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| PathBuf::from(fallback_dir))
    }

    /// Isolated temporary staging directory for BT/Magnet downloads inside `<download_dir>/.windm_tmp/<task_id>`.
    pub fn bt_staging_dir(&self, fallback_dir: &str) -> std::path::PathBuf {
        self.base_download_dir(fallback_dir)
            .join(TEMP_DIR_NAME)
            .join(sanitize_temp_key(&self.id))
    }

    /// Normalize legacy `[Magnet]` suffix out of `task.path` and check actual disk presence.
    /// Updates `self.file_missing` (true only when all checked files are missing) and `self.missing_files`.
    pub fn refresh_file_presence(&mut self) -> bool {
        use std::path::Path;

        if self.proto.is_p2p() {
            let cleaned = strip_magnet_suffix(&self.path);
            if cleaned != self.path {
                self.path = cleaned;
            }
        }

        if self.proto.is_p2p() && self.files.len() > 1 {
            let raw_path = Path::new(&self.path);
            let parent_dir = raw_path.parent().filter(|p| !p.as_os_str().is_empty());
            let clean_name = strip_magnet_suffix(&self.name);
            let mut missing = Vec::new();
            let mut checked_total = 0usize;

            for f in self.files.iter().filter(|f| f.checked) {
                checked_total += 1;
                let mut found = false;
                if let Some(parent) = parent_dir
                    && parent.join(&f.name).exists()
                {
                    found = true;
                }
                if !found && raw_path.is_dir() && raw_path.join(&f.name).exists() {
                    found = true;
                }
                if !found
                    && let Some(parent) = parent_dir
                    && !clean_name.is_empty()
                    && parent.join(&clean_name).join(&f.name).exists()
                {
                    found = true;
                }
                if !found {
                    missing.push(f.name.clone());
                }
            }

            if checked_total == 0 {
                self.missing_files.clear();
                self.file_missing = !raw_path.exists();
            } else {
                let all_missing = missing.len() == checked_total;
                self.missing_files = missing;
                self.file_missing = all_missing;
            }
            return self.file_missing;
        }

        let exists = Path::new(&self.path).exists() || {
            let cleaned = strip_magnet_suffix(&self.path);
            cleaned != self.path && Path::new(&cleaned).exists()
        };
        self.missing_files.clear();
        if !exists && let Some(f) = self.files.first() {
            self.missing_files.push(f.name.clone());
        }
        self.file_missing = !exists;
        self.file_missing
    }
}

pub fn strip_magnet_suffix(s: &str) -> String {
    s.trim_end()
        .strip_suffix(" [Magnet]")
        .or_else(|| s.trim_end().strip_suffix("[Magnet]"))
        .map(|v| v.trim_end().to_string())
        .unwrap_or_else(|| s.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavView {
    Downloading,
    Completed,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadingStatusFilter {
    All,
    Active,
    Queued,
    Paused,
    Failed,
}

impl DownloadingStatusFilter {
    pub fn matches(self, status: TaskStatus) -> bool {
        match self {
            Self::All => status.is_downloading_view(),
            Self::Active => status == TaskStatus::Active,
            Self::Queued => status == TaskStatus::Queued,
            Self::Paused => status == TaskStatus::Paused,
            Self::Failed => status == TaskStatus::Failed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletedProtoFilter {
    All,
    Http,
    Ftp,
    Bt,
    Magnet,
}

impl CompletedProtoFilter {
    pub fn matches(self, proto: Protocol) -> bool {
        match self {
            Self::All => true,
            Self::Http => proto == Protocol::Http,
            Self::Ftp => proto == Protocol::Ftp,
            Self::Bt => proto == Protocol::Bt,
            Self::Magnet => proto == Protocol::Magnet,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Overview,
    Files,
    Peers,
}
