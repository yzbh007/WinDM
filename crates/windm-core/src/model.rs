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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub name: String,
    pub proto: Protocol,
    pub negotiated_proto: String,
    pub status: TaskStatus,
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
    pub file_missing: bool,
    pub seeding: bool,
    pub share_ratio: f64,
    pub error_msg: String,
    pub buckets: Vec<BucketState>,
    pub speed_history: Vec<f64>,
    pub files: Vec<FileEntry>,
    pub connections: Vec<ConnectionInfo>,
}

impl Task {
    pub fn progress_pct(&self) -> f64 {
        if self.total_mb <= 0.0 {
            return 0.0;
        }
        ((self.downloaded_mb / self.total_mb) * 100.0).clamp(0.0, 100.0)
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletedProtoFilter {
    All,
    Http,
    Ftp,
    Bt,
    Magnet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Overview,
    Files,
    Peers,
}
