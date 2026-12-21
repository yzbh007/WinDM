use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use suppaftp::tokio::{AsyncRustlsConnector, AsyncRustlsFtpStream};
use suppaftp::types::FileType;
use thiserror::Error;
use tokio::io::AsyncReadExt;
use tokio::sync::watch;
use url::Url;
use windm_core::{BucketState, ConnectionInfo, PreallocMode, RateLimiter, SegmentState, format_speed_mbps};
use windm_storage::CoalescedFileWriter;

#[derive(Debug, Error)]
pub enum FtpEngineError {
    #[error("Invalid FTP URL: {0}")]
    InvalidUrl(String),
    #[error("FTP protocol error: {0}")]
    Ftp(String),
    #[error("Disk I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Task paused")]
    Paused,
    #[error("Task cancelled")]
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct FtpDownloadRequest {
    pub task_id: String,
    pub url: String,
    pub final_path: PathBuf,
    pub part_path: PathBuf,
    pub prealloc: PreallocMode,
    pub write_cache_mb: u32,
    pub use_auth: bool,
    pub auth_user: String,
    pub auth_pass: String,
    pub resume_offset: u64,
    pub threads: u8,
    pub existing_segments: Vec<SegmentState>,
}

#[derive(Debug, Clone)]
pub struct FtpProgressUpdate {
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub down_speed_mbps: f64,
    pub negotiated_proto: String,
    pub buckets: Vec<BucketState>,
    pub segments: Vec<SegmentState>,
    pub connections: Vec<ConnectionInfo>,
}

#[derive(Debug, Clone)]
pub struct FtpProbeInfo {
    pub total_bytes: Option<u64>,
    pub server_ip: Option<std::net::IpAddr>,
    pub latency_ms: u64,
}

#[derive(Debug, Clone)]
pub struct FtpDownloadOutcome {
    pub total_bytes: u64,
    pub negotiated_proto: String,
}

#[allow(deprecated)]
fn ftp_tls_config() -> Arc<rustls::ClientConfig> {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("valid TLS versions")
        .with_root_certificates(root_store)
        .with_no_client_auth();
    Arc::new(cfg)
}

struct ConnectedFtp {
    stream: AsyncRustlsFtpStream,
    addr: String,
    is_ftps: bool,
    remote_path: String,
    negotiated_proto: String,
    server_ip: Option<std::net::IpAddr>,
    latency_ms: u64,
}

async fn connect_and_login_ftp(
    url: &str,
    use_auth: bool,
    auth_user: &str,
    auth_pass: &str,
) -> Result<ConnectedFtp, FtpEngineError> {
    let parsed = Url::parse(url).map_err(|e| FtpEngineError::InvalidUrl(e.to_string()))?;
    let is_ftps = parsed.scheme().eq_ignore_ascii_case("ftps");
    let host = parsed
        .host_str()
        .ok_or_else(|| FtpEngineError::InvalidUrl("Missing host".into()))?
        .to_string();
    let port = parsed.port().unwrap_or(21);
    let raw_path = parsed.path().split(';').next().unwrap_or(parsed.path());
    let remote_path = windm_core::percent_decode_path(raw_path);
    if remote_path.is_empty() || remote_path == "/" {
        return Err(FtpEngineError::InvalidUrl("FTP path does not specify a file".into()));
    }

    let addr = format!("{host}:{port}");
    let start = Instant::now();
    let mut ftp = tokio::time::timeout(Duration::from_secs(15), AsyncRustlsFtpStream::connect(&addr))
        .await
        .map_err(|_| FtpEngineError::Ftp(format!("Connection timed out ({addr})")))?
        .map_err(|e| FtpEngineError::Ftp(format!("Connection failed ({addr}): {e}")))?;
    let latency_ms = start.elapsed().as_millis().max(1) as u64;
    let server_ip = ftp.get_ref().await.peer_addr().ok().map(|a| a.ip());

    let negotiated_proto = if is_ftps {
        let connector = AsyncRustlsConnector::from(suppaftp::tokio_rustls::TlsConnector::from(ftp_tls_config()));
        ftp = ftp
            .into_secure(connector, &host)
            .await
            .map_err(|e| FtpEngineError::Ftp(format!("FTPS TLS handshake failed: {e}")))?;
        "FTPS (TLS · suppaftp)".to_string()
    } else {
        "FTP (suppaftp)".to_string()
    };

    let (user, pass) = if use_auth && !auth_user.is_empty() {
        (auth_user, auth_pass)
    } else if !parsed.username().is_empty() {
        (parsed.username(), parsed.password().unwrap_or(""))
    } else {
        ("anonymous", "windm@local")
    };

    ftp.login(user, pass)
        .await
        .map_err(|e| FtpEngineError::Ftp(format!("Login failed: {e}")))?;

    ftp.transfer_type(FileType::Binary)
        .await
        .map_err(|e| FtpEngineError::Ftp(format!("Failed to set binary mode: {e}")))?;

    Ok(ConnectedFtp {
        stream: ftp,
        addr,
        is_ftps,
        remote_path,
        negotiated_proto,
        server_ip,
        latency_ms,
    })
}

/// Probe an FTP/FTPS URL for remote file size (`SIZE`), server IP, and connect latency.
pub async fn probe_ftp_url(
    url: &str,
    use_auth: bool,
    auth_user: &str,
    auth_pass: &str,
) -> Result<FtpProbeInfo, String> {
    let fut = async {
        let ConnectedFtp {
            mut stream,
            remote_path,
            server_ip,
            latency_ms,
            ..
        } = connect_and_login_ftp(url, use_auth, auth_user, auth_pass)
            .await
            .map_err(|e| e.to_string())?;

        let total_bytes = match stream.size(&remote_path).await {
            Ok(sz) if sz > 0 => Some(sz as u64),
            _ => None,
        };
        let _ = stream.quit().await;

        Ok::<FtpProbeInfo, String>(FtpProbeInfo {
            total_bytes,
            server_ip,
            latency_ms,
        })
    };

    tokio::time::timeout(Duration::from_secs(8), fut)
        .await
        .map_err(|_| "Connection timed out".to_string())?
}

/// Execute a real FTP/FTPS download via `suppaftp` (multi-connection segmented `REST` when
/// supported, with automatic fallback to fewer connections or single-stream on server limits).
pub async fn download_ftp_task<F>(
    req: FtpDownloadRequest,
    rate_limiter: Arc<RateLimiter>,
    cancel_rx: watch::Receiver<bool>,
    pause_rx: watch::Receiver<bool>,
    on_progress: F,
) -> Result<FtpDownloadOutcome, FtpEngineError>
where
    F: Fn(FtpProgressUpdate) + Send + Sync + 'static,
{
    let ConnectedFtp {
        stream: mut ftp,
        addr,
        is_ftps,
        remote_path,
        negotiated_proto,
        ..
    } = connect_and_login_ftp(&req.url, req.use_auth, &req.auth_user, &req.auth_pass).await?;

    let total_bytes = ftp.size(&remote_path).await.unwrap_or(0) as u64;
    let supports_rest = total_bytes > 0 && ftp.resume_transfer(0).await.is_ok();

    if supports_rest && total_bytes >= 1024 * 1024 && req.threads > 1 {
        return download_ftp_segmented(
            req,
            ftp,
            addr,
            is_ftps,
            remote_path,
            negotiated_proto,
            total_bytes,
            rate_limiter,
            cancel_rx,
            pause_rx,
            on_progress,
        )
        .await;
    }

    let mut offset = if req.resume_offset > 0 && req.part_path.exists() && supports_rest {
        if ftp.resume_transfer(req.resume_offset as usize).await.is_ok() {
            req.resume_offset
        } else {
            0
        }
    } else {
        0
    };

    let writer = CoalescedFileWriter::open(
        &req.part_path,
        if total_bytes > 0 { Some(total_bytes) } else { None },
        req.prealloc,
        req.write_cache_mb,
    )?;
    if offset > 0 {
        writer.mark_durable(0, offset);
    }

    let mut data_stream = ftp
        .retr_as_stream(&remote_path)
        .await
        .map_err(|e| FtpEngineError::Ftp(format!("RETR failed ({remote_path}): {e}")))?;

    let mut buf = vec![0u8; 64 * 1024];
    let mut win_bytes = 0u64;
    let mut win_start = Instant::now();

    loop {
        if *cancel_rx.borrow() {
            let _ = writer.flush().await;
            let _ = ftp.quit().await;
            return Err(FtpEngineError::Cancelled);
        }
        if *pause_rx.borrow() {
            let _ = writer.flush().await;
            let _ = writer.sync_data().await;
            let dur = writer.durable_prefix_len(0, if total_bytes > 0 { total_bytes - 1 } else { u64::MAX });
            let segs = if total_bytes > 0 {
                vec![SegmentState {
                    id: 0,
                    start: 0,
                    end: total_bytes - 1,
                    downloaded: dur.min(total_bytes),
                    done: dur >= total_bytes,
                }]
            } else {
                Vec::new()
            };
            on_progress(FtpProgressUpdate {
                total_bytes,
                downloaded_bytes: offset,
                down_speed_mbps: 0.0,
                negotiated_proto: negotiated_proto.clone(),
                buckets: Vec::new(),
                segments: segs,
                connections: Vec::new(),
            });
            let _ = ftp.quit().await;
            return Err(FtpEngineError::Paused);
        }

        let n = tokio::time::timeout(Duration::from_secs(30), data_stream.read(&mut buf))
            .await
            .map_err(|_| FtpEngineError::Ftp("Data stream read timed out (30s)".to_string()))?
            .map_err(|e| FtpEngineError::Ftp(format!("Data stream read error: {e}")))?;
        if n == 0 {
            break;
        }

        let wait = rate_limiter.reserve(n);
        if !wait.is_zero() {
            let mut c_rx = cancel_rx.clone();
            let mut p_rx = pause_rx.clone();
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = c_rx.changed() => continue,
                _ = p_rx.changed() => continue,
            }
        }

        let chunk = Bytes::copy_from_slice(&buf[..n]);
        writer.write_at(offset, chunk).await?;
        offset += n as u64;
        win_bytes += n as u64;

        let dt = win_start.elapsed().as_secs_f64();
        if dt >= 0.25 {
            let _ = writer.flush_if_stale(Duration::from_secs(5)).await;
            let _ = writer.sync_if_stale(Duration::from_secs(30)).await;
            let speed_mbps = (win_bytes as f64 / dt) / (1024.0 * 1024.0);
            win_bytes = 0;
            win_start = Instant::now();

            let pct = if total_bytes > 0 {
                (offset as f64 / total_bytes as f64).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let slots = 8usize;
            let done_slots = (slots as f64 * pct).floor() as usize;
            let mut buckets = vec![BucketState::Pending; slots];
            for (i, b) in buckets.iter_mut().enumerate() {
                if i < done_slots {
                    *b = BucketState::Done;
                } else if i == done_slots {
                    *b = BucketState::Writing;
                }
            }

            let dur = writer.durable_prefix_len(0, if total_bytes > 0 { total_bytes - 1 } else { u64::MAX });
            let segs = if total_bytes > 0 {
                vec![SegmentState {
                    id: 0,
                    start: 0,
                    end: total_bytes - 1,
                    downloaded: dur.min(total_bytes),
                    done: false,
                }]
            } else {
                Vec::new()
            };

            on_progress(FtpProgressUpdate {
                total_bytes,
                downloaded_bytes: offset,
                down_speed_mbps: speed_mbps,
                negotiated_proto: negotiated_proto.clone(),
                buckets,
                segments: segs,
                connections: vec![ConnectionInfo {
                    id: "FTP #01".to_string(),
                    addr: addr.clone(),
                    proto: if is_ftps { "FTPS".into() } else { "FTP".into() },
                    speed: format_speed_mbps(speed_mbps),
                    range_or_client: format!("REST 0x{offset:X}"),
                    state: "Active".to_string(),
                }],
            });
        }
    }

    // L-07: Verify completeness and server completion reply (226) before finalizing
    if total_bytes > 0 && offset != total_bytes {
        let _ = writer.flush().await;
        let _ = tokio::time::timeout(Duration::from_secs(2), ftp.quit()).await;
        return Err(FtpEngineError::Ftp(format!(
            "FTP transfer incomplete: received {offset} / {total_bytes} bytes"
        )));
    }
    match tokio::time::timeout(Duration::from_secs(5), data_stream.finish()).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            let _ = writer.flush().await;
            let _ = tokio::time::timeout(Duration::from_secs(2), ftp.quit()).await;
            return Err(FtpEngineError::Ftp(format!("FTP transfer finalization failed: {e}")));
        }
        Err(_) => {
            let _ = writer.flush().await;
            let _ = tokio::time::timeout(Duration::from_secs(2), ftp.quit()).await;
            return Err(FtpEngineError::Ftp(
                "Timed out waiting for FTP completion reply".to_string(),
            ));
        }
    }
    let _ = tokio::time::timeout(Duration::from_secs(2), ftp.quit()).await;

    let final_total = if total_bytes > 0 { total_bytes } else { offset };
    let final_segs = if final_total > 0 {
        vec![SegmentState {
            id: 0,
            start: 0,
            end: final_total - 1,
            downloaded: final_total,
            done: true,
        }]
    } else {
        Vec::new()
    };
    on_progress(FtpProgressUpdate {
        total_bytes: final_total,
        downloaded_bytes: offset,
        down_speed_mbps: 0.0,
        negotiated_proto: negotiated_proto.clone(),
        buckets: vec![BucketState::Done; 8],
        segments: final_segs,
        connections: Vec::new(),
    });

    writer.finalize(&req.final_path).await?;

    Ok(FtpDownloadOutcome {
        total_bytes: final_total,
        negotiated_proto,
    })
}

struct FtpSharedState {
    segments: Vec<SegmentState>,
    assigned: HashSet<usize>,
    connections: HashMap<usize, ConnectionInfo>,
    worker_speeds: HashMap<usize, f64>,
    last_error: Option<FtpEngineError>,
}

fn build_initial_segments(
    total_bytes: u64,
    threads: u8,
    existing: &[SegmentState],
    part_exists: bool,
) -> Vec<SegmentState> {
    if part_exists
        && !existing.is_empty()
        && existing.last().is_some_and(|s| s.end == total_bytes - 1)
        && existing
            .iter()
            .all(|s| s.start <= s.end && s.downloaded <= (s.end - s.start + 1))
    {
        return existing.to_vec();
    }

    let n = (threads.clamp(1, 32) as u64).min(total_bytes.max(1));
    let chunk = total_bytes / n;
    let mut out = Vec::with_capacity(n as usize);
    let mut start = 0u64;
    for i in 0..n {
        let end = if i == n - 1 { total_bytes - 1 } else { start + chunk - 1 };
        out.push(SegmentState {
            id: i as usize,
            start,
            end,
            downloaded: 0,
            done: false,
        });
        start = end + 1;
    }
    out
}

fn claim_next_segment(state: &mut FtpSharedState) -> Option<usize> {
    // 1. Pick an unassigned unfinished segment
    if let Some((idx, _)) = state
        .segments
        .iter()
        .enumerate()
        .find(|(idx, s)| !s.done && !state.assigned.contains(idx))
    {
        state.assigned.insert(idx);
        return Some(idx);
    }

    // 2. Work-steal half of the largest active segment (>= 512 KB remaining)
    const MIN_STEAL_BYTES: u64 = 512 * 1024;
    let best = state
        .segments
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.done && s.remaining() >= MIN_STEAL_BYTES)
        .max_by_key(|(_, s)| s.remaining())
        .map(|(idx, _)| idx);

    if let Some(target_idx) = best {
        let seg = &mut state.segments[target_idx];
        let cur_off = seg.current_offset();
        let rem = seg.remaining();
        let half = rem / 2;
        if half >= 64 * 1024 {
            let old_end = seg.end;
            let split_end = cur_off + half - 1;
            seg.end = split_end;
            let new_id = state.segments.len();
            state.segments.push(SegmentState {
                id: new_id,
                start: split_end + 1,
                end: old_end,
                downloaded: 0,
                done: false,
            });
            state.assigned.insert(new_id);
            return Some(new_id);
        }
    }

    None
}

fn buckets_from_segments(segments: &[SegmentState], total_bytes: u64) -> Vec<BucketState> {
    let slots = segments.len().clamp(8, 32);
    let mut out = vec![BucketState::Pending; slots];
    if total_bytes == 0 {
        return out;
    }
    let slot_bytes = (total_bytes as f64 / slots as f64).max(1.0);
    for (i, slot) in out.iter_mut().enumerate() {
        let s_start = (i as f64 * slot_bytes) as u64;
        let s_end = (((i + 1) as f64 * slot_bytes) as u64)
            .min(total_bytes)
            .saturating_sub(1);
        let mut covered = 0u64;
        let mut writing = false;
        for seg in segments {
            let seg_done_end = seg.current_offset().saturating_sub(1);
            if seg.current_offset() > seg.start && seg_done_end >= s_start && seg.start <= s_end {
                let ov_start = s_start.max(seg.start);
                let ov_end = s_end.min(seg_done_end);
                if ov_end >= ov_start {
                    covered += ov_end - ov_start + 1;
                }
            }
            if !seg.done && seg.current_offset() >= s_start && seg.current_offset() <= s_end {
                writing = true;
            }
        }
        let slot_len = s_end.saturating_sub(s_start) + 1;
        if covered >= slot_len {
            *slot = BucketState::Done;
        } else if writing {
            *slot = BucketState::Writing;
        } else if covered > 0 {
            *slot = BucketState::Partial;
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
async fn download_ftp_segmented<F>(
    req: FtpDownloadRequest,
    primary_ftp: AsyncRustlsFtpStream,
    addr: String,
    is_ftps: bool,
    remote_path: String,
    negotiated_proto: String,
    total_bytes: u64,
    rate_limiter: Arc<RateLimiter>,
    cancel_rx: watch::Receiver<bool>,
    pause_rx: watch::Receiver<bool>,
    on_progress: F,
) -> Result<FtpDownloadOutcome, FtpEngineError>
where
    F: Fn(FtpProgressUpdate) + Send + Sync + 'static,
{
    let part_exists = req.part_path.exists();
    let segments = build_initial_segments(total_bytes, req.threads, &req.existing_segments, part_exists);
    let writer = Arc::new(CoalescedFileWriter::open(
        &req.part_path,
        Some(total_bytes),
        req.prealloc,
        req.write_cache_mb,
    )?);
    for seg in &segments {
        if seg.downloaded > 0 {
            writer.mark_durable(seg.start, seg.start.saturating_add(seg.downloaded));
        }
    }

    let state = Arc::new(Mutex::new(FtpSharedState {
        segments,
        assigned: HashSet::new(),
        connections: HashMap::new(),
        worker_speeds: HashMap::new(),
        last_error: None,
    }));

    let n_workers = req.threads.clamp(1, 32) as usize;
    let proto_label = if is_ftps { "FTPS" } else { "FTP" };

    // Progress reporter task
    let prog_state = Arc::clone(&state);
    let prog_writer = Arc::clone(&writer);
    let prog_cancel = cancel_rx.clone();
    let prog_pause = pause_rx.clone();
    let prog_proto = negotiated_proto.clone();
    let on_progress = Arc::new(on_progress);
    let prog_cb = Arc::clone(&on_progress);
    let (done_tx, mut done_rx) = watch::channel(false);

    let prog_handle = tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                _ = done_rx.changed() => break,
            }
            if *prog_cancel.borrow() || *prog_pause.borrow() {
                break;
            }
            let _ = prog_writer.flush_if_stale(Duration::from_secs(5)).await;
            let _ = prog_writer.sync_if_stale(Duration::from_secs(30)).await;
            let update = {
                let guard = prog_state.lock().expect("ftp state lock");
                let dl: u64 = guard.segments.iter().map(|s| s.downloaded).sum();
                let spd: f64 = guard.worker_speeds.values().sum();
                let buckets = buckets_from_segments(&guard.segments, total_bytes);
                let durable_segs: Vec<SegmentState> = guard
                    .segments
                    .iter()
                    .map(|s| {
                        let dur_len = prog_writer.durable_prefix_len(s.start, s.end);
                        let seg_len = s.end.saturating_sub(s.start).saturating_add(1);
                        SegmentState {
                            id: s.id,
                            start: s.start,
                            end: s.end,
                            downloaded: dur_len,
                            done: s.end != u64::MAX && dur_len >= seg_len,
                        }
                    })
                    .collect();
                let mut conns: Vec<ConnectionInfo> = guard.connections.values().cloned().collect();
                conns.sort_by(|a, b| a.id.cmp(&b.id));
                FtpProgressUpdate {
                    total_bytes,
                    downloaded_bytes: dl.min(total_bytes),
                    down_speed_mbps: spd,
                    negotiated_proto: prog_proto.clone(),
                    buckets,
                    segments: durable_segs,
                    connections: conns,
                }
            };
            prog_cb(update);
        }
    });

    let mut handles = Vec::with_capacity(n_workers);
    let mut primary_opt = Some(primary_ftp);

    for wid in 0..n_workers {
        let initial_ftp = if wid == 0 { primary_opt.take() } else { None };
        let req_url = req.url.clone();
        let use_auth = req.use_auth;
        let auth_user = req.auth_user.clone();
        let auth_pass = req.auth_pass.clone();
        let remote_path = remote_path.clone();
        let addr = addr.clone();
        let proto_label = proto_label.to_string();
        let state = Arc::clone(&state);
        let writer = Arc::clone(&writer);
        let rate_limiter = Arc::clone(&rate_limiter);
        let cancel_rx = cancel_rx.clone();
        let pause_rx = pause_rx.clone();

        handles.push(tokio::spawn(async move {
            let mut ftp_opt = initial_ftp;
            let mut buf = vec![0u8; 64 * 1024];
            let mut no_progress_eofs = 0u8;

            loop {
                if *cancel_rx.borrow() || *pause_rx.borrow() {
                    break;
                }

                let seg_idx = {
                    let mut guard = state.lock().expect("ftp state lock");
                    claim_next_segment(&mut guard)
                };
                let Some(seg_idx) = seg_idx else {
                    break;
                };

                // Obtain or establish FTP connection for this segment.
                // If secondary worker is rejected by server connection limit, release segment and exit cleanly.
                let mut ftp = match ftp_opt.take() {
                    Some(stream) => stream,
                    None => match connect_and_login_ftp(&req_url, use_auth, &auth_user, &auth_pass).await {
                        Ok(conn) => conn.stream,
                        Err(e) => {
                            let mut guard = state.lock().expect("ftp state lock");
                            guard.assigned.remove(&seg_idx);
                            if guard.last_error.is_none() {
                                guard.last_error = Some(e);
                            }
                            break;
                        }
                    },
                };

                let (start_off, initial_rem) = {
                    let guard = state.lock().expect("ftp state lock");
                    let seg = &guard.segments[seg_idx];
                    (seg.current_offset(), seg.remaining())
                };
                if initial_rem == 0 {
                    let mut guard = state.lock().expect("ftp state lock");
                    guard.segments[seg_idx].done = true;
                    guard.assigned.remove(&seg_idx);
                    ftp_opt = Some(ftp);
                    continue;
                }

                if let Err(e) = ftp.resume_transfer(start_off as usize).await {
                    {
                        let mut guard = state.lock().expect("ftp state lock");
                        guard.assigned.remove(&seg_idx);
                        guard.last_error = Some(FtpEngineError::Ftp(format!("REST {start_off} failed: {e}")));
                    }
                    let _ = tokio::time::timeout(Duration::from_millis(300), ftp.quit()).await;
                    break;
                }

                let mut data_stream = match ftp.retr_as_stream(&remote_path).await {
                    Ok(s) => s,
                    Err(e) => {
                        {
                            let mut guard = state.lock().expect("ftp state lock");
                            guard.assigned.remove(&seg_idx);
                            guard.last_error = Some(FtpEngineError::Ftp(format!("RETR failed: {e}")));
                        }
                        let _ = tokio::time::timeout(Duration::from_millis(300), ftp.quit()).await;
                        break;
                    }
                };

                let mut win_bytes = 0u64;
                let mut seg_bytes_read = 0u64;
                let mut win_start = Instant::now();
                let mut hit_file_eof = false;
                let mut seg_err: Option<FtpEngineError> = None;

                loop {
                    if *cancel_rx.borrow() || *pause_rx.borrow() {
                        break;
                    }

                    let (cur_off, rem_now) = {
                        let guard = state.lock().expect("ftp state lock");
                        let seg = &guard.segments[seg_idx];
                        (seg.current_offset(), seg.remaining())
                    };
                    if rem_now == 0 {
                        let mut guard = state.lock().expect("ftp state lock");
                        guard.segments[seg_idx].done = true;
                        break;
                    }

                    let n = match tokio::time::timeout(Duration::from_secs(30), data_stream.read(&mut buf)).await {
                        Ok(Ok(n)) => n,
                        Ok(Err(e)) => {
                            seg_err = Some(FtpEngineError::Ftp(format!("Data stream read error: {e}")));
                            break;
                        }
                        Err(_) => {
                            seg_err = Some(FtpEngineError::Ftp("Data stream read timed out (30s)".to_string()));
                            break;
                        }
                    };
                    if n == 0 {
                        hit_file_eof = true;
                        break;
                    }

                    // Re-check remaining after read in case another worker stole the tail
                    let (write_off, to_write) = {
                        let guard = state.lock().expect("ftp state lock");
                        let seg = &guard.segments[seg_idx];
                        let r = seg.remaining();
                        (seg.current_offset(), (n as u64).min(r) as usize)
                    };
                    if to_write == 0 {
                        let mut guard = state.lock().expect("ftp state lock");
                        guard.segments[seg_idx].done = true;
                        break;
                    }

                    let wait = rate_limiter.reserve(to_write);
                    if !wait.is_zero() {
                        let mut c_rx = cancel_rx.clone();
                        let mut p_rx = pause_rx.clone();
                        tokio::select! {
                            _ = tokio::time::sleep(wait) => {}
                            _ = c_rx.changed() => break,
                            _ = p_rx.changed() => break,
                        }
                    }

                    let chunk = Bytes::copy_from_slice(&buf[..to_write]);
                    if let Err(e) = writer.write_at(write_off, chunk).await {
                        seg_err = Some(FtpEngineError::Io(e));
                        break;
                    }

                    let mut seg_finished = false;
                    {
                        let mut guard = state.lock().expect("ftp state lock");
                        let (seg_start, seg_end) = {
                            let seg = &mut guard.segments[seg_idx];
                            seg.downloaded += to_write as u64;
                            if seg.remaining() == 0 {
                                seg.done = true;
                                seg_finished = true;
                            }
                            (seg.start, seg.end)
                        };
                        win_bytes += to_write as u64;
                        seg_bytes_read += to_write as u64;
                        let dt = win_start.elapsed().as_secs_f64();
                        if dt >= 0.25 {
                            let spd = (win_bytes as f64 / dt) / (1024.0 * 1024.0);
                            win_bytes = 0;
                            win_start = Instant::now();
                            guard.worker_speeds.insert(wid, spd);
                            guard.connections.insert(
                                wid,
                                ConnectionInfo {
                                    id: format!("FTP #{:02}", wid + 1),
                                    addr: addr.clone(),
                                    proto: proto_label.clone(),
                                    speed: format_speed_mbps(spd),
                                    range_or_client: format!("0x{:X} - 0x{:X}", seg_start, seg_end),
                                    state: "Active".to_string(),
                                },
                            );
                        }
                        let _ = cur_off;
                    }

                    if seg_finished || (to_write < n) {
                        break;
                    }
                }

                // Cleanly close data stream & control connection
                if hit_file_eof {
                    let _ = tokio::time::timeout(Duration::from_secs(1), data_stream.finish()).await;
                    let _ = tokio::time::timeout(Duration::from_secs(1), ftp.quit()).await;
                } else {
                    drop(data_stream);
                    let _ = tokio::time::timeout(Duration::from_millis(250), ftp.quit()).await;
                }

                {
                    let mut guard = state.lock().expect("ftp state lock");
                    let seg_done = guard.segments[seg_idx].done;
                    guard.assigned.remove(&seg_idx);
                    guard.worker_speeds.remove(&wid);
                    guard.connections.remove(&wid);
                    // L-08: Prevent infinite reconnect loop on premature EOF with no progress
                    if hit_file_eof && !seg_done && seg_err.is_none() {
                        if seg_bytes_read == 0 {
                            no_progress_eofs += 1;
                            if no_progress_eofs >= 3 {
                                seg_err = Some(FtpEngineError::Ftp(
                                    "Server repeatedly closed data stream before segment completed".to_string(),
                                ));
                            }
                        } else {
                            no_progress_eofs = 0;
                        }
                    } else if seg_done {
                        no_progress_eofs = 0;
                    }
                    if let Some(e) = seg_err {
                        guard.last_error = Some(e);
                        break;
                    }
                }
            }
        }));
    }

    for h in handles {
        let _ = h.await;
    }
    let _ = done_tx.send(true);
    let _ = prog_handle.await;

    let flush_res = writer.flush().await;
    if *pause_rx.borrow() && flush_res.is_ok() {
        let _ = writer.sync_data().await;
    }

    let (all_done, live_dl, durable_segs, last_err) = {
        let guard = state.lock().expect("ftp state lock");
        let done = guard.segments.iter().all(|s| s.done || s.remaining() == 0);
        let dl: u64 = guard.segments.iter().map(|s| s.downloaded).sum();
        let dur_segs: Vec<SegmentState> = guard
            .segments
            .iter()
            .map(|s| {
                let dur_len = writer.durable_prefix_len(s.start, s.end);
                let seg_len = s.end.saturating_sub(s.start).saturating_add(1);
                SegmentState {
                    id: s.id,
                    start: s.start,
                    end: s.end,
                    downloaded: dur_len,
                    done: s.end != u64::MAX && dur_len >= seg_len,
                }
            })
            .collect();
        (
            done,
            dl.min(total_bytes),
            dur_segs,
            guard.last_error.as_ref().map(|e| e.to_string()),
        )
    };

    if *cancel_rx.borrow() {
        return Err(FtpEngineError::Cancelled);
    }
    if *pause_rx.borrow() {
        on_progress(FtpProgressUpdate {
            total_bytes,
            downloaded_bytes: live_dl,
            down_speed_mbps: 0.0,
            negotiated_proto: negotiated_proto.clone(),
            buckets: buckets_from_segments(&durable_segs, total_bytes),
            segments: durable_segs,
            connections: Vec::new(),
        });
        return Err(FtpEngineError::Paused);
    }
    if let Err(io_err) = flush_res {
        return Err(FtpEngineError::Io(io_err));
    }

    if !all_done {
        return Err(FtpEngineError::Ftp(
            last_err.unwrap_or_else(|| "FTP segmented transfer incomplete".to_string()),
        ));
    }

    on_progress(FtpProgressUpdate {
        total_bytes,
        downloaded_bytes: total_bytes,
        down_speed_mbps: 0.0,
        negotiated_proto: negotiated_proto.clone(),
        buckets: vec![BucketState::Done; durable_segs.len().clamp(8, 32)],
        segments: durable_segs,
        connections: Vec::new(),
    });

    Arc::try_unwrap(writer)
        .map_err(|_| FtpEngineError::Ftp("Writer still referenced".to_string()))?
        .finalize(&req.final_path)
        .await?;

    Ok(FtpDownloadOutcome {
        total_bytes,
        negotiated_proto,
    })
}
