pub mod batch;
pub mod engine;
pub mod format;
pub mod model;
pub mod queue;
pub mod rate_limit;
pub mod settings;
pub mod toast;

pub use batch::{BatchMode, BatchSpec, detect_protocol, expand_batch_urls, match_clipboard_download_url, normalize_download_url};
pub use engine::{EngineCommand, EngineEvent, MockEngine};
pub use format::{format_eta, format_size_bytes, format_size_mb, format_speed_mbps};
pub use model::{
    BucketState, CompletedProtoFilter, ConnectionInfo, DownloadingStatusFilter, FileEntry, InspectorTab, NavView,
    Protocol, SegmentState, Task, TaskStatus, strip_magnet_suffix,
};
pub use queue::{prioritize_task, reorder_task, schedule_queue};
pub use rate_limit::RateLimiter;
pub use settings::{
    AppSettings, FileConflictPolicy, Language, PreallocMode, ProxyMode, ThemeMode,
    default_clipboard_excluded_sites, default_clipboard_file_types,
};
pub use toast::{ToastItem, ToastQueue};
