pub mod bitmap;

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, Api, Magnet, ManagedTorrent, Session, SessionOptions,
    TorrentStatsState, torrent_from_bytes,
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

/// Synchronously parse `.torrent` bencode bytes for instant modal preview and validation.
pub fn parse_torrent_bytes(bytes: &[u8]) -> Result<TorrentPreview, BtEngineError> {
    let meta =
        torrent_from_bytes(bytes).map_err(|e| BtEngineError::AddTorrent(format!("Invalid .torrent file: {e}")))?;
    let info_hash = meta.info_hash.as_string();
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
        is_private: false,
        files,
        raw_bytes: bytes.to_vec(),
    })
}

/// Synchronously parse a Magnet URI for instant 0ms preview before DHT metadata arrives.
pub fn parse_magnet_uri_summary(uri: &str) -> Result<MagnetUriSummary, BtEngineError> {
    let magnet = Magnet::parse(uri).map_err(|e| BtEngineError::AddTorrent(e.to_string()))?;
    let info_hash = magnet
        .as_id20()
        .map(|id| id.as_string())
        .or_else(|| magnet.as_id32().map(|id| id.as_string()))
        .unwrap_or_default();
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
        let _ = std::fs::create_dir_all(&default_output_dir);
        let opts = SessionOptions {
            persistence: None,
            ratelimits: LimitsConfig {
                download_bps: bps_to_nonzero(down_bps),
                upload_bps: bps_to_nonzero(up_bps),
            },
            ..Default::default()
        };
        let session = Session::new_with_opts(default_output_dir, opts)
            .await
            .map_err(|e| BtEngineError::SessionInit(e.to_string()))?;
        let api = Api::new(Arc::clone(&session), None);

        Ok(Self {
            session,
            api,
            handles: RwLock::new(HashMap::new()),
            output_dirs: RwLock::new(HashMap::new()),
            torrent_bytes: RwLock::new(HashMap::new()),
        })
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

    fn is_handle_owned_by_other(&self, task_id: &str, torrent_id: usize) -> bool {
        self.handles
            .read()
            .map(|m| m.iter().any(|(tid, h)| tid != task_id && h.id() == torrent_id))
            .unwrap_or(false)
    }

    fn is_info_hash_owned_by_other(&self, task_id: &str, info_hash: &str) -> bool {
        let target = info_hash.trim();
        if target.is_empty() {
            return false;
        }
        self.handles
            .read()
            .map(|m| {
                m.iter()
                    .any(|(tid, h)| tid != task_id && h.info_hash().as_string().eq_ignore_ascii_case(target))
            })
            .unwrap_or(false)
    }

    /// Probe a magnet link via DHT/trackers (`list_only`) to fetch full metadata & file list.
    pub async fn probe_magnet_metadata(
        &self,
        magnet_uri: &str,
        timeout: std::time::Duration,
    ) -> Result<TorrentPreview, BtEngineError> {
        if let Ok(summary) = parse_magnet_uri_summary(magnet_uri)
            && !summary.info_hash.is_empty()
            && self.is_info_hash_owned_by_other("", &summary.info_hash)
        {
            return Err(BtEngineError::DuplicateTorrent);
        }

        let probe_opts = AddTorrentOptions {
            list_only: true,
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
            AddTorrentResponse::AlreadyManaged(_, h) | AddTorrentResponse::Added(_, h) => {
                let files = h
                    .with_metadata(|m| {
                        m.file_infos
                            .iter()
                            .enumerate()
                            .map(|(index, fi)| TorrentPreviewFile {
                                index,
                                path: fi.relative_filename.to_string_lossy().into_owned(),
                                len: fi.len,
                                selected: true,
                            })
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let total_bytes = files.iter().map(|f| f.len).sum();
                Ok(TorrentPreview {
                    info_hash: h.info_hash().as_string(),
                    name: h.name().unwrap_or_else(|| "Magnet".to_string()),
                    total_bytes,
                    piece_length: 0,
                    tracker_count: 0,
                    is_private: false,
                    files,
                    raw_bytes: Vec::new(),
                })
            }
        }
    }

    /// Start a new BT/Magnet task or resume an existing paused handle.
    pub async fn start_or_resume(
        &self,
        task_id: &str,
        source: &str,
        output_dir: PathBuf,
        only_files: Option<Vec<usize>>,
    ) -> Result<(), BtEngineError> {
        let existing = self.handles.read().ok().and_then(|m| m.get(task_id).cloned());
        if let Some(handle) = existing {
            if let Err(e) = self.session.unpause(&handle).await {
                let msg = e.to_string();
                if !msg.to_ascii_lowercase().contains("already live") {
                    return Err(BtEngineError::Operation(msg));
                }
            }
            return Ok(());
        }

        // Check info_hash BEFORE calling session.add_torrent(list_only) so we never poke
        // an already-managed torrent inside librqbit's Session (avoids broken "None" state).
        if Path::new(source).is_file() {
            if let Ok(bytes) = std::fs::read(source)
                && let Ok(preview) = parse_torrent_bytes(&bytes)
                && self.is_info_hash_owned_by_other(task_id, &preview.info_hash)
            {
                return Err(BtEngineError::DuplicateTorrent);
            }
        } else if source.trim().to_ascii_lowercase().starts_with("magnet:?")
            && let Ok(summary) = parse_magnet_uri_summary(source.trim())
            && self.is_info_hash_owned_by_other(task_id, &summary.info_hash)
        {
            return Err(BtEngineError::DuplicateTorrent);
        }

        let _ = std::fs::create_dir_all(&output_dir);
        let probe_add = if Path::new(source).is_file() {
            AddTorrent::from_local_filename(source).map_err(|e| BtEngineError::AddTorrent(e.to_string()))?
        } else {
            AddTorrent::from_url(source)
        };

        let probe_opts = AddTorrentOptions {
            list_only: true,
            output_folder: Some(output_dir.to_string_lossy().into_owned()),
            ..Default::default()
        };

        let probe_resp = tokio::time::timeout(
            std::time::Duration::from_secs(60),
            self.session.add_torrent(probe_add, Some(probe_opts)),
        )
        .await
        .map_err(|_| {
            BtEngineError::AddTorrent("Timed out resolving torrent/magnet metadata (60s); you can retry".to_string())
        })?
        .map_err(|e| BtEngineError::AddTorrent(e.to_string()))?;

        let (resolved_dir, handle, cached_bytes) = match probe_resp {
            AddTorrentResponse::AlreadyManaged(_, h) => {
                if self.is_handle_owned_by_other(task_id, h.id()) {
                    return Err(BtEngineError::DuplicateTorrent);
                }
                if let Some(indices) = only_files {
                    let set: HashSet<usize> = indices.into_iter().collect();
                    let _ = self.session.update_only_files(&h, &set).await;
                }
                (output_dir.clone(), h, None)
            }
            AddTorrentResponse::Added(_, h) => (output_dir.clone(), h, None),
            AddTorrentResponse::ListOnly(meta) => {
                let resolved_dir = resolve_bt_output_dir(&output_dir, &meta.info);
                let _ = std::fs::create_dir_all(&resolved_dir);
                let raw_bytes = meta.torrent_bytes.to_vec();
                let final_opts = AddTorrentOptions {
                    output_folder: Some(resolved_dir.to_string_lossy().into_owned()),
                    overwrite: true,
                    only_files: only_files.clone(),
                    initial_peers: if meta.seen_peers.is_empty() {
                        None
                    } else {
                        Some(meta.seen_peers)
                    },
                    ..Default::default()
                };
                let resp = self
                    .session
                    .add_torrent(AddTorrent::TorrentFileBytes(meta.torrent_bytes), Some(final_opts))
                    .await
                    .map_err(|e| BtEngineError::AddTorrent(e.to_string()))?;
                let h = match resp {
                    AddTorrentResponse::Added(_, h) => h,
                    AddTorrentResponse::AlreadyManaged(_, h) => {
                        if self.is_handle_owned_by_other(task_id, h.id()) {
                            return Err(BtEngineError::DuplicateTorrent);
                        }
                        if let Some(indices) = only_files {
                            let set: HashSet<usize> = indices.into_iter().collect();
                            let _ = self.session.update_only_files(&h, &set).await;
                        }
                        h
                    }
                    AddTorrentResponse::ListOnly(_) => {
                        return Err(BtEngineError::AddTorrent("unexpected ListOnly response".into()));
                    }
                };
                (resolved_dir, h, Some(raw_bytes))
            }
        };

        if let Ok(mut map) = self.handles.write() {
            map.insert(task_id.to_string(), handle);
        }
        if let Ok(mut dirs) = self.output_dirs.write() {
            dirs.insert(task_id.to_string(), resolved_dir);
        }
        if let Some(bytes) = cached_bytes
            && let Ok(mut tb) = self.torrent_bytes.write()
        {
            tb.insert(task_id.to_string(), bytes);
        }
        Ok(())
    }

    /// Remount a completed torrent at its final destination directory to continue seeding.
    pub async fn remount_for_seeding(
        &self,
        task_id: &str,
        torrent_bytes: Option<Vec<u8>>,
        source_fallback: &str,
        final_output_dir: PathBuf,
    ) -> Result<(), BtEngineError> {
        let _ = std::fs::create_dir_all(&final_output_dir);
        let add_torrent = if let Some(bytes) = torrent_bytes.clone() {
            AddTorrent::TorrentFileBytes(bytes.into())
        } else if Path::new(source_fallback).is_file() {
            AddTorrent::from_local_filename(source_fallback).map_err(|e| BtEngineError::AddTorrent(e.to_string()))?
        } else {
            AddTorrent::from_url(source_fallback)
        };

        let opts = AddTorrentOptions {
            output_folder: Some(final_output_dir.to_string_lossy().into_owned()),
            overwrite: true,
            paused: false,
            ..Default::default()
        };

        let resp = self
            .session
            .add_torrent(add_torrent, Some(opts))
            .await
            .map_err(|e| BtEngineError::AddTorrent(e.to_string()))?;

        let handle = match resp {
            AddTorrentResponse::Added(_, h) | AddTorrentResponse::AlreadyManaged(_, h) => h,
            AddTorrentResponse::ListOnly(_) => {
                return Err(BtEngineError::AddTorrent(
                    "unexpected ListOnly response on remount".into(),
                ));
            }
        };

        if let Ok(mut map) = self.handles.write() {
            map.insert(task_id.to_string(), handle);
        }
        if let Ok(mut dirs) = self.output_dirs.write() {
            dirs.insert(task_id.to_string(), final_output_dir);
        }
        if let Some(bytes) = torrent_bytes
            && let Ok(mut tb) = self.torrent_bytes.write()
        {
            tb.insert(task_id.to_string(), bytes);
        }
        Ok(())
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
                self.session
                    .unpause(&h)
                    .await
                    .map_err(|e| BtEngineError::Operation(e.to_string()))?;
            } else {
                self.session
                    .pause(&h)
                    .await
                    .map_err(|e| BtEngineError::Operation(e.to_string()))?;
            }
        }
        Ok(())
    }

    pub async fn remove(&self, task_id: &str, delete_files: bool) -> Result<(), BtEngineError> {
        let handle = self.handles.write().ok().and_then(|mut m| m.remove(task_id));
        if let Ok(mut dirs) = self.output_dirs.write() {
            dirs.remove(task_id);
        }
        if let Ok(mut tb) = self.torrent_bytes.write() {
            tb.remove(task_id);
        }
        if let Some(h) = handle {
            let _ = self.session.delete(h.id().into(), delete_files).await;
        }
        Ok(())
    }

    pub async fn update_only_files(&self, task_id: &str, selected_indices: Vec<usize>) -> Result<(), BtEngineError> {
        let handle = self.handles.read().ok().and_then(|m| m.get(task_id).cloned());
        if let Some(h) = handle {
            let set: HashSet<usize> = selected_indices.into_iter().collect();
            self.session
                .update_only_files(&h, &set)
                .await
                .map_err(|e| BtEngineError::Operation(e.to_string()))?;
        }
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

        let downloaded_bytes = match stats.state {
            TorrentStatsState::Initializing { .. } => 0,
            _ => stats.progress_bytes,
        };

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

fn resolve_bt_output_dir<B: AsRef<[u8]>>(base_dir: &Path, info: &librqbit::ValidatedTorrentMetaV1Info<B>) -> PathBuf {
    let mut file_count = 0usize;
    let mut common_top: Option<String> = None;
    let mut all_share_top = true;

    for fd in info.iter_file_details() {
        file_count += 1;
        let parts: Vec<String> = fd.filename.iter_components().map(|c| c.into_owned()).collect();
        if parts.len() < 2 {
            all_share_top = false;
            continue;
        }
        let top = &parts[0];
        match &common_top {
            None => common_top = Some(top.clone()),
            Some(prev) if prev == top => {}
            Some(_) => all_share_top = false,
        }
    }

    if file_count > 1 && !all_share_top {
        let raw_name = info
            .name()
            .map(|n| n.into_owned())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "torrent".to_string());
        let folder = sanitize_folder_name(&raw_name);
        if !folder.is_empty() {
            return base_dir.join(folder);
        }
    }
    base_dir.to_path_buf()
}

fn sanitize_folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    cleaned.trim().trim_end_matches('.').to_string()
}
