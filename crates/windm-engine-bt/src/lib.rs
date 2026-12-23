pub mod bitmap;

use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::num::NonZeroU32;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};

use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, Api, ListenerMode, ListenerOptions, Magnet, ManagedTorrent,
    Session, SessionOptions, TorrentStatsState, torrent_from_bytes,
};
use thiserror::Error;
use windm_core::{BucketState, ConnectionInfo, FileEntry, format_size_bytes};

use crate::bitmap::map_pieces_to_buckets;

#[derive(Debug, Error)]
pub enum BtEngineError {
    #[error("Failed to initialize librqbit session: {0}")]
    SessionInit(String),
    #[error("Failed to add torrent/magnet task: {0}")]
    AddTorrent(String),
    #[error("Duplicate torrent: already active in another task")]
    DuplicateTorrent,
    #[error("Torrent is still initializing")]
    InitializingTorrent,
    #[error("Invalid file selection: {0}")]
    InvalidSelection(String),
    #[error("Target path conflict: {0}")]
    PathConflict(String),
    #[error("Unsafe path in torrent metadata: {0}")]
    UnsafePath(String),
    #[error("Torrent operation failed: {0}")]
    Operation(String),
}

#[derive(Debug, Clone)]
pub struct TorrentPreviewFile {
    pub index: usize,
    pub path: String,
    pub len: u64,
    pub selected: bool,
}

#[derive(Debug, Clone)]
pub struct TorrentPreview {
    pub info_hash: String,
    pub name: String,
    pub total_bytes: u64,
    pub piece_length: u32,
    pub tracker_count: usize,
    pub is_private: bool,
    pub files: Vec<TorrentPreviewFile>,
    pub raw_bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct MagnetUriSummary {
    pub info_hash: String,
    pub name: Option<String>,
    pub exact_length: Option<u64>,
    pub tracker_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBtTarget {
    /// Directory passed to `librqbit` `AddTorrentOptions::output_folder`.
    pub output_folder: PathBuf,
    /// User-facing path saved in `Task::path` (single file path or multi-file folder path).
    pub display_path: PathBuf,
    pub is_multi_file: bool,
}

/// Normalize a BitTorrent info hash (40-char Hex, 32-char Base32, or 64-char v2 Hex)
/// into a lowercase hex string.
pub fn normalize_info_hash(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if (trimmed.len() == 40 || trimmed.len() == 64) && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(trimmed.to_ascii_lowercase());
    }
    if trimmed.len() == 32 {
        let bytes = decode_base32_rfc4648(trimmed)?;
        if bytes.len() == 20 {
            let mut hex = String::with_capacity(40);
            for b in bytes {
                use std::fmt::Write as _;
                let _ = write!(&mut hex, "{b:02x}");
            }
            return Some(hex);
        }
    }
    None
}

fn decode_base32_rfc4648(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 5) / 8);
    let mut buffer: u32 = 0;
    let mut bits_left: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a',
            b'2'..=b'7' => b - b'2' + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | u32::from(val);
        bits_left += 5;
        if bits_left >= 8 {
            bits_left -= 8;
            out.push((buffer >> bits_left) as u8);
            buffer &= (1u32 << bits_left) - 1;
        }
    }
    Some(out)
}

/// Reject any torrent file relative path that contains path traversal (`..`),
/// root/prefix components, drive prefixes, or empty segments.
pub fn validate_torrent_rel_path(rel: &str) -> Result<(), BtEngineError> {
    let trimmed = rel.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(BtEngineError::UnsafePath(rel.to_string()));
    }
    let normalized = trimmed.replace('\\', "/");
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains(':') {
            return Err(BtEngineError::UnsafePath(rel.to_string()));
        }
    }
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(_) => {}
            _ => return Err(BtEngineError::UnsafePath(rel.to_string())),
        }
    }
    Ok(())
}

/// Sanitize a multi-file torrent root folder name according to the Windows-safe rules:
/// 1. Replace control chars and `< > : " / \ | ? *` with `_`.
/// 2. Trim leading/trailing whitespace and trailing `.`.
/// 3. Truncate on UTF-8 char boundary to at most 80 chars, then trim trailing whitespace and `.` again.
/// 4. Prefix `_` if stem before first `.` matches a Windows reserved device name.
/// 5. Fallback to `torrent_{info_hash[..8]}` if empty, `.`, or `..`.
pub fn sanitize_folder_name(name: &str, info_hash: &str) -> String {
    const MAX_CHARS: usize = 80;

    // 1. Replace control chars and Windows-illegal chars with '_'
    let replaced: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();

    // 2. Trim leading/trailing whitespace and trailing '.'
    let trimmed = replaced.trim().trim_end_matches(['.', ' ', '\t']);

    // 3. Truncate on UTF-8 char boundary and re-trim trailing whitespace and '.'
    let truncated: String = trimmed.chars().take(MAX_CHARS).collect();
    let mut cleaned = truncated.trim().trim_end_matches(['.', ' ', '\t']).to_string();

    // 4. Prefix '_' if stem before first '.' is a Windows reserved device name
    let stem = cleaned.split('.').next().unwrap_or("");
    if is_windows_reserved_device_name(stem) {
        cleaned.insert(0, '_');
    }

    // 5. Fallback if empty, ".", or ".."
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        let prefix: String = info_hash
            .trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(8)
            .collect::<String>()
            .to_ascii_lowercase();
        if prefix.is_empty() {
            "torrent_task".to_string()
        } else {
            format!("torrent_{prefix}")
        }
    } else {
        cleaned
    }
}

fn is_windows_reserved_device_name(stem: &str) -> bool {
    let upper = stem.trim().to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

pub fn normalize_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    let trimmed = raw.trim().trim_end_matches('\\');
    if cfg!(windows) {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed.to_string()
    }
}

fn path_exists_on_disk(path: &Path) -> bool {
    path.exists() || std::fs::symlink_metadata(path).is_ok()
}

/// Synchronously parse `.torrent` bencode bytes for instant modal preview and validation.
pub fn parse_torrent_bytes(bytes: &[u8]) -> Result<TorrentPreview, BtEngineError> {
    let meta =
        torrent_from_bytes(bytes).map_err(|e| BtEngineError::AddTorrent(format!("Invalid .torrent file: {e}")))?;
    let raw_hash = meta.info_hash.as_string();
    let info_hash = normalize_info_hash(&raw_hash).unwrap_or_else(|| raw_hash.to_ascii_lowercase());
    let mut trackers: HashSet<String> = HashSet::new();
    for tr in meta.iter_announce() {
        if let Ok(s) = std::str::from_utf8(tr.as_ref()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                trackers.insert(trimmed.to_string());
            }
        }
    }
    let tracker_count = trackers.len();

    let info = meta
        .info
        .data
        .validate()
        .map_err(|e| BtEngineError::AddTorrent(format!("Invalid torrent info: {e}")))?;

    let mut files = Vec::new();
    let mut total_bytes = 0u64;
    for (index, fd) in info.iter_file_details().enumerate() {
        let len = fd.len;
        total_bytes = total_bytes.saturating_add(len);
        let path = fd
            .filename
            .iter_components()
            .map(|c| c.into_owned())
            .collect::<Vec<_>>()
            .join("/");
        validate_torrent_rel_path(&path)?;
        files.push(TorrentPreviewFile {
            index,
            path,
            len,
            selected: true,
        });
    }

    let name = info
        .name()
        .map(|n| n.into_owned())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| files.first().map(|f| f.path.clone()))
        .unwrap_or_else(|| "torrent".to_string());

    Ok(TorrentPreview {
        info_hash,
        name,
        total_bytes,
        piece_length: info.info().piece_length,
        tracker_count,
        is_private: info.info().private,
        files,
        raw_bytes: bytes.to_vec(),
    })
}

/// Synchronously parse a Magnet URI for instant 0ms preview before DHT metadata arrives.
pub fn parse_magnet_uri_summary(uri: &str) -> Result<MagnetUriSummary, BtEngineError> {
    let magnet = Magnet::parse(uri).map_err(|e| BtEngineError::AddTorrent(e.to_string()))?;
    let raw_hash = magnet
        .as_id20()
        .map(|id| id.as_string())
        .or_else(|| magnet.as_id32().map(|id| id.as_string()))
        .unwrap_or_default();
    let info_hash = normalize_info_hash(&raw_hash).unwrap_or_else(|| raw_hash.to_ascii_lowercase());
    let exact_length = uri.split_once('?').map(|(_, q)| q).and_then(|q| {
        q.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            if k.eq_ignore_ascii_case("xl") {
                v.parse::<u64>().ok()
            } else {
                None
            }
        })
    });
    Ok(MagnetUriSummary {
        info_hash,
        name: magnet.name,
        exact_length,
        tracker_count: magnet.trackers.len(),
    })
}

#[derive(Debug, Clone)]
pub struct BtTaskSnapshot {
    pub info_hash: String,
    pub name: Option<String>,
    pub output_dir: Option<String>,
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub uploaded_bytes: u64,
    pub down_speed_mbps: f64,
    pub up_speed_mbps: f64,
    pub share_ratio: f64,
    pub finished: bool,
    pub is_initializing: bool,
    pub live_peers: u32,
    pub total_pieces: u32,
    pub piece_size_label: String,
    pub buckets: Vec<BucketState>,
    pub files: Vec<FileEntry>,
    pub connections: Vec<ConnectionInfo>,
    pub error: Option<String>,
}

pub struct BtManager {
    session: Arc<Session>,
    api: Api,
    handles: RwLock<HashMap<String, Arc<ManagedTorrent>>>,
    output_dirs: RwLock<HashMap<String, PathBuf>>,
    torrent_bytes: RwLock<HashMap<String, Vec<u8>>>,
    /// In-memory path reservation map: `task_id -> normalized occupied path key`.
    reserved_paths: RwLock<HashMap<String, String>>,
    default_output_dir: PathBuf,
}

fn bps_to_nonzero(bps: u64) -> Option<NonZeroU32> {
    if bps == 0 {
        None
    } else {
        NonZeroU32::new(bps.min(u32::MAX as u64) as u32)
    }
}

impl BtManager {
    pub async fn new(default_output_dir: PathBuf, down_bps: u64, up_bps: u64) -> Result<Self, BtEngineError> {
        let make_opts = |listen_addr: SocketAddr, ipv4_only: bool| SessionOptions {
            persistence: None,
            listen: Some(ListenerOptions {
                mode: ListenerMode::TcpAndUtp,
                listen_addr,
                enable_upnp_port_forwarding: true,
                ipv4_only,
                ..Default::default()
            }),
            ipv4_only,
            ratelimits: LimitsConfig {
                download_bps: bps_to_nonzero(down_bps),
                upload_bps: bps_to_nonzero(up_bps),
            },
            ..Default::default()
        };

        // Prefer dual-stack (IPv4 + IPv6) TCP+uTP listening for maximum reachability behind CGNAT;
        // fall back cleanly to IPv4-only on systems where IPv6 is disabled.
        match Self::new_with_opts(
            default_output_dir.clone(),
            make_opts((Ipv6Addr::UNSPECIFIED, 0).into(), false),
        )
        .await
        {
            Ok(mgr) => Ok(mgr),
            Err(_) => {
                Self::new_with_opts(default_output_dir, make_opts((Ipv4Addr::UNSPECIFIED, 0).into(), true)).await
            }
        }
    }

    pub async fn new_with_opts(default_output_dir: PathBuf, opts: SessionOptions) -> Result<Self, BtEngineError> {
        let _ = std::fs::create_dir_all(&default_output_dir);
        let session = Session::new_with_opts(default_output_dir.clone(), opts)
            .await
            .map_err(|e| BtEngineError::SessionInit(e.to_string()))?;
        let api = Api::new(Arc::clone(&session), None);

        Ok(Self {
            session,
            api,
            handles: RwLock::new(HashMap::new()),
            output_dirs: RwLock::new(HashMap::new()),
            torrent_bytes: RwLock::new(HashMap::new()),
            reserved_paths: RwLock::new(HashMap::new()),
            default_output_dir,
        })
    }

    pub fn session(&self) -> &Arc<Session> {
        &self.session
    }

    pub fn listen_addr(&self) -> Option<SocketAddr> {
        self.session.listen_addr()
    }

    /// Live-update global BT download and upload rate limits without restarting any torrent.
    pub fn set_rate_limits(&self, down_bps: u64, up_bps: u64) {
        self.session.ratelimits.set_download_bps(bps_to_nonzero(down_bps));
        self.session.ratelimits.set_upload_bps(bps_to_nonzero(up_bps));
    }

    /// Real DHT routing table node count for the bottom status bar.
    pub fn dht_node_count(&self) -> u32 {
        self.session
            .get_dht()
            .map(|dht| dht.with_routing_tables(|v4, v6| (v4.len() + v6.len()) as u32))
            .unwrap_or(0)
    }

    pub fn has_task(&self, task_id: &str) -> bool {
        self.handles.read().map(|m| m.contains_key(task_id)).unwrap_or(false)
    }

    pub fn is_initializing(&self, task_id: &str) -> bool {
        self.handles
            .read()
            .ok()
            .and_then(|m| m.get(task_id).cloned())
            .is_some_and(|h| matches!(h.stats().state, TorrentStatsState::Initializing { .. }))
    }

    pub fn tracked_task_ids(&self) -> Vec<String> {
        self.handles
            .read()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn output_dir(&self, task_id: &str) -> Option<PathBuf> {
        self.output_dirs.read().ok().and_then(|m| m.get(task_id).cloned())
    }

    pub fn cached_torrent_bytes(&self, task_id: &str) -> Option<Vec<u8>> {
        self.torrent_bytes.read().ok().and_then(|m| m.get(task_id).cloned())
    }

    /// Register an existing task's occupied path in the in-memory Path Reservation Map.
    pub fn reserve_path(&self, task_id: &str, path: &Path) {
        let key = normalize_path_key(path);
        if key.is_empty() {
            return;
        }
        if let Ok(mut map) = self.reserved_paths.write() {
            map.insert(task_id.to_string(), key);
        }
    }

    /// Release a task's entry from the in-memory Path Reservation Map.
    pub fn release_reserved_path(&self, task_id: &str) {
        if let Ok(mut map) = self.reserved_paths.write() {
            map.remove(task_id);
        }
    }

    fn is_path_reserved_by_other(&self, task_id: &str, candidate: &Path) -> bool {
        let key = normalize_path_key(candidate);
        if key.is_empty() {
            return false;
        }
        self.reserved_paths
            .read()
            .map(|m| m.iter().any(|(tid, p)| tid != task_id && p == &key))
            .unwrap_or(false)
    }

    /// Resolve the final destination path for a brand-new `InfoHash` task according to the spec:
    /// - Single-file torrent (`files.len() == 1`): `output_folder = base_dir`, conflict -> error.
    /// - Multi-file torrent (`files.len() > 1`): `output_folder = base_dir/{sanitized_name}`,
    ///   auto-incrementing ` (1)`, ` (2)`, ... until neither on disk nor reserved in memory.
    pub fn resolve_target_path(
        &self,
        task_id: &str,
        base_dir: &Path,
        info_hash: &str,
        torrent_name: &str,
        files: &[TorrentPreviewFile],
        extra_reserved: &[PathBuf],
    ) -> Result<ResolvedBtTarget, BtEngineError> {
        let extra_keys: HashSet<String> = extra_reserved.iter().map(|p| normalize_path_key(p)).collect();
        let is_taken = |candidate: &Path| -> bool {
            path_exists_on_disk(candidate)
                || self.is_path_reserved_by_other(task_id, candidate)
                || extra_keys.contains(&normalize_path_key(candidate))
        };

        if files.len() <= 1 {
            let rel_name = files
                .first()
                .map(|f| f.path.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(torrent_name);
            validate_torrent_rel_path(rel_name)?;
            let display_path = base_dir.join(rel_name);
            if is_taken(&display_path) {
                return Err(BtEngineError::PathConflict(display_path.to_string_lossy().into_owned()));
            }
            return Ok(ResolvedBtTarget {
                output_folder: base_dir.to_path_buf(),
                display_path,
                is_multi_file: false,
            });
        }

        let folder_base = sanitize_folder_name(torrent_name, info_hash);
        let first_candidate = base_dir.join(&folder_base);
        if !is_taken(&first_candidate) {
            return Ok(ResolvedBtTarget {
                output_folder: first_candidate.clone(),
                display_path: first_candidate,
                is_multi_file: true,
            });
        }

        for idx in 1u32..=9999 {
            let candidate = base_dir.join(format!("{folder_base} ({idx})"));
            if !is_taken(&candidate) {
                return Ok(ResolvedBtTarget {
                    output_folder: candidate.clone(),
                    display_path: candidate,
                    is_multi_file: true,
                });
            }
        }

        Err(BtEngineError::PathConflict(
            first_candidate.to_string_lossy().into_owned(),
        ))
    }

    fn is_handle_owned_by_other(&self, task_id: &str, torrent_id: usize) -> bool {
        self.handles
            .read()
            .map(|m| m.iter().any(|(tid, h)| tid != task_id && h.id() == torrent_id))
            .unwrap_or(false)
    }

    fn is_info_hash_owned_by_other(&self, task_id: &str, info_hash: &str) -> bool {
        let Some(target) = normalize_info_hash(info_hash) else {
            return false;
        };
        self.handles
            .read()
            .map(|m| {
                m.iter()
                    .any(|(tid, h)| tid != task_id && h.info_hash().as_string().eq_ignore_ascii_case(&target))
            })
            .unwrap_or(false)
    }

    /// Probe a magnet link via DHT/trackers (`list_only: true`) to fetch full metadata & file list.
    /// Strictly never creates any directory or file on disk.
    pub async fn probe_magnet_metadata(
        &self,
        magnet_uri: &str,
        timeout: std::time::Duration,
    ) -> Result<TorrentPreview, BtEngineError> {
        self.probe_magnet_metadata_with_peers(magnet_uri, timeout, None).await
    }

    pub async fn probe_magnet_metadata_with_peers(
        &self,
        magnet_uri: &str,
        timeout: std::time::Duration,
        initial_peers: Option<Vec<SocketAddr>>,
    ) -> Result<TorrentPreview, BtEngineError> {
        if let Ok(summary) = parse_magnet_uri_summary(magnet_uri)
            && !summary.info_hash.is_empty()
            && self.is_info_hash_owned_by_other("", &summary.info_hash)
        {
            return Err(BtEngineError::DuplicateTorrent);
        }

        let probe_opts = AddTorrentOptions {
            list_only: true,
            initial_peers,
            ..Default::default()
        };
        let resp = tokio::time::timeout(
            timeout,
            self.session
                .add_torrent(AddTorrent::from_url(magnet_uri), Some(probe_opts)),
        )
        .await
        .map_err(|_| BtEngineError::AddTorrent("DHT metadata lookup timed out".into()))?
        .map_err(|e| BtEngineError::AddTorrent(e.to_string()))?;

        match resp {
            AddTorrentResponse::ListOnly(meta) => {
                let bytes = meta.torrent_bytes.to_vec();
                parse_torrent_bytes(&bytes)
            }
            AddTorrentResponse::AlreadyManaged(_, _) => Err(BtEngineError::DuplicateTorrent),
            AddTorrentResponse::Added(_, _) => {
                Err(BtEngineError::AddTorrent("unexpected Added response on list_only".into()))
            }
        }
    }

    /// Start a new BT/Magnet task directly in its final output directory, or resume an existing handle.
    ///
    /// - When `allow_existing_disk` is `false` (brand-new task): resolves single/multi-file target
    ///   against disk + Path Reservation Map, rejecting single-file conflicts and auto-incrementing
    ///   multi-file folders.
    /// - When `allow_existing_disk` is `true` (remounting an already-owned task after app restart):
    ///   uses `base_or_exact_dir` directly with `overwrite: true` so `librqbit` verifies existing pieces.
    #[allow(clippy::too_many_arguments)]
    pub async fn start_or_resume(
        &self,
        task_id: &str,
        source: &str,
        base_or_exact_dir: PathBuf,
        only_files: Option<Vec<usize>>,
        allow_existing_disk: bool,
        paused: bool,
        initial_peers: Option<Vec<SocketAddr>>,
    ) -> Result<ResolvedBtTarget, BtEngineError> {
        let existing = self.handles.read().ok().and_then(|m| m.get(task_id).cloned());
        if let Some(handle) = existing {
            if !paused && let Err(e) = self.session.unpause(&handle).await {
                let msg = e.to_string();
                if !msg.to_ascii_lowercase().contains("already live") {
                    return Err(BtEngineError::Operation(msg));
                }
            }
            let out = self
                .output_dir(task_id)
                .unwrap_or_else(|| base_or_exact_dir.clone());
            let file_count = handle.with_metadata(|m| m.file_infos.len()).unwrap_or(0);
            let display_path = if file_count == 1 {
                handle
                    .with_metadata(|m| m.file_infos.first().map(|f| out.join(&f.relative_filename)))
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| out.clone())
            } else {
                out.clone()
            };
            return Ok(ResolvedBtTarget {
                output_folder: out,
                display_path,
                is_multi_file: file_count > 1,
            });
        }

        // Step 1: Parse local `.torrent` synchronously or probe magnet with `list_only: true` (no disk writes).
        let (preview, seen_peers) = if Path::new(source).is_file() {
            let bytes = std::fs::read(source).map_err(|e| BtEngineError::AddTorrent(e.to_string()))?;
            let preview = parse_torrent_bytes(&bytes)?;
            (preview, Vec::new())
        } else {
            if source.trim().to_ascii_lowercase().starts_with("magnet:?")
                && let Ok(summary) = parse_magnet_uri_summary(source.trim())
                && self.is_info_hash_owned_by_other(task_id, &summary.info_hash)
            {
                return Err(BtEngineError::DuplicateTorrent);
            }

            let probe_opts = AddTorrentOptions {
                list_only: true,
                initial_peers: initial_peers.clone(),
                ..Default::default()
            };
            let probe_resp = tokio::time::timeout(
                std::time::Duration::from_secs(60),
                self.session
                    .add_torrent(AddTorrent::from_url(source), Some(probe_opts)),
            )
            .await
            .map_err(|_| {
                BtEngineError::AddTorrent("Timed out resolving torrent/magnet metadata (60s); you can retry".to_string())
            })?
            .map_err(|e| BtEngineError::AddTorrent(e.to_string()))?;

            match probe_resp {
                AddTorrentResponse::ListOnly(meta) => {
                    let preview = parse_torrent_bytes(&meta.torrent_bytes)?;
                    (preview, meta.seen_peers)
                }
                AddTorrentResponse::AlreadyManaged(_, h) => {
                    if self.is_handle_owned_by_other(task_id, h.id()) {
                        return Err(BtEngineError::DuplicateTorrent);
                    }
                    return Err(BtEngineError::DuplicateTorrent);
                }
                AddTorrentResponse::Added(_, _) => {
                    return Err(BtEngineError::AddTorrent("unexpected Added response on list_only".into()));
                }
            }
        };

        if self.is_info_hash_owned_by_other(task_id, &preview.info_hash) {
            return Err(BtEngineError::DuplicateTorrent);
        }

        // Step 2: Resolve target path and reserve it BEFORE `session.add_torrent`.
        let resolved = if allow_existing_disk {
            let is_multi_file = preview.files.len() > 1;
            let display_path = if !is_multi_file {
                preview
                    .files
                    .first()
                    .map(|f| base_or_exact_dir.join(&f.path))
                    .unwrap_or_else(|| base_or_exact_dir.clone())
            } else {
                base_or_exact_dir.clone()
            };
            ResolvedBtTarget {
                output_folder: base_or_exact_dir,
                display_path,
                is_multi_file,
            }
        } else {
            self.resolve_target_path(
                task_id,
                &base_or_exact_dir,
                &preview.info_hash,
                &preview.name,
                &preview.files,
                &[],
            )?
        };

        self.reserve_path(task_id, &resolved.display_path);

        let mut merged_peers = seen_peers;
        if let Some(extra) = initial_peers {
            for addr in extra {
                if !merged_peers.contains(&addr) {
                    merged_peers.push(addr);
                }
            }
        }

        let raw_bytes = preview.raw_bytes;
        let final_opts = AddTorrentOptions {
            output_folder: Some(resolved.output_folder.to_string_lossy().into_owned()),
            overwrite: allow_existing_disk || resolved.is_multi_file,
            paused,
            only_files,
            initial_peers: if merged_peers.is_empty() {
                None
            } else {
                Some(merged_peers)
            },
            ..Default::default()
        };

        let add_res = self
            .session
            .add_torrent(AddTorrent::TorrentFileBytes(raw_bytes.clone().into()), Some(final_opts))
            .await;

        let handle = match add_res {
            Ok(AddTorrentResponse::Added(_, h)) => h,
            Ok(AddTorrentResponse::AlreadyManaged(_, h)) => {
                if self.is_handle_owned_by_other(task_id, h.id()) {
                    self.release_reserved_path(task_id);
                    return Err(BtEngineError::DuplicateTorrent);
                }
                h
            }
            Ok(AddTorrentResponse::ListOnly(_)) => {
                self.release_reserved_path(task_id);
                return Err(BtEngineError::AddTorrent("unexpected ListOnly response".into()));
            }
            Err(e) => {
                self.release_reserved_path(task_id);
                return Err(BtEngineError::AddTorrent(e.to_string()));
            }
        };

        if let Ok(mut map) = self.handles.write() {
            map.insert(task_id.to_string(), handle);
        }
        if let Ok(mut dirs) = self.output_dirs.write() {
            dirs.insert(task_id.to_string(), resolved.output_folder.clone());
        }
        if let Ok(mut tb) = self.torrent_bytes.write() {
            tb.insert(task_id.to_string(), raw_bytes);
        }

        Ok(resolved)
    }

    /// Append newly selected files `S_new` to an existing multi-file torrent task (`S_merged = S_old ∪ S_new`).
    ///
    /// - Rejects if the torrent is currently `Initializing`.
    /// - Rejects if `S_new` is empty or intersects `S_old`.
    /// - If the handle is live/paused in `Session`: calls `session.update_only_files(&handle, &S_merged)`
    ///   and `unpause` if `start_immediately` is true.
    /// - If the handle is absent (e.g. after app restart): remounts the torrent at `fallback_output_dir`
    ///   with `overwrite: true` and `only_files: Some(S_merged)`.
    #[allow(clippy::too_many_arguments)]
    pub async fn append_only_files(
        &self,
        task_id: &str,
        new_indices: &[usize],
        fallback_source: &str,
        fallback_output_dir: PathBuf,
        fallback_existing_selected: Option<&[usize]>,
        total_file_count: usize,
        start_immediately: bool,
        initial_peers: Option<Vec<SocketAddr>>,
    ) -> Result<Vec<usize>, BtEngineError> {
        if new_indices.is_empty() {
            return Err(BtEngineError::InvalidSelection(
                "At least one unselected file must be selected".into(),
            ));
        }
        let s_new: HashSet<usize> = new_indices.iter().copied().collect();

        let existing = self.handles.read().ok().and_then(|m| m.get(task_id).cloned());
        if let Some(handle) = existing {
            let stats = handle.stats();
            if matches!(stats.state, TorrentStatsState::Initializing { .. }) {
                return Err(BtEngineError::InitializingTorrent);
            }
            let file_count = handle
                .with_metadata(|m| m.file_infos.len())
                .unwrap_or(total_file_count);
            let s_old: HashSet<usize> = match handle.only_files() {
                Some(v) => v.into_iter().collect(),
                None => (0..file_count).collect(),
            };
            if s_new.iter().any(|idx| s_old.contains(idx)) {
                return Err(BtEngineError::InvalidSelection(
                    "Selection contains already downloaded or downloading files".into(),
                ));
            }
            let mut s_merged: HashSet<usize> = s_old;
            s_merged.extend(s_new);

            self.session
                .update_only_files(&handle, &s_merged)
                .await
                .map_err(|e| BtEngineError::Operation(e.to_string()))?;

            if start_immediately && let Err(e) = self.session.unpause(&handle).await {
                let msg = e.to_string();
                if !msg.to_ascii_lowercase().contains("already live") {
                    return Err(BtEngineError::Operation(msg));
                }
            }

            let mut sorted: Vec<usize> = s_merged.into_iter().collect();
            sorted.sort_unstable();
            return Ok(sorted);
        }

        // Handle not in Session (e.g., after app restart): compute union from persisted state & remount.
        let s_old: HashSet<usize> = match fallback_existing_selected {
            Some(v) => v.iter().copied().collect(),
            None => (0..total_file_count).collect(),
        };
        if s_new.iter().any(|idx| s_old.contains(idx)) {
            return Err(BtEngineError::InvalidSelection(
                "Selection contains already downloaded or downloading files".into(),
            ));
        }
        let mut s_merged: HashSet<usize> = s_old;
        s_merged.extend(s_new);
        let mut sorted: Vec<usize> = s_merged.into_iter().collect();
        sorted.sort_unstable();

        self.start_or_resume(
            task_id,
            fallback_source,
            fallback_output_dir,
            Some(sorted.clone()),
            true,
            !start_immediately,
            initial_peers,
        )
        .await?;

        Ok(sorted)
    }

    pub async fn pause(&self, task_id: &str) -> Result<(), BtEngineError> {
        let handle = self.handles.read().ok().and_then(|m| m.get(task_id).cloned());
        if let Some(h) = handle {
            self.session
                .pause(&h)
                .await
                .map_err(|e| BtEngineError::Operation(e.to_string()))?;
        }
        Ok(())
    }

    pub async fn set_seeding(&self, task_id: &str, seeding: bool) -> Result<(), BtEngineError> {
        let handle = self.handles.read().ok().and_then(|m| m.get(task_id).cloned());
        if let Some(h) = handle {
            if seeding {
                if let Err(e) = self.session.unpause(&h).await {
                    let msg = e.to_string();
                    if !msg.to_ascii_lowercase().contains("already live") {
                        return Err(BtEngineError::Operation(msg));
                    }
                }
            } else if let Err(e) = self.session.pause(&h).await {
                let msg = e.to_string();
                if !msg.to_ascii_lowercase().contains("already paused") {
                    return Err(BtEngineError::Operation(msg));
                }
            }
        }
        Ok(())
    }

    /// Strict deletion order for Windows handle release:
    /// 1. `await session.delete(id, delete_files)` to unload torrent & close file handles.
    /// 2. Retry removing the now-empty dedicated output folder if `delete_files` is true.
    /// 3. Remove from `handles`, `output_dirs`, `torrent_bytes`, and `reserved_paths`.
    pub async fn remove(&self, task_id: &str, delete_files: bool) -> Result<(), BtEngineError> {
        let handle = self.handles.write().ok().and_then(|mut m| m.remove(task_id));
        let out_dir = self.output_dirs.write().ok().and_then(|mut m| m.remove(task_id));
        if let Ok(mut tb) = self.torrent_bytes.write() {
            tb.remove(task_id);
        }

        if let Some(h) = handle {
            let _ = self.session.delete(h.id().into(), delete_files).await;
        }

        if delete_files
            && let Some(dir) = out_dir
            && normalize_path_key(&dir) != normalize_path_key(&self.default_output_dir)
            && dir.is_dir()
        {
            remove_empty_dir_with_retry(&dir).await;
        }

        self.release_reserved_path(task_id);
        Ok(())
    }

    /// Take a live telemetry + piece bitmap + peer list snapshot for `task_id`.
    pub fn snapshot_task(&self, task_id: &str) -> Option<BtTaskSnapshot> {
        let handle = self.handles.read().ok()?.get(task_id)?.clone();
        let stats = handle.stats();

        let (down_speed_mbps, up_speed_mbps, live_peers) = match &stats.live {
            Some(live) => (
                live.download_speed.mbps,
                live.upload_speed.mbps,
                live.snapshot.peer_stats.live,
            ),
            None => (0.0, 0.0, 0),
        };

        let share_ratio = if stats.total_bytes > 0 {
            stats.uploaded_bytes as f64 / stats.total_bytes as f64
        } else {
            0.0
        };

        // Extract real Piece bitmap & piece size via librqbit Api + metadata
        let (total_pieces, piece_size_label, buckets) = match self.api.api_dump_haves(handle.id().into()) {
            Ok((bf, total)) if total > 0 => {
                let piece_len = if stats.total_bytes > 0 {
                    stats.total_bytes.div_ceil(u64::from(total))
                } else {
                    0
                };
                let label = if piece_len > 0 {
                    format!("{}/Piece", format_size_bytes(piece_len))
                } else {
                    format!("{total} Pieces")
                };
                let is_downloading = !stats.finished && down_speed_mbps > 0.0;
                let mapped = map_pieces_to_buckets(total as usize, is_downloading, |idx| {
                    bf.get(idx).map(|b| *b).unwrap_or(false)
                });
                (total, label, mapped)
            }
            _ => (0, "获取元数据中...".to_string(), vec![BucketState::Pending; 8]),
        };

        // Extract real multi-file list & per-file progress
        let only_files = handle.only_files();
        let files: Vec<FileEntry> = handle
            .with_metadata(|meta| {
                meta.file_infos
                    .iter()
                    .enumerate()
                    .map(|(i, fi)| {
                        let done_bytes = stats.file_progress.get(i).copied().unwrap_or(0);
                        let pct = if fi.len > 0 {
                            ((done_bytes as f64 / fi.len as f64) * 100.0).clamp(0.0, 100.0)
                        } else {
                            100.0
                        };
                        let checked = only_files.as_ref().is_none_or(|set| set.contains(&i));
                        FileEntry {
                            name: fi.relative_filename.to_string_lossy().into_owned(),
                            size_mb: fi.len as f64 / (1024.0 * 1024.0),
                            progress: pct,
                            checked,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        // Extract real live Peer list via librqbit Api
        let connections: Vec<ConnectionInfo> = self
            .api
            .api_peer_stats(handle.id().into(), Default::default())
            .map(|snap| {
                let mut rows: Vec<(u64, ConnectionInfo)> = snap
                    .peers
                    .into_iter()
                    .filter(|(_, ps)| ps.state == "live")
                    .enumerate()
                    .map(|(idx, (addr, ps))| {
                        let proto = ps
                            .conn_kind
                            .map(|k| format!("{k:?}").to_ascii_uppercase())
                            .unwrap_or_else(|| "TCP".to_string());
                        let client = ps.client_name.unwrap_or_else(|| "BitTorrent Peer".to_string());
                        let xfer = if stats.finished {
                            format!("↑ {}", format_size_bytes(ps.counters.uploaded_bytes))
                        } else {
                            format!("↓ {}", format_size_bytes(ps.counters.fetched_bytes))
                        };
                        let state = if stats.finished {
                            "做种上传中".to_string()
                        } else {
                            ps.state.to_string()
                        };
                        let sort_key = ps.counters.fetched_bytes + ps.counters.uploaded_bytes;
                        (
                            sort_key,
                            ConnectionInfo {
                                id: format!("Peer #{}", idx + 1),
                                addr,
                                proto,
                                speed: xfer,
                                range_or_client: client,
                                state,
                            },
                        )
                    })
                    .collect();
                rows.sort_by_key(|a| std::cmp::Reverse(a.0));
                rows.into_iter().take(32).map(|(_, c)| c).collect()
            })
            .unwrap_or_default();

        let output_dir = self
            .output_dirs
            .read()
            .ok()
            .and_then(|m| m.get(task_id).map(|p| p.to_string_lossy().into_owned()));

        let is_initializing = matches!(stats.state, TorrentStatsState::Initializing { .. });
        let downloaded_bytes = if is_initializing { 0 } else { stats.progress_bytes };

        Some(BtTaskSnapshot {
            info_hash: handle.info_hash().as_string(),
            name: handle.name(),
            output_dir,
            total_bytes: stats.total_bytes,
            downloaded_bytes,
            uploaded_bytes: stats.uploaded_bytes,
            down_speed_mbps,
            up_speed_mbps,
            share_ratio,
            finished: stats.finished,
            is_initializing,
            live_peers,
            total_pieces,
            piece_size_label,
            buckets,
            files,
            connections,
            error: stats.error,
        })
    }
}

/// Remove a directory only if it is empty, retrying briefly on Windows `PermissionDenied`.
pub async fn remove_empty_dir_with_retry(dir: &Path) {
    let delays = [50u64, 120, 250, 500];
    for (attempt, delay_ms) in delays.iter().enumerate() {
        match tokio::fs::remove_dir(dir).await {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && attempt + 1 < delays.len() => {
                tokio::time::sleep(std::time::Duration::from_millis(*delay_ms)).await;
            }
            Err(_) => return,
        }
    }
}
